use super::*;
use locust_core::buddy::hook_setup::with_ours;
use locust_core::buddy::settings::{QUIET_DEFAULT, Quiet, Volume};
use locust_core::buddy::{folder_name, row_state, spoken_line, Bubble, Session, Source};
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
    Moment { now_ms, minute_of_day, front_app: None, owner_app: None }
}

fn key(id: &str) -> Key {
    Key { source: Source::ClaudeCode, id: id.to_owned() }
}

fn new_state() -> State {
    State::new(BuddySettings::default())
}

/// The desk switched off: the pet by itself.
fn pet_alone() -> State {
    State::new(BuddySettings { desk: false, ..BuddySettings::default() })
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
    assert!(!has(&quiet, "now-coding needs you"));
    assert_eq!(opens(&quiet), 0);

    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    let all = drawn(s);
    // One line of glass starts at the folder: Claude Code is the only runtime the buddy hears.
    assert!(has(&all, "now-coding needs you"), "{:?}", words_in(&all));
    assert!(!words_in(&all).iter().any(|w| w.starts_with("Claude Code ·")), "{:?}", words_in(&all));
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
    assert!(!has(&all, "now-coding needs you"));
    assert_eq!(opens(&all), 0);
    // Control: the same settings at noon pop the bubble.
    let mut s = State::new(quiet);
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    assert!(has(&drawn(s), "now-coding needs you"));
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
    // Each row: the session's name (its folder here, with no chat title known), then what it is doing; needs-you first.
    let lines: Vec<String> = ["beta", "needs you · touch made-allow.txt", "alpha", "working"].map(String::from).to_vec();
    let all = drawn(s);
    assert!(!words_in(&all).iter().any(|w| w.starts_with("Claude Code ·")), "no runtime prefix on a row");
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
    assert!(has(&all, "now-coding needs you"));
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
fn a_voice_folder_plays_the_persons_own_line_instead_of_the_system_voice() {
    let dir = std::env::temp_dir().join(format!("locust-buddy-voice-app-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(dir.join("needs-you")).unwrap();
    std::fs::write(dir.join("needs-you/1.wav"), b"RIFF").unwrap();
    let mut s = State { voice: Some(dir.clone()), ..State::new(BuddySettings { speak: true, ..BuddySettings::default() }) };
    let effects = on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    assert_eq!((effects.clip, effects.speak), (Some(dir.join("needs-you/1.wav")), None));
    // Switched off, the folder stays silent too.
    let mut s = State { voice: Some(dir.clone()), ..State::new(BuddySettings::default()) };
    let effects = on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    assert_eq!((effects.clip, effects.speak), (None, None));
    // Control: with no line for the state, it says its line in the system voice.
    let empty = dir.join("nothing-here");
    let mut s = State { voice: Some(empty), ..State::new(BuddySettings { speak: true, ..BuddySettings::default() }) };
    let effects = on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    assert!(effects.clip.is_none() && effects.speak.is_some());
    let _ = std::fs::remove_dir_all(&dir);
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
fn an_idle_buddy_schedules_nothing() {
    // One session Ready (finished, not yet looked at), one Idle (finished, then opened).
    let mut s = new_state();
    on_event(&mut s, as_session(PROMPT, "ready-one", "/Users/you/api"), None, &at(T0, NOON));
    on_event(&mut s, as_session(STOP, "ready-one", "/Users/you/api"), None, &at(T0 + 5_000, NOON));
    finished_after(&mut s, 61_000);
    bubble_pressed(&mut s);
    assert_eq!(state_of(&s, "ready-one"), Some(BuddyState::Ready));
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Idle));
    // The ghost floats, so it asks for its next step; asked for less motion it holds still, and nothing is scheduled.
    assert_eq!(next_wake_ms(&s, T0 + 70_000), Some(T0 + 70_000 + GHOST_STEP_MS));
    s.reduced_motion.set(true);
    assert_eq!(next_wake_ms(&s, T0 + 70_000), None);
    // Control: one Working session wakes the helper for the next sweep (still held still, so the sweep alone).
    on_event(&mut s, as_session(PROMPT, "working-one", "/Users/you/web"), None, &at(T0 + 70_000, NOON));
    assert_eq!(next_wake_ms(&s, T0 + 70_000), Some(T0 + 70_000 + SWEEP_EVERY_MS));
}

#[test]
fn a_settled_pet_schedules_nothing_and_a_moving_one_does() {
    let mut s = pet_alone();
    s.sheet = PetSheet::Ready { cells: HashMap::new(), rows: 9, tweens: 1 };
    on_event(&mut s, fixture(PROMPT), Some(4242), &at(T0, NOON));
    on_event(&mut s, fixture(STOP), Some(4242), &at(T0 + 5_000, NOON));
    assert_eq!(s.board.top(), BuddyState::Ready);
    s.pet_since = (BuddyState::Ready, T0 + 5_000);
    // Control: a moving pet names its next frame.
    assert!(next_wake_ms(&s, T0 + 5_000).is_some_and(|at| at > T0 + 5_000));
    // Asked for less motion, the same pet is settled and nothing is scheduled.
    s.reduced_motion.set(true);
    assert_eq!(next_wake_ms(&s, T0 + 5_000), None);
    // The look with no pet draws nothing to animate either.
    s.reduced_motion.set(false);
    s.settings.look = Look::DotOnly;
    assert_eq!(next_wake_ms(&s, T0 + 5_000), None);
}

// A pet sheet with in-betweens (Rocky's, 2 Dec) is drawn through them: a working pet passes the format's eighth column,
// and wakes for each smaller step.
#[test]
fn a_pet_sheet_with_in_betweens_plays_them_and_wakes_for_each() {
    let mut s = pet_alone();
    s.sheet = PetSheet::Ready { cells: HashMap::new(), rows: 11, tweens: 3 };
    on_event(&mut s, fixture(PROMPT), Some(4242), &at(T0, NOON));
    assert_eq!(s.board.top(), BuddyState::Working);
    s.pet_since = (BuddyState::Working, T0);
    let spec = locust_core::pets::pet_row(locust_core::pets::PetState::Running);
    let step = spec.ms / f64::from(spec.frames * 3);
    let columns: std::collections::BTreeSet<u32> = (0..60)
        .map(|i| {
            s.now_ms = T0 + (f64::from(i) * step / 2.0) as u64;
            s.drawn_cell().expect("a pet is drawn").column
        })
        .collect();
    assert_eq!(columns.len() as u32, spec.frames * 3, "{columns:?}");
    s.now_ms = T0;
    assert_eq!(next_wake_ms(&s, T0), Some(T0 + (step.ceil() as u64)));
}

#[test]
fn installing_keeps_the_files_own_key_order() {
    let mine = json!({ "model": "opus", "permissions": { "allow": [] } });
    let out = with_ours(&mine, Path::new("/Users/someone/buddy-hook-header"));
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

// ---- the menu bar dot ----

use crate::buddy_dot::{dot_colour, dot_menu, dot_menu_named, dot_picked, dot_tooltip, DotEffect, DotHost, DotItem};
use locust_core::buddy::hook_setup::Status;
use locust_core::buddy::settings::Corner;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A dot that records what it was told, in place of the Mac's status item.
#[derive(Default)]
struct FakeDot {
    shown: Rc<RefCell<Vec<([u8; 3], String)>>>,
    menus: Rc<RefCell<Vec<Vec<DotItem>>>>,
}

impl DotHost for FakeDot {
    fn show(&mut self, colour: [u8; 3], tooltip: &str) {
        self.shown.borrow_mut().push((colour, tooltip.to_owned()));
    }
    fn set_menu(&mut self, items: &[DotItem]) {
        self.menus.borrow_mut().push(items.to_vec());
    }
}

/// A board with `asking` sessions waiting on the person and one more working.
fn busy_state(asking: usize) -> State {
    let mut s = new_state();
    on_event(&mut s, as_session(PROMPT, "working-one", "/Users/you/api"), None, &at(T0, NOON));
    for i in 0..asking {
        on_event(&mut s, as_session(PERMISSION, &format!("asking-{i}"), &format!("/Users/you/app{i}")), None, &at(T0 + 1_000 + i as u64, NOON));
    }
    s
}

struct TempDir(std::path::PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_store() -> (TempDir, locust_core::store::Store) {
    let root = std::env::temp_dir().join(format!("locust-buddy-dot-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    (TempDir(root), store)
}

fn ids(menu: &[DotItem]) -> Vec<&str> {
    menu.iter().map(|item| item.id.as_str()).collect()
}

#[test]
fn the_dot_takes_the_colour_of_what_most_needs_you() {
    let s = busy_state(1);
    assert_eq!(dot_colour(s.board.top()), [246, 166, 35]);
    // Control: with only the working session the dot is the working blue, not the waiting amber.
    let only_working = busy_state(0);
    assert_eq!(dot_colour(only_working.board.top()), [59, 130, 246]);
    assert_eq!(dot_colour(new_state().board.top()), [140, 148, 163]);
    assert_eq!(dot_colour(BuddyState::Blocked), [197, 48, 48]);
    assert_eq!(dot_colour(BuddyState::Ready), [31, 157, 85]);
}

#[test]
fn the_tooltip_counts_what_needs_you() {
    assert_eq!(dot_tooltip(&busy_state(0).board), "Nothing needs you");
    assert_eq!(dot_tooltip(&busy_state(1).board), "1 needs you");
    assert_eq!(dot_tooltip(&busy_state(2).board), "2 need you");
    // A finished session is named, once it has run long enough to be worth saying.
    let mut s = new_state();
    finished_after(&mut s, 5 * 60_000);
    assert_eq!(s.board.top(), BuddyState::Ready);
    assert!(dot_tooltip(&s.board).ends_with(" finished"), "{}", dot_tooltip(&s.board));
}

#[test]
fn the_corner_item_goes_round_all_four() {
    let (_temp, store) = temp_store();
    let mut s = new_state();
    let mut seen = Vec::new();
    for _ in 0..4 {
        let effect = dot_picked(&mut s, "corner", Some(&store));
        assert_eq!(effect, DotEffect::Moved(s.settings.corner));
        assert_eq!(locust_core::buddy::settings::load(&store).corner, s.settings.corner, "each pick is saved");
        seen.push(s.settings.corner);
    }
    assert_eq!(seen, [Corner::BottomLeft, Corner::TopLeft, Corner::TopRight, Corner::BottomRight]);
}

/// The main screen below its menu bar, and a second screen to its right.
fn two_screens() -> Vec<locust_core::buddy::spot::Area> {
    vec![[0.0, 25.0, 1512.0, 957.0], [1512.0, -200.0, 2560.0, 1415.0]]
}

fn on_two_screens() -> State {
    let mut s = new_state();
    s.screens = two_screens;
    s
}

#[test]
fn a_dragged_pet_stays_where_it_is_dropped_on_any_screen() {
    let (_temp, store) = temp_store();
    let mut s = on_two_screens();
    // Grabbed 5 points right of its middle, dragged onto the second screen's left half, near its top.
    pet_drag_began(&mut s, (5.0, 0.0), (1400.0, 900.0));
    pet_drag_moved(&mut s, (1705.0, 100.0));
    pet_drag_ended(&mut s, false, Some(&store));
    let spot = Spot { x: 1700.0, y: 100.0 };
    assert_eq!(s.settings.spot, Some(spot));
    // Its bubble opens toward that screen's middle: right and down.
    assert_eq!(s.settings.corner, Corner::TopLeft);
    assert_eq!(locust_core::buddy::settings::load(&store).spot, Some(spot), "the drop is saved");
    // The overlay is framed around it there, not in a corner of the main screen.
    let size = overlay_size(&s);
    let OverlayPlacement::Rect { x, y, width, height } = placement_for(&s, size) else { panic!("a dropped pet sits at its spot") };
    assert_eq!((x + PET_BOX.side, y + PET_BOX.above, width, height), (1700.0, 100.0, size.0, size.1));
}

/// A lone click on the pet, and the poll once its wait for a second is over.
fn click(s: &mut State, at_ms: u64) {
    pet_clicked_at(s, at_ms);
    step_play(s, at_ms + locust_core::buddy::play::DOUBLE_CLICK_MS);
}

#[test]
fn dragging_the_pet_does_not_open_its_list() {
    let mut s = on_two_screens();
    pet_drag_began(&mut s, (0.0, 0.0), (1400.0, 900.0));
    pet_drag_moved(&mut s, (1000.0, 500.0));
    pet_drag_ended(&mut s, false, None);
    // Its release lands on the pet, which presses it too: that press opens nothing.
    click(&mut s, T0 + 10000);
    assert_eq!(s.panel, Panel::None);
    // Control: the next plain click opens the list, and a press that barely moved is a click too.
    click(&mut s, T0 + 20000);
    assert_eq!(s.panel, Panel::List);
    click(&mut s, T0 + 30000);
    pet_drag_began(&mut s, (0.0, 0.0), (1000.0, 500.0));
    pet_drag_moved(&mut s, (1001.0, 501.0));
    pet_drag_ended(&mut s, false, None);
    click(&mut s, T0 + 40000);
    assert_eq!(s.panel, Panel::List);
    assert_eq!(s.settings.spot, Some(Spot { x: 1000.0, y: 500.0 }), "a nudge under the click distance moves nothing");
}

#[test]
fn a_cancelled_drag_puts_the_pet_back() {
    let (_temp, store) = temp_store();
    let mut s = on_two_screens();
    pet_drag_began(&mut s, (0.0, 0.0), (1400.0, 900.0));
    pet_drag_moved(&mut s, (300.0, 300.0));
    // Control: mid-drag it follows the pointer.
    assert_eq!(s.settings.spot, Some(Spot { x: 300.0, y: 300.0 }));
    pet_drag_ended(&mut s, true, Some(&store));
    assert_eq!((s.settings.spot, s.settings.corner), (None, Corner::BottomRight));
    assert_eq!(locust_core::buddy::settings::load(&store), BuddySettings::default(), "nothing saved");
}

#[test]
fn a_pet_dropped_past_every_screen_lands_whole_on_the_nearest() {
    let mut s = on_two_screens();
    // Dropped on the main screen's menu bar, its middle 5 points from the left edge.
    pet_drag_began(&mut s, (0.0, 0.0), (1400.0, 900.0));
    pet_drag_moved(&mut s, (5.0, 10.0));
    pet_drag_ended(&mut s, false, None);
    assert_eq!(s.settings.spot, Some(Spot { x: PET_BOX.side, y: 25.0 + PET_BOX.above }));
    assert_eq!(s.settings.corner, Corner::TopLeft);
}

#[test]
fn a_spot_on_an_unplugged_screen_falls_back_to_its_corner() {
    let mut s = on_two_screens();
    s.settings.spot = Some(Spot { x: 3000.0, y: 900.0 });
    s.settings.corner = Corner::BottomRight;
    // Control: with the second screen there, the pet sits at its spot.
    assert!(matches!(placement_for(&s, (80.0, 96.0)), OverlayPlacement::Rect { .. }));
    s.screens = || vec![[0.0, 25.0, 1512.0, 957.0]];
    assert_eq!(placement_for(&s, (80.0, 96.0)), placement(Corner::BottomRight));
    assert_eq!(s.settings.spot, Some(Spot { x: 3000.0, y: 900.0 }), "kept for when the screen is back");
}

#[test]
fn the_corner_item_brings_a_dragged_pet_back_to_a_corner() {
    let (_temp, store) = temp_store();
    let mut s = on_two_screens();
    s.settings.spot = Some(Spot { x: 3000.0, y: 900.0 });
    s.settings.corner = Corner::BottomLeft;
    dot_picked(&mut s, "corner", Some(&store));
    assert_eq!((s.settings.spot, s.settings.corner), (None, Corner::TopLeft));
    assert_eq!(locust_core::buddy::settings::load(&store).spot, None);
    assert_eq!(placement_for(&s, (80.0, 96.0)), placement(Corner::TopLeft));
}

#[test]
fn the_switches_flip_and_are_saved() {
    let (_temp, store) = temp_store();
    let mut s = new_state();
    dot_picked(&mut s, "speak", Some(&store));
    dot_picked(&mut s, "quiet", Some(&store));
    dot_picked(&mut s, "pet", Some(&store));
    let saved = locust_core::buddy::settings::load(&store);
    assert_eq!((saved.speak, saved.quiet, saved.look), (true, Some(QUIET_DEFAULT), Look::DotOnly));
    // Control: a second pick turns each back.
    for id in ["speak", "quiet", "pet"] {
        dot_picked(&mut s, id, Some(&store));
    }
    assert_eq!(locust_core::buddy::settings::load(&store), BuddySettings::default());
    assert_eq!(dot_picked(&mut s, "quit", Some(&store)), DotEffect::Quit);
}

#[test]
fn a_row_pick_acts_like_open_on_that_session() {
    let mut s = new_state();
    finished_after(&mut s, 5 * 60_000);
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Ready));
    assert_eq!(dot_picked(&mut s, &format!("row:{SESSION}"), None), DotEffect::Nothing);
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Idle));
    // Control: a row that is not there changes nothing.
    assert_eq!(dot_picked(&mut s, "row:gone", None), DotEffect::Nothing);
    // Voice volume steps a level each pick, never above the file as recorded, and comes round again.
    let start = s.settings.volume;
    let mut heard = vec![];
    for _ in 0..3 {
        assert_eq!(dot_picked(&mut s, "volume", None), DotEffect::Nothing);
        heard.push(s.settings.volume.gain());
    }
    assert_eq!(heard, [0.3, 0.6, 1.0]);
    assert_eq!(s.settings.volume, start);
    assert_eq!(dot_picked(&mut s, "setup", None), DotEffect::Nothing);
    assert_eq!(s.panel, Panel::Setup);
}

/// 27 Dec: rows were named by their place, so one picked after the board changed under the open menu opened another chat.
#[test]
fn a_row_picked_after_the_board_changed_is_still_the_same_session() {
    let mut s = new_state();
    on_event(&mut s, as_session(PROMPT, "first", "/w/first"), None, &at(T0, NOON));
    let picked = dot_menu(&s.board, &s.settings, None, &Status::Absent)[0].id.clone();
    on_event(&mut s, as_session(PERMISSION, "second", "/w/second"), None, &at(T0 + 100, NOON));
    assert_eq!(s.board.rows()[0].key, key("second"), "the one that asks goes above it");
    assert_eq!(crate::buddy_dot::session_of(&s, &picked), Some(key("first")));
}

#[test]
fn the_menu_lists_each_session_then_the_switches() {
    let s = busy_state(1);
    let menu = dot_menu(&s.board, &s.settings, Some(false), &Status::Absent);
    let rows: Vec<String> = s.board.rows().iter().map(|session| format!("row:{}", session.key.id)).collect();
    assert_eq!(ids(&menu)[..2], rows);
    assert_eq!(ids(&menu)[2..], ["pet", "avatar", "avatar:furry", "ascii", "desk", "corner", "speak", "volume", "quiet", "login", "setup", "quit"]);
    let checked = |id: &str| menu.iter().find(|item| item.id == id).unwrap().checked;
    assert!(checked("pet"));
    let label = |menu: &[DotItem], id: &str| menu.iter().find(|item| item.id == id).unwrap().label.clone();
    assert_eq!(label(&menu, "volume"), "Voice volume: Full");
    // Control: spoken alerts, quiet hours and start at login are off to begin with, and on once they are.
    assert!(!checked("speak") && !checked("quiet") && !checked("login"));
    let on = BuddySettings { speak: true, quiet: Some(QUIET_DEFAULT), look: Look::DotOnly, ..BuddySettings::default() };
    let menu = dot_menu(&s.board, &on, Some(true), &Status::Absent);
    let checked = |id: &str| menu.iter().find(|item| item.id == id).unwrap().checked;
    assert!(checked("speak") && checked("quiet") && checked("login") && !checked("pet"));
    let quiet = BuddySettings { volume: Volume::Quiet, ..BuddySettings::default() };
    assert_eq!(label(&dot_menu(&s.board, &quiet, Some(false), &Status::Absent), "volume"), "Voice volume: Quiet");
    // A row says its folder (no "Claude Code ·": the buddy hears only Claude Code), then what it is doing.
    assert_eq!(menu[0].label, format!("{} · {}", folder_name(s.board.rows()[0]), row_state(s.board.rows()[0])));
    assert!(!menu[0].label.starts_with("Claude Code"));
    // With the Claude app's title for the chat, the row says that instead, so two chats in one folder read apart.
    let titles = HashMap::from([(s.board.rows()[0].key.id.clone(), "Buddy port".to_owned())]);
    assert!(dot_menu_named(&s.board, &on, Some(true), &Status::Absent, &titles, &[])[0].label.starts_with("Buddy port · "));
    // With nothing on the board there are only the switches.
    assert_eq!(ids(&dot_menu(&Board::new(), &BuddySettings::default(), Some(false), &Status::Absent))[0], "pet");
}

#[test]
fn the_setup_item_offers_removal_once_installed() {
    let board = Board::new();
    let label = |hooks: &Status| dot_menu(&board, &BuddySettings::default(), Some(false), hooks).into_iter().find(|item| item.id == "setup").unwrap().label;
    assert!(label(&Status::Present).starts_with("Remove from Claude Code"));
    // Colin, 28 Dec: "Update Claude Code" read as an update of Claude Code itself.
    assert_eq!(label(&Status::Outdated), "Reconnect to Claude Code…");
    // Control: absent or partly there it offers setting up.
    assert!(label(&Status::Absent).starts_with("Set up Claude Code"));
    assert!(label(&Status::Partly).starts_with("Set up Claude Code"));
}

#[test]
fn the_dot_is_told_only_what_changed() {
    let dot = FakeDot::default();
    let (shown, menus) = (dot.shown.clone(), dot.menus.clone());
    let mut s = busy_state(0);
    s.dot = Some(Box::new(dot));
    refresh_dot(&mut s);
    refresh_dot(&mut s);
    assert_eq!((shown.borrow().len(), menus.borrow().len()), (1, 1), "nothing changed the second time");
    assert_eq!(shown.borrow()[0], ([59, 130, 246], "Nothing needs you".to_owned()));
    on_event(&mut s, as_session(PERMISSION, "asking-0", "/Users/you/app0"), None, &at(T0 + 1_000, NOON));
    refresh_dot(&mut s);
    assert_eq!((shown.borrow().len(), menus.borrow().len()), (2, 2));
    assert_eq!(shown.borrow()[1], ([246, 166, 35], "1 needs you".to_owned()));
}

// ---- Open, and setting up Claude Code ----

use crate::buddy_open::owner_app;
use std::cell::Cell as StdCell;

/// `at` with the front app and the session's owning app known.
fn at_with(now_ms: u64, front: Option<i32>, owner: Option<i32>) -> Moment {
    Moment { front_app: front, owner_app: owner, ..at(now_ms, NOON) }
}

/// A temp folder with the three setup paths in it, and a settings file holding `settings` when given.
fn temp_paths(settings: Option<&str>) -> (TempDir, SetupPaths) {
    let root = std::env::temp_dir().join(format!("lb-{}", locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    let paths = SetupPaths { settings: root.join("claude").join("settings.json"), header_file: root.join("native").join(HEADER_FILE), backups: root.join("native").join("buddy-backups") };
    if let Some(text) = settings {
        std::fs::create_dir_all(root.join("claude")).unwrap();
        std::fs::write(&paths.settings, text).unwrap();
    }
    (TempDir(root), paths)
}

const MINE: &str = "{\n  \"model\": \"opus\",\n  \"hooks\": { \"Stop\": [ { \"hooks\": [ { \"type\": \"command\", \"command\": \"echo mine\" } ] } ] }\n}\n";
const NOW: &str = "20271231T120000Z";

fn setup_state(paths: &SetupPaths) -> State {
    let mut s = new_state();
    s.paths = paths.clone();
    s
}

fn json_of(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_app_that_owns_a_session_is_found_up_the_process_tree() {
    let parent = |pid: i32| match pid {
        5 => Some(4),
        4 => Some(3),
        3 => Some(1),
        _ => None,
    };
    assert_eq!(owner_app(5, &parent, &|pid| pid == 3), Some(3));
    // Control: no app anywhere in the chain gives None, and an app that is the pid itself is found at once.
    assert_eq!(owner_app(5, &parent, &|_| false), None);
    assert_eq!(owner_app(5, &parent, &|pid| pid == 5), Some(5));
    // Control: the first app up the chain wins, not a later one.
    assert_eq!(owner_app(5, &parent, &|pid| pid == 4 || pid == 3), Some(4));
}

#[test]
fn the_search_for_an_owner_gives_up() {
    assert_eq!(owner_app(5, &|pid| Some(pid), &|_| false), None, "a process that is its own parent");
    // A chain with no end: 5 -> 6 -> 7 ... The app is thirteen parents up, one too far.
    let endless = |pid: i32| Some(pid + 1);
    assert_eq!(owner_app(5, &endless, &|pid| pid == 5 + 13), None);
    // Control: twelve parents up is still found.
    assert_eq!(owner_app(5, &endless, &|pid| pid == 5 + 12), Some(17));
}

#[test]
fn nothing_is_written_until_the_person_presses_add() {
    let (_dir, paths) = temp_paths(Some(MINE));
    let mut s = setup_state(&paths);
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    setup_pressed(&mut s);
    assert_eq!(s.panel, Panel::Setup);
    assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), MINE, "byte for byte");
    assert!(!paths.header_file.exists() && !paths.backups.exists());
    let _ = drawn(s);
    assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), MINE, "drawing the panel writes nothing either");

    // Control: pressing Add changes the file, makes a backup, and the header file is for its owner alone.
    let mut s = setup_state(&paths);
    setup_confirmed(&mut s, &paths, NOW).expect("installs");
    assert_ne!(std::fs::read_to_string(&paths.settings).unwrap(), MINE);
    assert_eq!(std::fs::read_to_string(paths.backups.join(format!("claude-settings-{NOW}.json"))).unwrap(), MINE);
    assert!(matches!(s.hooks, Status::Present { .. }));
    assert_eq!(s.panel, Panel::List);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&paths.header_file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(token_in_header_file(&paths.header_file).map(|t| t.len()), Some(64));
}

#[test]
fn a_header_token_the_listener_could_never_match_counts_as_none() {
    let (_dir, paths) = temp_paths(None);
    std::fs::create_dir_all(paths.header_file.parent().unwrap()).unwrap();
    let with = |token: &str| {
        std::fs::write(&paths.header_file, format!("Authorization: Bearer {token}\n")).unwrap();
        token_in_header_file(&paths.header_file)
    };
    let good = "0123456789abcdef".repeat(4);
    for bad in ["ABCDEF".repeat(10) + "ABCD", good.to_uppercase(), good[..63].to_owned(), format!("{good}0"), "abc123".into(), String::new()] {
        assert_eq!(with(&bad), None, "{bad}");
    }
    // Control: 64 lowercase hex characters, the shape `new_token` makes and `bearer` accepts, are kept.
    assert_eq!(with(&good), Some(good.clone()));
    assert_eq!(with(&new_token().unwrap()).map(|t| t.len()), Some(64));
    // A missing file is no token, the same as a bad one.
    std::fs::remove_file(&paths.header_file).unwrap();
    assert_eq!(token_in_header_file(&paths.header_file), None);
}

#[test]
fn the_setup_panel_shows_the_exact_lines() {
    let (_dir, paths) = temp_paths(Some(MINE));
    let mut s = setup_state(&paths);
    setup_pressed(&mut s);
    let all = drawn(s);
    let lines = locust_core::buddy::hook_setup::shown_to_the_person(&paths.header_file);
    assert!(has(&all, &lines), "{:?}", words_in(&all));
    assert!(has(&all, &format!("Settings file: {}", paths.settings.display())), "{:?}", words_in(&all));
    assert!(has(&all, "Add these lines") && has(&all, "Cancel") && !has(&all, "Remove them"));

    // Control: with the lines already there the panel offers to remove them, not to add.
    let mut present = setup_state(&paths);
    setup_confirmed(&mut present, &paths, NOW).unwrap();
    setup_pressed(&mut present);
    present.panel = Panel::Setup;
    let all = drawn(present);
    assert!(has(&all, "Remove them") && has(&all, "Cancel") && !has(&all, "Add these lines"), "{:?}", words_in(&all));

    // Control: a header file path that cannot be used shows why, the lines not, and no Add button.
    let mut odd = setup_state(&paths);
    odd.paths.header_file = PathBuf::from("/Users/o'neil/buddy-hook-header");
    setup_pressed(&mut odd);
    let all = drawn(odd);
    assert!(!has(&all, "Add these lines") && !has(&all, &lines));
    assert!(words_in(&all).iter().any(|w| w.contains("Nothing was changed")), "{:?}", words_in(&all));
}

#[test]
fn a_refused_install_says_why_and_leaves_no_header_file() {
    let (_dir, paths) = temp_paths(Some("{ not json"));
    let mut s = setup_state(&paths);
    setup_pressed(&mut s);
    let error = setup_confirmed(&mut s, &paths, NOW).expect_err("a settings file that is not JSON is refused");
    assert!(error.contains("not valid JSON"), "{error}");
    assert!(!paths.header_file.exists(), "the header file is removed again");
    assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), "{ not json");
    assert_eq!(s.panel, Panel::Setup, "the panel stays open");
    assert_eq!(s.setup_error.as_deref(), Some(error.as_str()));
    let all = drawn(s);
    assert!(has(&all, &error), "the panel says it in the error's own words: {:?}", words_in(&all));

    // Control: with a header file from an earlier setup, a refused install leaves that one as it was.
    let (_dir, paths) = temp_paths(Some(MINE));
    let mut s = setup_state(&paths);
    setup_confirmed(&mut s, &paths, NOW).unwrap();
    let before = std::fs::read_to_string(&paths.header_file).unwrap();
    std::fs::write(&paths.settings, "{ not json").unwrap();
    assert!(setup_confirmed(&mut s, &paths, "20271231T120001Z").is_err());
    assert_eq!(std::fs::read_to_string(&paths.header_file).unwrap(), before);
}

