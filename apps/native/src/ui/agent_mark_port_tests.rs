use super::*;
use rune::{ElementInfo, Env, Runtime, TextStyle};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn declaration<'a>(css: &'a str, selector: &str, property: &str) -> &'a str {
    let rule = css.rfind(&format!("\n{selector} {{")).expect(selector);
    css[rule..].split_once('}').unwrap().0.lines().find_map(|line| {
        let (name, value) = line.trim().split_once(':')?;
        (name == property).then(|| value.trim().trim_end_matches(';'))
    }).expect(property)
}

fn token<'a>(value: &'a str) -> &'a str {
    value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).expect(value)
}

fn number(value: &str) -> f32 {
    value.strip_suffix("px").unwrap_or(value).parse().expect(value)
}

fn text_size(rule: &str) -> f32 {
    let name = token(declaration(CSS, rule, "font-size"));
    number(TOKENS.lines().find_map(|line| line.trim().strip_prefix(&format!("--lc-{name}: ")))
        .expect(name).trim_end_matches(';'))
}

pub(super) const READING: &str = "weekly window 64% used · resets 2099-11-04T06:36:18.000Z · 5-hour window 15% left · as of 2026-11-23T10:00:00.000Z";
const RESET: &str = "weekly window 64% used · resets 2020-11-04T06:36:18.000Z · as of 2020-11-03T10:00:00.000Z";

fn chip_window(reading: &str) -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    s.chip_hover = true;
    s.browser.initialized = true;
    s.teammates = vec![Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: Some("codex".into()),
        model: Some("gpt-6-astra".into()), account: None, busy: false, runs_in: "accept-edits".into(), folder: None,
    }];
    s.selected = 0;
    s.conversations.insert("tm_wren".into(), Conversation::default());
    s.usage_readings.insert("codex".into(), reading.into());
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(true)),
        (1200.0, 900.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn by_key<'a>(elements: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    elements.iter().find(|element| element.key.as_deref() == Some(key)).expect(key)
}

fn ink(e: &ElementInfo, rule: &str) {
    let l = crate::look::controls::Look::new(true);
    assert_eq!(e.text_color, Some(l.c(token(declaration(CSS, rule, "color")))), "{rule}");
}

// CSS-only layout: the real composer calls the card renderer, and the card paints its shadow.
#[test]
fn the_conversation_chip_opens_the_shadowed_card() {
    let rt = chip_window(READING);
    let rule = ".lc-agentcard";
    let card = rt.presented_pose("model-chip-card").expect("the composer must mount the shared AgentCard");
    let elements = rt.elements();
    assert_eq!(by_key(&elements, "model-chip-card").rect[2], number(declaration(CSS, rule, "width")));
    assert_eq!(card.shadows(), crate::look::controls::Look::new(true).t.shadows(token(declaration(CSS, rule, "box-shadow"))),
        "CSS uses the pending shadow and no invented layer");
}

// CSS-only typography: the two lines are not the same size, font or colour.
#[test]
fn the_account_name_and_ready_line_have_their_own_type_and_ink() {
    let rt = chip_window(READING);
    let elements = rt.elements();
    let name = by_key(&elements, "agent-card-name");
    let state = by_key(&elements, "agent-card-state");
    for (e, rule) in [(name, ".lc-agentcard__name"), (state, ".lc-agentcard__state")] {
        ink(e, rule);
        // Browser's body line height applies to both lines (tokens.css --lc-leading-prose: 1.55).
        assert!((e.rect[3] - text_size(rule) * 1.55).abs() <= 0.5, "{rule}: {:?}", e.rect);
    }
    assert_eq!(declaration(CSS, ".lc-agentcard__name", "font-weight"), "600");
    assert_eq!(declaration(CSS, ".lc-agentcard__state", "font-family"), "var(--lc-font-mono)");
    assert_eq!(name.rect[0], state.rect[0], "the state sits beneath the name");
    assert!(state.rect[1] > name.rect[1]);
}

// CSS-only colours: the warning changes the bar fill, never the percentage or the track.
#[test]
fn the_spent_warning_colours_its_bar_not_the_number_or_track() {
    let rt = chip_window("weekly window 100% used");
    let elements = rt.elements();
    let rule = ".lc-agentcard__percent";
    let figure = by_key(&elements, "usage-meter-0-figure");
    ink(figure, rule);
    assert_eq!(declaration(CSS, rule, "font-variant-numeric"), "tabular-nums");
    assert!((figure.rect[3] - text_size(rule) * 1.55).abs() <= 0.5, "{:?}", figure.rect);
    let track = by_key(&elements, "usage-meter-0-track");
    let fill = by_key(&elements, "usage-meter-0-fill");
    let l = crate::look::controls::Look::new(true);
    assert_eq!(track.fill, l.c(token(declaration(CSS, ".lc-agentcard__bar", "background"))));
    assert_eq!(fill.fill, l.c(token(declaration(CSS, ".lc-agentcard__window.is-spent .lc-agentcard__fill", "background"))));
}

