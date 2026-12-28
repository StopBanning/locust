//! Electron ArmedButton.tsx:13–17,40–73, used by SkillsFromGitHub.tsx:159–172.
//! The renderer has no named test for this button. Drive the Settings control and read the actual store.
use super::*;

const SOURCE: &str = "example/skills";
const REMOVE: &str = "skills-remove-example/skills";

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn page() -> (Temp, std::path::PathBuf, Box<rune::Runtime<State>>) {
    let temp = Temp(std::env::temp_dir().join(format!("locust-remove-skills-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(temp.0.join("electron")).unwrap();
    let mut s = State::default();
    s.data = Some(locust_core::store::Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap());
    let root = s.data.as_ref().unwrap().root().join("skill-library");
    let file = root.join("skills/review/SKILL.md");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "Review the changes.").unwrap();
    std::fs::write(root.join("library.json"), serde_json::json!({
        "version": 1,
        "sources": [{
            "source": SOURCE, "ref": "main", "sha": "cccccccccccccccccccccccccccccccccccccccc",
            "keptAt": "2026-11-01T00:00:00Z",
            "skills": [{"name": "review", "files": 1, "bytes": 19, "runs": []}]
        }]
    }).to_string()).unwrap();
    reload(&mut s);
    wait_for_skill_list_test(&mut s);
    s.browser.initialized = true;
    s.skills_from_github.remove_clock = Some(std::time::Instant::now());
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1400.0, 6000.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    (temp, file, rt)
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.skills_from_github.busy == Some("removing") {
        rt.update_if(|s, _| poll(s));
        rt.frame(0.0);
        assert!(std::time::Instant::now() < until, "Remove did not answer");
        std::thread::yield_now();
    }
}

fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join(" | ")
}

fn clock(rt: &mut rune::Runtime<State>, ms: u64) {
    rt.update(|s, _| *s.skills_from_github.remove_clock.as_mut().unwrap() += std::time::Duration::from_millis(ms));
}

fn assert_present(rt: &rune::Runtime<State>, file: &std::path::Path) {
    assert!(file.is_file(), "the kept skill's file is still on disk");
    assert!(rt.find(REMOVE).is_some(), "its Remove button remains");
}

#[test]
fn skill_remove_counts_only_a_second_press_at_least_four_hundred_milliseconds_later() {
    let (_dir, file, mut rt) = page();
    click(&mut rt, REMOVE);
    assert!(words(&rt).contains("Remove 1 skill?"), "first press asks what the second would do");
    assert_present(&rt, &file);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
    clock(&mut rt, 399);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
    clock(&mut rt, 1);
    click(&mut rt, REMOVE);
    assert!(!file.exists(), "a distinct press at 400 ms removes the file");
    let store = rt.state.data.as_ref().unwrap();
    assert!(SkillLibrary::for_store(store, Box::new(Offline)).list().is_empty(), "the kept record was also removed");
    assert!(rt.find(REMOVE).is_none());
}

#[test]
fn skill_remove_disarms_when_a_click_moves_focus_to_the_repository_box() {
    let (_dir, file, mut rt) = page();
    click(&mut rt, REMOVE);
    click(&mut rt, "skills-link");
    assert!(!words(&rt).contains("Remove 1 skill?"), "moving focus ends the pending confirmation");
    clock(&mut rt, 400);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
    assert!(words(&rt).contains("Remove 1 skill?"), "the later press starts a new confirmation");
}

#[test]
fn skill_remove_disarms_when_tab_moves_focus_out_of_the_button() {
    let (_dir, file, mut rt) = page();
    click(&mut rt, REMOVE);
    rt.key(KeyEvent::from(Key::Tab));
    rt.frame(0.0);
    assert!(!words(&rt).contains("Remove 1 skill?"), "keyboard navigation ends the pending confirmation");
    clock(&mut rt, 400);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
}

#[test]
fn skill_remove_escape_disarms_without_closing_settings() {
    let (_dir, file, mut rt) = page();
    rt.on_key = Some(crate::on_key);
    click(&mut rt, REMOVE);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.0);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings), "the button took Escape rather than closing Settings");
    assert!(!words(&rt).contains("Remove 1 skill?"), "the question is put away");
    clock(&mut rt, 400);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
}

