//! Mounted witnesses for the five Automation dialogs, from pinned Electron 3f8b2e0b2.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn css(rule: &str, name: &str) -> f32 {
    CSS.split_once(&format!("{rule} {{")).unwrap().1.split_once('}').unwrap().0
        .lines().map(str::trim).find_map(|line| line.strip_prefix(&format!("{name}: ")))
        .unwrap().trim_end_matches(';').trim_end_matches("px").parse().unwrap()
}

fn window() -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    s.reduced_motion.set(true);
    s.browser.initialized = true;
    s.routines.file["routines"][0]["steps"] = json!(["Read C:/work/notes.txt and report."]);
    s.routines.file["routines"][0]["inputs"] = json!([
        {"key":"topic","label":"Topic","kind":"text","required":true}
    ]);
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    frame(&mut rt);
    rt.on_key = Some(crate::on_key);
    rt
}

fn frame(rt: &mut Runtime<State>) {
    for _ in 0..6 { rt.frame(0.05); }
}

fn named(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing press target {key}"));
    rt.pointer_down(x,y); rt.pointer_up(x,y); frame(rt);
}

fn check_frame(rt: &Runtime<State>, key: &str, close: &str, title_key: &str, title: &str) {
    use crate::look::controls::Look;
    let l = Look::new(true);
    let scrim = named(rt, "dialog-scrim-routines");
    assert_eq!(scrim.rect, [0.0, l.t.px("titlebar-height"), 1219.0, 800.0 - l.t.px("titlebar-height")]);
    assert_eq!(scrim.fill, l.c("overlay-scrim"));
    let mut passes = rt.instances.iter().filter(|p|
        p.params[1] == rune::render::KIND_BACKDROP_BLUR && p.rect == scrim.rect);
    let blur = passes.next().expect("the mounted Automation scrim blurs the workroom");
    assert_eq!(blur.params[0] / blur.params[3], l.t.px("scrim-blur"));
    assert!(passes.next().is_none());
    let frame = named(rt, key);
    assert_eq!(frame.role, "dialog");
    assert_eq!(frame.rect[2], css(".lc-dialog", "width"));
    assert_eq!(frame.radius, css(".lc-dialog", "border-radius"));
    assert_eq!(frame.fill, l.c("bg-raised-2"));
    assert_eq!(frame.border, l.c("dialog-edge"));
    assert!((frame.rect[0] + frame.rect[2] / 2.0 - 1219.0 / 2.0).abs() < 0.2, "{:?}", frame.rect);
    assert!((frame.rect[1] + frame.rect[3] / 2.0 - (800.0 + scrim.rect[1]) / 2.0).abs() < 0.2, "{:?}", frame.rect);
    assert!(frame.rect[3] <= scrim.rect[3] - l.t.px("space-8") + 0.2);
    assert_eq!(named(rt, "dialog-head").rect[3], css(".lc-dialog__head", "min-height"));
    let close = named(rt, close);
    assert!(close.focusable);
    assert_eq!(close.label.as_deref(), Some("Close"));
    assert_eq!(close.rect[2..], [css(".lc-dialog__close", "width"), css(".lc-dialog__close", "height")]);
    assert_eq!(named(rt,title_key).text.as_deref(), Some(title));
}

