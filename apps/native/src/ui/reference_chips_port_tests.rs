//! Actual Rune controls. The Electron tests for persistence and the cancelled picker remain in
//! core/src/references_tests.rs and the existing window_drive_tests.rs.
use super::*;
use rune::{Env, Runtime};
use std::path::PathBuf;

struct Fixture(PathBuf, store::Store);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Fixture {
    fn read() -> Self {
        let name = locust_core::native::uuid_v4().unwrap();
        let dir = std::env::temp_dir().join(format!("locust-reference-chips-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        let native = dir.join("native");
        let electron = dir.join("electron");
        let store = store::Store::new(native, electron).unwrap();
        Self(dir, store)
    }

    fn folder(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}

fn teammate() -> Teammate {
    Teammate {
        id: "tm_codec".into(), name: "Codec".into(), role: "Code".into(),
        runtime: Some("codex".into()), model: None, account: None, busy: false,
        runs_in: "ask".into(), folder: Some("/workspace".into()),
    }
}

fn state(f: &Fixture, who: Option<&str>) -> State {
    let mut s = State::default();
    s.data = Some(f.1.clone());
    s.teammates.push(teammate());
    s.conversations.insert("tm_codec".into(), Conversation { conversation_id: who.map(str::to_owned), ..Conversation::default() });
    s.references_key = key_now(&s).unwrap();
    s.reference_picker = true;
    s
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| {
        col().w_full().children(view(s, &crate::look::controls::Look::new(true), &s.teammates[0]))
    }, (560.0, 450.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).expect(key);
    rt.pointer_move(x,y);
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.0);
}

fn press_after(rt: &mut Runtime<State>, key: &str, changed: impl FnOnce(&mut State)) {
    let (x,y) = rt.find(key).expect(key);
    rt.pointer_move(x,y);
    rt.pointer_down(x,y);
    assert!(rt.pressing(), "the old control is still on screen");
    changed(&mut rt.state);
    rt.pointer_up(x,y);
    rt.frame(0.0);
}

fn change_to(s: &mut State, mission: &str) {
    s.conversations.get_mut("tm_codec").unwrap().conversation_id = Some(mission.into());
}

#[test]
fn reference_picker_uses_the_metal_pills_and_compact_field() {
    // There is no Electron layout test for this panel. ReferenceChips.tsx:91–102 and
    // shell.css:21845–21875,25013–25021 give the shape and spacing.
    let f = Fixture::read();
    let mut rt = draw(state(&f, None));
    // CSS head button: inherited 13.5px × 1.55 line box, plus 4px on either edge.
    let close = info(&rt, "reference-picker-close");
    assert!((close.target[3] - (13.5 * 1.55 + 8.0)).abs() < 0.05, "{:?}", close.target);

    let folder = info(&rt, "reference-add-folder");
    let github = info(&rt, "reference-github");
    let p = info(&rt, "reference-picker");
    assert_eq!(p.target[1], 4.0, "the picker starts after its 4px margin");
    assert_eq!(p.border_width, 1.0);
    assert_eq!(p.radius, 7.0);
    assert_eq!(folder.target[0] - p.target[0], 7.0, "6px inset plus one edge");
    assert_eq!(folder.target[3], 36.0);
    assert_eq!(folder.radius, 50.0);
    assert_eq!(folder.fill, crate::look::controls::Look::new(true).c("chip-bg"));
    assert_eq!(github.target[0] - (folder.target[0] + folder.target[2]), 6.0);
    assert_eq!(&info(&rt, "reference-folder-icon").target[2..], &[13.0, 13.0]);
    let lede = rt.elements().into_iter().find(|e| e.text.as_deref()
        == Some("Another folder to read alongside this conversation. Your chosen mode stays the same.")).unwrap();
    assert_eq!(lede.text_color, Some(crate::look::controls::Look::new(true).c("text-muted")));

    press(&mut rt, "reference-github");
    let input = info(&rt, "reference-repository");
    assert!(input.focused, "opening GitHub puts keyboard focus on its field");
    assert_eq!(input.border_width, 1.0);
    assert_eq!(input.radius, 7.0);
    assert_eq!(input.fill, Color::TRANSPARENT);
    let add = info(&rt, "reference-add-repository");
    assert_eq!(add.target[3], 36.0);
    assert!(!add.focusable, "empty repository is disabled");
    assert_eq!(input.target[0], add.target[0]);
    assert_eq!(add.target[1] - (input.target[1] + input.target[3]), 6.0);
}

#[test]
fn a_drawn_folder_press_rechecks_owner_and_pending() {
    let f = Fixture::read();
    let mut stale = draw(state(&f, Some("mission_reference52_a")));
    press_after(&mut stale, "reference-add-folder", |s| change_to(s, "mission_reference52_b"));
    assert!(stale.file_dialog().is_none(), "a drawn control must not ask for a new owner's folder");

    let mut pending = draw(state(&f, Some("mission_reference52_a")));
    press_after(&mut pending, "reference-add-folder", |s| s.reference_work.busy = true);
    assert!(pending.file_dialog().is_none(), "a previous add already took this press");

    let mut current = draw(state(&f, Some("mission_reference52_a")));
    press(&mut current, "reference-add-folder");
    assert_eq!(current.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
    current.resolve_file_dialog(None).unwrap();
    current.frame(0.0);
    assert!(!current.state.reference_work.busy);
    assert!(current.state.reference_items.is_empty());
}

#[test]
fn the_old_folder_answer_cannot_be_attached_to_the_new_conversation() {
    let f = Fixture::read();
    let chosen = f.folder("docs");
    let mut rt = draw(state(&f, Some("mission_reference52_a")));
    press(&mut rt, "reference-add-folder");
    assert!(rt.file_dialog().is_some());
    change_to(&mut rt.state, "mission_reference52_b");
    rt.resolve_file_dialog(Some(chosen.clone())).unwrap();
    rt.frame(0.0);
    assert!(rt.state.reference_items.is_empty());
    assert!(!f.1.root().join(references::FILE).exists(), "the late picker wrote nothing");
    assert!(references::select(&f.1, Some("mission_reference52_b"), None).unwrap().is_empty());
    assert!(chosen.is_dir(), "a local folder is never removed");
}

#[test]
fn a_ready_remove_saves_only_the_original_conversation_and_never_erases_the_folder() {
    let f = Fixture::read();
    let folder = f.folder("docs");
    let picked = references::add_folder(&f.1, &folder).unwrap();
    for m in ["mission_reference52_a", "mission_reference52_b"] {
        references::bind(&f.1, m, None, &[picked.id.clone()], None).unwrap();
    }
    let seed = || {
        let mut s = state(&f, Some("mission_reference52_a"));
        s.reference_picker = false;
        s.reference_items = vec![picked.clone()];
        s
    };
    let remove_key = format!("reference-remove-{}", picked.id);
    let mut stale = draw(seed());
    press_after(&mut stale, &remove_key, |s| change_to(s, "mission_reference52_b"));
    assert_eq!(references::select(&f.1, Some("mission_reference52_b"), None).unwrap(), [picked.clone()]);
    assert_eq!(stale.state.reference_items, [picked.clone()]);
    let mut busy = draw(seed());
    press_after(&mut busy, &remove_key, |s| s.reference_work.busy = true);
    assert_eq!(references::select(&f.1, Some("mission_reference52_a"), None).unwrap(), [picked.clone()]);
    assert_eq!(busy.state.reference_items, [picked.clone()]);
    let mut here = draw(seed());
    press(&mut here, &remove_key);
    assert!(here.state.reference_items.is_empty());
    assert!(references::select(&f.1, Some("mission_reference52_a"), None).unwrap().is_empty());
    assert_eq!(references::select(&f.1, Some("mission_reference52_b"), None).unwrap(), [picked]);
    assert!(folder.is_dir());
}

#[test]
fn the_retry_rereads_a_fixed_list_and_the_failure_is_an_alert() {
    // ReferenceChips.tsx:99–103 contains the retry and alert, not a separate renderer test.
    let f = Fixture::read();
    let picked = references::add_folder(&f.1, &f.folder("docs")).unwrap();
    references::bind(&f.1, "mission_reference52_a", None, &[picked.id.clone()], None).unwrap();
    let index = f.1.root().join(references::FILE);
    let fixed = std::fs::read(&index).unwrap();
    std::fs::write(&index, b"this is not json").unwrap();
    let mut s = state(&f, Some("mission_reference52_a"));
    read_list(&mut s);
    assert!(s.reference_work.load_failed);
    let mut rt = draw(s);
    let bad = info(&rt, "reference-error");
    assert_eq!(bad.role, "alert");
    assert_eq!(bad.text_color, Some(crate::look::controls::Look::new(true).c("text-muted")));
    assert_eq!(info(&rt, "reference-retry").label.as_deref(), Some("Retry references"));
    assert!(!info(&rt, "reference-add-folder").focusable);
    std::fs::write(index, fixed).unwrap();
    press(&mut rt, "reference-retry");
    assert!(!rt.state.reference_work.load_failed);
    assert_eq!(rt.state.reference_items, [picked]);
    assert!(rt.state.reference_note.is_none());
}

#[test]
fn reference_chips_keep_the_small_spacing_and_full_opacity_when_omitted() {
    // shell.css:25006–25012. Unlike the previous 60% fade, the dashed state keeps the same title ink.
    let f = Fixture::read();
    let mut s = state(&f, Some("mission_reference52_a"));
    s.reference_picker = false;
    s.teammates[0].runtime = Some("opencode".into());
    s.teammates[0].runs_in = "accept-edits".into();
    s.reference_items = vec![
        references::Item { id: "one".into(), name: "docs".into(), path: "/elsewhere/docs".into(), ..Default::default() },
        references::Item { id: "two".into(), name: "notes".into(), path: "/workspace/notes".into(), ..Default::default() },
    ];
    assert!(!references::access("opencode", "accept-edits", "/elsewhere/docs", Some("/workspace"), false).0);
    let rt = draw(s);
    let one = info(&rt, "reference-chip-one");
    let two = info(&rt, "reference-chip-two");
    // The long unavailable note can wrap this narrow fixture to a second line.
    // CSS uses the same four pixels between chips on either axis.
    assert_eq!(one.target[1], 4.0);
    assert_eq!(one.opacity, 1.0);
    if one.target[1] + one.target[3] <= two.target[1] {
        assert_eq!(two.target[1] - (one.target[1] + one.target[3]), 4.0);
    } else {
        assert_eq!(two.target[0] - (one.target[0] + one.target[2]), 4.0);
    }
    assert_eq!(one.help.as_deref(), Some("/elsewhere/docs"));
    assert_eq!(info(&rt, "reference-remove-one").label.as_deref(), Some("Remove reference docs"));
}
