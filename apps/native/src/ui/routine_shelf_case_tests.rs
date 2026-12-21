//! Job 123: real shelf, preview, connector receipt and file-dialog callbacks.
use super::*;
use locust_core::{connector_reader, people, routine_file, routine_io, routine_templates, routines, store::Store};
use rune::{ElementInfo, Env, Runtime};
use std::path::PathBuf;

fn empty() -> State {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    s.routines.file = json!({"schemaVersion":1,"routines":[]});
    s
}
fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1215.0, 1800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}
fn elem(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}
fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}
fn text_present(rt: &Runtime<State>, text: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_ref().is_some_and(|e| e.contains(text)))
}
fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 { rt.frame(0.05); }
}
fn click(rt: &mut Runtime<State>, key: &str) {
    settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}
fn template_buttons(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_ref().is_some_and(|k| k.starts_with("routine-use-template-"))).collect()
}
fn built_routine() -> Value {
    json!({"routineId":"rt_fixture","name":"Notes","teammateId":"codec","steps":["Read notes."],
        "route":{"runtime":"codex","model":"gpt-5","mode":"ask"},"runs":0,
        "createdAt":"2026-10-04T00:00:00.000Z","learnedFrom":[]})
}

// apps/desktop/src/renderer/src/a-new-shelf-offers-starter-routines.test.tsx:28–39
// case: lists each one as a button with its name, its size and what it does, in place of the sentence
#[test]
fn empty_shelf_has_catalog_buttons_and_the_named_questions() {
    let rt = window(empty());
    let catalog = routine_templates::list_shipped_templates();
    let buttons = template_buttons(&rt);
    assert_eq!(buttons.len(), catalog.len(), "the actual shelf must render every catalog template");
    for (entry, name) in buttons.iter().zip(&catalog) {
        assert_eq!(entry.role, "button");
        assert_eq!(entry.label.as_deref(), Some(format!("{} {} {}", name.name, routine_templates::template_meta(name), name.summary).as_str()));
    }
    assert!(text_present(&rt, "Start from a template, or press New routine to write your own."));
    assert!(!has(&rt, "routines-nothing-yet"));
    // RoutineTemplates.tsx:46 renders the supplied labels literally. The
    // shipped draft-a-reply routine has fuller labels than the JSX fixture.
    assert_eq!(elem(&rt, "routine-use-template-draft-a-reply").help.as_deref(),
        Some("It asks: The message you are replying to · Tone · What should your reply say? (optional)"));
}

// apps/desktop/src/renderer/src/a-new-shelf-offers-starter-routines.test.tsx:41–44
// case: offers them after the finished conversations, not instead of them
#[test]
fn a_finished_conversation_is_listed_before_templates() {
    let mut s = empty();
    s.routines.savable = vec![SavableRow { row: locust_core::engine::ConversationRow {
        id: "m1".into(), teammate: "codec".into(), title: "Friday release checks".into(),
        started_by: "the person".into(), state: "completed".into(), updated: "2026-10-04T04:00:00.000Z".into(),
    }, saved: None }];
    let rt = window(s);
    let row = elem(&rt, "routine-savable-row-m1");
    let templates = elem(&rt, "routines-templates-head");
    assert!(text_present(&rt, "Friday release checks"));
    assert_eq!(templates.text.as_deref(), Some("Or start from a template."));
    assert!(row.rect[1] < templates.rect[1]);
}

