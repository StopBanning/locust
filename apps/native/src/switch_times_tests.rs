//! `--bench-switch` (round 34, Colin's ask 30), on the driver's own clock: ticks, never the wall clock.
use super::*;
use std::cell::Cell;
use std::rc::Rc;

fn ticks() -> (Rc<Cell<u64>>, impl FnMut() -> Duration + 'static) {
    let at = Rc::new(Cell::new(0_u64));
    let clock = at.clone();
    (at, move || Duration::from_millis(clock.get()))
}

fn pick(id: &str, bytes: u64) -> Pick {
    Pick { id: id.into(), bytes }
}

fn row(id: &str) -> ConversationRow {
    ConversationRow { id: id.into(), title: format!("Made-up {id}"), teammate: "Claude Code".into(),
        started_by: "ledger".into(), state: "completed".into(), updated: "2026-12-07T10:00:00.000Z".into() }
}

fn pane(id: &str, loading: bool, items: usize) -> LedgerPane {
    LedgerPane {
        header: Teammate { id: LEDGER_TARGET.into(), name: "Claude Code".into(), role: "Conversation".into(),
            runtime: None, model: None, account: None, busy: false, runs_in: String::new(), folder: None },
        conversation: Conversation { conversation_id: Some(id.into()), turns: Vec::new() },
        items: (0..items).map(|n| ledger::Item::User(format!("ask {n}"))).collect(),
        dir: PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot::default(),
        cold_tip: None,
        due: 0.0,
        loading,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    }
}

#[test]
fn the_flag_is_test_tooling_that_the_build_that_ships_refuses() {
    assert_eq!(FLAG, "--bench-switch");
    assert_eq!(tooling_flag(&[FLAG.to_owned()]), Some(FLAG));
}

#[test]
fn a_switch_is_timed_from_the_press_to_the_first_frame_that_draws_the_conversation_read() {
    let (at, clock) = ticks();
    let mut driver = Driver::new(clock, [None, None]);
    driver.picks = Some(vec![pick("m_short", 10), pick("m_long", 900)]);
    driver.switches.push(Switch { label: "short", pick: pick("m_short", 10), items: 0, first_frame: None, shown: None });
    driver.pressed_at = Some(Duration::from_millis(100));
    let mut s = State::default();

    at.set(116);
    s.ledger = Some(pane("m_short", true, 0));
    assert!(!driver.frame_drawn(&s));
    at.set(133);
    s.ledger = Some(pane("m_long", false, 4));
    assert!(!driver.frame_drawn(&s), "another conversation's thread is not this switch");
    at.set(250);
    s.ledger = Some(pane("m_short", false, 3));
    driver.frame_drawn(&s);

    let switch = &driver.switches[0];
    assert_eq!(switch.first_frame, Some(Duration::from_millis(16)), "the next frame drawn at all");
    assert_eq!(switch.shown, Some(Duration::from_millis(150)), "the first frame with the conversation read");
    assert_eq!(switch.items, 3);
    assert_eq!(driver.pressed_at, None);
}

#[test]
fn the_press_is_the_sidebar_rows_open_after_the_window_rests() {
    let root = std::env::temp_dir().join(format!("locust-switch-times-{}", std::process::id()));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let _engine = native::hooks::install(store.clone(), None);
    let (at, clock) = ticks();
    let mut driver = Driver::new(clock, [None, None]);
    driver.picks = Some(vec![pick("m_short", 10), pick("m_long", 900)]);
    let mut s = State::default();
    s.data = Some(store);
    s.recent = vec![row("m_short"), row("m_long")];
    for id in ["m_short", "m_long"] {
        s.ledger_summaries.insert(id.into(), ledger::Summary { mission_id: id.into(), ..Default::default() });
    }
    let mut tx = Tx::default();

    assert!(!driver.poll(&mut s, &mut tx), "the window rests before the first press");
    assert!(s.ledger.is_none());
    at.set(SETTLE.as_millis() as u64 - 1);
    assert!(!driver.poll(&mut s, &mut tx));
    at.set(SETTLE.as_millis() as u64);
    assert!(driver.poll(&mut s, &mut tx), "pressed once rested");
    assert_eq!(s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_deref()), Some("m_short"),
        "the press opens the row as the sidebar's does");
    assert_eq!(driver.switches.iter().map(|switch| switch.label).collect::<Vec<_>>(), ["short"]);
    assert!(!driver.poll(&mut s, &mut tx), "one switch at a time");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_two_opened_are_the_smallest_and_largest_record_listed_and_not_warmed() {
    let root = std::env::temp_dir().join(format!("locust-switch-pick-{}", std::process::id()));
    let dir = root.join("electron/mission-ledger");
    std::fs::create_dir_all(&dir).unwrap();
    for (id, bytes) in [("m_tiny", 50), ("m_mid", 500), ("m_big", 5_000), ("m_warm_huge", 50_000)] {
        std::fs::write(dir.join(format!("{id}.jsonl")), "x".repeat(bytes)).unwrap();
    }
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let _engine = native::hooks::install(store, None);
    let mut s = State::default();
    s.recent = ["m_tiny", "m_mid", "m_big", "m_warm_huge"].map(row).to_vec();
    s.parked_ledgers.push(pane("m_warm_huge", false, 2));
    assert_eq!(choose(&s, &[None, None]), [pick("m_tiny", 50), pick("m_big", 5_000)]);
    assert_eq!(choose(&s, &[Some("m_mid".into()), Some("m_warm_huge".into())]), [pick("m_mid", 500), pick("m_warm_huge", 50_000)],
        "the two named are opened as named");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_line_says_each_switch_and_null_for_one_never_drawn() {
    let (_, clock) = ticks();
    let mut driver = Driver::new(clock, [None, None]);
    driver.switches.push(Switch { label: "short", pick: pick("m_short", 10), items: 3,
        first_frame: Some(Duration::from_micros(16_250)), shown: Some(Duration::from_micros(150_040)) });
    driver.switches.push(Switch { label: "long", pick: pick("m_long", 900), items: 0, first_frame: None, shown: None });
    assert_eq!(driver.line(), concat!(
        r#"locust-switch-times {"switches":["#,
        r#"{"label":"short","conversation":"m_short","bytes":10,"items":3,"first_frame_ms":16.3,"shown_ms":150.0},"#,
        r#"{"label":"long","conversation":"m_long","bytes":900,"items":0,"first_frame_ms":null,"shown_ms":null}]}"#));
}
