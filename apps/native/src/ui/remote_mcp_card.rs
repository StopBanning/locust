//! "Use from anywhere" in Settings (Electron `RemoteMcpSettings.tsx`) and the card an app's sign-in becomes in the
//! window (Electron `RemoteConnectCard.tsx`, mounted over every screen). The logic, keys and hashes are
//! `locust_core::remote_mcp`'s; this only shows its state and passes the person's answers on.
//!
//! The relay is this window's one phone link (index.ts `address`/`open` on `phoneAnywhere`) and the tools are the door's
//! own, as an app on this computer gets them. The phone link's line is NSURLSession's WebSocket on macOS; on Windows and
//! Linux it is still a stand-in, so From anywhere never connects there and the switch says so in Electron's own words.
//! The "keep it running" line uses the same saved background preference and login-item host as Startup settings.

use super::*;
use chrono::{DateTime, Local};
use locust_core::remote_mcp::{McpOpening, McpRelay, Options, REMOTE_MCP_FILE, RemoteMcp, RemoteMcpApp, RemoteMcpState};
use std::{path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}}};

// Only the worker acquires this lock to build/load the process's owner.
// The window keeps the Arc returned by its own read.
static OWNER: Mutex<Option<Owner>> = Mutex::new(None);
#[cfg(test)]
thread_local! {
    static SERVICE: std::cell::RefCell<Option<Arc<RemoteMcp>>> = const { std::cell::RefCell::new(None) };
}

#[derive(Default)]
struct ReadSignal {
    revision: AtomicU64,
    wake: Mutex<Option<Waker>>,
    asked: Mutex<Vec<String>>,
}
impl ReadSignal {
    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
        let wake = self.wake.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(wake) = wake { wake(); }
    }
    fn set(&self, wake: Option<Waker>) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = wake;
    }
}

// This is a guard around the same phone relay, not another connection.
// An owner retired by a profile replacement cannot open the new room or
// publish its old keys to it.
struct ScopedRelay {
    inner: Arc<dyn McpRelay>,
    active: Arc<AtomicBool>,
}
impl McpRelay for ScopedRelay {
    fn address(&self) -> Option<String> {
        self.active.load(Ordering::Acquire).then(|| self.inner.address()).flatten()
    }
    fn open(&self, on: bool) -> bool {
        self.active.load(Ordering::Acquire) && self.inner.open(on)
    }
    fn opening(&self, on: bool) -> McpOpening {
        if self.active.load(Ordering::Acquire) { self.inner.opening(on) } else { McpOpening::Unreachable }
    }
    fn occupied(&self) -> bool {
        self.active.load(Ordering::Acquire) && self.inner.occupied()
    }
    fn share(&self, keys: serde_json::Value) {
        if self.active.load(Ordering::Acquire) { self.inner.share(keys); }
    }
}

#[derive(Clone)]
struct Owner {
    profile: PathBuf,
    remote: Arc<RemoteMcp>,
    active: Arc<AtomicBool>,
    signal: Arc<ReadSignal>,
}
#[derive(Clone, PartialEq, Eq)]
enum Scope {
    Profile(PathBuf),
    #[cfg(test)]
    StandIn(usize),
}
struct ReadAnswer {
    owner: Owner,
    state: RemoteMcpState,
    revision: u64,
}
pub(crate) struct PairingRead {
    scope: Option<Scope>,
    active: Option<Arc<AtomicBool>>,
    owner: Option<Owner>,
    job: Latest<ReadAnswer>,
    wake: Option<Waker>,
    /// When an app was last allowed in, so the second press of a double click does not allow the next one.
    allowed_at: Option<std::time::Instant>,
    #[cfg(test)]
    relay: Option<Arc<dyn McpRelay>>,
    #[cfg(test)]
    slot: Arc<Mutex<Option<Owner>>>,
}
#[cfg(test)]
impl PairingRead {
    pub(crate) fn beside_for_test(&self) -> Latest<()> { self.job.sibling() }
}
impl Default for PairingRead {
    fn default() -> Self {
        Self {
            scope: None, active: None, owner: None, job: Latest::default().own_workers(), wake: None, allowed_at: None,
            #[cfg(test)]
            relay: None,
            #[cfg(test)]
            slot: Arc::new(Mutex::new(None)),
        }
    }
}

pub(super) fn set_waker(s: &mut State, wake: Waker) {
    s.remote_mcp_read.job.set_waker(wake.clone());
    s.remote_mcp_read.wake = Some(wake.clone());
    if let Some(owner) = &s.remote_mcp_read.owner { owner.signal.set(Some(wake)); }
}

pub const HEADING: &str = "Use from anywhere";
pub const LEDE_ON: &str = "On. Claude on the web, Claude Duet and other apps that take a remote MCP server can use your team through Locust\u{2019}s relay, by the same rules as an app on this computer. Each one connects only after you allow it on a card here.";
pub const LEDE_OFF: &str = "Off. Turn on to use your team from Claude on the web, Claude Duet, or any app that takes a remote MCP server.";
pub const SWITCH_LABEL: &str = "Use your team from anywhere";
pub const ADDRESS_HELP: &str = "In Claude, open Settings, then Connectors, choose Add custom connector, and paste this address:";
pub const OPEN_WHILE_USED: &str = "Locust must be open on this computer while an app uses it.";
pub const RELAY_READS: &str = "The relay can read what an app asks and what Locust answers, as an app\u{2019}s own servers can; it keeps none of it, and the keys are this computer\u{2019}s.";
pub const CARD_NOTE: &str = "It can then ask your teammates and run your routines by the rules under Let your other AI apps use Locust. Remove it there at any time.";

/// Startup switches that keep Locust reachable from anywhere (Electron `RemoteMcpSettings.tsx::StayingReachable`, 0.842).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StayingReachable {
    pub keep_running: bool,
    pub open_at_login: bool,
    pub login_item_available: bool,
    /// Platform name (`"win32"`, `"darwin"`, `"linux"`), defaulting to Windows wording like Electron's `machineWords(undefined)`.
    pub platform: Option<String>,
}

impl Default for StayingReachable {
    fn default() -> Self {
        Self {
            keep_running: false,
            open_at_login: false,
            login_item_available: true,
            platform: None,
        }
    }
}

/// Whether Locust stays reachable whenever this computer is on and awake (`RemoteMcpSettings.tsx::reachable`).
pub fn reachable(stay: &StayingReachable) -> bool {
    stay.keep_running && (stay.open_at_login || !stay.login_item_available)
}

/// Turns on only the Startup switches that are off and can be on, and turns nothing off (`RemoteMcpSettings.tsx::keepItRunning`).
pub fn keep_it_running(
    stay: &mut StayingReachable,
    on_keep_running: &mut impl FnMut(bool),
    on_login_item: &mut impl FnMut(bool),
) {
    if !stay.keep_running {
        stay.keep_running = true;
        on_keep_running(true);
    }
    if stay.login_item_available && !stay.open_at_login {
        stay.open_at_login = true;
        on_login_item(true);
    }
}

/// The live Settings panel is the source of truth. The optional snapshot is
/// only used by isolated rendering fixtures that have no native store.
fn startup_reachability(s: &State) -> Option<StayingReachable> {
    if s.data.is_none() {
        return s.remote_mcp_stay.clone();
    }
    let login = &s.settings_panel.login_item;
    Some(StayingReachable {
        keep_running: s.settings_panel.keep_running,
        open_at_login: login.open_at_login,
        login_item_available: login.available,
        platform: Some(crate::os_hosts::node_platform().to_owned()),
    })
}

fn startup_login_item() -> locust_core::login_item::LoginItem<Box<dyn locust_core::login_item::LoginItemHost>> {
    use locust_core::login_item::{LoginItem, LoginItemHost};
    #[cfg(test)]
    if let Some(file) = tests::test_login_file() {
        let host: Box<dyn LoginItemHost> = Box::new(crate::os_hosts::LaunchAgent { file });
        return LoginItem::new(host, true, "locust-native", "darwin");
    }
    let host: Box<dyn LoginItemHost> = crate::os_hosts::login_item();
    LoginItem::new(
        host,
        crate::os_hosts::packaged(),
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        crate::os_hosts::node_platform(),
    )
}

