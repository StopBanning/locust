use super::*;
use rune::{Env, Runtime};
use std::{path::{Path, PathBuf}, process::Command, sync::{Arc, Mutex}};

const REFUSAL: &str = "A run is live in that worktree. Stop it first.";
const CODEC: &str = "tm_codec";

struct Fixture {
    root: PathBuf,
    work: PathBuf,
    tree: PathBuf,
    engine: Arc<Mutex<Vec<String>>>,
    rt: Runtime<State>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn git(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(folder).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-own-copy-live-{}-{}", std::process::id(), std::thread::current().name().unwrap().rsplit("::").next().unwrap()));
        Self::new_in(root)
    }

    fn new_in(root: PathBuf) -> Self {
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(root.join("electron")).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        std::fs::write(work.join("README.md"), "project\n").unwrap();
        git(&work, &["add", "README.md"]);
        git(&work, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.test", "-c", "commit.gpgsign=false", "commit", "-qm", "first"]);
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("teammates.json", &serde_json::json!({
            "schemaVersion": 1,
            "teammates": [],
            "missionOwners": {"m_codec": CODEC, "m_other": "tm_other"},
            "settings": {}
        })).unwrap();
        let tree = Manager::new(&work).ensure(CODEC, "Codec", None).unwrap();
        let engine = Arc::new(Mutex::new(Vec::new()));
        let mut s = State::default();
        s.mission_owners = locust_core::people::roster_owners(&store, &locust_core::people::team(&store).unwrap());
        s.data = Some(store);
        s.home.folder_path = Some(work.to_string_lossy().into());
        reload(&mut s, Some(work.to_string_lossy().into()));
        wait_for_list_test(&mut s);
        s.settings_panel.own_copies.as_mut().unwrap().live_fixture = Some(engine.clone());
        let mut rt = Runtime::new(
            s, |s, _| section(s, &Palette::new(true)), (900.0, 600.0), Env::new(true, 1.0),
        );
        rt.frame(0.0);
        Self { root, work, tree, engine, rt }
    }

    fn press(&mut self, action: &str) {
        let key = format!("own-copy-{action}-{CODEC}");
        let (x, y) = self.rt.find(&key).unwrap_or_else(|| panic!("{key} is drawn"));
        assert_eq!(self.rt.element_at(x, y).and_then(|hit| hit.key().map(str::to_owned)).as_deref(), Some(key.as_str()), "the pointer is over the actual button");
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.rt.frame(0.0);
        self.rt.update(|s, _| wait_for_remove_test(s));
        // Only the render's virtual clock advances, as in the window driver's click helper.
        for _ in 0..40 {
            self.rt.frame(0.05);
        }
    }

    fn says(&self, words: &str) -> bool {
        self.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
    }
}

// Electron's WORKTREE_REMOVE handler checks busy again after the button was drawn (main/index.ts:9738–9744).
// Code-only behavior: no Electron test stages this event order.
#[test]
fn remove_refuses_a_run_that_started_after_the_row_was_drawn() {
    let mut f = Fixture::new();
    assert!(f.says("Remove"));
    assert!(!f.says("In use"));
    *f.engine.lock().unwrap() = vec!["m_codec".into()];
    f.press("remove");
    assert!(f.tree.exists(), "the live copy is not removed");
    assert!(f.says(REFUSAL), "the same refusal as Electron is visible");

    // A different teammate's running turn is not a reason to hold this copy.
    *f.engine.lock().unwrap() = vec!["m_other".into()];
    f.rt.update(|_, _| {});
    f.rt.frame(0.0);
    f.press("remove");
    assert!(!f.tree.exists(), "the copy can be removed once its own run ends");
    assert!(git(&f.work, &["branch", "--list", "locust/codec"]).contains("locust/codec"));
}

// Same Electron check on the second press, even with an agreed list (WorktreeRow.tsx:63–75 and index.ts:9738–9744).
// Code-only behavior: the Electron test of changed files does not start a run before the second press.
#[test]
fn discard_refuses_a_run_that_started_after_confirmation_was_drawn() {
    let mut f = Fixture::new();
    let draft = f.tree.join("draft.md");
    std::fs::write(&draft, "keep this draft\n").unwrap();
    f.press("remove");
    assert!(f.says("draft.md"), "the first press names the uncommitted file");
    assert!(f.says("Delete the changes and remove"));

    *f.engine.lock().unwrap() = vec!["m_codec".into()];
    f.press("delete");
    assert!(f.tree.exists(), "the live copy is kept even after agreeing to discard");
    assert_eq!(std::fs::read_to_string(draft).unwrap(), "keep this draft\n");
    assert!(f.says(REFUSAL), "the confirmation is replaced by Electron's refusal");
    assert!(!f.says("Delete the changes and remove"), "a stale discard is no longer offered");
}

#[path = "own_copies_action_tests.rs"]
mod action_tests;

impl Fixture {
    fn host_now(&mut self, current: Result<Vec<String>, String>) {
        self.rt.update(|s, _| {
            s.settings_panel.own_copies.as_mut().unwrap().fresh_fixture = Some(Arc::new(Mutex::new(current)));
        });
        self.rt.frame(0.0);
    }
}

// apps/desktop/src/main/index.ts:9773–9778 reads a fresh worktree list in the handler, not the old button's snapshot.
#[test]
fn removal_checks_the_host_even_while_the_drawn_running_list_is_empty() {
    let mut f = Fixture::new();
    assert!(f.says("Remove"));
    f.host_now(Ok(vec!["m_codec".into()]));
    assert!(!f.says("In use"), "the last background snapshot is still empty");
    f.press("remove");
    assert!(f.tree.exists(), "the live host owner, not the former drawing, controls removal");
    assert!(f.says(REFUSAL));
}

// apps/desktop/src/main/index.ts:9773–9784 and WorktreeRow.tsx:63–75: agreeing to discard is not an exemption.
#[test]
fn confirmed_discard_checks_the_host_even_while_the_drawn_running_list_is_empty() {
    let mut f = Fixture::new();
    let file = f.tree.join("draft.md");
    std::fs::write(&file, "work in progress\n").unwrap();
    f.press("remove");
    assert!(f.says("Delete the changes and remove"), "a real dirty worktree produced the confirmation");
    f.host_now(Ok(vec!["m_codec".into()]));
    assert!(!f.says("In use"), "the last background snapshot is still empty");
    f.press("delete");
    assert_eq!(std::fs::read_to_string(file).unwrap(), "work in progress\n");
    assert!(f.says(REFUSAL));
    assert!(!f.says("Delete the changes and remove"), "the obsolete confirmation is gone");
}

// apps/desktop/src/main/index.ts:9771 has the generic removal refusal; an unavailable shared host is not an empty list.
#[test]
fn removal_keeps_the_copy_when_the_host_cannot_check_its_runs() {
    let mut f = Fixture::new();
    f.host_now(Err("The engine did not answer.".into()));
    f.press("remove");
    assert!(f.tree.exists());
    assert!(f.says("That worktree could not be removed."));
}

fn refresh_window(f: &mut Fixture, waker: Waker) -> Box<Runtime<State>> {
    let mut s = std::mem::take(&mut f.rt.state);
    s.demo = true;
    s.browser.initialized = true;
    s.settings_panel.agents = Some(vec![]);
    s.send_waker = Some(waker.clone());
    s.waiting.set_waker(waker);
    let mut rt = Box::new(Runtime::new(s, |s, _| row()
        .child(col().w(560.0).child(section(s, &Palette::new(true))))
        .child(rune::text_input(&s.draft, type_::BODY).w(260.0).key("copy-list-editor").on_edit(|s: &mut State| &mut s.draft)),
        (900.0, 700.0), Env::new(true, 1.0)));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt
}

struct HeldCopyList {
    calls: Arc<std::sync::atomic::AtomicUsize>,
    entered: std::sync::mpsc::Receiver<std::thread::ThreadId>,
    release: Arc<(Mutex<bool>, std::sync::Condvar)>,
    wakes: std::sync::mpsc::Receiver<()>,
    waker: Waker,
}
impl HeldCopyList {
    fn new() -> Self {
        use std::sync::{atomic::{AtomicUsize, Ordering}, mpsc, Condvar};
        let (entered, began) = mpsc::channel();
        let (wake, wakes) = mpsc::channel();
        let waker: Waker = Arc::new(move || { let _ = wake.send(()); });
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let calls = Arc::new(AtomicUsize::new(0));
        let wait = release.clone();
        let count = calls.clone();
        let here = std::thread::current().id();
        TEST_COPY_LIST.with(|test| *test.borrow_mut() = Some(Arc::new(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
            let from = std::thread::current().id();
            entered.send(from).unwrap();
            if from != here {
                let (lock, cv) = &*wait;
                let answer = cv.wait_timeout_while(lock.lock().unwrap(), std::time::Duration::from_secs(30), |done| !*done).unwrap();
                assert!(*answer.0, "release the held git list");
            }
        })));
        Self { calls, entered: began, release, wakes, waker }
    }
    fn started(&self) {
        assert_ne!(self.entered.recv_timeout(std::time::Duration::from_secs(30)).expect("Settings asks for its list"),
            std::thread::current().id(), "git may not hold the window");
    }
    fn release(&self) {
        let (lock, cv) = &*self.release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    fn finish(&self, rt: &mut Runtime<State>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            rt.update_if(|s, _| poll_remove(s));
            rt.frame(0.05);
            if rt.state.own_copy_list.is_none() { break; }
            self.wakes.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).expect("the copy list wakes the window");
        }
    }
}
impl Drop for HeldCopyList {
    fn drop(&mut self) {
        self.release();
        TEST_COPY_LIST.with(|test| { test.borrow_mut().take(); });
    }
}

