//! Routines round 2 (19 Nov), drawn headless: a-routine-names-its-folder.test.tsx,
//! a-routine-says-what-it-may-do.test.tsx and the row and editor parts of
//! a-routine-waiting-for-your-ok-asks-plainly.test.tsx.
use super::*;
use rune::{Env, Runtime};

struct Folder(std::path::PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn folder(name: &str) -> Folder {
    let root = std::env::temp_dir().join(format!("locust-routine-folder-{}-{}", std::process::id(), name));
    let dir = root.join("sol-long-project");
    std::fs::create_dir_all(&dir).unwrap();
    Folder(root)
}
fn project(f: &Folder) -> std::path::PathBuf {
    f.0.join("sol-long-project").canonicalize().unwrap()
}

fn routine(workspace: Option<&std::path::Path>) -> Value {
    let mut r = json!({
        "routineId": "rt_1", "name": "Run the tests", "teammateId": "codec",
        "route": {"runtime": "codex", "model": "gpt-6.1-sol", "mode": "accept-edits"},
        "steps": ["npm test"], "learnedFrom": [], "createdAt": "2026-09-30T21:00:00.000Z", "runs": 0,
        "schedule": {"kind": "daily", "at": "09:00"}
    });
    if let Some(w) = workspace {
        r["workspaceId"] = json!(locust_core::people::workspace_id(w));
    }
    r
}

fn draw(mut s: State) -> Vec<rune::ElementInfo> {
    wait_for_folder_labels_test(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 6000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}
fn shown(all: &[rune::ElementInfo], key: &str) -> Option<String> {
    all.iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone())
}
fn screen(routines: Vec<Value>, teammate_folder: Option<&std::path::Path>) -> State {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.teammates[0].folder = teammate_folder.map(|p| p.to_string_lossy().into_owned());
    crate::pages::show(&mut s, crate::pages::Page::Routines);
    s.routines.file = json!({"schemaVersion": 1, "routines": routines});
    s
}

// ---- a routine names the folder it runs in ----------------------------------------------------------------------

#[test]
fn on_its_card_with_the_whole_path_on_hover() {
    let f = folder("card");
    let dir = project(&f);
    let all = draw(screen(vec![routine(Some(&dir))], Some(&dir)));
    assert_eq!(shown(&all, "routine-folder-rt_1").as_deref(), Some(" · in sol-long-project"));
    // The hover is the whole path: the same pair the card draws, read where it is made.
    let known = vec![dir.clone()];
    assert_eq!(
        locust_core::routines::routine_folder(&routine(Some(&dir)), &known),
        Some(("sol-long-project".to_owned(), dir.to_string_lossy().into_owned()))
    );
}

#[test]
fn job258_routine_labels_hold_the_last_answer_until_the_new_folder_list_lands() {
    let first = folder("worker-old");
    let next = folder("worker-new");
    let (a, b) = (project(&first), project(&next));
    let s = screen(vec![routine(Some(&a))], Some(&a));
    let mut rt = Box::new(Runtime::new(s, crate::view, (1200.0, 1200.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.find("routine-folder-rt_1").is_none() {
        rt.update_if(|s,_| poll(s));
        rt.frame(0.0);
        assert!(std::time::Instant::now() < deadline, "initial folder names did not land");
        std::thread::yield_now();
    }
    let old = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref()==Some("routine-folder-rt_1")).unwrap();
    assert_eq!(old.help.as_deref(), a.to_str());
    rt.update(|s,_| s.teammates[0].folder = Some(b.to_string_lossy().into_owned()));
    rt.frame(0.0);
    assert!(rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref()==Some("routine-folder-rt_1") && e.help.as_deref()==a.to_str()),
        "the last answered name stays while a new list has not yet been polled");
    rt.update(|s,_| {
        s.routines.file = json!({"schemaVersion":1,"routines":[routine(Some(&b))]});
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,_| poll(s));
        rt.frame(0.0);
        if rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref()==Some("routine-folder-rt_1") && e.help.as_deref()==b.to_str()) { break; }
        assert!(std::time::Instant::now() < deadline, "new exact folder list did not land");
        std::thread::yield_now();
    }
}

#[test]
fn and_says_nothing_it_does_not_know() {
    let f = folder("unknown");
    let dir = project(&f);
    // A folder Locust does not know, and a routine that names none.
    let all = draw(screen(vec![routine(Some(&dir))], None));
    assert!(shown(&all, "routine-folder-rt_1").is_none());
    assert!(!all.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(" · in "))));
    assert_eq!(locust_core::routines::routine_folder(&routine(None), &[dir]), None);
}

