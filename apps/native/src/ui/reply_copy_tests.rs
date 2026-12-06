//! Copy under the replies, found by name in the drawn window (REVIEW-ui-changes-2026-11-26.md change 8, Colin's yes
//! 26 Nov); job 66 changes the resting visibility, not which replies have a Copy. Hidden until hover or focus,
//! as Electron's `.lc-agentline__copy` (Thread.tsx:324-345, shell.css:23083-23105); none under a reply that is not its
//! turn's last.

use super::*;

fn two_turns(s: &mut State) {
    crate::scenes::ledger_scene(s, false, false);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![
            ledger::Item::User("What does total() do?".into()),
            ledger::Item::Assistant { item_id: "first".into(), text: "Reading the cart first.".into(), r#final: true },
            ledger::Item::Tool {
                name: "Read".into(),
                status: ledger::Status::Done,
                summary: "cart.py".into(),
                detail: Box::new(ledger::ToolDetail { id: "t1".into(), finished: true, ..Default::default() }),
            },
            ledger::Item::Assistant { item_id: "older".into(), text: "It adds up the cart.".into(), r#final: true },
            ledger::Item::User("And tax?".into()),
            ledger::Item::Assistant { item_id: "newest".into(), text: "Tax is added after the discount.".into(), r#final: true },
        ];
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.live = None;
    }
    s.flight = None;
}

fn window() -> rune::Runtime<State> {
    let mut s = State::default();
    two_turns(&mut s);
    let mut rt = rune::Runtime::new(s, |s, cx| crate::view(s, cx), (1215.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn starting(rt: &rune::Runtime<State>, prefix: &str) -> Vec<rune::ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(prefix))).collect()
}

fn said(rt: &rune::Runtime<State>, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains(words))).unwrap_or_else(|| panic!("no {words:?}"))
}

// shell.css:23083–23105: Job 66 replaces the old newest-reply-at-rest exception.
#[test]
fn the_newest_reply_has_copy_but_it_is_hidden_at_rest() {
    let rt = window();
    let newest = starting(&rt, "reply-copy/");
    assert_eq!(newest.len(), 1, "one Copy under the newest reply");
    assert!(newest[0].rect[1] > said(&rt, "Tax is added").rect[1], "under the newest reply");
    assert!(newest[0].opacity < 0.01, "{}", newest[0].opacity);
}

#[test]
fn an_older_turns_last_reply_has_copy_and_a_reply_before_it_in_its_turn_does_not() {
    let rt = window();
    let older = starting(&rt, "reply-copy-hover/");
    assert_eq!(older.len(), 1, "one hidden Copy, for the older turn's last reply only");
    let last = said(&rt, "It adds up the cart.");
    let first = said(&rt, "Reading the cart first.");
    let next = said(&rt, "And tax?");
    assert!(older[0].rect[1] >= last.rect[1] + last.rect[3], "under the turn's last reply");
    assert!(older[0].rect[1] > first.rect[1] + first.rect[3] + 1.0, "not under the reply before it");
    assert!(older[0].rect[1] + older[0].rect[3] <= next.rect[1] + next.rect[3], "in the gap, not pushing the next turn down");
    assert!(older[0].opacity < 0.01, "hidden at rest: {}", older[0].opacity);
}

#[test]
fn an_older_turns_copy_shows_while_the_pointer_is_on_its_reply() {
    let mut rt = window();
    let reply = said(&rt, "It adds up the cart.");
    rt.pointer_move(reply.rect[0] + 4.0, reply.rect[1] + reply.rect[3] / 2.0);
    for n in 0..20 {
        rt.frame(0.016 * (n + 2) as f64);
    }
    let copy = starting(&rt, "reply-copy-hover/").remove(0);
    assert!(copy.opacity > 0.99, "shown under the pointer: {}", copy.opacity);
}

fn copy_window(dark: bool, smoothing: rune::FontSmoothing, foot: bool) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::context_menu_scene(&mut s);
    s.appearance = Some(dark);
    s.browser.initialized = true;
    s.runtime_commands.ring_open = false;
    if foot {
        let pane = s.ledger.as_mut().unwrap();
        pane.items.push(ledger::Item::Trace(locust_core::activity_trace::Trace {
            segments: vec![locust_core::activity_trace::Segment { key: "time".into(), text: "2.4s".into(), tone: None }],
            notices: Vec::new(),
            changed_paths: Vec::new(),
        }));
        pane.snapshot.items = pane.items.clone();
    }
    let _scope = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    let mut rt = rune::Runtime::with_text(s, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0), fonts);
    advance(&mut rt);
    rt
}

fn advance(rt: &mut rune::Runtime<State>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn copy(rt: &rune::Runtime<State>) -> rune::ElementInfo {
    let buttons = rt.elements().into_iter().filter(|e| !e.exiting
        && e.key.as_deref().is_some_and(|key| key.starts_with("reply-copy/") || key.contains("/trace-copy/"))).collect::<Vec<_>>();
    assert_eq!(buttons.len(), 1, "one Copy, whether or not the turn has a footer");
    buttons.into_iter().next().unwrap()
}

// No Electron visibility test. Thread.tsx:335–345,688 and shell.css:23083–23105 set opacity.
// CopyButton.tsx:44 keeps the accessible name even at opacity zero.
#[test]
fn a_finished_reply_reveals_its_named_copy_when_hovered_not_at_rest() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            for foot in [false, true] {
                let mut rt = copy_window(dark, smoothing, foot);
                let button = copy(&rt);
                assert!(button.opacity < 0.01 && button.focusable);
                assert_eq!(button.label.as_deref(), Some("Copy this reply"));
                assert!(rt.accessibility_json().to_string().contains("Copy this reply"));
                let reply = said(&rt, "The synthetic context fixture is ready.");
                rt.pointer_move(reply.rect[0] + 4.0, reply.rect[1] + reply.rect[3] / 2.0);
                advance(&mut rt);
                assert!(copy(&rt).opacity > 0.99, "hovering the reply reveals Copy, footer={foot}");
                let [x, y, w, h] = copy(&rt).rect;
                rt.pointer_move(x + w / 2.0, y + h / 2.0);
                advance(&mut rt);
                assert!(copy(&rt).opacity > 0.99, "the revealed control remains under the pointer");
                rt.pointer_move(1.0, 1.0);
                advance(&mut rt);
                assert!(copy(&rt).opacity < 0.01, "it hides again when the pointer leaves");
            }
        }
    }
}

// shell.css:23102–23115 and CopyButton.tsx:44–50: Tab reveals the invisible button and a
// keyboard press uses the same clipboard action. The clipboard here belongs to this window.
#[test]
fn tab_reveals_the_copy_button_and_space_copies_the_finished_reply() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            for foot in [false, true] {
                let mut rt = copy_window(dark, smoothing, foot);
                let board = rune::clipboard::memory();
                rt.use_clipboard(&board);
                for _ in 0..100 {
                    if copy(&rt).focus_visible { break; }
                    rt.key(KeyEvent { key: Key::Tab, mods: rune::Mods::default() });
                    rt.frame(1.0 / 60.0);
                }
                advance(&mut rt);
                assert!(copy(&rt).focus_visible && copy(&rt).opacity > 0.99, "Tab reveals the button, footer={foot}");
                rt.key(KeyEvent { key: Key::Text(" ".into()), mods: rune::Mods::default() });
                advance(&mut rt);
                assert_eq!(board.text().map(|s| s.to_string()).as_deref(), Some("The synthetic context fixture is ready."));
                assert_eq!(copy(&rt).label.as_deref(), Some("Copied this reply"));
            }
        }
    }
}
