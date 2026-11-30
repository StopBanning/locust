use super::*;
use locust_core::buddy::hook_setup::with_ours;
use locust_core::buddy::settings::{QUIET_DEFAULT, Quiet};
use locust_core::buddy::{row_line, spoken_line, Bubble, Session, Source};
use serde_json::{json, Value};
use std::path::Path;

const PERMISSION: &str = include_str!("../core/src/buddy/fixtures/PermissionRequest.json");
const PROMPT: &str = include_str!("../core/src/buddy/fixtures/UserPromptSubmit.json");
const STOP: &str = include_str!("../core/src/buddy/fixtures/Stop.json");
const SESSION: &str = "76ce2cf0-9b2b-40cb-9fb1-0f03f3f75242";
/// Some afternoon in 2027, as milliseconds since the Unix epoch.
const T0: u64 = 1_800_000_000_000;
const NOON: u16 = 12 * 60;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("fixture is JSON")
}

/// The fixture as another session in another folder.
fn as_session(text: &str, id: &str, folder: &str) -> Value {
    let mut body = fixture(text);
    body["session_id"] = json!(id);
    body["cwd"] = json!(folder);
    body
}

fn at(now_ms: u64, minute_of_day: u16) -> Moment {
    Moment { now_ms, minute_of_day, front_app: None }
}

fn key(id: &str) -> Key {
    Key { source: Source::ClaudeCode, id: id.to_owned() }
}

fn new_state() -> State {
    State::new(BuddySettings::default())
}

/// A turn of `took_ms` from the fixture session, which Claude Code reported from pid 4242.
fn finished_after(s: &mut State, took_ms: u64) -> Effects {
    on_event(s, fixture(PROMPT), Some(4242), &at(T0, NOON));
    on_event(s, fixture(STOP), Some(4242), &at(T0 + took_ms, NOON))
}

fn drawn(s: State) -> Vec<rune::ElementInfo> {
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), SCENE_SIZE, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
}

/// Every text and label in the tree.
fn words_in(all: &[rune::ElementInfo]) -> Vec<String> {
    all.iter().flat_map(|e| [e.text.clone(), e.label.clone()]).flatten().collect()
}

fn has(all: &[rune::ElementInfo], wanted: &str) -> bool {
    words_in(all).iter().any(|w| w == wanted)
}

fn opens(all: &[rune::ElementInfo]) -> usize {
    all.iter().filter(|e| e.text.as_deref() == Some("Open")).count()
}

fn state_of(s: &State, id: &str) -> Option<BuddyState> {
    s.board.get(&key(id)).map(|session: &Session| session.state)
}

#[test]
fn an_ask_shows_who_and_what_and_one_open_button() {
    // Control: before the event there is no bubble and no Open.
    let quiet = drawn(new_state());
    assert!(!has(&quiet, "Claude Code · now-coding needs you"));
    assert_eq!(opens(&quiet), 0);

    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    let all = drawn(s);
    assert!(has(&all, "Claude Code · now-coding needs you"), "{:?}", words_in(&all));
    assert!(has(&all, "Wants to run: touch made-allow.txt"), "{:?}", words_in(&all));
    assert_eq!(opens(&all), 1, "exactly one Open");
    // Case matters: the command itself is `touch made-allow.txt`.
    for word in ["Approve", "Deny", "Allow"] {
        assert!(!words_in(&all).iter().any(|w| w.contains(word)), "no {word} anywhere");
    }
}

#[test]
fn the_pet_plays_what_the_top_session_is_doing() {
    assert_eq!(face_for(BuddyState::NeedsYou), FaceActivity::Waiting);
    assert_eq!(face_for(BuddyState::Ready), FaceActivity::Done);
    assert_eq!(face_for(BuddyState::Blocked), FaceActivity::Blocked);
    assert_eq!(face_for(BuddyState::Working), FaceActivity::Working);
    assert_eq!(face_for(BuddyState::Idle), FaceActivity::Idle);
}

#[test]
fn nothing_pops_in_quiet_hours_but_the_state_still_changes() {
    let quiet = BuddySettings { quiet: Some(QUIET_DEFAULT), ..BuddySettings::default() };
    let mut s = State::new(quiet.clone());
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, 23 * 60));
    assert_eq!(s.board.top(), BuddyState::NeedsYou);
    assert!(s.bubble.is_none());
    let all = drawn(s);
    assert!(!has(&all, "Claude Code · now-coding needs you"));
    assert_eq!(opens(&all), 0);
    // Control: the same settings at noon pop the bubble.
    let mut s = State::new(quiet);
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    assert!(has(&drawn(s), "Claude Code · now-coding needs you"));
}

#[test]
fn a_short_finish_changes_the_pet_and_pops_nothing() {
    let mut s = new_state();
    finished_after(&mut s, 10_000);
    assert_eq!(face_for(s.board.top()), FaceActivity::Done);
    assert!(s.bubble.is_none());
    assert_eq!(opens(&drawn(s)), 0);
    // Control: a 61 s turn pops.
    let mut s = new_state();
    finished_after(&mut s, 61_000);
    assert!(s.bubble.is_some());
    assert_eq!(opens(&drawn(s)), 1);
}

#[test]
fn opening_a_finished_session_clears_it() {
    let mut s = new_state();
    finished_after(&mut s, 61_000);
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Ready));
    assert_eq!(open_pressed(&mut s, &key(SESSION)), Some(4242));
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Idle));
    assert!(s.bubble.is_none(), "the bubble for it goes too");
}

