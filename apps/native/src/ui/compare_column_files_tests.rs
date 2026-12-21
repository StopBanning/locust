use super::*;
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};

const PATCH: &str = "diff --git a/same.txt b/same.txt\n--- a/same.txt\n+++ b/same.txt\n@@ -1 +1 @@\n-old ledger line\n+second column recorded change\n";
const FILE: &str = "/edit/file/0";
const OPEN: &str = "/edit/file/0/view";
const REVEAL: &str = "/edit/file/0/reveal";

thread_local! {
    static REVEALS: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn capture_reveal(path: &Path) -> bool {
    REVEALS.with_borrow_mut(|targets| {
        if let Some(targets) = targets {
            targets.push(path.to_owned());
            true
        } else {
            false
        }
    })
}

struct Fixture {
    folder: PathBuf,
    worktree: PathBuf,
    compare: String,
    store: locust_core::compare::CompareStore,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        REVEALS.with_borrow_mut(|targets| *targets = None);
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn window() -> (Fixture, Runtime<State>) {
    use locust_core::activity_entries::Patch;
    let folder = std::env::temp_dir().join(format!("locust-column-worktree-{}", locust_core::invariants::unique_nanos()));
    let conversation = folder.join("conversation");
    std::fs::create_dir_all(&conversation).unwrap();
    std::fs::write(conversation.join("same.txt"), "not this conversation's file").unwrap();
    std::fs::create_dir_all(folder.join("electron/mission-ledger")).unwrap();
    let data = crate::store::Store::new(folder.join("native"), folder.join("electron")).unwrap();
    let store = locust_core::compare::CompareStore::from_store(&data).unwrap();
    let compare = store.create(CreateCompareInput {
        teammate_id: None, prompt: "Change the file".into(),
        routes: vec![CompareRoute::new("codex", "model-one"), CompareRoute::new("codex", "model-two")],
        changes: true, changes_in: Some(ChangesIn::Copy), blind: false, base: None, rerun_of: None,
    }).unwrap().compare_id;
    store.add_turn(&compare, CompareSlotId::A, "first").unwrap();
    store.add_turn(&compare, CompareSlotId::B, "second").unwrap();
    let copies = compare_root(&data);
    let first = copies.join(format!("{compare}-a"));
    let worktree = copies.join(format!("{compare}-b"));
    for (path, text) in [(&first, "not the first column"), (&worktree, "the second column's current words")] {
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("same.txt"), text).unwrap();
    }
    let mut s = State::default();
    s.demo = true;
    s.data = Some(data);
    s.home.folder_path = Some(conversation.to_string_lossy().into_owned());
    s.teammates.push(Teammate {
        id: "selected".into(), name: "Selected member".into(), role: "Teammate".into(),
        runtime: Some("codex".into()), model: None, account: None, busy: false,
        runs_in: "ask".into(), folder: Some(conversation.to_string_lossy().into_owned()),
    });
    s.conversations.insert("selected".into(), Default::default());
    s.compare.compares = vec![store.get(&compare).unwrap().unwrap()];
    for (id, cwd) in [("first", first), ("second", worktree.clone())] {
        let mut items = Vec::new();
        if id == "second" {
            items.push(ledger::Item::Tool {
                name: "edit_file".into(), status: ledger::Status::Done, summary: "same.txt".into(),
                detail: Box::new(ledger::ToolDetail {
                    id: "edit".into(), finished: true,
                    patch: Some(Patch { text: PATCH.into(), added: 1, removed: 1, truncated: false }),
                    ..Default::default()
                }),
            });
        }
        items.push(ledger::Item::Assistant { item_id: id.into(), text: "Finished the work.".into(), r#final: true });
        s.compare.snapshots.insert(id.into(), ledger::Snapshot {
            items, tip: id.into(),
            turn_metas: vec![ledger::Metadata { mission_id: id.into(), cwd: Some(cwd.to_string_lossy().into_owned()), ..Default::default() }],
            ..Default::default()
        });
    }
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some(compare.clone());
    let mut rt = Runtime::new(s, crate::view, (1450.0, 1350.0), Env::new(true, 1.0));
    settle(&mut rt);
    (Fixture { folder, worktree: worktree.canonicalize().unwrap(), compare, store }, rt)
}

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
}

fn key(rt: &Runtime<State>, suffix: &str) -> Option<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key)
        .find(|key| key.ends_with(suffix))
}