#[test]
fn removing_puts_the_file_back() {
    let (_dir, paths) = temp_paths(Some(MINE));
    let original = json_of(&paths.settings);
    let mut s = setup_state(&paths);
    setup_confirmed(&mut s, &paths, NOW).unwrap();
    assert_ne!(json_of(&paths.settings), original, "control: it did change");
    assert!(paths.header_file.exists());
    setup_pressed(&mut s);
    removal_confirmed(&mut s, &paths, "20271231T120005Z").expect("removes");
    assert_eq!(json_of(&paths.settings), original);
    assert!(!paths.header_file.exists(), "the header file goes with the lines");
    assert_eq!(s.hooks, Status::Absent);
    assert_eq!(s.panel, Panel::List);
}

#[test]
fn the_listener_is_restarted_with_the_new_token_before_the_settings_change() {
    let (_dir, paths) = temp_paths(Some(MINE));
    let (header, settings) = (paths.header_file.clone(), paths.settings.clone());
    // `restart_listener` is Send, so what it records goes through a Mutex.
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, String, String)>::new()));
    let log_in = log.clone();
    let mut s = setup_state(&paths);
    s.restart_listener = Some(Box::new(move |token| {
        let in_header = std::fs::read_to_string(&header).unwrap_or_default();
        log_in.lock().unwrap().push((token.to_owned(), in_header, std::fs::read_to_string(&settings).unwrap()));
        Ok(())
    }));
    setup_confirmed(&mut s, &paths, NOW).unwrap();
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].1, locust_core::buddy::hook_setup::header_file_text(&log[0].0), "the header file already holds that token");
    assert_eq!(log[0].2, MINE, "the settings had not changed yet");
}