#[test]
fn and_in_its_editor_beside_when_it_runs() {
    let f = folder("editor");
    let dir = project(&f);
    let mut s = screen(vec![], Some(&dir));
    edit(&mut s, routine(Some(&dir)));
    let all = draw(s);
    assert_eq!(shown(&all, "routine-schedule-folder").as_deref(), Some(" On a schedule it runs in sol-long-project."));
    assert!(all.iter().any(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Only while Locust is open, and only when Codec is free."))));
}

// ---- a routine says what it may do ------------------------------------------------------------------------------

fn file_routine(mode: &str) -> State {
    let mut s = screen(vec![], None);
    let mut r = routine(None);
    r["name"] = json!("Inbox receipt");
    r["steps"] = json!(["Write a receipt for the file."]);
    r["schedule"] = json!({"kind": "files", "folder": "inbox"});
    r["route"]["mode"] = json!(mode);
    edit(&mut s, r);
    s
}
fn chosen(all: &[rune::ElementInfo], key: &str) -> bool {
    all.iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label.clone()).is_some_and(|l| l.ends_with(", chosen"))
}
fn any_text(all: &[rune::ElementInfo], words: &str) -> bool {
    all.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

#[test]
fn in_edit_change_files_is_chosen_and_the_file_trigger_says_what_lands_in_the_folder() {
    let all = draw(file_routine("accept-edits"));
    assert!(any_text(&all, "What a run may do"));
    assert!(chosen(&all, "routine-may-change") && !chosen(&all, "routine-may-read"));
    assert!(any_text(&all, "What a run changes lands in the folder straight away"));
    assert!(any_text(&all, "It may change files, and what it changes lands in the folder straight away."));
    assert!(!any_text(&all, "changes nothing, as every routine runs in Ask"));
    assert_eq!(shown(&all, "routine-runs-it").as_deref(), Some("Codec runs it on Codex / GPT-6.1 Sol, in Edit. Each run uses the model Codec last worked on, and always Edit."));
}

#[test]
fn in_ask_only_read_is_chosen_and_the_trigger_says_it_changes_nothing() {
    let all = draw(file_routine("ask"));
    assert!(chosen(&all, "routine-may-read") && !chosen(&all, "routine-may-change"));
    assert!(any_text(&all, "It reads the file and changes nothing."));
    assert!(any_text(&all, "nothing in the folder changes"));
    assert!(!any_text(&all, "It may change files"));
    // A run that only reads is not asked where it changes things.
    assert!(shown(&all, "routine-in-copy-true").is_none());
}

#[test]
fn the_choice_is_saved_as_the_mode_only_when_it_moved() {
    // Moved, it is written as the mode; left where it was, the saved mode stays exactly as it is.
    assert_eq!(mode_to_save(Some(false), Some(true)), Some("accept-edits"));
    assert_eq!(mode_to_save(Some(true), Some(false)), Some("ask"));
    assert_eq!(mode_to_save(Some(true), Some(true)), None);
    assert_eq!(mode_to_save(Some(false), Some(false)), None);
    assert_eq!(mode_to_save(None, None), None);
    let mut s = file_routine("ask");
    s.routines.reads_only = Some(false);
    assert_eq!(shown_mode(&s), Some("Edit"));
    let all = draw(s);
    assert_eq!(shown(&all, "routine-runs-it").as_deref(), Some("Codec runs it on Codex / GPT-6.1 Sol, in Edit. Each run uses the model Codec last worked on, and always Edit."));
    assert!(any_text(&all, "It may change files, and what it changes lands in the folder straight away."));
    // A routine not saved yet has no mode, and the choice is not offered or said.
    let mut fresh = screen(vec![], None);
    edit(&mut fresh, json!({"name": "", "steps": [""], "teammateId": "codec"}));
    assert_eq!(fresh.routines.reads_only, None);
    let all = draw(fresh);
    assert!(!any_text(&all, "What a run may do"));
}

// ---- a routine waiting for your OK ------------------------------------------------------------------------------

fn waiting() -> Value {
    json!({
        "routineId": "rt_ship", "name": "Ship the fix", "teammateId": "codec",
        "route": {"runtime": "codex", "model": "gpt-6.1-sol", "mode": "ask"},
        "steps": ["Fix the failing test.", "Push the branch and open a pull request."], "learnedFrom": [],
        "createdAt": "2026-10-28T00:00:00.000Z", "runs": 3, "handOffs": [{}, {"askFirst": true}],
        "execution": {"attemptId": "attempt_one", "status": "held", "step": 1, "of": 2,
            "startedAt": "2026-10-28T09:00:00.000Z", "updatedAt": "2026-10-28T09:05:00.000Z",
            "steps": ["Fix the failing test.", "Push the branch and open a pull request."],
            "route": {"runtime": "codex", "model": "gpt-6.1-sol", "mode": "ask"}, "missionId": "mission_one",
            "reason": "Step 2 waits for your OK. Read what step 1 did, then go ahead or stop here.",
            "canContinue": true, "settledAtDispatch": true, "waitsForOk": true}
    })
}

#[test]
fn says_waiting_for_your_ok_on_the_routine_row() {
    assert_eq!(locust_core::routines::run_summary(&waiting()), "2 steps · waiting for your OK · 3 completed runs");
    let mut daily = waiting();
    daily["schedule"] = json!({"kind": "daily", "at": "09:00"});
    let all = draw(screen(vec![daily], None));
    assert!(shown(&all, "routine-chain-rt_ship").is_some_and(|t| t.ends_with(" · 2 steps · waiting for your OK · 3 completed runs")));
    assert_eq!(shown(&all, "routine-when-rt_ship").as_deref(), Some("daily at 9:00 AM · waiting for your OK"));
}

#[test]
fn asks_with_the_next_step_in_its_own_words_and_two_answers_ready_to_press() {
    let mut rt = Runtime::new(screen(vec![waiting()], None), crate::view, (1200.0, 6000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    assert!(any_text(&all, "Waiting for your OK · Step 2 of 2"));
    assert!(any_text(&all, "Step 2: Push the branch and open a pull request."));
    // RoutineRecovery.tsx:78–83: both are labelled button controls. The
    // shared primary/ghost helper draws the label as a real child of the
    // keyed hit target (instead of making its text the hit target).
    for (key, words) in [("routine-go-ahead-rt_ship", "Go ahead with step 2"), ("routine-stop-rt_ship", "Stop here")] {
        let button = all.iter().find(|e| e.key.as_deref() == Some(key)).expect(key);
        assert_eq!(button.role, "button");
        assert_eq!(button.label.as_deref(), Some(words));
        assert!(button.focusable);
        assert!(all.iter().any(|e| e.path.starts_with(&format!("{}/", button.path)) && e.text.as_deref() == Some(words)));
        let fact = rt.layout_audit().into_iter().find(|p| p.path == button.path).expect("the actual target");
        assert!(fact.pressable && fact.centre_hits, "{key} accepts the press");
    }
    assert!(!any_text(&all, "I reviewed"));
    assert!(!any_text(&all, "Waiting for your review"));
    assert!(any_text(&all, "the routine runs again from step 1 when you press Run"));
}

#[test]
fn a_held_routine_that_did_not_ask_is_still_the_recovery_card() {
    let mut held = waiting();
    held["execution"].as_object_mut().unwrap().remove("waitsForOk");
    let all = draw(screen(vec![held.clone()], None));
    assert!(any_text(&all, "Waiting for your review"));
    assert!(any_text(&all, "I reviewed"));
    assert_eq!(locust_core::routines::run_summary(&held), "2 steps · waiting for review · 3 completed runs");
}

#[test]
fn the_other_run_summaries_read_as_electrons() {
    let mut r = routine(None);
    assert_eq!(locust_core::routines::run_summary(&r), "1 step · not run yet");
    r["runs"] = json!(1);
    assert_eq!(locust_core::routines::run_summary(&r), "1 step · run 1 time");
    r["runs"] = json!(4);
    assert_eq!(locust_core::routines::run_summary(&r), "1 step · run 4 times");
    r["execution"] = json!({"status": "running"});
    assert_eq!(locust_core::routines::run_summary(&r), "1 step · in progress · 4 completed runs");
    r["execution"] = json!({"status": "abandoned"});
    assert_eq!(locust_core::routines::run_summary(&r), "1 step · last attempt abandoned · 4 completed runs");
}

#[test]
fn is_set_per_step_from_step_2_on_in_the_routine_editor_for_one_teammate_too() {
    let mut s = screen(vec![], None);
    s.teammates.truncate(1);
    edit(&mut s, waiting());
    let all = draw(s);
    assert!(!all.iter().any(|e| e.key.as_deref() == Some("routine-step-ok-0")), "step 1 has nothing to wait after");
    assert!(all.iter().any(|e| e.key.as_deref() == Some("routine-step-ok-1") && e.label.as_deref() == Some("Wait for my OK first") && e.role == "checkbox"));
    // And it is kept for one teammate: the store keeps askFirst from step 2 on, with no hand-off to anyone.
    assert_eq!(
        locust_core::routines::progress::kept_hand_offs(&json!([{"askFirst": true}, {"askFirst": true}]), "codec"),
        Some(json!([{}, {"askFirst": true}]))
    );
}

// ---- routines round 3: routine-recovery.test.tsx's screen cases, and when Run can be pressed ---------------------

fn held() -> Value {
    let route = json!({"runtime": "codex", "model": "account-default", "mode": "ask"});
    json!({
        "routineId": "rt_one", "name": "Release", "teammateId": "codec", "route": route,
        "steps": ["Open PR", "Summarise", "Report"], "learnedFrom": [], "createdAt": "2026-09-01T00:00:00.000Z", "runs": 0,
        "schedule": {"kind": "every", "hours": 6},
        "execution": {"attemptId": "attempt_one", "status": "held", "step": 2, "of": 3, "workspaceId": "ws_test",
            "startedAt": "2026-09-04T00:00:00.000Z", "updatedAt": "2026-09-04T00:00:00.000Z",
            "steps": ["Open PR", "Summarise", "Report"], "route": route,
            "missionId": "mission_two", "runId": "run_two", "reason": "The dispatch outcome is uncertain.", "canContinue": false}
    })
}

#[test]
fn the_routines_screen_draws_a_held_attempt_from_its_saved_record_with_run_off() {
    // Read back from the file as written: nothing but the saved record, no notice from a run.
    let saved: Value = serde_json::from_str(&held().to_string()).unwrap();
    let s = screen(vec![saved.clone()], None);
    assert!(s.routines.notices.is_empty());
    let all = draw(s);
    assert!(any_text(&all, "Waiting for your review · Step 2 of 3 · Attempt started"));
    assert!(shown(&all, "routine-when-rt_one").is_some_and(|t| t.ends_with("no automatic retry")));
    assert!(!any_text(&all, "not run yet") && !any_text(&all, "due now"));
    // Run is off while the attempt waits: drawn faded, and pressing it starts nothing.
    let screen_state = screen(vec![saved.clone()], None);
    assert_eq!(run_refusal(&screen_state, &saved), Some(None));
    let run = all.iter().find(|e| e.key.as_deref() == Some("routine-run-rt_one")).expect("Run is drawn");
    assert!(run.opacity < 0.5, "Run is drawn off while the attempt waits");
}

// Electron: apps/desktop/src/renderer/src/routine-recovery.test.tsx:23–40.
// case: both routine surfaces render a held attempt from persisted data, with no notification event
#[test]
fn both_mounted_routine_surfaces_restore_the_held_attempt_without_a_notice() {
    let f = folder("held-on-both");
    let store = crate::store::Store::new(f.0.join("native"), f.0.join("electron")).unwrap();
    let saved = held();
    store.save_json("routines.json", &json!({"schemaVersion": 1, "routines": [saved]})).unwrap();
    for (surface, team) in [("Team", true), ("Routines", false)] {
        let mut s = State::default();
        crate::scenes::people_scene(&mut s);
        s.people_panel.roster_now = Some("2026-11-25T12:00:00Z".parse().unwrap());
        store.save_json("teammates.json", &s.people_panel.team).unwrap();
        s.data = Some(store.clone());
        // The real page entries read the file. Seed no in-memory routine or notification.
        if team { crate::people_panel::open(&mut s); crate::people_panel::wait_for_profile_test(&mut s); } else { super::open(&mut s); }
        assert!(s.routines.notices.is_empty());
        let elements = draw(s);
        let cards = elements.iter().filter(|e| e.key.as_deref() == Some("routine-recovery-rt_one")).collect::<Vec<_>>();
        assert!(!cards.is_empty(), "{surface}: persisted hold has its own card");
        assert_eq!(cards.len(), 1, "{surface}: the held attempt appears exactly once");
        let card_prefix = format!("{}/", cards[0].path);
        let beneath = |e: &&rune::ElementInfo| e.path.starts_with(&card_prefix);
        assert!(elements.iter().filter(beneath).any(|e| e.text.as_deref()
            .is_some_and(|t| t.starts_with("Waiting for your review · Step 2 of 3 · Attempt started "))), "{surface}: saved step and start");
        assert!(elements.iter().filter(beneath).any(|e| e.text.as_deref() == Some("The dispatch outcome is uncertain.")),
            "{surface}: the review says its saved reason");
        assert!(elements.iter().filter(beneath).any(|e| e.role == "button"
            && e.label.as_deref() == Some("Open the saved conversation") && e.help.as_deref() == Some("mission_two")),
            "{surface}: the recovery link addresses the saved mission");
        let when = if team { "team-routine-when-rt_one" } else { "routine-when-rt_one" };
        assert!(shown(&elements, when).is_some_and(|t| t.ends_with("no automatic retry")), "{surface}: no automatic retry");
        assert!(!any_text(&elements, "not run yet") && !any_text(&elements, "due now"), "{surface}: not idle or due");
        let run = if team { "team-routine-run-rt_one" } else { "routine-run-rt_one" };
        let run = elements.iter().find(|e| e.key.as_deref() == Some(run)).expect("Run is drawn");
        assert_eq!((run.role, run.label.as_deref()), ("button", Some("Run")));
        assert!(!run.focusable && run.opacity < 0.5, "{surface}: Run is disabled for the saved attempt");
        if team {
            let owner = elements.iter().find(|e| e.key.as_deref() == Some("team-card-codec")).unwrap();
            assert!(cards[0].path.starts_with(&format!("{}/", owner.path)), "Team: only the owning teammate gets the attempt");
        }
    }
}

#[test]
fn run_is_off_while_changes_wait_or_the_teammate_is_gone_and_says_why() {
    let s = screen(vec![], None);
    let mut staged = routine(None);
    staged["staged"] = json!({"files": ["a.md"]});
    assert_eq!(run_refusal(&s, &staged), Some(Some("Its last run's changes are waiting: Keep or Discard them first.")));
    let mut orphan = routine(None);
    orphan["teammateId"] = json!("tm_gone");
    assert_eq!(run_refusal(&s, &orphan), Some(Some("The teammate this was taught to is gone, so it has no route to run on.")));
    let mut abandoned = held();
    abandoned["execution"]["status"] = json!("abandoned");
    assert_eq!(run_refusal(&s, &abandoned), None, "an abandoned attempt leaves Run free");
    assert_eq!(run_refusal(&s, &routine(None)), None);
}

#[test]
fn the_held_attempt_is_a_card_of_its_own_never_the_rows_meta_line() {
    let all = draw(screen(vec![held()], None));
    let chain = shown(&all, "routine-chain-rt_one").unwrap();
    assert!(!chain.contains("Waiting for your review") && !chain.contains("I reviewed"), "{chain}");
    // Its own lines: the heading, the reason and the review box each wrap at the card's width.
    let heading = all.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Waiting for your review"))).unwrap();
    let card = all.iter().find(|e| e.key.as_deref() == Some("routine-rt_one")).unwrap();
    assert!(heading.rect[2] > card.rect[2] * 0.5, "the heading has the card's width, not a clipped cell");
}

// ---- a-routine-keeps-what-you-keep.test.tsx ---------------------------------------------------------------------

fn keeps(mode: &str, in_copy: bool) -> State {
    let mut s = file_routine(mode);
    s.routines.entry["inCopy"] = json!(in_copy);
    s
}

#[test]
fn offers_the_copy_only_to_a_routine_that_may_change_files() {
    assert!(any_text(&draw(keeps("accept-edits", false)), "Where it works"));
    let ask = draw(keeps("ask", false));
    assert!(!any_text(&ask, "Where it works"));
    assert!(shown(&ask, "routine-in-copy-true").is_none());
    // Nor is it asked what happens when its steps are done: a run that only reads has nothing to fix.
    assert!(!any_text(&ask, "When its steps are done"));
    assert!(any_text(&draw(keeps("accept-edits", false)), "When its steps are done"));
}

#[test]
fn in_a_copy_every_sentence_says_nothing_lands_until_you_keep_it() {
    let all = draw(keeps("accept-edits", true));
    assert!(chosen(&all, "routine-in-copy-true") && !chosen(&all, "routine-in-copy-false"));
    assert!(any_text(&all, "It changes files in a copy of the folder. When a run finishes, its changes wait under Routines"));
    assert!(any_text(&all, "It may change files in its copy; nothing lands in the folder until you keep it."));
    assert!(!any_text(&all, "lands in the folder straight away"));
}

#[test]
fn in_the_folder_it_says_the_change_lands_straight_away() {
    let all = draw(keeps("accept-edits", false));
    assert!(chosen(&all, "routine-in-copy-false"));
    assert!(any_text(&all, "lands in the folder straight away"));
}

#[test]
fn with_no_check_command_says_where_to_set_one_and_cannot_be_chosen() {
    let s = keeps("accept-edits", false);
    assert_eq!(s.routines.check_command, None);
    let all = draw(s);
    assert!(any_text(&all, "This folder has no check command yet. Set one in Settings > Project folder"));
    let goal = all.iter().find(|e| e.key.as_deref() == Some("routine-goal")).unwrap();
    assert_eq!(goal.opacity, 0.5, "drawn off, at `.lc-button:disabled`'s strength");
    // Electron lights a choice only `:not(:disabled)`; the control is the one beside it that can be made.
    let lit = |check: Option<&str>| {
        let mut s = keeps("accept-edits", false);
        s.routines.check_command = check.map(str::to_owned);
        let mut rt = Runtime::new(s, crate::view, (1200.0, 6000.0), Env::new(true, 1.0));
        rt.frame(0.016);
        let (x, y) = rt.find("routine-goal").expect("drawn");
        rt.pointer_move(x, y);
        for _ in 0..20 { rt.frame(0.05); }
        rt.elements().iter().find(|e| e.key.as_deref() == Some("routine-goal")).unwrap().hover
    };
    assert_eq!((lit(None), lit(Some("npm test"))), (0.0, 1.0));
    // Pressing it chooses nothing; the control: with a check command the same press chooses three fixes.
    let press = |s: State| {
        let mut rt = Runtime::new(s, crate::view, (1200.0, 6000.0), Env::new(true, 1.0));
        rt.frame(0.016);
        let (x, y) = rt.find("routine-goal").expect("drawn");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.032);
        rt.state.routines.entry["untilCheck"]["tries"].as_u64()
    };
    assert_eq!(press(keeps("accept-edits", false)), None);
    let mut with_check = keeps("accept-edits", false);
    with_check.routines.check_command = Some("npm test".into());
    assert_eq!(press(with_check), Some(3));
}

#[test]
fn chosen_it_names_the_command_the_fixes_it_may_make_and_that_each_is_one_more_turn() {
    let mut s = keeps("accept-edits", false);
    s.routines.check_command = Some("npm test".into());
    s.routines.entry["untilCheck"] = json!({"tries": 3});
    let all = draw(s);
    assert!(chosen(&all, "routine-goal"));
    assert_eq!(
        shown(&all, "routine-goal-note").as_deref(),
        Some("When its steps are done it runs `npm test`. While that fails, it is asked to fix what it says, up to 3 times; then it stops and says what still fails. Each fix is one more turn.")
    );
    let mut one = keeps("accept-edits", false);
    one.routines.check_command = Some("npm test".into());
    one.routines.entry["untilCheck"] = json!({"tries": 1});
    assert!(shown(&draw(one), "routine-goal-note").is_some_and(|t| t.contains("up to 1 time;")));
}

#[test]
fn names_what_changed_says_nothing_has_reached_the_folder_and_offers_keep_discard_and_the_copy() {
    let mut r = routine(None);
    r["routineId"] = json!("rt_inbox");
    r["inCopy"] = json!(true);
    r["staged"] = json!({"attemptId": "a1", "finishedAt": "2026-10-01T10:00:00.000Z", "folder": "/work",
        "changed": ["receipts/a.md", "receipts/b.md", "notes.md", "x.md", "y.md"], "deleted": ["old.md"]});
    let all = draw(screen(vec![r.clone()], None));
    assert!(any_text(&all, "its last run changed 6 files in its copy"));
    assert!(any_text(&all, "receipts/a.md, receipts/b.md, notes.md, x.md and 2 more"));
    assert!(any_text(&all, "Nothing has reached the folder."));
    for key in ["routine-keep-rt_inbox", "routine-discard-rt_inbox", "routine-open-copy-rt_inbox"] {
        assert!(all.iter().any(|e| e.key.as_deref() == Some(key)), "{key}");
    }
}

// apps/desktop/src/renderer/src/a-routine-keeps-what-you-keep.test.tsx:109
// case: draws nothing when nothing waits
#[test]
fn a_copy_routine_with_no_waiting_changes_draws_no_changes_card() {
    // RoutineChanges.tsx:24–31 exits before mounting the group; shell.css:17719–17735
    // would otherwise draw the card with --lc-bg-raised and --lc-border-button.
    let mut r = routine(None);
    r["routineId"] = json!("rt_inbox");
    r["inCopy"] = json!(true);
    let quiet = draw(screen(vec![r], None));
    assert!(any_text(&quiet, "Run the tests"), "the routine itself was drawn");
    for key in ["routine-changes-rt_inbox", "routine-keep-rt_inbox", "routine-discard-rt_inbox", "routine-open-copy-rt_inbox"] {
        assert!(!quiet.iter().any(|e| e.key.as_deref() == Some(key)), "not waiting: {key}");
    }
}

// ---- a-routine-previews-its-inputs-and-file.test.tsx ------------------------------------------------------------

fn notes() -> Value {
    json!({"routineId": "rt_one", "name": "Notes", "teammateId": "codec", "route": {"runtime": "opencode", "model": "free", "mode": "ask"},
        "steps": ["Read {{topic}} in {{folder}}"], "learnedFrom": [], "createdAt": "2026-10-03T00:00:00Z", "runs": 0,
        "inputs": [{"key": "topic", "label": "Topic", "kind": "text", "required": true, "default": "Daily notes"},
            {"key": "folder", "label": "Folder", "kind": "folder", "required": true},
            {"key": "tone", "label": "Tone", "kind": "choice", "required": false, "choices": ["Brief", "Detailed"], "default": "Brief"},
            {"key": "note", "label": "Note", "kind": "long-text", "required": false, "default": "two\nlines"}]})
}
fn labelled(all: &[rune::ElementInfo], label: &str) -> bool {
    all.iter().any(|e| e.label.as_deref() == Some(label))
}

#[test]
fn fills_defaults_draws_each_kind_and_a_folder_has_a_picker_with_no_typed_path_field() {
    let mut s = screen(vec![notes()], None);
    start_run(&mut s, "rt_one");
    let dlg = s.routines.run_dialog.as_ref().expect("Run asks for the values first");
    assert_eq!(dlg.values.iter().map(|v| v.text.clone()).collect::<Vec<_>>(), ["Daily notes", "", "Brief", "two\nlines"]);
    let all = draw(s);
    assert!(any_text(&all, "Run Notes"));
    assert!(labelled(&all, "Value for Topic") && labelled(&all, "Value for Note"));
    // RoutineInputs.tsx:62 and Select.tsx:188–193,329–352: the chosen default is the
    // closed combobox's visible value, not a highlighted button in a row of choices.
    assert!(all.iter().any(|e| e.key.as_deref() == Some("routine-run-select-2")
        && e.role == "combobox" && e.label.as_deref() == Some("Value for Tone") && e.expanded == Some(false)));
    assert!(any_text(&all, "Brief"), "Brief is the closed picker's value");
    assert!(!all.iter().any(|e| e.key.as_deref() == Some("routine-run-choice-2-0")), "options are absent until opened");
    assert!(all.iter().any(|e| e.text.as_deref() == Some("Choose Folder")));
    assert!(!labelled(&all, "Value for Folder"), "a folder is chosen with the picker, never typed");
    assert!(any_text(&all, "No folder chosen"));
    let run = all.iter().find(|e| e.key.as_deref() == Some("routine-run-submit")).unwrap();
    // RoutineInputs.tsx:69–72; shell.css:11337–11341 draws the actual disabled primary button.
    assert_eq!(run.label.as_deref(), Some("Run routine"));
    assert!(any_text(&all, "Run routine"));
    assert!((run.opacity - 0.38).abs() < 0.01 && !run.focusable, "Run routine waits for the folder");
    assert!(shown(&all, "routine-run-unsettled").is_some(), "and says what is missing");
}

#[test]
fn the_routine_editor_shows_declarations_and_refuses_a_step_with_an_undeclared_input() {
    let mut s = screen(vec![], None);
    let mut r = notes();
    r["steps"] = json!(["Read {{missing}}"]);
    edit(&mut s, r);
    assert!(save_refusal(&s).is_some_and(|why| why.contains("not declared as an input")));
    let all = draw(s);
    assert!(labelled(&all, "Input 1 key"));
    assert!(any_text(&all, "not declared as an input"));
    assert!(any_text(&all, "Add input"));
    assert!(all.iter().any(|e| e.key.as_deref() == Some("routine-save")));
    // Save waits: pressed, it does nothing (with no data folder here, a save that ran would say so).
    let mut s = screen(vec![], None);
    let mut r = notes();
    r["steps"] = json!(["Read {{missing}}"]);
    edit(&mut s, r);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 6000.0), Env::new(true, 1.0));
    rt.frame(0.016);
    let (x, y) = rt.find("routine-save").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.032);
    assert!(rt.state.routines.error.is_empty() && !rt.state.routines.fields.is_empty(), "nothing was saved or tried");
}