fn press_keep_it_running(s: &mut State) {
    use locust_core::keep_awake::{BACKGROUND_FILE, write_keep_running};

    let Some(store) = s.data.as_ref() else { return };
    let Some(mut stay) = startup_reachability(s) else { return };
    let mut keep = false;
    let mut login = false;
    keep_it_running(&mut stay, &mut |on| keep = on, &mut |on| login = on);

    const KEEP_FAILED: &str = "Could not save Keep Locust running:";
    const LOGIN_FAILED: &str = "Could not set Locust to start at login.";
    if (keep || login) && (s.settings_panel.error.starts_with(KEEP_FAILED) || s.settings_panel.error == LOGIN_FAILED) {
        s.settings_panel.error.clear();
    }
    if keep {
        let file = store.root().join(BACKGROUND_FILE);
        if let Err(error) = write_keep_running(&file, true) {
            s.settings_panel.error = format!("{KEEP_FAILED} {error}");
        } else {
            s.settings_panel.keep_running = true;
        }
    }
    if login {
        let updated = startup_login_item().set(true);
        if updated.available && !updated.open_at_login && !updated.approval {
            if s.settings_panel.error.starts_with(KEEP_FAILED) {
                s.settings_panel.error.push(' ');
                s.settings_panel.error.push_str(LOGIN_FAILED);
            } else {
                s.settings_panel.error = LOGIN_FAILED.into();
            }
        }
        s.settings_panel.login_item = updated;
    }
}

// Tests capture their stand-in on the caller's thread (one of them is
// thread-local); a worker must not discover someone else's fixture later.
#[cfg(test)]
fn test_service() -> Option<Arc<RemoteMcp>> {
    grant_press_tests::scoped_service().or_else(|| SERVICE.with(|cell|cell.borrow().clone()))
}

fn scope(s: &State) -> Option<Scope> {
    #[cfg(test)]
    {
        if s.remote_mcp_read.relay.is_none() {
            return test_service().map(|remote| Scope::StandIn(Arc::as_ptr(&remote) as usize));
        }
    }
    s.data.as_ref().map(|store| Scope::Profile(store.root().to_path_buf()))
}

/// The service getter used by presses never acquires the singleton lock,
/// initiates a load, or returns an owner belonging to a different profile.
fn service(s: &State) -> Option<Arc<RemoteMcp>> {
    if s.remote_mcp_read.scope != scope(s) { return None; }
    s.remote_mcp_read.owner.as_ref().filter(|o| o.active.load(Ordering::Acquire)).map(|o| o.remote.clone())
}

fn held_or_made<T: Clone>(held: &mut Option<T>, make: impl FnOnce() -> Option<T>) -> Option<T> {
    if held.is_none() { *held = make(); }
    held.clone()
}

fn options(store: locust_core::store::Store, relay: Arc<dyn McpRelay>) -> Options {
    let tools = locust_core::door::cancellable_tools_from_anywhere(store.clone());
    let mut options = Options::new(store.root().join(REMOTE_MCP_FILE), relay, Arc::new(tools));
    // index.ts createRemoteMcp: other apps' own setting first, then the phone's, whose link this rides.
    options.refusal = Arc::new(|| {
        let policy = locust_core::org_policy::current();
        locust_core::org_policy::feature_refusal(Some(&policy), "otherApps")
            .or_else(|| locust_core::org_policy::feature_refusal(Some(&policy), "phone"))
    });
    options
}

/// A singleton chosen and loaded by the one existing presentation worker.
/// index.ts creates this owner once; a retired profile is never reused for
/// another profile, and the worker cannot publish a cancelled first load.
fn owner_for(slot: &Mutex<Option<Owner>>, store: locust_core::store::Store, relay: Arc<dyn McpRelay>,
    active: Arc<AtomicBool>, wake: Option<Waker>) -> Option<Owner> {
    let mut held = slot.lock().unwrap_or_else(|e|e.into_inner());
    if !active.load(Ordering::Acquire) { return None; }
    let profile=store.root().to_path_buf();
    if held.as_ref().is_some_and(|o| o.profile!=profile || !o.active.load(Ordering::Acquire)) {
        if let Some(old)=held.take() {
            old.active.store(false,Ordering::Release);
            old.remote.dispose();
        }
    }
    let owner=held_or_made(&mut held, || {
        let signal=Arc::new(ReadSignal::default());
        signal.set(wake.clone());
        let mut options=options(store,Arc::new(ScopedRelay { inner:relay, active:active.clone() }));
        let policy=options.refusal;
        let still=active.clone();
        options.refusal=Arc::new(move || if still.load(Ordering::Acquire) { policy() } else { Some("This Locust profile is no longer open.".into()) });
        let event=signal.clone();
        let still=active.clone();
        options.changed=Arc::new(move |_| { if still.load(Ordering::Acquire) { event.changed(); } });
        let event=signal.clone();
        let still=active.clone();
        options.asked=Arc::new(move|name|{
            if still.load(Ordering::Acquire){
                event.asked.lock().unwrap_or_else(|e|e.into_inner()).push(name.to_owned());
                event.changed();
            }
        });

        let remote=Arc::new(RemoteMcp::new(options));
        remote.load();
        if !active.load(Ordering::Acquire) { remote.dispose(); return None; }
        Some(Owner {profile,remote,active,signal})
    })?;
    owner.signal.set(wake);
    Some(owner)
}

/// Existing phone integration tests construct their explicit fake owner here:
/// production construction/loading goes only through owner_for on the worker.
#[cfg(test)]
pub(super) fn made(s: &State) -> Option<Arc<RemoteMcp>> {
    let service=Arc::new(RemoteMcp::new(options(s.data.clone()?,s.phone_anywhere_link.mcp_relay())));
    service.load();
    s.phone_anywhere_link.serve_mcp(&service);
    Some(service)
}

