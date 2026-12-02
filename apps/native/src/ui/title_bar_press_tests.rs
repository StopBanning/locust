//! The title bar's one press: the needs-you chip opens "Waiting for you" hung from itself, and a press after the state
//! it names has changed, before the window draws again, does what Electron's would (TitleBar.tsx:39-44; App.tsx
//! `openNeedsYou`, :8772-8789 at 3f8b2e0b2: the same chip again closes the list; the list hangs at `box.left`,
//! `box.bottom + 4`).
use super::*;
use rune::{Env, Runtime};
use serde_json::json;

/// One approval and one memory suggestion waiting.
fn two_waiting() -> State {
    let mut s = State::default();
    s.home.folder_path = Some("/work/tides".into());
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: None, model: None,
        account: None, busy: false, runs_in: "local".into(), folder: None });
    s.recent.push(locust_core::engine::ConversationRow { id: "m_w".into(), teammate: "tm_wren".into(), title: "Fix tests".into(),
        started_by: String::new(), state: "running".into(), updated: "2026-11-23T12:00:00Z".into() });
    s.pending_approval = Some(locust_core::approval::Request {
        approval_id: "a1".into(), mission_id: "m_w".into(), runtime: "codex".into(), kind: locust_core::approval::Kind::Command,
        summary: "Run a command".into(), detail: "npm test".into(), cwd: None, requested_at: "2026-11-23T12:00:00Z".into(),
        always_covers: None, always_key: None, data_sent_says: None, reversible_says: None, patch: None, claude_input: None,
        skippable: false, answer_in: None, questions: vec![],
    });
    s.people_panel.memories = json!({"memories": [{"id": "mem_1", "text": "Use port 3001", "status": "proposed"}]});
    s
}

fn bar(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| col().w_full().child(title_bar(s, &Palette::new(true), false, 1)), (900.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn chip(rt: &Runtime<State>) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("titlebar-needs-you")).expect("the chip").rect
}

/// A press with no frame after it.
fn press_now(rt: &mut Runtime<State>) {
    let r = chip(rt);
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
}

#[test]
fn the_waiting_list_hangs_from_the_chips_left_edge_four_under_it() {
    let mut rt = bar(two_waiting());
    let r = chip(&rt);
    press_now(&mut rt);
    rt.frame(0.016);
    let menu = rt.state.row_menu.clone().expect("the chip opens its list");
    assert_eq!(menu.title, "Waiting for you");
    assert_eq!(menu.items.len(), 2);
    // App.tsx:8780-8781: `x: box.left, y: box.bottom + 4`.
    assert!((menu.x - r[0]).abs() < 0.5, "at the chip's left edge {}, not {}", r[0], menu.x);
    assert!((menu.y - (r[1] + r[3] + 4.0)).abs() < 0.5, "4 under the chip's bottom {}, not {}", r[1] + r[3], menu.y);
}

#[test]
fn a_second_press_before_the_list_is_drawn_closes_it_again() {
    let mut rt = bar(two_waiting());
    press_now(&mut rt);
    press_now(&mut rt);
    rt.frame(0.016);
    assert!(rt.state.row_menu.is_none(), "the same chip again closes the list it opened");
}

#[test]
fn a_chip_pressed_after_everything_was_answered_opens_no_empty_list() {
    let mut rt = bar(two_waiting());
    // Both answered elsewhere; the chip is still on screen until the next frame.
    rt.update(|s, _| {
        s.pending_approval = None;
        s.people_panel.memories = json!({"memories": []});
    });
    press_now(&mut rt);
    rt.frame(0.016);
    assert!(rt.state.row_menu.is_none(), "nothing waits, so no list opens");
}
