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
        Some("Nothing can run yet — install an AI agent from the list above."),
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
