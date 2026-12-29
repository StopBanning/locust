// Electron 0.883.1: apps/desktop/src/renderer/src/room-absent-is-a-line.test.tsx.
// Each case renders the same room surface selected by the app in main.rs.
use super::*;

const NAMES: [&str; 8] = ["Wren", "Booty", "Gem", "Fen", "Otto", "Pike", "Dell", "Ember"];
const CAP: &str = "Up to 8 missions can run at once.";
const CAP_LONG: &str = "Up to 8 missions can run at once. Wait for one to finish or stop it first.";
const ABSENT: &str = "room-post-absent-post_1";
const REFUSED: &str = "room-post-refused-post_1";
const GRID: &str = "room-post-answers-post_1";
const LIST: &str = "room-post-answers-list-post_1";

fn room(started: usize, content: &str) -> (PublicRoom, Vec<Teammate>, HashMap<String, RoomTranscriptView>) {
    let roster: Vec<_> = NAMES.iter().enumerate().map(|(i, name)| tm(&format!("tm_{i}"), name)).collect();
    let room = PublicRoom {
        room_id: "room_standup".into(),
        name: "Standup".into(),
        teammate_ids: roster.iter().map(|t| t.id.clone()).collect(),
        created_at: "2026-09-05T05:00:00.000Z".into(),
        posts: vec![RoomPost {
            post_id: "post_1".into(),
            text: "Say your word".into(),
            at: "2026-09-05T05:00:00.000Z".into(),
            missions: (0..started).map(|i| (format!("tm_{i}"), format!("m_{i}"))).collect(),
            queued: Vec::new(),
            starting: Vec::new(),
            refused: BTreeMap::new(),
            to: Vec::new(),
        }],
        tasks: Vec::new(),
    };
    let replies = (0..started).map(|i| (format!("m_{i}"), tr(content, "completed"))).collect();
    (room, roster, replies)
}

fn render_room(
    room: PublicRoom,
    roster: Vec<Teammate>,
    replies: HashMap<String, RoomTranscriptView>,
    side_by_side: bool,
) -> Runtime<State> {
    let mut s = State::default();
    s.teammates = roster;
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::Room(room.room_id.clone());
    s.rooms.rooms = vec![room];
    s.rooms.transcripts = replies;
    s.rooms.answer_clock_ms = Some(1788584400000); // 2026-09-05 05:00 UTC.
    s.rooms.side_by_side = side_by_side;
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1215., 1220.), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn with_refusals(started: usize, refused: &[(usize, &str)]) -> Runtime<State> {
    let (mut room, roster, replies) = room(started, "ALMANAC");
    room.posts[0].refused = refused.iter().map(|&(i, reason)| (format!("tm_{i}"), reason.into())).collect();
    render_room(room, roster, replies, false)
}

fn screen(started: usize) -> Runtime<State> {
    with_refusals(started, &[])
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn cards(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key)
        .filter(|key| key.starts_with("room-answer-post_1-tm_")).collect()
}

fn task(id: &str, state: &str) -> RoomTask {
    RoomTask {
        task_id: id.into(), text: "Map v2 to v3 payloads".into(), owner_id: None,
        state: state.into(), mission_id: None, handed_by: None, handed_without_note: false,
        at: "2026-09-05T05:00:00.000Z".into(),
    }
}

fn with_tasks(tasks: Vec<RoomTask>) -> Runtime<State> {
    let (mut room, mut roster, replies) = room(0, "");
    room.teammate_ids.truncate(1);
    roster.truncate(1);
    room.posts.clear();
    room.tasks = tasks;
    render_room(room, roster, replies, false)
}

fn keyed_text(rt: &Runtime<State>, key: &str) -> String {
    job107_item(rt, key).text.unwrap_or_else(|| panic!("no rendered text for {key}"))
}

// case: renders at all, with a card for everyone who did answer
// room-absent-is-a-line.test.tsx:88–94.
#[test]
fn renders_a_real_answer_card_for_everyone_who_answered() {
    let rt = screen(4);
    assert_eq!(cards(&rt).len(), 4, "cards for the four actual answers");
    assert!(texts(&rt).iter().any(|s| s == "ALMANAC"));
}

// case: gets no answer card, because there is no answer in it
// room-absent-is-a-line.test.tsx:96–103.
#[test]
fn no_empty_answer_cards_for_people_not_asked() {
    let rt = screen(4);
    assert_eq!(cards(&rt), ["room-answer-post_1-tm_0", "room-answer-post_1-tm_1", "room-answer-post_1-tm_2", "room-answer-post_1-tm_3"]);
    assert!(!texts(&rt).iter().any(|s| s.contains("did not start")));
}

// case: is one line naming everyone it missed
// room-absent-is-a-line.test.tsx:105–109.
#[test]
fn one_drawn_line_names_everyone_the_post_missed() {
    let rt = screen(4);
    assert_eq!(keyed_text(&rt, ABSENT), "Otto, Pike, Dell and Ember were not asked.");
    assert_eq!(rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(ABSENT)).count(), 1);
}

