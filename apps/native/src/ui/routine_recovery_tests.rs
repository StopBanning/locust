//! Electron's `routine-recovery.test.tsx`, the cases Rust builds, with Electron's values and words, on
//! `routines_panel.rs`'s `recovery_card` drawn headless and `routines::schedule::summary` (`routineScheduleSummary`).
use super::*;
use rune::{Env, Runtime};
use serde_json::{Value, json};

fn routine() -> Value {
    let route = json!({"runtime": "codex", "model": "account-default", "mode": "ask"});
    json!({
        "routineId": "rt_one", "name": "Release", "teammateId": "tm_one", "route": route,
        "steps": ["Open PR", "Summarise", "Report"], "learnedFrom": [], "createdAt": "2026-09-01T00:00:00.000Z", "runs": 0,
        "schedule": {"kind": "every", "hours": 6},
        "execution": {"attemptId": "attempt_one", "status": "held", "step": 2, "of": 3, "workspaceId": "ws_test",
            "startedAt": "2026-09-04T00:00:00.000Z", "updatedAt": "2026-09-04T00:00:00.000Z",
            "steps": ["Open PR", "Summarise", "Report"], "route": route,
            "missionId": "mission_two", "runId": "run_two", "reason": "The dispatch outcome is uncertain.", "canContinue": false}
    })
}
fn with_execution(change: Value) -> Value {
    let mut r = routine();
    for (k, v) in change.as_object().unwrap() {
        r["execution"][k] = v.clone();
    }
    r
}