fn import_state(from_template: bool) -> State {
    let mut s = screen(vec![], None);
    let inputs = locust_core::routine_inputs::parse_inputs_array(&notes()["inputs"]).unwrap();
    s.routines.import_preview = Some(ImportPreviewState {
        preview: locust_core::routine_io::RoutineImportPreview {
            token: "token".into(), name: "Notes".into(), steps: vec!["Read {{topic}} in {{folder}}".into()], inputs,
            hand_off_roles: vec![Some("Finance Bro".into())], hand_off_checks: vec![false], hand_off_asks: None,
            changes_files: false, hand_off_on_another_agent: None, runtime: Some("opencode".into()),
            connectors: vec![
                locust_core::routine_io::ConnectorPresence { name: "available".into(), present: true },
                locust_core::routine_io::ConnectorPresence { name: "needed".into(), present: false },
            ],
        },
        teammate_id: String::new(),
        error: String::new(),
        from_template,
    });
    s
}

#[test]
fn the_import_preview_names_steps_inputs_choices_source_roles_and_present_or_missing_connectors() {
    let all = draw(import_state(false));
    for saying in ["Read {{topic}} in {{folder}}", "Daily notes", "Brief, Detailed", "Source role: Finance Bro", "available · present", "needed · missing", "Give it to", "with no schedule, and runs nothing", "Made for OpenCode."] {
        assert!(any_text(&all, saying), "{saying}");
    }
    assert!(labelled(&all, "Give routine to"));
    let import = all.iter().find(|e| e.key.as_deref() == Some("routine-import-confirm")).unwrap();
    // RoutineFileDialog.tsx:29–31 disables the primary until an owner is chosen.
    assert!((import.opacity - 0.38).abs() < 0.01 && !import.focusable, "Import waits for an owner");
    // Chosen, it can be pressed.
    let mut s = import_state(false);
    s.routines.import_preview.as_mut().unwrap().teammate_id = "codec".into();
    let all = draw(s);
    // RoutineFileDialog.tsx:26: the selected runner is drawn inside the closed combobox.
    let (index, select) = all.iter().enumerate().find(|(_, e)| e.key.as_deref() == Some("routine-import-owner")).unwrap();
    assert_eq!(select.role, "combobox");
    assert_eq!(select.label.as_deref(), Some("Give routine to"));
    assert!(all.iter().any(|e| e.parent == Some(index) && e.text.as_deref() == Some("Codec")),
        "the chosen owner is displayed inside this dialog’s Select");
    assert!(all.iter().find(|e| e.key.as_deref() == Some("routine-import-confirm")).unwrap().opacity > 0.9);
    // A starter is added, not imported, with its own words.
    let starter = draw(import_state(true));
    assert!(any_text(&starter, "Add routine") && any_text(&starter, "runs nothing until you press Run."));
}

