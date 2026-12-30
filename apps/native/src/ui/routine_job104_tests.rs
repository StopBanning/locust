use super::*;
use rune::{ElementInfo, Env, Runtime};

fn fixture() -> State {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    s.routines.file = json!({"routines": [{
        "routineId": "rt_fixture", "name": "Check the release", "teammateId": "codec", "steps": ["Read"],
        "staged": {"attemptId": "copy", "changed": ["note.md"], "deleted": []}
    }]});
    s
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1215.0, 1800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn present(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = element(rt, key).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
}

const DISCARD: &str = "routine-discard-rt_fixture";
const DISCARD_NAME: &str = "Discard the changes from Check the release";

fn press_at(rt: &mut Runtime<State>, at: u64) {
    rt.state.routines.discard_test_ms = at;
    click(rt, DISCARD);
}

// case: RoutineChanges.tsx:31–35,49–55 — the group and resting Discard both name the routine.
#[test]
fn job104_changes_names_the_group_and_discard_in_the_real_shelf() {
    let rt = window(fixture());
    let group = element(&rt, "routine-changes-rt_fixture");
    assert_eq!(group.role, "group");
    assert_eq!(group.label.as_deref(), Some("Changes waiting from Check the release"));
    let discard = element(&rt, DISCARD);
    assert!(discard.focusable);
    assert_eq!(discard.label.as_deref(), Some(DISCARD_NAME));
}

// case: RoutineChanges.tsx:32–35 and shell.css:17847–17853 — the head’s file-count suffix is muted.
#[test]
fn job104_changes_file_count_uses_muted_ink() {
    let rt = window(fixture());
    let heading = element(&rt, "routine-changes-head-rt_fixture");
    assert_eq!(heading.text.as_deref(), Some("Waiting for you · its last run changed 1 file in its copy"));
    assert_eq!(heading.text_color, Some(crate::look::controls::Look::new(true).c("text-muted")));
}

// case: ArmedButton.tsx:17,61–69; RoutineChanges.tsx:49–56 — 399ms is not confirmation, 400ms is.
#[test]
fn job104_discard_ignores_the_quick_second_press_without_resetting_the_clock() {
    let mut rt = window(fixture());
    press_at(&mut rt, 5);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
    press_at(&mut rt, 404);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
    press_at(&mut rt, 405);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some(DISCARD_NAME));
}

// case: BoardScreen.tsx:248–255; ArmedButton.tsx:17,61–69 — the Board's own Discard
// declines a second press before 400ms and confirms once the original question is mature.
#[test]
fn job104_board_discard_confirms_at_400ms_from_the_real_board() {
    let mut s = fixture();
    s.org.routines.push(crate::org::RoutineName {
        id: "rt_fixture".into(), name: "Check the release".into(), steps: 1,
        teammate: None, staged_files: Some(1),
    });
    crate::pages::show(&mut s, crate::pages::Page::Board);
    let mut rt = window(s);
    let discard = "board-routine-discard-rt_fixture";
    assert_eq!(element(&rt, discard).label.as_deref(), Some(DISCARD_NAME));
    for (at, expected) in [(0, "Discard for good?"), (399, "Discard for good?"), (400, DISCARD_NAME)] {
        rt.state.routines.discard_test_ms = at;
        click(&mut rt, discard);
        assert_eq!(element(&rt, discard).label.as_deref(), Some(expected), "Board Discard at {at}ms");
    }
}

// case: ArmedButton.tsx:54 — focus leaving Discard takes the question back.
#[test]
fn job104_discard_blur_requires_a_fresh_first_press() {
    let mut rt = window(fixture());
    press_at(&mut rt, 0);
    assert!(element(&rt, DISCARD).focused);
    rt.key(Key::Tab.into());
    rt.frame(0.0);
    assert!(!element(&rt, DISCARD).focused);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some(DISCARD_NAME));
    press_at(&mut rt, 600);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
}

