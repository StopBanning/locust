//! The paired browser sees the same public answers as the desktop window
//! (Electron main/index.ts and main/desk-host.ts, 3f8b2e0b2). The window
//! publishes a small authority receipt; reads of files and history run on
//! the link's call thread, never on Rune's window thread. No new poller.
use super::*;
use locust_core::{desk_host::{DeskHandler, DeskValue}, engine_api::PresentationReads, store::Store};
use serde_json::{Value, json};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc,Mutex}};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    root: PathBuf,
    electron: PathBuf,
    workspace: Option<PathBuf>,
    made: bool,
}

#[derive(Default)]
pub(super) struct View {
    scope: Option<Scope>,
    generation: u64,
    engine: Option<Arc<PresentationReads>>,
    held: HashMap<&'static str, DeskValue>,
    #[cfg(test)]
    pub(super) before_read: Option<Arc<dyn Fn(&str)+Send+Sync>>,
}
pub(super) type Shared = Arc<Mutex<View>>;

const LOCAL: &[&str] = &[
    "app:info", "keychain:asking", "login-item:get", "keep-running:get", "stay-awake:get", "scout:state",
    "runtime-discovery:get", "models:list", "queued-messages:read", "agent-accounts:call",
];
const HISTORY: &[&str] = &["mission-history:list", "mission-history:read"];
const CHANGED: &str = "The folder or profile changed. Open Locust there again.";
const NOT_KNOWN: &str = "Locust on your computer has not read that yet.";
fn value(v: Value) -> DeskValue { DeskValue::Json(v) }
fn fail(code: &str, message: &str) -> DeskValue { value(json!({"ok":false,"error":{"code":code,"message":message}})) }

/// Called by the existing desk publisher, which runs only when a link is
/// held; even readers in a different paired browser use this exact scope.
/// It does not inspect a folder, model catalogue, account or ledger here.
pub(super) fn publish(s: &State, shared: &Shared) {
    let scope = s.data.as_ref().map(|store| Scope {
        root: store.root().into(), electron: store.electron().into(),
        workspace: s.home.folder_path.as_deref().filter(|p| !p.is_empty()).map(PathBuf::from),
        made: s.home.folder_invented,
    });
    let engine = if (locust_core::engine_api::shared()||s.engine_presentation_poll) && !s.engine_presentation_known { None }
        else { crate::drawn_engine_presentation(s) };
    let mut held = HashMap::from([
        ("keychain:asking", value(json!({"asking":s.keychain_asking}))),
        ("login-item:get", value(json!({"openAtLogin":s.settings_panel.login_item.open_at_login,"available":s.settings_panel.login_item.available}))),
    ]);
    if let Some(scout) = &s.scout.state { held.insert("scout:state", value(scout.to_json())); }
    let mut view = shared.lock().unwrap_or_else(|e|e.into_inner());
    if view.scope != scope { view.generation=view.generation.wrapping_add(1); }
    view.scope=scope;
    view.engine=engine;
    view.held=held;
}

fn owned(view: &View, store: &Store) -> Result<Scope,String> {
    view.scope.clone().filter(|s| s.root==store.root() && s.electron==store.electron())
        .ok_or_else(||CHANGED.into())
}

/// Keep the scope lock out of the work. A delayed old profile/folder
/// answer may never be sent under a newer project's identity.
pub(super) fn in_scope<T>(shared: &Shared, store: &Store, work: impl FnOnce(Option<&Path>,bool,Option<&PresentationReads>,Option<DeskValue>) -> Result<T,String>, channel: &str) -> Result<T,String> {
    let (scope,generation,engine,held) = {
        let view = shared.lock().unwrap_or_else(|e|e.into_inner());
        (owned(&view,store)?,view.generation,view.engine.clone(),view.held.get(channel).cloned())
    };
    #[cfg(test)]
    {
        let hook=shared.lock().unwrap_or_else(|e|e.into_inner()).before_read.clone();
        if let Some(hook)=hook{hook(channel);}
    }
    let answer = work(scope.workspace.as_deref(),scope.made,engine.as_deref(),held);
    let view = shared.lock().unwrap_or_else(|e|e.into_inner());
    if view.generation != generation || owned(&view,store)? != scope { return Err(CHANGED.into()); }
    answer
}