#[test]
fn skill_remove_is_unarmed_when_settings_is_reopened() {
    let (_dir, file, mut rt) = page();
    click(&mut rt, REMOVE);
    rt.update(|s, _| if crate::pages::is(s, crate::pages::Page::Settings) { crate::pages::show(s, crate::pages::Page::Conversation) });
    rt.frame(0.0);
    assert!(rt.find(REMOVE).is_none(), "the button has unmounted");
    rt.update(|s, _| {
        crate::settings_panel::open(s);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    });
    rt.frame(0.0);
    assert!(!words(&rt).contains("Remove 1 skill?"), "reopening Settings does not revive an old confirmation");
    clock(&mut rt, 400);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
}

#[test]
fn skill_remove_confirms_only_at_electrons_boundary_after_a_fresh_arm() {
    // case: apps/desktop/src/renderer/src/components/ArmedButton.tsx:17,54–69 — a stray press
    // changes neither the armed state nor its clock; blur and Escape each withdraw the question.
    const ELECTRON: &str = include_str!("../../../desktop/src/renderer/src/components/ArmedButton.tsx");
    let (settle, _) = ELECTRON
        .split_once("export const SETTLE_MS = ")
        .unwrap()
        .1
        .split_once('\n')
        .unwrap();
    let settle_ms: u64 = settle.trim().trim_end_matches(';').parse().unwrap();

    let (_dir, file, mut rt) = page();
    rt.on_key = Some(crate::on_key);
    click(&mut rt, REMOVE);
    clock(&mut rt, settle_ms - 1);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
    assert!(words(&rt).contains("Remove 1 skill?"), "an early press leaves the question armed");

    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.0);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
    assert!(!words(&rt).contains("Remove 1 skill?"), "Escape withdraws the question");
    clock(&mut rt, settle_ms);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
    assert!(words(&rt).contains("Remove 1 skill?"));

    click(&mut rt, "skills-link");
    assert!(!words(&rt).contains("Remove 1 skill?"), "blur withdraws the question");
    clock(&mut rt, settle_ms);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
    assert!(words(&rt).contains("Remove 1 skill?"));

    clock(&mut rt, settle_ms - 1);
    click(&mut rt, REMOVE);
    assert_present(&rt, &file);
    clock(&mut rt, 1);
    click(&mut rt, REMOVE);
    assert!(!file.exists(), "the exact Electron boundary confirms; an early press did not reset it");
    assert!(rt.find(REMOVE).is_none());
}

fn raw_press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.05);
}

fn shelf_window(old: &mut rune::Runtime<State>, waker: Waker) -> Box<rune::Runtime<State>> {
    let mut s = std::mem::take(&mut old.state);
    s.demo = true;
    s.settings_panel.agents = Some(vec![]);
    s.waiting.set_waker(waker);
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| section(s, &Palette::new(true)),
        (1100.0, 1500.0), rune::Env::new(true, 1.0)));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt
}