// case: ArmedButton.tsx:55–59 — Escape consumes and disarms the question.
#[test]
fn job104_discard_escape_requires_a_fresh_first_press() {
    let mut rt = window(fixture());
    press_at(&mut rt, 0);
    rt.key(Key::Escape.into());
    rt.frame(0.0);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some(DISCARD_NAME));
    press_at(&mut rt, 600);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
}

// case: RoutineChanges.tsx:25–26,49–56 / ArmedButton.tsx:40 — confirmation belongs to the same offered copy.
#[test]
fn job104_a_stale_discard_does_not_carry_an_arm_to_replacement_changes() {
    let mut rt = window(fixture());
    press_at(&mut rt, 0);
    rt.state.routines.file["routines"][0]["staged"]["attemptId"] = json!("next-copy");
    // Before the settle time, a valid press would leave the arm intact. A stale
    // press must actively clear it, not merely hide it when the next frame draws.
    press_at(&mut rt, 399);
    assert!(rt.state.routines.armed_discard.is_none(), "a stale press must clear the old arm even before 400ms");
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some(DISCARD_NAME));

    let mut rt = window(fixture());
    press_at(&mut rt, 0);
    rt.state.routines.file["routines"][0]["staged"]["attemptId"] = json!("next-copy");
    press_at(&mut rt, 500); // press the old handler, before a draw
    assert!(rt.state.routines.armed_discard.is_none());
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some(DISCARD_NAME));
    press_at(&mut rt, 600);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
}

fn recovery_fixture(can_continue: bool) -> State {
    let mut s = fixture();
    s.routines.file["routines"][0]["execution"] = json!({"status": "held", "attemptId": "attempt-fixture", "step": 1, "of": 2,
        "missionId": "thread-fixture", "steps": ["First fixture", "Second fixture"],
        "route": {"runtime": "codex", "model": "fixture", "mode": "ask"},
        "canContinue": can_continue, "startedAt":"2026-10-02T18:00:00Z"});
    s
}

// case: RoutineRecovery.tsx:101–105 — effects use the saved, ordered steps only after expanding.
#[test]
fn job104_recovery_fold_draws_saved_steps_in_order() {
    let mut rt = window(recovery_fixture(false));
    let details = "routine-recovery-details-rt_fixture";
    assert_eq!(element(&rt, details).expanded, Some(false));
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("1. First fixture")));
    click(&mut rt, details);
    assert_eq!(element(&rt, details).expanded, Some(true));
    let elements = rt.elements();
    let index = |words| elements.iter().position(|e| e.text.as_deref() == Some(words)).unwrap();
    assert!(index("codex · fixture · ask") < index("1. First fixture"));
    assert!(index("1. First fixture") < index("2. Second fixture"));
}

// case: RoutineRecovery.tsx:134–142 — the plain checkbox enables Keep/Abandon, but never unconfirmed Continue.
#[test]
fn job104_recovery_controls_are_drawn_disabled_before_acknowledgement() {
    let mut rt = window(recovery_fixture(false));
    let keep = "routine-keep-schedule-rt_fixture";
    let go = "routine-continue-rt_fixture";
    let review = "routine-reviewed-rt_fixture";
    assert_eq!(element(&rt, review).role, "checkbox");
    assert!(!element(&rt, keep).focusable && !element(&rt, go).focusable);
    click(&mut rt, review);
    assert!(element(&rt, keep).focusable);
    assert!(!element(&rt, go).focusable);
}

// case: RoutineRecovery.tsx:28–39,134–145 — refusal stays in the card and resets review.
#[test]
fn job104_recovery_refusal_is_in_the_card_not_the_page() {
    let mut rt = window(recovery_fixture(true));
    click(&mut rt, "routine-reviewed-rt_fixture");
    click(&mut rt, "routine-keep-schedule-rt_fixture");
    let alert = element(&rt, "routine-recovery-error-rt_fixture");
    assert_eq!(alert.role, "alert");
    assert_eq!(alert.text.as_deref(),
        Some("Could not record your decision. Reload routines and check the saved attempt before trying again."));
    // shell.css:19023–19025: the red made for words, not the one for marks.
    assert_eq!(alert.text_color, Some(crate::look::controls::Look::new(true).c("red-text")));
    assert!(rt.state.routines.error.is_empty());
    assert!(!element(&rt, "routine-keep-schedule-rt_fixture").focusable);
}

