//! Settings › App › "The Claude app" (Electron `LocustMcpSettings.tsx` 0.740 and its handlers in `main/index.ts`):
//! Locust in the Claude app's tools in one press. Add turns the door on and writes the one entry; Update points a stale
//! entry here; Restart Claude closes and reopens it; Remove takes the entry out. Shown only where the Claude app is
//! installed, and on a managed computer with other apps off, only to remove an entry made before. The file work and
//! the words are `locust_core::claude_app`; this draws the card and runs its calls off the window's thread.

use super::*;
use locust_core::claude_app::{self, Connection, Connector, Entry};
#[cfg(not(test))]
use std::{path::PathBuf, sync::Mutex};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Card {
    pub connection: Option<Connection>,
    /// What the last press said (Electron's `claudeSaid`).
    pub said: String,
    pub busy: bool,
    /// Other apps are off by the organization's policy.
    pub managed: bool,
}

pub(super) enum Answer {
    Read(Connection),
    Pressed(Connection, Option<String>, Option<locust_core::door::State>),
}

#[cfg(not(test))]
static CONNECTOR: Mutex<Option<Arc<Connector>>> = Mutex::new(None);

#[cfg(test)]
type DoorOn = dyn Fn() -> Option<locust_core::door::State> + Send + Sync;
type DoorEnable = dyn Fn() -> Result<Option<locust_core::door::State>, String> + Send + Sync;
#[cfg(test)]
thread_local! {
    static TEST_HOST: std::cell::RefCell<Option<(Arc<Connector>, Arc<DoorOn>)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(not(test))]
fn platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// This machine's Claude app, pointed at this program's door bridge.
#[cfg(not(test))]
fn real_connector() -> Option<Connector> {
    let store = locust_core::store::Store::local().ok()?;
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)?;
    let exe = std::env::current_exe().ok()?.display().to_string();
    let connection = store.root().join(locust_core::door::CONNECTION_FILE).display().to_string();
    let mac = platform() == "darwin";
    Some(Connector {
        file: claude_app::config_file(platform(), std::env::var("APPDATA").ok().as_deref(), &home),
        entry: Entry { command: exe, args: vec!["--door-bridge".into(), connection] },
        marks_file: store.root().join("claude-app.json"),
        started_at: Box::new(move || if mac { claude_app::mac_started_at() } else { None }),
        relaunch: mac.then(|| Box::new(claude_app::mac_relaunch) as Box<dyn Fn() -> Result<(), String> + Send + Sync>),
        now: Box::new(|| chrono::Utc::now().timestamp_millis()),
    })
}

#[cfg(not(test))]
fn connector() -> Option<Arc<Connector>> {
    let mut held = CONNECTOR.lock().unwrap_or_else(|e| e.into_inner());
    if held.is_none() {
        *held = real_connector().map(Arc::new);
    }
    held.clone()
}

/// Tests never touch the real app's config. A fake belongs to its test's thread, not the whole window suite.
#[cfg(test)]
fn connector() -> Option<Arc<Connector>> {
    TEST_HOST.with_borrow(|host| host.as_ref().map(|(connector, _)| connector.clone()))
}

#[cfg(test)]
pub(super) fn use_connector(connector: Connector, door_on: Arc<DoorOn>) {
    TEST_HOST.with_borrow_mut(|host| *host = Some((Arc::new(connector), door_on)));
}

#[cfg(test)]
fn door_on() -> Option<Arc<DoorEnable>> {
    let on = TEST_HOST.with_borrow(|host| host.as_ref().map(|(_, on)| on.clone()))?;
    Some(Arc::new(move || Ok(on())))
}

#[cfg(not(test))]
fn door_on() -> Option<Arc<DoorEnable>> {
    let request = crate::door_request()?;
    Some(Arc::new(move || request(locust_core::engine_api::DoorChange::Enabled(true)).map(Some)))
}