#[test]
fn a_buddy_that_cannot_hear_says_so_in_its_setup_panel() {
    for (said, hooks) in [(true, Status::Absent), (true, Status::Outdated), (true, Status::Present), (false, Status::Present)] {
        let mut s = State::new(BuddySettings::default());
        // Control: the panel says nothing of the kind when it is only opened.
        if said { say_deaf(&mut s, OLD_PORT_TAKEN.to_owned()) } else { setup_pressed(&mut s) }
        assert_eq!(s.panel, Panel::Setup);
        s.hooks = hooks;
        let mut rt = rune::Runtime::new(s, crate::buddy_view::view, SCENE_SIZE, rune::Env::new(true, 1.0));
        rt.frame(0.016);
        assert_eq!(rt.find("buddy-setup-error").is_some(), said, "{:?}", rt.state.hooks);
    }
}

#[test]
fn a_listener_that_will_not_restart_changes_nothing() {
    let (_dir, paths) = temp_paths(Some(MINE));
    let mut s = setup_state(&paths);
    s.restart_listener = Some(Box::new(|_| Err("The buddy could not listen: no room.".to_owned())));
    let error = setup_confirmed(&mut s, &paths, NOW).expect_err("refused");
    assert_eq!(error, "The buddy could not listen: no room.");
    assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), MINE);
    assert!(!paths.header_file.exists() && !paths.backups.exists());
    assert_eq!(s.setup_error.as_deref(), Some(error.as_str()));
}