struct SkillGate {
    entered: std::sync::mpsc::Receiver<std::thread::ThreadId>,
    release: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    count: Arc<std::sync::atomic::AtomicUsize>,
    waker: Waker,
    wakes: std::sync::mpsc::Receiver<()>,
    listing: bool,
}
impl SkillGate {
    fn new(listing: bool) -> Self {
        use std::sync::{mpsc, Mutex, Condvar, atomic::{AtomicUsize, Ordering}};
        let (began, entered) = mpsc::channel();
        let (wake, wakes) = mpsc::channel();
        let waker: Waker = Arc::new(move || { let _ = wake.send(()); });
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let gate = release.clone();
        let calls = count.clone();
        let here = std::thread::current().id();
        let hook: HeldSkills = Arc::new(move || {
            calls.fetch_add(1, Ordering::Relaxed);
            let thread = std::thread::current().id();
            began.send(thread).unwrap();
            if thread != here {
                let (lock, cv) = &*gate;
                let released = cv.wait_timeout_while(lock.lock().unwrap(), std::time::Duration::from_secs(30), |open| !*open).unwrap();
                assert!(*released.0, "release the held skill operation");
            }
        });
        if listing { TEST_SKILLS_LIST.with(|slot| *slot.borrow_mut() = Some(hook)); }
        else { TEST_SKILLS_REMOVE.with(|slot| *slot.borrow_mut() = Some(hook)); }
        Self { entered, release, count, waker, wakes, listing }
    }
    fn started(&self) {
        assert_ne!(self.entered.recv_timeout(std::time::Duration::from_secs(30)).expect("the real Settings press reached the job"),
            std::thread::current().id(), "skill library work leaves the window");
    }
    fn release(&self) {
        let (lock, cv) = &*self.release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    fn finish(&self, rt: &mut rune::Runtime<State>) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            rt.update_if(|s, _| poll(s));
            rt.frame(0.05);
            if rt.state.skills_from_github.listing.is_none() && rt.state.skills_from_github.busy.is_none() { break; }
            self.wakes.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("settled skills wake the window");
        }
    }
}
impl Drop for SkillGate {
    fn drop(&mut self) {
        self.release();
        if self.listing { TEST_SKILLS_LIST.with(|slot| { slot.borrow_mut().take(); }); }
        else { TEST_SKILLS_REMOVE.with(|slot| { slot.borrow_mut().take(); }); }
    }
}

fn reopen(rt: &mut rune::Runtime<State>) {
    rt.key(rune::Key::Command('3').into());
    rt.frame(0.05);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
}

fn type_on_shelf(rt: &mut rune::Runtime<State>) {
    raw_press(rt, "skills-link");
    rt.key(rune::Key::Text("fixture/words".into()).into());
    rt.frame(0.05);
    assert_eq!(rt.state.skills_from_github.link.text, "fixture/words");
    assert!(words(rt).contains("fixture/words"));
}

// SkillsFromGitHub.tsx:65–70. An unavailable record retains the last known
// rows. Pressing Settings again does not launch another read alongside it.
#[test]
fn job216_the_skill_shelf_waits_without_going_empty_on_a_failed_read() {
    let (_temp, file, mut old) = page();
    let gate = SkillGate::new(true);
    let mut rt = shelf_window(&mut old, gate.waker.clone());
    let index = rt.state.data.as_ref().unwrap().root().join("skill-library/library.json");
    std::fs::write(index, "{unfinished").unwrap();
    reopen(&mut rt);
    gate.started();
    assert_present(&rt, &file);
    reopen(&mut rt);
    type_on_shelf(&mut rt);
    gate.release();
    gate.finish(&mut rt);
    assert_eq!(gate.count.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_present(&rt, &file);
}

// SkillsFromGitHub.tsx:164–173, index.ts:9259–9265. The shared host list is
// read under the removal's own lock, not trusted from the armed drawing.
#[test]
fn job216_confirmed_skill_remove_waits_and_refuses_a_replacement_pack() {
    let (_temp, file, mut old) = page();
    let gate = SkillGate::new(false);
    let mut rt = shelf_window(&mut old, gate.waker.clone());
    raw_press(&mut rt, REMOVE);
    assert!(words(&rt).contains("Remove 1 skill?"));
    clock(&mut rt, 400);
    raw_press(&mut rt, REMOVE);
    gate.started();
    assert!(file.exists());
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(REMOVE)).unwrap();
    assert!(!button.focusable, "a held removal cannot be confirmed twice");
    // Press the actual disabled button then keep typing beside it. No second
    // removal or Look/Keep has been issued.
    raw_press(&mut rt, REMOVE);
    type_on_shelf(&mut rt);
    let index = rt.state.data.as_ref().unwrap().root().join("skill-library/library.json");
    let mut new: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&index).unwrap()).unwrap();
    new["sources"][0]["sha"] = serde_json::json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    std::fs::write(&index, new.to_string()).unwrap();
    // Opening Settings while its own removal still waits must not launch a
    // stale read; the refusal will ask for the current list once.
    reopen(&mut rt);
    assert!(rt.state.skills_from_github.listing.is_none(), "no second reader during the mutation");
    assert_present(&rt, &file);
    gate.release();
    gate.finish(&mut rt);
    assert_eq!(gate.count.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_present(&rt, &file);
    assert!(words(&rt).contains("Nothing was removed. Try again."));
    assert_eq!(rt.state.skills_from_github.kept[0].sha, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
}

// A valid removal invalidates a list taken before the confirmed press, so a
// returned old record can't make the deleted skill appear as kept again.
#[test]
fn job216_a_list_taken_before_the_skill_removal_cannot_revive_it() {
    let (_temp, file, mut old) = page();
    let gate = SkillGate::new(true);
    let mut rt = shelf_window(&mut old, gate.waker.clone());
    reopen(&mut rt);
    gate.started();
    raw_press(&mut rt, REMOVE);
    clock(&mut rt, 400);
    raw_press(&mut rt, REMOVE);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        rt.update_if(|s, _| poll(s));
        rt.frame(0.05);
        if rt.state.skills_from_github.busy.is_none() { break; }
        gate.wakes.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).expect("removal receipt wakes");
    }
    assert!(!file.exists());
    assert!(rt.find(REMOVE).is_none());
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.find(REMOVE).is_none());
    assert!(rt.state.skills_from_github.kept.is_empty());
}