// apps/desktop/src/renderer/src/a-new-shelf-offers-starter-routines.test.tsx:46–50
// case: keeps the old sentence when there are none to offer
#[test]
fn the_shared_shelf_with_no_catalog_draws_its_empty_sentence() {
    let mut rt = Runtime::new(empty(), |s, _| empty_shelf(s, &Palette::new(true), &[]), (960.0, 760.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(elem(&rt, "routines-nothing-yet").text.as_deref(), Some(locust_core::routine_draft::NOTHING_TO_SAVE_YET));
    assert!(template_buttons(&rt).is_empty());
}

// apps/desktop/src/renderer/src/a-new-shelf-offers-starter-routines.test.tsx:54–61
// case: ends the list with Start from a template, naming the first few
#[test]
fn occupied_shelf_ends_with_one_template_browse_row_not_the_catalog() {
    let mut s = empty();
    s.routines.file["routines"] = json!([built_routine()]);
    let rt = window(s);
    assert_eq!(elem(&rt, "routine-templates-title").text.as_deref(), Some("Start from a template"));
    let line = elem(&rt, "routine-templates-line");
    assert_eq!(line.text.as_deref(), Some("Explain this project, Find what is unfinished, Review a file and 13 more"));
    assert!(template_buttons(&rt).is_empty());
    let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Notes")).unwrap();
    assert!(title.rect[1] < line.rect[1]);
}

// apps/desktop/src/renderer/src/a-new-shelf-offers-starter-routines.test.tsx:63–68
// case: opens the list in a dialog that says nothing is added yet
#[test]
fn real_browse_press_opens_a_named_template_dialog_without_saving() {
    let mut s = empty();
    s.routines.file["routines"] = json!([built_routine()]);
    let mut rt = window(s);
    click(&mut rt, "routine-templates-open");
    let dialog = elem(&rt, "routine-templates-dialog");
    assert_eq!(dialog.role, "dialog");
    assert_eq!(dialog.label.as_deref(), Some("Start from a template"));
    assert!(text_present(&rt, "Nothing is added until you give it to a teammate."));
    assert_eq!(template_buttons(&rt).len(), 16);
    assert_eq!(rt.state.routines.file["routines"].as_array().unwrap().len(), 1);
}

// apps/desktop/src/renderer/src/a-new-shelf-offers-starter-routines.test.tsx:72–77
// case: says how big each one is and how much it asks
#[test]
fn mounted_template_meta_names_steps_and_questions() {
    let rt = window(empty());
    for (id, words) in [("explain-this-project","1 step · no questions"),
        ("challenge-an-idea","4 steps · 1 question"), ("draft-a-reply","1 step · 3 questions")] {
        assert_eq!(elem(&rt, &format!("routine-template-meta-{id}")).text.as_deref(), Some(words));
    }
    let catalog = routine_templates::list_shipped_templates();
    assert_eq!(routine_templates::templates_line(&catalog[..2]), "Explain this project, Find what is unfinished");
}

// apps/desktop/src/renderer/src/a-new-shelf-offers-starter-routines.test.tsx:79–92
// case: previews a template as added, not imported, with no connector list it does not need
#[test]
fn starter_and_file_previews_keep_their_distinct_words() {
    let mut rt = window(empty());
    click(&mut rt, "routine-use-template-review-a-file");
    assert_eq!(elem(&rt, "routine-import").label.as_deref(), Some("Add a starter routine"));
    assert!(text_present(&rt, "Review a file"));
    assert!(text_present(&rt, "runs nothing until you press Run"));
    assert!(!text_present(&rt, "Connectors it needs"));
    assert!(!text_present(&rt, "Import Review a file"));
    click(&mut rt, "routine-import-confirm");
    assert!(rt.state.routines.import_preview.as_ref().unwrap().teammate_id.is_empty());
    assert!(rt.state.routines.file["routines"].as_array().unwrap().is_empty());
    rt.update(|s, _| { s.routines.import_preview.as_mut().unwrap().from_template = false; });
    rt.frame(0.0);
    assert!(text_present(&rt, "Import Review a file"));
    assert!(text_present(&rt, "Connectors it needs"));
}

struct Profile { root: PathBuf, store: Store, workspace: PathBuf }
impl Profile {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-routine-shelf-{}", locust_core::native::uuid_v4().unwrap()));
        let workspace = root.join("work");
        let defaults = root.join("mate");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&defaults).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("teammates.json", &json!({"schemaVersion":1,"missionOwners":{},"settings":{},"teammates":[{
            "teammateId":"codec","name":"Codec","role":"Custom","hue":"lime","createdAt":"2026-10-04T00:00:00.000Z",
            "instructions":"","folder":defaults.to_string_lossy(),"route":{"runtime":"codex","model":"gpt-5","mode":"auto"}
        }]})).unwrap();
        Self { root, store, workspace }
    }
    fn state(&self) -> State {
        let mut s = empty();
        s.data = Some(self.store.clone());
        s.home.folder_path = Some(self.workspace.to_string_lossy().into());
        s.teammates = locust_core::native::parse_roster(&people::team(&self.store).unwrap().to_string()).unwrap();
        s
    }
}
impl Drop for Profile {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

// apps/desktop/src/main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:135–152
// case: flags paths before opening a save dialog, then writes only the converted export
#[test]
fn save_dialog_opens_only_after_path_choice_and_writes_the_converted_file() {
    let p = Profile::new();
    let mut s = p.state();
    let mut row = built_routine();
    row["steps"] = json!([r"Read C:\work\notes."]);
    routines::save(&p.store, { let mut r=row.clone(); r.as_object_mut().unwrap().remove("routineId"); r }).unwrap();
    s.routines.file = routines::list(&p.store).unwrap();
    let id = s.routines.file["routines"][0]["routineId"].as_str().unwrap().to_owned();
    let mut rt = window(s);
    click(&mut rt, &format!("routine-export-{id}"));
    assert!(rt.file_dialog().is_none(), "host picker must not open before handling paths");
    assert!(has(&rt, "routine-export-paths"));
    click(&mut rt, "routine-export-as-inputs");
    let (_, opts) = rt.file_dialog().unwrap_or_else(|| panic!(
        "Save picker requested after conversion; path choice open = {}, notice = {:?}",
        rt.state.routines.export_dialog.is_some(), rt.state.routines.error,
    ));
    assert_eq!(opts.file_name.as_deref(), Some("Notes.routine.md"));
    let path = p.root.join("Notes.routine.md");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    rt.frame(0.0);
    let written = std::fs::read_to_string(path).unwrap();
    assert!(written.contains("\n# Notes\n\n## Step 1\n\nRead {{path}}.\n"));
    let file = routine_file::parse_routine_file(&written).unwrap();
    assert_eq!(file.steps, ["Read {{path}}."]);
    let mut portable_keys: Vec<_> = file.to_json().as_object().unwrap().keys().cloned().collect();
    portable_keys.sort_unstable();
    assert_eq!(portable_keys, ["connectors","format","handOffs","inputs","name","route","steps","version"]);
    assert_eq!(routines::list(&p.store).unwrap()["routines"][0]["steps"], row["steps"]);
    assert!(rt.state.routines.missions.is_empty());
}

// apps/desktop/src/main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:154–172
// case: previews connector presence without creating or running; imports only once, unscheduled and read-only
#[test]
fn actual_import_preview_marks_connected_names_and_saves_the_held_definition_once() {
    let p = Profile::new();
    let mut s = p.state();
    let reader = std::sync::Arc::new(connector_reader::Reader::new(
        Box::new(|_| Some(connector_reader::Read::Text("present: https://example.test - Connected".into()))),
        Box::new(|| 0),
    ));
    reader.refresh();
    s.connectors.reader = Some(reader);
    let path = p.root.join("Notes.locust-routine.json");
    let wire = json!({"format":"locust-routine","version":1,"name":"Notes",
        "steps":["Read {{topic}}"],"inputs":[{"key":"topic","label":"Topic","kind":"text","required":true}],
        "handOffs":[{}],"route":{},"connectors":["present","missing"]});
    std::fs::write(&path, wire.to_string()).unwrap();
    let mut rt = window(s);
    click(&mut rt, "routine-import-file");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    rt.frame(0.0);
    let preview = &rt.state.routines.import_preview.as_ref().unwrap().preview;
    assert_eq!(preview.connectors, [
        routine_io::ConnectorPresence {name:"present".into(),present:true},
        routine_io::ConnectorPresence {name:"missing".into(),present:false},
    ], "file preview has to consult the held connector names");
    let token = preview.token.clone();
    assert_eq!(routines::list(&p.store).unwrap()["routines"], json!([]));
    std::fs::write(path, "not the previewed definition").unwrap();
    // RoutineFileDialog.tsx:26 opens the owner Select before its options can be pressed.
    click(&mut rt, "routine-import-owner");
    click(&mut rt, "routine-import-owner-codec");
    assert_eq!(rt.state.routines.import_preview.as_ref().unwrap().teammate_id, "codec");
    click(&mut rt, "routine-import-confirm");
    assert!(rt.state.routines.import_preview.is_none(), "confirmation refusal: {:?}",
        rt.state.routines.import_preview.as_ref().map(|imp| &imp.error));
    let list = routines::list(&p.store).unwrap();
    let actual = &list["routines"][0];
    assert_eq!(actual["steps"], wire["steps"]);
    assert_eq!(actual["inputs"], wire["inputs"]);
    assert_eq!(actual["workspaceId"], people::workspace_id(&p.workspace));
    assert_eq!(actual["route"]["mode"], "ask");
    assert_eq!(actual["runs"], 0);
    assert!(actual.get("learnedFrom").is_none() || actual["learnedFrom"] == json!([]));
    assert!(actual.get("schedule").is_none());
    assert!(rt.state.routines.missions.is_empty());
    assert!(rt.state.routines.io.import_preview(&p.store, &token, "codec", Some(&people::workspace_id(&p.workspace))).is_err());
    assert_eq!(routines::list(&p.store).unwrap()["routines"].as_array().unwrap().len(), 1);
}
