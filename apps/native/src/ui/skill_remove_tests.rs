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

fn page() -> (Temp, std::path::PathBuf, rune::Runtime<State>) {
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
    s.browser.initialized = true;
    s.skills_from_github.remove_clock = Some(std::time::Instant::now());
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    let mut rt = rune::Runtime::new(s, crate::view, (1400.0, 6000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    (temp, file, rt)
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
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
