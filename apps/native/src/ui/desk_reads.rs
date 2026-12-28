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
    held: Held,
    rerun_owner:Option<crate::compare_view::RerunOwner>,
    #[cfg(test)]
    pub(super) before_read: Option<Arc<dyn Fn(&str)+Send+Sync>>,
    #[cfg(test)]
    pub(super) action_engine: Option<Arc<dyn locust_core::engine_api::EngineApi>>,
    #[cfg(test)]
    pub(super) cloud_read_enabled:Option<bool>,
    #[cfg(test)]
    pub(super) discovery_log: Option<Arc<locust_core::discovery_service::DiscoveryLog>>,
}
pub(super) type Shared = Arc<Mutex<View>>;

const LOCAL: &[&str] = &[
    "app:info", "keychain:asking", "login-item:get", "keep-running:get", "stay-awake:get", "scout:state",
    "runtime-discovery:get", "runtime-discovery:log", "models:list", "queued-messages:read", "agent-accounts:call",
    "app:changelog", "runtime:setup", "worktrees:list", "compare:reruns", "runtime-artifacts:list",
    "github-issues:ready", "github-issues:remembered", "runtime-updates:read", "away:since", "background:list",
    "mission:claude-context", "app:update-check", "locust:github-cli-versions",
];
const HISTORY: &[&str] = &["mission-history:list", "mission-history:read"];
const CHANGED: &str = "The folder or profile changed. Open Locust there again.";
const NOT_KNOWN: &str = "Locust on your computer has not read that yet.";
fn value(v: Value) -> DeskValue { DeskValue::Json(v) }
fn fail(code: &str, message: &str) -> DeskValue { value(json!({"ok":false,"error":{"code":code,"message":message}})) }

// A held update can come from a private feed. Its URL is not a browser
// credential: never forward user info, a query or a fragment, nor turn
// an unsafe address into a different (apparently usable) download.
fn public_update_url(raw: &str) -> Option<&str> {
    let parsed = url::Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() { return None; }
    if !parsed.username().is_empty() || parsed.password().is_some() { return None; }
    if parsed.query().is_some() || parsed.fragment().is_some() { return None; }
    if raw.chars().any(char::is_control) || public_held_scrub(raw) != raw { return None; }
    Some(raw)
}

fn public_held_scrub(raw: &str) -> String {
    // The evidence and display scrubbers recognize different shapes
    // (notably fine-grained GitHub PATs in the latter).
    locust_core::secrets::scrub_secrets(&locust_core::secrets::redact_secrets(raw)).0
}

