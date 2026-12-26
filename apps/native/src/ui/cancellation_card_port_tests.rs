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
    // CSS max-content uses the actual glyph advance, not the ceiled
    // raster bounds. Position the 16-point gap from that fractional edge.
    let widest = rune::text::advance("Never started", type_::FACT_LABEL);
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

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

fn css_block(selector: &str) -> &'static str {
    SHELL.split_once(selector).unwrap().1.split_once('}').unwrap().0
}

fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

// case: CancellationCard.tsx:47–52, shell.css:26142–26175, the status uses the fixed interface tag style.
#[test]
fn stopped_is_a_fixed_size_interface_status_tag_in_both_themes() {
    let badge = css_block(".lc-tag,\n.lc-connectorhealth__state {");
    assert!(badge.contains("font-family: var(--lc-font-ui)"));
    assert!(badge.contains("font-size: 12px"));
    assert!(badge.contains("font-weight: 500"));
    assert!(badge.contains("border: 0"));
    let _font = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [false, true] {
        for smoothing in SMOOTHINGS {
            let mut rt = Runtime::with_text(
                (Summary::default(), dark),
                |(summary, dark), _| col().w_full().child(card(summary, true, None, &Palette::new(*dark))),
                (800.0, 500.0),
                Env::new(dark, 1.0),
                fonts(smoothing),
            );
            rt.frame(0.0);
            let items = rt.elements();
            let tag = node(&items, "stopped-tag");
            assert_eq!(tag.border_width, 0.0);
            assert_eq!(tag.fill, rune::Color::TRANSPARENT);
            let stopped = words(&items, "Stopped");
            let expected = rune::TextStyle {
                size: 12.0, weight: 500.0, line_height: 12.0 * type_::LEADING, ..type_::BODY
            };
            // Measure with the actual app face and smoothing, not Rune's global fallback font.
            let mut typesetter = fonts(smoothing);
            let (width, _) = typesetter.measure("Stopped", expected, 1.0);
            near(stopped.target[2], width);
            near(stopped.target[3], expected.line_height);
        }
    }
}

// case: shell.css:26142–26175, .lc-tag at weight 500. "Stopped" is as wide at 500 as at 400, so the test compares
// the drawn glyphs themselves with the same word set at each weight.
#[test]
fn the_stopped_tag_is_drawn_at_weight_500_not_400() {
    let _font = rune::text::with_families("Figtree", "Geist Mono");
    fn glyph_sizes<S: 'static>(rt: &Runtime<S>, bounds: [f32; 4]) -> Vec<(i32, i32)> {
        let [x, y, w, h] = bounds;
        rt.instances.iter()
            .filter(|i| i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0] >= x - 1.0 && i.rect[0] < x + w && i.rect[1] >= y - 4.0 && i.rect[1] < y + h + 4.0)
            .map(|i| ((i.rect[2] * 100.0).round() as i32, (i.rect[3] * 100.0).round() as i32))
            .collect()
    }
    let mut rt = Runtime::with_text(
        (Summary::default(), true),
        |(summary, dark), _| col().w_full().child(card(summary, true, None, &Palette::new(*dark))),
        (800.0, 500.0),
        Env::new(true, 1.0),
        fonts(type_::SMOOTHING),
    );
    rt.frame(0.0);
    let items = rt.elements();
    let drawn = glyph_sizes(&rt, words(&items, "Stopped").target);
    let alone = |weight: f32| {
        let mut rt = Runtime::with_text(weight, |weight, _| {
                let style = rune::TextStyle { size: 12.0, weight: *weight, line_height: 12.0 * type_::LEADING, ..type_::BODY };
                col().child(text("Stopped").font(style).key("w"))
            },
            (200.0, 100.0), Env::new(true, 1.0), fonts(type_::SMOOTHING));
        rt.frame(0.0);
        let bounds = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("w")).expect("word").target;
        glyph_sizes(&rt, bounds)
    };
    let (medium, regular) = (alone(500.0), alone(400.0));
    assert_eq!(drawn.len(), 7, "seven glyphs of Stopped");
    assert_ne!(medium, regular, "the two weights must draw differently for this test to mean anything");
    assert_eq!(drawn, medium, "the tag draws Stopped at weight 500");
}

fn glyph_counts<S: 'static>(rt: &Runtime<S>, bounds: [f32; 4]) -> Vec<usize> {
    let [x, y, w, h] = bounds;
    let line = type_::BODY.line_px();
    let mut counts = vec![0; (h / line).round() as usize];
    for glyph in rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
        && i.rect[0] >= x - 1.0 && i.rect[0] < x + w && i.rect[1] >= y && i.rect[1] < y + h)
    {
        if let Some(count) = counts.get_mut(((glyph.rect[1] - y) / line).floor() as usize) {
            *count += 1;
        }
    }
    while counts.last() == Some(&0) {
        counts.pop();
    }
    counts
}