#[inline(never)]
fn job258_recovery_saved_state(store: &crate::store::Store) -> State {
    let mut s = recovery_fixture(true);
    s.data = Some(store.clone());
    s.browser.initialized = true;
    let row = &mut s.routines.file["routines"][0];
    row.as_object_mut().unwrap().remove("staged");
    row["steps"] = json!(["First fixture", "Second fixture"]);
    row["route"] = json!({"runtime":"codex","mode":"ask"});
    row["createdAt"] = json!("2026-10-01T00:00:00Z");
    row["runs"] = json!(0);
    row["workspaceId"] = json!("ws_fixture");
    row["execution"]["workspaceId"] = json!("ws_fixture");
    row["execution"]["updatedAt"] = json!("2026-10-02T18:00:00Z");
    s.routines.file["schemaVersion"] = json!(1);
    store.save_json("routines.json", &s.routines.file).unwrap();
    s.routines.cadence = Cadence { tick: std::time::Duration::from_secs(3600), watch: std::time::Duration::from_secs(3600), ended: std::time::Duration::from_secs(3600) };
    s
}

#[inline(never)]
fn job258_recovery_window(store: &crate::store::Store) -> Box<Runtime<State>> {
    Box::new(Runtime::new(job258_recovery_saved_state(store), crate::view, (1215.0, 1800.0), Env::new(true, 1.0)))
}

#[test]
fn job258_the_recovery_button_returns_after_a_refused_worker_answer() {
    use locust_core::routine_runner::Host;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("locust-recovery-owner-{}-{}", std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let owner = locust_core::routine_host::LiveHost::new(store.clone(), chrono::Utc::now());
    assert!(owner.arrival_owner());
    let mut rt = job258_recovery_window(&store);
    rt.frame(0.0);
    let review = "routine-reviewed-rt_fixture";
    let keep = "routine-keep-schedule-rt_fixture";
    click(&mut rt, review);
    click(&mut rt, keep);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        rt.update(|s, _| { poll(s); });
        rt.frame(0.0);
        if present(&rt, "routine-recovery-error-rt_fixture") { break; }
        assert!(std::time::Instant::now() < deadline, "the worker's refusal never reached the card");
        std::thread::yield_now();
    }
    assert_eq!(element(&rt, "routine-recovery-error-rt_fixture").text.as_deref(),
        Some("Another Locust window is running your routines. Do this there."));
    assert!(element(&rt, review).focusable, "review is no longer held by the refused answer");
    assert!(!element(&rt, keep).focusable, "review itself has been cleared");
    click(&mut rt, review);
    assert!(element(&rt, keep).focusable, "a deliberate new review re-enables the decision");
    assert_eq!(locust_core::routines::progress::get(&store,"rt_fixture").unwrap().unwrap()["execution"]["attemptId"],"attempt-fixture");
    drop(rt);
    drop(owner);
    let _ = std::fs::remove_dir_all(root);
}

// case: AutomationsScreen.tsx:425–431 — changes precede the recovery card if both are present.
#[test]
fn job104_changes_appears_before_recovery() {
    let rt = window(recovery_fixture(true));
    let changes = element(&rt, "routine-changes-rt_fixture");
    let recovery = element(&rt, "routine-recovery-rt_fixture");
    assert!(changes.rect[1] + changes.rect[3] <= recovery.rect[1]);
}

// case: RoutineRecovery.tsx:97–100 — the saved-conversation tooltip contains the full mission ID.
#[test]
fn job104_recovery_open_tooltip_names_the_saved_mission() {
    let rt = window(recovery_fixture(true));
    let open = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Open the saved conversation")).unwrap();
    assert_eq!(open.help.as_deref(), Some("thread-fixture"));
}

