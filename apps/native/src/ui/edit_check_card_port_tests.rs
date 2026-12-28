//! The EditCheckCard.tsx output in the window, and the actual Send press with no installed agent.
use super::*;
use rune::{ElementInfo, Env, Runtime};

fn row_named<'a>(items: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    items.iter().find(|el| el.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn check_pane() -> LedgerPane {
    LedgerPane {
        cold_tip: None,
        header: Teammate {
            id: "tm_wren".into(),
            name: "Wren".into(),
            role: String::new(),
            runtime: Some("codex".into()),
            model: None,
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        },
        conversation: Conversation { conversation_id: Some("m1".into()), turns: vec![] },
        items: vec![],
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { tip: "m1".into(), ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    }
}

// CSS-only supplement to judges-see-the-check.test.tsx:113, already a named Compare case in Rust.
#[test]
fn a_running_check_is_a_quiet_status_under_the_turn() {
    let mut s = State::default();
    s.ledger = Some(check_pane());
    s.running_checks.insert("m1".into(), "npm test".into());
    let mut rt = Runtime::new(
        s,
        |s, _| message_column(&[], "Wren", &Palette::new(true), s),
        (800.0, 500.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let items = rt.elements();
    let status = row_named(&items, "edit-check-running");
    let rule = row_named(&items, "edit-check-rule");
    let sentence = row_named(&items, "edit-check-words");
    let l = Look::new(true);
    assert_eq!(status.role, "status");
    assert_eq!(sentence.text.as_deref(), Some("Running the check npm test after this turn…"));
    assert_eq!(sentence.text_color, Some(l.c("text-muted")));
    assert!(!items.iter().any(|el| el.text.as_deref().is_some_and(|s| s.contains("Send to"))));
    // shell.css:10609–10617, .lc-diagnostic
    assert_eq!(status.fill, rune::Color::TRANSPARENT);
    assert_eq!(status.border_width, 0.0);
    assert_eq!(rule.rect[2], 2.0);
    assert_eq!(rule.fill, l.c("border-card"));
}

fn failed_sample(lines: Vec<String>, tip: bool) -> Runtime<State> {
    let mut s = State::default();
    // The real composer reaches its ordinary no-agent refusal. No fake engine,
    // install, process-wide state, or external transport is necessary.
    s.nothing_installed = true;
    let mut pane = check_pane();
    if !tip {
        pane.snapshot.tip = "m2".into();
    }
    pane.items.push(ledger::Item::EditCheck {
        mission_id: "m1".into(),
        command: "npm test".into(),
        outcome: EditCheckOutcome::Failed,
        new_lines: lines,
        unchanged: false,
        first: true,
        fix: None,
    });
    s.ledger = Some(pane);
    let mut rt = Runtime::new(
        s,
        |s, _| message_column(&s.ledger.as_ref().expect("the test thread").items, "Locust", &Palette::new(true), s),
        (800.0, 500.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

#[test]
fn the_failing_check_output_scrolls_after_220_points_and_has_no_second_box() {
    let lines: Vec<_> = (1..=40).map(|line| format!("test {line} failed: keep its words")).collect();
    let rt = failed_sample(lines, false);
    let items = rt.elements();
    let l = Look::new(true);
    let rule = row_named(&items, "edit-check-rule");
    let shield = row_named(&items, "edit-check-shield");
    let output = row_named(&items, "edit-check-output");
    let body_text = items.iter().find(|el| el.text.as_deref().is_some_and(|text| text.starts_with("test 1 failed:"))).unwrap();
    assert_eq!(body_text.text_color, Some(l.c("text-secondary")));
    assert_eq!(output.fill, rune::Color::TRANSPARENT);
    assert_eq!(output.border_width, 0.0);
    assert!((output.rect[3] - 220.0).abs() < 0.5, "{:?}", output.rect); // shell.css:10579–10587
    assert!(body_text.rect[3] > output.rect[3], "the original output is still present inside its scroller");
    assert!((shield.rect[0] - rule.rect[0] - 10.0).abs() < 0.5);
    assert_eq!(&shield.rect[2..], &[12.0, 12.0]); // EditCheckCard.tsx:92
    assert!(rt.find("edit-check-send-m1").is_none(), "a past turn must not offer a follow-up");
}

#[test]
fn a_failing_check_sends_its_follow_up_only_when_pressed_on_the_current_turn() {
    let fail = "TypeError: summarize is not a function";
    let mut rt = failed_sample(vec![fail.into()], true);
    assert!(rt.state.draft.text.is_empty(), "rendering does not send or replace the draft");
    let (x, y) = rt.find("edit-check-send-m1").expect("the check offers Send on the current turn");
    let items = rt.elements();
    let button = row_named(&items, "edit-check-send-m1");
    assert_eq!(button.role, "button");
    assert_eq!(button.label.as_deref(), Some("Send to the teammate"));
    assert_eq!(button.rect[3], 30.0); // shell.css:686–700
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(
        rt.state.draft.text,
        "After your last turn, the project's check `npm test` failed:\n\n    TypeError: summarize is not a function\n\nFix what your change caused and say what you changed. Locust runs the check again after your turn."
    );
    assert_eq!(
        rt.state.composer_note.as_deref(),
        Some("Nothing can run yet — install an AI agent in Settings."),
        "the press handed off to the real composer, which refused the unrunnable route"
    );
    rt.update(|s, _| {
        s.draft.replace_text("leave this alone");
        s.running_checks.insert("m1".into(), "npm test".into());
    });
    rt.frame(0.05);
    assert!(rt.find("edit-check-send-m1").is_none(), "hidden while another check is running");
    assert_eq!(rt.state.draft.text, "leave this alone");
}

#[test]
#[ignore = "opt-in comparison render; run this test alone with JOB47_RENDER_DIR"]
fn render_edit_check_card_for_job47() {
    let Ok(dir) = std::env::var("JOB47_RENDER_DIR") else { return };
    let out = std::path::Path::new(&dir).join("edit-check-card.png");
    let out = out.to_string_lossy();
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..AppSpec::new("Edit check fixture", (720.0, 380.0), State::default, |s, _| {
            let l = Look::new(true);
            col().w_full().h_full().fill(l.c("bg-app")).child(card(
                "m1", "npm test", EditCheckOutcome::Failed,
                &["TypeError: summarize is not a function".into(), "Expected 2, received 1".into()],
                false, false, None, true, Some("Wren"), &Palette::new(true), s,
            ))
        })
    }).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap", &out, "--crop", "edit-check-card-m1", "--scale", "1", "--at", "0"].map(str::to_owned).into()
    ));
}

// CSS-only: EditCheckCard.tsx:61–82, shell.css:10609–10617,19019–19033.
#[test]
fn a_settled_check_is_a_13_point_note_with_a_12_point_shield_in_its_own_tone() {
    for dark in [true, false] {
        for (outcome, lines, unchanged, expected, tone) in [
            (EditCheckOutcome::Passed, &[][..], false, "The check npm test passed after this turn.", "text-muted"),
            (EditCheckOutcome::TimedOut, &[][..], false,
                "The check npm test ran past three minutes and was stopped, so it said nothing about this turn.", "amber-text"),
            (EditCheckOutcome::CouldNotRun, &["Permission denied".to_owned()][..], false,
                "The check npm test could not be run: Permission denied. Change it in Settings.", "amber-text"),
            (EditCheckOutcome::Failed, &["old failure".to_owned()][..], true,
                "The check npm test still fails after this turn, with nothing new in it.", "amber-text"),
        ] {
            let mut s = State::default();
            let mut pane = check_pane();
            pane.items.push(ledger::Item::EditCheck {
                mission_id: "m1".into(),
                command: "npm test".into(),
                outcome,
                new_lines: lines.to_vec(),
                unchanged,
                first: false,
                fix: None,
            });
            s.ledger = Some(pane);
            let mut rt = Runtime::new(
                (s, dark),
                |(s, dark), _| message_column(&s.ledger.as_ref().unwrap().items, "Wren", &Palette::new(*dark), s),
                (900.0, 500.0),
                Env::new(dark, 1.0),
            );
            rt.frame(0.0);
            let items = rt.elements();
            let l = Look::new(dark);
            let words = row_named(&items, "edit-check-words");
            let shield = row_named(&items, "edit-check-shield");
            let rule = row_named(&items, "edit-check-rule");
            assert_eq!(words.text.as_deref(), Some(expected));
            assert_eq!(words.text_color, Some(l.c(tone)));
            assert!((words.rect[3] - (13.0 * 1.55)).abs() < 0.5, "{:?}", words.rect);
            assert_eq!(&shield.rect[2..], &[12.0, 12.0]);
            assert_eq!(rule.rect[2], 2.0);
            assert_eq!(rule.fill, l.c("border-card"));
            assert!(rt.find("edit-check-send-m1").is_none());
        }
    }
}

#[test]
fn a_press_on_the_last_drawn_check_cannot_send_to_a_new_tip() {
    let mut rt = failed_sample(vec!["failed before the thread moved".into()], true);
    let (x, y) = rt.find("edit-check-send-m1").unwrap();
    rt.pointer_down(x, y);
    rt.state.ledger.as_mut().unwrap().snapshot.tip = "m2".into();
    rt.state.draft.replace_text("the newer turn's draft");
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "the newer turn's draft");
    assert!(rt.state.composer_note.is_none());
    assert!(rt.find("edit-check-send-m1").is_none());
}

