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
    changelog: Option<Arc<DeskValue>>,
    #[cfg(test)]
    pub(super) before_read: Option<Arc<dyn Fn(&str)+Send+Sync>>,
    #[cfg(test)]
    pub(super) action_engine: Option<Arc<dyn locust_core::engine_api::EngineApi>>,
}
pub(super) type Shared = Arc<Mutex<View>>;

const LOCAL: &[&str] = &[
    "app:info", "keychain:asking", "login-item:get", "keep-running:get", "stay-awake:get", "scout:state",
    "runtime-discovery:get", "models:list", "queued-messages:read", "agent-accounts:call",
    "app:changelog", "runtime:setup", "worktrees:list", "compare:reruns", "runtime-artifacts:list",
    "github-issues:ready", "github-issues:remembered", "runtime-updates:read", "away:since", "background:list",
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
    if let Some(away)=&s.home.away {held.insert("away:since",value(json!({"since":away.since})));}
    if let Some(copies)=s.settings_panel.own_copies.as_ref().filter(|c|s.home.folder_path.as_deref()==Some(c.folder.as_str()))
        && engine.is_some(){
        let worktrees:Vec<_>=copies.list.iter().map(|row|{
            let mut v=json!({"teammateId":row.teammate_id,"branch":row.branch,"path":row.path,
                "busy":crate::own_copies::busy(s,&row.teammate_id)});
            if let Some(mate)=s.teammates.iter().find(|m|m.id==row.teammate_id){v["teammateName"]=json!(mate.name);}
            v
        }).collect();
        let mut data=json!({"worktrees":worktrees});if let Some(reason)=&copies.reason{data["reason"]=json!(reason);}
        held.insert("worktrees:list",value(json!({"ok":true,"data":data})));
    }
    if s.compare.reruns.is_some(){
        let progress=s.compare.rerun_progress.lock().unwrap_or_else(|e|e.into_inner());
        let rows:Vec<_>=progress.iter().map(|row|{let mut v=json!({"originId":row.origin_id,"run":row.run,"of":row.of,"step":row.step.as_str()});
            if let Some(id)=&row.compare_id{v["compareId"]=json!(id);}v}).collect();
        held.insert("compare:reruns",value(json!(rows)));
    }
    if s.settings_panel.artifacts_for.is_some(){
        let rows:Vec<_>=s.settings_panel.artifacts.iter().map(|a|{let mut v=json!({"runtime":a.runtime,"kind":a.kind,"name":a.name,"path":a.path.to_string_lossy()});
            if let Some(d)=&a.description{v["description"]=json!(d);}v}).collect();
        held.insert("runtime-artifacts:list",value(json!(rows)));
    }
    if let Some((folder,ready))=&s.issues.ready && Some(folder.as_path())==scope.as_ref().and_then(|s|s.workspace.as_deref()){
        held.insert("github-issues:ready",value(json!(ready)));
    }
    if let Some(at)=&s.agent_updates.state.checked_at{
        use locust_core::agent_updates::Status;
        let agents:Vec<_>=s.agent_updates.state.agents.iter().map(|agent|{
            let status=match &agent.status{
                Status::Current=>json!({"kind":"current"}),
                Status::Waiting{version,why}=>json!({"kind":"waiting","version":version,"why":why.as_str()}),
                Status::Updating{version}=>json!({"kind":"updating","version":version}),
                Status::Updated{from,to,at}=>json!({"kind":"updated","from":from,"to":to,"at":at}),
                Status::Failed{version,what,at}=>json!({"kind":"failed","version":version,"what":what,"at":at}),
            };let mut row=json!({"runtime":agent.runtime,"installed":agent.installed,"status":status});
            if let Some(latest)=&agent.latest{row["latest"]=json!(latest);}row
        }).collect();
        held.insert("runtime-updates:read",value(json!({"automatic":s.agent_updates.state.automatic,"checkedAt":at,"agents":agents})));
    }

    let mut view = shared.lock().unwrap_or_else(|e|e.into_inner());
    if view.scope != scope { view.generation=view.generation.wrapping_add(1); }
    // There is one manager. When it is handed to its existing worker the
    // last rendered list remains the answer, not a durable-file-only list.
    if s.background_runs.watcher.is_some(){
        let rows:Vec<_>=s.background_runs.runs.iter().map(locust_core::claude_background::BackgroundRun::public_json).collect();
        held.insert("background:list",value(json!(rows)));
    }else if view.scope==scope&&let Some(was)=view.held.get("background:list"){held.insert("background:list",was.clone());}

    // A shipped changelog is immutable. Reuse its actual launch receipt,
    // rather than rebuilding all its Markdown on every window poll.
    if s.home.changelog_read&&!s.home.current_version.is_empty(){
        let already=view.scope==scope&&view.changelog.is_some();
        let read=if already{view.changelog.clone().unwrap()}else{
            let shown=|e:&crate::changelog::ChangelogEntry|{
                let groups:Vec<_>=e.groups.iter().map(|g|{let mut r=json!({"text":g.text});if let Some(l)=&g.label{r["label"]=json!(l);}r}).collect();
                let mut v=json!({"version":e.version,"groups":groups});if let Some(d)=&e.date{v["date"]=json!(d);}v
            };
            let mut v=json!({"version":s.home.current_version,"firstRun":s.home.seen_version.as_deref()!=Some(s.home.current_version.as_str()),
                "entries":s.home.changelog.iter().map(shown).collect::<Vec<_>>(),"splash":s.home.splash_entries.iter().map(shown).collect::<Vec<_>>()});
            if let Some(e)=s.home.changelog.iter().find(|e|e.version==s.home.current_version){v["body"]=json!(e.body);if let Some(d)=&e.date{v["date"]=json!(d);}}
            Arc::new(value(v))
        };
        view.changelog=Some(read);
    }else{view.changelog=None;}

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
    let (scope,generation,engine,held,changelog) = {
        let view = shared.lock().unwrap_or_else(|e|e.into_inner());
        (owned(&view,store)?,view.generation,view.engine.clone(),view.held.get(channel).cloned(),view.changelog.clone())
    };
    #[cfg(test)]
    {
        let hook=shared.lock().unwrap_or_else(|e|e.into_inner()).before_read.clone();
        if let Some(hook)=hook{hook(channel);}
    }
    let held=if channel=="app:changelog"{changelog.map(|v|(*v).clone())}else{held};
    let answer = work(scope.workspace.as_deref(),scope.made,engine.as_deref(),held);
    let view = shared.lock().unwrap_or_else(|e|e.into_inner());
    if view.generation != generation || owned(&view,store)? != scope { return Err(CHANGED.into()); }
    answer
}

