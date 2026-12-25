//! The paired browser's remaining Team, setup, skills, sessions and pet
//! reads/actions. The host supplies its own profile and current folder.
//! DeskHost has already checked the paired browser and desk_access, and its
//! request worker calls these functions. A browser supplies no store path.
use crate::{
    bot_spec::PetSource, chat_http::{HttpClient, PlainHttp}, desk_host::DeskValue,
    pet_gallery::{PetGallery, PetFetch, UreqFetch}, pet_library::PetLibrary,
    session_import::{SessionPlaces, OpenCodeRunner, SystemOpenCodeRunner},
    skill_library::{SkillLibrary, KeptSource, Preview}, store::Store,
};
use serde_json::{Value,json};
use std::path::{Path,PathBuf};

pub const CHANNELS:&[&str]=&["teammates:create","teammates:update","teammates:spend","teammate:setup",
    "skill-library:list","skill-library:preview","session-import:list","pets:list","pets:sheet","pets:thumbnail"];

/// Own the same existing clients/readers for successive calls. No service
/// is reached and no files are made when a host constructs this adapter.
pub struct TeamExtras {
    store: Store,
    home: Option<PathBuf>,
    places: Option<SessionPlaces>,
    sessions: Box<dyn OpenCodeRunner+Send+Sync>,
    skills: SkillLibrary,
    pets: PetGallery,
}
impl TeamExtras {
    pub fn new(store: Store)->Self {
        let home=std::env::var_os("HOME").or_else(||std::env::var_os("USERPROFILE")).map(PathBuf::from);
        Self::with(store,home,SessionPlaces::from_env(),Box::new(SystemOpenCodeRunner),Box::new(PlainHttp::new()),Box::new(UreqFetch))
    }
    pub fn with(store:Store,home:Option<PathBuf>,places:Option<SessionPlaces>,sessions:Box<dyn OpenCodeRunner+Send+Sync>,http:Box<dyn HttpClient>,pet_fetch:Box<dyn PetFetch>)->Self {
        let skills=SkillLibrary::for_store(&store,http);
        let root=store.root();
        let library=PetLibrary::new(root.join("pets"),root.join("pets-bundled"),home.as_ref().map(|p|p.join(".codex/pets")),None);
        let pets=PetGallery::new(library,root.join("pets-cache"),pet_fetch,Box::new(crate::pull_requests::now_ms));
        Self{store,home,places,sessions,skills,pets}
    }
    pub fn answer(&self,workspace:Option<&Path>,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
        if !CHANNELS.contains(&channel){return Err("Locust on your computer does not know that call.".into());}
        let value=match channel {
            "teammates:create"|"teammates:update"=>edit(&self.store,channel=="teammates:create",args)?,
            "teammates:spend" if args.is_empty()=>spend(&self.store).unwrap_or_else(|_|reject("TEAMMATES_UNAVAILABLE","What your teammates spent could not be read.")),
            "teammate:setup"=>self.setup(workspace,args).unwrap_or_else(|why|no(&why)),
            "skill-library:list" if args.is_empty()=>self.kept_skills().map(|sources|ok(json!({"sources":sources}))).unwrap_or_else(|e|reject("SKILL_LIBRARY_REJECTED",&e)),
            "skill-library:preview"=>self.preview_skill(args).map(ok).unwrap_or_else(|e|reject("SKILL_LIBRARY_REJECTED",&e)),
            "session-import:list" if args.is_empty()=>self.sessions().unwrap_or_else(|_|no("The sessions could not be listed. Nothing was changed; close this and open it again.")),
            "pets:list" if args.is_empty()=>self.list_pets().map(ok).unwrap_or_else(|e|reject("PETS_UNAVAILABLE",&e)),
            "pets:sheet"=>self.pet_sheet(args),
            "pets:thumbnail"=>self.pet_thumbnail(args),
            _=>return Err("That request was rejected.".into()),
        };
        Ok(DeskValue::Json(value))
    }
    // Electron index.ts:5776–5808. Read setup with its real owner and
    // group/last-turn inputs, never a supplied folder or supplied home.
    fn setup(&self,workspace:Option<&Path>,args:&[DeskValue])->Result<Value,String>{
        let refusal=||"This teammate’s setup could not be read. Nothing was changed.".to_owned();
        let [id,rest @ ..]=args else{return Err("That request was rejected.".into());};
        let id=text(id).filter(|id|crate::ledger::safe_id(id)).ok_or("That request was rejected.")?;
        let tip=match rest{[]|[DeskValue::Undefined]=>None,[v]=>Some(text(v).filter(|id|crate::ledger::safe_id(id)).ok_or("That request was rejected.")?),_=>return Err("That request was rejected.".into())};
        let team=crate::people::team_read_only(&self.store).map_err(|_|refusal())?;
        let row=team["teammates"].as_array().into_iter().flatten().find(|r|r["teammateId"]==id).ok_or("That teammate is no longer on the team.")?;
        if row.get("folder").is_some_and(|v|!v.is_null() && crate::native::teammate_folder(v).is_none()){return Err(refusal());}
        let folder=workspace.filter(|p|p.is_absolute()&&p.is_dir()).ok_or_else(refusal)?;
        let home=self.home.as_deref().ok_or_else(refusal)?;
        // Existing setup reader treats unavailable optional inputs as zero;
        // reject a damaged persisted counter's source before drawing it.
        crate::people::memories_read_only(&self.store).map_err(|_|refusal())?;
        crate::teammate_skills::desk_index(&self.store).map_err(|_|refusal())?;
        crate::tune_lesson_store::list_checked(&self.store,Some(id)).map_err(|_|refusal())?;
        self.kept_skills().map_err(|_|refusal())?;
        if tip.is_some(){crate::groups::load_groups(&self.store).map_err(|_|refusal())?;}
        let setup=crate::teammate_setup::read_teammate_setup_in_conversation(&self.store,home,folder,id,tip).map_err(|_|refusal())?;
        Ok(ok(public_setup(setup)))
    }
    fn kept_skills(&self)->Result<Vec<Value>,String>{
        let path=self.store.check(&self.store.root().join("skill-library/library.json")).map_err(|_|"Locust could not read the kept skills.")?;
        if !path.starts_with(self.store.root()){return Err("Locust could not read the kept skills.".into());}
        self.skills.list_checked().map(|sources|sources.into_iter().map(public_kept).collect())
    }
    fn preview_skill(&self,args:&[DeskValue])->Result<Value,String>{
        let [link]=args else{return Err("Locust could not look at that repository.".into());};
        let link=text(link).ok_or("Locust could not look at that repository.")?;
        self.kept_skills()?;
        self.skills.preview(link).map(public_preview)
    }
    // Electron index.ts:5386–5412. The existing reader does recovery and
    // deduplication, and only the runtime/id/title/folder metadata is public.
    fn sessions(&self)->Result<Value,String>{
        let places=self.places.as_ref().ok_or("No session folders.")?;
        let prior=crate::desk_reads::profile_json(&self.store,"terminal-imports.json")?;
        if prior.is_some_and(|v|!v.is_object()){return Err("The saved imports could not be read.".into());}
        let (rows,warnings)=crate::session_import::list_all_for_window(&self.store,places,self.sessions.as_ref(),None);
        let sessions:Vec<_>=rows.into_iter().map(|r|{
            let mut v=json!({"runtime":r.runtime.as_str(),"sessionId":r.session_id,"title":r.title,"cwd":r.cwd,
                "folderName":r.folder_name,"updatedAt":r.updated_at,"bytes":r.bytes,"openNow":r.open_now});
            if r.folder_missing{v["folderMissing"]=json!(true);}v
        }).collect();
        Ok(json!({"ok":true,"warnings":warnings,"sessions":sessions}))
    }
    fn list_pets(&self)->Result<Value,String>{
        let library=&self.pets.library;
        let bad=||"The pets on this computer could not be read.".to_owned();
        for root in [&library.installed_root,&library.bundled_root]{
            let checked=self.store.check(root).map_err(|_|bad())?;
            if !checked.starts_with(self.store.root()){return Err(bad());}
            checked_dir(root).map_err(|_|bad())?;
        }
        if let Some(root)=&library.codex_root{checked_dir(root).map_err(|_|bad())?;}
        let removed=self.store.check(&library.removed_file).map_err(|_|bad())?;
        if !removed.starts_with(self.store.root()){return Err(bad());}
        // Only missing is an empty removal register. A damaged one must not
        // re-offer every removed pet.
        match std::fs::symlink_metadata(&library.removed_file){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
            Ok(m) if m.is_file()&&m.len()<=1024*1024=>{
                let bytes=std::fs::read(&library.removed_file).map_err(|_|bad())?;
                if bytes.len()>1024*1024{return Err(bad());}
                let v:Value=serde_json::from_slice(&bytes).map_err(|_|bad())?;
                if v["schemaVersion"]!=1||!v["ids"].is_array(){return Err(bad());}
            }
            _=>return Err(bad()),
        }
        Ok(json!({"pets":library.list().into_iter().map(|p|json!({"source":source_word(p.source),"id":p.id,"displayName":p.display_name,"description":p.description,"rows":p.rows})).collect::<Vec<_>>(),
            "removed":library.removed_picks()}))
    }
    fn pet_sheet(&self,args:&[DeskValue])->Value{
        let refused=||reject("REFUSED","That request was rejected.");
        let [source,id]=args else{return refused();};
        let source=match text(source){Some("bundled")=>PetSource::Bundled,Some("gallery")=>PetSource::Gallery,Some("codex")=>PetSource::Codex,_=>return refused()};
        let Some(id)=text(id).filter(|id|crate::bot_spec::is_pet_id(id)) else{return refused()};
        let root=match source {PetSource::Bundled=>Some(&self.pets.library.bundled_root),PetSource::Gallery=>Some(&self.pets.library.installed_root),PetSource::Codex=>self.pets.library.codex_root.as_ref()};
        if root.is_none() || source!=PetSource::Codex && !root.is_some_and(|path|self.store.check(path).is_ok_and(|real|real.starts_with(self.store.root()))) {
            return reject("PETS_UNAVAILABLE","That pet could not be read.");
        }
        self.pets.library.sheet(source,id).map(|(bytes,rows)|ok(json!({"bytes":DeskValue::Bytes(bytes).to_json_lossy(),"rows":rows}))).unwrap_or_else(|e|reject("PETS_UNAVAILABLE",&e))
    }
    fn pet_thumbnail(&self,args:&[DeskValue])->Value{
        let [id]=args else{return reject("REFUSED","That request was rejected.");};
        let Some(id)=text(id) else{return reject("REFUSED","That request was rejected.");};
        if !crate::bot_spec::is_pet_id(id)||!crate::pet_library::is_pet_pick(id){return reject("PETS_UNAVAILABLE",crate::pet_library::NOT_OFFERED);}
        let cache=self.store.root().join("pets-cache");
        let thumbs=cache.join("thumbnails");
        let kept=thumbs.join(format!("{id}.webp"));
        let gallery=cache.join("gallery.json");
        let safe_cache= [&cache,&thumbs,&kept,&gallery].iter().all(|path|self.store.check(path).is_ok_and(|real|real.starts_with(self.store.root())))
            && checked_dir(&cache).is_ok() && checked_dir(&thumbs).is_ok()
            && plain_or_absent(&gallery,crate::pet_library::CATALOG_JSON_MAX)
            && plain_or_absent(&kept,crate::pet_library::PET_THUMBNAIL_MAX);
        if !safe_cache{return reject("PETS_UNAVAILABLE","That pet’s picture could not be read.");}
        self.pets.thumbnail(id).map(|data_url|ok(json!({"dataUrl":data_url}))).unwrap_or_else(|e|reject("PETS_UNAVAILABLE",&e))
    }
}
fn plain_or_absent(path:&Path,max:u64)->bool{
    match std::fs::symlink_metadata(path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>true,
        Ok(m)=>m.is_file()&&m.len()<=max,
        _=>false,
    }
}
fn checked_dir(root:&Path)->std::io::Result<()>{
    match std::fs::symlink_metadata(root){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),
        Ok(m) if m.is_dir()=>{std::fs::read_dir(root)?;Ok(())},
        Err(e)=>Err(e),
        _=>Err(std::io::Error::other("Not a plain directory.")),
    }
}
fn source_word(source:PetSource)->&'static str{match source{PetSource::Bundled=>"bundled",PetSource::Codex=>"codex",PetSource::Gallery=>"gallery"}}
fn text(value:&DeskValue)->Option<&str>{match value{DeskValue::Json(Value::String(s))=>Some(s),_=>None}}
fn ok(data:Value)->Value{json!({"ok":true,"data":data})}
fn no(message:&str)->Value{json!({"ok":false,"message":message})}
fn reject(code:&str,message:&str)->Value{json!({"ok":false,"error":{"code":code,"message":crate::secrets::redact_secrets(message)}})}
fn teammate_no(message:&str)->Value{reject("TEAMMATE_REJECTED",message)}