fn public_held_words(raw: &str) -> String {
    static ADDRESSES: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let addresses = ADDRESSES.get_or_init(|| regex::Regex::new(r#"(?i)[a-z][a-z0-9+.-]*://[^\s<>"']+"#).expect("address pattern"));
    // Keep ordinary words and public URLs unchanged. A private address
    // is omitted whole, not stripped into a different address.
    let public = addresses.replace_all(raw, |caps: &regex::Captures<'_>| {
        public_update_url(&caps[0]).map(str::to_owned).unwrap_or_else(|| "[redacted]".into())
    });
    public_held_scrub(&public)
}


// The window only builds JSON for changed public answers. Large receipts
// (Scout, changelog, installed artifacts, background runs) are not cloned
// or serialized afresh just because an unrelated data wake landed.
struct Cached<T> {
    kept: Option<(T, Arc<DeskValue>)>,
}
impl<T> Default for Cached<T> {
    fn default() -> Self { Self { kept: None } }
}
impl<T: Clone + PartialEq> Cached<T> {
    fn set(&mut self, input: Option<&T>, build: impl FnOnce(&T) -> DeskValue) {
        if self.kept.as_ref().map(|(was, _)| was) == input { return; }
        self.kept = input.map(|input| {
            #[cfg(test)]
            count_json_build();
            (input.clone(), Arc::new(build(input)))
        });
    }
    fn answer(&self) -> Option<Arc<DeskValue>> {
        self.kept.as_ref().map(|(_, answer)| answer.clone())
    }
}

#[derive(Clone, PartialEq, Eq)]
struct OwnCopy {
    row: locust_core::worktrees::WorktreeInfo,
    name: Option<String>,
    busy: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct ChangelogReceipt {
    version: String,
    first_run: bool,
    entries: Vec<crate::changelog::ChangelogEntry>,
    splash: Vec<crate::changelog::ChangelogEntry>,
}

#[derive(Default)]
struct Held {
    asking: Cached<bool>,
    login: Cached<(bool, bool)>,
    scout: Cached<locust_core::scout::types::ScoutState>,
    away: Cached<String>,
    own_copies: Cached<(Vec<OwnCopy>, Option<String>)>,
    reruns: Cached<Vec<locust_core::compare::RerunProgress>>,
    artifacts: Cached<Vec<locust_core::runtime_artifacts::RuntimeArtifact>>,
    issues_ready: Cached<bool>,
    updates: Cached<locust_core::agent_updates::State>,
    background: Cached<Vec<locust_core::claude_background::BackgroundRun>>,
    changelog: Cached<ChangelogReceipt>,
    context: Cached<(String, locust_core::claude_context::ClaudeContextBreakdown)>,
    app_update: Cached<locust_core::updates::AppUpdateState>,
    github_cli: Cached<locust_core::github_account::CliVersions>,
}
impl Held {
    fn answer(&self, channel: &str) -> Option<Arc<DeskValue>> {
        match channel {
            "keychain:asking" => self.asking.answer(),
            "login-item:get" => self.login.answer(),
            "scout:state" => self.scout.answer(),
            "away:since" => self.away.answer(),
            "worktrees:list" => self.own_copies.answer(),
            "compare:reruns" => self.reruns.answer(),
            "runtime-artifacts:list" => self.artifacts.answer(),
            "github-issues:ready" => self.issues_ready.answer(),
            "runtime-updates:read" => self.updates.answer(),
            "background:list" => self.background.answer(),
            "app:changelog" => self.changelog.answer(),
            "mission:claude-context" => self.context.answer(),
            "app:update-check" => self.app_update.answer(),
            "locust:github-cli-versions" => self.github_cli.answer(),
            _ => None,
        }
    }
}

#[cfg(test)]
thread_local! {
    static WINDOW_WORK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}
#[cfg(test)]
pub(super) fn window_work() -> (usize, usize) { WINDOW_WORK.with(std::cell::Cell::get) }
#[cfg(test)]
pub(super) fn count_json_build() {
    WINDOW_WORK.with(|n| { let (looks, builds) = n.get(); n.set((looks, builds + 1)); });
}

/// Called once by the existing end-of-look desk publisher. A paired reader
/// need not hold the window to get the same last finished authority receipt.
/// It does not inspect a folder, model catalogue, account or ledger here.
pub(super) fn publish(s: &State, shared: &Shared) {
    #[cfg(test)]
    WINDOW_WORK.with(|n| { let (looks, builds) = n.get(); n.set((looks + 1, builds)); });
    let scope = s.data.as_ref().map(|store| Scope {
        root: store.root().into(), electron: store.electron().into(),
        workspace: s.home.folder_path.as_deref().filter(|p| !p.is_empty()).map(PathBuf::from),
        made: s.home.folder_invented,
    });
    let engine = if (locust_core::engine_api::shared()||s.engine_presentation_poll) && !s.engine_presentation_known { None }
        else { crate::drawn_engine_presentation(s) };
    // Busy and teammate name are drawn from the same landed presentation
    // as the list; compare their public values as well as the worktrees.
    let worktrees = s.settings_panel.own_copies.as_ref()
        .filter(|copies| s.home.folder_path.as_deref() == Some(copies.folder.as_str()) && engine.is_some())
        .map(|copies| {
            let rows = copies.list.iter().map(|row| OwnCopy {
                busy: crate::own_copies::busy(s, &row.teammate_id),
                name: s.teammates.iter().find(|m| m.id == row.teammate_id).map(|m| m.name.clone()),
                row: row.clone(),
            }).collect();
            (rows, copies.reason.clone())
        });

    let mut view = shared.lock().unwrap_or_else(|e|e.into_inner());
    if view.scope != scope {
        view.generation = view.generation.wrapping_add(1);
        // Any retained receipt (notably the manager loaned to its worker)
        // belongs to this scope, never to another folder or profile.
        view.held = Held::default();
    }
    let held = &mut view.held;
    held.asking.set(Some(&s.keychain_asking), |asking| value(json!({"asking":asking})));
    // Electron index.ts:9329–9332,9599–9605,6843–6846. Only publish
    // receipts the app already holds: no context command, update check,
    // GitHub probe, or extra timer belongs to a browser read.
    let context = engine.as_ref().and_then(|engine| {
        let (anchor,tip,reading)=crate::runtime_commands_ui::held_context_for_desk(s)?;
        (!engine.owns(anchor) && !engine.owns(tip)).then_some((tip,reading))
    });
    let same_context = match (held.context.kept.as_ref(), context) {
        (Some(((was,reading),_)),Some((tip,now))) => was==tip && reading==now,
        (None,None) => true,
        _ => false,
    };
    if !same_context {
        let context=context.map(|(tip,reading)|(tip.to_owned(),reading.clone()));
        held.context.set(context.as_ref(), |(mission, breakdown)| {
            let categories: Vec<_> = breakdown.categories.iter().map(|c| json!({"name":public_held_words(&c.name),"tokens":c.tokens})).collect();
            // Internal scope tag is stripped before the answer goes over the link.
            value(json!({"missionId":mission,"breakdown":{"categories":categories,"used":breakdown.used,"window":breakdown.window}}))
        });
    }
    held.app_update.set(s.settings_panel.update_service.as_ref().map(|_| &s.settings_panel.update), |state| {
        let mut data=json!({"phase":state.phase.as_str(),"currentVersion":public_held_words(&state.current_version),"everyBuild":state.every_build});
        if let Some(version)=&state.available_version {data["availableVersion"]=json!(public_held_words(version));}
        if let Some(url)=state.download_url.as_deref().and_then(public_update_url) {data["downloadUrl"]=json!(url);}
        if let Some(percent)=state.percent {data["percent"]=json!(percent);}
        if let Some(message)=&state.message {data["message"]=json!(public_held_words(message));}
        // "no-feed" is Native's additional unsupported reason; Electron's
        // response enum cannot represent it. Unsupported itself remains true.
        if let Some(why)=state.held_back.filter(|why|*why!=locust_core::updates::HeldBack::NoFeed) {data["heldBack"]=json!(why.as_str());}
        value(json!({"ok":true,"data":data}))
    });
    held.github_cli.set(s.github.versions.as_ref(), |versions| {
        let mut v=json!({});
        if let Some(installed)=&versions.installed {v["installed"]=json!(installed);}
        if let Some(latest)=&versions.latest {v["latest"]=json!(latest);}
        value(v)
    });
    held.login.set(Some(&(s.settings_panel.login_item.open_at_login, s.settings_panel.login_item.available)),
        |(open, available)| value(json!({"openAtLogin":open,"available":available})));
    held.scout.set(s.scout.state.as_ref(), |scout| value(scout.to_json()));
    held.away.set(s.home.away.as_ref().map(|away| &away.since), |since| value(json!({"since":since})));
    held.own_copies.set(worktrees.as_ref(), |(rows, reason)| {
        let worktrees: Vec<_> = rows.iter().map(|copy| {
            let row = &copy.row;
            let mut v = json!({"teammateId":row.teammate_id,"branch":row.branch,"path":row.path,"busy":copy.busy});
            if let Some(name) = &copy.name { v["teammateName"] = json!(name); }
            v
        }).collect();
        let mut data = json!({"worktrees":worktrees});
        if let Some(reason) = reason { data["reason"] = json!(reason); }
        value(json!({"ok":true,"data":data}))
    });
    let progress = s.compare.rerun_progress.lock().unwrap_or_else(|e|e.into_inner());
    held.reruns.set(crate::compare_view::desk_rerun_owner(s).map(|_| &*progress), |progress| {
        let rows: Vec<_> = progress.iter().map(|row| {
            let mut v = json!({"originId":row.origin_id,"run":row.run,"of":row.of,"step":row.step.as_str()});
            if let Some(id) = &row.compare_id { v["compareId"] = json!(id); }
            v
        }).collect();
        value(json!(rows))
    });
    drop(progress);
    held.artifacts.set(s.settings_panel.artifacts_for.as_ref().map(|_| &s.settings_panel.artifacts), |artifacts| {
        let rows: Vec<_> = artifacts.iter().map(|a| {
            let mut v = json!({"runtime":a.runtime,"kind":a.kind,"name":a.name,"path":a.path.to_string_lossy()});
            if let Some(d) = &a.description { v["description"] = json!(d); }
            v
        }).collect();
        value(json!(rows))
    });
    held.issues_ready.set(s.issues.ready.as_ref()
        .filter(|(folder, _)| Some(folder.as_path()) == scope.as_ref().and_then(|s| s.workspace.as_deref()))
        .map(|(_, ready)| ready), |ready| value(json!(ready)));
    held.updates.set(s.agent_updates.state.checked_at.as_ref().map(|_| &s.agent_updates.state), |state| {
        use locust_core::agent_updates::Status;
        let agents: Vec<_> = state.agents.iter().map(|agent| {
            let status = match &agent.status {
                Status::Current => json!({"kind":"current"}),
                Status::Waiting{version,why} => json!({"kind":"waiting","version":version,"why":why.as_str()}),
                Status::Updating{version} => json!({"kind":"updating","version":version}),
                Status::Updated{from,to,at} => json!({"kind":"updated","from":from,"to":to,"at":at}),
                Status::Failed{version,what,at} => json!({"kind":"failed","version":version,"what":what,"at":at}),
            };
            let mut row = json!({"runtime":agent.runtime,"installed":agent.installed,"status":status});
            if let Some(latest) = &agent.latest { row["latest"] = json!(latest); }
            row
        }).collect();
        value(json!({"automatic":state.automatic,"checkedAt":state.checked_at,"agents":agents}))
    });

    // There is one manager. Preserve its last receipt while it is loaned
    // to a worker in this same scope, not a durable-file-only list.
    if s.background_runs.watcher.is_some() {
        held.background.set(Some(&s.background_runs.runs), |runs| {
            let rows: Vec<_> = runs.iter().map(locust_core::claude_background::BackgroundRun::public_json).collect();
            value(json!(rows))
        });
    }

    // Compare borrowed changelog entries before copying them; the usual
    // unchanged shipped notes need neither a clone nor new JSON.
    if s.home.changelog_read && !s.home.current_version.is_empty() {
        let first_run = s.home.seen_version.as_deref() != Some(s.home.current_version.as_str());
        let same = held.changelog.kept.as_ref().is_some_and(|(was, _)|
            was.version == s.home.current_version && was.first_run == first_run
            && was.entries == s.home.changelog && was.splash == s.home.splash_entries);
        if !same {
            let receipt = ChangelogReceipt {
                version: s.home.current_version.clone(), first_run,
                entries: s.home.changelog.clone(), splash: s.home.splash_entries.clone(),
            };
            #[cfg(test)]
            count_json_build();
            let answer = {
                let shown = |e: &crate::changelog::ChangelogEntry| {
                    let groups: Vec<_> = e.groups.iter().map(|g| {
                        let mut r = json!({"text":g.text});
                        if let Some(l) = &g.label { r["label"] = json!(l); }
                        r
                    }).collect();
                    let mut v = json!({"version":e.version,"groups":groups});
                    if let Some(d) = &e.date { v["date"] = json!(d); }
                    v
                };
                let mut v = json!({"version":receipt.version,"firstRun":receipt.first_run,
                    "entries":receipt.entries.iter().map(shown).collect::<Vec<_>>(),
                    "splash":receipt.splash.iter().map(shown).collect::<Vec<_>>()});
                if let Some(e) = receipt.entries.iter().find(|e| e.version == receipt.version) {
                    v["body"] = json!(e.body);
                    if let Some(d) = &e.date { v["date"] = json!(d); }
                }
                value(v)
            };
            held.changelog.kept = Some((receipt, Arc::new(answer)));
        }
    } else {
        held.changelog = Cached::default();
    }

    view.scope = scope;
    view.engine = engine;
    view.rerun_owner=crate::compare_view::desk_rerun_owner(s);
}

fn owned(view: &View, store: &Store) -> Result<Scope,String> {
    view.scope.clone().filter(|s| s.root==store.root() && s.electron==store.electron())
        .ok_or_else(||CHANGED.into())
}

/// The live feed owns this exact profile. Switching it may never send the
/// old profile's event under the new browser's address.
pub(super) fn still_owns(shared:&Shared,store:&Store)->bool {
    owned(&shared.lock().unwrap_or_else(|e|e.into_inner()),store).is_ok()
}

/// A delayed mutation must revalidate this scope generation in the window
/// that owns it after its worker has proved the target.
pub(super) fn scope_stamp(shared:&Shared,store:&Store)->Result<u64,String>{
    let view=shared.lock().unwrap_or_else(|e|e.into_inner());
    owned(&view,store)?;
    Ok(view.generation)
}

/// Keep the scope lock out of the work. A delayed old profile/folder
/// answer may never be sent under a newer project's identity.
pub(super) fn in_scope<T>(shared: &Shared, store: &Store, work: impl FnOnce(Option<&Path>,bool,Option<&PresentationReads>,Option<DeskValue>) -> Result<T,String>, channel: &str) -> Result<T,String> {
    let (scope,generation,engine,held) = {
        let view = shared.lock().unwrap_or_else(|e|e.into_inner());
        (owned(&view,store)?,view.generation,view.engine.clone(),view.held.answer(channel))
    };
    #[cfg(test)]
    {
        let hook=shared.lock().unwrap_or_else(|e|e.into_inner()).before_read.clone();
        if let Some(hook)=hook{hook(channel);}
    }
    let held = held.map(|answer| (*answer).clone());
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
        "mission:claude-context"=>{
            let [DeskValue::Json(Value::String(mission))]=args else{return Ok(DeskValue::Undefined);};
            if !locust_core::ledger::safe_id(mission){return Ok(DeskValue::Undefined);}
            let Some(DeskValue::Json(v))=held else{return Ok(DeskValue::Undefined);};
            // Context belongs to this exact finished mission, never the old anchor.
            if v["missionId"] != *mission{return Ok(DeskValue::Undefined);}
            Ok(value(v["breakdown"].clone()))
        }
        "app:update-check"=>{
            if !args.is_empty(){return Ok(fail("INTERNAL_ERROR","The request was rejected."));}
            Ok(held.unwrap_or_else(||fail("INTERNAL_ERROR",NOT_KNOWN)))
        }
        "locust:github-cli-versions"=>{
            if !args.is_empty(){return Err("That request was rejected.".into());}
            held.ok_or_else(||NOT_KNOWN.into())
        }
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
    {
        let store=store.clone();let shared=shared.clone();
        handlers.insert(locust_core::desk_recovery::READ.into(),Arc::new(move|_,args|
            in_scope(&shared,&store,|_,_,_,_|locust_core::desk_recovery::read(&store,args),locust_core::desk_recovery::READ)));
    }

    for &channel in LOCAL.iter().chain(HISTORY).chain(locust_core::desk_files::CHANNELS).chain(locust_core::desk_reads::CHANNELS).chain(locust_core::desk_compare::READ_CHANNELS) {
        let store=store.clone();let shared=shared.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|in_scope(&shared,&store,|workspace,made,engine,held|{
            if HISTORY.contains(&channel){
                // No invented current workspace identity. A History read of
                // one exact mission doesn't require a chosen project.
                if channel=="mission-history:list"&&workspace.is_none(){return Ok(fail("HISTORY_UNAVAILABLE","Local mission history could not be read."));}
                let path=workspace.unwrap_or_else(||Path::new(""));
                return locust_core::desk_history::read(&store,path,engine,channel,args);
            }
            if locust_core::desk_files::CHANNELS.contains(&channel){return locust_core::desk_files::answer(&store,workspace,channel,args);}
            if channel=="runtime-discovery:log"{
                if !args.is_empty(){return Err("That request was rejected.".into());}
                #[cfg(test)]
                let log=shared.lock().unwrap_or_else(|e|e.into_inner()).discovery_log.clone();
                #[cfg(not(test))]
                let log=Some(locust_core::discovery_service::discovery_log());
                return log.and_then(|l|l.replay()).map(|rows|value(json!(rows)))
                    .ok_or_else(||"Local runtime discovery could not complete.".into());
            }
            if LOCAL.contains(&channel) {return read_local(&store,workspace,made,held,channel,args);}
            if locust_core::desk_compare::READ_CHANNELS.contains(&channel){return locust_core::desk_compare::read(&store,workspace,channel,args);}
            locust_core::desk_reads::read(&store,workspace,channel,args)
        },channel)));
    }
}

