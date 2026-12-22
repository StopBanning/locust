//! `a-beta-can-report-itself.test.ts`, the window's half: Settings > Report a problem, Show the log, the panic hook
//! `main` starts before the window opens, and the missions this run deleted, checked on every history read. Electron's
//! cases read `index.ts` and `Screens.tsx`; these draw the section, press it, delete through the one delete the window
//! takes, read the history as the window does, and read the log left in a temporary data folder.
use super::*;
use crate::store::Store;
use locust_core::diagnostic_log::{self, DeletedThisSession, LOG_FILE};
use rune::{Env, Runtime};
use crate::{native, poll, refresh_recent, Kind};
use std::path::{Path, PathBuf};

static TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static HOOK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn data() -> (Dirs, Store, native::hooks::Guard) {
    let (dirs, store) = own_data();
    let hook = native::hooks::install(store.clone(), None);
    (dirs, store, hook)
}

/// A data folder of this test's own that the engine is never pointed at: no history read the window makes, in this
/// test or one still running from another, reads it.
fn own_data() -> (Dirs, Store) {
    let root = std::env::temp_dir().join(format!(
        "locust-report-{}-{}",
        std::process::id(),
        TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
    (Dirs(root), store)
}

fn log(root: &Path) -> String {
    std::fs::read_to_string(root.join(LOG_FILE)).unwrap_or_default()
}

fn section(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| settings_section(s, &Palette::new(true)), (900.0, 600.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn words(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter_map(|e| e.text.or(e.label)).collect::<Vec<_>>().join("\n")
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

/// A finished record on disk, as the ledger writes one, with a prompt that must never reach the log.
fn record(store: &Store, id: &str, prompt: &str) {
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let created = serde_json::json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": at,
        "metadata": {"missionId": id, "runId": format!("run_{id}"), "prompt": prompt, "runtime": "codex",
            "model": "account-default", "requestedRouteId": "codex", "resolvedRouteId": "codex-account:default",
            "cliVersion": "test", "workspaceId": "ws_test", "sandbox": "read-only", "executionPolicyVersion": 1, "createdAt": at}});
    let ended = serde_json::json!({"schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": 2, "occurredAt": at,
        "event": {"id": "e1", "runId": format!("run_{id}"), "missionId": id, "sequence": 1, "occurredAt": at,
            "sourceAdapter": "codex", "type": "run.completed", "payload": {}}});
    std::fs::write(store.ledger_dir().unwrap().join(format!("{id}.jsonl")), format!("{created}\n{ended}\n")).unwrap();
}

/// Read the history as the window does: one `refresh_recent`, then `poll` until the read lists `id` (or a while passes).
/// The record is on disk before the read, so one read lists it. Asking again before `poll` took the answer threw that
/// answer away (`Latest::request` drops one landed and not taken): in a release build the read and the team's land
/// within one pass, so every pass asked again and dropped the answer it was waiting for.
fn read_history(store: &Store, id: &str) -> Runtime<State> {
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.data = Some(store.clone());
    let mut rt = Runtime::new(s, |_, _| rune::col(), (400.0, 300.0), Env::new(true, 1.0));
    rt.update(|s, _| refresh_recent(s));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut now = 0.0;
    while !rt.state.recent.iter().any(|r| r.id == id) && std::time::Instant::now() < deadline {
        rt.update(move |s, tx| {
            poll(s, now, tx);
        });
        now += 0.1;
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    rt
}

/// Delete one conversation through the one delete the window takes, then forge its record back onto disk, as
/// Electron's note says the finding was proven.
fn deleted_then_back(id: &str, prompt: &str) -> (Dirs, Store, native::hooks::Guard) {
    let (dirs, store, hook) = data();
    record(&store, id, prompt);
    let mut s = State::default();
    s.data = Some(store.clone());
    crate::sidebar::delete_conversation(&mut s, &store, &[id.to_owned()]).unwrap();
    record(&store, id, prompt);
    (dirs, store, hook)
}

// ---- nothing is uploaded, which the app says on screen ----

// case: starts the crash reporter with uploading off
#[test]
fn panics_are_kept_on_this_machine_as_settings_says() {
    let (_dirs, store, _hook) = data();
    {
        let _held = HOOK.lock().unwrap_or_else(|e| e.into_inner());
        diagnostic_log::install_panic_hook(store.root().to_path_buf());
        let _ = std::thread::Builder::new().name("main".into()).spawn(|| std::panic::panic_any("window gone")).unwrap().join();
        drop(std::panic::take_hook());
    }
    assert!(log(store.root()).contains("panic: the window stopped: thread 'main' panicked at "), "kept in the data folder's own log");
    let mut s = State::default();
    s.data = Some(store.clone());
    // Screens.tsx:3692–3696 puts the "Nothing is uploaded" sentence in Privacy & local data.
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Privacy);
    let mut privacy = Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1215.0, 4000.0), Env::new(true, 1.0));
    privacy.frame(0.0);
    assert!(words(&privacy).contains("Nothing is uploaded."));
    // Screens.tsx:1527–1534 gives the specific assurance about the log under Report a problem.
    let mut report = section(privacy.state);
    press(&mut report, "how-it-works-report-a-problem");
    assert!(words(&report).contains("Nothing in it leaves this machine unless you send it."));
}

// case: starts it before the app is ready, since a startup crash is one worth catching
#[test]
fn main_begins_the_log_before_the_window_opens() {
    let main = include_str!("../main.rs");
    let body = &main[main.find("\nfn main() {").expect("fn main")..];
    let begun = body.find("locust_core::diagnostic_log::begin(").expect("main begins the log");
    let opened = body.find("App::new(AppSpec").expect("main opens the window");
    assert!(begun < opened, "the hook and the first line come before the window");
}

// ---- a person can find the log before they need it ----

// case: has a place in Settings that says what to send
#[test]
fn settings_has_report_a_problem_and_show_the_log() {
    let said = words(&section(State::default()));
    assert!(said.contains("Report a problem") && said.contains("Show the log"), "{said}");
}

// case: says what is in it, because sending a file is a decision
#[test]
fn settings_says_what_the_log_holds() {
    // Screens.tsx:1527–1534 puts the same words in the initially closed More.
    let mut rt = section(State::default());
    assert!(!words(&rt).contains("what happened, never what was said"));
    press(&mut rt, "how-it-works-report-a-problem");
    assert!(words(&rt).contains("what happened, never what was said"));
}

// case: reveals rather than opens
#[test]
fn show_the_log_reveals_the_file() {
    let (_dirs, store, _hook) = data();
    let mut s = State::default();
    s.data = Some(store.clone());
    s.feedback_dialog.suppress_os_open = true;
    let mut rt = section(s);
    press(&mut rt, "settings-show-log");
    assert_eq!(rt.state.feedback_dialog.revealed.as_deref(), Some(store.root().join(LOG_FILE).as_path()));
    assert!(rt.state.settings_panel.error.is_empty(), "revealed, not said as a path to go and open");
}

// case: takes no path from the renderer at all
#[test]
fn show_the_log_takes_no_path() {
    let (_dirs, store, _hook) = data();
    let mut s = State::default();
    s.data = Some(store.clone());
    s.feedback_dialog.suppress_os_open = true;
    s.feedback_dialog.saved_path = Some("/somewhere/else.txt".into());
    let mut rt = section(s);
    press(&mut rt, "settings-show-log");
    // The press carries nothing; the only answer is the data folder's own log.
    assert_eq!(rt.state.feedback_dialog.revealed, Some(store.root().join("locust-errors.log")));
    let mut none = State::default();
    none.feedback_dialog.suppress_os_open = true;
    let mut rt = section(none);
    press(&mut rt, "settings-show-log");
    assert_eq!(rt.state.feedback_dialog.revealed, None, "no data folder, nothing revealed");
}

// ---- a mission that comes back says so ----

// case: remembers what it deleted
//
// The list is one per process, and every history read checks itself against it. This test's store is its own and
// never the engine's (it holds no hook), so a history read another test left running (a `refresh_recent` job reads
// whichever store the engine holds) cannot list this conversation back off it. The read below is one: begun before
// the delete, checked after it, as an unfinished read from another test would be. Pointed at this test's store, it
// lists the conversation and takes it off the list, which is how this test failed in a whole-package run.
#[test]
fn a_delete_is_remembered_and_written() {
    let (_dirs, store) = own_data();
    // A random UUID can contain a card-shaped run of digits across its hyphens, which the log correctly scrubs.
    // This one test uses this prefix. Its process ID is a u32, so it cannot produce the 13 digits that pattern needs.
    let id = format!("m_gone_fixture_p{}", std::process::id());
    record(&store, &id, "Plan the launch");
    let in_flight = native::list_recent(native::MAX_LISTED_MISSIONS, true);
    let mut s = State::default();
    s.data = Some(store.clone());
    crate::sidebar::delete_conversation(&mut s, &store, std::slice::from_ref(&id)).unwrap();
    if let (Some(listed), Some(engine)) = (in_flight, native::store()) {
        diagnostic_log::this_session().check_read(engine.root(), listed.summaries.iter().map(|m| m.mission_id.as_str()));
    }
    assert!(diagnostic_log::this_session().knows(&id));
    assert!(log(store.root()).contains(&format!("mission-deleted: {id}\n")), "{}", log(store.root()));
}

// case: checks every history read against that list
#[test]
fn a_history_read_that_brings_one_back_is_written() {
    let (_dirs, store, _hook) = deleted_then_back("m_back_2", "Plan the launch");
    let rt = read_history(&store, "m_back_2");
    assert!(rt.state.recent.iter().any(|r| r.id == "m_back_2"), "the record is listed again");
    assert!(log(store.root()).contains("deleted-mission-returned: m_back_2\n"), "{}", log(store.root()));
    assert!(!diagnostic_log::this_session().knows("m_back_2"), "said once");
}

// case: records ids and never a prompt, because this file is made to be sent
#[test]
fn the_log_names_ids_never_prompts() {
    let (_dirs, store, _hook) = deleted_then_back("m_back_3", "Draft the confidential memo");
    let _rt = read_history(&store, "m_back_3");
    let text = log(store.root());
    assert!(text.contains("mission-deleted: m_back_3") && text.contains("deleted-mission-returned: m_back_3"), "{text}");
    assert!(!text.contains("confidential") && !text.contains("Draft the"), "{text}");
}

// case: forgets across restarts, since a durable list of deletions is the opposite of the point
#[test]
fn the_deleted_list_is_in_memory_only() {
    // Do not install this store in the engine. A history job can list the record
    // before deletion, then consume its in-memory ID with check_read after
    // deletion. No other test can list this private store.
    let (_dirs, store) = own_data();
    record(&store, "m_gone_4", "Plan the launch");
    let mut s = State::default();
    s.data = Some(store.clone());
    crate::sidebar::delete_conversation(&mut s, &store, &["m_gone_4".to_owned()]).unwrap();
    assert!(diagnostic_log::this_session().knows("m_gone_4"));
    // A new run starts with a new, empty list.
    assert!(!DeletedThisSession::default().knows("m_gone_4"));
    // Nothing in the data folder keeps the list: the id is only in the log line and the trashed record's own name.
    for entry in std::fs::read_dir(store.root()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() && path.file_name().is_some_and(|n| n != LOG_FILE) {
            assert!(!std::fs::read_to_string(&path).unwrap_or_default().contains("m_gone_4"), "{path:?}");
        }
    }
}


// ---- a report says which build it came from ----

/// The commit this build was given in the shell that built it (LOCUST_BUILD_COMMIT), or "dev" when it was given none.
fn this_builds_commit() -> &'static str {
    option_env!("LOCUST_BUILD_COMMIT").map(str::trim).filter(|c| !c.is_empty()).unwrap_or("dev")
}

