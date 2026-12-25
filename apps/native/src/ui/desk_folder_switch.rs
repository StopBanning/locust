//! Electron main/index.ts:6385–6392,2087–2097: resolve the remembered ID
//! on the host, switch using the ordinary chooser, answer the folder only
//! after the window has applied and published it. No browser-supplied path.
use super::*;
use locust_core::{desk_host::{DeskHandler,DeskValue}, folders::KnownFolder, store::Store};
use serde_json::{Value,json};
use std::{collections::HashMap,path::PathBuf,sync::{Arc,Mutex,mpsc},time::Duration};

pub(super) const CHANNELS:&[&str]=&["folder:switch"];
#[derive(Clone,PartialEq,Eq)]
struct Origin { root:PathBuf,electron:PathBuf,folder:Option<String>,revision:u64 }
impl Origin {
    fn current(s:&State)->Option<Self>{ let store=s.data.as_ref()?;
        Some(Self{root:store.root().into(),electron:store.electron().into(),folder:s.home.folder_path.clone(),revision:crate::named_project_send::folder_revision(s)}) }
    fn owns(&self,store:&Store)->bool{self.root==store.root()&&self.electron==store.electron()}
}
struct Land { from:Origin, folder:KnownFolder, answer:mpsc::SyncSender<DeskValue> }
#[derive(Default)]
pub(super) struct Lane {
    origin:Option<Origin>,
    landed:Option<Land>,
    after_publish:Option<(mpsc::SyncSender<DeskValue>,DeskValue)>,
    #[cfg(test)]
    pub(super) before_save:Option<Arc<dyn Fn()+Send+Sync>>,
}
pub(super) type Shared=Arc<Mutex<Lane>>;
fn said(message:&str)->DeskValue{DeskValue::Json(json!({"ok":false,"message":message}))}
const CHANGED:&str="The open folder changed. Choose it again.";
const UNKNOWN:&str="The folder change was not confirmed. Check the open folder before trying again.";