/// index.ts:10952,10978; shared/locust-mcp.ts:10–53. Read the
/// existing door owner and the window's Claude connector on DeskHost's
/// request worker. Never open a listener or change/relaunch either app.
pub(super) fn register_desk_reads(handlers:&mut std::collections::HashMap<String,locust_core::desk_host::DeskHandler>,
    store:locust_core::store::Store,desk:crate::desk_reads::Shared){
    use locust_core::{desk_host::DeskValue,engine_api::DoorChange};
    use serde_json::json;
    let door=crate::door_request();
    let claude=connector();
    let (store_get,desk_get)=(store.clone(),desk.clone());
    handlers.insert("locust-mcp:get".into(),Arc::new(move|_,args|{
        if !args.is_empty(){return Err("That request was rejected.".into());}
        crate::desk_reads::in_scope(&desk_get,&store_get,|_,_,_,_|{
            let host=door.as_ref().ok_or("Locust could not read its door.")?;
            let state=host(DoorChange::Read).map_err(|_|"Locust could not read its door.")?;
            let mut answer=json!({"enabled":state.settings.enabled,"ownMode":state.settings.own_mode});
            if state.settings.editor_answers{answer["editorAnswers"]=json!(true);}
            if state.settings.editor_seen{answer["editorSeen"]=json!(true);}
            if state.settings.conversations{answer["conversations"]=json!(true);}
            // These strings are constructed by door::setup from the
            // executable and connection-file name, never its token.
            if state.settings.enabled {
                for (name,text) in [("claudeCommand",state.claude_command),("codexConfig",state.codex_config),("openclawCommand",state.openclaw_command)]{
                    if let Some(text)=text{answer[name]=json!(locust_core::secrets::redact_secrets(&text));}
                }
            }
            if let Some(message)=state.message{answer["message"]=json!(locust_core::secrets::redact_secrets(&message));}
            Ok(DeskValue::Json(answer))
        },"locust-mcp:get")
    }));
    handlers.insert("locust-mcp:claude-app".into(),Arc::new(move|_,args|{
        if !args.is_empty(){return Err("That request was rejected.".into());}
        crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|{
            let Some(connector)=claude.as_ref()else{return Err("Locust could not read Claude's settings.".into());};
            // Do not turn a malformed/unreadable marks receipt into
            // "no restart needed". Nothing here reads a connection file.
            if let Some(marks)=locust_core::desk_reads::profile_json(&store,"claude-app.json")?{
                if !marks.is_object()||["changedAt","restartedAt"].iter().any(|key|marks.get(*key).is_some_and(|v|!v.is_i64())){
                    return Err("Locust could not read Claude's settings.".into());
                }
            }
            let mut answer=match connector.status(){
                Connection::NoApp=>json!({"kind":"no-app"}),
                Connection::NotAdded{restart}=>{let mut v=json!({"kind":"not-added"});if restart{v["restart"]=json!(true);}v},
                Connection::Added{restart,stale}=>{let mut v=json!({"kind":"added"});if restart{v["restart"]=json!(true);}if stale{v["stale"]=json!(true);}v},
                Connection::Unreadable(message)=>json!({"kind":"unreadable","message":message}),
                Connection::Taken(message)=>json!({"kind":"taken","message":message}),
            };
            if let Some(message)=answer["message"].as_str().map(locust_core::secrets::redact_secrets){answer["message"]=json!(message);}
            Ok(DeskValue::Json(answer))
        },"locust-mcp:claude-app")
    }));
}

/// Read where Locust stands in the Claude app, as Settings opens.
pub(super) fn request(s: &mut State) {
    s.claude_app.managed = policy_refuses_add();
    let Some(connector) = connector() else { return };
    if s.claude_app_job.is_pending() {
        return;
    }
    s.claude_app_job.request(connector, |c| Answer::Read(c.status()));
}

pub(super) fn poll(s: &mut State) -> bool {
    let Some(answer) = s.claude_app_job.take() else { return false };
    match answer {
        Answer::Read(connection) => s.claude_app.connection = Some(connection),
        Answer::Pressed(connection, said, door) => {
            if let Some(door) = door { crate::settings_panel::door_confirmed_by_claude(s, door); }
            s.claude_app.connection = Some(connection);
            s.claude_app.said = said.unwrap_or_default();
            s.claude_app.busy = false;
        }
    }
    true
}

#[derive(Clone, Copy)]
enum Press {
    Add,
    Update,
    Remove,
    Restart,
}

impl Press {
    fn needs_door(self) -> bool {
        matches!(self, Self::Add | Self::Update)
    }
}

fn policy_refuses_add() -> bool {
    locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "otherApps").is_some()
}

fn press(s: &mut State, what: Press, drawn: &Connection) {
    // LocustMcpSettings.tsx:100,116–119: these presses only belong to the mounted row and its current action.
    if !crate::pages::is(s, crate::pages::Page::Settings) || crate::settings_panel::shown_page(s) != Some(crate::settings_pages::SettingsPageId::App)
        || s.claude_app.busy || crate::settings_panel::door_mutating(s) || s.claude_app_job.is_pending()
        || s.claude_app.connection.as_ref() != Some(drawn)
        || (what.needs_door() && (s.claude_app.managed || policy_refuses_add()))
    {
        return;
    }
    let Some(connector) = connector() else {
        // LocustMcpSettings.tsx:36–48: a press the host could not handle must not look successful.
        s.claude_app.said = "The Claude app was not changed.".into();
        return;
    };
    s.claude_app.said.clear();
    crate::settings_panel::before_claude_door_press(s);
    s.claude_app.busy = true;
    let enable = what.needs_door().then(door_on).flatten();
    s.claude_app_job.request((connector, what, drawn.clone(), enable), |(c, what, drawn, enable)| {
        let before = drawn.clone();
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // A stale file is still checked before acting; both this and enabling the listener belong on this worker.
            // Electron LocustMcpSettings.tsx:36–48 awaits the one combined action.
            let current = c.status();
            if current != drawn {
                return Answer::Pressed(current, None, None);
            }
            let mut door = None;
            if what.needs_door() {
                door = match enable.map_or(Ok(None), |enable| enable()) {
                    Ok(state) => state,
                    Err(_) => return Answer::Pressed(current, Some("The Claude app was not changed.".into()), None),
                };
                if !door.as_ref().is_some_and(|d| d.settings.enabled) {
                    let message = door.as_ref().and_then(|d| d.message.clone());
                    return Answer::Pressed(current,
                        Some(message.unwrap_or_else(|| "The local server could not be turned on, so the Claude app was not changed.".into())),
                        door);
                }
            }
            let done = match what {
                Press::Add | Press::Update => c.add(),
                Press::Remove => c.remove(),
                Press::Restart => c.restart(),
            };
            Answer::Pressed(c.status(), done.err(), door)
        })).unwrap_or_else(|_| Answer::Pressed(before, Some("The Claude app was not changed.".into()), None))
    });
}