/// Electron index.ts:7341–7398; preserve only the input fields this browser
/// may change. Protected fields are never forwarded through a whole record.
/// Route validates the existing organization policy before the atomic
/// store edit, not after a teammate was already created.
fn edit(store:&Store,create:bool,args:&[DeskValue])->Result<Value,String>{
    let refusal=if create{"That teammate could not be created. Check the name, hue and role."}
        else{"That teammate could not be updated. Check the name, hue and role."};
    let rejected=||teammate_no(refusal);
    let [DeskValue::Json(Value::Object(input))]=args else{return Ok(rejected());};
    let allowed=["name","hue","role","roleTitle","worktree","avatar","instructions","voice","route"];
    if input.keys().any(|k|!(allowed.contains(&k.as_str())||create&&k=="starters"||!create&&k=="teammateId")){
        return Ok(teammate_no(crate::desk::WINDOW_ONLY_SAYS));
    }
    let mut patch=Value::Object(input.clone());
    if let Some(route)=input.get("route"){
        if route.is_null(){patch.as_object_mut().unwrap().remove("route");}
        else {
            let Some(fields)=route.as_object() else{return Ok(rejected());};
            if !crate::people::is_teammate_route(route) || fields.keys().any(|k|!["runtime","model","mode","account","effort"].contains(&k.as_str())){return Ok(rejected());}
            if route["mode"]=="auto"{return Ok(teammate_no(crate::desk::WINDOW_ONLY_SAYS));}
            let policy=crate::org_policy::current();
            if let Some(why)=crate::org_policy::turn_refusal(Some(&policy),route["runtime"].as_str().unwrap_or(""),route["model"].as_str(),route["mode"].as_str().unwrap_or(""),false,route.get("account").is_some()){
                return Ok(teammate_no(&why));
            }
        }
    }
    // Read before mutate: an unreadable profile isn't a new roster.
    if crate::people::team_read_only(store).is_err(){
        return Ok(teammate_no(if create{"Your teammates file could not be read, so no teammate can be added until it reads again. Nothing was changed."}else{refusal}));
    }
    let landed=if create{
        match crate::people::save_teammate_id(store,patch){
            Ok(id)=>{
                let roster=crate::people::team_read_only(store).map_err(|_|"The teammate may have been created. Read the roster before trying again.")?;
                roster["teammates"].as_array().into_iter().flatten().find(|r|r["teammateId"]==id).cloned()
                    .ok_or_else(||"The teammate may have been created. Read the roster before trying again.".to_owned())
            }
            Err(e)=>Err(e),
        }
    } else {crate::people::update_teammate(store,patch)};
    match landed{
        Ok(row)=>{
            let Some(mut shown)=crate::people::parsed_teammate(&row) else{return Err("The teammate was saved but its answer could not be read. Read the roster before trying again.".into());};
            if let Some(route)=shown.get_mut("route").and_then(Value::as_object_mut){route.retain(|k,_|["runtime","model","mode","account","effort"].contains(&k.as_str()));}
            let shown=crate::people::managed_teammate(&shown,Some(&crate::org_policy::current()));
            Ok(ok(json!({"teammate":shown})))
        }
        Err(e) if e.starts_with("Another teammate is already called")||e.contains("Set by your organization")=>Ok(teammate_no(&e)),
        Err(e) if e.starts_with("The teammate may have been created")=>Err(e),
        Err(_)=>Ok(rejected()),
    }
}