#[test]
fn opening_an_ask_does_not_clear_it() {
    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    assert_eq!(open_pressed(&mut s, &key(SESSION)), Some(4242));
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::NeedsYou), "an ask stays until it is answered");
    // Control: opening a finished session in the same helper clears that one.
    on_event(&mut s, as_session(PROMPT, "other", "/Users/someone/elsewhere"), None, &at(T0, NOON));
    on_event(&mut s, as_session(STOP, "other", "/Users/someone/elsewhere"), None, &at(T0 + 61_000, NOON));
    open_pressed(&mut s, &key("other"));
    assert_eq!(state_of(&s, "other"), Some(BuddyState::Idle));
}

/// Two sessions, one working and one asking, with the ask's bubble pressed away.
fn two_sessions(panel: Panel) -> State {
    let mut s = new_state();
    on_event(&mut s, as_session(PROMPT, "a", "/Users/someone/alpha"), None, &at(T0, NOON));
    on_event(&mut s, as_session(PERMISSION, "b", "/Users/someone/beta"), None, &at(T0, NOON));
    bubble_pressed(&mut s);
    s.panel = panel;
    s
}

#[test]
fn the_list_has_a_row_for_each_session() {
    let s = two_sessions(Panel::List);
    let lines: Vec<String> = s.board.rows().into_iter().map(row_line).collect();
    assert_eq!(lines, ["Claude Code · beta · needs you · touch made-allow.txt", "Claude Code · alpha · working"]);
    let all = drawn(s);
    for line in &lines {
        assert!(has(&all, line), "no row {line}: {:?}", words_in(&all));
    }
    assert!(has(&all, "Set up Claude Code…"));
    assert_eq!(opens(&all), 2, "one Open a row");
    // Control: with the list closed, neither row is drawn.
    let closed = drawn(two_sessions(Panel::None));
    for line in &lines {
        assert!(!has(&closed, line), "{line} drawn with the list closed");
    }
}

#[test]
fn dot_only_shows_no_pet() {
    let dot = BuddySettings { look: Look::DotOnly, ..BuddySettings::default() };
    let all = drawn(State::new(dot.clone()));
    assert!(!all.iter().any(|e| e.key.as_deref() == Some(PET_KEY)), "no pet");
    assert!(!overlay_shown(&State::new(dot.clone())), "nothing to show at all");
    // Control: the pet look draws the pet.
    assert!(drawn(new_state()).iter().any(|e| e.key.as_deref() == Some(PET_KEY)));
    // A bubble shows alone in the dot look.
    let mut s = State::new(dot);
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    assert!(overlay_shown(&s));
    let all = drawn(s);
    assert!(has(&all, "Claude Code · now-coding needs you"));
    assert!(!all.iter().any(|e| e.key.as_deref() == Some(PET_KEY)));
}

#[test]
fn pressing_the_bubble_away_clears_a_finish() {
    let mut s = new_state();
    finished_after(&mut s, 61_000);
    bubble_pressed(&mut s);
    assert!(s.bubble.is_none());
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Idle));
    assert_eq!(opens(&drawn(s)), 0);
    // Control: an ask pressed away hides its bubble but still needs the person.
    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    bubble_pressed(&mut s);
    assert!(s.bubble.is_none());
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::NeedsYou));
}

#[test]
fn it_says_the_alert_aloud_only_when_switched_on() {
    let mut s = new_state();
    assert_eq!(on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON)).speak, None);
    // Control: switched on, it says the bubble's spoken line.
    let mut s = State::new(BuddySettings { speak: true, ..BuddySettings::default() });
    let said = on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON)).speak;
    let bubble = Bubble { title: "Claude Code · now-coding needs you".into(), body: "Wants to run: touch made-allow.txt".into() };
    assert_eq!(said, Some(spoken_line(&bubble)));
    // And quiet hours keep it silent even then.
    let mut s = State::new(BuddySettings { speak: true, quiet: Some(Quiet { from_min: 0, to_min: 23 * 60 }), ..BuddySettings::default() });
    assert_eq!(on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON)).speak, None);
}

#[test]
fn a_still_pet_when_motion_is_reduced() {
    // The view reads the system's setting into the state.
    for reduced in [false, true] {
        let mut rt = rune::Runtime::new(new_state(), |s, cx| crate::buddy_view::view(s, cx), SCENE_SIZE, rune::Env::new(true, 1.0));
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        assert_eq!(rt.state.still(), reduced, "less motion asked: {reduced}");
    }
    assert_eq!(pet_cell(BuddyState::NeedsYou, 0.0, 9, true), pet_cell(BuddyState::NeedsYou, 5_000.0, 9, true));
    // Control: moving, the waiting row has stepped on by 5 s.
    assert_ne!(pet_cell(BuddyState::NeedsYou, 0.0, 9, false), pet_cell(BuddyState::NeedsYou, 5_000.0, 9, false));
}

#[test]
fn installing_keeps_the_files_own_key_order() {
    let mine = json!({ "model": "opus", "permissions": { "allow": [] } });
    let out = with_ours(&mine, 47_615, Path::new("/Users/someone/buddy-hook-header"));
    let keys: Vec<&str> = out.as_object().expect("an object").keys().map(String::as_str).collect();
    assert_eq!(keys, ["model", "permissions", "hooks"]);
}

#[test]
fn the_buddy_mode_is_asked_for_by_flag_or_by_name() {
    assert!(wanted(&["x".into(), "--buddy".into()], None));
    assert!(wanted(&["x".into()], Some("locust-buddy")));
    // Control: the ordinary app is not the buddy.
    assert!(!wanted(&["x".into()], Some("locust-native")));
    assert!(!wanted(&["x".into(), "--quick".into()], None));
}