#[test]
fn a_press_on_a_replaced_check_cannot_send_the_old_failure() {
    let mut rt = failed_sample(vec!["a diagnostic that has now changed".into()], true);
    let (x, y) = rt.find("edit-check-send-m1").unwrap();
    rt.pointer_down(x, y);
    let [ledger::Item::EditCheck { new_lines, .. }] = rt.state.ledger.as_mut().unwrap().items.as_mut_slice() else {
        panic!("one live failed check");
    };
    *new_lines = vec!["the replacement diagnostic".into()];
    rt.state.draft.replace_text("not the old prompt");
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "not the old prompt");
    assert!(rt.state.composer_note.is_none());
    assert!(rt.find("edit-check-send-m1").is_some(), "the replacement still offers Send");
}

#[test]
fn a_press_on_the_last_drawn_check_cannot_send_while_another_check_runs() {
    let mut rt = failed_sample(vec!["old diagnostic".into()], true);
    let (x, y) = rt.find("edit-check-send-m1").unwrap();
    rt.pointer_down(x, y);
    rt.state.running_checks.insert("m1".into(), "npm test".into());
    rt.state.draft.replace_text("keep the draft");
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "keep the draft");
    assert!(rt.state.composer_note.is_none());
    assert!(rt.find("edit-check-send-m1").is_none());
}