fn open_settings(rt: &mut Runtime<State>) {
    // Real Ctrl/Cmd+3 path to settings_panel::open and its project read.
    rt.key(rune::Key::Command('3').into());
    for _ in 0..6 { rt.frame(0.05); }
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
}

fn type_while_listing(rt: &mut Runtime<State>) {
    let (x,y) = rt.find("copy-list-editor").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.05);
    rt.key(rune::Key::Text("still typing".into()).into());
    rt.frame(0.05);
    assert_eq!(rt.state.draft.text, "still typing");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("still typing")));
}

fn remove_button(rt: &mut Runtime<State>) {
    let (x,y) = rt.find(&format!("own-copy-remove-{CODEC}")).unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.05);
}

// App.tsx:3105–3110 keeps the last list on a failed response, Screens.tsx:
// 2191–2205 draws a known answer only. Reopening while a read is held does
// not create another reader; the failed git listing is not an empty one.
#[test]
fn job216_worktree_refresh_holds_last_rows_on_an_unknown_and_asks_once() {
    let mut f = Fixture::new();
    let gate = HeldCopyList::new();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    assert!(rt.find(&format!("own-copy-{CODEC}")).is_some());
    std::fs::rename(&f.work, f.root.join("work-moved")).unwrap();
    open_settings(&mut rt);
    gate.started();
    assert!(rt.find(&format!("own-copy-{CODEC}")).is_some(), "no empty flash while listing");
    open_settings(&mut rt);
    type_while_listing(&mut rt);
    while gate.wakes.try_recv().is_ok() {}
    gate.release();
    gate.finish(&mut rt);
    assert_eq!(gate.calls.load(std::sync::atomic::Ordering::Relaxed), 1, "one held listing for this folder");
    assert!(rt.find(&format!("own-copy-{CODEC}")).is_some(), "the last list is still drawn after a failed git query");
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|w| w.starts_with("None yet."))));
}