fn press(rt: &mut Runtime<State>, action: &str) {
    let (x, y) = rt.find(action).unwrap_or_else(|| panic!("missing {action}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn open_activity(rt: &mut Runtime<State>) {
    let fold = key(rt, "/group/edit").filter(|k| k.starts_with("fold/"))
        .or_else(|| rt.elements().into_iter().filter_map(|e| e.key)
            .find(|k| k.starts_with("fold/") && k.ends_with("/group/edit")))
        .expect("the second comparison cell shows its recorded activity before its reply");
    press(rt, &fold);
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:436–448 — the second result's details and Open stay with that column.
#[test]
fn job183_a46_an_open_in_the_second_column_uses_its_own_worktree() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let file = key(&rt, FILE).expect("a disclosed file row");
    // DiffView.tsx paints changed words as spans in the same code line. Read the
    // line's words in paint order rather than insisting on a single text node.
    let painted = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting)
        .filter_map(|e| e.text).collect::<String>();
    if !painted(&rt).contains("second column recorded change") {
        press(&mut rt, &file);
    }
    let words = painted(&rt);
    assert!(words.contains("second column recorded change"),
        "the result's diff says what this turn recorded, not the conversation's current disk text: {words}");
    let open = key(&rt, OPEN).expect("Open for the checked column file");
    press(&mut rt, &open);
    assert_eq!(rt.state.file_view_folder.as_ref(), Some(&f.worktree));
    assert!(rt.find("file-reader").is_some(), "the real viewer mounts beside Compare");
    assert_eq!(rt.state.file_view.as_ref().and_then(|(_, text)| text.as_deref().ok()), Some("the second column's current words"));
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:443–444 and ActivityCard.tsx's file row reveal.
#[test]
fn job183_a46_show_reaches_the_file_manager_with_the_columns_path() {
    let (f, mut rt) = window();
    REVEALS.with_borrow_mut(|targets| *targets = Some(Vec::new()));
    open_activity(&mut rt);
    let reveal = key(&rt, REVEAL).expect("Show for the checked column file");
    press(&mut rt, &reveal);
    assert_eq!(REVEALS.with_borrow(|targets| targets.clone().unwrap()), [f.worktree.join("same.txt")]);
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:411–418 — never resolve a removed copy against the retained workspace.
#[test]
fn job183_a46_a_removed_or_kept_away_copy_cannot_open_a_stale_action() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let open = key(&rt, OPEN).expect("Open was available from the second worktree");
    f.store.keep(&f.compare, CompareSlotId::A, None).unwrap();
    // Keep is already saved on disk, but the mounted view is still the one that offered Open.
    press(&mut rt, &open);
    assert!(rt.state.file_view.is_none(), "a stale control cannot open a file from a dropped column");
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:443–444 plus main/index.ts's on-disk boundary.
#[cfg(unix)]
#[test]
fn job183_a46_a_link_outside_the_column_is_not_opened_or_revealed() {
    let (f, mut rt) = window();
    REVEALS.with_borrow_mut(|targets| *targets = Some(Vec::new()));
    open_activity(&mut rt);
    let open = key(&rt, OPEN).unwrap();
    let reveal = key(&rt, REVEAL).unwrap();
    let member = f.worktree.join("same.txt");
    std::fs::remove_file(&member).unwrap();
    std::os::unix::fs::symlink(f.folder.join("conversation/same.txt"), &member).unwrap();
    press(&mut rt, &open);
    press(&mut rt, &reveal);
    assert!(rt.state.file_view.is_none(), "the old Open cannot follow a replacement link out of the worktree");
    assert!(REVEALS.with_borrow(|targets| targets.as_ref().unwrap().is_empty()));
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:411–418 — when a copy is gone, its old path cannot read another workspace.
#[test]
fn job183_a46_deleting_a_copy_does_not_fall_back_to_the_conversation() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let open = key(&rt, OPEN).expect("Open was available before the copy disappeared");
    std::fs::remove_dir_all(&f.worktree).unwrap();
    press(&mut rt, &open);
    assert!(rt.state.file_view.is_none());
}

// case: apps/desktop/src/renderer/src/App.tsx:2326–2335,11169–11178 — a missing file in a retained workspace has a viewer refusal.
#[test]
fn job183_a46_only_the_missing_file_gets_a_refusal_in_the_retained_column() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let open = key(&rt, OPEN).expect("the second column's Open");
    std::fs::remove_file(f.worktree.join("same.txt")).unwrap();
    press(&mut rt, &open);
    assert_eq!(rt.state.file_view_folder.as_ref(), Some(&f.worktree));
    assert!(rt.find("file-reader/refused").is_some());
    assert_eq!(rt.state.file_view.as_ref().and_then(|(_, result)| result.as_ref().err()).map(String::as_str),
        Some(locust_core::text_files::NOT_THERE));
}
