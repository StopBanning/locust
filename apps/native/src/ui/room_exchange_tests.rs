//! room-exchange.test.ts through the real room post view (`room_screen::view` -> `view_post` -> `room_exchange_for`
//! -> `sequence_of_post` & `foot_line`). Electron's own fixtures (Wren and Gem's four-turn tabs/spaces argument),
//! expected words from `room-exchange.test.ts` and `RoomScreen.tsx`.
use super::*;
use locust_core::benchmark::RunCost;
use locust_core::ledger::{PeerLink, Summary};
use locust_core::native::RelayStarting;
use locust_core::room_exchange::LiveTurn;
use rune::{ElementInfo, Env, Runtime};

fn tm(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(),
        name: name.into(),
        role: "Engineer".into(),
        runtime: Some("cursor".into()),
        model: Some("composer-2.5".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }
}

struct TurnSpec {
    mission_id: &'static str,
    owner: &'static str,
    at: &'static str,
    text: &'static str,
    phase: &'static str,
    hop: Option<usize>,
    peer_msgs: &'static [&'static str],
    cost: Option<RunCost>,
    live: Option<LiveTurn>,
}

fn argument_turns() -> Vec<TurnSpec> {
    vec![
        TurnSpec {
            mission_id: "m_wren1",
            owner: "tm_wren",
            at: "2026-09-11T10:00:01.000Z",
            text: "Tabs.",
            phase: "completed",
            hop: None,
            peer_msgs: &["wm_1"],
            cost: None,
            live: None,
        },
        TurnSpec {
            mission_id: "m_gem1",
            owner: "tm_gem",
            at: "2026-09-11T10:00:02.000Z",
            text: "Until a line wraps.",
            phase: "completed",
            hop: None,
            peer_msgs: &["wm_1", "wm_2"],
            cost: None,
            live: None,
        },
        TurnSpec {
            mission_id: "m_wren2",
            owner: "tm_wren",
            at: "2026-09-11T10:00:03.000Z",
            text: "Do not align past the indent.",
            phase: "completed",
            hop: Some(3),
            peer_msgs: &["wm_2", "wm_3"],
            cost: None,
            live: None,
        },
        TurnSpec {
            mission_id: "m_gem2",
            owner: "tm_gem",
            at: "2026-09-11T10:00:04.000Z",
            text: "Formatters emit spaces.",
            phase: "completed",
            hop: Some(4),
            peer_msgs: &["wm_3"],
            cost: None,
            live: None,
        },
    ]
}

fn base_post() -> RoomPost {
    RoomPost {
        post_id: "post_1".into(),
        text: "Tabs or spaces?".into(),
        at: "2026-09-11T10:00:00.000Z".into(),
        missions: BTreeMap::from([
            ("tm_wren".into(), "m_wren1".into()),
            ("tm_gem".into(), "m_gem1".into()),
        ]),
        queued: Vec::new(),
        starting: Vec::new(),
        refused: BTreeMap::new(),
        to: Vec::new(),
    }
}