#[test]
fn export_paths_are_shown_with_a_conversion_offer_and_the_routines_screen_has_file_actions() {
    let mut s = screen(vec![notes()], None);
    s.routines.export_dialog = Some(ExportDialogState { routine: notes(), paths: vec!["Step 1: C:\\private\\folder".into()] });
    let all = draw(s);
    assert!(any_text(&all, "C:\\private\\folder"));
    assert!(any_text(&all, "Make paths inputs") && any_text(&all, "Keep paths"));
    assert!(any_text(&all, "Import routine"));
    assert!(labelled(&all, "Export Notes"));
}

#[test]
fn a_scheduled_routine_in_approve_each_says_on_its_card_that_it_waits_for_you() {
    let mut r = routine(None);
    r["route"]["mode"] = json!("approve-each");
    let all = draw(screen(vec![r.clone()], None));
    assert_eq!(shown(&all, "routine-waits-rt_1").as_deref(), locust_core::routines::waits_for_you(&r));
    r["route"]["mode"] = json!("accept-edits");
    assert!(shown(&draw(screen(vec![r], None)), "routine-waits-rt_1").is_none());
}

// RoutineDialog.tsx:282–294 and shell.css:3608–3644: the selected choice
// is raised on its own opaque track, in Standard AND Liquid.
#[test]
fn the_editors_choices_use_the_same_segmented_track_in_both_looks() {
    use locust_core::workspace_settings::LookChoice;
    for dark in [true, false] {
        for liquid in [true, false] {
            let mut s = file_routine("ask");
            s.appearance = Some(dark);
            s.mac_glass = true;
            s.settings_panel.liquid_offered = true;
            s.settings_panel.look = if liquid { LookChoice::Liquid } else { LookChoice::Standard };
            let all = draw(s);
            let get = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
            let l = crate::look::controls::Look::new(dark);
            let track = get("routine-may-track");
            let picked = get("routine-may-read");
            let other = get("routine-may-change");
            assert_eq!(track.fill, l.c("segment-track"));
            assert_eq!(track.radius, 9.0);
            assert_eq!(picked.fill, l.c("segment-thumb"));
            assert_eq!(other.fill, Color::TRANSPARENT);
            assert_eq!(picked.rect[3], 24.0);
            assert_eq!(other.rect[3], 24.0);
            assert_eq!(picked.role, "radio");
            assert!(picked.focusable && other.focusable);
            assert!((other.rect[0] - picked.rect[0] - picked.rect[2] - 2.0).abs() < 0.1);
        }
    }
}