// CSS-only captions: contrast changes on a reset, and the reading has its own maximum width and leading.
#[test]
fn reset_and_reading_captions_take_their_css_ink_and_space() {
    let rt = chip_window(RESET);
    let elements = rt.elements();
    let reset = elements.iter().find(|e| e.text.as_deref().is_some_and(|text| text.starts_with("reset since")))
        .expect("the reset's own caption");
    ink(reset, ".lc-agentcard__window.is-reset .lc-agentcard__resets");
    let read = by_key(&elements, "usage-meters-read");
    let rule = ".lc-agentcard__read";
    ink(read, rule);
    let font = crate::look::type_::SIDEBAR_CAPTION;
    assert_eq!(font.size, text_size(rule));
    let font = font.lh(text_size(rule) * number(declaration(CSS, rule, "line-height")));
    let ch = number(declaration(CSS, rule, "max-width").strip_suffix("ch").unwrap());
    assert!(read.rect[2] <= ch * rune::text::measure("0", &[], font, None).0 + 0.5, "{:?}", read.rect);
}

// case: uses consumption for bar width and warning tone, but names the remaining percentage
#[test]
fn antigravitys_card_writes_whats_left_and_fills_only_whats_used() {
    let said = "Gemini: 5-hour window 95% left · Gemini: weekly window 67% left · Claude and GPT: 5-hour window 100% left · Claude and GPT: weekly window 20% left · resets 2099-10-10T19:09:25Z · as of 2026-10-07T04:00:00Z";
    let now = chrono::DateTime::parse_from_rfc3339("2026-10-10T12:00:00Z").unwrap().with_timezone(&chrono::Utc);
    let mut rt = Runtime::new((said, now), |(said, now), _| {
        let l = crate::look::controls::Look::new(true);
        let card = agent_card("Antigravity", "Ready", Some(said), *now);
        draw(&l, "antigravity", &card, said, *now)
    }, (400.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let check = |label, number, fraction: f32, colour| {
        let meter = elements.iter().find(|e| e.text.as_deref() == Some(label)).unwrap();
        let key = meter.key.as_deref().unwrap().strip_suffix("-name").unwrap();
        assert_eq!(by_key(&elements, &format!("{key}-figure")).text.as_deref(), Some(number));
        let w = by_key(&elements, &format!("{key}-track")).rect[2];
        let f = by_key(&elements, &format!("{key}-fill"));
        assert!((f.rect[2] - w * fraction).abs() < 1.0, "{:?}", f.rect);
        assert_eq!(f.fill, crate::look::controls::Look::new(true).c(colour));
    };
    check("Gemini: 5-hour", "95% left", 0.05, "text-secondary");
    check("Claude and GPT: weekly", "20% left", 0.80, "amber");
    assert!(by_key(&elements, "usage-meters-read").text.as_deref().unwrap().starts_with("Read from your account at "));
    let help = by_key(&elements, "usage-meters").help.as_deref().unwrap();
    assert!(help.contains("95% of the Gemini: 5-hour window left"));
    assert!(help.contains("20% of the Claude and GPT: weekly window left"));
}

fn styled_card_window(
    view: fn(&bool, &mut rune::Cx<bool>) -> El,
    dark: bool,
    smoothing: rune::FontSmoothing,
) -> Runtime<bool> {
    styled_card_window_at(view, dark, smoothing, 1.0)
}

fn styled_card_window_at(
    view: fn(&bool, &mut rune::Cx<bool>) -> El,
    dark: bool,
    smoothing: rune::FontSmoothing,
    scale: f32,
) -> Runtime<bool> {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(dark, view, (500.0, 350.0), Env::new(dark, scale), fonts);
    rt.frame(0.0);
    rt
}

// case: shell.css:6882–6886 (3f8b2e0b2): the window label and its percent share a text baseline.
#[test]
fn the_usage_window_label_and_percent_share_their_baseline() {
    assert_eq!(declaration(CSS, ".lc-agentcard__window", "align-items"), "baseline");
    let measure = |rt: &Runtime<bool>, label, figure| {
        let elements = rt.elements();
        by_key(&elements, figure).rect[1] - by_key(&elements, label).rect[1]
    };
    for dark in [false, true] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            // Preserve subpixel baseline differences that both alignments can round to the
            // same point at 1×. The CSS geom test uses the same 4× scale on both trees.
            let rt = styled_card_window_at(|dark, _| {
                let now = chrono::DateTime::from_timestamp(1795428000, 0).unwrap();
                let card = agent_card("Codex", "Ready", Some(READING), now);
                draw(&crate::look::controls::Look::new(*dark), "codex", &card, READING, now)
            }, dark, smoothing, 4.0);
            let reference = styled_card_window_at(|_, _| {
                let leading = number(TOKENS.lines().find_map(|line| line.trim().strip_prefix("--lc-leading-prose: "))
                    .unwrap().trim_end_matches(';'));
                let label_size = text_size(".lc-agentcard__label");
                let figure_size = text_size(".lc-agentcard__percent");
                row().items_baseline()
                    .child(text("Weekly").key("reference-label")
                        .font((TextStyle { size: label_size, ..crate::look::type_::BODY }).lh(label_size * leading)))
                    .child(text("64%").key("reference-figure")
                        .font((TextStyle { size: figure_size, ..crate::look::type_::BODY }).mono().features("'tnum' 1").lh(figure_size * leading)))
            }, dark, smoothing, 4.0);
            let actual = measure(&rt, "usage-meter-0-name", "usage-meter-0-figure");
            let expected = measure(&reference, "reference-label", "reference-figure");
            assert!((actual - expected).abs() < 0.05, "label and figure baseline: {actual} vs {expected}");
        }
    }
}

