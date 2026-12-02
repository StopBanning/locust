//! Code-only layout comparisons, Electron shell.css .lc-card.is-standing, .lc-card__head,
//! .lc-tag, .lc-receipt and .lc-cancel__note at 3f8b2e0b2. Behavior has its own named cases.
use super::*;
use rune::{ElementInfo, Env, Runtime};

fn rendered() -> Vec<ElementInfo> {
    let items = vec![
        ledger::Item::User("Bring the tests up to date".into()),
        ledger::Item::Note { level: String::new(), text: "Stopped".into() },
    ];
    let mut rt = Runtime::new(
        (State::default(), items),
        |(s, items), _| message_column(items, "Wren", &Palette::new(true), s),
        (800.0, 500.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements()
}

fn node<'a>(items: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    items.iter().find(|el| el.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn words<'a>(items: &'a [ElementInfo], phrase: &str) -> &'a ElementInfo {
    items.iter().find(|el| el.text.as_deref() == Some(phrase)).unwrap_or_else(|| panic!("no {phrase}"))
}

fn near(observed: f32, expected: f32) {
    assert!((observed - expected).abs() < 0.5, "drawn {observed}, CSS {expected}");
}

#[test]
fn the_real_thread_shows_a_standing_receipt_with_no_actions() {
    let items = rendered();
    let l = crate::look::controls::Look::new(true);
    let rule = node(&items, "stopped-rule");
    let card = &items[rule.parent.expect("the rule has a card")];
    assert_eq!(card.fill, rune::Color::TRANSPARENT);
    assert_eq!(card.radius, 0.0);
    assert_eq!(card.border_width, 0.0);
    near(rule.rect[0], card.rect[0]);
    near(rule.rect[1], card.rect[1]);
    near(rule.rect[2], 2.0); // .lc-card.is-standing, shell.css:18229–18238
    near(rule.rect[3], card.rect[3]);
    assert_eq!(rule.fill, l.c("border-card"));
    let title = words(&items, "This run was stopped");
    near(title.rect[0] - rule.rect[0], 2.0 + 8.0 + 12.0);
    assert!(!items.iter().any(|el| {
        el.path.starts_with(&format!("{}/", card.path)) && el.role == "button"
    }));
}

#[test]
fn a_stopped_receipt_has_the_amber_title_and_small_state_dot() {
    let items = rendered();
    let l = crate::look::controls::Look::new(true);
    let title = words(&items, "This run was stopped");
    let tag = words(&items, "Stopped");
    let dot = node(&items, "stopped-dot");
    // shell.css:15191,26142–26175
    for text in [title, tag] {
        assert_eq!(text.text_color, Some(l.c("amber-text")));
    }
    assert_eq!(dot.fill, l.c("amber-text"));
    near(dot.rect[2], 6.0);
    near(dot.rect[3], 6.0);
    near(tag.rect[0] - (dot.rect[0] + dot.rect[2]), 6.0);
}

#[test]
fn the_stopped_badge_dot_sits_at_fifty_five_percent_of_its_own_line() {
    // CSS-only: shell.css:26142–26175 sets 12/500 UI text and center (3px, 55%).
    let items = rendered();
    let tag = node(&items, "stopped-tag");
    let dot = node(&items, "stopped-dot");
    near(dot.rect[0] + 3.0 - tag.rect[0], 3.0);
    assert!((dot.rect[1] + 3.0 - tag.rect[1] - tag.rect[3] * 0.55).abs() < 0.05);
}

#[test]
fn the_receipt_grid_and_uncertainty_note_match_the_css() {
    // Keep Rune’s measured font on this test thread while the window lays out.
    let _font = rune::text::with_families("Inter", "Inter");
    let mut rt = Runtime::new(
        Summary { settled: vec!["README.md".into()], interrupted: vec!["pnpm test".into()], never_started: 1, ..Default::default() },
        |s, _| col().w_full().child(card(s, true, None, &Palette::new(false))),
        (800.0, 500.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    let items = rt.elements();
    let l = crate::look::controls::Look::new(false);
    let finished = words(&items, "Finished");
    let cut = words(&items, "Cut off");
    let never = words(&items, "Never started");
    let value = words(&items, "1 planned step");
    // shell.css:2826–2849 sets a max-content label column then 16px. Last override :25913–25951
    // puts every heading in UI 12/600, secondary ink.
    let widest = rune::text::measure("Never started", &[], type_::FACT_LABEL, None).0;
    near(never.rect[2], widest);
    near(value.rect[0] - never.rect[0], widest + 16.0);
    for label in [finished, cut, never] {
        near(label.rect[0], never.rect[0]);
        assert_eq!(label.text_color, Some(l.c("text-secondary")));
    }
    let unknown = words(&items, "Started and never reported back — whether it took effect is unknown.");
    let record = words(&items, "Everything up to this point is in the durable record. Nothing is rolled back — this build does not snapshot the workspace, so undoing a change is yours to do.");
    // .lc-cancel__note and .lc-approval__note, shell.css:15317–15345
    for text in [unknown, record] {
        assert_eq!(text.text_color, Some(l.c("text-muted")));
    }
}

#[test]
#[ignore = "opt-in comparison render; run this test alone with JOB47_RENDER_DIR"]
fn render_cancellation_card_for_job47() {
    let Ok(dir) = std::env::var("JOB47_RENDER_DIR") else { return };
    let out = std::path::Path::new(&dir).join("cancellation-card.png");
    let out = out.to_string_lossy();
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..AppSpec::new("Cancellation fixture", (720.0, 380.0), || Summary {
            settled: vec!["README.md".into()],
            interrupted: vec!["pnpm test".into()],
            never_started: 1,
            plan: Some((1, 1, 3)),
            ..Default::default()
        }, |summary: &Summary, _| {
            let l = crate::look::controls::Look::new(true);
            col().w_full().h_full().fill(l.c("bg-app")).child(card(summary, true, Some("5:08 PM"), &Palette::new(true)))
        })
    }).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap", &out, "--crop", "stopped-card", "--scale", "1", "--at", "0"].map(str::to_owned).into()
    ));
}