// The actual editor, not a detached style specimen: Shell.css:10821–10844,
// 17201–17271, 3608–3644. The field, resize knob, remove and checkbox have
// their own keyed seats, and the count stays a single spoken string.
#[test]
fn job231_step_grid_has_number_field_compact_remove_and_checkbox_box() {
    let mut s = screen(vec![], None);
    let mut r = routine(None);
    r["steps"] = json!(["Read notes.", "Report it."]);
    edit(&mut s, r);
    let all = draw(s);
    let get = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
    let line = get("routine-step-row-0");
    let n = get("routine-step-number-0");
    let area = get("routine-step-0");
    let remove = get("routine-step-remove-0");
    assert!(n.rect[0] < area.rect[0] && area.rect[0] < remove.rect[0], "{:?} {:?} {:?}", n.rect, area.rect, remove.rect);
    assert!((area.rect[1] - remove.rect[1]).abs() < 0.1, "field and Remove occupy one row");
    assert_eq!(line.rect[0], n.rect[0]);
    // shell.css:17201–17212 fixes the step number column at 1.4rem.
    assert!((n.rect[2] - 1.4 * type_::BODY_INHERITED.size).abs() < 0.6, "number column: {:?}", n.rect);
    assert_eq!(area.rect[3], 52.0);
    assert_eq!(area.radius, 8.0);
    assert_eq!(area.border_width, 1.0);
    assert!(remove.rect[2] < 80.0, "compact Remove, not a row");
    assert_eq!(remove.rect[3], 32.0);
    assert!(get("routine-step-resize-0").rect[2] >= 16.0);
    let style = get("routine-step-count").text_style.unwrap();
    assert_eq!(style.size, 13.0);
    assert_eq!(style.weight, 600.0);
    assert_eq!(get("routine-step-count").text.as_deref(), Some("Steps 2 of 12"));
    let check = get("routine-step-check-0");
    let box_ = get("routine-step-check-0-box");
    assert_eq!(check.role, "checkbox");
    assert_eq!(check.label.as_deref(), Some("Checker: must approve"));
    assert_eq!(box_.rect[2..], [13.0,13.0]);
    assert!(check.rect[0] >= area.rect[0]);
}

