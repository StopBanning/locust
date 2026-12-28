//! NextSteps' presses against Electron at main 3f8b2e0b2: NextSteps.tsx (the × puts its own card away, `title="Put it
//! away"`; Do it here and Start), Thread.tsx:1853 with :436 (no cards while a turn runs) and shell.css `.lc-iconbutton`
//! (:248-269, :17683-17699 at 3f8b2e0b2; the same text in this tree's shell.css, which the tests read). Electron's own
//! cases are in next_steps.rs; these measure what its code decides, in the window as it draws a reply that suggests two
//! tasks. Every press is made after the state under it changed, before the next frame: the window starts nothing it
//! could not start, and keeps the person's draft and the cards.
use super::*;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration as the cascade gives it: the last top-level rule, alone or in a list of selectors, that names
/// `selector` and sets `prop` (comments taken out, rules inside `@media` left aside).
fn css(selector: &str, prop: &str) -> String {
    let mut sheet = SHELL.to_owned();
    while let Some(open) = sheet.find("/*") {
        let close = sheet[open..].find("*/").map_or(sheet.len(), |c| open + c + 2);
        sheet.replace_range(open..close, "");
    }
    let mut found = None;
    let mut at = 0;
    while let Some(open) = sheet[at..].find('{').map(|o| at + o) {
        let head = sheet[at..open].trim();
        if head.starts_with('@') {
            let mut depth = 0;
            let mut end = open;
            for (k, c) in sheet[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            at = end + 1;
            continue;
        }
        let close = open + sheet[open..].find('}').unwrap();
        if head.split(',').any(|s| s.trim() == selector) {
            if let Some(value) = sheet[open + 1..close].split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
                found = Some(value.trim().to_owned());
            }
        }
        at = close + 1;
    }
    found.unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn colour(value: &str) -> Color {
    let name = value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value} is not a token"));
    crate::look::tokens(true).color(name)
}

const REPLY: &str = "Done: the update images are cleaned up after an install.\n\n<locust-next>\n\
    Clean the Linux cache too :: Do the same for the AppImage cache, keeping the one waiting to install.\n\
    - Tell people in What's new :: Add a line to the next changelog saying old updates no longer pile up.\n\
    </locust-next>";
const FIRST: &str = "Clean the Linux cache too";
const SECOND: &str = "Tell people in What's new";
const DRAFT: &str = "My unfinished draft.";