fn editor(steps: Vec<String>, inputs: Value) -> Runtime<State> {
    let mut s = fixture();
    edit(&mut s, json!({"name": "", "teammateId": "codec", "steps": steps, "inputs": inputs}));
    Runtime::new(s, crate::view, (1215.0, 6000.0), Env::new(true, 1.0))
}

// case: RoutineDialog.tsx:239–249 — the name stops at 80 UTF-16 units, not 80 Rust scalars.
#[test]
fn job104_routine_name_uses_the_html_limit_in_the_live_editor() {
    let mut rt = editor(vec!["Read".into()], json!([]));
    rt.frame(0.0);
    click(&mut rt, "routine-editor-name");
    rt.paste(&"💡".repeat(41));
    rt.frame(0.0);
    assert_eq!(rt.state.routines.fields[0].text, "💡".repeat(40));
}

// case: RoutineDialog.tsx:427–430,543–556 — the button stays and the cap says why it is off.
#[test]
fn job104_routine_step_cap_keeps_the_add_control_visible_and_disabled() {
    let mut rt = editor(vec!["Read".into(); 12], json!([]));
    rt.frame(0.0);
    assert_eq!(element(&rt, "routine-step-count").text.as_deref(), Some("Steps 12 of 12"));
    let add = element(&rt, "routine-step-add");
    assert!(!add.focusable);
    assert_eq!(add.help.as_deref(), Some("A routine holds 12 steps at most"));
}

// case: RoutineDialog.tsx:467–478,534–538; shared/step-budget.ts:40–43 — remove can remove one step and the warning is beside it.
#[test]
fn job104_last_step_has_a_numbered_remove_and_a_local_length_warning() {
    let mut rt = editor(vec!["x".repeat(8001)], json!([]));
    rt.frame(0.0);
    assert_eq!(element(&rt, "routine-step-remove-0").label.as_deref(), Some("Remove step 1"));
    assert!(element(&rt, "routine-step-too-long-0").text.as_deref().unwrap().starts_with("1 character too long."));
    click(&mut rt, "routine-step-remove-0");
    assert!(rt.state.routines.steps.is_empty());
    assert_eq!(element(&rt, "routine-step-count").text.as_deref(), Some("Steps 0 of 12"));
}

// case: RoutineDialog.tsx:754–761 — Cancel comes before Save.
#[test]
fn job104_routine_cancel_precedes_save_in_the_actual_editor() {
    let mut rt = editor(vec!["Read".into()], json!([]));
    rt.frame(0.0);
    assert!(element(&rt, "routine-editor-cancel").rect[0] < element(&rt, "routine-save").rect[0]);
}

// case: RoutineDialog.tsx:252–256 — the route receipt for a known runner leads with the real teammate face.
#[test]
fn job104_routine_known_runner_has_a_face_before_the_words() {
    let mut rt = editor(vec!["Read".into()], json!([]));
    rt.frame(0.0);
    assert!(element(&rt, "routine-runner-face").rect[0] < element(&rt, "routine-runs-it").rect[0]);
}