// App.tsx:3998–4008 drops the former mount's result. The previous folder's
// delayed new copy cannot become a row of the newly chosen project.
#[test]
fn job216_old_folder_list_never_replaces_the_new_project_answer() {
    let mut f = Fixture::new();
    let gate = HeldCopyList::new();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    Manager::new(&f.work).ensure("tm_other", "Other", None).unwrap();
    open_settings(&mut rt);
    gate.started();
    rt.update(|s, _| s.home.folder_path = Some(f.root.join("new-project").to_string_lossy().into_owned()));
    rt.frame(0.05);
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.state.settings_panel.own_copies.as_ref().is_some_and(|copies| copies.list.len() == 1));
    assert!(rt.find("own-copy-tm_other").is_none(), "the stale list is not drawn");
}

// index.ts:9738–9745 removes only after a live check and returns the result.
// A previously read row must never return to the screen after that receipt.
#[test]
fn job216_a_list_read_before_remove_cannot_revive_the_removed_copy() {
    let mut f = Fixture::new();
    let gate = HeldCopyList::new();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    open_settings(&mut rt);
    gate.started();
    remove_button(&mut rt);
    rt.update(|s, _| wait_for_remove_test(s));
    rt.frame(0.05);
    assert!(!f.tree.exists());
    assert!(rt.state.settings_panel.own_copies.as_ref().unwrap().list.is_empty());
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.state.settings_panel.own_copies.as_ref().unwrap().list.is_empty());
    assert!(rt.find(&format!("own-copy-{CODEC}")).is_none());
}