fn prepare(store:&Store,args:&[DeskValue])->Result<PathBuf,String>{
    let [DeskValue::Json(Value::String(id))]=args else{return Err("That folder could not be opened.".into())};
    let file=locust_core::desk_reads::profile_json(store,locust_core::folders::FOLDERS_FILE)?
        .ok_or("Locust does not know where that folder is.")?;
    if file["schemaVersion"]!=1{return Err("That folder could not be opened.".into());}
    let rows=file["folders"].as_array().ok_or("That folder could not be opened.")?;
    let mut matched=rows.iter().filter(|row|row["id"].as_str()==Some(id));
    let row=matched.next().ok_or("Locust does not know where that folder is.")?;
    if matched.next().is_some(){return Err("That folder could not be opened.".into());}
    let path=PathBuf::from(row["path"].as_str().ok_or("That folder could not be opened.")?);
    if !path.is_absolute(){return Err("That folder could not be opened.".into());}
    if crate::reference_chips::is_install_folder(&path){return Err("That is where Locust itself is installed. Pick a project folder instead.".into());}
    if !path.is_dir(){return Err(format!("{} is not there any more.",path.display()));}
    Ok(path)
}
fn on_worker(store:&Store,shared:&Shared,args:&[DeskValue],wake:Option<&Waker>)->Result<DeskValue,String>{
    let origin={let lane=shared.lock().unwrap_or_else(|e|e.into_inner());
        // A caller whose earlier reply timed out may still have a window
        // receipt pending. Never overwrite it or begin a second switch.
        if lane.landed.is_some()||lane.after_publish.is_some(){return Err(UNKNOWN.into());}
        lane.origin.clone().filter(|o|o.owns(store)).ok_or(CHANGED)?};
    // Read the durable chooser receipt before the potentially held ID lookup.
    // If the displayed folder already lags a newer choice, do not replace it.
    let before=native::open_folder_receipt(store)?;
    if let Some(value)=locust_core::desk_reads::profile_json(store,"workspace.json")? {
        if value["schemaVersion"]!=1 || value["path"].as_str()!=origin.folder.as_deref(){return Ok(said(CHANGED));}
    }
    let path=match prepare(store,args){Ok(path)=>path,Err(why)=>return Ok(said(&why))};
    #[cfg(test)]
    {let hold=shared.lock().unwrap_or_else(|e|e.into_inner()).before_save.clone();if let Some(hold)=hold{hold();}}
    if shared.lock().unwrap_or_else(|e|e.into_inner()).origin.as_ref()!=Some(&origin){return Ok(said(CHANGED));}
    let now=chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true);
    let folder=match crate::pages::save_project_folder(store,&path,&now,Some(&before)){
        Ok(folder)=>folder,Err(why)=>return Ok(said(&why)),
    };
    let (answer,rx)=mpsc::sync_channel(1);
    { let mut lane=shared.lock().unwrap_or_else(|e|e.into_inner());
      lane.landed=Some(Land{from:origin,folder,answer}); }
    if let Some(wake)=wake{wake();}
    rx.recv_timeout(Duration::from_secs(30)).map_err(|_|UNKNOWN.into())
}
pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared,wake:Option<Waker>){
    handlers.insert(CHANNELS[0].into(),Arc::new(move|_,args|on_worker(&store,&shared,args,wake.as_ref())));
}
/// Reuse the window's normal switch landing. A local chooser that ran
/// meanwhile wins; the old action cannot replace its draft or shown folder.
pub(super) fn poll(s:&mut State,shared:&Shared,tx:&mut Tx)->bool{
    let pending=shared.lock().unwrap_or_else(|e|e.into_inner()).landed.take();
    let Some(Land{from,folder,answer})=pending else{return false;};
    let value=if Origin::current(s).as_ref()==Some(&from) {
        let value=DeskValue::Json(json!({"ok":true,"folder":{"id":folder.id,"path":folder.path,"name":folder.name}}));
        crate::pages::land_project_folder(s,folder,tx);
        value
    }else{said(CHANGED)};
    shared.lock().unwrap_or_else(|e|e.into_inner()).after_publish=Some((answer,value));
    true
}
/// Same end-of-look publication as all desk reads. The accepted promise
/// cannot wake the browser into reading the previous project.
pub(super) fn publish(s:&State,shared:&Shared){
    let reply={let mut lane=shared.lock().unwrap_or_else(|e|e.into_inner());lane.origin=Origin::current(s);lane.after_publish.take()};
    if let Some((answer,value))=reply{let _=answer.send(value);}
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture{root:PathBuf,store:Store,a:PathBuf,b:PathBuf}
    impl Fixture{fn new()->Self{let root=std::env::temp_dir().join(format!("locust-folder-switch-{}",locust_core::invariants::unique_nanos()));let a=root.join("a");let b=root.join("b");
        for p in [&a,&b,&root.join("electron")]{std::fs::create_dir_all(p).unwrap();}
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();native::set_open_folder(&store,&a).unwrap();Self{root,store,a,b}}
        fn state(&self)->Box<State>{let mut s=Box::new(State{demo:true,data:Some(self.store.clone()),..State::default()});s.home.folder_path=Some(self.a.to_string_lossy().into_owned());s}
    }
    impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
    const STAMP:&str="2026-12-24T00:00:00Z";
    #[test]
    fn job221_folder_switch_lands_the_current_receipt_and_only_answers_after_publication(){
        let f=Fixture::new();let mut s=f.state();let shared=Shared::default();publish(&s,&shared);
        let from=Origin::current(&s).unwrap();let before=native::open_folder_receipt(&f.store).unwrap();
        let folder=crate::pages::save_project_folder(&f.store,&f.b,STAMP,Some(&before)).unwrap();
        let (answer,rx)=mpsc::sync_channel(1);shared.lock().unwrap().landed=Some(Land{from,folder:folder.clone(),answer});
        assert_eq!(s.home.folder_path.as_deref(),f.a.to_str());
        assert!(poll(&mut s,&shared,&mut Tx::default()));assert_eq!(s.home.folder_path.as_deref(),f.b.to_str());
        assert!(matches!(rx.try_recv(),Err(mpsc::TryRecvError::Empty)),"the browser may not read the previous public project after the answer");
        publish(&s,&shared);assert_eq!(rx.try_recv().unwrap().to_json_lossy(),json!({"ok":true,"folder":{"id":folder.id,"path":folder.path,"name":folder.name}}));

        let from=Origin::current(&s).unwrap();let before=native::open_folder_receipt(&f.store).unwrap();
        let old=crate::pages::save_project_folder(&f.store,&f.a,STAMP,Some(&before)).unwrap();
        let (answer,rx)=mpsc::sync_channel(1);shared.lock().unwrap().landed=Some(Land{from,folder:old,answer});
        // A later local chooser, including a selection of the same shown
        // folder, changes its identity before the browser's worker lands.
        crate::pages::open_project_folder(&mut s,&f.b,STAMP,&mut Tx::default()).unwrap();
        assert!(poll(&mut s,&shared,&mut Tx::default()));publish(&s,&shared);
        assert_eq!(rx.try_recv().unwrap().to_json_lossy()["ok"],false);
        assert_eq!(s.home.folder_path.as_deref(),f.b.to_str());
    }
    #[test]
    fn job221_folder_switch_refuses_a_pending_or_another_profiles_request(){
        let f=Fixture::new();let other=Fixture::new();let s=f.state();let shared=Shared::default();publish(&s,&shared);
        assert_eq!(on_worker(&other.store,&shared,&[],None).err().unwrap(),CHANGED);
        let (tx,_)=mpsc::sync_channel(1);shared.lock().unwrap().after_publish=Some((tx,said("held")));
        assert_eq!(on_worker(&f.store,&shared,&[],None).err().unwrap(),UNKNOWN);
    }
    #[test]
    fn job221_folder_switch_worker_does_not_save_a_replaced_origin_and_wakes_only_for_a_receipt(){
        let f=Fixture::new();let mut s=f.state();let shared=Shared::default();publish(&s,&shared);
        let folder=locust_core::folders::use_folder(&f.store,&f.b,STAMP).unwrap();
        let before=native::open_folder_receipt(&f.store).unwrap();
        let (wake,waiting)=mpsc::sync_channel(1);let notify:Waker=Arc::new(move||{let _=wake.try_send(());});
        let work_store=f.store.clone();let work_shared=shared.clone();let ask=folder.id.clone();
        let handle=std::thread::spawn(move||on_worker(&work_store,&work_shared,&[DeskValue::Json(json!(ask))],Some(&notify)));
        waiting.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(native::open_folder_receipt(&f.store).unwrap()!=before);
        assert!(poll(&mut s,&shared,&mut Tx::default()));publish(&s,&shared);
        assert_eq!(handle.join().unwrap().unwrap().to_json_lossy()["ok"],true);
        let back=locust_core::folders::use_folder(&f.store,&f.a,STAMP).unwrap();let before=native::open_folder_receipt(&f.store).unwrap();
        // Replace just the window scope while the old action's read is held;
        // the durable file of that old profile has not changed.
        let lane=shared.clone();shared.lock().unwrap().before_save=Some(Arc::new(move||{lane.lock().unwrap().origin=None;}));
        // If an erroneous worker makes it through, unblock it immediately
        // so the witness does not depend on the thirty-second failure limit.
        let lane=shared.clone();let wake:Waker=Arc::new(move||{if let Some(pending)=lane.lock().unwrap().landed.take(){let _=pending.answer.send(said("unexpected receipt"));}});
        let value=on_worker(&f.store,&shared,&[DeskValue::Json(json!(back.id))],Some(&wake)).unwrap().to_json_lossy();
        assert_eq!(value["message"],CHANGED);
        assert!(native::open_folder_receipt(&f.store).unwrap()==before);
    }
    #[test]
    fn job221_folder_switch_requires_one_absolute_known_id_and_readable_registry(){
        let f=Fixture::new();let ask=|id:&str|prepare(&f.store,&[DeskValue::Json(json!(id))]);
        assert!(ask("ws_x").is_err());
        let file=locust_core::folders::FOLDERS_FILE;
        f.store.save_json(file,&json!({"schemaVersion":1,"folders":[{"id":"ws_x","path":"."}]})).unwrap();
        assert!(ask("ws_x").is_err());
        f.store.save_json(file,&json!({"schemaVersion":1,"folders":[{"id":"ws_x","path":7}]})).unwrap();
        assert!(ask("ws_x").is_err());
        f.store.save_json(file,&json!({"schemaVersion":2,"folders":[{"id":"ws_x","path":f.b}]})).unwrap();
        assert!(ask("ws_x").is_err());
        std::fs::write(f.store.root().join(file),b"{").unwrap();
        assert_eq!(ask("ws_x").unwrap_err(),"The saved record could not be read.");
    }
}