// case: shell.css:6938–6945 (3f8b2e0b2): a long reading wraps within its own 30ch, not the card's full width.
#[test]
fn the_reading_wraps_before_it_fills_the_card() {
    const READING_WORDS: &str = "Read from your account at 10:00 AM while the last window was still current";
    for dark in [false, true] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = styled_card_window(|dark, _| {
                let now = chrono::DateTime::from_timestamp(1795428000, 0).unwrap();
                let mut card = agent_card("Codex", "Ready", Some(READING), now);
                card.read = Some(READING_WORDS.into());
                draw(&crate::look::controls::Look::new(*dark), "codex", &card, READING, now).key("read-card")
            }, dark, smoothing);
            let reference = styled_card_window(|_, _| {
                let rule = ".lc-agentcard__read";
                let cap = number(declaration(CSS, rule, "max-width").strip_suffix("ch").unwrap());
                let size = text_size(rule);
                let leading = number(declaration(CSS, rule, "line-height"));
                let font = (TextStyle { size, ..crate::look::type_::BODY }).lh(size * leading);
                let width = cap * rune::text::measure("0", &[], font, None).0;
                col().items_start()
                    .child(text(READING_WORDS).key("capped").font(font).wrap().max_w(width))
                    .child(text(READING_WORDS).key("unclamped").font(font))
            }, dark, smoothing);
            let elements = rt.elements();
            let read = by_key(&elements, "usage-meters-read");
            let ref_elements = reference.elements();
            let capped = by_key(&ref_elements, "capped");
            let unclamped = by_key(&ref_elements, "unclamped");
            assert!(unclamped.rect[2] > capped.rect[2] + 2.0, "fixture must reach the width cap");
            assert!(read.rect[2] <= capped.rect[2] + 0.5, "reading cap: {:?} > {:?}", read.rect, capped.rect);
            assert!(read.rect[3] > unclamped.rect[3] && (read.rect[3] - capped.rect[3]).abs() <= 0.5,
                "reading uses the CSS leading and wraps: {:?} vs {:?}", read.rect, capped.rect);
        }
    }
}

// AgentMark.tsx:84–90; shell.css:6882–6887,6901–6907.
// Actual composer hover-card cells share a 1fr auto grid: no horizontal
// gap, and a 4px row gap to the full-width bar.
#[test]
fn job235_usage_window_label_and_figure_meet_at_their_grid_edge() {
    let mut rt=Box::new(chip_window(READING));
    for _ in 0..16 {rt.frame(0.016);}
    let all=rt.elements();
    let near=|a:f32,b:f32|assert!((a-b).abs()<0.25,"{a} vs {b}");
    for i in 0..2 {
        let name=by_key(&all,&format!("usage-meter-{i}-name"));
        let figure=by_key(&all,&format!("usage-meter-{i}-figure"));
        let bar=by_key(&all,&format!("usage-meter-{i}-track"));
        assert!(name.visible[2]>0.0 && figure.visible[2]>0.0 && bar.visible[2]>0.0);
        near(name.rect[0]+name.rect[2],figure.rect[0]);
        near(name.rect[0],bar.rect[0]);
        near(figure.rect[0]+figure.rect[2],bar.rect[0]+bar.rect[2]);
        let line_bottom=(name.rect[1]+name.rect[3]).max(figure.rect[1]+figure.rect[3]);
        near(bar.rect[1]-line_bottom,4.0);
        near(bar.rect[3],4.0);
        assert!(name.text.as_ref().is_some_and(|t|!t.is_empty()));
        assert!(figure.text.as_ref().is_some_and(|t|t.contains('%')));
    }
}