// case: says nothing when the post reached everyone
// room-absent-is-a-line.test.tsx:111–115.
#[test]
fn no_absent_line_when_everyone_answered() {
    let rt = screen(NAMES.len());
    assert_eq!(cards(&rt).len(), NAMES.len());
    assert!(rt.find(ABSENT).is_none());
    assert!(!texts(&rt).iter().any(|s| s.contains("not asked")));
}

// case: carries the host’s own recorded reason
// room-absent-is-a-line.test.tsx:117–131; RoomScreen.tsx:993–999.
#[test]
fn the_drawn_line_carries_the_hosts_recorded_cap_even_below_the_cap() {
    let (mut room, mut roster, replies) = room(4, "ALMANAC");
    room.teammate_ids.truncate(5);
    roster.truncate(5);
    room.posts[0].refused.insert("tm_4".into(), CAP_LONG.into());
    let rt = render_room(room, roster, replies, false);
    assert_eq!(keyed_text(&rt, ABSENT), "Otto was not asked — up to 8 missions can run at once. Wait for one to finish or stop it first.");
}

// case: says one reason once, not once per person
// room-absent-is-a-line.test.tsx:133–142.
#[test]
fn the_absent_line_groups_all_names_sharing_one_recorded_reason() {
    let rt = with_refusals(5, &[(5, CAP), (6, CAP), (7, CAP)]);
    let line = keyed_text(&rt, ABSENT);
    assert_eq!(line, "Pike, Dell and Ember were not asked — up to 8 missions can run at once.");
    assert_eq!(line.matches("up to 8").count(), 1);
}

// case: keeps different reasons apart, and says less when it has none
// room-absent-is-a-line.test.tsx:144–154.
#[test]
fn absent_line_keeps_refused_people_apart_from_the_ones_without_a_reason() {
    let (mut room, mut roster, replies) = room(4, "ALMANAC");
    room.teammate_ids.truncate(6);
    roster.truncate(6);
    room.posts[0].refused.insert("tm_4".into(), CAP.into());
    let rt = render_room(room, roster, replies, false);
    assert_eq!(keyed_text(&rt, ABSENT), "Otto was not asked — up to 8 missions can run at once. Pike was not asked.");
    assert_eq!(absent_line(&[]), None);
}

// case: joins names the way a person would
// room-absent-is-a-line.test.tsx:156–160.
#[test]
fn absent_line_joins_one_two_and_three_names_without_an_extra_comma() {
    for (missed, expected) in [
        (1, "Otto was not asked."),
        (2, "Otto and Pike were not asked."),
        (3, "Otto, Pike and Ash were not asked."),
    ] {
        let (mut room, mut roster, replies) = room(4, "ALMANAC");
        room.teammate_ids.truncate(4 + missed);
        roster[6].name = "Ash".into();
        roster.truncate(4 + missed);
        let rt = render_room(room, roster, replies, false);
        assert_eq!(keyed_text(&rt, ABSENT), expected);
    }
}

// case: says one reason once, however many people it turned away
// room-absent-is-a-line.test.tsx:162–176.
#[test]
fn the_refusal_notice_does_not_repeat_a_shared_reason() {
    let rt = with_refusals(4, &[(4, CAP_LONG), (5, CAP_LONG)]);
    let line = keyed_text(&rt, REFUSED);
    assert_eq!(line, format!("Otto, Pike: {CAP_LONG}"));
    assert_eq!(line.matches("Up to 8").count(), 1);
}

// case: keeps different reasons apart
// room-absent-is-a-line.test.tsx:178–184.
#[test]
fn the_refusal_notice_keeps_different_host_reasons_apart() {
    let rt = with_refusals(4, &[(4, CAP), (5, "No longer on the roster.")]);
    assert_eq!(keyed_text(&rt, REFUSED), "Otto: Up to 8 missions can run at once. · Pike: No longer on the roster.");
}

// case: says nothing when nobody was refused
// room-absent-is-a-line.test.tsx:186–188.
#[test]
fn there_is_no_refusal_notice_without_a_refusal() {
    let rt = screen(4);
    assert!(rt.find(REFUSED).is_none());
    assert!(rt.find(ABSENT).is_some(), "being absent is not a refusal");
    assert_eq!(refusal_notice(&[]), None);
}

// case: lays six or fewer answers out as a grid
// room-absent-is-a-line.test.tsx:201–204. Current CSS stacks this variant by default.
#[test]
fn three_and_six_drawn_answers_use_the_ordinary_variant() {
    for started in [3, 6] {
        let rt = screen(started);
        assert_eq!(cards(&rt).len(), started);
        assert!(rt.presented(GRID).is_some(), "{started} answers must use the ordinary variant");
        assert!(rt.presented(LIST).is_none());
    }
}