fn check_foot(rt: &Runtime<State>, actions: &[&str]) {
    let body = named(rt, "dialog-body");
    let foot = named(rt, "dialog-foot");
    assert!(!foot.scrolling);
    assert!(foot.rect[1] >= body.rect[1] + body.rect[3] - 0.1);
    let lefts: Vec<f32> = actions.iter().map(|key| {
        let b = named(rt, key);
        assert!(b.rect[1] >= foot.rect[1] && b.rect[1] + b.rect[3] <= foot.rect[1] + foot.rect[3] + 0.1, "{key} outside foot");
        b.rect[0]
    }).collect();
    assert!(lefts.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn a06_new_and_edit_open_the_shared_frame_and_only_the_editor_body_scrolls() {
    // Electron App.tsx:11689–11740; RoutineDialog.tsx:223–249,754–785; shell.css:10661–10793,11262–11270.
    let mut rt = window();
    let shelf = named(&rt, "routine-rt_review").rect;
    for (opener, title, action) in [
        ("routine-new", "New routine", "Save routine"),
        ("routine-edit-rt_review", "Edit routine", "Save changes"),
    ] {
        press(&mut rt, opener);
        check_frame(&rt, "routine-editor", "routine-editor-close", "routine-editor-title", title);
        assert_eq!(named(&rt, "routine-editor-subtitle").text.as_deref(), Some("replayed step by step"));
        assert_eq!(named(&rt, "routine-rt_review").rect, shelf, "opening the form must not move the shelf");
        check_foot(&rt, &["routine-editor-cancel", "routine-save"]);
        assert_eq!(named(&rt,"routine-save").label.as_deref(), Some(action));
        let head = named(&rt,"dialog-head").rect;
        let foot = named(&rt,"dialog-foot").rect;
        let first = named(&rt,"routine-editor-name").rect;
        rt.update(|_, tx| tx.scroll_to_instant("dialog-body", 0.0, 48.0));
        frame(&mut rt);
        assert_eq!(named(&rt,"dialog-head").rect, head);
        assert_eq!(named(&rt,"dialog-foot").rect, foot);
        assert!(named(&rt,"routine-editor-name").rect[1] < first[1], "body must scroll");
        press(&mut rt, "routine-editor-close");
        assert!(rt.state.routines.fields.is_empty());
    }
}

#[test]
fn a08_run_inputs_mount_in_the_real_frame_with_an_inactive_run_and_cancel_in_the_foot() {
    // Electron App.tsx:11677; RoutineInputs.tsx:48–73.
    let mut rt = window();
    press(&mut rt,"routine-run-rt_review");
    check_frame(&rt,"routine-run-dialog","routine-run-close","dialog-title","Run Review the weekly changes");
    check_foot(&rt,&["routine-run-cancel","routine-run-submit"]);
    let run = named(&rt, "routine-run-submit");
    assert!(!run.focusable, "missing required input disables Run");
    assert!((run.opacity - css(".lc-primarybutton:disabled", "opacity")).abs() < 0.01);
    assert!(rt.find("routine-run-unsettled").is_some());
    press(&mut rt,"routine-run-close");
    assert!(rt.state.routines.run_dialog.is_none());
    press(&mut rt,"routine-run-rt_review");
    press(&mut rt,"routine-run-cancel");
    assert!(rt.state.routines.run_dialog.is_none());
}

#[test]
fn a09_template_picker_is_over_the_workroom_with_no_empty_foot_and_keeps_the_preview_route() {
    // Electron App.tsx:11679; RoutineTemplates.tsx:62–76.
    let mut rt = window();
    press(&mut rt,"routine-templates-open");
    check_frame(&rt,"routine-templates-dialog","routine-templates-close","routine-templates-title","Start from a template");
    assert_eq!(named(&rt,"routine-templates-note").text.as_deref(), Some("Each opens as a preview. Nothing is added until you give it to a teammate."));
    assert!(rt.find("dialog-foot").is_none());
    let head = named(&rt, "dialog-head").rect;
    let first = named(&rt, "routine-templates-note").rect;
    rt.update(|_, tx| tx.scroll_to_instant("dialog-body", 0.0, 48.0));
    frame(&mut rt);
    assert_eq!(named(&rt, "dialog-head").rect, head);
    assert!(named(&rt, "routine-templates-note").rect[1] < first[1]);
    press(&mut rt,"routine-templates-close");
    assert!(!rt.state.routines.templates_open);
    press(&mut rt,"routine-templates-open");
    // The backdrop is inert, and the shared keyboard scope takes Escape.
    rt.pointer_down(70.0,140.0); rt.pointer_up(70.0,140.0);
    frame(&mut rt);
    assert!(rt.state.routines.templates_open);
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    frame(&mut rt);
    assert!(!rt.state.routines.templates_open);
}

#[test]
fn a10_importing_a_routine_file_opens_preview_and_does_not_commit_on_cancel() {
    // Electron App.tsx:11680–11687; RoutineFileDialog.tsx:19–32.
    let mut rt = window();
    let before = rt.state.routines.file.clone();
    let path = std::env::temp_dir().join("job179-Report.locust-routine.json");
    std::fs::write(&path, json!({"format":"locust-routine","version":1,"name":"Report",
        "steps":["Read the report."],"inputs":[],"handOffs":[{}],"route":{},"connectors":[]}).to_string()).unwrap();
    press(&mut rt,"routine-import-file");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    frame(&mut rt);
    let _ = std::fs::remove_file(path);
    assert!(rt.state.routines.import_preview.is_some(), "previewing the real file: {}", rt.state.routines.error);
    check_frame(&rt,"routine-import","routine-import-close","dialog-title","Import Report");
    check_foot(&rt,&["routine-import-cancel","routine-import-confirm"]);
    assert!(named(&rt,"routine-import-step-0").text.as_deref().unwrap().contains("Read the report."));
    let import = named(&rt, "routine-import-confirm");
    assert!(!import.focusable, "no owner selected");
    assert!((import.opacity - css(".lc-primarybutton:disabled", "opacity")).abs() < 0.01);
    assert_eq!(named(&rt,"routine-import-owner").role, "combobox");
    press(&mut rt,"routine-import-owner");
    press(&mut rt,"routine-import-owner-codec");
    assert_eq!(rt.state.routines.import_preview.as_ref().unwrap().teammate_id, "codec");
    assert!(named(&rt,"routine-import-confirm").focusable);
    press(&mut rt,"routine-import-close");
    assert!(rt.state.routines.import_preview.is_none());
    assert_eq!(rt.state.routines.file, before);
}

#[test]
fn a11_flagged_paths_open_a_shared_dialog_before_the_platform_save_picker() {
    // Electron App.tsx:11678; RoutineFileDialog.tsx:35–47.
    let mut rt = window();
    press(&mut rt,"routine-export-rt_review");
    assert!(rt.file_dialog().is_none());
    check_frame(&rt,"routine-export-paths","routine-export-close","dialog-title","Paths in this routine");
    check_foot(&rt,&["routine-export-cancel","routine-export-keep-paths","routine-export-as-inputs"]);
    assert!(named(&rt,"routine-export-path-0").text.as_deref().unwrap().starts_with("Step 1: "));
    press(&mut rt,"routine-export-close");
    assert!(rt.file_dialog().is_none());
    assert!(rt.state.routines.export_dialog.is_none());
}

// The roster can land between a painted option and its press. The actual
// item kept by the Select is Argon's ID, not whatever now stands second.
#[test]
fn job259_step_owner_held_pointer_pick_keeps_the_drawn_teammate_after_roster_reorder() {
    let mut rt = window();
    press(&mut rt, "routine-edit-rt_review");
    let key = "routine-step-who-0";
    press(&mut rt, key);
    let offered = "routine-step-who-0-teammate-argon";
    let old = named(&rt, offered);
    assert_eq!(old.role, "option");
    assert_eq!(old.label.as_deref(), Some("Argon"));
    let (x, y) = rt.find(offered).unwrap();
    rt.pointer_down(x, y);
    // Deliver a synthetic roster change with the pointer held; the next
    // frame has not yet redrawn the list.
    rt.update(|s, _| {
        let a = s.teammates.iter().position(|mate| mate.id == "argon").unwrap();
        let b = s.teammates.iter().position(|mate| mate.id == "scout").unwrap();
        s.teammates.swap(a, b);
    });
    assert_eq!(named(&rt, offered).rect, old.rect);
    assert_eq!(rt.state.teammates.iter().filter(|mate| mate.id != "codec").next().unwrap().id, "scout");
    rt.pointer_up(x, y);
    frame(&mut rt);
    assert_eq!(rt.state.routines.entry["handOffs"][0]["teammateId"], "argon",
        "the held press belongs to Argon, never to the teammate now at that index");
    assert_eq!(named(&rt, key).expanded, Some(false));
}

fn a24_select_ax(tree: &Value, key: &str) -> Option<Value> {
    if tree["key"] == key { return Some(tree.clone()); }
    tree["children"].as_array()?.iter().find_map(|child| a24_select_ax(child, key))
}

// A keyboard highlight isn't a commit. If its teammate has been removed
// before Enter, leave the draft untouched; a remaining teammate is not a
// substitute for that retired option.
#[test]
fn job259_step_owner_keyboard_choice_of_withdrawn_teammate_leaves_draft_unchanged() {
    let mut rt = window();
    press(&mut rt, "routine-edit-rt_review");
    let key = "routine-step-who-0";
    press(&mut rt, key);
    let before = rt.state.routines.entry["handOffs"].clone();
    rt.key(rune::Key::Down.into());
    frame(&mut rt);
    let highlighted = a24_select_ax(&rt.accessibility_json(), key).unwrap();
    assert_eq!(highlighted["activeDescendant"], "routine-step-who-0-teammate-argon");
    assert_eq!(rt.state.routines.entry["handOffs"], before);

    rt.update(|s, _| s.teammates.retain(|mate| mate.id != "argon"));
    assert_eq!(a24_select_ax(&rt.accessibility_json(), key).unwrap()["activeDescendant"],
        "routine-step-who-0-teammate-argon", "the last drawn highlight remains Argon");
    rt.key(rune::Key::Enter.into());
    frame(&mut rt);
    assert_eq!(rt.state.routines.entry["handOffs"], before,
        "the departed highlighted teammate is refused, without picking Scout");
    assert_eq!(named(&rt, key).expanded, Some(false));

    // An explicit choice from the new list still works.
    press(&mut rt, key);
    assert!(rt.find("routine-step-who-0-teammate-argon").is_none());
    assert!(rt.find("routine-step-who-0-teammate-scout").is_some());
    rt.key(rune::Key::Down.into());
    frame(&mut rt);
    rt.key(rune::Key::Enter.into());
    frame(&mut rt);
    assert_eq!(rt.state.routines.entry["handOffs"][0]["teammateId"], "scout");
}