/// The window on a conversation whose last reply suggests the two tasks, the person's draft in the composer, changed by
/// `tweak` before it is first drawn.
fn window(tweak: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    s.demo = false;
    let pane = s.ledger.as_mut().expect("a conversation");
    pane.items = vec![
        ledger::Item::User("Clean up the update images.".into()),
        ledger::Item::Assistant { item_id: "reply-next".into(), r#final: true, text: REPLY.into() },
    ];
    pane.snapshot.running = false;
    pane.after_tip = None;
    s.flight = None;
    s.draft.replace_text(DRAFT);
    tweak(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1250.0, 1200.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

/// The card's control whose key starts `prefix`, on task `idx` (0 the first).
fn control(rt: &Runtime<State>, prefix: &str, idx: usize) -> ElementInfo {
    let end = format!("-{idx}");
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(prefix) && k.ends_with(&end)))
        .unwrap_or_else(|| panic!("no {prefix}…{end}"))
}

fn centre(e: &ElementInfo) -> (f32, f32) {
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

/// A press where `e` was last drawn; its handler runs on the frame that follows, against the state as it is then.
fn press_at(rt: &mut Runtime<State>, e: &ElementInfo) {
    let (x, y) = centre(e);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// The words of `e` are painted in `ink`: every glyph over it, as the window draws them this frame (a hover group's
/// colour is paint, not the text's own colour).
fn painted_in(rt: &Runtime<State>, e: &ElementInfo, ink: Color, what: &str) {
    let r = e.rect;
    let want = ink.premul(1.0);
    let glyphs: Vec<[f32; 4]> = rt
        .instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        .map(|i| i.fill)
        .collect();
    assert!(!glyphs.is_empty(), "{what}: nothing painted");
    for got in glyphs {
        assert!(got.iter().zip(want).all(|(x, y)| (x - y).abs() < 4e-3), "{what}: {got:?} against Electron's {want:?}");
    }
}

fn said(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn conversation_on_screen(s: &State) -> Option<String> {
    s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone())
}

/// What a press may not change when the window cannot start a turn: the draft, the cards, what is on its way, the
/// conversation on screen.
fn untouched(s: &State) -> (String, usize, Option<Option<String>>, bool, Option<String>) {
    (s.draft.text.clone(), s.next_steps_gone.len(), s.flight.as_ref().map(|f| f.message.clone()), s.sending.is_pending(), conversation_on_screen(s))
}

// NextSteps.tsx `onHere` / `onStart` exist only where the conversation can take the turn now (Thread.tsx:1853 drops both
// while a turn runs); a press on a card drawn a moment before the window stopped being able to start one starts nothing:
// the person's draft stays as it was, the card stays, nothing is sent and the conversation on screen is the same one.
#[test]
fn do_it_here_and_start_pressed_after_the_window_stopped_being_able_to_start_a_turn_start_nothing() {
    let changes: [(&str, fn(&mut State)); 4] = [
        ("the turn started", |s| s.ledger.as_mut().unwrap().snapshot.running = true),
        ("a message went out", |s| {
            s.flight = Some(Flight { teammate_id: "tm_wren".into(), conversation_id: None, header: None, after_tip: None, message: Some("Go on.".into()) });
        }),
        ("an approval is waiting", |s| {
            s.pending_approvals = vec![locust_core::approval::Request {
                approval_id: "ap_1".into(),
                mission_id: "m1".into(),
                runtime: "codex".into(),
                kind: locust_core::approval::Kind::Command,
                summary: "Run a command".into(),
                detail: String::new(),
                cwd: None,
                requested_at: String::new(),
                always_covers: None,
                always_key: None,
                data_sent_says: None,
                reversible_says: None,
                patch: None,
                claude_input: None,
                skippable: false,
                answer_in: None,
                questions: Vec::new(),
            }];
        }),
        ("the route cannot run", |s| s.route_can_run = false),
    ];
    for (what, change) in changes {
        for button in ["next-step-here-", "next-step-start-"] {
            let mut rt = window(|_| {});
            assert!(may_start(&rt.state), "drawn where a turn can start");
            let target = control(&rt, button, 0);
            rt.update(|s, _| change(s));
            let before = untouched(&rt.state);
            press_at(&mut rt, &target);
            assert_eq!(untouched(&rt.state), before, "{button} pressed once {what}: nothing started, the draft and the card kept");
            assert_eq!(rt.state.draft.text, DRAFT);
            settle(&mut rt);
            assert_eq!(untouched(&rt.state), before, "{button} pressed once {what}: still nothing a frame on");
        }
    }
}

/// Electron starts the task and leaves the box alone. "Start" opens the new conversation's box first, which may hold a
/// message kept for it.
#[test]
fn do_it_here_and_start_send_the_task_alone_and_keep_what_is_in_the_box() {
    let task = protocol_tags::next_step_prompt(&protocol_tags::parse_next_steps(REPLY)[0]);
    for (button, kept) in [("next-step-here-", DRAFT), ("next-step-start-", "for later")] {
        let mut rt = window(|s| {
            s.selected_ready = true;
            s.route_can_run = true;
            s.test_send = Some(std::sync::Arc::new(|_, _| Err("The fixture starts nothing.".into())));
        });
        let teammate = rt.state.ledger.as_ref().unwrap().header.id.clone();
        rt.state.drafts.fill_at(&composer::draft_key(None, &teammate), "for later".into(), vec!["mine.md".into()]);
        rt.state.attached = vec!["mine.md".into()];
        let target = control(&rt, button, 0);
        press_at(&mut rt, &target);
        assert_eq!(rt.state.flight.as_ref().and_then(|f| f.message.clone()), Some(task.clone()), "{button}");
        assert_eq!(rt.state.draft.text, kept, "{button}");
        assert_eq!(rt.state.attached, ["mine.md"], "{button}");
        assert_eq!(rt.state.next_steps_gone.len(), 1, "{button}: its card goes");
    }
}

// NextSteps.tsx `away`: `setGone((before) => new Set([...before, step.title]))`, its own card and no other; a set, so a
// second press on the same card changes nothing more.
#[test]
fn the_cross_puts_away_its_own_card_only_and_a_second_press_changes_nothing_more() {
    let mut rt = window(|_| {});
    let away = control(&rt, "next-step-away-", 1);
    // Twice on the same card before the window draws again.
    let (x, y) = centre(&away);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.next_steps_gone.len(), 1, "{:?}", rt.state.next_steps_gone);
    assert!(rt.state.next_steps_gone.iter().all(|k| k.ends_with(&format!("::{SECOND}"))), "{:?}", rt.state.next_steps_gone);
    assert!(rt.state.flight.is_none() && rt.state.draft.text == DRAFT, "putting a card away sends nothing and keeps the draft");
    settle(&mut rt);
    let words = said(&rt);
    assert!(words.iter().any(|w| w == "1 suggested task") && words.iter().any(|w| w == FIRST), "{words:?}");
    assert!(!words.iter().any(|w| w == SECOND), "{words:?}");
    // The other card's own controls are still there and still act on it.
    assert!(control(&rt, "next-step-start-", 0).rect[2] > 0.0);
    // Pressed once its own card is gone (drawn a frame ago, the turn started since): still only its own card.
    let away = control(&rt, "next-step-away-", 0);
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = true);
    press_at(&mut rt, &away);
    assert_eq!(rt.state.next_steps_gone.len(), 2);
    assert!(rt.state.next_steps_gone.iter().any(|k| k.ends_with(&format!("::{FIRST}"))));
    assert!(rt.state.flight.is_none() && rt.state.draft.text == DRAFT);
}

// NextSteps.tsx:49 `title="Put it away"`; `.lc-iconbutton` (shell.css:17683-17699 at 3f8b2e0b2): muted ×, under the
// pointer `--lc-text-primary`; `.lc-iconbutton:active:not(:disabled) { transform: scale(0.94) }` (:267-269).
#[test]
fn the_cross_says_put_it_away_turns_primary_under_the_pointer_and_shrinks_while_held() {
    let rest = colour(&css(".lc-iconbutton", "color"));
    let hover = colour(&css(".lc-iconbutton:hover:not(:disabled)", "color"));
    let pressed: f32 = css(".lc-iconbutton:active:not(:disabled)", "transform").strip_prefix("scale(").and_then(|v| v.strip_suffix(')')).unwrap().parse().unwrap();
    let mut rt = window(|_| {});
    let away = control(&rt, "next-step-away-", 0);
    assert_eq!(away.help.as_deref(), Some("Put it away"), "the hover words");
    assert_eq!(away.label.as_deref(), Some(format!("Put away: {FIRST}").as_str()));
    let mark = |rt: &Runtime<State>| control(rt, "next-step-away-mark-", 0);
    assert_eq!(mark(&rt).text_color, Some(rest), "the × muted at rest");
    painted_in(&rt, &mark(&rt), rest, "the × drawn muted at rest");
    let (x, y) = centre(&away);
    rt.pointer_move(x, y);
    settle(&mut rt);
    painted_in(&rt, &mark(&rt), hover, "the × drawn in primary under the pointer");
    assert!((control(&rt, "next-step-away-", 0).scale - 1.0).abs() < 1e-3, "full size under the pointer, not held");
    rt.pointer_down(x, y);
    settle(&mut rt);
    let held = control(&rt, "next-step-away-", 0);
    assert!((held.scale - pressed).abs() < 1e-3, "held down: {} against Electron's {pressed}", held.scale);
    assert!(rt.state.next_steps_gone.is_empty(), "holding it puts nothing away yet");
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.next_steps_gone.len(), 1, "let go on it: its card put away");
}

// Thread.tsx:1853 passes `nextSteps` only when the conversation is not running, and :436 draws nothing without it: a
// turn that is still going has not finished suggesting (NextSteps.tsx's header). Once it is over the cards come.
#[test]
fn no_cards_while_a_turn_runs_and_they_come_once_it_is_over() {
    let mut rt = window(|s| s.ledger.as_mut().unwrap().snapshot.running = true);
    let keys: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).collect();
    assert!(!keys.iter().any(|k| k.starts_with("next-step")), "{keys:?}");
    assert!(!said(&rt).iter().any(|w| w.contains("suggested task") || w == FIRST || w.contains("locust-next")), "{:?}", said(&rt));
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = false);
    settle(&mut rt);
    let words = said(&rt);
    assert!(words.iter().any(|w| w == "2 suggested tasks") && words.iter().any(|w| w == FIRST) && words.iter().any(|w| w == SECOND), "{words:?}");
    assert_eq!(rt.state.draft.text, DRAFT, "the cards coming touch nothing");
}