#[test]
fn a_finish_does_not_pop_while_its_own_app_is_in_front() {
    let run = |front: Option<i32>, owner: Option<i32>, ask: bool| {
        let mut s = new_state();
        on_event(&mut s, fixture(PROMPT), Some(4242), &at_with(T0, front, owner));
        let body = if ask { fixture(PERMISSION) } else { fixture(STOP) };
        on_event(&mut s, body, Some(4242), &at_with(T0 + 61_000, front, owner));
        s
    };
    let s = run(Some(3), Some(3), false);
    assert!(s.bubble.is_none(), "its own app is in front");
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Ready), "the state still changes");
    // Control: another app in front pops.
    assert!(run(Some(9), Some(3), false).bubble.is_some());
    // Control: nothing known about the owner pops.
    assert!(run(Some(3), None, false).bubble.is_some());
    // Control: an ask still pops with its own app in front.
    let s = run(Some(3), Some(3), true);
    assert!(s.bubble.is_some());
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::NeedsYou));

    // Nothing is spoken for the finish that did not pop; control: it is spoken when it pops.
    let speaking = |front: Option<i32>| {
        let mut s = new_state();
        s.settings.speak = true;
        on_event(&mut s, fixture(PROMPT), Some(4242), &at_with(T0, front, Some(3)));
        on_event(&mut s, fixture(STOP), Some(4242), &at_with(T0 + 61_000, front, Some(3))).speak
    };
    assert_eq!(speaking(Some(3)), None);
    assert!(speaking(Some(9)).is_some());
}