// case: EditCheckCard.tsx:70–86 and shell.css:10609–10617: the real diagnostic
// inherits pretty wrapping, including when the sentence contains a mono command.
#[test]
fn the_check_uses_pretty_wrapping_for_its_mixed_font_sentence() {
    const COMMAND: &str = "npm test";
    const BEFORE: &str = "The check ";
    const AFTER: &str = " ran past three minutes and was stopped, so it said nothing about this turn.";
    fn painted_lines<S: 'static>(rt: &Runtime<S>) -> Vec<usize> {
        let [x, y, w, h] = row_named(&rt.elements(), "edit-check-words").rect;
        let line = diagnostic_text(&Look::new(true)).line_px();
        let mut counts = vec![0; (h / line).round() as usize];
        for glyph in rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
            && i.rect[0] >= x - 1.0 && i.rect[0] < x + w && i.rect[1] >= y && i.rect[1] < y + h)
        {
            if let Some(count) = counts.get_mut(((glyph.rect[1] - y) / line).floor() as usize) {
                *count += 1;
            }
        }
        // A root text element can stretch beyond its last painted line.
        while counts.last() == Some(&0) {
            counts.pop();
        }
        counts
    }

    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    assert!(css.split(".lc-diagnostic {").nth(1).unwrap().split('}').next().unwrap().contains("text-wrap: pretty"));
    let mut witnesses = 0;
    for width in (150..=460).step_by(2) {
        let mut actual = Runtime::new(State::default(), |s, _| {
            card("m1", COMMAND, EditCheckOutcome::TimedOut, &[], false, false, None, false, None, &Palette::new(true), s)
        }, (width as f32, 160.0), Env::new(true, 1.0));
        actual.frame(0.0);
        let used = row_named(&actual.elements(), "edit-check-words").rect[2];
        let oracle = |pretty| {
            let mut rt = Runtime::new(pretty, |&pretty, _| {
                let l = Look::new(true);
                let line = format!("{BEFORE}{COMMAND}{AFTER}");
                let span = rune::Span::new(BEFORE.len(), BEFORE.len() + COMMAND.len()).mono();
                let node = rune::rich(line, vec![span]).key("edit-check-words").font(diagnostic_text(&l))
                    .color(l.c("amber-text")).wrap();
                if pretty { node.pretty_lines() } else { node }
            }, (used, 160.0), Env::new(true, 1.0));
            rt.frame(0.0);
            painted_lines(&rt)
        };
        let pretty = oracle(true);
        let plain = oracle(false);
        if plain != pretty {
            witnesses += 1;
            assert_eq!(painted_lines(&actual), pretty, "the real card uses a different break at {used}pt");
            if witnesses == 3 { break; }
        }
    }
    assert!(witnesses > 0, "the widths must distinguish plain and pretty wrapping");
}

#[inline(never)]
fn c601_state(no_agent: bool) -> State {
    let mut s = State::default();
    s.nothing_installed = no_agent;
    s.browser.initialized = true;
    let mut pane = check_pane();
    pane.items.push(ledger::Item::EditCheck {
        mission_id: "m1".into(), command: "npm test".into(), outcome: EditCheckOutcome::Failed,
        new_lines: vec!["The fixture check failed.".into()], unchanged: false, first: true, fix: None,
    });
    s.ledger = Some(pane);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.draft.replace_text("My next message");
    s.attached = vec!["next-message-only.txt".into()];
    s.test_send = Some(std::sync::Arc::new(|_, _| Err("Fixture refused".into())));
    s
}

