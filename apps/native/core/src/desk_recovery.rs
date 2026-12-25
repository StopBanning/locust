//! Exact run addresses for the browser's Undo controls. Electron
//! main/index.ts:3442–3452 accepts only run ids: the record owns the
//! mission and working folder, not the caller's path.
use crate::{desk_host::DeskValue,store::Store,engine_api::EngineApi};
use serde_json::{Value,json};
use std::{collections::{HashMap,HashSet},path::{Path,PathBuf}};

pub const READ:&str="turn-undo:state";
pub const UNDO:&str="turn-undo:undo";
pub const RESUME:&str="mission:resume";
const UNKNOWN:&str="The turn's Undo record could not be read.";

struct Address{mission:String,folder:PathBuf}
struct Book{runs:HashMap<String,String>,ambiguous:HashSet<String>,unreadable:bool}
impl Book{
    fn load(store:&Store)->Result<Self,String>{
        let mut book=Self{runs:HashMap::new(),ambiguous:HashSet::new(),unreadable:false};
        for (mission,path) in crate::desk_history::paths(store).map_err(|_|UNKNOWN)?.0{
            let Some(meta)=crate::ledger::read_metadata(&path).filter(|m|m.mission_id==mission)else{book.unreadable=true;continue};
            if crate::panel_runs::is_hidden(meta.started_by_kind.as_deref()){continue;}
            if let Some(run)=meta.run_id {
                if book.runs.insert(run.clone(),mission).is_some(){book.ambiguous.insert(run);}
            }else{book.unreadable=true;}
        }
        Ok(book)
    }
    fn address(&self,store:&Store,run:&str)->Result<Option<Address>,String>{
        if !crate::ledger::safe_id(run){return Ok(None);}
        if self.ambiguous.contains(run){return Err(UNKNOWN.into());}
        let Some(mission)=self.runs.get(run)else{
            if self.unreadable{return Err(UNKNOWN.into());}
            return Ok(None);
        };
        let record=crate::desk_actions::recorded(store,mission)?;
        if record["runId"]!=run{return Err(UNKNOWN.into());}
        let folder=match record.get("cwd").or_else(||record["command"].get("cwd")).filter(|v|!v.is_null()){
            Some(v)=>Some(PathBuf::from(v.as_str().filter(|p|!p.is_empty()&&Path::new(p).is_absolute()).ok_or(UNKNOWN)?)),
            None=>None,
        };
        let folder=match folder{
            Some(folder)=>folder,
            // Older records kept the folder id rather than its working
            // directory. Only a saved matching address can prove it.
            None=>{
                let id=record["workspaceId"].as_str().filter(|s|!s.is_empty()&&*s!="native").ok_or(UNKNOWN)?;
                let value=crate::desk_reads::profile_json(store,crate::folders::FOLDERS_FILE)?.ok_or(UNKNOWN)?;
                if value["schemaVersion"]!=1||!value["folders"].is_array(){return Err(UNKNOWN.into());}
                crate::folders::parse_folders(&value).into_iter().find(|f|f.id==id).map(|f|PathBuf::from(f.path)).ok_or(UNKNOWN)?
            }
        };
        if !folder.is_absolute(){return Err(UNKNOWN.into());}
        let canonical=folder.canonicalize().map_err(|_|UNKNOWN)?;
        if !canonical.is_dir(){return Err(UNKNOWN.into());}
        Ok(Some(Address{mission:mission.clone(),folder:canonical}))
    }
}
fn none()->Value{json!({"kind":"none"})}
pub fn read(store:&Store,args:&[DeskValue])->Result<DeskValue,String>{
    let [DeskValue::Json(Value::Array(ids))]=args else{return Ok(DeskValue::Json(json!({})));};
    let book=Book::load(store)?;
    let mut states=serde_json::Map::new();
    for run in ids.iter().filter_map(Value::as_str).take(200){
        let value=match book.address(store,run)?{
            None=>none(),
            Some(a)=>crate::checkpoints::undo_state_checked(store,&a.folder,&a.mission).map_err(|e|e.to_string())?,
        };
        states.insert(run.to_owned(),value);
    }
    Ok(DeskValue::Json(Value::Object(states)))
}
pub fn act(engine:&dyn EngineApi,args:&[DeskValue])->Result<DeskValue,String>{
    let [DeskValue::Json(Value::String(run))]=args else{return Ok(DeskValue::Json(none()));};
    if !crate::ledger::safe_id(run){return Ok(DeskValue::Json(none()));}
    // A mutation asks the owner again. No lost-answer retry, and no
    // pathname from the browser can cross the engine wire.
    engine.undo_recorded_turn(run).map(DeskValue::Json)
}
/// Electron's Resume request has only a source mission and route. The
/// chosen folder is the host receipt, never a field in that browser packet.
pub fn resume(store:&Store,folder:Option<&Path>,engine:&dyn EngineApi,args:&[DeskValue])->Result<DeskValue,String>{
    let invalid=||DeskValue::Json(json!({"ok":false,"error":{"code":"INTERNAL_ERROR","message":"The resume request was rejected."}}));
    let [DeskValue::Json(request)]=args else{return Ok(invalid());};
    let Some(mission)=request["missionId"].as_str().filter(|m|crate::ledger::safe_id(m))else{return Ok(DeskValue::Json(json!({"ok":false,"error":{"code":"RUN_NOT_ACTIVE","message":"That mission id is not one this app wrote."}})));};
    let Some(folder)=folder else{return Ok(DeskValue::Json(json!({"ok":false,"error":{"code":"NO_WORKSPACE","message":"Choose the folder your teammates work in first. Locust was opened from its own install folder, and no teammate should work in there."}})));};
    let runtime=request["runtime"].as_str().filter(|r|crate::mode_facts::runtime_capabilities(r).is_some()).unwrap_or("codex");
    let mode=crate::native::requested_mode(request["mode"].as_str());
    if mode==crate::approval::Mode::Auto{return Err(crate::desk::WINDOW_ONLY_SAYS.into());}
    if let Err(why)=crate::desk_actions::desk_queue_destination(store,folder,mission){
        return Ok(DeskValue::Json(json!({"ok":false,"error":{"code":"HANDOFF_REFUSED","message":why}})));
    }
    let request=crate::native::ResumeRequest{mission:mission.into(),runtime:runtime.into(),mode:mode.as_str().into(),
        model:request["model"].as_str().map(str::to_owned),effort:request["effort"].as_str().map(str::to_owned),
        account:request["account"].as_str().map(str::to_owned),folder:folder.to_owned()};
    engine.resume_recorded(request).map(DeskValue::Json).map_err(|why|if crate::desk_actions::unknown(&why){
        "Resume not confirmed. Check the conversation before trying again.".into()
    }else{why})
}
pub(crate) fn undo_at(store:&Store,run:&str)->Result<Value,String>{
    match Book::load(store)?.address(store,run)?{
        None=>Ok(none()),
        Some(a)=>crate::checkpoints::undo_here_checked(store,&a.folder,&a.mission).map_err(|e|e.to_string()),
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::sync::Mutex;
    struct Fixture{root:PathBuf,store:Store,folder:PathBuf}
    impl Fixture{
        fn new()->Self{
            let root=std::env::temp_dir().join(format!("locust-desk-undo-{}",crate::invariants::unique_nanos()));
            let folder=root.join("project");std::fs::create_dir_all(&folder).unwrap();
            let folder=folder.canonicalize().unwrap();
            let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
            let mut writer=crate::ledger_write::LedgerWriter::create_runtime_with(&store,"m_undo","Change file","model","fixture","codex",&[],None,
                &json!({"workspaceId":crate::people::workspace_id(&folder),"cwd":folder,"mode":"accept-edits","sandbox":"workspace-write"})).unwrap();
            std::fs::write(folder.join("note.txt"),"before").unwrap();
            let checkpoint=crate::checkpoints::Turn::begin(&store,&folder);
            std::fs::write(folder.join("note.txt"),"after").unwrap();
            writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
            checkpoint.finish(&store,"m_undo").unwrap();
            Self{root,store,folder}
        }
        fn states(&self,ids:&[&str])->Result<Value,String>{
            read(&self.store,&[DeskValue::Json(json!(ids))]).map(|v|v.to_json_lossy())
        }
        fn checkpoint_dir(&self)->PathBuf{
            std::fs::read_dir(self.store.root().join("checkpoints")).unwrap().next().unwrap().unwrap().path()
        }
    }
    impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
    struct Owner{store:Store,asked:Mutex<Vec<String>>,resumes:Mutex<Vec<crate::native::ResumeRequest>>}
    impl EngineApi for Owner{
        fn send(&self,_:crate::native::Send,_:crate::native::Origin)->Result<crate::engine::Started,String>{panic!("not send")}
        fn stop(&self,_:&str)->Result<String,String>{panic!("not stop")}
        fn owns(&self,_:&str)->bool{false}
        fn running(&self)->Vec<String>{vec![]}
        fn waiting(&self)->Vec<crate::approval::Request>{vec![]}
        fn decide(&self,_:&str,_:crate::approval::Decision,_:Option<String>)->Result<(),String>{panic!("not decide")}
        fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{panic!("not answer")}
        fn save_rule_and_decide(&self,_:&crate::approval::Request,_:crate::approval_rules::RuleEffect)->Result<(),String>{panic!("not rule")}
        fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{panic!("not carry")}
        fn shut_down(&self){}
        fn wait_for_shutdown(&self){}
        fn room_notices(&self)->Vec<crate::room_tasks::RoomNotice>{vec![]}
        fn undo_checkpoint(&self,_:&Path,_:&str)->Result<Value,String>{panic!("browser must not supply a folder")}
        fn resume_recorded(&self,request:crate::native::ResumeRequest)->Result<Value,String>{
            self.resumes.lock().unwrap().push(request);
            Ok(json!({"ok":false,"error":{"code":"HANDOFF_REFUSED","message":"Fixture refused"}}))
        }
        fn undo_recorded_turn(&self,run:&str)->Result<Value,String>{
            self.asked.lock().unwrap().push(run.into());
            undo_at(&self.store,run)
        }
    }
    #[test]
    fn job222_desk_undo_exact_run_uses_recorded_folder_and_real_receipt_time(){
        let f=Fixture::new();
        let other=f.root.join("other");std::fs::create_dir(&other).unwrap();std::fs::write(other.join("note.txt"),"other").unwrap();
        assert_eq!(f.states(&["run_m_undo","m_undo","run_absent"]).unwrap(),json!({
            "run_m_undo":{"kind":"ready","files":1,"notKept":[]},"m_undo":{"kind":"none"},"run_absent":{"kind":"none"}}));
        let engine=Owner{store:f.store.clone(),asked:Mutex::default(),resumes:Mutex::default()};
        let before=chrono::Utc::now()-chrono::Duration::seconds(1);
        let args=[DeskValue::Json(json!("run_m_undo"))];
        let receipt=act(&engine,&args).unwrap().to_json_lossy();
        assert_eq!(receipt["kind"],"undone");assert_eq!(receipt["restored"],json!(["note.txt"]));
        let at=chrono::DateTime::parse_from_rfc3339(receipt["at"].as_str().unwrap()).unwrap().with_timezone(&chrono::Utc);
        assert!(at>=before&&at<=chrono::Utc::now()+chrono::Duration::seconds(1));
        assert_eq!(std::fs::read_to_string(f.folder.join("note.txt")).unwrap(),"before");
        assert_eq!(std::fs::read_to_string(other.join("note.txt")).unwrap(),"other");
        assert_eq!(f.states(&["run_m_undo"]).unwrap()["run_m_undo"],receipt);
        assert_eq!(engine.asked.lock().unwrap().as_slice(),["run_m_undo"]);
        // A new user write is not undone by asking for the old receipt.
        std::fs::write(f.folder.join("note.txt"),"later").unwrap();
        assert_eq!(act(&engine,&args).unwrap().to_json_lossy(),receipt);
        assert_eq!(std::fs::read_to_string(f.folder.join("note.txt")).unwrap(),"later");
    }
    #[test]
    fn job222_desk_undo_corrupt_record_claim_or_old_receipt_is_not_no_undo(){
        let f=Fixture::new();let dir=f.checkpoint_dir();
        let record=dir.join("turns/m_undo.json");let before=std::fs::read(&record).unwrap();
        std::fs::write(&record,"bad").unwrap();
        assert!(f.states(&["run_m_undo"]).is_err());
        assert!(undo_at(&f.store,"run_m_undo").is_err());
        let mut wrong:Value=serde_json::from_slice(&before).unwrap();
        wrong["workspace"]=json!(f.root.join("other"));
        std::fs::write(&record,wrong.to_string()).unwrap();
        assert!(f.states(&["run_m_undo"]).is_err());
        assert!(undo_at(&f.store,"run_m_undo").is_err());
        std::fs::write(&record,before).unwrap();
        let claims=dir.join("claims");std::fs::create_dir_all(&claims).unwrap();std::fs::write(claims.join("m_undo.json"),"held").unwrap();
        assert!(f.states(&["run_m_undo"]).unwrap_err().contains("not confirmed"));
        assert!(undo_at(&f.store,"run_m_undo").is_err());
        crate::checkpoints::put_receipt(&f.store,&f.folder,"m_undo",&json!({"restored":["note.txt"],"leftAlone":[]}));
        assert!(f.states(&["run_m_undo"]).unwrap_err().contains("did not record its time"));
        assert!(undo_at(&f.store,"run_m_undo").is_err());
        assert_eq!(std::fs::read_to_string(f.folder.join("note.txt")).unwrap(),"after");
    }
    #[test]
    fn job222_desk_resume_calls_typed_engine_with_host_folder_and_refuses_auto(){
        let f=Fixture::new();
        let engine=Owner{store:f.store.clone(),asked:Mutex::default(),resumes:Mutex::default()};
        let args=[DeskValue::Json(json!({"missionId":"m_undo","runtime":"claude","mode":"plan","model":"asked-model","effort":"high","folder":"/wrong"}))];
        assert_eq!(resume(&f.store,Some(&f.folder),&engine,&args).unwrap().to_json_lossy()["error"]["message"],"Fixture refused");
        {
            let requests=engine.resumes.lock().unwrap();
            assert_eq!(requests.len(),1);
            let r=&requests[0];assert_eq!(r.folder,f.folder);assert_eq!(r.mission,"m_undo");assert_eq!(r.runtime,"claude");
            assert_eq!(r.mode,"plan");assert_eq!(r.effort.as_deref(),Some("high"));
        }
        let args=[DeskValue::Json(json!({"missionId":"m_undo","runtime":"codex","mode":"auto"}))];
        assert!(resume(&f.store,Some(&f.folder),&engine,&args).is_err());
        assert_eq!(engine.resumes.lock().unwrap().len(),1);
    }
    #[test]
    fn job222_desk_undo_duplicate_or_unreadable_run_address_is_unknown(){
        let f=Fixture::new();
        let dir=f.store.ledger_dir().unwrap();let source=dir.join("m_undo.jsonl");
        let text=std::fs::read_to_string(&source).unwrap();
        let first=text.lines().next().unwrap();
        let mut header:Value=serde_json::from_str(first).unwrap();header["metadata"]["missionId"]=json!("m_duplicate");
        std::fs::write(dir.join("m_duplicate.jsonl"),format!("{header}\n")).unwrap();
        assert!(f.states(&["run_m_undo"]).is_err());
        assert!(undo_at(&f.store,"run_m_undo").is_err());
        std::fs::remove_file(dir.join("m_duplicate.jsonl")).unwrap();
        std::fs::write(&source,"bad").unwrap();
        assert!(f.states(&["run_m_undo"]).is_err());
        assert!(undo_at(&f.store,"run_m_undo").is_err());
        assert_eq!(std::fs::read_to_string(f.folder.join("note.txt")).unwrap(),"after");
    }
}