#[test]
fn long_routine_step_does_not_paint_on_the_next_row() {
    let mut s = screen(vec![], None);
    let mut r = routine(None);
    r["steps"] = json!(["Read notes.", "Report it."]);
    edit(&mut s, r);
    wait_for_folder_labels_test(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 1800.0), Env::new(true, 1.0));
    rt.frame(0.0);

    let bounds = |rt: &Runtime<State>, key: &str| {
        rt.elements().into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap().rect
    };
    let area = bounds(&rt, "routine-step-0");
    let next = bounds(&rt, "routine-step-row-1");
    let glyphs_in_row = |rt: &Runtime<State>| {
        let [x, y, w, h] = next;
        rt.instances.iter().filter_map(|i| {
            let [left, top, width, height] = i.rect;
            let [cl, ct, cr, cb] = i.clip;
            (i.params[1] == rune::render::KIND_GLYPH
                && left.max(cl).max(x) < (left + width).min(cr).min(x + w)
                && top.max(ct).max(y) < (top + height).min(cb).min(y + h))
                .then_some((i.rect, i.fill))
        }).collect::<Vec<_>>()
    };
    let baseline = glyphs_in_row(&rt);
    assert!(!baseline.is_empty(), "the second row must be visible");

    rt.update(|s, _| {
        s.routines.steps[0].text = "Read the long list of notes and record what changed. ".repeat(40);
    });
    rt.frame(0.0);
    assert_eq!(bounds(&rt, "routine-step-0"), area);
    assert_eq!(bounds(&rt, "routine-step-row-1"), next);
    assert_eq!(glyphs_in_row(&rt), baseline);
}

#[test]
fn job231_editor_schedule_and_inputs_use_shared_control_chrome_and_note_types() {
    let mut s = file_routine("accept-edits");
    s.routines.input_rows.push(InputDraft {
        key: field("choice"), label: field("Choice"), kind: "choice".into(),
        required: true, options: field("A\nB"), default_val: field("A"),
    });
    let all = draw(s);
    let get = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
    let l = crate::look::controls::Look::new(true);
    assert_eq!(get("routine-schedule-track").fill, l.c("segment-track"));
    assert_eq!(get("routine-schedule-kind-files").fill, l.c("segment-thumb"));
    assert_eq!(get("routine-schedule-kind-off").rect[3], 24.0);
    assert_eq!(get("routine-in-copy-track").fill, l.c("segment-track"));
    assert_eq!(get("routine-goal-track").fill, l.c("segment-track"));
    let value = get("routine-schedule-value-files");
    assert_eq!((value.rect[3], value.radius, value.border_width), (34.0, 8.0, 1.0));
    assert!(value.rect[2] < get("routine-schedule").rect[2]);
    assert!((value.rect[2] - 220.0).abs() < 0.6, "file schedule field keeps its compact seat: {:?}", value.rect);
    let key = get("routine-input-key-0");
    let label = get("routine-input-label-0");
    assert!(key.rect[1] < label.rect[1]);
    assert_eq!((key.rect[3], key.radius, key.border_width), (34.0, 8.0, 1.0));
    assert_eq!(get("routine-input-options-0").rect[3], 88.0);
    assert_eq!(get("routine-input-req-0-box").rect[2..], [13.0,13.0]);
    let note = get("routine-input-instructions");
    assert_eq!(note.text_style.unwrap().size, 13.0);
    assert_eq!(note.text_style.unwrap().line_height, 19.5);
    assert_eq!(note.text_color, Some(l.c("text-muted")));
}

#[test]
fn job231_pending_review_draws_its_amber_box_and_typed_actions() {
    let mut r = held();
    r["routineId"] = json!("rt_held");
    let all = draw(screen(vec![r],None));
    let get = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
    let l = crate::look::controls::Look::new(true);
    let box_ = get("routine-recovery-rt_held");
    assert_eq!(box_.fill, l.c("amber-tint"));
    assert_eq!((box_.border,box_.border_width), (l.c("amber-border"), 1.0));
    assert_eq!(box_.radius, l.t.px("radius-card"));
    assert_eq!(get("routine-reviewed-rt_held-box").rect[2..], [13.0,13.0]);
    let action = get("routine-keep-schedule-rt_held");
    assert_eq!(action.rect[3], 32.0);
    assert_eq!(action.border, l.c("border-strong"));
}