#[test]
fn the_setup_panel_says_cloud_sessions_are_not_covered() {
    let mut s = new_state();
    s.panel = Panel::Setup;
    let all = drawn(s);
    assert!(has(&all, "Cloud sessions are not covered: they do not read this file."), "{:?}", words_in(&all));
    // Control: the list does not say it.
    let mut s = new_state();
    s.panel = Panel::List;
    assert!(!has(&drawn(s), "Cloud sessions are not covered: they do not read this file."));
}

#[test]
fn an_ask_with_no_app_to_open_says_where_it_is() {
    let body_of = |s: &State| s.bubble.as_ref().map(|shown| shown.bubble.body.clone()).unwrap();
    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    let first = body_of(&s);
    assert_eq!(first.lines().count(), 1);
    assert!(!open_in_app(&mut s, &key(SESSION), &|_| None, &|_| panic!("no app, nothing to bring forward")));
    let body = body_of(&s);
    assert_eq!(body.lines().nth(1), Some("In /Users/someone/now-coding"), "{body}");
    assert_eq!(body.lines().next(), first.lines().next());
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::NeedsYou));
    // Pressed again, Open is not a dead button: the line is not added twice, and the bubble is opened away.
    assert!(!open_in_app(&mut s, &key(SESSION), &|_| None, &|_| false));
    assert!(s.bubble.is_none());
    // Control: an ask stays asking when opened.
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::NeedsYou));

    // Control: with no pid at all the same line is there.
    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), None, &at(T0, NOON));
    open_in_app(&mut s, &key(SESSION), &|_| panic!("no pid, no walk"), &|_| false);
    assert_eq!(body_of(&s).lines().nth(1), Some("In /Users/someone/now-coding"));

    // Control: an app that comes forward is the one brought forward.
    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    let brought = StdCell::new(None);
    assert!(open_in_app(&mut s, &key(SESSION), &|pid| (pid == 4242).then_some(77), &|pid| {
        brought.set(Some(pid));
        true
    }));
    assert_eq!(brought.get(), Some(77));
    assert!(s.bubble.is_none(), "an ask that was opened has been seen: its bubble goes");

    // Control: a finished session whose app cannot be found keeps its bubble, with where it is, and is not marked seen.
    let mut s = new_state();
    finished_after(&mut s, 61_000);
    assert!(!open_in_app(&mut s, &key(SESSION), &|_| None, &|_| false));
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Ready));
    assert!(body_of(&s).ends_with("In /Users/someone/now-coding"), "{}", body_of(&s));
    // The second press clears the finish.
    open_in_app(&mut s, &key(SESSION), &|_| None, &|_| false);
    assert!(s.bubble.is_none());
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Idle));
    // Control: with no bubble on show (a list row), a failed Open marks it seen as it always did.
    bubble_pressed(&mut s);
    on_event(&mut s, fixture(PROMPT), Some(4242), &at(T0 + 200_000, NOON));
    on_event(&mut s, fixture(STOP), Some(4242), &at(T0 + 300_000, NOON));
    s.bubble = None;
    open_in_app(&mut s, &key(SESSION), &|_| None, &|_| false);
    assert_eq!(state_of(&s, SESSION), Some(BuddyState::Idle));
}

#[test]
fn a_failed_restart_never_leaves_the_buddy_deaf() {
    use std::sync::Mutex;
    let live = Mutex::new("old".to_owned());
    let events = RefCell::new(Vec::<String>::new());
    // The system will not give the port to the new token (but will to the old one).
    let start = |token: &str| {
        events.borrow_mut().push(format!("listen {token}"));
        if token == "new" { Err("The buddy could not listen: no room.".to_owned()) } else { Ok(()) }
    };
    let stop = || events.borrow_mut().push("stopped".to_owned());
    let error = restart_with(&live, "new", &stop, &start).expect_err("the new token could not be bound");
    assert_eq!(*events.borrow(), ["stopped", "listen new", "listen old"], "a listener is back, on the old token");
    assert!(error.contains("could not listen") && error.contains("still listening with its old login token"), "{error}");
    assert!(!error.contains("Nothing was changed"));
    assert_eq!(*live.lock().unwrap(), "old");

    // Control: a restart that works keeps the new token as the live one, and listens once.
    events.borrow_mut().clear();
    assert!(restart_with(&live, "fine", &stop, &start).is_ok());
    assert_eq!(*events.borrow(), ["stopped", "listen fine"]);
    assert_eq!(*live.lock().unwrap(), "fine");

    // Control: when going back fails too, it says so.
    let none = |_: &str| Err("no port".to_owned());
    let error = restart_with(&live, "x", &stop, &none).expect_err("neither binds");
    assert!(error.contains("not listening until it is started again"), "{error}");
}

#[test]
fn a_relative_settings_path_is_refused() {
    let (_dir, mut paths) = temp_paths(Some(MINE));
    let good = paths.settings.clone();
    paths.settings = PathBuf::from("settings.json");
    let mut s = setup_state(&paths);
    let error = setup_confirmed(&mut s, &paths, NOW).expect_err("a relative path is refused");
    assert!(error.contains("no home folder"), "{error}");
    assert!(!paths.header_file.exists() && !Path::new("settings.json").exists());
    s.panel = Panel::Setup;
    let all = drawn(s);
    assert!(has(&all, &error) && !has(&all, "Add these lines"), "{:?}", words_in(&all));
    assert!(removal_confirmed(&mut setup_state(&paths), &paths, NOW).is_err());
    // Control: the same state with a full path installs.
    paths.settings = good;
    assert!(setup_confirmed(&mut setup_state(&paths), &paths, NOW).is_ok());
}

#[test]
fn an_older_read_of_the_settings_cannot_undo_a_press() {
    let (_dir, paths) = temp_paths(Some(MINE));
    let mut s = setup_state(&paths);
    let asked_at = s.hooks_gen;
    setup_confirmed(&mut s, &paths, NOW).unwrap();
    assert!(matches!(s.hooks, Status::Present { .. }));
    // The read that was asked for before the press comes back, saying Absent.
    assert!(!hooks_read_done(&mut s, asked_at, Status::Absent));
    assert!(matches!(s.hooks, Status::Present { .. }), "still present");
    // Control: a read asked for after the press is taken.
    let now_at = s.hooks_gen;
    assert!(hooks_read_done(&mut s, now_at, Status::Absent));
    assert_eq!(s.hooks, Status::Absent);
}

#[test]
fn the_front_app_is_looked_up_only_when_a_finish_pops() {
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = calls.clone();
    let mut s = new_state();
    s.app_lookup = Some(Box::new(move |_| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        (Some(3), Some(3))
    }));
    on_event(&mut s, fixture(PROMPT), Some(4242), &at(T0, NOON));
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0 + 1_000, NOON));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0, "prompts and asks ask nothing");
    assert!(s.bubble.is_some());
    // Control: a long finish looks it up once, and its own app in front keeps the bubble away.
    let mut s2 = new_state();
    let count = calls.clone();
    s2.app_lookup = Some(Box::new(move |_| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        (Some(3), Some(3))
    }));
    finished_after(&mut s2, 61_000);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(s2.bubble.is_none());
}

// ---- start at login ----

use crate::buddy::{LoginSwitch, LOGIN_LABEL};
use locust_core::login_item::{HostLoginItemSettings, LoginItemHost, LoginItemQuery};

/// A login item that records every `set` and holds what it was last given, in place of the LaunchAgent.
#[derive(Default)]
struct FakeLoginHost {
    sets: Rc<RefCell<Vec<bool>>>,
    on: Rc<Cell<bool>>,
}

impl LoginItemHost for FakeLoginHost {
    fn set_login_item_settings(&mut self, open_at_login: bool, _query: Option<&LoginItemQuery>) {
        self.sets.borrow_mut().push(open_at_login);
        self.on.set(open_at_login);
    }
    fn get_login_item_settings(&self, _query: Option<&LoginItemQuery>) -> HostLoginItemSettings {
        HostLoginItemSettings { open_at_login: self.on.get(), status: None }
    }
}

fn login_of(s: &State) -> Option<bool> {
    dot_menu(&s.board, &s.settings, s.login.as_ref().map(LoginSwitch::on), &Status::Absent).into_iter().find(|item| item.id == "login").map(|item| item.checked)
}