fn room_state(posts: Vec<RoomPost>, turns: Vec<TurnSpec>, cap: u32, starting: Option<RelayStarting>) -> State {
    let mut s = State::default();
    s.teammates = vec![tm("tm_wren", "Wren"), tm("tm_gem", "Gem")];
    s.relay_hop_cap = cap;
    s.relay_live.starting = starting;
    let room = PublicRoom {
        room_id: "room_style".into(),
        name: "Style".into(),
        teammate_ids: vec!["tm_wren".into(), "tm_gem".into()],
        created_at: "2026-09-11T09:59:00.000Z".into(),
        posts,
        tasks: Vec::new(),
    };
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::Room(room.room_id.clone());
    s.rooms.rooms = vec![room];
    for t in turns {
        let running = t.phase == "running";
        if running {
            s.seen_live.push(t.mission_id.into());
        }
        s.mission_owners.insert(t.mission_id.into(), t.owner.into());
        s.ledger_summaries.insert(
            t.mission_id.into(),
            Summary {
                mission_id: t.mission_id.into(),
                runtime: "cursor".into(),
                model: "composer-2.5".into(),
                created_at: t.at.into(),
                running,
                started_by_hop: t.hop,
                cost: t.cost,
                peer_links: t
                    .peer_msgs
                    .iter()
                    .map(|msg| PeerLink {
                        message_id: (*msg).into(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
        );
        s.rooms.transcripts.insert(
            t.mission_id.into(),
            RoomTranscriptView {
                phase: t.phase.into(),
                answer_text: t.text.into(),
                note_error: None,
                started_at: t.at.into(),
                runtime: "cursor".into(),
                model: "composer-2.5".into(),
                live: t.live,
            },
        );
    }
    s
}

fn render(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(
        s,
        |s, _| view(s, &Palette::new(true)),
        (1100.0, 900.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    shown(rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("no element with key `{key}`"))
}

fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    shown(rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

fn label_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    shown(rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

fn text_in(rt: &Runtime<State>, key: &str) -> String {
    let [x, y, w, h] = rect_of(rt, key);
    shown(rt)
        .into_iter()
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x - 0.5 && cx <= x + w + 0.5 && cy >= y - 0.5 && cy <= y + h + 0.5)
                .then_some(e.text?)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// --- whether a post is a conversation at all

// case: is not, when every member answered once and nobody replied
#[test]
fn is_not_when_every_member_answered_once_and_nobody_replied() {
    let mut turns = argument_turns();
    turns.truncate(2);
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    assert!(rt.presented("room-exchange-post_1").is_none());
    assert!(rt.presented("room-exchange-foot-post_1").is_none());
    assert!(rt.presented("room-answer-post_1-tm_wren").is_some());
    assert!(rt.presented("room-answer-post_1-tm_gem").is_some());
}

// case: is, the moment one more run exists than the post started
#[test]
fn is_the_moment_one_more_run_exists_than_the_post_started() {
    let mut turns = argument_turns();
    turns.truncate(3);
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    assert!(rt.presented("room-exchange-post_1").is_some());
    assert!(rt.presented("room-exchange-foot-post_1").is_some());
    assert!(rt.presented("room-answer-post_1-tm_wren").is_none());
    assert!(rt.presented("room-answer-post_1-tm_gem").is_none());
}

// --- the sequence

// case: is every turn in the order it was said, first answers included
#[test]
fn is_every_turn_in_the_order_it_was_said_first_answers_included() {
    let rt = render(room_state(vec![base_post()], argument_turns(), 6, None));
    let keys = [
        ("room-exchange-turn-post_1-said_m_wren1", "room-exchange-face-post_1-said_m_wren1", "Wren", "Tabs."),
        ("room-exchange-turn-post_1-said_m_gem1", "room-exchange-face-post_1-said_m_gem1", "Gem", "Until a line wraps."),
        ("room-exchange-turn-post_1-said_m_wren2", "room-exchange-face-post_1-said_m_wren2", "Wren", "Do not align past the indent."),
        ("room-exchange-turn-post_1-said_m_gem2", "room-exchange-face-post_1-said_m_gem2", "Gem", "Formatters emit spaces."),
    ];
    let mut prev_y = f32::NEG_INFINITY;
    for (turn_key, face_key, who, words) in keys {
        let r = rect_of(&rt, turn_key);
        assert!(r[1] > prev_y, "{turn_key} should sit below previous turn: {r:?} vs {prev_y}");
        prev_y = r[1];
        assert_eq!(label_of(&rt, face_key).as_deref(), Some(who));
        assert!(text_in(&rt, turn_key).contains(words), "{}", text_in(&rt, turn_key));
    }
    let foot_r = rect_of(&rt, "room-exchange-foot-post_1");
    assert!(foot_r[1] > prev_y, "foot sits below the last turn");
}

// case: groups consecutive turns by one speaker under a single face
#[test]
fn groups_consecutive_turns_by_one_speaker_under_a_single_face() {
    let mut turns = argument_turns();
    turns[2].owner = "tm_gem";
    turns[2].text = "And another thing.";
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    assert_eq!(label_of(&rt, "room-exchange-face-post_1-said_m_wren1").as_deref(), Some("Wren"));
    assert_eq!(label_of(&rt, "room-exchange-face-post_1-said_m_gem1").as_deref(), Some("Gem"));
    assert!(rt.presented("room-exchange-face-post_1-said_m_wren2").is_none());
    assert!(rt.presented("room-exchange-face-post_1-said_m_gem2").is_none());
    assert!(text_in(&rt, "room-exchange-turn-post_1-said_m_wren2").contains("And another thing."));
}

// case: draws a finished turn that said nothing, because absence is information
#[test]
fn draws_a_finished_turn_that_said_nothing_because_absence_is_information() {
    let mut turns = argument_turns();
    turns[2].text = "";
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    let y_gem1 = rect_of(&rt, "room-exchange-turn-post_1-said_m_gem1")[1];
    let y_silent = rect_of(&rt, "room-exchange-turn-post_1-silent_m_wren2")[1];
    let y_gem2 = rect_of(&rt, "room-exchange-turn-post_1-said_m_gem2")[1];
    assert!(y_gem1 < y_silent && y_silent < y_gem2, "silent turn stays in place: {y_gem1} < {y_silent} < {y_gem2}");
    assert_eq!(
        text_in(&rt, "room-exchange-turn-post_1-silent_m_wren2"),
        "Wren\u{2019}s turn ended without a reply \u{2014} the runtime finished and wrote nothing back. Nothing was changed."
    );
}

// case: draws a run that is still going as the turn it is, never as a silence
#[test]
fn draws_a_run_that_is_still_going_as_the_turn_it_is_never_as_a_silence() {
    let mut turns = argument_turns();
    turns[3].text = "";
    turns[3].phase = "running";
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    assert!(rt.presented("room-exchange-turn-post_1-silent_m_gem2").is_none());
    assert!(!shown(&rt).iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("ended without a reply"))));
    assert!(rt.presented("room-exchange-turn-post_1-replying_m_gem2").is_some());
    assert_eq!(label_of(&rt, "room-exchange-face-post_1-replying_m_gem2").as_deref(), Some("Gem"));
}

// case: carries what a live turn is doing, so a room can draw the thread’s line
#[test]
fn carries_what_a_live_turn_is_doing_so_a_room_can_draw_the_threads_line() {
    let mut turns = argument_turns();
    turns[3].text = "";
    turns[3].phase = "running";
    turns[3].live = Some(LiveTurn {
        register: "tool".into(),
        label: Some("README.md".into()),
        action: None,
        detail: None,
        started_at: "2026-09-11T10:00:05.000Z".into(),
        thinking: false,
    });
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    assert_eq!(
        text_of(&rt, "room-exchange-live-post_1-replying_m_gem2").as_deref(),
        Some("Using a tool \u{b7} README.md")
    );
}

// case: has nothing to say a hop is doing before its run exists
#[test]
fn has_nothing_to_say_a_hop_is_doing_before_its_run_exists() {
    let starting = Some(RelayStarting {
        teammate_id: "tm_wren".into(),
        name: "Wren".into(),
        answering: "m_gem2".into(),
        hop: 5,
    });
    let rt = render(room_state(vec![base_post()], argument_turns(), 6, starting));
    assert_eq!(
        text_of(&rt, "room-exchange-live-post_1-replying_tm_wren_m_gem2").as_deref(),
        Some("Starting\u{2026}")
    );
}

// case: lists a member waiting for a slot, so the room does not look finished
#[test]
fn lists_a_member_waiting_for_a_slot_so_the_room_does_not_look_finished() {
    let mut post = base_post();
    post.queued = vec!["tm_gem".into()];
    let rt = render(room_state(vec![post], argument_turns(), 6, None));
    let y_gem2 = rect_of(&rt, "room-exchange-turn-post_1-said_m_gem2")[1];
    let y_wait = rect_of(&rt, "room-exchange-turn-post_1-waiting_tm_gem")[1];
    assert!(y_wait > y_gem2);
    assert_eq!(
        text_in(&rt, "room-exchange-turn-post_1-waiting_tm_gem"),
        "Gem is finishing another mission. Their reply is queued."
    );
}

// --- a reply the host is still starting

// case: is a turn in the sequence, with no mission of its own yet
#[test]
fn is_a_turn_in_the_sequence_with_no_mission_of_its_own_yet() {
    let starting = Some(RelayStarting {
        teammate_id: "tm_wren".into(),
        name: "Wren".into(),
        answering: "m_gem2".into(),
        hop: 5,
    });
    let rt = render(room_state(vec![base_post()], argument_turns(), 6, starting));
    let y_gem2 = rect_of(&rt, "room-exchange-turn-post_1-said_m_gem2")[1];
    let y_replying = rect_of(&rt, "room-exchange-turn-post_1-replying_tm_wren_m_gem2")[1];
    assert!(y_replying > y_gem2);
    assert_eq!(label_of(&rt, "room-exchange-face-post_1-replying_tm_wren_m_gem2").as_deref(), Some("Wren"));
}

// case: makes a post a conversation on its own, before the second run exists
#[test]
fn makes_a_post_a_conversation_on_its_own_before_the_second_run_exists() {
    let mut turns = argument_turns();
    turns.truncate(2);
    let starting = Some(RelayStarting {
        teammate_id: "tm_wren".into(),
        name: "Wren".into(),
        answering: "m_gem1".into(),
        hop: 1,
    });
    let rt = render(room_state(vec![base_post()], turns, 6, starting));
    assert!(rt.presented("room-exchange-post_1").is_some());
    assert!(rt.presented("room-answer-post_1-tm_wren").is_none());
    assert_eq!(label_of(&rt, "room-exchange-face-post_1-replying_tm_wren_m_gem1").as_deref(), Some("Wren"));
}

// case: belongs to the post whose conversation it answers, and no other
#[test]
fn belongs_to_the_post_whose_conversation_it_answers_and_no_other() {
    let starting = Some(RelayStarting {
        teammate_id: "tm_wren".into(),
        name: "Wren".into(),
        answering: "m_elsewhere".into(),
        hop: 5,
    });
    let rt = render(room_state(vec![base_post()], argument_turns(), 6, starting));
    assert!(rt.presented("room-exchange-post_1").is_some());
    let replying_nodes = shown(&rt)
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("room-exchange-turn-post_1-replying_"))
        })
        .count();
    assert_eq!(replying_nodes, 0);
}

// case: is not drawn twice when the run it becomes has already been announced
#[test]
fn is_not_drawn_twice_when_the_run_it_becomes_has_already_been_announced() {
    let mut turns = argument_turns();
    turns[2].text = "";
    turns[2].phase = "running";
    let starting = Some(RelayStarting {
        teammate_id: "tm_wren".into(),
        name: "Wren".into(),
        answering: "m_gem1".into(),
        hop: 3,
    });
    let rt = render(room_state(vec![base_post()], turns, 6, starting));
    let replying_nodes: Vec<String> = shown(&rt)
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("room-exchange-turn-post_1-replying_"))
        .collect();
    assert_eq!(replying_nodes, vec!["room-exchange-turn-post_1-replying_m_wren2"]);
}

// case: is not an ending, even with the budget spent
#[test]
fn is_not_an_ending_even_with_the_budget_spent() {
    let mut turns_with = argument_turns();
    turns_with[3].hop = Some(6);
    let starting = Some(RelayStarting {
        teammate_id: "tm_wren".into(),
        name: "Wren".into(),
        answering: "m_gem2".into(),
        hop: 6,
    });
    let rt_live = render(room_state(vec![base_post()], turns_with, 6, starting));
    assert_eq!(
        text_of(&rt_live, "room-exchange-foot-post_1").as_deref(),
        Some("6 of 6 automatic replies")
    );

    let mut turns_done = argument_turns();
    turns_done[3].hop = Some(6);
    let rt_done = render(room_state(vec![base_post()], turns_done, 6, None));
    assert_eq!(
        text_of(&rt_done, "room-exchange-foot-post_1").as_deref(),
        Some("6 of 6 automatic replies \u{2014} post again to continue.")
    );
}

// --- a message that arrived after a newer post

// case: shows its time, because otherwise it reads as inserted into the past
#[test]
fn shows_its_time_because_otherwise_it_reads_as_inserted_into_the_past() {
    let later = RoomPost {
        post_id: "post_2".into(),
        text: "Another question.".into(),
        at: "2026-09-11T10:00:02.500Z".into(),
        missions: BTreeMap::new(),
        queued: Vec::new(),
        starting: Vec::new(),
        refused: BTreeMap::new(),
        to: Vec::new(),
    };
    let first = base_post();
    let turns = argument_turns();
    // Read the expected wall clock independently of the formatter the window calls.
    let expected = |iso| DateTime::parse_from_rfc3339(iso).unwrap().with_timezone(&chrono::Local).format("%-I:%M %p").to_string();
    let first_clock = expected(&first.at);
    let late_clock = expected(turns[2].at);
    let rt = render(room_state(vec![first, later], turns, 6, None));
    assert!(text_of(&rt, "room-post-caption-post_1").unwrap().contains(&first_clock));
    assert!(rt.presented("room-exchange-time-post_1-m_wren1").is_none());
    assert!(rt.presented("room-exchange-time-post_1-m_gem1").is_none());
    assert_eq!(text_of(&rt, "room-exchange-time-post_1-m_wren2").as_deref(), Some(late_clock.as_str()));
    assert_eq!(text_of(&rt, "room-exchange-time-post_1-m_gem2").as_deref(), Some(late_clock.as_str()));
}

// case: shows no time at all when this is the newest post
#[test]
fn shows_no_time_at_all_when_this_is_the_newest_post() {
    let rt = render(room_state(vec![base_post()], argument_turns(), 6, None));
    assert!(rt.presented("room-exchange-post_1").is_some());
    for mid in ["m_wren1", "m_gem1", "m_wren2", "m_gem2"] {
        assert!(rt.presented(&format!("room-exchange-time-post_1-{mid}")).is_none());
    }
}

// --- the foot

// case: reads as a runway while the argument is still going
#[test]
fn reads_as_a_runway_while_the_argument_is_still_going() {
    let mut turns = argument_turns();
    turns[0].cost = Some(RunCost {
        input_tokens: Some(40_000),
        output_tokens: Some(1_000),
        ..Default::default()
    });
    turns[3].cost = Some(RunCost {
        input_tokens: Some(35_000),
        output_tokens: Some(800),
        ..Default::default()
    });
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    assert_eq!(
        text_of(&rt, "room-exchange-foot-post_1").as_deref(),
        Some("4 of 6 automatic replies \u{b7} 75k in \u{b7} 1.8k out")
    );
}

// case: names the cause and points at the composer once the budget is spent
#[test]
fn names_the_cause_and_points_at_the_composer_once_the_budget_is_spent() {
    let mut turns = argument_turns();
    turns[3].hop = Some(6);
    turns[0].cost = Some(RunCost {
        input_tokens: Some(50_000),
        output_tokens: Some(1_100),
        ..Default::default()
    });
    turns[3].cost = Some(RunCost {
        input_tokens: Some(31_000),
        output_tokens: Some(1_000),
        ..Default::default()
    });
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    assert_eq!(
        text_of(&rt, "room-exchange-foot-post_1").as_deref(),
        Some("6 of 6 automatic replies \u{b7} 81k in \u{b7} 2.1k out \u{2014} post again to continue.")
    );
}

// case: says the budget even where nothing reported a cost
#[test]
fn says_the_budget_even_where_nothing_reported_a_cost() {
    let mut turns = argument_turns();
    turns.truncate(3);
    turns[2].hop = Some(1);
    let rt = render(room_state(vec![base_post()], turns, 1, None));
    assert_eq!(
        text_of(&rt, "room-exchange-foot-post_1").as_deref(),
        Some("1 of 1 automatic reply \u{2014} post again to continue.")
    );
}

// shell.css:4356–4387 and botSizes.ts:35. Exercise the real exchange view,
// including its no-face continuation and both non-speech branches.
#[test]
fn job231_room_exchange_uses_the_one_measured_gutter_and_continuation_gap() {
    let near = |actual: f32, want: f32, what: &str| assert!((actual-want).abs()<1.0, "{what}: {actual} not {want}");
    let seat = |rt: &Runtime<State>, suffix: &str, has_face: bool| {
        let turn = rect_of(rt, &format!("room-exchange-turn-post_1-{suffix}"));
        let body = rect_of(rt, &format!("room-exchange-body-post_1-{suffix}"));
        near(body[0]-turn[0], 30.0, "body starts after 22+8");
        if has_face {
            let key = format!("room-exchange-face-post_1-{suffix}");
            let gutter = rect_of(rt, &key);
            near(gutter[2], 22.0, "fixed seat");
            near(gutter[1], body[1], "top aligned");
            let elements = shown(rt);
            let path = &elements.iter().find(|e|e.key.as_deref()==Some(key.as_str())).unwrap().path;
            assert!(elements.iter().any(|e|e.path.starts_with(&format!("{path}/"))
                && (e.rect[2]-28.0).abs()<1.0 && (e.rect[3]-28.0).abs()<1.0
                && (e.rect[0]+3.0-gutter[0]).abs()<1.0), "the unchanged 28px face hangs centred in the 22px seat");
        }
    };
    let mut turns = argument_turns();
    turns[2].owner = "tm_gem";
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    seat(&rt, "said_m_wren1", true);
    seat(&rt, "said_m_gem1", true);
    seat(&rt, "said_m_wren2", false);
    let wren = rect_of(&rt, "room-exchange-turn-post_1-said_m_wren1");
    let gem = rect_of(&rt, "room-exchange-turn-post_1-said_m_gem1");
    let continued = rect_of(&rt, "room-exchange-turn-post_1-said_m_wren2");
    near(gem[1]-wren[1]-wren[3], 12.0, "another speaker");
    near(continued[1]-gem[1]-gem[3], 8.0, "continued speaker");
    let mut turns = argument_turns();
    turns[2].text = "";
    turns[3].text = "";
    turns[3].phase = "running";
    let rt = render(room_state(vec![base_post()], turns, 6, None));
    seat(&rt, "silent_m_wren2", true);
    seat(&rt, "replying_m_gem2", true);
    // shell.css:10123–10143, RoomScreen.tsx:1178–1185:
    // the shared live register is the exact same 14px/500 in a room.
    let drawn=shown(&rt);
    let live=drawn.iter().find(|e|e.key.as_deref()==Some("room-exchange-live-post_1-replying_m_gem2")).unwrap();
    let face=live.text_style.expect("the actual live register");
    assert_eq!((face.size,face.weight),(14.0,500.0));
    let silent = rect_of(&rt, "room-exchange-turn-post_1-silent_m_wren2");
    let replying = rect_of(&rt, "room-exchange-turn-post_1-replying_m_gem2");
    near(replying[1]-silent[1]-silent[3], 12.0, "non-speech rows");
}

// Job259 A14. Electron RoomScreen.tsx:1332–1368 puts the task board after
// the newest post, never shows an empty task heading; :1508–1553 replaces
// the quiet add link with the editor. The stock room-exchange picture reaches
// the same room_screen::view as an actual Room page. The second post and a
// populated task are made-up local state; no worker, file write, or Add press.
#[inline(never)]
fn task_board_a14_state(dark: bool, populated: bool) -> State {
    let mut s = State::default();
    crate::scenes::job232_scenes::room_exchange(&mut s);
    s.appearance = Some(dark);
    if populated {
        let room = &mut s.rooms.rooms[0];
        room.posts.push(RoomPost {
            post_id: "post_a14_newest".into(), text: "A later release note.".into(),
            at: "2026-12-20T12:01:00Z".into(), missions: BTreeMap::new(),
            queued: vec![], starting: vec![], refused: BTreeMap::new(), to: vec![],
        });
        room.tasks.push(RoomTask {
            task_id: "fixture_a14".into(), text: "Read the release checklist".into(),
            owner_id: None, state: "open".into(), mission_id: None, handed_by: None,
            handed_without_note: false, at: "2026-12-20T12:01:00Z".into(),
        });
    }
    s
}

#[inline(never)]
fn task_board_a14_window(dark: bool, populated: bool, size: (f32, f32)) -> Box<Runtime<State>> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(Runtime::with_text(
        task_board_a14_state(dark, populated), crate::view, size, Env::new(dark, 1.0), fonts,
    ));
    rt.set_system_reduced_motion(true);
    for _ in 0..8 { rt.frame(0.125); }
    rt
}

#[test]
fn job259_a14_room_task_board_follows_the_newest_post_in_both_themes() {
    for (dark, size) in [(true, (1120.0, 720.0)), (false, (1240.0, 860.0))] {
        let rt = task_board_a14_window(dark, true, size);
        let newest = rect_of(&rt, "room-post-post_a14_newest");
        let tasks = rect_of(&rt, "room-tasks");
        let row = rect_of(&rt, "room-task-fixture_a14");
        assert!(tasks[1] >= newest[1] + newest[3] - 0.5,
            "the task board follows the newest post; newest={newest:?}, tasks={tasks:?}");
        assert!(row[1] >= tasks[1] && row[1] + row[3] <= tasks[1] + tasks[3] + 0.5,
            "the saved task is actually drawn in the board; row={row:?}, tasks={tasks:?}");
    }
}

#[test]
fn job259_a14_empty_room_task_board_has_no_count_header() {
    let rt = task_board_a14_window(true, false, (1120.0, 720.0));
    assert!(rt.find("room-task-add-open").is_some(), "there is still a way to add a task");
    let task_text = shown(&rt).into_iter()
        .filter(|e| e.path.contains("/room-tasks/"))
        .filter_map(|e| e.text).collect::<Vec<_>>().join(" ");
    assert!(!task_text.to_lowercase().contains("tasks") && !task_text.contains("0 of 0 done"),
        "an empty board says only how to add a task, not a count/header: {task_text}");
}

#[test]
fn job259_a14_add_task_replaces_its_link_without_moving_the_post() {
    let mut rt = task_board_a14_window(true, false, (1120.0, 720.0));
    let before = rect_of(&rt, "room-post-post_release");
    let (x,y) = rt.find("room-task-add-open").expect("the add-task link is reachable at this viewport");
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    for _ in 0..8 { rt.frame(0.125); }
    let input = shown(&rt).into_iter().find(|e| e.key.as_deref()==Some("room-task-add-input")).expect("add input");
    assert!(input.focused, "opening the add link focuses the actual field");
    assert!(rt.find("room-task-add-submit").is_some(), "the Add control still exists");
    let after = rect_of(&rt, "room-post-post_release");
    assert!((after[1] - before[1]).abs() <= 0.5,
        "opening the editor below must not push an already drawn post down; before={before:?}, after={after:?}");
    assert!(rt.find("room-task-add-open").is_none(), "the opener is replaced rather than duplicated above the edit field");
}

#[test]
fn job259_a14_open_add_task_does_not_leave_a_second_opener() {
    let mut rt = task_board_a14_window(false, false, (1240.0, 860.0));
    let (x,y) = rt.find("room-task-add-open").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    for _ in 0..8 { rt.frame(0.125); }
    assert!(rt.find("room-task-add-input").is_some());
    assert!(rt.find("room-task-add-open").is_none(),
        "Electron substitutes its editor for the Add a task link (RoomScreen.tsx:1515–1553)");
}

// Separate witnesses for the later Add link geometry and retained populated
// row. ElementInfo's fill and border_width are drawn values, not builder
// source or an internal style constant.
#[test]
fn job259_a14_empty_board_and_add_link_have_no_card_chrome() {
    let rt = task_board_a14_window(true, false, (1120.0, 720.0));
    let elements = shown(&rt);
    let board = elements.iter().find(|e| e.key.as_deref()==Some("room-tasks")).unwrap();
    let add = elements.iter().find(|e| e.key.as_deref()==Some("room-task-add-open")).unwrap();
    assert_eq!(board.fill, rune::Color::TRANSPARENT, "empty board has no raised painted card");
    assert!(board.border_width <= 0.01, "empty board has no painted frame");
    assert_eq!(add.fill, rune::Color::TRANSPARENT, "Add is a quiet line");
    assert!(add.border_width <= 0.01, "Add is not a bordered button");
    assert!((add.rect[0]-board.rect[0]).abs() < 0.5, "quiet Add is aligned to the board's left edge");
    assert!(add.focusable && add.label.as_deref()==Some("Add a task"));
    assert!(elements.iter().any(|e| e.text.as_deref()==Some("+ Add a task") && e.path.contains("/room-task-add-open/")));
}

#[test]
fn job259_a14_populated_board_keeps_its_task_above_the_add_link() {
    let rt = task_board_a14_window(false, true, (1240.0, 860.0));
    let post = rect_of(&rt, "room-post-post_a14_newest");
    let board = rect_of(&rt, "room-tasks");
    let task = rect_of(&rt, "room-task-fixture_a14");
    let add = rect_of(&rt, "room-task-add-open");
    assert!((board[1]-(post[1]+post[3])-16.0).abs() < 0.5,
        "the board follows the newest post at shell.css:4252–4256's space-6 gap");
    assert!((add[1]-(task[1]+task[3])-6.0).abs() < 0.5,
        "the Add link follows the actual saved task at shell.css:4758–4765's space-3 gap");
}

#[test]
fn job259_relayed_unknown_answers_keep_words_but_never_animate_or_claim_an_ending(){
    let mut turns=argument_turns();
    turns[2].phase="unknown";
    turns[3].phase="unknown";turns[3].text="";
    let mut s=room_state(vec![base_post()],turns,6,None);
    // Older cached presentation/summary can still claim these IDs; the
    // room's checked record takes precedence over both.
    for id in ["m_wren2","m_gem2"] {s.seen_live.push(id.into());s.ledger_summaries.get_mut(id).unwrap().running=true;}
    let rt=render(s);
    assert!(rt.presented("room-exchange-post_1").is_some());
    let said=text_in(&rt,"room-exchange-turn-post_1-said_m_wren2");
    assert!(said.contains("Do not align past the indent.")&&said.contains("unknown"),"{said}");
    let silent=text_in(&rt,"room-exchange-turn-post_1-silent_m_gem2");
    assert!(silent.contains("unknown")&&!silent.contains("ended without a reply"),"{silent}");
    assert!(rt.presented("room-exchange-turn-post_1-replying_m_gem2").is_none());
}

/// A reply between two teammates that an engine without an answer left "unknown" is asked about again, as a direct one
/// is, and each time later than the last.
#[test]
fn a_relayed_reply_left_unknown_by_a_silent_engine_is_asked_about_again_ever_later() {
    let ask = |unread: bool, refusals: u32, waited: u64| {
        let root = std::env::temp_dir().join(format!("locust-room-ask-{}", locust_core::invariants::unique_nanos()));
        let mut turns = argument_turns();
        turns[2].phase = "unknown";
        let mut s = room_state(vec![base_post()], turns, 6, None);
        s.data = Some(locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap());
        s.rooms.owner_unread = unread;
        s.rooms.owner_refusals = refusals;
        s.rooms.last_refresh = Instant::now().checked_sub(Duration::from_secs(waited));
        let before = s.rooms.last_refresh;
        poll(&mut s, &mut Tx::default());
        // Not `is_pending`: the answer to a question just asked may be back already.
        let asked = s.rooms.last_refresh != before;
        let _ = std::fs::remove_dir_all(root);
        asked
    };
    assert!(!ask(false, 0, 90), "the engine said that nobody runs it");
    assert!(ask(true, 1, 3));
    assert!(!ask(true, 4, 3), "not every second for as long as it does not answer");
    assert!(ask(true, 4, 17));
    assert!(ask(true, 60, 33), "and never more than half a minute apart");
}

/// A message sent to some members of the room says whom it went to above it; one sent to the whole room says no one.
#[test]
fn a_post_sent_to_named_members_says_whom_it_went_to() {
    let mut post = base_post();
    post.to = vec!["tm_wren".into(), "tm_gem".into()];
    let rt = render(room_state(vec![post], argument_turns(), 6, None));
    let caption = text_of(&rt, "room-post-caption-post_1").expect("the post has its caption");
    assert!(caption.starts_with("To Wren and Gem"), "the caption names whom the message went to: {caption}");

    let rt = render(room_state(vec![base_post()], argument_turns(), 6, None));
    let caption = text_of(&rt, "room-post-caption-post_1").unwrap_or_default();
    assert!(!caption.contains("To "), "a message to the whole room names no one: {caption}");
}

/// Above a post, each member's face says where their answer is: answered, still running, or waiting for a slot (with
/// the line that names who waits); the counts beside the faces say the same.
#[test]
fn each_face_above_a_post_says_whether_its_member_answered_is_running_or_waits() {
    let mut turns = argument_turns();
    turns.truncate(2);
    turns[1].phase = "running";
    turns[1].text = "";
    let mut post = base_post();
    post.queued = vec!["tm_pip".into()];
    let mut s = room_state(vec![post], turns, 6, None);
    s.teammates.push(tm("tm_pip", "Pip"));
    s.rooms.rooms[0].teammate_ids.push("tm_pip".into());
    let rt = render(s);
    assert_eq!(label_of(&rt, "room-posthead-face-post_1-tm_wren").as_deref(), Some("Wren, answered"));
    assert_eq!(label_of(&rt, "room-posthead-face-post_1-tm_gem").as_deref(), Some("Gem, running"));
    assert_eq!(label_of(&rt, "room-posthead-face-post_1-tm_pip").as_deref(), Some("Pip, waiting for a slot"));
    let waiting = text_in(&rt, "room-post-waiting-post_1");
    assert!(waiting.starts_with("Waiting for a slot (1)") && waiting.contains("Pip"), "{waiting}");
}