#[inline(never)]
fn c601_window(no_agent: bool) -> Box<Runtime<State>> {
    Box::new(Runtime::new(
        c601_state(no_agent),
        |s, _| message_column(&s.ledger.as_ref().expect("the check thread").items, "Wren", &Palette::new(true), s),
        (800.0, 500.0), Env::new(true, 1.0),
    ))
}

#[test]
fn c601_a_refused_failed_check_leaves_the_existing_composer_packet() {
    let mut rt = c601_window(true);
    rt.frame(0.0);
    let draft = rt.state.draft.clone();
    let (x, y) = rt.find("edit-check-send-m1").expect("the check offers Send");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.composer_note.as_deref(), Some("Nothing can run yet — install an AI agent in Settings."));
    assert_eq!(rt.state.draft, draft);
    assert_eq!(rt.state.attached, ["next-message-only.txt"]);
}

#[test]
fn c601_a_failed_check_asks_only_its_own_words_not_the_next_messages_file() {
    let mut rt = c601_window(false);
    rt.frame(0.0);
    let wanted = edit_check_follow_up("npm test", &["The fixture check failed.".into()], true);
    let (x, y) = rt.find("edit-check-send-m1").expect("the check offers Send");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.flight.as_ref().expect("the check follow-up reached admission").message.as_deref(), Some(wanted.as_str()));
    assert_eq!(rt.state.draft.text, "My next message");
    assert_eq!(rt.state.attached, ["next-message-only.txt"]);
}

#[test]
fn c601_a_late_failed_check_refusal_does_not_return_its_card_words_into_the_next_draft() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let mut rt = c601_window(false);
    let (sent, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    rt.state.test_send = Some(Arc::new(move |_, prompt| {
        sent.send(prompt).unwrap();
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("Fixture refused before start".into())
    }));
    let (wake, landed) = mpsc::channel();
    rt.state.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    rt.frame(0.0);
    let (x,y) = rt.find("edit-check-send-m1").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.0);
    assert!(entered.recv_timeout(Duration::from_secs(20)).unwrap().contains("The fixture check failed."));
    assert_eq!(rt.state.draft.text, "My next message");
    release.send(()).unwrap();
    landed.recv_timeout(Duration::from_secs(20)).unwrap();
    rt.update_if(|s,tx| poll(s,0.0,tx));
    rt.frame(0.016);
    assert!(rt.state.flight.is_none());
    assert_eq!(rt.state.draft.text,"My next message");
    assert_eq!(rt.state.attached,["next-message-only.txt"]);
}

#[test]
fn c601_a_deferred_cloud_route_never_falls_back_to_local_with_an_explicit_packet() {
    let mut rt = c601_window(false);
    rt.state.cloud.codex.on = true;
    rt.frame(0.0);
    let draft = rt.state.draft.clone();
    let (x,y) = rt.find("edit-check-send-m1").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.0);
    assert!(rt.state.flight.is_none());
    assert_eq!(rt.state.composer_note.as_deref(),Some("This action needs the conversation's normal send route."));
    assert_eq!(rt.state.draft,draft);
    assert_eq!(rt.state.attached,["next-message-only.txt"]);
}


#[test]
fn c601_an_unrelated_cloud_switch_does_not_refuse_a_real_codex_card() {
    let mut rt=c601_window(false);
    rt.state.cloud.on=true; // Unused Claude maker switch, not the Codex conversation's route.
    rt.frame(0.0);
    let (x,y)=rt.find("edit-check-send-m1").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.0);
    assert!(rt.state.flight.is_some(),"the unrelated cloud toggle cannot block the local Codex card");
    assert_eq!(rt.state.draft.text,"My next message");
}

#[test]
fn c601_a_check_send_cannot_be_counted_as_an_unrelated_scout_comment() {
    for explicit_pending in [true,false] {
        let mut rt=c601_window(false);
        if explicit_pending {
            rt.state.scout.pending_send_card_id=Some("fixture-scout-card".into());
        } else {
            rt.state.scout.composer_card=Some(("fixture-scout-card".into(),"tm_wren".into(),None));
        }
        rt.frame(0.0);
        let (x,y)=rt.find("edit-check-send-m1").unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.0);
        assert!(rt.state.flight.is_some());
        assert!(rt.state.scout.in_flight_comment_card.is_none(),"the check is not the separate Scout card's comment");
        if explicit_pending {assert_eq!(rt.state.scout.pending_send_card_id.as_deref(),Some("fixture-scout-card"));}
        else {assert_eq!(rt.state.scout.composer_card.as_ref().map(|card|card.0.as_str()),Some("fixture-scout-card"));}
    }
}