// Remove found uncommitted work and asked about it, then the list asked for before that landed.
#[test]
fn a_question_about_a_copys_changes_outlives_the_list_that_lands_after_it() {
    let mut f = Fixture::new();
    let gate = HeldCopyList::new();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    open_settings(&mut rt);
    gate.started();
    rt.update(|s, _| {
        s.settings_panel.own_copies.as_mut().unwrap().answers.insert(CODEC.into(), Answer {
            message: "It has changes.".into(), changes: Some(vec!["draft.txt".into()]),
        });
    });
    gate.release();
    gate.finish(&mut rt);
    let answers = &rt.state.settings_panel.own_copies.as_ref().unwrap().answers;
    assert_eq!(answers.get(CODEC).map(|answer| answer.message.as_str()), Some("It has changes."));
}

// The explicit Settings refresh is not lost even if a previous Remove has
// not answered yet; its list can only be obtained after that mutation lands.
#[test]
fn job216_open_settings_during_remove_reads_the_list_after_its_answer() {
    let mut f = Fixture::new();
    let gate = HeldCopyList::new();
    let fresh = Arc::new(Mutex::new(Ok(vec![])));
    f.rt.state.settings_panel.own_copies.as_mut().unwrap().fresh_fixture = Some(fresh.clone());
    let held = fresh.lock().unwrap();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    remove_button(&mut rt);
    open_settings(&mut rt);
    assert!(f.tree.exists(), "the fresh authority is still held");
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("own-copy-remove-tm_codec")).unwrap();
    assert!(!button.focusable, "the real pending Remove is not yet pressable again");
    assert!(rt.state.own_copy_list.is_none(), "the still-live copy is not queried by a second read");
    type_while_listing(&mut rt);
    drop(held);
    rt.update(|s, _| wait_for_remove_test(s));
    gate.started();
    assert!(!f.tree.exists(), "the list was taken only after the copy went");
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.find(&format!("own-copy-{CODEC}")).is_none());
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|w| w.starts_with("None yet."))));
}

// A known successful list is delivered by its existing worker wake, not a
// later input or a repeating poll. A read that returns before that look is
// fine too; the new row must appear in either order.
#[test]
fn job216_a_successful_worktree_refresh_lands_the_new_row_by_its_wake() {
    let mut f = Box::new(Fixture::new());
    let gate = HeldCopyList::new();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    Manager::new(&f.work).ensure("tm_other", "Other", None).unwrap();
    open_settings(&mut rt);
    gate.started();
    rt.update_if(|s, _| poll_remove(s));
    rt.frame(0.05);
    assert!(rt.find("own-copy-tm_other").is_none(), "the old card stays while the answer is held");
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.find("own-copy-tm_other").is_some(), "the fresh answer appears without a second press");
}


// WorktreeRow.tsx:39 uses its current busy prop. A known newer owner list
// that no longer assigns a run cannot be replaced by an older raw profile.
#[test]
fn job216_own_copy_paint_uses_the_same_known_owner_as_the_sidebar() {
    let mut f = Box::new(Fixture::new());
    *f.engine.lock().unwrap() = vec!["m_codec".into()];
    f.rt.update(|s,_| {
        s.mission_owners.clear();
        s.mission_owners_known=true;
        s.people_panel.team=serde_json::json!({"missionOwners":{"m_codec":CODEC}});
    });
    for _ in 0..12 { f.rt.frame(0.05); }
    let button=f.rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("own-copy-remove-tm_codec")).unwrap();
    assert!(button.focusable,"a newer known-empty assignment is not an old live owner");
    assert!(!f.says("In use"));
}