#[test]
fn the_buddy_never_adds_itself_at_login() {
    let sets = Rc::new(RefCell::new(Vec::new()));
    let mut s = new_state();
    s.login = Some(LoginSwitch::new(Box::new(FakeLoginHost { sets: sets.clone(), ..FakeLoginHost::default() })));
    // Starting up, and looking at the menu, never set it.
    on_event(&mut s, fixture(PROMPT), Some(4242), &at(T0, NOON));
    assert_eq!(login_of(&s), Some(false));
    assert!(sets.borrow().is_empty(), "{:?}", sets.borrow());

    // Control: the person's own pick sets it once, on, and the menu shows it checked.
    dot_picked(&mut s, "login", None);
    assert_eq!(*sets.borrow(), [true]);
    assert_eq!(login_of(&s), Some(true));
    // Another pick turns it off again.
    dot_picked(&mut s, "login", None);
    assert_eq!(*sets.borrow(), [true, false]);
    assert_eq!(login_of(&s), Some(false));
}

#[test]
fn start_at_login_is_not_offered_from_a_bare_binary() {
    let (board, settings) = (Board::new(), BuddySettings::default());
    let offered = |login: Option<bool>| dot_menu(&board, &settings, login, &Status::Absent).into_iter().find(|item| item.id == "login");
    assert!(offered(None).is_none());
    // Control: from the app it is there, unchecked.
    assert_eq!(offered(Some(false)).map(|item| item.checked), Some(false));
    // And a pick with nothing behind it changes nothing and does not fail.
    let mut s = new_state();
    assert!(s.login.is_none());
    assert_eq!(dot_picked(&mut s, "login", None), DotEffect::Nothing);
    assert_eq!(LOGIN_LABEL, "lol.locust.buddy");
}

#[test]
fn the_buddys_launch_agent_is_its_own_and_carries_no_arguments() {
    let dir = std::env::temp_dir().join(format!("locust-buddy-agent-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let mut agent = crate::buddy::BuddyAgent(crate::os_hosts::LaunchAgent { file: dir.join(format!("{LOGIN_LABEL}.plist")) });
    agent.set_login_item_settings(true, None);
    let plist = std::fs::read_to_string(&agent.0.file).unwrap();
    assert!(plist.contains("<key>RunAtLoad</key><true/>"), "{plist}");
    assert!(plist.contains(&format!("<key>Label</key><string>{LOGIN_LABEL}</string>")), "{plist}");
    assert!(!plist.contains("--background") && plist.matches("<string>").count() == 2, "{plist}");
    assert!(agent.get_login_item_settings(None).open_at_login);
    agent.set_login_item_settings(false, None);
    assert!(!agent.0.file.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_window_has_room_above_the_pet_for_its_hops() {
    // 2 Dec: a hop cut the ghost's head off flat at the window's top edge, the window being the pet's own size.
    let s = new_state();
    let size = overlay_size(&s);
    assert_eq!(size, (PET + 2.0 * PET_SIDE_ROOM, PET + PET_HEADROOM));
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let pet = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(PET_KEY)).expect("the pet");
    assert_eq!(pet.rect, [PET_SIDE_ROOM, PET_HEADROOM, PET, PET], "the pet sits at the bottom, room above it and beside it");
    // With a bubble beside it, the bubble keeps level with the pet's middle (with a desk there, it goes above that:
    // `the_desk_stands_beside_the_buddy_tests`).
    let mut s = pet_alone();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    let size = overlay_size(&s);
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    let pet = all.iter().find(|e| e.key.as_deref() == Some(PET_KEY)).expect("the pet");
    let open = all.iter().find(|e| e.key.as_deref() == Some("buddy-open")).expect("the bubble's Open");
    let (pet_mid, open_mid) = (pet.rect[1] + pet.rect[3] / 2.0, open.rect[1] + open.rect[3] / 2.0);
    assert!((pet_mid - open_mid).abs() < 1.0, "pet middle {pet_mid}, the bubble's Open {open_mid}");
}

/// Steps the running helper's poll parts from `from_ms` for `span_ms`: what the pet does, then its rig.
fn live(rt: &mut rune::Runtime<State>, from_ms: u64, span_ms: u64) -> Vec<(u64, f64)> {
    let mut tx = rune::Tx::default();
    let mut lifts = Vec::new();
    for ms in (from_ms..from_ms + span_ms).step_by(33) {
        rt.frame(1.0 / 30.0);
        let again = step_play(&mut rt.state, ms);
        rt.state.now_ms = ms;
        if step_ghost(&mut rt.state, (ms - T0) as f64 / 1000.0, &mut tx) | again {
            rt.update(|_, _| {});
        }
        lifts.push((ms, rt.state.bot_stage.drawn_pose(GHOST_SLOT).map_or(0.0, |p| p.y)));
    }
    lifts
}

fn face_key(rt: &rune::Runtime<State>) -> String {
    rt.state.bot_stage.face_key(GHOST_SLOT).expect("a ghost")
}

fn ghost_at(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), SCENE_SIZE, rune::Env::new(true, 1.0));
    rt.state.now_ms = T0;
    rt.frame(0.0);
    rt
}

fn hearts_drawn(rt: &rune::Runtime<State>) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some("buddy-hearts"))
}

#[test]
fn two_quick_clicks_pet_the_ghost_with_hearts_and_open_nothing() {
    let mut rt = ghost_at(new_state());
    live(&mut rt, T0, 300);
    pet_clicked_at(&mut rt.state, T0 + 300);
    pet_clicked_at(&mut rt.state, T0 + 450);
    live(&mut rt, T0 + 450, 300);
    assert!(face_key(&rt).ends_with(":squeeze"), "{}", face_key(&rt));
    live(&mut rt, T0 + 750, 300);
    assert!(face_key(&rt).starts_with("act:") && !face_key(&rt).ends_with(":squeeze"), "{}", face_key(&rt));
    assert!(hearts_drawn(&rt));
    assert_eq!(rt.state.panel, Panel::None);
    live(&mut rt, T0 + 1_050, 3_000);
    assert_eq!(face_key(&rt), "idle", "then its everyday face again");
    assert!(!hearts_drawn(&rt));
    assert_eq!(rt.state.panel, Panel::None);
    // Control: one click opens the list and sends no hearts.
    pet_clicked_at(&mut rt.state, T0 + 6_000);
    live(&mut rt, T0 + 6_000, 600);
    assert_eq!((rt.state.panel, hearts_drawn(&rt)), (Panel::List, false));
}

#[test]
fn the_fourth_pat_flips_it_off_the_ground_and_a_stuck_ghost_still_answers() {
    let highest = |lifts: Vec<(u64, f64)>| lifts.into_iter().map(|(_, y)| y).fold(0.0, f64::min);
    let mut rt = ghost_at(new_state());
    pet_clicked_at(&mut rt.state, T0);
    let mut ms = T0 + 100;
    for _ in 0..4 {
        pet_clicked_at(&mut rt.state, ms);
        live(&mut rt, ms, 330);
        ms += 330;
    }
    // Head over heels, once: upside down on the way, and the right way up again after.
    let (mut lift, mut furthest) = (0.0_f64, 0.0_f64);
    for step in 0..55 {
        lift = lift.min(highest(live(&mut rt, ms + step * 33, 33)));
        furthest = furthest.max(rt.state.bot_stage.drawn_pose(GHOST_SLOT).expect("a ghost").roll.abs());
    }
    assert!(lift < -10.0, "the flip lifted it only {lift}");
    assert!(furthest > 1.7 * std::f64::consts::PI, "it turned only {furthest} radians");
    let after = rt.state.bot_stage.drawn_pose(GHOST_SLOT).expect("a ghost").roll;
    assert!(after.abs() < 0.3, "it ended tipped by {after}");
    // A stuck ghost is motionless, but not to a pat.
    let mut s = new_state();
    on_event(&mut s, fixture(PROMPT), None, &at(T0, NOON));
    on_event(&mut s, json!({ "session_id": SESSION, "cwd": "/a", "hook_event_name": "StopFailure", "error": "rate_limit" }), None, &at(T0, NOON));
    s.pet_since = (BuddyState::Blocked, T0);
    let mut rt = ghost_at(s);
    assert!(rt.state.ghost_still());
    pet_clicked_at(&mut rt.state, T0);
    pet_clicked_at(&mut rt.state, T0 + 100);
    live(&mut rt, T0 + 100, 700);
    assert!(face_key(&rt).starts_with("act:"));
    live(&mut rt, T0 + 800, 3_000);
    assert_eq!((face_key(&rt).as_str(), rt.state.ghost_still()), ("blocked", true), "and it is stuck again after");
}