// A good held list must land even if it answers in the first look that asks
// for it. Polling while it waits never drops the pending slot.
#[test]
fn job216_the_skill_shelf_draws_a_new_pack_on_the_wake() {
    let (_temp, _file, mut old) = page();
    let gate = SkillGate::new(true);
    let mut rt = shelf_window(&mut old, gate.waker.clone());
    let index = rt.state.data.as_ref().unwrap().root().join("skill-library/library.json");
    let mut record: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&index).unwrap()).unwrap();
    let mut another = record["sources"][0].clone();
    another["source"] = serde_json::json!("fixture/another");
    record["sources"].as_array_mut().unwrap().push(another);
    std::fs::write(index, record.to_string()).unwrap();
    reopen(&mut rt);
    gate.started();
    rt.update_if(|s, _| poll(s));
    rt.frame(0.05);
    assert!(rt.find("skills-remove-fixture/another").is_none());
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.find("skills-remove-fixture/another").is_some());
}

// SkillsFromGitHub.tsx:65–70. A shelf may retain a failed read only
// within its own profile; remounting on another profile cannot expose
// an old pack's controls while the replacement shelf is still unknown.
#[test]
fn job218_skill_shelf_changed_profile_retires_the_former_kept_pack_before_list_lands() {
    let (temp, old_file, mut old) = page();
    let next_root = temp.0.join("other-profile");
    std::fs::create_dir_all(next_root.join("electron")).unwrap();
    let next = locust_core::store::Store::new(next_root.join("native"), next_root.join("electron")).unwrap();
    let library = next.root().join("skill-library");
    let new_file = library.join("skills/new-review/SKILL.md");
    std::fs::create_dir_all(new_file.parent().unwrap()).unwrap();
    std::fs::write(&new_file, "New review").unwrap();
    std::fs::write(library.join("library.json"), serde_json::json!({
        "version": 1, "sources": [{
            "source": "fixture/new-skills", "ref": "main",
            "sha": "cccccccccccccccccccccccccccccccccccccccc",
            "keptAt": "2026-11-01T00:00:00Z",
            "skills": [{"name":"new-review", "files":1, "bytes":10, "runs":[]}]
        }]
    }).to_string()).unwrap();
    let gate = SkillGate::new(true);
    let mut rt = shelf_window(&mut old, gate.waker.clone());
    assert!(rt.find(REMOVE).is_some(), "the original pack's real Remove is mounted");
    rt.update(|s, _| s.data = Some(next));
    reopen(&mut rt);
    gate.started();
    assert!(rt.find(REMOVE).is_none(), "the other profile's pack cannot still be removed while loading");
    assert!(rt.find("skills-kept-fixture/new-skills").is_none(), "the replacement answer is still held");
    gate.release();
    gate.finish(&mut rt);
    assert!(rt.find("skills-kept-fixture/new-skills").is_some(), "the mounted shelf gets the actual replacement pack");
    assert!(rt.find(REMOVE).is_none());
    assert!(old_file.exists() && new_file.exists(), "changing profile never removes either pack");
}