// shared/report-problem.ts's body line, `Locust ${facts.version} on ${systemName(facts)}`, with the version said as
// `--version` says it: "0.883.0 (dev)". Saved, emailed and sent alike.
#[test]
fn a_saved_or_sent_report_says_the_version_and_the_commit() {
    let said = format!("Locust {} ({}) on ", env!("CARGO_PKG_VERSION"), this_builds_commit());
    let mut s = State::default();
    s.feedback_dialog.suppress_os_open = true;
    s.feedback_dialog.description.text = "The plan card stayed empty.".into();
    let mut rt = Runtime::new(s, |_, _| rune::col(), (400.0, 300.0), Env::new(true, 1.0));
    rt.update(|s, tx| save_file(s, tx));
    let Some(FeedbackSent::File(file)) = rt.state.feedback_dialog.last_sent.clone() else { panic!("saved") };
    assert!(file.contains(&said), "{file}");
    rt.update(|s, _| send_issue(s));
    let Some(FeedbackSent::Issue(url)) = rt.state.feedback_dialog.last_sent.clone() else { panic!("sent") };
    let body = url::Url::parse(&url).unwrap().query_pairs().next().unwrap().1.into_owned();
    assert!(body.contains(&said), "{body}");
    rt.update(|s, _| send_email(s));
    let Some(FeedbackSent::Email(mail)) = rt.state.feedback_dialog.last_sent.clone() else { panic!("emailed") };
    let commit_part = format!("({})%20on%20", this_builds_commit());
    assert!(mail.contains(&commit_part), "{mail}");
}