/// Actions are already admitted by DeskHost's active-browser and policy
/// gate. Capture their own trusted project once, not the covered desktop's
/// draft. No scope lock survives an engine call; the resulting receipt is
/// returned to that call id even if a new project is shown meanwhile.
pub(super) fn register_actions(handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared){
    for &channel in crate::compare_view::DESK_RERUN_CHANNELS{
        let store=store.clone();let shared=shared.clone();
        handlers.insert(channel.into(),Arc::new(move|_,args|{
            let (scope,owner,engine)={
                let view=shared.lock().unwrap_or_else(|e|e.into_inner());
                let scope=owned(&view,&store)?;
                #[cfg(test)] let engine=view.action_engine.clone();
                #[cfg(not(test))] let engine=None;
                (scope,view.rerun_owner.clone(),engine)
            };
            crate::compare_view::desk_rerun(&store,scope.workspace.as_deref(),owner,engine,channel,args)
        }));
    }
    {
        let store=store.clone();let shared=shared.clone();
        handlers.insert(locust_core::commit_draft::DESK_CHANNEL.to_owned(),Arc::new(move|_,args|{
            let scope=owned(&shared.lock().unwrap_or_else(|e|e.into_inner()),&store)?;
            #[cfg(test)] let stand_in={shared.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone()};
            #[cfg(test)] let engine=stand_in.as_deref().unwrap_or_else(||locust_core::engine_api::api());
            #[cfg(not(test))] let engine=locust_core::engine_api::api();
            locust_core::commit_draft::desk_answer(&store,scope.workspace.as_deref(),engine,args)
        }));
    }
    {
        let store=store.clone();let shared=shared.clone();
        handlers.insert(locust_core::desk_recovery::RESUME.into(),Arc::new(move|_,args|{
            let scope=owned(&shared.lock().unwrap_or_else(|e|e.into_inner()),&store)?;
            #[cfg(test)]
            let stand_in={shared.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone()};
            #[cfg(test)]
            let engine=stand_in.as_deref().unwrap_or_else(||locust_core::engine_api::api());
            #[cfg(not(test))]
            let engine=locust_core::engine_api::api();
            locust_core::desk_recovery::resume(&store,scope.workspace.as_deref(),engine,args)
        }));
    }

    {
        let store=store.clone();let shared=shared.clone();
        handlers.insert(locust_core::desk_recovery::UNDO.into(),Arc::new(move|_,args|{
            owned(&shared.lock().unwrap_or_else(|e|e.into_inner()),&store)?;
            #[cfg(test)]
            let stand_in={shared.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone()};
            #[cfg(test)]
            let engine=stand_in.as_deref().unwrap_or_else(||locust_core::engine_api::api());
            #[cfg(not(test))]
            let engine=locust_core::engine_api::api();
            locust_core::desk_recovery::act(engine,args)
        }));
    }

    {
        let store=store.clone();let shared=shared.clone();
        handlers.insert("workspace:paste".into(),Arc::new(move|_,args|{
            let scope=owned(&shared.lock().unwrap_or_else(|e|e.into_inner()),&store)?;
            // A completed write belongs to captured project even if the
            // desktop changes projects while the call is outstanding.
            locust_core::desk_files::paste(&store,scope.workspace.as_deref().filter(|_|!scope.made),args)
        }));
    }
    for &channel in crate::compare_view::DESK_WRITE_CHANNELS {
        let store=store.clone();let shared=shared.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|{
            let scope=owned(&shared.lock().unwrap_or_else(|e|e.into_inner()),&store)?;
            #[cfg(test)]
            let stand_in={shared.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone()};
            #[cfg(test)]
            let engine=stand_in.as_deref().unwrap_or_else(||locust_core::engine_api::api());
            #[cfg(not(test))]
            let engine=locust_core::engine_api::api();
            crate::compare_view::desk_write(&store,scope.workspace.as_deref(),engine,channel,args)
        }));
    }
    for &channel in locust_core::desk_actions::CHANNELS{
        let store=store.clone();let shared=shared.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|{
            if channel=="mission:handoff-preview" {
                return in_scope(&shared,&store,|workspace,_,_,_| locust_core::desk_actions::answer(
                    &store,workspace,locust_core::engine_api::api(),channel,args),channel);
            }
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

/// Reuse the project's existing git/link readers on the bounded call lane.
/// Reads retain their exact generation; an admitted write owns its captured
/// folder and result, not the next project shown in the desktop.
pub(super) fn register_cloud_reads(handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared){
    for &channel in locust_core::desk_cloud::CHANNELS{
        let (store,shared)=(store.clone(),shared.clone());
        handlers.insert(channel.into(),Arc::new(move|_,args|{
            #[cfg(test)]
            let (stand_in,on)={let view=shared.lock().unwrap_or_else(|e|e.into_inner());
                (view.action_engine.clone(),view.cloud_read_enabled.unwrap_or_else(locust_core::cloud_service::enabled))};
            #[cfg(test)]
            let engine=stand_in.as_deref().unwrap_or_else(||locust_core::engine_api::api());
            #[cfg(not(test))]
            let (engine,on)=(locust_core::engine_api::api(),locust_core::cloud_service::enabled());
            // Off before in_scope, so not even a project or ledger lookup.
            if !on{return locust_core::desk_cloud::answer(false,&store,None,false,engine,channel,args);}
            in_scope(&shared,&store,|folder,made,_,_|locust_core::desk_cloud::answer(on,&store,folder,made,engine,channel,args),channel)
        }));
    }
}

/// The maker products use the existing window-owned factories and the
/// one Claude read ledger; the desk worker builds only the asked-for owner.
pub(super) fn register_maker_cloud(s:&State,handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared){
    let codex=s.cloud.codex.make.clone();
    let claude=s.cloud.make.clone();
    let reads=s.cloud.reads.clone();
    for &channel in locust_core::desk_maker_cloud::CHANNELS{
        let (store,shared,codex,claude,reads)=(store.clone(),shared.clone(),codex.clone(),claude.clone(),reads.clone());
        handlers.insert(channel.into(),Arc::new(move|_,args|{
            in_scope(&shared,&store,|folder,made,_,_|locust_core::desk_maker_cloud::answer(&store,folder,made,channel,args,
                ||crate::cloud_tasks::build_service(&store,&codex),
                ||match &claude{Some(make)=>make(&store,reads.clone()),None=>locust_core::claude_cloud::on_this_computer(&store,reads.clone())}),channel)
        }));
    }
}

pub(super) fn register_projects(handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared){
    let project=Arc::new(locust_core::desk_project::ProjectHandlers::default());
    for &channel in locust_core::desk_project::CHANNELS{
        let store=store.clone();let shared=shared.clone();let project=project.clone();
        handlers.insert(channel.into(),Arc::new(move|_,args|{
            #[cfg(test)]
            let stand_in={shared.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone()};
            #[cfg(test)]
            let engine=stand_in.as_deref().unwrap_or_else(||locust_core::engine_api::api());
            #[cfg(not(test))]
            let engine=locust_core::engine_api::api();
            if matches!(channel,"folder:commit"|"worktrees:land"|"worktrees:resolve"){
                let chosen=in_scope(&shared,&store,|folder,_,_,_|Ok(folder.map(Path::to_owned)),channel)?;
                project.answer(&store,chosen.as_deref(),engine,channel,args)
            }else{
                in_scope(&shared,&store,|folder,_,_,_|project.answer(&store,folder,engine,channel,args),channel)
            }
        }));
    }
}