#[test]
fn a_dozing_ghost_costs_nothing_and_wakes_when_you_are_back() {
    let mut s = new_state();
    s.idle_ms = || Some(10 * 60_000);
    let mut rt = ghost_at(s);
    live(&mut rt, T0, 8_000);
    assert!(face_key(&rt).ends_with(":doze"), "{}", face_key(&rt));
    let (wakes, paints) = (rt.state.bot_stage.wake_count(), rt.state.bot_stage.body_warps(GHOST_SLOT));
    live(&mut rt, T0 + 8_000, 10_000);
    assert_eq!((rt.state.bot_stage.wake_count(), rt.state.bot_stage.body_warps(GHOST_SLOT)), (wakes, paints), "asleep, its rig asks for no frame");
    rt.state.idle_ms = || Some(0);
    live(&mut rt, T0 + 18_000, 400);
    assert!(face_key(&rt).ends_with(":back"), "{}", face_key(&rt));
    // Control: with less motion asked for it keeps its resting face, and nobody looks whether you are there.
    let mut s = new_state();
    s.idle_ms = || Some(10 * 60_000);
    s.reduced_motion.set(true);
    step_play(&mut s, T0);
    assert_eq!((s.play.face(T0), next_wake_ms(&s, T0)), (None, None));
}

#[test]
fn a_pet_from_a_sheet_waves_when_petted_and_goes_back_to_work() {
    let mut s = new_state();
    s.sheet = PetSheet::Ready { cells: HashMap::new(), rows: 9, tweens: 1 };
    on_event(&mut s, fixture(PROMPT), None, &at(T0, NOON));
    s.pet_since = (BuddyState::Working, T0);
    s.now_ms = T0;
    let shown = |s: &State| s.drawn_cell().expect("a pet").shown;
    pet_clicked_at(&mut s, T0);
    pet_clicked_at(&mut s, T0 + 100);
    assert_eq!(shown(&s), PetState::Waving);
    assert!(next_wake_ms(&s, T0 + 100).is_some_and(|next| next <= T0 + 100 + GHOST_STEP_MS));
    s.now_ms = T0 + 5_000;
    step_play(&mut s, T0 + 5_000);
    assert_eq!(shown(&s), PetState::Running);
}

fn open_worker_window(wake: Waker) -> Box<rune::Runtime<State>> {
    let mut s = new_state();
    on_event(&mut s, fixture(PERMISSION), Some(4242), &at(T0, NOON));
    s.hooks_job.set_waker(wake);
    let mut rt = Box::new(rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx),
        SCENE_SIZE, rune::Env::new(true, 1.0)));
    for _ in 0..5 { rt.frame(0.05); }
    rt
}

// Buddy is Native-only. Its Open does not wait on the app's chat-file scan
// or on opening the owning program. A new hook still appears on the overlay
// while it waits; the old Open cannot dismiss the new ask.
#[test]
fn job216_buddy_open_waits_on_a_worker_once_and_leaves_the_new_ask() {
    use std::sync::mpsc;
    for new_ask in [false, true] {
        let (entered, calls) = mpsc::channel();
        let release = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let wait = release.clone();
        let here = std::thread::current().id();
        TEST_OPEN_SESSION.with(|slot| *slot.borrow_mut() = Some(Arc::new(move |id, pid| {
            let worker = std::thread::current().id();
            entered.send((id.to_owned(), pid, worker)).unwrap();
            if worker != here {
                let (lock, cv) = &*wait;
                let released = cv.wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(30), |go| !*go).unwrap();
                assert!(*released.0, "release the session lookup");
            }
            true
        })));
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) { TEST_OPEN_SESSION.with(|slot| { slot.borrow_mut().take(); }); }
        }
        let _reset = Reset;
        let (wake, woke) = mpsc::channel();
        let mut rt = open_worker_window(Arc::new(move || { let _ = wake.send(()); }));
        let click = |rt: &mut rune::Runtime<State>| {
            let (x,y) = rt.find("buddy-open").expect("the real Open in the bubble");
            rt.pointer_down(x,y);
            rt.pointer_up(x,y);
            rt.frame(0.05);
        };
        click(&mut rt);
        let (id,pid,worker) = calls.recv_timeout(Duration::from_secs(30)).expect("the real Open asks for its session");
        assert_eq!((id.as_str(),pid), (SESSION,4242));
        assert_ne!(worker, here, "the session lookup leaves the overlay thread");
        assert!(rt.find("buddy-open").is_some(), "the original bubble stays until the answer");
        click(&mut rt);
        if new_ask {
            // A different ask in the same session uses Claude's existing event
            // path; the new text already paints before the old Open answers.
            let mut next = fixture(PERMISSION);
            next["tool_input"]["command"] = json!("another command");
            rt.update(|s, _| {
                on_event(s, next, Some(4242), &at(T0 + 1000, NOON));
            });
            rt.frame(0.05);
            assert!(rt.state.bubble.as_ref().is_some_and(|b| b.bubble.body.contains("another command")));
            assert!(words_in(&rt.elements()).iter().any(|w| w.contains("another command")));
        }
        while woke.try_recv().is_ok() {}
        let (lock, cv) = &*release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
        let limit = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            rt.update_if(|s, tx| poll(s, 0.3, tx));
            rt.frame(0.05);
            if rt.state.open_jobs.is_empty() { break; }
            woke.recv_timeout(limit.saturating_duration_since(std::time::Instant::now())).expect("the Open answers by wake");
        }
        assert!(calls.try_recv().is_err(), "the held button did not start a second lookup");
        if new_ask {
            assert!(rt.state.bubble.as_ref().is_some_and(|b| b.bubble.body.contains("another command")),
                "the previous Open must not dismiss the new ask");
            assert!(rt.find("buddy-open").is_some());
        } else {
            assert!(rt.state.bubble.is_none(), "successful Open dismisses only its own bubble");
            assert!(rt.find("buddy-open").is_none());
        }
    }
}

// The Buddy is a separate Native overlay, not an Electron screen. Its own
// Add/Remove confirmation runs a transaction of the header, listener and
// settings. The real button remains mounted while the accepted job waits.
#[test]
fn job217_setup_buttons_hold_one_worker_and_quit_waits_for_its_receipt() {
    use std::sync::{Arc,mpsc};
    use std::time::{Duration,Instant};
    for add in [true,false] {
        let (_dir,paths)=temp_paths(Some(MINE));
        let mut s=setup_state(&paths);
        if !add { setup_confirmed(&mut s,&paths,NOW).unwrap(); }
        setup_pressed(&mut s);
        let before=std::fs::read(&paths.settings).unwrap();
        let (wake,woke)=mpsc::channel();
        s.setup_job.set_waker(Arc::new(move||{let _=wake.send(());}));
        let (entered,began)=mpsc::channel();
        let (release,held)=mpsc::channel();
        let main=std::thread::current().id();
        s.setup_hold=Some(Box::new(move||{
            let worker=std::thread::current().id();
            entered.send(worker).unwrap();
            if worker!=main { held.recv_timeout(Duration::from_secs(30)).expect("release Buddy setup"); }
        }));
        let mut rt=Box::new(rune::Runtime::new(s,crate::buddy_view::view,SCENE_SIZE,rune::Env::new(true,1.0)));
        for _ in 0..12 {rt.frame(0.016);}
        let button=if add {"buddy-setup-add"} else {"buddy-setup-remove"};
        let (x,y)=rt.find(button).expect("actual setup action");
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert_ne!(began.recv_timeout(Duration::from_secs(30)).expect("worker starts"),main);
        let all=rt.elements();
        assert!(has(&all,if add {"Saving…"} else {"Removing…"}));
        assert_eq!(std::fs::read(&paths.settings).unwrap(),before);
        rt.update(|s,_|s.setup_hold=Some(Box::new(||panic!("second write"))));
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert!(rt.state.setup_hold.is_some());
        // An already captured handler can be dispatched before the next
        // disabled drawing; the action itself must also reject a repeat.
        rt.update(|s,_|request_setup(s,add));
        assert!(rt.state.setup_hold.is_some(),"an already captured Add/Remove handler cannot replace the accepted worker");
        let (x,y)=rt.find("buddy-setup-cancel").expect("Cancel stays in view");
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert_eq!(rt.state.panel,Panel::Setup);
        rt.update(|s,_|back_pressed(s));
        assert_eq!(rt.state.panel,Panel::Setup,"an already captured Cancel handler also waits");
        rt.update(|s,_|{
            s.setup_hold=None;
            assert_eq!(dot_picked(s,"quit",None),DotEffect::Nothing,"the real menu Quit cannot interrupt an accepted transaction");
        });
        // The overlay continues to draw, and an old hook result cannot
        // replace the newly accepted action while the transaction waits.
        rt.update(|s,_|{let old=s.hooks_gen-1; assert!(!hooks_read_done(s,old,Status::Absent));});
        rt.frame(0.016);
        while woke.try_recv().is_ok(){}
        release.send(()).unwrap();
        let until=Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,_|poll_setup(s));
            rt.frame(0.016);
            if !rt.state.setup_busy {break;}
            woke.recv_timeout(until.saturating_duration_since(Instant::now())).expect("setup receipt wakes the overlay");
        }
        assert!(rt.state.quit_after_setup);
        assert_eq!(dot_picked(&mut rt.state,"quit",None),DotEffect::Quit);
        assert_eq!(rt.state.panel,Panel::List);
        assert!(rt.state.setup_error.is_none());
        assert_eq!(paths.header_file.exists(),add);
        assert_ne!(std::fs::read(&paths.settings).unwrap(),before);
        assert!(if add {matches!(rt.state.hooks,Status::Present{..})} else {rt.state.hooks==Status::Absent});
    }
}