// case: RoutineInputs.tsx:14–20,33–39 — explanations, numbered legends and the Add default.
#[test]
fn job104_inputs_have_an_explanation_numbered_fields_and_the_new_key() {
    let mut rt = editor(vec!["Read".into()], json!([]));
    rt.frame(0.0);
    assert!(element(&rt, "routine-input-instructions").text.unwrap().starts_with("Write {{key}} in a step"));
    click(&mut rt, "routine-add-input");
    assert_eq!(rt.state.routines.input_rows[0].key.text, "input_1");
    assert_eq!(element(&rt, "routine-input-legend-0").text.as_deref(), Some("Input 1"));
    assert_eq!(element(&rt, "routine-input-remove-0").label.as_deref(), Some("Remove input 1"));
    let remove = element(&rt, "routine-input-remove-0");
    assert!(element(&rt, "routine-input-default-0").rect[1] < remove.rect[1]);
    let [x, _, width, _] = remove.rect;
    assert!(x >= 0.0 && x + width <= 1215.0, "Remove input is inside the window: {:?}", remove.rect);
    assert!(rt.accessibility_action("routine-input-remove-0", rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    assert!(rt.state.routines.input_rows.is_empty());
}

// case: RoutineInputs.tsx:19–20 — Key and Label cap UTF-16 entry on their drawn controls.
#[test]
fn job104_routine_input_key_and_label_use_the_browser_limits() {
    let mut rt = editor(vec!["Read".into()], json!([{"key":"x","label":"Y","kind":"text","required":false}]));
    rt.frame(0.0);
    click(&mut rt, "routine-input-key-0");
    rt.paste(&"a".repeat(50));
    rt.frame(0.0);
    assert_eq!(rt.state.routines.input_rows[0].key.text.encode_utf16().count(), 32);
    click(&mut rt, "routine-input-label-0");
    rt.paste(&"💡".repeat(50));
    rt.frame(0.0);
    assert_eq!(rt.state.routines.input_rows[0].label.text.encode_utf16().count(), 79);
}

// case: RoutineInputs.tsx:27 — commas belong to a choice; only line breaks split them.
#[test]
fn job104_routine_choice_values_split_by_line_and_keep_commas() {
    let mut rt = editor(vec!["Read".into()], json!([{"key":"tone","label":"Tone","kind":"choice","required":false,
        "choices":["Yes, please","No, thanks"]}]));
    rt.frame(0.0);
    assert_eq!(element(&rt, "routine-input-options-0").label.as_deref(), Some("Input 1 choices"));
    assert_eq!(rt.state.routines.input_rows[0].options.text, "Yes, please\nNo, thanks");
    let serialized = serialize_input_rows(&rt.state.routines.input_rows);
    assert_eq!(serialized[0]["choices"], json!(["Yes, please","No, thanks"]));
}

// case: RoutineInputs.tsx:35–39 — Add input stays in the editor when full.
#[test]
fn job104_routine_full_input_editor_keeps_add_disabled() {
    let mut rt = editor(vec!["Read".into()], json!((0..12).map(|i|
        json!({"key": format!("value_{i}"), "label": format!("Input {i}"), "kind":"text","required":false})).collect::<Vec<_>>()));
    rt.frame(0.0);
    assert_eq!(rt.state.routines.input_rows.len(), 12);
    assert!(!element(&rt, "routine-add-input").focusable);
}

// case: RoutineFileDialog.tsx:46 — the less-transforming export choice comes first.
#[test]
fn job104_routine_export_keep_is_before_make_inputs() {
    let mut s = fixture();
    s.routines.export_dialog = Some(ExportDialogState { routine: s.routines.file["routines"][0].clone(), paths: vec!["Step 1: /fixture".into()] });
    let rt = window(s);
    assert!(present(&rt, "routine-export-paths"));
    let keep = element(&rt, "routine-export-keep-paths");
    let change = element(&rt, "routine-export-as-inputs");
    // RoutineFileDialog.tsx:46 draws a named button with its visible words inside.
    for (button, label) in [(&keep, "Keep paths"), (&change, "Make paths inputs")] {
        assert_eq!(button.label.as_deref(), Some(label));
        assert!(rt.elements().iter().any(|word| word.text.as_deref() == Some(label)
            && word.rect[0] >= button.rect[0] && word.rect[0] + word.rect[2] <= button.rect[0] + button.rect[2] + 0.1
            && word.rect[1] >= button.rect[1] && word.rect[1] + word.rect[3] <= button.rect[1] + button.rect[3] + 0.1),
            "visible button words must remain inside their action");
    }
    assert!(keep.rect[0] < change.rect[0]);
}

fn save_with_export_path_choice(button: &str) -> locust_core::routine_file::RoutineFile {
    let mut s = fixture();
    let mut routine = s.routines.file["routines"][0].clone();
    routine["steps"] = json!([r#"Read "C:\My Folder\file.md"."#]);
    s.routines.export_dialog = Some(ExportDialogState {
        routine, paths: vec![r"Step 1: C:\My Folder\file.md".into()],
    });
    let mut rt = window(s);
    assert!(present(&rt, "routine-export-paths"));
    click(&mut rt, button);
    assert!(rt.state.routines.export_dialog.is_none());
    assert_eq!(rt.file_dialog().expect("the export choice opens a native Save dialog").0, rune::FileDialogKind::Save);

    // No wall clock or shared environment changes; reserve a fresh directory atomically.
    static NEXT_DIR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = loop {
        let id = NEXT_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("locust-routine-104-{}-{id}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("could not reserve test export directory: {e}"),
        }
    };
    struct RemoveDir(std::path::PathBuf);
    impl Drop for RemoveDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let dir = RemoveDir(dir);
    let target = dir.0.join("chosen.routine.md");
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    rt.frame(0.0);
    let text = std::fs::read_to_string(target).expect("save dialog writes the selected routine file");
    locust_core::routine_file::parse_routine_file(&text).unwrap()
}

// case: RoutineFileDialog.tsx:46; main/routine-io.ts:87 — Keep exports the original step with no new input.
#[test]
fn job104_keep_paths_writes_the_original_step() {
    let written = save_with_export_path_choice("routine-export-keep-paths");
    assert_eq!(written.steps, [r#"Read "C:\My Folder\file.md"."#]);
    assert!(written.inputs.is_empty(), "Keep paths does not manufacture an input");
}

// case: RoutineFileDialog.tsx:46; main/a-routine-asks-for-inputs-and-travels-as-a-file.test.ts:101 —
// the quoted Windows path becomes a required text input only on Make paths inputs.
#[test]
fn job104_make_paths_inputs_writes_the_transformed_step_and_input() {
    let written = save_with_export_path_choice("routine-export-as-inputs");
    assert_eq!(written.steps, [r#"Read "{{path}}"."#]);
    assert_eq!(written.inputs.len(), 1);
    let input = &written.inputs[0];
    assert_eq!(input.key, "path");
    assert_eq!(input.label, "Path");
    assert_eq!(input.kind.as_str(), "text");
    assert!(input.required);
}

// case: RoutineTemplates.tsx:40–51 — button's content-derived name includes facts and summary.
#[test]
fn job104_routine_template_accessible_name_has_all_visible_words() {
    let mut s = fixture();
    s.routines.templates_open = true;
    let rt = window(s);
    let info = locust_core::routine_templates::list_shipped_templates().into_iter().next().unwrap();
    let template = element(&rt, &format!("routine-use-template-{}", info.id));
    assert_eq!(template.role, "button");
    assert_eq!(template.label.as_deref(),
        Some(format!("{} {} {}", info.name, locust_core::routine_templates::template_meta(&info), info.summary).as_str()));
}

// case: RoutineInputs.tsx:28–32 — a folder has no default entry and cannot carry an old default into the save.
#[test]
fn job104_folder_input_has_no_default_field_or_saved_default() {
    let mut rt = editor(vec!["Read".into()], json!([]));
    rt.state.routines.input_rows.push(InputDraft {
        key: field("folder"), label: field("Where"), kind: "folder".into(), required: true,
        options: field(""), default_val: field("a stale value"),
    });
    rt.frame(0.0);
    assert!(!present(&rt, "routine-input-default-0"));
    assert_eq!(element(&rt, "routine-input-folder-note-0").text.as_deref(), Some("Chosen with the folder picker when you run; no default."));
    assert!(serialize_input_rows(&rt.state.routines.input_rows)[0].get("default").is_none());
}

// case: RoutineRecovery.tsx:28–39,134–142 — a queued recovery keeps its own controls disabled.
#[test]
fn job104_recovery_waits_for_its_own_decision_to_finish() {
    let mut s = recovery_fixture(true);
    s.routines.reviewed = Some("attempt-fixture".into());
    s.routines.recovery_busy.insert(("rt_fixture".into(), "attempt-fixture".into()));
    let rt = window(s);
    for key in ["routine-reviewed-rt_fixture", "routine-keep-schedule-rt_fixture", "routine-continue-rt_fixture"] {
        assert!(!element(&rt, key).focusable, "{key} is disabled while the recorded decision is pending");
    }
}

// case: RoutineRecovery.tsx:28,137–142 — an unacknowledged decision cannot reach the host.
#[test]
fn job104_pressing_a_disabled_recovery_action_does_not_record_a_decision() {
    for key in ["routine-keep-schedule-rt_fixture", "routine-continue-rt_fixture", "routine-abandon-rt_fixture"] {
        let mut rt = window(recovery_fixture(true));
        let tree = rt.accessibility_tree();
        let (_, control) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).expect(key);
        assert!(control.is_disabled(), "{key} is exposed but off");
        assert!(!rt.accessibility_action(key, rune::accesskit::Action::Click, None));
        click(&mut rt, key);
        assert!(!present(&rt, "routine-recovery-error-rt_fixture"));
        click(&mut rt, "routine-reviewed-rt_fixture");
        let tree = rt.accessibility_tree();
        let (_, control) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).expect(key);
        assert!(!control.is_disabled(), "a positive control: {key} was active");
        rt.state.routines.reviewed = None; // stale action delivered before the next draw
        click(&mut rt, key);
        assert!(!present(&rt, "routine-recovery-error-rt_fixture"), "a stale {key} must not invoke the unavailable host");
        assert!(rt.state.routines.recovery_busy.is_empty());
        assert!(rt.state.routines.reviewed.is_none());
    }
}

// case: RoutineChanges.tsx:25–26,49–56; ArmedButton.tsx:40 — a discarded row losing its waiting
// state unmounts the confirmation; the same staged record appearing again must ask from scratch.
#[test]
fn job104_poll_disarms_a_target_that_no_longer_waits_on_the_same_page() {
    let mut rt = window(fixture());
    press_at(&mut rt, 5);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
    let staged = rt.state.routines.file["routines"][0]["staged"].clone();
    rt.state.routines.file["routines"][0]["staged"] = Value::Null;
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Routines));
    // Before another press, the real window poll must forget the old question.
    assert!(poll(&mut rt.state), "the lost target must make the window redraw");
    assert!(rt.state.routines.armed_discard.is_none(), "a no-longer-waiting target may not retain its Discard confirmation");
    rt.update(|_, _| {});
    rt.frame(0.0);
    assert!(!present(&rt, DISCARD));

    // Replay an otherwise identical receipt at a time when the old question would have settled.
    rt.update(|s, _| s.routines.file["routines"][0]["staged"] = staged);
    rt.frame(0.0);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some(DISCARD_NAME));
    press_at(&mut rt, 505);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
}

// case: RoutineChanges.tsx:25–26,49–56; ArmedButton.tsx:40 — when persisted state loses
// the waiting changes, reloading unmounts the confirmation before the next window poll can see it.
#[test]
fn job104_reloading_a_settled_routine_forgets_its_armed_discard_before_poll() {
    struct Clean(std::path::PathBuf);
    impl Drop for Clean {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let root = Clean(std::env::temp_dir().join(format!(
        "locust-reload-routine-{}", locust_core::native::uuid_v4().unwrap(),
    )));
    let electron = root.0.join("electron");
    std::fs::create_dir_all(&electron).unwrap();
    let mut rt = window(fixture());
    press_at(&mut rt, 5);
    assert_eq!(element(&rt, DISCARD).label.as_deref(), Some("Discard for good?"));
    let mut disk = rt.state.routines.file.clone();
    disk["schemaVersion"] = json!(1);
    disk["routines"][0].as_object_mut().unwrap().remove("staged").expect("the fixture really was waiting");
    // What every saved routine carries: a row without them is not read back (Electron routine-store.ts `parsedRoutine`).
    disk["routines"][0]["createdAt"] = json!("2026-11-01T00:00:00.000Z");
    disk["routines"][0]["runs"] = json!(1);
    disk["routines"][0]["learnedFrom"] = json!([]);
    disk["routines"][0]["route"] = json!({"runtime": "codex", "mode": "ask"});
    std::fs::write(electron.join("routines.json"), disk.to_string()).unwrap();
    rt.state.data = Some(store::Store::new(root.0.join("native"), electron).unwrap());

    // Call production reload, with no frame and no poll before the assertions.
    reload(&mut rt.state);
    assert_eq!(rt.state.routines.file["routines"][0]["routineId"], "rt_fixture");
    assert!(rt.state.routines.file["routines"][0].get("staged").is_none(), "the disk snapshot no longer offers changes");
    assert!(rt.state.routines.armed_discard.is_none(), "reload must disarm the vanished target itself");
}

// RoutineDialog.tsx:218–249: validation does not replace the name editor.
#[test]
fn typing_a_routine_name_keeps_its_input_mounted_as_validation_comes_and_goes() {
    let mut rt = editor(vec!["Read {{missing}}".into()], json!([]));
    rt.frame(0.0);
    assert!(!present(&rt, "routine-save-refusal"));
    click(&mut rt, "routine-editor-name");
    let before = element(&rt, "routine-editor-name").path;
    let check = |rt: &Runtime<State>, words: &str, caret: usize| {
        let field = element(rt, "routine-editor-name");
        assert_eq!(field.path, before, "the name input retains its mounted identity across validation");
        assert!(field.focused);
        let name = &rt.state.routines.fields[0];
        assert_eq!((name.text.as_str(), name.focus), (words, caret));
    };
    rt.paste("ab");
    rt.frame(0.016);
    assert!(present(&rt, "routine-save-refusal"));
    check(&rt, "ab", 2);
    rt.key(Key::Left.into());
    rt.frame(0.016);
    rt.paste("!");
    rt.frame(0.016);
    check(&rt, "a!b", 2);
    // Delete all three characters with the actual input keyboard, making the
    // Name empty and removing its missing-input validation row.
    rt.key(Key::Backspace.into()); rt.frame(0.016);
    rt.key(Key::Backspace.into()); rt.frame(0.016);
    rt.key(Key::Delete.into()); rt.frame(0.016);
    assert!(!present(&rt, "routine-save-refusal"));
    check(&rt, "", 0);
}

// RoutineDialog.tsx:237–249 and 335–380 keep schedule fields for the same kind.
#[test]
fn a_schedule_draft_keeps_its_mid_field_caret_across_a_roster_refusal() {
    let mut s = fixture();
    let team = s.teammates.clone();
    edit(&mut s, json!({"name":"Daily fixture", "teammateId":"codec", "steps":["Read"], "schedule":{"kind":"daily", "at":"09:00"}}));
    s.reduced_motion.set(true);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 6000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let get = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some("Time of day") && e.focusable).expect("schedule field");
    let [x,y,w,h] = get(&rt).rect;
    rt.pointer_down(x+w/2.0,y+h/2.0);
    rt.pointer_up(x+w/2.0,y+h/2.0);
    rt.frame(0.016);
    let before = get(&rt).path;
    // Make the caret deterministic by going to the end, then one left.
    rt.key(Key::End.into()); rt.frame(0.016);
    rt.key(Key::Left.into()); rt.frame(0.016);
    let caret = rt.state.routines.fields[1].focus;
    assert!(caret > 0 && caret < 5);
    rt.update(|s, _| s.teammates.retain(|t| t.id != "codec"));
    rt.frame(0.016);
    assert!(present(&rt, "routine-save-refusal"));
    assert_eq!(get(&rt).path, before, "a roster read must not replace the schedule field");
    assert!(get(&rt).focused);
    assert_eq!(rt.state.routines.fields[1].focus, caret);
    rt.update(|s, _| s.teammates = team);
    rt.frame(0.016);
    assert!(!present(&rt, "routine-save-refusal"));
    assert_eq!(get(&rt).path, before);
    assert!(get(&rt).focused);
    assert_eq!(rt.state.routines.fields[1].focus, caret);
    rt.paste("5"); rt.frame(0.016);
    let mut expected = "09:00".to_owned(); expected.insert(caret, '5');
    assert_eq!(rt.state.routines.fields[1].text, expected);
    assert_eq!(rt.state.routines.fields[1].focus, caret+1);
}