fn read_json(path: &Path) -> Result<Option<Value>,String> {
    use std::io::Read;
    let file=match std::fs::File::open(path) {
        Ok(f)=>f,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(_)=>return Err("The settings could not be read.".into()),
    };
    let mut bytes=Vec::new();
    file.take(1_000_001).read_to_end(&mut bytes).map_err(|_|"The settings could not be read.")?;
    if bytes.len()>1_000_000{return Err("The settings could not be read.".into());}
    serde_json::from_slice(&bytes).map(Some).map_err(|_|"The settings could not be read.".into())
}
fn profile_json(store:&Store,name:&str)->Result<Option<Value>,String>{
    let path=store.check(&store.root().join(name)).map_err(|_|"The settings could not be read.")?;
    if let Some(v)=read_json(&path)? {return Ok(Some(v));}
    read_json(&store.electron().join(name))
}
fn read_switch(store:&Store,name:&str,key:&str)->Result<DeskValue,String>{
    let stored=profile_json(store,name)?;
    let on=match stored {None=>false,Some(v)=>v.as_object().and_then(|v|v.get(key)).and_then(Value::as_bool).ok_or("The setting could not be read.")?};
    Ok(value(json!({(key):on})))
}

/// AppInfo (index.ts:9477–9500): project comes from the window, not a
/// caller-supplied path. The empty-folder check is a worker read.
fn app_info(store:&Store,workspace:Option<&Path>,made:bool)->Result<DeskValue,String>{
    let path=workspace.map(|p|p.to_string_lossy().into_owned()).unwrap_or_default();
    let empty=match workspace {None=>false,Some(p)=>locust_core::folders::checked_holds_nothing_yet(p).ok_or("The project folder could not be read.")?};
    let ledger=store.ledger_dir().map_err(|_|"Local mission history could not be read.")?;
    let policy=locust_core::org_policy::current();
    let mut org=json!({"path":policy.path,"present":policy.present,"policy":policy.policy});
    if let Some(error)=policy.error {org["error"]=json!(error);}
    let arch=match std::env::consts::ARCH {"x86_64"=>"x64","aarch64"=>"arm64",a=>a};
    let mut answer=json!({"name":"Locust","version":env!("CARGO_PKG_VERSION"),"packaged":crate::os_hosts::packaged(),
        "platform":crate::os_hosts::node_platform(),"arch":arch,"organizationPolicy":org,
        "workspaceName":if path.is_empty(){String::new()}else{locust_core::folders::folder_name(&path)},
        "workspacePath":path,"workspaceMade":made,"workspaceEmpty":empty,"ledgerPath":ledger.to_string_lossy()});
    if !path.is_empty() {
        let home=std::env::var("HOME").ok().or_else(||std::env::var("USERPROFILE").ok());
        let system=std::env::var("SystemRoot").ok();
        if let Some(why)=locust_core::thread_view::folder_caution(&path,home.as_deref(),cfg!(windows),system.as_deref()) {answer["workspaceCaution"]=json!(why);}
    }
    Ok(value(answer))
}

fn discovery()->DeskValue {
    use locust_core::agents::{Auth,Probe};
    let Some((at,Ok(rows)))=locust_core::discovery_service::shared().desk_receipt() else {
        return fail("DISCOVERY_FAILED","Local runtime discovery could not complete.");
    };
    let Some(at)=chrono::DateTime::from_timestamp_millis(at as i64) else {return fail("DISCOVERY_FAILED","Local runtime discovery could not complete.");};
    let runtimes:Vec<_>=rows.into_iter().map(|row| {
        let auth=match row.auth {Auth::Authenticated=>"authenticated",Auth::Unauthenticated=>"unauthenticated",Auth::NotApplicable=>"not-applicable",Auth::Unknown=>"unknown"};
        let status=match row.status {Probe::Ready=>"ready",Probe::AuthRequired=>"auth-required",Probe::Unsupported=>"unsupported",Probe::Offline=>"offline",Probe::ProbeFailed|Probe::Unknown=>"probe-failed",Probe::Missing=>"not-installed"};
        let mut r=json!({"id":row.id,"displayName":row.display_name,"installed":row.installed,"version":row.version,"auth":auth,"ready":row.ready,"status":status});
        if let Some(note)=row.unsupported_note {r["unsupportedNote"]=json!(note);}
        if row.through_cli {r["throughCli"]=json!(true);}
        if row.checking {r["checking"]=json!(true);}
        r
    }).collect();
    value(json!({"ok":true,"data":{"checkedAt":at.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"runtimes":runtimes}}))
}