// The windowless app's OS quit hook uses this fence too; no overlay poll is
// needed to finish a begun write before the process tears down its listener.
#[test]
fn job217_os_quit_does_not_cut_a_buddy_settings_write_or_start_a_late_one() {
    use std::sync::mpsc;
    use std::time::Duration;
    let (_dir,paths)=temp_paths(Some(MINE));
    let mut s=setup_state(&paths);
    let (start,began)=mpsc::channel();
    let (release,held)=mpsc::channel();
    s.setup_hold=Some(Box::new(move||{start.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();}));
    add_pressed(&mut s);
    began.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(s.setup_gate.try_lock().is_err(),"begun setup owns the quit fence");
    let gate=s.setup_gate.clone();
    let (done,ended)=mpsc::channel();
    let quit=std::thread::spawn(move||{close_setup_gate(&gate);done.send(()).unwrap();});
    assert!(ended.try_recv().is_err());
    release.send(()).unwrap();
    ended.recv_timeout(Duration::from_secs(30)).expect("quit waited through the write");
    quit.join().unwrap();
    assert!(paths.header_file.exists());
    let before=std::fs::read(&paths.settings).unwrap();
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while s.setup_busy {poll_setup(&mut s);assert!(std::time::Instant::now()<until);std::thread::yield_now();}
    remove_pressed(&mut s);
    while s.setup_busy {poll_setup(&mut s);assert!(std::time::Instant::now()<until);std::thread::yield_now();}
    assert_eq!(s.setup_error.as_deref(),Some("Locust Buddy is closing. Nothing was changed."));
    assert_eq!(std::fs::read(&paths.settings).unwrap(),before);
    assert!(paths.header_file.exists(),"late removal is not begun after the OS quit");
}

// Native-only Buddy: a failed application lookup says where the session is
// rather than dismissing it as though its application had come forward.
#[test]
fn job218_0c_buddy_open_worker_panics_without_dismissing_its_bubble() {
    let (wake, woke) = std::sync::mpsc::channel();
    TEST_OPEN_SESSION.with(|slot| *slot.borrow_mut() = Some(Arc::new(|_, _| panic!("fixture lookup failed"))));
    struct Reset;
    impl Drop for Reset { fn drop(&mut self) { TEST_OPEN_SESSION.with(|slot| { slot.borrow_mut().take(); }); } }
    let _reset = Reset;
    let mut rt = open_worker_window(Arc::new(move || { let _ = wake.send(()); }));
    let expected = format!("In {}", rt.state.board.get(&key(SESSION)).unwrap().folder.display());
    let (x, y) = rt.find("buddy-open").expect("the offered Open");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.05);
    let limit = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx| poll(s,0.3,tx));
        rt.frame(0.05);
        if rt.state.open_jobs.is_empty() { break; }
        woke.recv_timeout(limit.saturating_duration_since(std::time::Instant::now())).expect("the failed lookup still answers by wake");
    }
    assert!(rt.find("buddy-open").is_some(), "a failed lookup does not dismiss the Open bubble");
    assert!(words_in(&rt.elements()).iter().any(|w| w.contains(&expected)), "the failed Open says where this session is");
}

// Two different events may have the same millisecond (the hook listener's
// clock resolution). A changed ask is itself evidence that the old Open
// no longer owns the displayed bubble, even when the state/time agree.
#[test]
fn job218_0c_buddy_open_same_millisecond_new_ask_is_not_dismissed() {
    use std::sync::mpsc;
    let (wake,woke)=mpsc::channel();
    let (entered,began)=mpsc::channel();
    let (release,held)=mpsc::channel();
    let held=Mutex::new(held);
    TEST_OPEN_SESSION.with(|slot| *slot.borrow_mut()=Some(Arc::new(move|_,_| {
        entered.send(()).unwrap();
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("release the old Open");
        true
    })));
    struct Reset;
    impl Drop for Reset { fn drop(&mut self) { TEST_OPEN_SESSION.with(|slot| { slot.borrow_mut().take(); }); } }
    let _reset=Reset;
    let mut rt=open_worker_window(Arc::new(move||{let _=wake.send(());}));
    let original=rt.state.board.get(&key(SESSION)).unwrap().clone();
    let (x,y)=rt.find("buddy-open").expect("real Open");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);
    began.recv_timeout(Duration::from_secs(30)).unwrap();
    let mut next=fixture(PERMISSION);
    next["tool_input"]["command"]=json!("a different command");
    rt.update(|s,_| { on_event(s,next,Some(4242),&at(T0,NOON)); });
    rt.frame(0.05);
    let current=rt.state.board.get(&key(SESSION)).unwrap();
    assert_eq!((current.state,current.since_ms,current.pid,current.folder.clone(),current.turn_began_ms),
        (original.state,original.since_ms,original.pid,original.folder,original.turn_began_ms));
    assert_ne!(current.ask,original.ask);
    assert!(words_in(&rt.elements()).iter().any(|w|w.contains("a different command")));
    release.send(()).unwrap();
    let limit=std::time::Instant::now()+Duration::from_secs(30);
    loop {
        rt.update_if(|s,tx|poll(s,0.3,tx));rt.frame(0.05);
        if rt.state.open_jobs.is_empty(){break;}
        woke.recv_timeout(limit.saturating_duration_since(std::time::Instant::now())).expect("the old Open answers by wake");
    }
    assert!(rt.find("buddy-open").is_some(),"the new ask still offers its own Open");
    assert!(words_in(&rt.elements()).iter().any(|w|w.contains("a different command")),"the old answer cannot dismiss the new ask");
}

/// The listener goes to the worker with each settings change and comes back with its answer, refused or not: without it
/// the next Add would write a new token that nothing listens for.
#[test]
fn the_listener_is_kept_for_the_next_settings_change_after_one_refused_and_one_done() {
    let (_dir, paths) = temp_paths(Some(MINE));
    let mut s = setup_state(&paths);
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    s.restart_listener = Some(Box::new(move |_| {
        if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 { Err("The buddy could not listen: no room.".to_owned()) } else { Ok(()) }
    }));
    for (press, refused) in [(1, true), (2, false)] {
        request_setup(&mut s, true);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while s.setup_busy {
            poll_setup(&mut s);
            assert!(std::time::Instant::now() < until, "the settings change never answered");
            std::thread::yield_now();
        }
        assert_eq!(s.setup_error.is_some(), refused, "{:?}", s.setup_error);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), press);
        assert!(s.restart_listener.is_some(), "press {press} gave the listener back");
    }
}

#[test]
fn job251_a_held_pid_receipt_cannot_end_a_new_hook_in_the_same_millisecond(){
    use locust_core::process_identity::Observation;
    let mut s=new_state();
    on_event(&mut s,fixture(PROMPT),Some(4242),&at(T0,NOON));
    let old=s.board.rows()[0];
    let old_key=(old.key.clone(),4242,old.process_visit);
    let lost=Facts{alive:HashMap::from([(old_key,Observation::Gone)]),modified:HashMap::new()};
    // A new genuine hook arrives before that worker's old answer. Its
    // millisecond is identical, but its process visit is not.
    on_event(&mut s,fixture(PROMPT),Some(4242),&at(T0,NOON));
    assert!(!apply_sweep(&mut s,T0,&lost));
    assert!(s.board.get(&key(SESSION)).is_some());
    let row=s.board.rows()[0];
    let current=(row.key.clone(),4242,row.process_visit);
    let unreadable=Facts{alive:HashMap::from([(current.clone(),Observation::Unknown)]),modified:HashMap::new()};
    assert!(!apply_sweep(&mut s,T0,&unreadable));
    assert!(s.board.get(&key(SESSION)).is_some());
    let ended=Facts{alive:HashMap::from([(current,Observation::Gone)]),modified:HashMap::new()};
    assert!(apply_sweep(&mut s,T0,&ended));
    assert!(s.board.get(&key(SESSION)).is_none());
}