// Electron index.ts:9711,9738–9748 refuses on a failed fresh owner read.
// The row was pressable; a running owner is no longer readable at press.
#[test]
fn job216_worktree_remove_refuses_an_unreadable_fresh_owner_map() {
    let mut f=Box::new(Fixture::new());
    assert!(f.says("Remove") && !f.says("In use"));
    *f.engine.lock().unwrap()=vec!["m_codec".into()];
    let store=f.rt.state.data.as_ref().unwrap();
    std::fs::write(store.root().join("teammates.json"),b"{bad profile").unwrap();
    f.press("remove");
    assert!(f.tree.exists(),"an unknown owner is not permission to delete the live copy");
    assert!(f.says("That worktree could not be removed."));
}


#[test]
fn job216_worktree_remove_does_not_repair_a_zero_byte_owner_file_into_permission() {
    let mut f=Box::new(Fixture::new());
    assert!(f.says("Remove") && !f.says("In use"));
    *f.engine.lock().unwrap()=vec!["m_codec".into()];
    let path=f.rt.state.data.as_ref().unwrap().root().join("teammates.json");
    std::fs::write(&path,b"").unwrap();
    f.press("remove");
    assert!(f.tree.exists(),"a torn owner file is unknown, not nobody");
    assert!(f.says("That worktree could not be removed."));
    assert_eq!(std::fs::metadata(&path).unwrap().len(),0,"checking a destructive press never repairs the profile");
}

// Screens.tsx:2191–2205. A first known refusal says what the folder
// needs before an Own copy can start; it is not an absent or empty list.
#[test]
fn job218_own_copies_first_non_repository_read_draws_the_probe_refusal() {
    let mut f = Box::new(Fixture::new());
    let plain = f.root.join("plain-folder");
    std::fs::create_dir_all(&plain).unwrap();
    // Mount a fresh Settings view of this folder, before its first query.
    f.rt.state.home.folder_path = Some(plain.to_string_lossy().into_owned());
    f.rt.state.settings_panel.own_copies = None;
    let gate = HeldCopyList::new();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    open_settings(&mut rt);
    gate.started();
    assert!(rt.find("own-copies-receipt").is_none(), "the first answer is still unknown");
    gate.release();
    gate.finish(&mut rt);
    let words = rt.elements().into_iter().filter(|e| !e.exiting)
        .filter_map(|e| e.text).collect::<Vec<_>>().join(" ");
    assert!(words.contains("The project folder is not a git repository."), "{words}");
    assert!(words.contains("A teammate with Own copy on cannot start until this is fixed."), "{words}");
    assert!(!words.contains("None yet."), "a refused folder is not an empty repository");
    assert!(rt.find("own-copy-tm_codec").is_none());
}

// App.tsx:3998–4008. The previous folder's rows cannot stay actionable
// while the new folder's first result is held. Confirm with real git
// copies in both folders, not with a manually supplied list answer.
#[test]
fn job218_own_copies_changed_folder_retires_old_rows_before_its_new_list_lands() {
    let mut f = Box::new(Fixture::new());
    let next = f.root.join("next-project");
    std::fs::create_dir_all(&next).unwrap();
    git(&next, &["init", "-q", "-b", "main"]);
    std::fs::write(next.join("README.md"), "next project\n").unwrap();
    git(&next, &["add", "README.md"]);
    git(&next, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.test", "-c", "commit.gpgsign=false", "commit", "-qm", "first"]);
    Manager::new(&next).ensure("tm_other", "Other", None).unwrap();
    let gate = HeldCopyList::new();
    let mut rt = refresh_window(&mut f, gate.waker.clone());
    assert!(rt.find("own-copy-tm_codec").is_some(), "the former folder really had a row");
    rt.update(|s, _| s.home.folder_path = Some(next.to_string_lossy().into_owned()));
    open_settings(&mut rt);
    gate.started();
    assert!(rt.find("own-copy-remove-tm_codec").is_none(), "never offer the former folder's Remove while the replacement is unknown");
    assert!(rt.find("own-copy-tm_codec").is_none());
    assert!(rt.find("own-copy-tm_other").is_none(), "the new answer has not landed");
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.find("own-copy-tm_other").is_some(), "the replacement folder's actual copy is drawn");
    assert!(rt.find("own-copy-tm_codec").is_none());
    assert!(f.tree.exists(), "changing the shown folder removes no former copy");
}