struct Harness {
    state: State,
    routine: Value,
}
fn view(h: &Harness, _: &mut Cx<Harness>) -> El {
    recovery_card(&h.state, &h.routine, col().w_full(), &Palette::new(true))
}
/// The card's words and its presses, before the review box is ticked or after.
fn draw(routine: Value, reviewed: bool) -> (String, Vec<String>) {
    let mut state = State::default();
    if reviewed {
        state.routines.reviewed = routine["execution"]["attemptId"].as_str().map(str::to_owned);
    }
    let mut rt = Runtime::new(Harness { state, routine }, view, (900.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    let words = all.iter().filter_map(|n| n.text.clone()).collect::<Vec<_>>().join("\n");
    let presses = all.iter().filter(|n| n.role == "button").filter_map(|n| n.label.clone().or_else(|| n.text.clone())).collect();
    (words, presses)
}

// case: RoutineRecovery.tsx:101–105,134–142 — saved steps start folded and decisions are visible but disabled before acknowledgment.
#[test]
fn review_acknowledgement_is_unchecked_and_both_decisions_wait_for_it_even_for_a_confirmed_step() {
    let confirmed = with_execution(json!({"canContinue": true}));
    let (said, _) = draw(confirmed.clone(), false);
    assert!(said.contains("I reviewed the saved conversation and external work"), "{said}");
    assert!(said.contains("Continue remaining steps") && said.contains("Abandon attempt and remove schedule"));
    let mut closed = recovery_shelf(confirmed.clone());
    let tree = closed.accessibility_tree();
    let box_ = tree.nodes.iter().find(|(_, node)| node.author_id() == Some("routine-reviewed-rt_one")).expect("the review's checkbox");
    assert_eq!(box_.1.toggled(), Some(rune::accesskit::Toggled::False), "it starts unticked");
    for key in ["routine-continue-rt_one", "routine-keep-schedule-rt_one", "routine-abandon-rt_one"] {
        let node = tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).expect(key);
        assert!(node.1.is_disabled(), "{key} must be disabled, not hidden");
        assert!(!closed.accessibility_action(key, rune::accesskit::Action::Click, None));
    }
    assert!(said.contains("Neither stops a runtime or undoes work"));
    assert!(said.contains("starts from step 1"));
    assert!(said.contains("Review saved steps and route") && !said.contains("codex"));
    let (x, y) = closed.find("routine-recovery-details-rt_one").unwrap();
    closed.pointer_down(x, y);
    closed.pointer_up(x, y);
    closed.frame(0.0);
    assert!(closed.elements().iter().any(|el| el.text.as_deref() == Some("codex · account-default · ask")), "the saved route is read after opening the fold");
    let (ticked, _) = draw(confirmed, true);
    assert!(ticked.contains("Continue remaining steps") && ticked.contains("Abandon attempt and remove schedule"));
}

/// In half: the card's words; Rust's card offers the saved conversation whenever there is one (Electron's case
/// passes no way to open it). `routineRunSummary`'s "last attempt abandoned" is not built.
#[test]
fn abandonment_stays_visible_after_acknowledgement_instead_of_reverting_to_never_ran() {
    let abandoned = with_execution(json!({"status": "abandoned", "reason": "Abandoned by you; schedule removed."}));
    let (said, presses) = draw(abandoned, false);
    assert!(said.contains("Attempt abandoned"), "{said}");
    assert!(said.contains("Step 2 of 3"));
    assert_eq!(presses, ["Open the saved conversation"]);
}

// case: says the reason once, and opens the saved conversation rather than printing its id
#[test]
fn says_the_reason_once_and_opens_the_saved_conversation_rather_than_printing_its_id() {
    let interrupted = with_execution(json!({"reason": "Review required: that run was interrupted. Nothing will be replayed."}));
    let (said, presses) = draw(interrupted, false);
    assert!(said.contains("That run was interrupted. Nothing will be replayed."), "{said}");
    assert!(!said.contains("Review required"));
    assert!(presses.iter().any(|p| p == "Open the saved conversation"));
    assert!(!said.contains("mission_two") && !said.contains("Saved mission:"));
}

// case: names when Keep runs it next -- six hours from the decision, not the attempt (0.402 beta retest)
#[test]
fn names_when_keep_runs_it_next_six_hours_from_the_decision_not_the_attempt() {
    let before = chrono::Local::now();
    let (said, _) = draw(routine(), false);
    let after = chrono::Local::now();
    let when = |t: chrono::DateTime<chrono::Local>| format!("its next run starts from step 1 at {}, not straight away", (t + chrono::Duration::hours(6)).format("%a %-I:%M %p"));
    assert!(said.contains(&when(before)) || said.contains(&when(after)), "{said}");
}

// case: says why Continue is off, and offers to keep the schedule (0.390 beta pass)
#[test]
fn says_why_continue_is_off_and_offers_to_keep_the_schedule() {
    let (said, _) = draw(routine(), false);
    assert!(said.contains("Continue waits for step 2 to be confirmed finished. It was not, so step 3 would build on work that may not be there."), "{said}");
    assert!(said.contains("its next run starts from step 1 at ") && said.contains(", not straight away"));
    // RoutineRecovery.tsx:137–141 keeps the button visible until it can become active.
    assert!(said.contains("Keep the schedule"));
    let window = recovery_shelf(routine());
    let tree = window.accessibility_tree();
    let keep = tree.nodes.iter().find(|(_, node)| node.author_id() == Some("routine-keep-schedule-rt_one")).expect("visible Keep");
    assert!(keep.1.is_disabled(), "a decision waits for the review box");
    assert!(draw(routine(), true).0.contains("Keep the schedule"));
    let last = with_execution(json!({"step": 3}));
    let (said, _) = draw(last.clone(), true);
    assert!(said.contains("This was the last step, so there is nothing left to continue."));
    assert!(!said.contains("Continue remaining steps"));
    assert!(said.contains("Keep the schedule"));
    let mut unscheduled = last;
    unscheduled.as_object_mut().unwrap().remove("schedule");
    assert!(draw(unscheduled, true).0.contains("Keep the routine"));
}

// case: says a refused start would be refused again, not that the step before it never finished (0.818)
#[test]
fn says_a_refused_start_would_be_refused_again_not_that_the_step_before_it_never_finished() {
    let too_long = "Step 2 is too long to send: 439 characters too long. Shorten it in Edit, then run the routine again. Nothing was started.";
    let refused = with_execution(json!({"step": 1, "reason": too_long, "settledAtDispatch": true}));
    let (said, _) = draw(refused, false);
    assert!(said.contains(too_long), "{said}");
    assert!(said.contains("Continue would be refused the same way, so it is off until that changes."));
    assert!(!said.contains("to be confirmed finished"));
}

/// The card itself (RoutineRecovery.tsx:22, 93: only a running attempt draws no review), then the native shelf's
/// schedule and Run protection.
// case: an unresolved dispatch has the same visible protection; no optimistic next-run promise
#[test]
fn an_unresolved_dispatch_promises_no_next_run() {
    let dispatching = with_execution(json!({"status": "dispatching"}));
    let (said, _) = draw(dispatching.clone(), false);
    assert!(said.contains("Waiting for your review"), "{said}");
    assert!(!said.contains("Running · step"), "{said}");
    let now = chrono::DateTime::parse_from_rfc3339("2026-09-08T00:00:00Z").unwrap().with_timezone(&chrono::Local);
    assert!(locust_core::routines::schedule::summary(&dispatching, now).unwrap().contains("held for review; no automatic retry"));
    let rt = recovery_shelf(dispatching);
    let all = rt.elements();
    let when = all.iter().find(|el| el.key.as_deref() == Some("routine-when-rt_one")).expect("the real shelf shows the schedule");
    let when = when.text.as_deref().unwrap();
    assert!(when.contains("held for review; no automatic retry"), "{when}");
    assert!(!when.contains("due now") && !when.contains("next run"), "{when}");
    let run = all.iter().find(|el| el.key.as_deref() == Some("routine-run-rt_one")).expect("the real shelf draws Run");
    assert!(run.opacity < 0.5, "Run is off for an unresolved dispatch");
    assert!(run.help.is_none(), "Run is held by the attempt, not by a missing teammate");
}

/// The full native Routines surface, rather than a fixture that calls recovery_card directly.
fn recovery_shelf(held: Value) -> Runtime<State> {
    let mut state = State::default();
    crate::scenes::team_scene(&mut state);
    state.teammates[0].id = "tm_one".to_owned();
    crate::pages::show(&mut state, crate::pages::Page::Routines);
    state.routines.file = json!({"schemaVersion": 1, "routines": [held]});
    let mut rt = Runtime::new(state, crate::view, (1000.0, 1800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn has_ancestor(elements: &[rune::ElementInfo], at: usize, ancestor: usize) -> bool {
    let mut parent = elements[at].parent;
    while let Some(index) = parent {
        if index == ancestor {
            return true;
        }
        parent = elements[index].parent;
    }
    false
}

// case: is a card of its own, never the row meta the Routines screen crushes into one clipped cell (2026-09-27)
#[test]
fn recovery_words_and_decisions_are_on_the_card_below_its_compact_metadata() {
    let mut rt = recovery_shelf(routine());
    let (x, y) = rt.find("routine-reviewed-rt_one").expect("the real shelf draws the review acknowledgement");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rt.state.routines.reviewed.as_deref(), Some("attempt_one"));

    let all = rt.elements();
    let keyed = |key: &str| all.iter().position(|el| !el.exiting && el.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"));
    let card = keyed("routine-rt_one");
    let meta = all[keyed("routine-chain-rt_one")].parent.expect("the compact summary lives in its own row");
    let regular_actions = keyed("routine-actions-rt_one");
    let heading = all.iter().position(|el| !el.exiting && el.text.as_deref().is_some_and(|t| t.starts_with("Waiting for your review · Step 2 of 3")))
        .expect("recovery heading");
    let reason = all.iter().position(|el| !el.exiting && el.text.as_deref() == Some("The dispatch outcome is uncertain."))
        .expect("recovery reason");
    let review = keyed("routine-reviewed-rt_one");
    let keep = keyed("routine-keep-schedule-rt_one");
    let abandon = keyed("routine-abandon-rt_one");
    let bottom = |at: usize| all[at].rect[1] + all[at].rect[3];
    for at in [heading, reason, review, keep, abandon] {
        let el = &all[at];
        assert!(has_ancestor(&all, at, card), "recovery stays in its own routine's card: {el:?}");
        assert!(!has_ancestor(&all, at, meta), "recovery must not be placed in the compact metadata row: {el:?}");
        assert!(!has_ancestor(&all, at, regular_actions), "recovery decisions are not the row's normal actions: {el:?}");
        assert!(el.rect[1] >= bottom(regular_actions) - 0.5, "recovery belongs below the normal row actions: {el:?}");
        assert!(el.visible[2] >= el.rect[2] - 0.5 && el.visible[3] >= el.rect[3] - 0.5, "recovery words and controls must not be clipped: {el:?}");
    }
    assert_eq!(all[keep].parent, all[abandon].parent, "the recovery decisions share their own action row");
}

// Job 259: actual rendered light ink, not a declaration of a colour.
// Each scene uses the real shelf/editor and the same headless renderer as
// the picture locks; the test finds the text's drawn box by its words.
struct RecoveryContrastScratch(std::path::PathBuf);
impl RecoveryContrastScratch {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("locust-routine-contrast-{}-{n}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for RecoveryContrastScratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn light_recovery(s: &mut State, asked: bool) {
    crate::scenes::team_scene(s);
    s.teammates[0].id = "tm_one".to_owned();
    crate::pages::show(s, crate::pages::Page::Routines);
    s.appearance = Some(false);
    s.routines.file = json!({"schemaVersion": 1, "routines": [with_execution(json!({"waitsForOk": asked}))]});
}
fn light_recovery_held(s: &mut State) { light_recovery(s, false); }
fn light_recovery_asked(s: &mut State) { light_recovery(s, true); }
fn light_routine_editor(s: &mut State) {
    super::editor_scene(s);
    s.appearance = Some(false);
}

#[inline(never)]
fn render_routine_contrast(
    scene: &str, script: Option<&serde_json::Value>,
) -> (rune::text::pixel_compare::Image, serde_json::Value) {
    const SCENES: &[(&str, fn(&mut State))] = &[
        ("held-recovery-contrast", light_recovery_held),
        ("asked-recovery-contrast", light_recovery_asked),
        ("routine-editor-contrast", light_routine_editor),
    ];
    let scratch = RecoveryContrastScratch::new();
    let out = scratch.0.join("screen.png");
    let tree_path = scratch.0.join("tree.json");
    let mut args = vec![
        "--scene".into(), scene.into(), "--snap".into(), out.to_string_lossy().into_owned(),
        "--tree".into(), tree_path.to_string_lossy().into_owned(), "--theme".into(), "light".into(),
        "--size".into(), "1240x860".into(), "--scale".into(), "1".into(),
        "--at".into(), if script.is_some() {"1.1".into()} else {"1".into()},
    ];
    if let Some(script) = script {
        let path = scratch.0.join("steps.json");
        std::fs::write(&path, serde_json::to_vec(script).unwrap()).unwrap();
        args.extend(["--script".into(), path.to_string_lossy().into_owned()]);
    }
    crate::picture_render(SCENES, args);
    let image = rune::text::pixel_compare::Image::read_png(&out).expect("actual drawn routine image");
    let tree = serde_json::from_slice(&std::fs::read(tree_path).unwrap()).unwrap();
    (image, tree)
}

fn drawn_contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |rgb: [u8; 3]| {
        let c = rgb.map(|v| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        });
        0.2126*c[0] + 0.7152*c[1] + 0.0722*c[2]
    };
    let (a,b)=(luminance(a),luminance(b));
    (a.max(b)+0.05)/(a.min(b)+0.05)
}

/// A peak of the requested hue must actually be drawn at readable contrast.
/// Other dark text, the tinted card, and the antialiased edges cannot pass
/// for amber text. The local background is read from the same image region.
fn assert_readable_pixel_ink(
    image: &rune::text::pixel_compare::Image, rect: [f64; 4],
    expected: [u8;3], label: &str,
) {
    let x0=rect[0].ceil().max(0.0) as usize;
    let y0=rect[1].ceil().max(0.0) as usize;
    let x1=(rect[0]+rect[2]).floor().min(image.width as f64) as usize;
    let y1=(rect[1]+rect[3]).floor().min(image.height as f64) as usize;
    assert!(x1>x0&&y1>y0,"{label}: drawn text is visible");
    let mut colors=std::collections::HashMap::<[u8;3],usize>::new();
    for y in y0..y1 { for x in x0..x1 {
        let at=(y*image.width as usize+x)*3;
        let pixel=[image.rgb[at],image.rgb[at+1],image.rgb[at+2]];
        *colors.entry(pixel).or_default()+=1;
    }}
    let bg=*colors.iter().max_by_key(|(_,n)|**n).expect("local painted plate").0;
    let readable:usize=colors.iter().filter(|(c,_)|
        c.iter().zip(expected).all(|(&a,b)|a.abs_diff(b)<=12)
            && drawn_contrast(**c,bg)>=4.5
    ).map(|(_,n)|*n).sum();
    assert!(readable>=2,"{label}: no readable pixels of {expected:?} against the actual {bg:?} plate (found {readable})");
}

fn recovery_heading_has_drawn_tones(scene: &str, lead: &str) {
    let (image, tree)=render_routine_contrast(scene,None);
    let heading=tree["elements"].as_array().unwrap().iter().find(|e|
        e["text"].as_str().is_some_and(|t|t.starts_with(lead)&&t.contains(" · Step ")))
        .expect("the actual recovery heading");
    let rect: [f64;4]=std::array::from_fn(|i|heading["rect"][i].as_f64().unwrap());
    let advance=f64::from(rune::text::advance(lead,type_::BODY));
    assert!(advance>30.0&&advance<rect[2]/2.0,"heading has separate lead and tail");
    // RoutineRecovery.tsx:66–69,91–94; shell.css:17787–17789,
    // 19019–19021; tokens.css:846/867. Check both actual parts of the line.
    assert_readable_pixel_ink(&image,[rect[0],rect[1],advance,rect[3]],[138,90,0],"recovery lead");
    assert_readable_pixel_ink(&image,[rect[0]+advance+5.0,rect[1],rect[2]-advance-5.0,rect[3]],[95,101,99],"recovery tail");
}

#[test]
fn held_recovery_head_has_readable_drawn_light_tones() {
    recovery_heading_has_drawn_tones("held-recovery-contrast","Waiting for your review");
}

#[test]
fn asked_recovery_head_has_readable_drawn_light_tones() {
    recovery_heading_has_drawn_tones("asked-recovery-contrast","Waiting for your OK");
}

#[test]
fn overlong_routine_step_warning_has_readable_drawn_light_ink() {
    // Real field press and paste, no save or run. RoutineDialog.tsx:535,
    // shell.css:17229–17234,19019–19021 gives the text-specific amber.
    let script=json!([{"t":0.25,"type":"tap","key":"routine-step-0"},
        {"t":0.6,"paste":"sample ".repeat(1200)}]);
    let (image,tree)=render_routine_contrast("routine-editor-contrast",Some(&script));
    let warning=tree["elements"].as_array().unwrap().iter().find(|e|e["key"]=="routine-step-too-long-0")
        .expect("the actual warning after a real paste");
    assert!(warning["text"].as_str().unwrap().contains("characters too long"));
    let rect: [f64;4]=std::array::from_fn(|i|warning["rect"][i].as_f64().unwrap());
    assert_readable_pixel_ink(&image,rect,[138,90,0],"routine too-long warning");
}
