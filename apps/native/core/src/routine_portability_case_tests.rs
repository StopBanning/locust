//! Job 123: Electron starter templates and portable routines through Native's real store and IO.
use super::*;
use crate::routine_file::{self, parse_routine_file, routine_file_text};
use crate::routine_templates::{self as templates, SHIPPED_TEMPLATES, TEMPLATE_ORDER, TEMPLATE_SUFFIX};
use std::path::PathBuf;

struct Fixture {
    store: Store,
    root: PathBuf,
    teammate: String,
}
impl Fixture {
    fn new() -> Self {
        let (store, root) = tests::test_store();
        let teammate = people::team(&store).unwrap()["teammates"][0]["teammateId"].as_str().unwrap().to_owned();
        Self { store, root, teammate }
    }
    fn saved(&self) -> Vec<Value> {
        routines::list(&self.store).unwrap()["routines"].as_array().unwrap().clone()
    }
    fn inputs() -> Value {
        json!([
            {"key":"topic","label":"Topic","kind":"text","required":true,"default":"default topic"},
            {"key":"tone","label":"Tone","kind":"choice","required":true,"choices":["Brief","Detailed"],"default":"Brief"}
        ])
    }
    fn new_entry(&self) -> Value {
        json!({"name":"Notes","steps":["Say {{topic}} in {{tone}} form."],"inputs":Self::inputs(),
            "teammateId":self.teammate,"route":{"runtime":"codex","model":"gpt-5","mode":"auto"}})
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}
fn keys(v: &Value) -> Vec<&str> {
    let mut held: Vec<_> = v.as_object().unwrap().keys().map(String::as_str).collect();
    held.sort_unstable();
    held
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:27–30
// case: is there: sixteen -- the ten of R16, the challenge of its section 7, three chains, the overnight polish and Council review -- each in the order offered
#[test]
fn sixteen_shipped_files_follow_the_native_shelf_order() {
    let ids: Vec<_> = SHIPPED_TEMPLATES.iter().map(|r| r.0).collect();
    assert_eq!(ids, ["explain-this-project","find-what-is-unfinished","review-a-file","council-review",
        "fix-a-bug","build-a-feature","make-it-faster","polish-overnight","plan-a-change","challenge-an-idea",
        "write-a-status-update","weekly-report-from-notes","summarize-a-long-text","draft-a-reply",
        "check-a-spreadsheet","find-the-gaps-in-a-document"]);
    let shown: Vec<_> = templates::list_shipped_templates().into_iter().map(|t| t.id).collect();
    assert_eq!(shown, ids);
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:32–45
// case: reads as a routine file, names no route, no path and no connector, and asks only for what its steps use
#[test]
fn each_shipped_template_is_a_safe_portable_definition() {
    let edits = regex::Regex::new(r"(?i)\b(edit|write to|modify|delete|commit|push)\b").unwrap();
    let negative = regex::Regex::new("(?i)do not change (any|the) file").unwrap();
    for &(id, _) in SHIPPED_TEMPLATES {
        let f = templates::read_shipped_template(id).unwrap();
        assert_eq!(f.to_json()["route"], json!({}), "{id}");
        assert!(f.connectors.is_empty(), "{id}");
        assert!(absolute_paths_in(&f.steps).is_empty(), "{id}");
        for input in f.inputs {
            assert!(f.steps.iter().any(|step| step.contains(&format!("{{{{{}}}}}", input.key))), "{id}: {}", input.key);
        }
        if f.hand_offs.iter().any(|h| h.check == Some(true)) { continue; }
        for step in f.steps {
            let text = negative.replace_all(&step, "");
            assert!(edits.find_iter(&text).all(|word| !text[word.end()..].to_ascii_lowercase().starts_with(" any file")), "{id}: {step}");
        }
    }
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:47–50
// case: has a name of its own: no two the same
#[test]
fn all_shipped_routine_names_are_distinct() {
    let names: HashSet<_> = SHIPPED_TEMPLATES.iter().map(|(id, _)| templates::read_shipped_template(id).unwrap().name).collect();
    assert_eq!(names.len(), SHIPPED_TEMPLATES.len());
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:52–55
// case: ships: the build lays down each one by name
#[test]
fn every_packaged_routine_asset_is_embedded_by_its_own_name() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/routines");
    let from_disk: HashSet<_> = std::fs::read_dir(&assets).unwrap().map(Result::unwrap)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(TEMPLATE_SUFFIX).map(str::to_owned)).collect();
    assert_eq!(from_disk, TEMPLATE_ORDER.iter().map(|s| s.to_string()).collect());
    for &(id, text) in SHIPPED_TEMPLATES {
        assert_eq!(text, std::fs::read_to_string(assets.join(format!("{id}{TEMPLATE_SUFFIX}"))).unwrap());
    }
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:59–66
// case: lists them in the order offered, each with what it does and what it asks
#[test]
fn native_catalog_exposes_the_order_details_and_questions() {
    let listed = templates::list_shipped_templates();
    assert_eq!(listed.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), TEMPLATE_ORDER);
    let challenge = listed.iter().find(|t| t.id == "challenge-an-idea").unwrap();
    assert_eq!(challenge.name, "Challenge an idea before building it");
    assert_eq!(challenge.steps, 4);
    assert_eq!(challenge.asks, ["The idea"]);
    assert!(listed.iter().all(|t| t.summary.len() > 10));
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:68–73
// case: reads one by its id, and never a path or a file it does not ship
#[test]
fn actual_template_preview_accepts_an_embedded_id_but_not_a_path() {
    let mut io = RoutineIO::new();
    assert!(io.preview_template("review-a-file", Some("ws_test"), &[]).is_ok());
    for id in ["../routines/review-a-file", "..\\x", "C:/Windows/win.ini", "not-a-template", "42"] {
        assert!(io.preview_template(id, Some("ws_test"), &[]).is_err(), "{id}");
    }
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:101–118
// case: previews by id, then adds it once: Ask, no schedule, in this folder, run by nobody
#[test]
fn a_template_is_saved_once_in_the_previewed_folder_in_ask() {
    let f = Fixture::new();
    let mut io = RoutineIO::new();
    let p = io.preview_template("draft-a-reply", Some("ws_test"), &[]).unwrap();
    assert_eq!(p.name, "Draft a reply");
    assert!(p.connectors.is_empty());
    assert!(f.saved().is_empty());
    let row = io.import_preview(&f.store, &p.token, &f.teammate, Some("ws_test")).unwrap();
    assert_eq!(row["workspaceId"], "ws_test", "import must use the previewed workspace");
    assert_eq!(row["route"]["mode"], "ask");
    assert_eq!(row["runs"], 0);
    assert!(row.get("schedule").is_none());
    assert!(io.import_preview(&f.store, &p.token, &f.teammate, Some("ws_test")).is_err());
    assert_eq!(f.saved(), [row]);
}

// apps/desktop/src/main/the-starter-routines-are-routines.test.ts:120–132
// case: asks for a folder first in its own words, not the words for a file
#[test]
fn an_unscoped_template_names_the_folder_not_a_file() {
    let f = Fixture::new();
    let mut io = RoutineIO::new();
    let p = io.preview_template("explain-this-project", None, &[]).unwrap();
    let e = io.import_preview(&f.store, &p.token, &f.teammate, None).unwrap_err();
    assert!(e.contains("Choose the folder your teammates work in first"), "{e}");
    assert!(!e.to_ascii_lowercase().contains("file"), "{e}");
    assert!(f.saved().is_empty());
}

// apps/desktop/src/main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:42–55
// case: round-trips declarations in the real store and refuses undeclared create/update markers
#[test]
fn declarations_round_trip_while_undeclared_create_and_update_are_refused() {
    let f = Fixture::new();
    let fresh = f.new_entry();
    routines::save(&f.store, fresh.clone()).unwrap();
    let saved = f.saved().remove(0);
    assert_eq!(saved["inputs"], Fixture::inputs());
    let mut undeclared = fresh;
    undeclared["inputs"] = json!([]);
    assert!(routines::save(&f.store, undeclared).unwrap_err().contains("not declared"));
    let mut update = json!({"routineId":saved["routineId"],"name":"New","steps":["{{topic}}"],"inputs": null});
    assert!(routines::save(&f.store, update.clone()).unwrap_err().contains("not declared"));
    update["inputs"] = json!([Fixture::inputs()[0]]);
    routines::save(&f.store, update).unwrap();
    let mut changed = f.saved().remove(0);
    assert_eq!(changed["inputs"], json!([Fixture::inputs()[0]]));
    changed["inputs"][0]["key"] = json!("BAD");
    let invalid = routines::parsed_file(&json!({"schemaVersion":1,"routines":[changed]}).to_string()).unwrap();
    assert_eq!(invalid["routines"], json!([]));
    let mut legacy = saved;
    legacy.as_object_mut().unwrap().remove("inputs");
    legacy["steps"] = json!(["Literal {{old}}"]);
    f.store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[legacy]})).unwrap();
    let mut update = json!({"routineId":legacy["routineId"],"name":"Legacy","steps":legacy["steps"]});
    routines::save(&f.store, update.clone()).unwrap();
    assert_eq!(f.saved()[0]["steps"], legacy["steps"]);
    update["inputs"] = Fixture::inputs();
    assert!(routines::save(&f.store, update).unwrap_err().contains("not declared"));
}

// apps/desktop/src/main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:72–82
// case: asserts the exact top-level and nested key sets, with machine and execution data absent
#[test]
fn exported_keys_do_not_include_workspace_run_or_teammate_identity() {
    let f = Fixture::new();
    let mut row = f.new_entry();
    row["workspaceId"] = json!("ws_private");
    row["learnedFrom"] = json!(["mission_private"]);
    row["runs"] = json!(9);
    row["schedule"] = json!({"kind":"every","hours":4});
    row["handOffs"] = json!([{"teammateId":"tm_private","check":true}]);
    let original_steps = vec!["Say {{topic}} in {{tone}} form.".into()];
    let inputs = crate::routine_inputs::parse_inputs_array(&Fixture::inputs()).unwrap();
    let file = routine_file::routine_to_file(&row, &original_steps, &inputs, &|_| Some("Finance Bro".into()), &[]);
    let text = routine_file_text(&file);
    let wire: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(keys(&wire), ["connectors","format","handOffs","inputs","name","route","steps","version"]);
    assert_eq!(keys(&wire["route"]), ["runtime"]);
    assert_eq!(keys(&wire["handOffs"][0]), ["check","role"]);
    assert_eq!(keys(&wire["inputs"][0]), ["default","key","kind","label","required"]);
    for word in ["tm_private","mission_private","ws_private","schedule","runs","staged","execution","learnedFrom"] {
        assert!(!text.contains(word), "{word}");
    }
    assert_eq!(parse_routine_file(&text).unwrap(), file);
}

// apps/desktop/src/main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:84–93
// case: refuses another format/version, hidden fields, invalid nested fields and undeclared placeholders
#[test]
fn the_import_parser_refuses_other_versions_and_hidden_fields() {
    let f = Fixture::new();
    let base = routine_file::routine_to_file(&f.new_entry(), &["Say {{topic}}".into()], &crate::routine_inputs::parse_inputs_array(&Fixture::inputs()).unwrap(), &|_| None, &[]).to_json();
    for (key, val) in [
        ("format", json!("other")), ("version", json!(2)), ("schedule", json!({})),
        ("route", json!({"runtime":"codex","model":"secret"})), ("handOffs", json!([{"teammateId":"tm_one"}])),
        ("inputs", json!([])), ("inputs", json!([{"key":"topic","label":"Topic","kind":"text","required":true,"token":"secret"}])),
    ] {
        let mut bad = base.clone(); bad[key] = val;
        assert!(parse_routine_file(&bad.to_string()).is_err(), "{key}: {bad}");
    }
    let mut missing = base;
    missing.as_object_mut().unwrap().remove("inputs");
    missing["steps"] = json!(["ordinary step"]);
    assert!(parse_routine_file(&missing.to_string()).is_err());
    assert!(parse_routine_file("not json").is_err());
    assert!(parse_routine_file(&" ".repeat(512 * 1024 + 1)).is_err());
}

// apps/desktop/src/main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:95–103
// case: flags Windows and home paths inside prose, and converts repeated paths without changing the source
#[test]
fn prose_paths_become_reused_portable_questions_without_touching_source() {
    let steps = vec![r"Read C:\work\notes, then /home/test/docs.".into(), r"Read C:\work\notes again.".into()];
    let existing = crate::routine_inputs::parse_inputs_array(&json!([{"key":"path","label":"Existing","kind":"text","required":false}])).unwrap();
    let paths: Vec<_> = absolute_paths_in(&steps).into_iter().map(|p| (p.step, p.path)).collect();
    assert_eq!(paths, [(1,String::from(r"C:\work\notes")),(1,String::from("/home/test/docs")),(2,String::from(r"C:\work\notes"))]);
    let (converted, _) = paths_as_inputs(&steps, &existing).unwrap();
    assert_eq!(converted, ["Read {{path_2}}, then {{path_3}}.", "Read {{path_2}} again."]);
    assert!(steps[0].contains(r"C:\work"));
    let quoted = vec![r#"Read "C:\My Folder\file.md"."#.into()];
    assert_eq!(absolute_paths_in(&quoted)[0].path, r"C:\My Folder\file.md");
    let (converted, inputs) = paths_as_inputs(&quoted, &[]).unwrap();
    assert_eq!(converted, [r#"Read "{{path}}"."#]);
    assert_eq!(inputs[0].to_json()["required"], true);
    assert_eq!(inputs[0].to_json()["kind"], "text");
}

// apps/desktop/src/main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:174–186
// case: refuses a preview from a different folder, removed teammates and fabricated tokens
#[test]
fn stale_folder_removed_teammate_and_invented_tokens_never_save() {
    let f = Fixture::new();
    let mut io = RoutineIO::new();
    let p = io.preview_template("review-a-file", Some("ws_test"), &[]).unwrap();
    assert!(io.import_preview(&f.store, "invented", &f.teammate, Some("ws_test")).is_err());
    assert!(io.import_preview(&f.store, &p.token, "tm_gone", Some("ws_test")).is_err());
    assert!(io.import_preview(&f.store, &p.token, &f.teammate, Some("ws_elsewhere")).is_err());
    assert!(f.saved().is_empty());
}