use locust_core::desk_reads::profile_json;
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
    if rows.iter().any(|r|r.held.is_some()||r.cloud_runtime.is_some()||r.wait_for.is_some()){
        return Ok(value(json!({"ok":false,"message":"The queue has messages held on this computer. Open Locust there to review them."})));
    }
    let saved:Value=serde_json::from_str(&crate::composer::queue_store::serialize_queued(&rows)?).map_err(|_|"The queued messages could not be read.")?;
    Ok(value(json!({"ok":true,"rows":saved["rows"]})))
}

// index.ts:9845–9861. This is the worker's existing public setup reader:
// only names and checked source paths leave it, never settings or keys.
fn runtime_setup(workspace:Option<&Path>)->Result<DeskValue,String>{
    use locust_core::runtime_setup::{self,SetupOptions};
    let home=std::env::var_os("HOME").or_else(||std::env::var_os("USERPROFILE")).map(PathBuf::from).ok_or("Local runtime setup could not be read.")?;
    let read=runtime_setup::read_runtime_setup(&SetupOptions{workspace:workspace.map(Path::to_owned),home,read:&runtime_setup::read_from_disk,list:&runtime_setup::list_from_disk});
    let runtimes:serde_json::Map<String,Value>=read.into_iter().map(|(id,r)|(id,json!({"mcpServers":r.mcp_servers,"hooks":r.hooks,"skills":r.skills,"agents":r.agents,"sources":r.sources,"unreadable":r.unreadable}))).collect();
    let brief=workspace.and_then(|p|locust_core::teammate_setup::read_workspace_brief_text(p,None)).map(|b|json!({"lines":b.lines,"truncated":b.truncated})).unwrap_or(Value::Null);
    Ok(value(json!({"ok":true,"data":{"runtimes":runtimes,"workspaceBrief":brief}})))
}
fn remembered(store:&Store,args:&[DeskValue])->Result<DeskValue,String>{
    let [DeskValue::Json(v)]=args else{return Err("That conversation could not be read.".into());};
    let mission=v["missionId"].as_str().filter(|id|locust_core::ledger::safe_id(id)).ok_or("That conversation could not be read.")?;
    let Some(raw)=profile_json(store,locust_core::github_issues::ISSUE_ORIGINS_FILE)? else{return Ok(DeskValue::Undefined);};
    let rows=raw.as_object().ok_or("The remembered issue could not be read.")?;
    match rows.get(mission){None=>Ok(DeskValue::Undefined),Some(row)=>locust_core::github_issues::StartedIssue::from_json(row).map(|v|value(v.to_json())).ok_or_else(||"The remembered issue could not be read.".into())}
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
        "runtime:setup"=>runtime_setup(workspace),
        "background:list"=>{locust_core::claude_background::check_desk_receipt(store)?;held.ok_or_else(||NOT_KNOWN.into())},
        "github-issues:remembered"=>remembered(store,args),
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

/// Actions are already admitted by DeskHost's active-browser and policy
/// gate. Capture their own trusted project once, not the covered desktop's
/// draft. No scope lock survives an engine call; the resulting receipt is
/// returned to that call id even if a new project is shown meanwhile.
pub(super) fn register_actions(handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared){
    for &channel in locust_core::desk_actions::CHANNELS{
        let store=store.clone();let shared=shared.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|{
            let scope=owned(&shared.lock().unwrap_or_else(|e|e.into_inner()),&store)?;
            #[cfg(test)]
            let stand_in={shared.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone()};
            #[cfg(test)]
            if let Some(engine)=stand_in{
                return locust_core::desk_actions::answer(&store,scope.workspace.as_deref(),engine.as_ref(),channel,args);
            }
            locust_core::desk_actions::answer(&store,scope.workspace.as_deref(),locust_core::engine_api::api(),channel,args)
        }));
    }
}