// case: switches to a list past that
// room-absent-is-a-line.test.tsx:206–208; RoomScreen.tsx:1212; shell.css:4326–4344.
#[test]
fn the_seventh_answer_switches_to_the_list_variant() {
    let rt = screen(7);
    assert_eq!(cards(&rt).len(), 7);
    assert!(rt.presented(LIST).is_some(), "seven drawn replies use the list variant");
    assert!(rt.presented(GRID).is_none());
    let (room, roster, replies) = room(7, "ALMANAC");
    let columns = render_room(room, roster, replies, true);
    assert!(columns.presented("room-post-answers-columns-post_1").is_some(), "the explicit columns preference still works above six");
}

// case: counts what is drawn, not who is in the room
// room-absent-is-a-line.test.tsx:210–216.
#[test]
fn five_answers_from_eight_members_stay_in_the_ordinary_variant() {
    let rt = screen(5);
    assert_eq!(cards(&rt).len(), 5);
    assert!(rt.presented(GRID).is_some());
    assert!(rt.presented(LIST).is_none());
}

// case: renders the whole answer, with nothing to open
// room-absent-is-a-line.test.tsx:225–260.
#[test]
fn a_long_answer_does_not_fold_or_drop_its_last_paragraph() {
    let (room, roster, replies) = room(1, "First paragraph.\nSecond paragraph.\nThird paragraph.");
    let rt = render_room(room, roster, replies, false);
    let words = texts(&rt).join(" ");
    for paragraph in ["First paragraph.", "Second paragraph.", "Third paragraph."] {
        assert!(words.contains(paragraph), "the room shows {paragraph} without expanding");
    }
    assert!(!words.contains("Show the rest"));
}

// case: leaves a short answer alone
// room-absent-is-a-line.test.tsx:262–264.
#[test]
fn a_short_answer_does_not_have_a_show_the_rest_control() {
    let rt = screen(1);
    let words = texts(&rt);
    assert!(words.iter().any(|s| s == "ALMANAC"));
    assert!(!words.iter().any(|s| s == "Show the rest"));
}

// case: draws a step, not a tagged row
// room-absent-is-a-line.test.tsx:310–317.
#[test]
fn a_done_task_is_a_step_with_a_tick_not_a_state_tag() {
    let rt = with_tasks(vec![task("t1", "done")]);
    assert!(rt.presented("room-task-t1").is_some());
    let marker = job107_item(&rt, "room-task-marker-t1");
    assert_eq!((marker.text.as_deref(), marker.label.as_deref()), (Some("✓"), Some("done")));
    assert!(!texts(&rt).iter().any(|s| matches!(s.as_str(), "IN HAND" | "DONE")));
}

// case: counts the way the plan counts, so two lists do not use two phrasings
// room-absent-is-a-line.test.tsx:319–323.
#[test]
fn a_room_board_counts_like_a_plan_not_an_open_status_rollup() {
    let rt = with_tasks(vec![task("t1", "done"), task("t2", "open")]);
    let words = texts(&rt);
    assert!(words.iter().any(|s| s == "TASKS · 1 of 2 done"), "board header counts only done tasks");
    assert!(!words.iter().any(|s| s.contains("open ·")));
}

// case: still says the state for a reader who cannot see the marker
// room-absent-is-a-line.test.tsx:325–327.
#[test]
fn the_in_hand_task_marker_has_an_accessible_state() {
    let rt = with_tasks(vec![task("t1", "in-hand")]);
    let tree = rt.accessibility_tree();
    let marker = tree.nodes.iter().find(|(_, n)| n.author_id() == Some("room-task-marker-t1")).expect("marker in the accessibility tree");
    assert_eq!(marker.1.label(), Some("in hand"));
}

// case: offers its actions through one control, not four
// room-absent-is-a-line.test.tsx:329–348; RoomScreen.tsx:1422–1491.
#[test]
fn one_named_task_button_opens_the_real_menu() {
    let mut rt = with_tasks(vec![task("t1", "open")]);
    assert!(rt.find("room-task-menu-t1").is_none());
    let words = texts(&rt);
    for hidden in ["Assign", "Remove", "Reopen", "Mark done", "Assign to Wren"] {
        assert!(!words.iter().any(|s| s == hidden), "{hidden} should not be an always-present control");
    }
    let tree = rt.accessibility_tree();
    let node = &tree.nodes.iter().find(|(_, n)| n.author_id() == Some("room-task-actions-t1")).expect("named task control").1;
    assert_eq!(node.label(), Some("Actions for Map v2 to v3 payloads"));
    assert_eq!(node.has_popup(), Some(rune::accesskit::HasPopup::Menu));
    assert_eq!(node.is_expanded(), Some(false));
    job107_press(&mut rt, "room-task-actions-t1");
    let menu = job107_item(&rt, "room-task-menu-t1");
    assert_eq!(menu.role, "menu", "one button opens a menu, not inline actions");
    let choices: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitem" && e.path.starts_with(&menu.path))
        .filter_map(|e| e.label).collect();
    assert_eq!(choices, ["Mark done", "Assign to Wren", "Take it off the board"]);
    job107_press(&mut rt, "room-task-remove");
    assert_eq!(job107_item(&rt, "room-task-remove").label.as_deref(), Some("Remove for good?"));
}
