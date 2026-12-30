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

/// A button can leave a conversation and send in the new one before the chips are read again, and a start can be accepted
/// after the person left its box.
#[test]
fn a_send_names_the_references_of_its_own_box_and_an_accepted_one_leaves_that_box() {
    let f = Fixture::read();
    let picked = references::add_folder(&f.1, &f.folder("docs")).unwrap();
    let mut s = state(&f, Some("mission_reference52_a"));
    s.reference_items = vec![picked.clone()];
    // A conversation's own list is saved at every press, by any window: the engine reads it, newer than this one's.
    assert_eq!(ids(&s, "mission_reference52_a"), None);
    crate::fresh_conversation(&mut s);
    let fresh = key_now(&s).unwrap();
    assert_eq!(ids(&s, &fresh), Some(Vec::new()), "the conversation just left keeps its own");

    let mut s = state(&f, None);
    change(&mut s, vec![picked.clone()], &picked.id, true).unwrap();
    let fresh = key_now(&s).unwrap();
    assert_eq!(ids(&s, &fresh), Some(vec![picked.id.clone()]));
    sent(&mut s, &fresh, &[picked.id.clone()]);
    assert!(s.reference_items.is_empty() && s.reference_work.draft_items.is_empty());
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

fn select_reference_draft(rt: &mut Runtime<State>, selected: usize, mission: Option<&str>) {
    rt.update(|s, _| {
        s.selected = selected;
        let id = s.teammates[selected].id.clone();
        s.conversations.entry(id).or_default().conversation_id = mission.map(str::to_owned);
        assert!(poll(s), "a different live draft key reloads the real picker");
    });
    rt.frame(0.0);
}

/// The references a send from the box on screen would pass.
fn shown(s: &State) -> Vec<String> {
    assert!(!s.reference_work.load_failed, "the box's references were read");
    ids(s, &s.references_key).unwrap_or_else(|| ids_of(&s.reference_items))
}

fn choose_draft_folder(rt: &mut Runtime<State>, path: PathBuf) -> String {
    // Open the real folder picker and answer it through the view, not by seeding its cache.
    rt.update(|s, _| s.reference_picker = true);
    rt.frame(0.0);
    press(rt, "reference-add-folder");
    assert_eq!(rt.file_dialog().expect("the draft chooser opens").0, rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(Some(path)).unwrap();
    rt.frame(0.0);
    assert_eq!(shown(&rt.state).len(), 1);
    shown(&rt.state).remove(0)
}

// case: ReferenceChips.tsx:27–54,58–63 — each unsent draft gets back only its own refs, including an empty result after Remove.
#[test]
fn returning_to_each_unsent_reference_draft_restores_its_own_chips_and_never_a_removed_one() {
    let f = Fixture::read();
    let mut s = state(&f, None);
    let mut other = teammate();
    other.id = "tm_wren".into();
    other.name = "Wren".into();
    s.teammates.push(other);
    s.conversations.insert("tm_wren".into(), Conversation::default());
    let mut rt = draw(s);
    let docs = f.folder("docs");
    let code = f.folder("code");
    let first = choose_draft_folder(&mut rt, docs.clone());

    select_reference_draft(&mut rt, 1, None);
    assert!(shown(&rt.state).is_empty(), "the new draft never sees Codec's reference");
    let second = choose_draft_folder(&mut rt, code.clone());

    select_reference_draft(&mut rt, 0, None);
    assert_eq!(shown(&rt.state), [first.clone()]);
    assert_eq!(info(&rt, &format!("reference-remove-{first}")).label.as_deref(), Some("Remove reference docs"));
    assert!(rt.find(&format!("reference-chip-{second}")).is_none());
    // The two drafts mount at the same spot as the former chooser. Finish its exit before aiming.
    rt.settle_all();
    rt.frame(0.016);
    let remove = format!("reference-remove-{first}");
    assert!(info(&rt, &remove).focusable, "the restored draft has an enabled Remove");
    let (x, y) = rt.find(&remove).unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.pressing(), "the restored draft's Remove takes the real press");
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(shown(&rt.state).is_empty(), "Remove updates the visible draft: {:?}", rt.state.reference_note);

    select_reference_draft(&mut rt, 1, None);
    assert_eq!(shown(&rt.state), [second.clone()]);
    assert_eq!(info(&rt, &format!("reference-remove-{second}")).label.as_deref(), Some("Remove reference code"));
    select_reference_draft(&mut rt, 0, None);
    assert!(shown(&rt.state).is_empty(), "Remove also updates the held draft");
    assert!(rt.find(&format!("reference-chip-{first}")).is_none());
    assert!(docs.is_dir() && code.is_dir(), "removing a chip does not remove either local folder");
}

// case: ReferenceChips.tsx:39,47–54,55 — the sent selection now belongs to its conversation, not the next unsent draft.
#[test]
fn reading_the_bound_conversation_leaves_its_next_reference_draft_empty() {
    let f = Fixture::read();
    let mut rt = draw(state(&f, None));
    let picked = choose_draft_folder(&mut rt, f.folder("notes"));
    // The actual engine publishes this association when the send becomes a saved conversation.
    references::bind(&f.1, "mission_reference108_sent", None, &[picked.clone()], None).unwrap();
    select_reference_draft(&mut rt, 0, Some("mission_reference108_sent"));
    assert_eq!(shown(&rt.state), [picked]);
    select_reference_draft(&mut rt, 0, None);
    assert!(shown(&rt.state).is_empty(), "the reference already traveled with the sent conversation");
}

// case: ReferenceChips.tsx:97 — the actual picker field keeps no more than 240 UTF-16 units.
#[test]
fn the_repository_field_refuses_a_surrogate_pair_across_its_utf16_boundary() {
    let f = Fixture::read();
    let mut rt = draw(state(&f, None));
    press(&mut rt, "reference-github");
    assert!(info(&rt, "reference-repository").focused);
    // 239 units: the following two-unit scalar cannot be kept or split.
    let allowed = format!("x{}", "🦀".repeat(119));
    let pasted = format!("{allowed}🦀a");
    rt.paste(&pasted);
    rt.frame(0.0);
    assert_eq!(rt.state.reference_work.repository.text, allowed, "the drawn field clips at whole UTF-16 characters");
    assert_eq!(capped_repository(&pasted), allowed, "dispatch applies the same cap to an injected stale edit");
    rt.paste("a");
    rt.frame(0.0);
    assert_eq!(rt.state.reference_work.repository.text, format!("{allowed}a"), "a final one-unit edit fits");
    assert!(!rt.state.reference_work.busy, "editing alone never dispatches a download");
}

#[test]
fn job253_removing_one_reference_does_not_remove_a_second_windows_addition() {
    #[inline(never)]
    fn mount(f: &Fixture, mission: &str) -> Box<Runtime<State>> {
        let mut s=state(f,Some(mission));
        read_list(&mut s);
        let mut rt = Box::new(Runtime::new(s, |s, _| {
            col().w_full().children(view(s, &crate::look::controls::Look::new(true), &s.teammates[0]))
        }, (560.0, 450.0), Env::new(true, 1.0)));
        rt.frame(0.0);
        rt
    }
    let f=Fixture::read();
    let mission="mission_reference253_shared";
    let original=references::add_folder(&f.1,&f.folder("first")).unwrap();
    references::bind(&f.1,mission,None,&[original.id.clone()],None).unwrap();
    let mut first=mount(&f,mission);
    let mut second=mount(&f,mission);
    let extra=f.folder("second");
    press(&mut second,"reference-add-folder");
    assert!(second.file_dialog().is_some());
    second.resolve_file_dialog(Some(extra.clone())).unwrap();
    second.frame(0.0);
    let before=references::select(&f.1,Some(mission),None).unwrap();
    assert_eq!(before.len(),2,"second window did add its reference");
    press(&mut first,&format!("reference-remove-{}",original.id));
    let after=references::select(&f.1,Some(mission),None).unwrap();
    assert_eq!(after,vec![before[1].clone()],"Remove may drop only the chip that was pressed");
    assert!(extra.is_dir());
}

// Job 259: ReferenceChips.tsx:94–97, shell.css:9149–9156,21845–21875.
// The disabled controls must stay readable (muted words, not a faded pill),
// while remaining unavailable to both pointer and keyboard.
fn light_reference_choices_unavailable(s: &mut State) {
    crate::scenes::references_light_scene(s);
    s.reference_work.load_failed = true;
}

fn light_reference_add_unavailable(s: &mut State) {
    light_reference_choices_unavailable(s);
    s.reference_work.github = true;
}

#[inline(never)]
fn drawn_unavailable_reference_words(scene: &str, controls: &[(&str, &str)]) {
    const SCENES: &[(&str, fn(&mut State))] = &[
        ("reference-choices-unavailable", light_reference_choices_unavailable),
        ("reference-add-unavailable", light_reference_add_unavailable),
    ];
    let fixture = Fixture::read();
    let png = fixture.0.join("reference-contrast.png");
    let tree_path = fixture.0.join("reference-contrast.json");
    crate::picture_render(SCENES, vec![
        "--scene".into(), scene.into(), "--theme".into(), "light".into(),
        "--size".into(), "1240x860".into(), "--scale".into(), "1".into(),
        "--at".into(), "1".into(), "--snap".into(), png.to_string_lossy().into_owned(),
        "--tree".into(), tree_path.to_string_lossy().into_owned(),
    ]);
    let image = rune::text::pixel_compare::Image::read_png(&png).expect("actual rendered image");
    let tree: serde_json::Value = serde_json::from_slice(&std::fs::read(tree_path).unwrap()).unwrap();
    let elements = tree["elements"].as_array().unwrap();
    let luminance = |rgb: [u8;3]| {
        let c = rgb.map(|v| {
            let v=f64::from(v)/255.0;
            if v<=0.04045 {v/12.92} else {((v+0.055)/1.055).powf(2.4)}
        });
        0.2126*c[0]+0.7152*c[1]+0.0722*c[2]
    };
    for (key, words) in controls {
        let button = elements.iter().find(|e| e["key"]==*key).expect("actual button");
        assert_eq!(button["role"], "button");
        assert_eq!(button["focusable"], false);
        let prefix = format!("{}/", button["path"].as_str().unwrap());
        let label = elements.iter().find(|e| e["text"]==*words
            && e["path"].as_str().is_some_and(|p| p.starts_with(&prefix)))
            .expect("actual button words");
        let rect: [f64;4] = std::array::from_fn(|i| label["rect"][i].as_f64().unwrap());
        let (x0,y0)=(rect[0].ceil().max(0.0) as usize,rect[1].ceil().max(0.0) as usize);
        let x1=(rect[0]+rect[2]).floor().min(image.width as f64) as usize;
        let y1=(rect[1]+rect[3]).floor().min(image.height as f64) as usize;
        assert!(x1>x0 && y1>y0, "{key}: words on screen");
        let mut colors=std::collections::HashMap::<[u8;3],usize>::new();
        for y in y0..y1 { for x in x0..x1 {
            let at=(y*image.width as usize+x)*3;
            *colors.entry([image.rgb[at],image.rgb[at+1],image.rgb[at+2]]).or_default()+=1;
        }}
        let bg=*colors.iter().max_by_key(|(_,n)|**n).unwrap().0;
        let fg=*colors.keys().min_by(|a,b| luminance(**a).total_cmp(&luminance(**b))).unwrap();
        let contrast=(luminance(bg)+0.05)/(luminance(fg)+0.05);
        assert!(contrast>=4.5, "{key}: actual drawn words {fg:?} on {bg:?} only {contrast:.3}:1");
        assert!(fg.iter().zip([95,101,99]).all(|(&v,w)|v.abs_diff(w)<=8),
            "{key}: actual darkest word ink {fg:?} must use muted text, not the enabled chip ink");
    }
}

#[test]
fn unavailable_reference_choices_have_readable_drawn_light_words() {
    drawn_unavailable_reference_words("reference-choices-unavailable",
        &[("reference-add-folder","Folder on this computer"),("reference-github","GitHub repository")]);
}

#[test]
fn unavailable_reference_add_has_readable_drawn_light_words() {
    drawn_unavailable_reference_words("reference-add-unavailable",
        &[("reference-add-repository","Add repository")]);
}