#[test]
fn job231_hook_url_has_the_readonly_input_and_separate_ghost_buttons() {
    let mut s = file_routine("ask");
    s.routines.schedule = json!({"kind":"hook"});
    s.routines.hook_state = Some(("rt_1".into(),
        locust_core::routine_hooks::RoutineHookState::url("https://example.test/fixture")));
    let all = draw(s);
    let get = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
    let l = crate::look::controls::Look::new(true);
    let link = get("routine-hook-url");
    let copy = get("routine-hook-copy");
    let new = get("routine-hook-new");
    assert_eq!(link.role, "textbox");
    assert_eq!(link.label.as_deref(), Some("Routine link"));
    assert_eq!(link.text.as_deref(), Some("https://example.test/fixture"));
    assert_eq!((link.rect[3], link.radius, link.border_width), (34.0, 8.0, 1.0));
    assert_eq!((copy.rect[3], new.rect[3]), (32.0, 32.0));
    assert_eq!(copy.border, l.c("border-strong"));
    assert!(link.rect[0] < copy.rect[0] && copy.rect[0] < new.rect[0]);
    assert_eq!(get("routine-hook-section").fill, Color::TRANSPARENT);
}

#[test]
fn job231_template_picker_uses_final_ui_caption_and_description_leading() {
    let mut s = screen(vec![], None);
    s.routines.templates_open = true;
    let all = draw(s);
    let meta = all.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("routine-template-meta-"))).unwrap();
    let summary = all.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("routine-template-what-"))).unwrap();
    assert_eq!(meta.text_style.unwrap().size, type_::LABEL.size);
    assert_eq!(meta.text_style.unwrap().family, type_::LABEL.family);
    assert_eq!(summary.text_style.unwrap().size, 13.0);
    assert!((summary.text_style.unwrap().line_height - 18.85).abs() < 0.01);
    assert!(summary.rect[1] >= meta.rect[1]);
}

#[test]
fn job231_editor_names_then_permissions_goal_place_steps_schedule_and_inputs() {
    let all = draw(file_routine("accept-edits"));
    let y = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect[1];
    let order = ["routine-editor-name", "routine-runs-it", "routine-may-track",
        "routine-goal-track", "routine-in-copy-track", "routine-step-count",
        "routine-schedule-track", "routine-inputs", "routine-steps-note"];
    assert!(order.windows(2).all(|pair| y(pair[0]) < y(pair[1])), "{:?}", order.map(y));
    let note = all.iter().find(|e| e.key.as_deref() == Some("routine-steps-note")).unwrap();
    assert!(note.text.as_deref().unwrap().starts_with("Each step runs only after the one before it finishes."));
    assert_eq!(note.text_style.unwrap().line_height, 19.5);
}

#[test]
fn job231_roster_routine_title_ellipsizes_above_the_controls_and_meta_is_thirteen() {
    let mut s = State::default();
    crate::scenes::people_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let mut r = routine(None);
    r["name"] = json!("A long made-up routine title ".repeat(20));
    s.routines.file = json!({"schemaVersion":1,"routines":[r]});
    let mut rt = Runtime::new(s, crate::view, (1200.0, 6000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let get = |key| elements.iter().find(|e| e.key.as_deref() == Some(key)).expect(key);
    let title = get("team-routine-title-rt_1");
    let meta = get("team-routine-meta-rt_1");
    let when = get("team-routine-when-rt_1");
    let line = get("team-routine-title-line-rt_1");
    let detail = get("team-routine-detail-rt_1");
    let run = get("team-routine-run-rt_1");
    assert_eq!(title.text_style.unwrap().size, 13.5);
    assert_eq!(meta.text_style.unwrap().size, 13.0);
    assert_eq!(when.text_style.unwrap().size, 13.0);
    let audit=rt.layout_audit();
    assert!(audit.iter().find(|e|e.path==title.path).unwrap().cuts_text);
    assert!((line.rect[2]-detail.rect[2]).abs()<1.0);
    assert!((title.rect[1]-meta.rect[1]).abs()<2.0, "meta is inline with the title");
    assert!(run.rect[1]>=detail.rect[1]+detail.rect[3]-0.5, "controls get their own row, never steal name width");
}

#[test]
fn job231_routine_cards_and_editor_name_both_remembered_duplicate_folders_by_id() {
    let f = folder("duplicate-labels");
    let store = crate::store::Store::new(f.0.join("native"), f.0.join("electron")).unwrap();
    let first=f.0.join("First").join("Shared");
    let second=f.0.join("Second").join("Shared");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let a=locust_core::folders::use_folder(&store,&first,"2026-01-01T00:00:01Z").unwrap();
    let b=locust_core::folders::use_folder(&store,&second,"2026-01-01T00:00:02Z").unwrap();
    let mut one=routine(None);one["workspaceId"]=json!(a.id);one["routineId"]=json!("rt_first");
    let mut two=routine(None);two["workspaceId"]=json!(b.id);two["routineId"]=json!("rt_second");
    store.save_json("routines.json",&json!({"schemaVersion":1,"routines":[one,two]})).unwrap();
    let mut s=screen(vec![],None);s.data=Some(store.clone());
    open(&mut s);
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while !land_shelf_refresh(&mut s) {
        assert!(std::time::Instant::now()<until,"shelf worker did not return");
        std::thread::yield_now();
    }
    let mut rt=Runtime::new(s,crate::view,(1200.0,1800.0),Env::new(true,1.0));
    rt.frame(0.0);
    let info=|rt:&Runtime<State>,key:&str|rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)&&!e.exiting).unwrap();
    let first=info(&rt,"routine-folder-rt_first");
    let second=info(&rt,"routine-folder-rt_second");
    assert_eq!(first.text.as_deref(),Some(" · in Shared (First)"));
    assert_eq!(second.text.as_deref(),Some(" · in Shared (Second)"));
    assert_eq!(first.help.as_deref(),Some(a.path.as_str()));
    assert_eq!(second.help.as_deref(),Some(b.path.as_str()));
    let (x,y)=rt.find("routine-edit-rt_second").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    let label=info(&rt,"routine-schedule-folder");
    assert_eq!(label.text.as_deref(),Some(" On a schedule it runs in Shared (Second)."));
    assert_eq!(label.help.as_deref(),Some(b.path.as_str()));
    assert_eq!(rt.state.routines.entry["workspaceId"],b.id);
    // A failed read must not discard a previously read list. No new path authority or record is minted.
    std::fs::write(store.root().join(locust_core::folders::FOLDERS_FILE),b"not-json").unwrap();
    rt.update(|s,_| {let revision=s.routines.read_revision;land_team_read(s,revision,read_for_team(&store));});
    rt.frame(0.016);
    assert_eq!(info(&rt,"routine-schedule-folder").text.as_deref(),Some(" On a schedule it runs in Shared (Second)."));
}

// case: main/index.ts:9126–9128; the actual Open the copy button targets its
// own folder, and the OS answer never blocks the window.
#[test]
fn job249_open_the_routine_copy_uses_the_held_folder_worker_once() {
    opens_the_copy(false);
}

/// Changes Electron left waiting are in Electron's own copy: that is the folder to look at.
#[test]
fn open_the_copy_opens_electrons_own_for_changes_it_left_waiting() {
    opens_the_copy(true);
}