// This row uses .lc-control rather than the shared .lc-button / .lc-ghostbutton. In particular, Remove is unboxed.
fn button(l: &crate::look::controls::Look, label: &str, key: &str, boxed: bool, disabled: bool, what: Press, connection: &Connection) -> El {
    let style = l.ty.control.lh(0.0);
    let style = style.lh(style.size * type_::LEADING);
    // Electron shell.css:9095–9129,9149–9155. The boxed control's border also takes space.
    let mut control = row()
        .px(l.t.px("space-3"))
        .py(l.t.px("space-2"))
        .center_y()
        .radius(l.t.px("radius-control"))
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(!disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .disabled(disabled)
        .child(text(label.to_owned()).font(style).color(l.c(if disabled { "text-muted" } else { "text-secondary" })));
    if boxed {
        control = control.fill(l.c("bg-control"))
            .border(1.0, l.c(if disabled { "border-hairline" } else { "border-control" }))
            .border_layout();
        if !disabled {
            control = control.hover_border(l.c("border-hover"));
        }
    }
    if !disabled {
        let drawn = connection.clone();
        control = control.hover(l.c("hover-surface")).on_press(move |s: &mut State| press(s, what, &drawn));
    }
    control
}

/// The card, under the door's switches; nothing where the Claude app is not installed.
pub(super) fn section(s: &State, p: &Palette) -> Option<El> {
    let card = &s.claude_app;
    let connection = card.connection.as_ref()?;
    let added = matches!(connection, Connection::Added { .. });
    let managed = card.managed || policy_refuses_add();
    if matches!(connection, Connection::NoApp) || (managed && !added) {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    Some(claude_app_line(s, &l, connection, added, managed))
}

fn claude_app_line(s: &State, l: &crate::look::controls::Look, connection: &Connection, added: bool, managed: bool) -> El {
    let card = &s.claude_app;
    // Electron shell.css:25736–25768. ch is the advance of “0” in this font, not an estimate in points.
    let heading = rune::TextStyle { weight: 500.0, ..type_::BODY };
    let note = type_::LABEL.lh(12.0 * 1.42);
    let measure = rune::text::advance("0", note) * 58.0;
    let mut words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .key("claude-app-words")
        .child(text("The Claude app").font(heading).color(l.c("text-primary"))
            .role("heading").level(3).key("claude-app-heading"))
        .child(text(claude_app::connection_words(connection)).font(note).color(l.c("text-secondary"))
            .max_w(measure).wrap().key("claude-app-lede"));
    if !card.said.is_empty() {
        // LocustMcpSettings.tsx:113. Unlike the lede, this paragraph keeps its browser block margins (1em).
        words = words.child(text(card.said.clone()).font(note).color(l.c("text-secondary")).max_w(measure).wrap()
            .mt(note.size).mb(note.size).role("status").live_region(rune::LiveRegion::Polite).key("claude-app-said"));
    }
    let restart = matches!(connection, Connection::Added { restart: true, .. } | Connection::NotAdded { restart: true });
    let mut acts = row().shrink_weight(0.0).gap(l.t.px("space-2")).center_y().key("claude-app-acts");
    let busy = card.busy || crate::settings_panel::door_mutating(s);
    let locked = managed || busy;
    if matches!(connection, Connection::NotAdded { .. }) {
        acts = acts.child(button(l, "Add to the Claude app", "claude-app-add", true, locked, Press::Add, connection));
    }
    if matches!(connection, Connection::Added { stale: true, .. }) {
        acts = acts.child(button(l, "Update", "claude-app-update", true, locked, Press::Update, connection));
    }
    if restart {
        acts = acts.child(button(l, "Restart Claude", "claude-app-restart", true, busy, Press::Restart, connection));
    }
    if added {
        acts = acts.child(button(l, "Remove", "claude-app-remove", false, busy, Press::Remove, connection));
    }
    // shell.css:13221–13225 is the scoped margin, padding and hairline; :23697–23699 spaces the controls themselves.
    row().w_full().gap(24.0).min_h(24.0).mt(14.0).pt(14.0).center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
        .key("claude-app-card").label("The Claude app").child(words).child(acts)
}

#[cfg(test)]
#[path = "locust_mcp_settings_port_tests.rs"]
mod locust_mcp_settings_port_tests;

#[cfg(test)]
#[path = "locust_mcp_stale_press_tests.rs"]
mod locust_mcp_stale_press_tests;