fn spend(store:&Store)->Result<Value,String>{
    let (mut owners,_)=crate::people::presentation_owners(store)?;
    let team=crate::people::team_read_only(store)?;
    let known:std::collections::HashSet<String>=team["teammates"].as_array().into_iter().flatten()
        .filter_map(crate::people::parsed_teammate)
        .filter_map(|row|row["teammateId"].as_str().map(str::to_owned)).collect();
    owners.retain(|_,owner|known.contains(owner));
    let turns=crate::usage_ledger::usage_turns_by_mission_readable(store)?;
    let now=chrono::Local::now().to_rfc3339();
    let month=crate::spend::month_of(&now).ok_or("The month could not be read.")?;
    let ids:std::collections::BTreeSet<_>=owners.values().collect();
    let mut by=serde_json::Map::new();
    for id in ids{
        let owns=|mission:&str|owners.get(mission)==Some(id);
        let total=crate::spend::spent_by(&turns,&month,owns);
        let premium=turns.iter().filter(|t|crate::spend::month_of(&t.at).as_deref()==Some(&month)&&owns(&t.conversation))
            .filter_map(|t|t.premium_requests).reduce(|a,b|a+b);
        let mut v=serde_json::Map::new();
        if let Some(n)=total.usd{v.insert("usd".into(),json!(n));}
        if let Some(n)=total.unpriced_runs{v.insert("unpricedRuns".into(),json!(n));}
        if let Some(n)=premium{v.insert("premiumRequests".into(),json!(n));}
        if !v.is_empty(){by.insert(id.clone(),Value::Object(v));}
    }
    Ok(ok(json!({"byTeammate":by})))
}
fn public_kept(s:KeptSource)->Value{
    json!({"source":s.source,"ref":s.reference,"sha":s.sha,"keptAt":s.kept_at,"skills":s.skills.into_iter().map(|k|json!({"name":k.name,"files":k.files,"bytes":k.bytes,"runs":k.runs})).collect::<Vec<_>>()})
}
fn public_preview(p:Preview)->Value{
    let mut v=json!({"source":p.source,"ref":p.reference,"sha":p.sha,"partial":p.partial,"skills":p.skills.into_iter().map(|s|{
        let mut v=json!({"name":s.name,"folder":s.folder,"bytes":s.bytes,"files":s.files.into_iter().map(|f|json!({"path":f.path,"bytes":f.bytes,"runs":f.runs})).collect::<Vec<_>>()});
        for (k,item) in [("description",s.description),("held",s.held),("keptAt",s.kept_at)]{if let Some(s)=item{v[k]=json!(s);}}v
    }).collect::<Vec<_>>()});
    if let Some(path)=p.path{v["path"]=json!(path);}v
}
fn public_setup(s:crate::teammate_setup::TeammateSetup)->Value{
    use crate::teammate_setup::FolderKind;
    let mut v=json!({"teammateId":s.teammate_id,"folder":{"name":s.folder.name,"kind":match s.folder.kind{FolderKind::Project=>"project",FolderKind::Own=>"own",FolderKind::Worktree=>"worktree"}},
        "instructions":s.instructions,"aboutYou":s.about_you,"memory":{"on":s.memory.on,"count":s.memory.count},"lessons":s.lessons});
    if let Some(m)=s.locust_md{v["locustMd"]=json!({"lines":m.lines,"truncated":m.truncated});}
    if let Some(f)=s.runtime_file{let mut raw=json!({"name":f.name});if let Some(n)=f.lines{raw["lines"]=json!(n);}v["runtimeFile"]=raw;}
    if let Some(g)=s.group{v["group"]=json!({"name":g.name,"characters":g.characters});}
    if let Some(k)=s.skills{let mut personal=json!({"count":k.personal.count,"lent":k.personal.lent});if k.personal.found_itself{personal["foundItself"]=json!(true);}
        let mut raw=json!({"own":k.own,"project":k.project,"personal":personal,"library":k.library});if !k.project_folders.is_empty(){raw["projectFolders"]=json!(k.project_folders);}v["skills"]=raw;}
    if let Some(c)=s.connectors{v["connectors"]=json!(c);}
    if let Some(t)=s.last_turn{let mut raw=json!({});if let Some(x)=t.version{raw["version"]=json!(x);}
        for (k,x) in [("tools",t.tools),("skills",t.skills),("mcpServers",t.mcp_servers),("agents",t.agents)]{if let Some(x)=x{raw[k]=json!(x);}}v["lastTurn"]=raw;}
    v
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::chat_http::{HttpRequest,HttpResponse};
    use crate::pet_gallery::PetResponse;
    use std::sync::{Arc,Mutex,atomic::{AtomicUsize,Ordering}};
    struct Temp(PathBuf);
    impl Drop for Temp{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    fn fixture()->(Temp,Store,PathBuf,PathBuf){
        let t=Temp(std::env::temp_dir().join(format!("locust-team-extra-{}",crate::invariants::unique_nanos())));
        let work=t.0.join("project");let home=t.0.join("home");
        for path in [&work,&home]{std::fs::create_dir_all(path).unwrap();}
        let store=Store::with_codex(t.0.join("native"),t.0.join("electron"),vec![]).unwrap();std::fs::create_dir_all(store.root()).unwrap();
        (t,store,work,home)
    }
    struct NoPets;
    impl PetFetch for NoPets{fn get(&self,_:&str)->Result<PetResponse,()>{panic!("no network")}}
    struct Sessions(Arc<AtomicUsize>);
    impl OpenCodeRunner for Sessions{fn run_opencode(&self,_:&[&str])->Result<Option<String>,String>{self.0.fetch_add(1,Ordering::SeqCst);Ok(None)}}
    #[derive(Default)]
    struct Http(Mutex<Vec<String>>);
    impl HttpClient for Arc<Http>{
        fn send(&self,r:HttpRequest)->Result<HttpResponse,String>{
            assert_eq!(r.method,"GET");assert!(r.body.is_none());
            assert!(!r.headers.iter().any(|(key,_)|key.eq_ignore_ascii_case("authorization")));
            self.0.lock().unwrap().push(r.url.clone());
            let sha="a".repeat(40);let content="---\ndescription: Read the tests\n---\nbody";
            let body=match r.url.as_str(){
                "https://api.github.com/repos/fixture/project"=>json!({"full_name":"fixture/project","private":false,"default_branch":"main"}).to_string(),
                "https://api.github.com/repos/fixture/project/commits/main"=>json!({"sha":sha}).to_string(),
                url if url==format!("https://api.github.com/repos/fixture/project/git/trees/{sha}?recursive=1")=>json!({"tree":[{"path":"skills/read/SKILL.md","mode":"100644","type":"blob","sha":crate::skill_library::git_blob_id(content.as_bytes()),"size":content.len()}],"truncated":false}).to_string(),
                url if url==format!("https://raw.githubusercontent.com/fixture/project/{sha}/skills/read/SKILL.md")=>content.into(),
                _=>panic!("unexpected request"),
            };
            Ok(HttpResponse{status:200,headers:vec![],body:body.into_bytes()})
        }
    }
    fn handlers(store:&Store,home:&Path)->(Box<TeamExtras>,Arc<Http>,Arc<AtomicUsize>){
        let http=Arc::new(Http::default());let calls=Arc::new(AtomicUsize::new(0));
        let places=SessionPlaces{claude_home:home.join(".claude"),codex_home:home.join(".codex"),cursor_home:Some(home.join(".cursor"))};
        let s=TeamExtras::with(store.clone(),Some(home.to_owned()),Some(places),Box::new(Sessions(calls.clone())),Box::new(http.clone()),Box::new(NoPets));
        (Box::new(s),http,calls)
    }
    fn call(s:&TeamExtras,work:&Path,ch:&str,args:Vec<Value>)->Value{
        s.answer(Some(work),ch,&args.into_iter().map(DeskValue::Json).collect::<Vec<_>>()).unwrap().to_json_lossy()
    }
    struct Policy;
    impl Policy{fn empty()->Self{crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState{path:"fixture".into(),present:false,policy:serde_json::Map::new(),error:None}));Self}}
    impl Drop for Policy{fn drop(&mut self){crate::org_policy::use_policy_on_this_thread(None);}}
    #[test]
    fn job220_d3_create_update_preserve_protected_fields_and_refuse_auto(){
        let(_t,store,work,home)=fixture();let _policy=Policy::empty();
        let (s,_,_)=handlers(&store,&home);
        let create=json!({"name":"Fixture","hue":crate::native::HUES[0],"role":crate::native::ROLES[0],"route":{"runtime":"codex","model":"account-default","mode":"ask"}});
        for (key,value) in [("monthlyLimitUsd",json!(100)),("connectors",json!(["private"])),("ownBrowser",json!(true)),("folder",json!(work))]{
            let mut bad=create.clone();bad[key]=value;
            assert_eq!(call(&s,&work,"teammates:create",vec![bad])["ok"],false);
            assert!(!store.root().join("teammates.json").exists());
        }
        let mut auto=create.clone();auto["route"]["mode"]=json!("auto");
        assert_eq!(call(&s,&work,"teammates:create",vec![auto])["ok"],false);
        assert!(!store.root().join("teammates.json").exists());
        let added=call(&s,&work,"teammates:create",vec![create.clone()]);
        assert_eq!(added["ok"],true);let who=added["data"]["teammate"]["teammateId"].as_str().unwrap().to_owned();
        assert_eq!(added["data"]["teammate"]["route"],create["route"]);
        let mut file=crate::people::team(&store).unwrap();let row=&mut file["teammates"][0];
        row["monthlyLimitUsd"]=json!(10);row["ownBrowser"]=json!(true);row["connectors"]=json!(["private"]);store.save_json("teammates.json",&file).unwrap();
        let patch=json!({"teammateId":who,"name":"Renamed","role":create["role"],"hue":create["hue"],"avatar":added["data"]["teammate"]["avatar"]});
        let mut bad=patch.clone();bad["monthlyLimitUsd"]=Value::Null;
        let before=std::fs::read(store.root().join("teammates.json")).unwrap();
        assert_eq!(call(&s,&work,"teammates:update",vec![bad])["ok"],false);
        assert_eq!(std::fs::read(store.root().join("teammates.json")).unwrap(),before);
        let updated=call(&s,&work,"teammates:update",vec![patch]);
        assert_eq!(updated["data"]["teammate"]["name"],"Renamed");
        let raw=crate::people::team(&store).unwrap();
        assert_eq!(raw["teammates"][0]["monthlyLimitUsd"],10);
        assert_eq!(raw["teammates"][0]["ownBrowser"],true);assert_eq!(raw["teammates"][0]["connectors"],json!(["private"]));
        assert_eq!(raw["teammates"][0]["route"],create["route"]);
        assert_eq!(call(&s,&work,"teammates:create",vec![json!({"name":"Renamed","hue":create["hue"],"role":create["role"]})])["ok"],false);
    }
    #[test]
    fn job220_d3_organization_route_refusal_precedes_create_and_damaged_profile_is_not_empty(){
        let(_t,store,work,home)=fixture();let _policy=Policy::empty();
        crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState{path:"fixture".into(),present:true,policy:json!({"allowedAgents":["claude"]}).as_object().unwrap().clone(),error:None}));
        let (s,_,_)=handlers(&store,&home);
        let request=json!({"name":"Fixture","hue":crate::native::HUES[0],"role":crate::native::ROLES[0],"route":{"runtime":"codex","model":"account-default","mode":"ask"}});
        assert_eq!(call(&s,&work,"teammates:create",vec![request.clone()])["ok"],false);
        assert!(!store.root().join("teammates.json").exists());
        let _policy2=Policy::empty();
        std::fs::write(store.root().join("teammates.json"),"{broken").unwrap();
        let answer=call(&s,&work,"teammates:create",vec![request]);
        assert_eq!(answer["ok"],false);assert!(answer["error"]["message"].as_str().unwrap().contains("file could not be read"));
        assert_eq!(std::fs::read_to_string(store.root().join("teammates.json")).unwrap(),"{broken");
    }
    #[test]
    fn job220_d3_spend_uses_each_missions_owner_not_its_conversation_anchor(){
        let(_t,store,work,home)=fixture();let(s,_,_)=handlers(&store,&home);
        let team:Vec<_>=["tm_first","tm_second"].iter().map(|id|json!({"teammateId":id,"name":id,"hue":crate::native::HUES[0],"role":crate::native::ROLES[0],"createdAt":"2026-01-01T00:00:00Z"})).collect();
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":team,"missionOwners":{"m_first":"tm_first","m_second":"tm_second","m_removed":"tm_removed"}})).unwrap();
        let dir=store.ledger_dir().unwrap();std::fs::create_dir_all(&dir).unwrap();let at=chrono::Utc::now().to_rfc3339();
        for (id,usd) in [("m_first",2),("m_second",3),("m_removed",9)]{
            let mut metadata=json!({"missionId":id,"prompt":"Fixture","runtime":"opencode","model":"fixture","createdAt":at});
            if id=="m_second"{metadata["continuesFrom"]=json!({"missionId":"m_first"});}
            let created=json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"metadata":metadata});
            let done=json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":2,"event":{"type":"run.completed","occurredAt":at,"payload":{"usage":{"usd":usd,"premiumRequests":1,"inputTokens":10}}}});
            std::fs::write(dir.join(format!("{id}.jsonl")),format!("{created}\n{done}\n")).unwrap();
        }
        assert_eq!(call(&s,&work,"teammates:spend",vec![]),ok(json!({"byTeammate":{"tm_first":{"usd":2.0,"premiumRequests":1.0},"tm_second":{"usd":3.0,"premiumRequests":1.0}}})));
        #[cfg(unix)]{
            let outside=home.join("outside-ledger");std::fs::create_dir(&outside).unwrap();
            std::fs::create_dir_all(store.electron()).unwrap();
            let alias=store.electron().join("mission-ledger");
            std::os::unix::fs::symlink(&outside,&alias).unwrap();
            assert_eq!(call(&s,&work,"teammates:spend",vec![])["ok"],false);
            std::fs::remove_file(alias).unwrap();
        }
        std::fs::write(dir.join("m_bad.jsonl"),"not a ledger").unwrap();
        assert_eq!(call(&s,&work,"teammates:spend",vec![])["ok"],false);
    }
    #[test]
    fn job220_d3_skill_preview_only_uses_checked_public_git_reader_and_list_unknown_is_refused(){
        let(_t,store,work,home)=fixture();let(s,http,_)=handlers(&store,&home);
        assert_eq!(call(&s,&work,"skill-library:list",vec![]),ok(json!({"sources":[]})));
        assert_eq!(call(&s,&work,"skill-library:preview",vec![json!("https://example.invalid/fixture/project")])["ok"],false);
        assert!(http.0.lock().unwrap().is_empty());
        let preview=call(&s,&work,"skill-library:preview",vec![json!("fixture/project")]);
        assert_eq!(preview["ok"],true);assert_eq!(preview["data"]["skills"][0]["description"],"Read the tests");
        assert_eq!(preview["data"]["ref"],"main");assert!(preview["data"]["skills"][0]["files"][0]["path"].is_string());
        assert_eq!(http.0.lock().unwrap().len(),4);
        std::fs::create_dir_all(store.root().join("skill-library")).unwrap();std::fs::write(store.root().join("skill-library/library.json"),"{broken").unwrap();
        assert_eq!(call(&s,&work,"skill-library:list",vec![])["ok"],false);
        assert_eq!(call(&s,&work,"skill-library:preview",vec![json!("fixture/project")])["ok"],false);
        assert_eq!(http.0.lock().unwrap().len(),4);
    }
    #[test]
    fn job220_d3_session_list_delegates_to_the_existing_local_runner_and_refuses_a_corrupt_import_register(){
        let(_t,store,work,home)=fixture();let(s,_,calls)=handlers(&store,&home);
        let answer=call(&s,&work,"session-import:list",vec![]);
        assert_eq!(answer["ok"],true);assert_eq!(answer["sessions"],json!([]));
        let count=calls.load(Ordering::SeqCst);assert!(count>0);
        std::fs::write(store.root().join("terminal-imports.json"),"{broken").unwrap();
        assert_eq!(call(&s,&work,"session-import:list",vec![])["ok"],false);
        assert_eq!(calls.load(Ordering::SeqCst),count);
    }
    #[test]
    fn job220_d3_pets_list_and_sheet_use_the_host_library_and_refuse_unknown_removed_register(){
        let(_t,store,work,home)=fixture();let(s,_,_)=handlers(&store,&home);
        let dir=store.root().join("pets/macintosh");std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pet.json"),json!({"id":"macintosh","displayName":"Fixture pet","spritesheetPath":"spritesheet.webp"}).to_string()).unwrap();
        let mut bytes=vec![0u8;64];bytes[..4].copy_from_slice(b"RIFF");bytes[4..8].copy_from_slice(&56u32.to_le_bytes());
        bytes[8..12].copy_from_slice(b"WEBP");bytes[12..16].copy_from_slice(b"VP8L");bytes[16..20].copy_from_slice(&44u32.to_le_bytes());bytes[20]=0x2f;
        let bits:u32=1535|(1871<<14)|(1<<28);bytes[21..25].copy_from_slice(&bits.to_le_bytes());std::fs::write(dir.join("spritesheet.webp"),&bytes).unwrap();
        assert_eq!(call(&s,&work,"pets:list",vec![])["data"]["pets"][0]["id"],"macintosh");
        let sheet=call(&s,&work,"pets:sheet",vec![json!("gallery"),json!("macintosh")]);
        assert_eq!(sheet["ok"],true);assert_eq!(sheet["data"]["rows"],9);assert_eq!(sheet["data"]["bytes"],DeskValue::Bytes(bytes.clone()).to_json_lossy());
        assert_eq!(call(&s,&work,"pets:sheet",vec![json!("gallery"),json!("../macintosh")])["error"]["code"],"REFUSED");
        let thumbs=store.root().join("pets-cache/thumbnails");std::fs::create_dir_all(&thumbs).unwrap();std::fs::write(thumbs.join("macintosh.webp"),&bytes).unwrap();
        assert_eq!(call(&s,&work,"pets:thumbnail",vec![json!("macintosh")])["data"]["dataUrl"],crate::pet_gallery::data_url(&bytes));
        assert_eq!(call(&s,&work,"pets:thumbnail",vec![json!("../macintosh")])["ok"],false);
        std::fs::write(store.root().join("pets-removed.json"),"{broken").unwrap();
        assert_eq!(call(&s,&work,"pets:list",vec![])["ok"],false);
    }
    #[cfg(unix)]
    #[test]
    fn job220_d3_thumbnail_never_uses_a_link_inside_its_cache(){
        let(_t,store,work,home)=fixture();let(s,_,_)=handlers(&store,&home);
        let thumbs=store.root().join("pets-cache/thumbnails");std::fs::create_dir_all(&thumbs).unwrap();
        let outside=home.join("private");std::fs::write(&outside,"private bytes").unwrap();
        std::os::unix::fs::symlink(&outside,thumbs.join("macintosh.webp")).unwrap();
        assert_eq!(call(&s,&work,"pets:thumbnail",vec![json!("macintosh")])["ok"],false);
        assert_eq!(std::fs::read_to_string(outside).unwrap(),"private bytes");
    }
    #[test]
    fn job220_d3_setup_is_for_the_known_teammate_and_does_not_return_instructions(){
        let(_t,store,work,home)=fixture();let _policy=Policy::empty();let(s,_,_)=handlers(&store,&home);
        let create=json!({"name":"Fixture","hue":crate::native::HUES[0],"role":crate::native::ROLES[0],"instructions":"Private starting instructions","route":{"runtime":"codex","model":"account-default","mode":"ask"}});
        let added=call(&s,&work,"teammates:create",vec![create]);
        let id=added["data"]["teammate"]["teammateId"].as_str().unwrap();
        let setup=call(&s,&work,"teammate:setup",vec![json!(id)]);
        assert_eq!(setup["ok"],true);assert_eq!(setup["data"]["teammateId"],id);
        assert_eq!(setup["data"]["instructions"],29);assert!(!setup.to_string().contains("Private starting instructions"));
        assert_eq!(call(&s,&work,"teammate:setup",vec![json!("tm_unknown")])["ok"],false);
        std::fs::write(store.root().join("memories.json"),"{broken").unwrap();
        assert_eq!(call(&s,&work,"teammate:setup",vec![json!(id)])["ok"],false);
    }
}