fn opens_the_copy(left_by_electron: bool) {
    use std::sync::{Arc, Mutex, mpsc, atomic::{AtomicU64, Ordering}};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("routine-open-copy-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _cleanup = Folder(root.clone());
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut r = routine(None);
    r["routineId"] = json!("rt_inbox");
    r["inCopy"] = json!(true);
    r["staged"] = json!({"attemptId":"made_up","finishedAt":if left_by_electron { "2099-01-01T10:00:00.000Z" } else { "2026-10-01T10:00:00.000Z" },"folder":root.join("work"),"changed":["notes.md"],"deleted":[]});
    let electrons = locust_core::routine_copy::RoutineCopies::new(store.electron().join("routine-copies"));
    let mut s = screen(vec![r], None);
    s.data = Some(store);
    let own = super::engine(&mut s).unwrap().host.routine_copies().path("rt_inbox").unwrap();
    let path = if left_by_electron {
        std::fs::create_dir_all(root.join("work")).unwrap();
        let path = electrons.make("rt_inbox", &root.join("work")).unwrap();
        std::fs::write(path.join("notes.md"), "From Electron").unwrap();
        path
    } else {
        std::fs::create_dir_all(&own).unwrap();
        own
    };
    let (started, starts) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let held = Arc::new(Mutex::new(released));
    crate::header_menu::TEST_FOLDER_OPENER.with(|slot| {
        *slot.borrow_mut() = Some(Arc::new(move |actual| {
            started.send(actual.to_path_buf()).unwrap();
            held.lock().unwrap().recv().unwrap();
            Err("made-up desktop refusal".into())
        }));
    });
    // Headless Runtime still mounts the actual Routines card and its press.
    let mut rt = Box::new(Runtime::new(s, crate::view, (1200.0, 1200.0), Env::new(true, 1.0)));
    rt.frame(0.016);
    let (woke, wake) = mpsc::channel();
    rt.state.routines.copy_open_job.set_waker(Arc::new(move || { let _ = woke.send(()); }));
    let (x,y) = rt.find("routine-open-copy-rt_inbox").expect("actual drawn copy button");
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    rt.frame(0.032);
    let actual = starts.recv_timeout(Duration::from_secs(8)).unwrap();
    assert_eq!(actual.canonicalize().unwrap(), path.canonicalize().unwrap());
    assert!(rt.state.routines.error.is_empty(), "no early refusal while desktop opens");
    // Another real press while the worker waits does not send a second open.
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    rt.frame(0.048);
    assert!(!super::land_copy_open(&mut rt.state));
    assert!(starts.try_recv().is_err());
    release.send(()).unwrap();
    if !rt.update_if(|s, _| super::land_copy_open(s)) {
        wake.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(rt.update_if(|s, _| super::land_copy_open(s)));
    }
    rt.frame(0.064);
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("The copy could not be opened: made-up desktop refusal"))));
    assert!(starts.try_recv().is_err());
    crate::header_menu::TEST_FOLDER_OPENER.with(|slot| { slot.borrow_mut().take(); });
}

// ---- what a card and the editor say is true ---------------------------------------------------------------------

// routine_runner_tests.rs `runs_on_its_own_only_in_the_folder_it_was_made_in`: the card says so, instead of "due now".
#[test]
fn a_schedule_waiting_for_another_folder_says_which() {
    let (made, other) = (folder("made-in"), folder("works-in"));
    let (made, other) = (project(&made), project(&other));
    let mut s = screen(vec![routine(Some(&made))], Some(&other));
    // Another teammate works there, so the folder is one Locust knows by name.
    s.teammates[1].folder = Some(made.to_string_lossy().into_owned());
    let when = shown(&draw(s), "routine-when-rt_1").unwrap();
    assert!(when.contains(" · only while ") && when.contains(" works in "), "{when}");
    let at_home = shown(&draw(screen(vec![routine(Some(&made))], Some(&made))), "routine-when-rt_1").unwrap();
    assert!(!at_home.contains("only while"), "{at_home}");
    // A paused one is paused wherever its teammate works.
    let mut paused = routine(Some(&made));
    paused["paused"] = json!(true);
    let mut s = screen(vec![paused], Some(&other));
    s.teammates[1].folder = Some(made.to_string_lossy().into_owned());
    assert!(shown(&draw(s), "routine-when-rt_1").unwrap().ends_with("paused"));
}

#[test]
fn the_next_run_of_a_link_or_a_paused_routine_is_not_a_time() {
    let mut r = routine(None);
    r["schedule"] = json!({"kind": "hook"});
    assert_eq!(next_run_words(&r), "when its link is called");
    r["schedule"] = json!({"kind": "every", "hours": 6});
    assert!(next_run_words(&r).starts_with("at "));
    r["paused"] = json!(true);
    assert_eq!(next_run_words(&r), "when you press Run, since its schedule is paused");
}

#[test]
fn a_new_routine_names_its_teammates_own_folder() {
    let f = folder("new-routine");
    let dir = project(&f);
    let mut s = screen(vec![], Some(&dir));
    let owner = s.teammates[0].id.clone();
    edit(&mut s, json!({"name": "", "steps": [""], "teammateId": null, "learnedFrom": []}));
    assert!(editor_folder(&s).is_none_or(|(_, path)| path != dir.to_string_lossy()));
    let at = s.teammates.iter().position(|mate| mate.id == owner).unwrap() + 1;
    choose_new_runner(&mut s, at);
    wait_for_folder_labels_test(&mut s);
    assert_eq!(editor_folder(&s).map(|(_, path)| path), Some(dir.to_string_lossy().into_owned()));
}

#[test]
fn a_refusal_goes_with_the_editor_it_was_about() {
    let mut s = screen(vec![routine(None)], None);
    s.routines.error = "An older refusal.".into();
    edit(&mut s, routine(None));
    assert_eq!(s.routines.error, "");
    s.routines.error = "This save was refused.".into();
    close_editor(&mut s);
    assert_eq!(s.routines.error, "", "Cancel leaves nothing on the shelf");
}

#[test]
fn a_half_typed_time_is_said_not_swapped_without_a_word() {
    let draft = |typed: &str| {
        let mut s = screen(vec![routine(None)], None);
        edit(&mut s, routine(None));
        s.routines.fields[1] = field(typed);
        draw(s)
    };
    assert!(shown(&draft("9:30"), "routine-time-invalid").is_some_and(|words| words.contains("the last one is kept")));
    assert!(shown(&draft("09:30"), "routine-time-invalid").is_none());
}

#[test]
fn a_slow_answer_about_one_routines_link_never_lands_on_another() {
    let hook = |id: &str| {
        let mut r = routine(None);
        r["routineId"] = json!(id);
        r["schedule"] = json!({"kind": "hook"});
        r
    };
    let mut s = State::default();
    edit(&mut s, hook("rt_a"));
    let first = s.routines.hook_pending.clone();
    edit(&mut s, hook("rt_b"));
    let answer = locust_core::routine_hooks::RoutineHookState::url("https://example.test/a");
    *first.lock().unwrap() = Some(("rt_a".to_owned(), answer));
    poll(&mut s);
    assert!(s.routines.hook_state.is_none(), "the first routine's link is not the second's");
}