// case: CancellationCard.tsx:136–139,160–188 and shell.css:15317–15323,15339–15345;
// both notes pretty-wrap, including at widths that otherwise strand the last word.
#[test]
fn the_unknown_effect_and_record_notes_use_pretty_wrapping() {
    assert!(css_block(".lc-cancel__note {").contains("text-wrap: pretty"));
    assert!(css_block(".lc-approval__note {").contains("text-wrap: pretty"));
    let _font = rune::text::with_families("Figtree", "Geist Mono");
    let names = [cancellation::UNKNOWN_EFFECT, cancellation::IN_THE_RECORD];
    for smoothing in SMOOTHINGS {
        let mut actual = Runtime::with_text(
            Summary { interrupted: vec!["pnpm test".into()], ..Default::default() },
            |summary, _| col().w_full().child(card(summary, true, None, &Palette::new(true))),
            (250.0, 460.0),
            Env::new(true, 1.0),
            fonts(smoothing),
        );
        let oracle = |name: &'static str, pretty| Runtime::with_text(
            (name, pretty),
            |&(name, pretty), _| {
                let text = text(name).font(type_::BODY).wrap();
                if pretty { text.pretty_lines() } else { text }
            },
            (250.0, 300.0),
            Env::new(true, 1.0),
            fonts(smoothing),
        );
        let mut probes = names.map(|name| [oracle(name, true), oracle(name, false)]);
        let mut witnessed = [false; 2];
        for width in (250..=710).step_by(2) {
            actual.set_viewport((width as f32, 460.0), 1.0);
            actual.frame(0.0);
            let items = actual.elements();
            for (i, name) in names.into_iter().enumerate() {
                if witnessed[i] { continue; }
                let note = words(&items, name);
                // Keep comparing the same padded paragraph box after its text
                // and its padding become separate elements.
                let bounds = match note.parent.and_then(|i| items.get(i)) {
                    Some(parent) if parent.key.as_deref() == Some("stopped-record-note") => parent.rect,
                    _ => note.rect,
                };
                let content_width = bounds[2] - if i == 0 { 0.0 } else { 24.0 };
                let [pretty, plain] = probes[i].each_mut().map(|rt| {
                    rt.set_viewport((content_width, 300.0), 1.0);
                    rt.frame(0.0);
                    glyph_counts(rt, words(&rt.elements(), name).rect)
                });
                if pretty != plain {
                    assert_eq!(glyph_counts(&actual, bounds), pretty, "the drawn note breaks differently at {width}px");
                    witnessed[i] = true;
                }
            }
            if witnessed == [true; 2] { break; }
        }
        assert_eq!(witnessed, [true; 2], "the widths must distinguish plain and pretty wrapping for both notes");
    }
}

// case: CancellationCard.tsx:160–188 and shell.css:2826–2836,15317–15323.
// The notice is a padded paragraph below the receipt grid, not a padded glyph box.
#[test]
fn the_stopped_notices_keep_padding_outside_their_text_boxes() {
    let _font = rune::text::with_families("Figtree", "Geist Mono");
    assert!(css_block(".lc-approval__note {").contains("margin: 0"));
    assert!(css_block(".lc-approval__note {").contains("padding: 0 var(--lc-space-5) var(--lc-space-5)"));
    for dark in [false, true] {
        let mut state = State::default();
        crate::scenes::thread_stopped_scene(&mut state);
        state.appearance = Some(dark);
        let mut rt = Runtime::with_text(
            state,
            |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(s.appearance.unwrap()), s),
            (828.0, 800.0),
            Env::new(dark, 1.0),
            fonts(type_::SMOOTHING),
        );
        rt.frame(0.0);
        let items = rt.elements();
        let l = crate::look::controls::Look::new(dark);
        let pad = l.t.px("space-5");
        let [record, finish] = [cancellation::IN_THE_RECORD, cancellation::MAY_STILL_FINISH]
            .map(|line| words(&items, line));
        let [p, q] = [record, finish].map(|line| &items[line.parent.expect("notice paragraph")]);
        let facts = node(&items, "stopped-facts");
        near(p.rect[1] - (facts.rect[1] + facts.rect[3]), type_::BODY.size);
        near(q.rect[1], p.rect[1] + p.rect[3]);
        for (line, paragraph) in [(record, p), (finish, q)] {
            near(line.rect[0] - paragraph.rect[0], pad);
            near(line.rect[1], paragraph.rect[1]);
            near(line.rect[2], paragraph.rect[2] - 2.0 * pad);
            near(line.rect[3] + pad, paragraph.rect[3]);
            near(paragraph.rect[0], facts.rect[0]);
        }
        assert_eq!(record.text_color, Some(l.c("text-muted")));
        assert_eq!(finish.text_color, Some(l.c("amber-text")));
    }
}


#[test]
fn job231_cancellation_values_cap_at_sixty_unrounded_zero_advances(){
    let _font=rune::text::with_families("Inter","Inter");
    let mut rt=Runtime::new(Summary{settled:vec!["word ".repeat(200)],interrupted:vec!["unfinished".into()],..Default::default()},|s,_|
        col().w_full().child(card(s,true,None,&Palette::new(true))),
        (1200.0,2000.0),Env::new(true,1.0));
    rt.frame(0.016);rt.settle_all();rt.frame(0.016);
    let nodes=rt.elements();
    let index=nodes.iter().position(|e|e.key.as_deref()==Some("stopped-fact-Finished")).unwrap();
    let value=nodes.iter().filter(|e|e.parent==Some(index)).nth(1).unwrap();
    let cap=rune::text::advance("0",type_::BODY)*60.0;
    assert!((value.rect[2]-cap).abs()<0.6,"the actual capped value {:?}, exact {cap}",value.rect);
}