/// For a test that must see no pairing: waits for the tests that hold one (they take `tests::TURN`), empties the
/// process-wide pairing, and puts back what was there when the guard drops. Other tests keep seeing what they saw.
#[cfg(test)]
#[must_use]
pub(super) fn without_service() -> impl Drop {
    struct Put(Option<Arc<RemoteMcp>>, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl Drop for Put {
        fn drop(&mut self) { SERVICE.with(|cell|cell.replace(self.0.take())); }
    }
    let turn = tests::TURN.lock().unwrap_or_else(|e| e.into_inner());
    Put(SERVICE.with(|cell|cell.replace(None)), turn)
}

#[cfg(test)]
pub(super) fn use_service(service: Arc<RemoteMcp>) {
    SERVICE.with(|cell|cell.replace(Some(service)));
}

/// Locust is quitting: a card still waiting is answered No, so no app is left holding a request.
pub(super) fn dispose() {
    // Window tests share one process and quit their own windows; a stand-in one test installed is not another test's.
    if cfg!(test) {
        return;
    }
    let held=OWNER.lock().unwrap_or_else(|e|e.into_inner()).take();
    if let Some(owner)=held {
        owner.active.store(false,Ordering::Release);
        owner.remote.dispose();
    }
}

fn show_asked(s:&State,owner:&Owner){
    if !owner.active.load(Ordering::Acquire){return;}
    let asked=std::mem::take(&mut *owner.signal.asked.lock().unwrap_or_else(|e|e.into_inner()));
    for name in asked {
        let(title,body)=locust_core::attention::connect_text(&name);
        crate::attention_watch::desktop(s,&title,&body);
    }
}

/// What the pairing shows. Each ordinary window look may ask for one
/// background look (which keeps tick's due write). Its completion wakes the
/// window once. Consuming an unchanged answer does not start another read:
/// there is no self-waking loop, fresh polling timer or new relay.
pub(super) fn poll(s: &mut State) -> bool {
    use std::sync::mpsc::TryRecvError;
    let wanted=scope(s);
    let mut changed=false;
    if s.remote_mcp_read.scope!=wanted {
        if s.remote_mcp_read.scope.is_some() {
            if let Some(active)=s.remote_mcp_read.active.take() { active.store(false,Ordering::Release); }
            s.remote_mcp_read.job.cancel();
            s.remote_mcp_read.owner=None;
            s.phone_anywhere_link.remote_mcp_change=None;
            // A different profile's grants are not a known empty list here.
            changed|=s.remote_mcp.take().is_some();
        }
        s.remote_mcp_read.scope=wanted.clone();
        s.remote_mcp_read.active=wanted.as_ref().map(|_|Arc::new(AtomicBool::new(true)));
    }
    if let Some(owner)=&s.remote_mcp_read.owner {show_asked(s,owner);}
    if let Some(job) = &s.phone_anywhere_link.remote_mcp_change {
        match job.try_recv() {
            Ok(now) => {
                s.phone_anywhere_link.remote_mcp_change = None;
                s.remote_mcp_read.job.cancel();
                s.remote_mcp = Some(now);
                return true;
            }
            Err(TryRecvError::Empty) => return changed,
            Err(TryRecvError::Disconnected) => {
                s.phone_anywhere_link.remote_mcp_change = None;
                s.remote_mcp_read.job.cancel();
                return true;
            }
        }
    }
    if let Some(answer)=s.remote_mcp_read.job.take() {
        if !answer.owner.active.load(Ordering::Acquire) { return changed; }
        let first=s.remote_mcp_read.owner.as_ref().is_none_or(|old|!Arc::ptr_eq(&old.remote,&answer.owner.remote));
        if first {
            // No stale first load ever attaches its owner to the live link.
            s.phone_anywhere_link.serve_mcp(&answer.owner.remote);
            s.remote_mcp_read.active=Some(answer.owner.active.clone());
        }
        if s.remote_mcp.as_ref()!=Some(&answer.state) {
            s.remote_mcp=Some(answer.state);
            changed=true;
        }
        let read_again=answer.owner.signal.revision.load(Ordering::Acquire)!=answer.revision;
        show_asked(s,&answer.owner);
        s.remote_mcp_read.owner=Some(answer.owner);
        if !read_again { return changed; }
    }
    if s.remote_mcp_read.job.is_pending() || wanted.is_none() { return changed; }
    let Some(active)=s.remote_mcp_read.active.clone() else { return changed; };
    let known=s.remote_mcp_read.owner.clone();
    let store=s.data.clone();
    let wake=s.remote_mcp_read.wake.clone();
    #[cfg(not(test))]
    let relay=s.phone_anywhere_link.mcp_relay();
    #[cfg(test)]
    let relay=s.remote_mcp_read.relay.clone();
    #[cfg(test)]
    let slot=s.remote_mcp_read.slot.clone();
    #[cfg(test)]
    let stand_in=test_service().filter(|remote| wanted==Some(Scope::StandIn(Arc::as_ptr(remote) as usize)));
    let work=move |_:()| {
        if !active.load(Ordering::Acquire) { return None; }
        let owner=if let Some(known)=known { known } else {
            #[cfg(test)]
            {
                if let Some(remote)=stand_in {
                    Owner {profile:PathBuf::new(),remote,active:active.clone(),signal:Arc::new(ReadSignal::default())}
                } else { owner_for(&slot,store?,relay?,active.clone(),wake)? }
            }
            #[cfg(not(test))]
            { owner_for(&OWNER,store?,relay,active.clone(),wake)? }
        };
        if !active.load(Ordering::Acquire) || !owner.active.load(Ordering::Acquire) { return None; }
        let revision=owner.signal.revision.load(Ordering::Acquire);
        let state=owner.remote.look();
        if !active.load(Ordering::Acquire) || !owner.active.load(Ordering::Acquire) { return None; }
        Some(ReadAnswer{owner,state,revision})
    };
    s.remote_mcp_read.job.request_opt((),work);
    changed
}

#[cfg(test)]
fn wait_for_test(what: &str, mut ready: impl FnMut() -> bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !ready() {
        assert!(std::time::Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

// Old witnesses asserted the result of a synchronous poll. Wait for the
// actual worker's receipt now, keeping all their old state/paint assertions.
#[cfg(test)]
fn poll_landed(s: &mut State) -> bool {
    let changed=poll(s);
    if changed && !s.remote_mcp_read.job.is_pending() { return true; }
    wait_for_test("the remote MCP look",|| !s.remote_mcp_read.job.is_pending());
    changed | poll(s)
}

fn change(s: &mut State, work: impl FnOnce(&RemoteMcp) -> RemoteMcpState + Send + 'static) {
    if s.phone_anywhere_link.remote_mcp_change.is_some() { return; }
    let Some(service) = service(s) else { return };
    s.remote_mcp_read.job.cancel();
    let wake=s.remote_mcp_read.wake.clone();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    s.phone_anywhere_link.remote_mcp_change = Some(receive);
    std::thread::spawn(move || { let _ = send.send(work(&service)); if let Some(wake)=wake { wake(); } });
}

fn toggle(s: &mut State) {
    let Some(state) = s.remote_mcp.as_ref() else { return; };
    let on = state.enabled;
    change(s, move |service| service.set_enabled(&serde_json::json!(!on)));
}

fn remove(s: &mut State, id: &str) {
    if !s.remote_mcp.as_ref().is_some_and(|state|
        (state.enabled && state.apps.iter().any(|app| app.id == id))
        || state.pending_removals.iter().any(|app| app.id == id)) { return; }
    let id = id.to_owned();
    change(s, move |service| service.remove(&id));
}

/// The longest gap between the two presses of an ordinary double click.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(500);

fn decide(s: &mut State, request: &str, allow: bool) {
    let Some(service) = service(s) else { return };
    if allow {
        // The next app's card takes this one's place under the pointer: its Allow must be a press of its own.
        let now = std::time::Instant::now();
        if s.remote_mcp_read.allowed_at.is_some_and(|at| now.saturating_duration_since(at) < DOUBLE_CLICK) { return; }
        s.remote_mcp_read.allowed_at = Some(now);
    }
    s.remote_mcp_read.job.cancel();
    s.remote_mcp = Some(service.answer_sign_in(request, allow));
}

fn when(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso).map(|at| at.with_timezone(&Local).format("%b %-d").to_string()).unwrap_or_default()
}

/// `host · connected Nov 18 · last used Nov 20` (Electron's appLine).
pub fn app_line(app: &RemoteMcpApp) -> String {
    let used = app.used.as_deref().map(|used| format!(" \u{b7} last used {}", when(used))).unwrap_or_default();
    format!("{} \u{b7} connected {}{used}", app.host, when(&app.added))
}

fn button(l: &crate::look::controls::Look, label: &str, key: String, boxed: bool, disabled: bool) -> El {
    use crate::look::controls::{self, Tone};
    let b = if boxed { controls::button(l, label, Tone::Neutral, disabled) } else { controls::ghost_button(l, label) };
    b.key(key)
}

/// Settings' .lc-settingline--sub as scoped by shell.css:25747–25771: the next row of one box, not a left rule.
pub(super) fn in_door_box(s: &State, p: &Palette, local_apps: El) -> El {
    let Some(remote) = section(s, p) else { return local_apps };
    let look = crate::look::controls::Look::of(p);
    // shell.css:25607–25622. The remote subrow belongs to this same group (Screens.tsx:3479–3488).
    col().key("remote-mcp-door-box").w_full().max_w(680.0).px(16.0).py(14.0).radius(crate::look::shape::REMOTE_MCP_CARD_IN_DOOR_BOX_REMOTE_MCP_DOOR_BOX)
        .fill(look.c("text-primary").alpha(0.035)).border(0.5, look.c("text-primary").alpha(0.07))
        .child(local_apps)
        .child(remote)
}

fn settings_note(l: &crate::look::controls::Look, words: impl Into<String>) -> El {
    // shell.css:25730–25735 (.lc-settings__note): 12px on 1.42 lines, at most 58ch.
    crate::settings_panel::components::setting_lede(l, "", words).shrink()
}

fn copy_address(s: &State, l: &crate::look::controls::Look, address: String) -> El {
    // CopyButton.tsx and shell.css:12897–12928; text beside the icon is feedback only.
    use crate::look::icons::{CHECK, COPY};
    let feedback = s.copy_feedback.as_ref();
    let result = crate::reply_actions::copy_label(feedback, &address, std::time::Instant::now());
    let copied = result == "Copied";
    let mut copy = row().key("remote-mcp-copy").min_w(26.0).h(26.0).px(6.0).gap(4.0).center()
        .radius(l.t.px("radius-control")).hover(l.c("hover-surface")).hover_group()
        .role("button").label(if copied { "Copied the address" } else { "Copy the address" })
        .help(match result {
            "Copied" => "Copied",
            "Not copied" => "The clipboard did not take it, so nothing was copied.",
            _ => "Copy",
        })
        .focusable(true)
        .child(crate::look::controls::glyph(l, if copied { &CHECK } else { &COPY }, 12.0, Some(l.c("text-muted")))
            .group_color(l.c("text-secondary")));
    if matches!(result, "Copied" | "Not copied") {
        copy = copy.child(text(result).font(l.ty.mono).color(l.c("text-muted")).group_color(l.c("text-secondary")));
    }
    copy.on_press_tx(move |_s: &mut State, tx| crate::reply_actions::request_copy(tx, address.clone()))
}

pub(super) fn available(s: &State) -> bool {
    s.remote_mcp.is_some() || s.engine == Some(Kind::Native) || s.data.is_some()
}

fn section(s: &State, p: &Palette) -> Option<El> {
    let state = s.remote_mcp.as_ref();
    // RemoteMcpSettings.tsx:47–63: when the API exists but its first
    // answer has not arrived, the row is already drawn with a disabled
    // switch. This is not the same state as a known disabled service.
    if !available(s) { return None; }
    let l = crate::look::controls::Look::of(p);
    let on = state.is_some_and(|state| state.enabled);
    let busy = s.phone_anywhere_link.remote_mcp_change.is_some();
    let disabled = busy || state.is_none();
    let switch = crate::look::controls::switch(&l, on, SWITCH_LABEL, disabled).key("remote-mcp-switch");
    let switch = if disabled { switch.hit() } else { switch.on_press(toggle) };
    let title = rune::TextStyle { weight: 500.0, ..type_::BODY };
    let mut out = col().w_full().mt(14.0).key("remote-mcp")
        .child(el().key("remote-mcp-rule").w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)))
        .child(row().key("remote-mcp-row").w_full().min_h(24.0).gap(24.0).mt(13.0).center_y()
            .child(col().grow(1.0).shrink().min_w(0.0).gap(1.0)
                .child(text(HEADING).key("remote-mcp-title").role("heading").level(3)
                    .font(title).color(l.c("text-primary")))
                .child(settings_note(&l, if on { LEDE_ON } else { LEDE_OFF }).key("remote-mcp-lede")))
            .child(switch));
    let Some(state) = state else { return Some(out) };
    if let (true, Some(address)) = (on, &state.address) {
        let mut box_col = col()
            .w_full()
            .mt(l.t.px("space-3"))
            .gap(l.t.px("space-2"))
            .key("remote-mcp-address-box")
            .child(settings_note(&l, ADDRESS_HELP))
            .child(row().gap(l.t.px("space-2")).items_start()
                .child(text(address.clone()).key("remote-mcp-address").font(type_::LABEL.mono())
                    .color(l.c("text-secondary")).wrap_anywhere().grow(1.0).shrink().min_w(0.0).selectable(true))
                .child(copy_address(s, &l, address.clone())));
        if let Some(stay) = startup_reachability(s) {
            use locust_core::machine_words::{Stay, machine_words, stay_line};
            let words = machine_words(stay.platform.as_deref());
            let line = stay_line(words, Stay {
                open_at_login: stay.open_at_login,
                login_available: stay.login_item_available,
                keep_running: stay.keep_running,
            });
            if reachable(&stay) {
                box_col = box_col.child(settings_note(&l, line).key("remote-mcp-reachable"));
            } else {
                box_col = box_col.child(
                    row().w_full().flex_wrap().center_y()
                        .gaps(l.t.px("space-2"), l.t.px("space-3"))
                        .key("remote-mcp-stay")
                        .child(settings_note(&l, line).w(320.0).grow(1.0).min_w(0.0))
                        .child(button(&l, "Keep it running", "remote-mcp-keep-running".into(), true, false)
                            .on_press(press_keep_it_running)),
                );
            }
        } else {
            box_col = box_col.child(settings_note(&l, OPEN_WHILE_USED));
        }
        out = out.child(box_col.child(settings_note(&l, RELAY_READS)));
    }
    if on && !state.apps.is_empty() {
        let mut list = col().w_full().mt(l.t.px("space-4")).key("remote-mcp-apps")
            .role("list").label("Apps that can use your team from anywhere")
            .child(el().w_full().h(1.0).fill(l.c("border-hairline")));
        for app in &state.apps {
            let id = app.id.clone();
            let remove_button = button(&l, "Remove", format!("remote-mcp-remove-{}", app.id), true, busy);
            let remove_button = if busy { remove_button } else { remove_button.on_press(move |s: &mut State| remove(s, &id)) };
            list = list.child(
                row()
                    .w_full()
                    .gap(l.t.px("space-4"))
                    .py(l.t.px("space-3"))
                    .flex_wrap().center_y().role("listitem")
                    .child(col().grow(1.0).shrink().min_w(0.0).gap(2.0)
                        .child(text(app.name.clone()).font(l.ty.control).color(l.c("text-primary")))
                        .child(text(app_line(app)).font(l.ty.body).color(l.c("text-muted")).wrap()))
                    .child(remove_button),
            ).child(el().w_full().h(1.0).fill(l.c("border-hairline")));
        }
        out = out.child(list);
    }
    // Failed revocations are not drawn among authorized apps. Keep the same
    // Remove road available even after the service is turned off.
    if !state.pending_removals.is_empty() {
        let mut list = col().w_full().mt(l.t.px("space-4")).key("remote-mcp-revocations")
            .role("list").label("Apps blocked for now");
        for app in &state.pending_removals {
            let id = app.id.clone();
            let retry = button(&l, "Remove", format!("remote-mcp-remove-{}", app.id), true, busy);
            let retry = if busy { retry } else { retry.on_press(move |s: &mut State| remove(s, &id)) };
            list = list.child(row().w_full().gap(l.t.px("space-4")).py(l.t.px("space-3"))
                .flex_wrap().center_y().role("listitem")
                .child(col().grow(1.0).shrink().min_w(0.0).gap(2.0)
                    .child(text(app.name.clone()).font(l.ty.control).color(l.c("text-primary")))
                    .child(settings_note(&l, "Blocked for now")))
                .child(retry));
        }
        out = out.child(list);
    }
    if let Some(message) = &state.message {
        out = out.child(settings_note(&l, message.clone()).key("remote-mcp-message").role("status"));
    }
    Some(out)
}

/// The card an app's sign-in becomes, over every screen: the only place it is answered. The first one waiting is shown.
pub(super) fn card(s: &State, p: &Palette) -> Option<El> {
    let one = s.remote_mcp.as_ref()?.asking.first()?.clone();
    let l = crate::look::controls::Look::of(p);
    let digits = format!("{} {}", &one.match_digits[..3.min(one.match_digits.len())], one.match_digits.get(3..).unwrap_or(""));
    let said = format!("From anywhere, through Locust\u{2019}s relay. It sends you back to {}. Allow it only if you started this, and its sign-in page shows {digits}.", one.host);
    let (allow_request, deny_request) = (one.request.clone(), one.request.clone());
    Some(
        row()
            .key("remote-connect")
            .role("alertdialog")
            .w_full()
            .gap(12.0)
            .padding(12.0)
            .center_y()
            .fill(p.raised)
            .border(1.0, p.hairline)
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(4.0)
                    .child(text(format!("{} wants to use your Locust team", one.name)).key("remote-connect-title").font(l.ty.control).color(l.c("text-primary")).wrap())
                    .child(text(said).key("remote-connect-said").font(l.ty.body).color(l.c("text-secondary")).wrap())
                    .child(text(CARD_NOTE).font(l.ty.body).color(l.c("text-muted")).wrap()),
            )
            .child(button(&l, "Allow", "remote-connect-allow".into(), true, false).on_press(move |s: &mut State| decide(s, &allow_request, true)))
            .child(button(&l, "Deny", "remote-connect-deny".into(), false, false).on_press(move |s: &mut State| decide(s, &deny_request, false))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::remote_mcp::{McpRelay, RemoteMcpAsk, AskKind};
    use serde_json::json;

    /// The window's pairing is one per process: tests that stand one in take turns.
    pub(super) static TURN: Mutex<()> = Mutex::new(());

    struct Relay(Mutex<Option<String>>);
    impl McpRelay for Relay {
        fn address(&self) -> Option<String> {
            self.0.lock().unwrap().clone()
        }
        fn open(&self, _on: bool) -> bool {
            true
        }
    }

    fn pairing(label: &str, address: Option<&str>) -> (Arc<RemoteMcp>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("locust-remote-mcp-ui-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let options = Options::new(dir.join(REMOTE_MCP_FILE), Arc::new(Relay(Mutex::new(address.map(str::to_owned)))), Arc::new(|_: &str, _: &serde_json::Value| locust_core::door_tools::ToolResult::refused("No tools here.")));
        (Arc::new(RemoteMcp::new(options)), dir)
    }
    fn words(s: State) -> String {
        let mut rt = rune::Runtime::new(
            s,
            |s, _| col().w_full().children(section(s, &Palette::new(true))).children(card(s, &Palette::new(true))),
            (1200.0, 1200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    }
    fn keys(s: State) -> Vec<String> {
        let mut rt = rune::Runtime::new(
            s,
            |s, _| col().w_full().children(section(s, &Palette::new(true))).children(card(s, &Palette::new(true))),
            (1200.0, 1200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.key).collect()
    }

    #[test]
    fn use_from_anywhere_says_when_another_locust_already_answers() {
        struct Occupied;
        impl McpRelay for Occupied {
            fn address(&self) -> Option<String> { Some("https://relay.test/v1/room/fake/mcp".into()) }
            fn open(&self, _: bool) -> bool { panic!("Settings must keep the relay's refusal reason") }
            fn opening(&self, _: bool) -> locust_core::remote_mcp::McpOpening {
                locust_core::remote_mcp::McpOpening::Occupied
            }
        }
        let options = Options::new(std::path::PathBuf::new(), Arc::new(Occupied),
            Arc::new(|_: &str, _: &serde_json::Value| -> locust_core::door_tools::ToolResult { panic!("refusal calls no tool") }));
        let remote = RemoteMcp::new(options);
        let state = remote.set_enabled(&json!(true));
        let printed = words(State { remote_mcp: Some(state.clone()), ..State::default() });
        assert!(printed.contains("Another Locust already answers here"), "{printed}");
        let drawn = keys(State { remote_mcp: Some(state), ..State::default() });
        assert!(drawn.iter().any(|key| key == "remote-mcp-message"));
        assert!(!drawn.iter().any(|key| key == "remote-mcp-address"));
    }

    // Lane check: the window keeps two things. `SERVICE` holds the one pairing (index.ts's `remoteMcp`, made once and kept
    // until Locust quits), and `State::remote_mcp` holds what the window last drew of it, thrown away for the pairing's
    // new state only when that state changed (the window redraws only then).

    #[test]
    fn keeps_the_one_pairing_it_made_and_makes_one_again_only_while_none_is_held() {
        let (a, dir_a) = pairing("held-a", None);
        let (b, dir_b) = pairing("held-b", None);
        let mut held = None;
        let mut asked = 0;
        // No data folder yet: nothing is made, and nothing is held for the next look to find.
        assert!(held_or_made(&mut held, || { asked += 1; None }).is_none());
        assert!(held.is_none());
        let made = held_or_made(&mut held, || { asked += 1; Some(a.clone()) }).expect("made");
        assert!(Arc::ptr_eq(&made, &a));
        // Held, it is kept: never made again, whatever another make would give.
        let again = held_or_made(&mut held, || { asked += 1; Some(b.clone()) }).expect("held");
        assert!(Arc::ptr_eq(&again, &a));
        assert_eq!(asked, 2);
        let _ = std::fs::remove_dir_all(dir_a);
        let _ = std::fs::remove_dir_all(dir_b);
    }

    #[test]
    fn reads_the_pairing_it_holds_on_every_look_and_keeps_what_it_drew_until_that_changes() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (remote, dir) = pairing("kept", None);
        use_service(remote.clone());
        let mut s = State::default();
        assert!(poll_landed(&mut s), "the first look draws the pairing");
        let drawn = s.remote_mcp.clone().expect("what it drew");
        assert!(!drawn.enabled);
        // Nothing changed: what was drawn is kept, and the window is not redrawn.
        assert!(!poll_landed(&mut s));
        assert_eq!(s.remote_mcp.as_ref(), Some(&drawn));
        // The pairing is the one held, on every look.
        assert!(service(&s).is_some_and(|held| Arc::ptr_eq(&held, &remote)));
        // The pairing changed: what was drawn is thrown away for its new state.
        remote.set_enabled(&json!(true));
        assert!(poll_landed(&mut s));
        assert_eq!(s.remote_mcp.as_ref(), Some(&remote.look()));
        assert_ne!(s.remote_mcp.as_ref(), Some(&drawn));
        assert!(service(&s).is_some_and(|held| Arc::ptr_eq(&held, &remote)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn off_it_says_so_and_on_without_from_anywhere_it_says_what_to_turn_on_first() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (remote, dir) = pairing("off", None);
        use_service(remote.clone());
        let mut s = State::default();
        assert!(poll_landed(&mut s));
        let said = words(State { remote_mcp: s.remote_mcp.clone(), ..State::default() });
        assert!(said.contains(HEADING) && said.contains(LEDE_OFF), "{said}");
        assert!(!said.contains("Copy"));
        remote.set_enabled(&json!(true));
        assert!(poll_landed(&mut s));
        let said = words(State { remote_mcp: s.remote_mcp.clone(), ..State::default() });
        assert!(said.contains("Turn on From anywhere under Your phone first"), "{said}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn on_it_shows_the_address_with_copy_and_each_app_with_its_line_and_remove() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (remote, dir) = pairing("on", Some("https://app.locust.lol/v1/room/r/mcp"));
        use_service(remote.clone());
        remote.set_enabled(&json!(true));
        let sign_in = {
            let remote = remote.clone();
            std::thread::spawn(move || {
                remote.answer(&RemoteMcpAsk {
                    ask: "a".into(),
                    kind: AskKind::Connect,
                    body: json!({"client_id": "c1", "client": "Claude", "redirect": "https://claude.ai/cb", "challenge": "a".repeat(43), "match": "482915"}).to_string(),
                    auth: None,
                })
            })
        };
        let mut s = State::default();
        wait_for_test("the actual pending remote sign-in", || {
            poll_landed(&mut s);
            s.remote_mcp.as_ref().is_some_and(|m| !m.asking.is_empty())
        });
        let said = words(State { remote_mcp: s.remote_mcp.clone(), ..State::default() });
        assert!(said.contains(LEDE_ON) && said.contains("https://app.locust.lol/v1/room/r/mcp") && said.contains(ADDRESS_HELP) && said.contains(RELAY_READS) && said.contains(OPEN_WHILE_USED), "{said}");
        assert!(said.contains("Claude wants to use your Locust team"));
        assert!(said.contains("It sends you back to claude.ai. Allow it only if you started this, and its sign-in page shows 482 915."), "{said}");
        assert!(said.contains(CARD_NOTE));
        let shown = keys(State { remote_mcp: s.remote_mcp.clone(), ..State::default() });
        for key in ["remote-mcp-switch", "remote-mcp-copy", "remote-connect-allow", "remote-connect-deny"] {
            assert!(shown.iter().any(|k| k == key), "{key} in {shown:?}");
        }
        // Allow is the person's, here: pressing the card's Allow button lets the sign-in go on and the card goes.
        let mut rt = rune::Runtime::new(
            s,
            |s, _| col().w_full().children(section(s, &Palette::new(true))).children(card(s, &Palette::new(true))),
            (1200.0, 1200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (x, y) = rt.find("remote-connect-allow").expect("Allow button on screen");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        assert_eq!(sign_in.join().unwrap().status, 200);
        assert!(rt.state.remote_mcp.as_ref().unwrap().asking.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_apps_line_names_where_it_came_from_and_when_with_last_use_only_once_there_is_one() {
        let app = |used: Option<&str>| RemoteMcpApp { id: "a".into(), name: "Claude".into(), host: "claude.ai".into(), added: "2026-11-18T12:00:00.000Z".into(), used: used.map(str::to_owned) };
        assert_eq!(app_line(&app(None)), "claude.ai \u{b7} connected Nov 18");
        assert_eq!(app_line(&app(Some("2026-11-20T12:00:00.000Z"))), "claude.ai \u{b7} connected Nov 18 \u{b7} last used Nov 20");
    }

    #[test]
    // case: asks on a card naming it, where it goes back to, and the digits its page shows
    fn asks_on_a_card_naming_it_where_it_goes_back_to_and_the_digits_its_page_shows() {
        use locust_core::remote_mcp::RemoteMcpAsking;

        let mut s = State::default();
        s.remote_mcp = Some(RemoteMcpState {
            enabled: true,
            address: Some("https://app.locust.lol/v1/room/abc/mcp".into()),
            apps: Vec::new(),
            pending_removals: vec![], asking: vec![RemoteMcpAsking {
                request: "rq".into(),
                name: "Claude".into(),
                host: "claude.ai".into(),
                match_digits: "482913".into(),
                until: 0,
            }],
            message: None,
        });
        let mut rt = rune::Runtime::new(
            s,
            |s, _| col().w_full().children(card(s, &Palette::new(true))),
            (1200.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let els = rt.elements();
        let dialog = els.iter().find(|e| e.key.as_deref() == Some("remote-connect")).expect("remote-connect card");
        assert_eq!(dialog.role, "alertdialog");
        let text: String = els.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Claude wants to use your Locust team"), "{text}");
        assert!(text.contains("It sends you back to claude.ai."), "{text}");
        assert!(text.contains("482 913"), "{text}");
        let allow_pos = text.find("Allow").expect("Allow button");
        let deny_pos = text.find("Deny").expect("Deny button");
        assert!(allow_pos < deny_pos, "Allow should appear before Deny in {text}");

        // Empty asking list renders no card at all.
        let mut empty = State::default();
        empty.remote_mcp = Some(RemoteMcpState {
            enabled: true,
            address: None,
            apps: Vec::new(),
            pending_removals: vec![], asking: Vec::new(),
            message: None,
        });
        assert!(card(&empty, &Palette::new(true)).is_none());
    }

    #[test]
    // case: is answered on every screen, and only from the window
    fn is_answered_on_every_screen_and_only_from_the_window() {
        use locust_core::remote_mcp::RemoteMcpAsking;

        let asking = vec![RemoteMcpAsking {
            request: "rq-screen".into(),
            name: "Claude".into(),
            host: "claude.ai".into(),
            match_digits: "482913".into(),
            until: 0,
        }];
        // Rendered through the real top-level window view (main.rs::view) on both Home and Settings screens.
        for on_settings in [false, true] {
            let mut s = State::default();
            if on_settings {
                s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
            }
            s.remote_mcp = Some(RemoteMcpState {
                enabled: true,
                address: Some("https://app.locust.lol/v1/room/abc/mcp".into()),
                apps: Vec::new(),
                pending_removals: vec![], asking: asking.clone(),
                message: None,
            });
            let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 900.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            let els = rt.elements();
            assert!(
                els.iter().any(|e| e.key.as_deref() == Some("remote-connect")),
                "remote-connect card must appear on screen (on_settings={on_settings})"
            );
            assert!(els.iter().any(|e| e.key.as_deref() == Some("remote-connect-allow")));
            assert!(els.iter().any(|e| e.key.as_deref() == Some("remote-connect-deny")));
        }
    }

    #[test]
    // case: gives Settings the address for Claude, and each app with Remove
    fn gives_settings_the_address_for_claude_and_each_app_with_remove() {
        let mut s = State::default();
        s.remote_mcp = Some(RemoteMcpState {
            enabled: true,
            address: Some("https://app.locust.lol/v1/room/abc/mcp".into()),
            pending_removals: vec![], asking: Vec::new(),
            apps: vec![RemoteMcpApp {
                id: "g1".into(),
                name: "Claude".into(),
                host: "claude.ai".into(),
                added: "2026-10-29T10:00:00.000Z".into(),
                used: None,
            }],
            message: None,
        });
        let said = words(s);
        assert!(said.contains("Use from anywhere"), "{said}");
        assert!(
            said.contains("In Claude, open Settings, then Connectors, choose Add custom connector, and paste this address:"),
            "{said}"
        );
        assert!(said.contains("https://app.locust.lol/v1/room/abc/mcp"), "{said}");
        assert!(said.contains("Claude"), "{said}");
        assert!(said.contains("claude.ai \u{b7} connected Oct 29"), "{said}");
        assert!(said.contains("Remove"), "{said}");

        let mut off_state = State::default();
        off_state.remote_mcp = Some(RemoteMcpState {
            enabled: false,
            address: None,
            apps: Vec::new(),
            pending_removals: vec![], asking: Vec::new(),
            message: None,
        });
        let mut rt = rune::Runtime::new(
            off_state,
            |s, _| col().w_full().children(section(s, &Palette::new(true))),
            (1200.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let els = rt.elements();
        let sw = els.iter().find(|e| e.key.as_deref() == Some("remote-mcp-switch")).expect("switch");
        assert!(!crate::look::controls::switch_track_is_on(&els, sw, &crate::look::controls::Look::new(true)));
        let off_text: String = els.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        assert!(!off_text.contains("app.locust.lol"), "{off_text}");
    }

    fn on_state_with_stay(stay: StayingReachable) -> State {
        let mut s = State::default();
        s.remote_mcp = Some(RemoteMcpState {
            enabled: true,
            address: Some("https://app.locust.lol/v1/room/abc/mcp".into()),
            pending_removals: vec![], asking: Vec::new(),
            apps: Vec::new(),
            message: None,
        });
        s.remote_mcp_stay = Some(stay);
        s
    }

    #[test]
    // case: says no app can open a Locust that quit, and offers to keep it running
    fn says_no_app_can_open_a_locust_that_quit_and_offers_to_keep_it_running() {
        let said = words(on_state_with_stay(StayingReachable::default()));
        assert!(said.contains("once it quits, nothing on this computer can open it"), "{said}");
        assert!(said.contains("and start it when you sign in to Windows."), "{said}");
        assert!(said.contains("Keep it running"), "{said}");
    }

    #[test]
    // case: says it stays reachable once both are on, with no button
    fn says_it_stays_reachable_once_both_are_on_with_no_button() {
        let both_on = words(on_state_with_stay(StayingReachable {
            keep_running: true,
            open_at_login: true,
            login_item_available: true,
            platform: None,
        }));
        assert!(
            both_on.contains("Locust stays reachable while this computer is on and awake: it starts when you sign in to Windows, and it keeps running in the tray"),
            "{both_on}"
        );
        assert!(!both_on.contains("Keep it running"), "{both_on}");

        // Where Windows sign-in cannot be set, the tray alone is enough.
        let tray_only = words(on_state_with_stay(StayingReachable {
            keep_running: true,
            open_at_login: false,
            login_item_available: false,
            platform: None,
        }));
        assert!(
            tray_only.contains("Locust stays reachable while this computer is on and awake: it keeps running"),
            "{tray_only}"
        );
        assert!(!tray_only.contains("Keep it running"), "{tray_only}");

        let login_only = words(on_state_with_stay(StayingReachable {
            keep_running: false,
            open_at_login: true,
            login_item_available: true,
            platform: None,
        }));
        assert!(login_only.contains("Keep it running"), "{login_only}");

        let keep_only_when_login_available = words(on_state_with_stay(StayingReachable {
            keep_running: true,
            open_at_login: false,
            login_item_available: true,
            platform: None,
        }));
        assert!(keep_only_when_login_available.contains("Keep it running"), "{keep_only_when_login_available}");
    }

    #[test]
    // case: turns on only what is off and can be on, and turns nothing off
    fn turns_on_only_what_is_off_and_can_be_on_and_turns_nothing_off() {
        let mut stay = StayingReachable::default();
        let mut keep_calls = Vec::new();
        let mut login_calls = Vec::new();
        keep_it_running(&mut stay, &mut |v| keep_calls.push(v), &mut |v| login_calls.push(v));
        assert_eq!(keep_calls, vec![true]);
        assert_eq!(login_calls, vec![true]);
        assert!(stay.keep_running && stay.open_at_login);

        keep_calls.clear();
        login_calls.clear();
        let mut unavailable = StayingReachable {
            keep_running: true,
            open_at_login: false,
            login_item_available: false,
            platform: None,
        };
        keep_it_running(&mut unavailable, &mut |v| keep_calls.push(v), &mut |v| login_calls.push(v));
        assert!(keep_calls.is_empty());
        assert!(login_calls.is_empty());
        assert!(unavailable.keep_running && !unavailable.open_at_login);
    }

    std::thread_local! {
        static LOGIN_FILE: std::cell::RefCell<Option<std::path::PathBuf>> =
            const { std::cell::RefCell::new(None) };
    }

    pub(super) fn test_login_file() -> Option<std::path::PathBuf> {
        LOGIN_FILE.with(|file| file.borrow().clone())
    }

    #[test]
    // case: is given the Startup switches themselves, and the relay says so when Locust is not running
    fn is_given_the_startup_switches_themselves_and_the_relay_says_so_when_locust_is_not_running() {
        use locust_core::keep_awake::{BACKGROUND_FILE, read_keep_running};
        use locust_core::login_item::LoginItem;
        use locust_core::store::Store;

        let root = std::env::temp_dir().join(format!(
            "locust-remote-mcp-keep-running-{}-{}",
            std::process::id(),
            locust_core::invariants::unique_nanos(),
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                LOGIN_FILE.with(|file| *file.borrow_mut() = None);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let background = store.root().join(BACKGROUND_FILE);
        let login_file = root.join("LaunchAgents").join("lol.locust.native.plist");
        LOGIN_FILE.with(|file| *file.borrow_mut() = Some(login_file.clone()));
        let login = || LoginItem::new(
            crate::os_hosts::LaunchAgent { file: test_login_file().expect("temporary login host") },
            true,
            "locust-native",
            "darwin",
        ).read();

        let open = |store: &Store, login_available, restart| {
            let mut s = on_state_with_stay(StayingReachable::default());
            s.data = Some(store.clone());
            crate::settings_panel::open(&mut s);
            crate::settings_panel::finish_io_test(&mut s);
            if login_available {
                s.settings_panel.login_item = login();
            }
            if restart {
                s.remote_mcp_stay = None;
            }
            let mut rt = rune::Runtime::new(
                s,
                |s, _| {
                    let p = Palette::new(true);
                    col().w_full().children(section(s, &p))
                        .child(crate::quit_guard_dialog::startup_section(s, &p))
                },
                (1200.0, 1200.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt
        };
        let press = |rt: &mut rune::Runtime<State>| {
            let (x, y) = rt.find("remote-mcp-keep-running").expect("Keep it running button");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.05);
            rt.settle_all();
            rt.frame(0.0);
        };
        let startup_on = |rt: &rune::Runtime<State>, key: &str| {
            let nodes = rt.elements();
            let switch = nodes.iter().find(|el| el.key.as_deref() == Some(key)).expect("real Startup switch");
            crate::look::controls::switch_track_is_on(&nodes, switch, &crate::look::controls::Look::new(true))
        };

        let mut rt = open(&store, true, false);
        assert!(!read_keep_running(&background));
        assert!(!login().open_at_login);
        press(&mut rt);

        assert!(read_keep_running(&background), "the window button must save the actual Startup file");
        assert!(login().open_at_login, "the window button must reach the Startup login host");
        assert!(
            std::fs::read_to_string(&login_file).unwrap().contains("--background"),
            "the login host launches the app in the background",
        );
        assert!(rt.state.settings_panel.keep_running);
        assert!(rt.state.settings_panel.login_item.open_at_login);
        assert!(startup_on(&rt, "settings-keep-running"));
        assert!(startup_on(&rt, "settings-login-item"));
        assert!(rt.find("remote-mcp-keep-running").is_none());

        let reopened = open(&store, true, true);
        assert!(reopened.state.settings_panel.keep_running, "Settings reloads the saved preference");
        assert!(reopened.state.settings_panel.login_item.open_at_login);
        assert!(reopened.find("remote-mcp-reachable").is_some());
        assert!(reopened.find("remote-mcp-keep-running").is_none());

        // This test binary is not packaged. If sign-in is unavailable, only save the tray preference.
        let unavailable = Store::new(root.join("native-unavailable"), root.join("electron")).unwrap();
        let unavailable_login = root.join("LaunchAgents").join("must-not-be-created.plist");
        LOGIN_FILE.with(|file| *file.borrow_mut() = Some(unavailable_login.clone()));
        let mut rt = open(&unavailable, false, true);
        assert!(!rt.state.settings_panel.login_item.available);
        press(&mut rt);
        assert!(read_keep_running(&unavailable.root().join(BACKGROUND_FILE)));
        assert!(startup_on(&rt, "settings-keep-running"));
        assert!(!rt.state.settings_panel.login_item.open_at_login);
        assert!(!unavailable_login.exists(), "do not touch a login item when it is unavailable");
        assert!(rt.find("remote-mcp-reachable").is_some());

        // Same source-level check as Electron; this does not exercise the relay.
        assert!(include_str!("../../../relay/src/room.ts").contains(
            "nothing there can open it. Open Locust there and try again. To keep it reachable, turn on Keep it running under Use from anywhere"
        ));
    }
}

#[cfg(test)]
#[path = "remote_mcp_grant_press_tests.rs"]
mod grant_press_tests;

#[cfg(test)]
#[path = "remote_mcp_settings_parity_tests.rs"]
mod settings_parity_tests;

#[cfg(test)]
mod worker_tests {
    use super::*;
    use rune::{Runtime, Env, Cx};
    use std::{sync::{mpsc, atomic::AtomicUsize}, time::{Duration, Instant}};

    struct HeldRelay {
        address: Mutex<String>,
        once: Mutex<Option<(mpsc::Sender<()>,mpsc::Receiver<()>)>>,
        calls: AtomicUsize,
        window: std::thread::ThreadId,
    }
    impl HeldRelay {
        fn new(address:&str)->Arc<Self> {
            Arc::new(Self { address:Mutex::new(address.to_owned()),once:Mutex::new(None),
                calls:AtomicUsize::new(0),window:std::thread::current().id() })
        }
        fn hold(&self)->(mpsc::Receiver<()>,mpsc::Sender<()>) {
            let (entered,waiting)=mpsc::channel();
            let (release,held)=mpsc::channel();
            *self.once.lock().unwrap()=Some((entered,held));
            (waiting,release)
        }
    }
    impl McpRelay for HeldRelay {
        fn address(&self)->Option<String> {
            assert_ne!(std::thread::current().id(),self.window,"a remote MCP look held the window itself");
            self.calls.fetch_add(1,Ordering::SeqCst);
            let once=self.once.lock().unwrap().take();
            if let Some((entered,held))=once {
                entered.send(()).unwrap();
                held.recv_timeout(Duration::from_secs(30)).expect("the test did not release the read");
            }
            Some(self.address.lock().unwrap().clone())
        }
        fn open(&self,_:bool)->bool { panic!("a read cannot change the relay") }
    }

    struct Profile { root:PathBuf, store:locust_core::store::Store }
    impl Profile {
        fn new()->Self {
            let root=std::env::temp_dir().join(format!("locust-remote-read-{}",locust_core::invariants::unique_nanos()));
            let store=locust_core::store::Store::new(root.join("native"),root.join("electron")).unwrap();
            std::fs::create_dir_all(store.root()).unwrap();
            std::fs::write(store.root().join(REMOTE_MCP_FILE),r#"{"v":1,"enabled":true,"grants":[]}"#).unwrap();
            Self{root,store}
        }
    }
    impl Drop for Profile { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.root); } }

    fn mounted(profile:&Profile,relay:Arc<dyn McpRelay>)->(Box<Runtime<State>>,mpsc::Receiver<()>) {
        let mut s=State::default();
        s.data=Some(profile.store.clone());
        s.engine=Some(Kind::Native);
        s.browser.initialized=true;
        s.remote_mcp_read.relay=Some(relay);
        crate::pages::show(&mut s,crate::pages::Page::Settings);
        s.settings_panel.page=Some(crate::settings_pages::SettingsPageId::App);
        s.reduced_motion.set(true);
        let (send,recv)=mpsc::channel();
        set_waker(&mut s,Arc::new(move ||{let _=send.send(());}));
        let mut rt=Box::new(Runtime::new(s,|s,_:&mut Cx<State>|crate::settings_panel::view(s,&Palette::new(true)),
            (1200.,2600.),Env::new(true,1.)));
        rt.frame(0.);rt.settle_all();rt.frame(1.);
        (rt,recv)
    }
    fn draw(rt:&mut Runtime<State>) { rt.frame(0.);rt.settle_all();rt.frame(1.); }
    fn element(rt:&Runtime<State>,key:&str)->rune::ElementInfo {
        rt.elements().into_iter().find(|e|!e.exiting && e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"))
    }
    fn landed(rt:&mut Runtime<State>,woke:&mpsc::Receiver<()>,address:&str) {
        let until=Instant::now()+Duration::from_secs(30);
        loop {
            if rt.state.remote_mcp.as_ref().and_then(|s|s.address.as_deref())==Some(address) { return; }
            woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the pairing read did not wake");
            rt.update_if(|s,_|poll(s));draw(rt);
        }
    }

    // RemoteMcpSettings.tsx:44–52: the first asynchronous host answer may be
    // held; unknown is not empty, and the rest of the window is still live.
    #[test]
    fn job217_remote_mcp_first_load_and_later_look_keep_the_window_live() {
        let profile=Profile::new();
        let relay=HeldRelay::new("https://fixture.invalid/first/mcp");
        let (waiting,release)=relay.hold();
        let (mut rt,woke)=mounted(&profile,relay.clone());
        rt.update_if(|s,_|poll(s));
        waiting.recv_timeout(Duration::from_secs(30)).unwrap();
        draw(&mut rt);
        assert!(rt.state.remote_mcp.is_none());
        assert!(!element(&rt,"remote-mcp-switch").focusable);
        let (x,y)=rt.find("remote-mcp-switch").unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.);
        assert!(rt.state.phone_anywhere_link.remote_mcp_change.is_none());
        let (x,y)=rt.find("settings-search").unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);
        rt.key(rune::Key::Text("App".into()).into());rt.frame(0.);
        assert!(element(&rt,"settings-search").focused);
        assert_eq!(rt.state.settings_panel.search.text,"App");
        for _ in 0..3 { rt.update_if(|s,_|poll(s)); }
        assert_eq!(relay.calls.load(Ordering::SeqCst),1,"the held singleton load has only one reader");
        release.send(()).unwrap();
        landed(&mut rt,&woke,"https://fixture.invalid/first/mcp");
        rt.update(|s,_|s.settings_panel.search.text.clear());draw(&mut rt);
        assert!(element(&rt,"remote-mcp-switch").focusable);
        assert_eq!(element(&rt,"remote-mcp-address").text.as_deref(),Some("https://fixture.invalid/first/mcp"));

        // The next actual look is held while the last real on/address stays.
        let (waiting,release)=relay.hold();
        *relay.address.lock().unwrap()="https://fixture.invalid/new/mcp".into();
        while woke.try_recv().is_ok() {}
        rt.update_if(|s,_|poll(s));
        waiting.recv_timeout(Duration::from_secs(30)).unwrap();
        draw(&mut rt);
        assert_eq!(element(&rt,"remote-mcp-address").text.as_deref(),Some("https://fixture.invalid/first/mcp"));
        rt.update_if(|s,_|poll(s));
        assert!(rt.state.remote_mcp.as_ref().unwrap().enabled);
        release.send(()).unwrap();
        landed(&mut rt,&woke,"https://fixture.invalid/new/mcp");

        // A known unchanged answer is consumed, not used to start its own
        // next read. A wake from the *existing* poll cannot feed a new loop.
        while woke.try_recv().is_ok() {}
        rt.update_if(|s,_|poll(s));
        wait_for_test("the unchanged MCP look",||!rt.state.remote_mcp_read.job.is_pending());
        assert!(!poll(&mut rt.state));
        assert!(!rt.state.remote_mcp_read.job.is_pending());
    }

    #[test]
    fn job218_remote_app_asking_raises_one_desktop_notice_only_while_away(){
        use locust_core::remote_mcp::{RemoteMcpAsk,AskKind};
        let profile=Profile::new();
        let relay=HeldRelay::new("https://fixture.invalid/mcp");
        let (mut rt,woke)=mounted(&profile,relay);
        let shown=Arc::new(Mutex::new(Vec::<(String,String)>::new()));
        let notices=shown.clone();
        rt.update(|s,_|{
            s.window_focused=false;
            crate::attention_watch::capture_desktop_test(s,Arc::new(move|title,body,_|{
                notices.lock().unwrap().push((title.to_owned(),body.to_owned()));
            }));
        });
        rt.update_if(|s,_|poll(s));
        landed(&mut rt,&woke,"https://fixture.invalid/mcp");
        let remote=rt.state.remote_mcp_read.owner.as_ref().unwrap().remote.clone();
        let worker=remote.clone();
        let ask=std::thread::spawn(move||worker.answer(&RemoteMcpAsk{
            ask:"fixture-connect".into(),kind:AskKind::Connect,auth:None,
            body:serde_json::json!({"client_id":"fixture-app","client":"Fixture app","redirect":"https://fixture.test/return","challenge":"a".repeat(43),"match":"123456"}).to_string()
        }));
        let until=Instant::now()+Duration::from_secs(30);
        while shown.lock().unwrap().is_empty(){
            woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the actual app request wakes the window");
            rt.update_if(|s,_|poll(s));
        }
        assert_eq!(*shown.lock().unwrap(),[("Fixture app wants to use your Locust team".into(),"Allow or deny it in Locust’s window. Nothing is connected until you do.".into())]);
        rt.update_if(|s,_|poll(s));
        assert_eq!(shown.lock().unwrap().len(),1,"a repeated look is not another desktop notification");
        remote.dispose();ask.join().unwrap();
        rt.update(|s,_|s.window_focused=true);
        let worker=remote.clone();
        let next=std::thread::spawn(move||worker.answer(&RemoteMcpAsk{
            ask:"fixture-connect-two".into(),kind:AskKind::Connect,auth:None,
            body:serde_json::json!({"client_id":"fixture-app-two","client":"Other fixture","redirect":"https://fixture.test/return","challenge":"b".repeat(43),"match":"123456"}).to_string()
        }));
        wait_for_test("the second app's real asked callback",||{
            rt.state.remote_mcp_read.owner.as_ref().unwrap().signal.asked.lock().unwrap().len()==1
        });
        rt.update_if(|s,_|poll(s));
        assert_eq!(shown.lock().unwrap().len(),1,"focused does not notify");
        remote.dispose();next.join().unwrap();
    }

    #[test]
    fn job217_remote_mcp_a_held_first_owner_cannot_land_on_another_profile() {
        let first=Profile::new();let second=Profile::new();
        let old=HeldRelay::new("https://fixture.invalid/old/mcp");
        let new=HeldRelay::new("https://fixture.invalid/new/mcp");
        let (waiting_old,release_old)=old.hold();
        let (waiting_new,release_new)=new.hold();
        let (mut rt,woke)=mounted(&first,old);
        rt.update_if(|s,_|poll(s));
        waiting_old.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update(|s,_|{s.data=Some(second.store.clone());s.remote_mcp_read.relay=Some(new);poll(s);});
        assert!(rt.state.remote_mcp.is_none());
        release_old.send(()).unwrap();
        waiting_new.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update_if(|s,_|poll(s));draw(&mut rt);
        assert!(rt.state.remote_mcp_read.owner.is_none());
        assert!(rt.state.remote_mcp.is_none());
        assert!(!element(&rt,"remote-mcp-switch").focusable);
        release_new.send(()).unwrap();
        landed(&mut rt,&woke,"https://fixture.invalid/new/mcp");
        assert_eq!(element(&rt,"remote-mcp-address").text.as_deref(),Some("https://fixture.invalid/new/mcp"));
        assert_eq!(rt.state.remote_mcp_read.owner.as_ref().unwrap().profile,second.store.root());
    }
}