/// The picker has already built this catalogue. Read its complete kept
/// answer, and checked public custom-model stores, rather than launch agents.
fn models(store:&Store)->Result<DeskValue,String>{
    let mut models=locust_core::models::local_as_read();
    if models.is_empty(){return Ok(fail("MODELS_UNAVAILABLE","Models could not be read."));}
    models.extend(locust_core::own_models::for_store(store).catalog().map_err(|_|"Your own models could not be read.")?);
    if let Some(v)=profile_json(store,locust_core::acp_agents::ACP_AGENTS_FILE)?{
        if !v["agents"].is_array(){return Err("Your added agents could not be read.".into());}
        models.extend(locust_core::acp_agents::acp_catalog(&locust_core::acp_agents::parsed_acp_agents(&v)));
    }
    let models=locust_core::org_policy::policy_models(Some(&locust_core::org_policy::current()),models);
    Ok(value(json!({"ok":true,"data":{"models":models,"usageWindows":locust_core::models::catalog_usage_windows()}})))
}

fn accounts(args:&[DeskValue])->Result<DeskValue,String>{
    use locust_core::agent_accounts::{Change,AccountState};
    if !matches!(args,[DeskValue::Json(v)] if v["kind"]=="list") {return Err(locust_core::desk::WINDOW_ONLY_SAYS.into());}
    let read=locust_core::engine_api::api().accounts(Change::Read).map_err(|_|"The added accounts could not be read.")?;
    let rows:Vec<_>=read.accounts.into_iter().map(|a|{
        let state=match a.state{AccountState::New=>"new",AccountState::Waiting=>"waiting",AccountState::Ready=>"ready",AccountState::Failed=>"failed"};
        let mut row=json!({"id":a.id,"runtime":a.agent.as_str(),"name":a.name,"state":state});
        if read.for_new.contains(&a.id){row["forNew"]=json!(true);}
        row
    }).collect();
    Ok(value(json!({"ok":true,"accounts":rows})))
}

fn queue(store:&Store)->Result<DeskValue,String>{
    // The sealed browser knows only Electron's SavedQueuedMessage. Never
    // strip an uncertain/cloud route and then offer it as a local send.
    let rows=crate::composer::queue_store::read_for_desk(store)?;
    if rows.iter().any(|r|r.held.is_some()||r.cloud_runtime.is_some()||r.cloud_after.is_some()||r.wait_for.is_some()){
        return Ok(value(json!({"ok":false,"message":"The queue has messages held on this computer. Open Locust there to review them."})));
    }
    let saved:Value=serde_json::from_str(&crate::composer::queue_store::serialize_queued(&rows)?).map_err(|_|"The queued messages could not be read.")?;
    Ok(value(json!({"ok":true,"rows":saved["rows"]})))
}

fn read_local(store:&Store,workspace:Option<&Path>,made:bool,held:Option<DeskValue>,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
    match channel {
        "app:info"=>app_info(store,workspace,made),
        "runtime-discovery:get"=>Ok(discovery()),
        "models:list"=>models(store),
        "keep-running:get"=>read_switch(store,locust_core::keep_awake::BACKGROUND_FILE,"keepRunning"),
        "stay-awake:get"=>read_switch(store,locust_core::keep_awake::AWAKE_FILE,"stayAwake"),
        "queued-messages:read"=>queue(store),
        "agent-accounts:call"=>accounts(args),
        _=>held.ok_or_else(||NOT_KNOWN.into()),
    }
}

pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared){
    for &channel in LOCAL.iter().chain(HISTORY).chain(locust_core::desk_reads::CHANNELS) {
        let store=store.clone();let shared=shared.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|in_scope(&shared,&store,|workspace,made,engine,held|{
            if HISTORY.contains(&channel){
                // No invented current workspace identity. A History read of
                // one exact mission doesn't require a chosen project.
                if channel=="mission-history:list"&&workspace.is_none(){return Ok(fail("HISTORY_UNAVAILABLE","Local mission history could not be read."));}
                let path=workspace.unwrap_or_else(||Path::new(""));
                return locust_core::desk_history::read(&store,path,engine,channel,args);
            }
            if LOCAL.contains(&channel) {return read_local(&store,workspace,made,held,channel,args);}
            locust_core::desk_reads::read(&store,workspace,channel,args)
        },channel)));
    }
}
