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
        s.data = Some(store);
        s.home.folder_path = Some(work.to_string_lossy().into());
        reload(&mut s, Some(work.to_string_lossy().into()));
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
