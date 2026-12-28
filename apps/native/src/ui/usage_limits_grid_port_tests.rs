//! UsageDialog's account cards: actual renderer, same source rules in both themes.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const TSX: &str = include_str!("../../../desktop/src/renderer/src/components/UsageDialog.tsx");

fn rule(selector: &str) -> &str {
    CSS.split_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn number(s: &str, property: &str) -> f32 {
    let property = format!("{property}: ");
    s.lines().find_map(|line| line.trim().strip_prefix(&property)).unwrap()
        .split_once("px").unwrap().0.parse().unwrap()
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() <= 0.7, "drew {a}, Electron specifies {b}");
}

fn fixture() -> State {
    let mut s = State::default();
    s.usage_panel.open = true;
    s.usage_panel.summary = Some(Ok(usage_summary(&[], UsageRange::Days30, chrono::Local::now())));
    // The current map order is deliberately not alphabetical. Unknown runtimes with no window are skipped.
    s.usage_panel.readings = [
        ("opencode", "nothing reported"),
        ("codex", "5-hour window 20% used · weekly window 85% used · monthly window 100% used · previous window 75% used · resets 2000-09-27T05:30:00.000Z · as of 2026-09-27T05:00:00.000Z"),
        ("antigravity", "Gemini: weekly window 67% left"),
        ("claude", "5-hour window 60% used · resets 2099-09-27T22:10:00.000Z"),
    ].into_iter().map(|(id, reading)| (id.to_owned(), reading.to_owned())).collect();
    s
}

fn window(dark: bool) -> Runtime<State> {
    Runtime::with_text(
        fixture(),
        |s, cx| view_at(s, &Palette::new(cx.system_dark()), chrono::DateTime::parse_from_rfc3339("2026-09-27T23:10:00Z").unwrap().into()),
        (1400.0, 2800.0),
        Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    )
}

fn keyed<'a>(els: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("Limits has no {key}"))
}

fn words<'a>(els: &'a [ElementInfo], value: &str) -> &'a ElementInfo {
    els.iter().find(|e| !e.exiting && e.text.as_deref() == Some(value))
        .unwrap_or_else(|| panic!("Limits never says {value}"))
}

// case: UsageDialog.tsx:78–80,133–149 and shell.css:24076–24102 — one marked card per usable account, auto-filled.
#[test]
fn usage_limits_auto_fill_marked_cards_in_the_order_they_arrive() {
    for dark in [true, false] {
        let mut rt = window(dark);
        for _ in 0..32 { rt.frame(0.05); }
        let l = crate::look::controls::Look::new(dark);
        let els = rt.elements();
        let grid = keyed(&els, "usage-limits-grid");
        let min: f32 = rule(".lc-usage__limits").split_once("minmax(").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
        let gap = rule(".lc-usage__limits").split_once("gap: ").unwrap().1;
        let (row_gap, col_gap) = gap.split_once("px ").unwrap();
        let (row_gap, col_gap): (f32, f32) = (row_gap.parse().unwrap(), col_gap.split_once("px").unwrap().0.parse().unwrap());
        let columns = ((grid.rect[2] + col_gap) / (min + col_gap)).floor().max(1.);
        let width = (grid.rect[2] - (columns - 1.) * col_gap) / columns;
        let codex = keyed(&els, "usage-limit-codex");
        let agy = keyed(&els, "usage-limit-antigravity");
        let claude = keyed(&els, "usage-limit-claude");
        near(codex.rect[0], grid.rect[0]);
        near(codex.rect[1], grid.rect[1]);
        assert!(columns >= 2., "the normal dialog fits accounts beside one another");
        near(agy.rect[0] - codex.rect[0] - codex.rect[2], col_gap);
        near(agy.rect[1], codex.rect[1]);
        if columns >= 3. {
            near(claude.rect[0] - agy.rect[0] - agy.rect[2], col_gap);
        } else {
            near(claude.rect[1] - codex.rect[1] - codex.rect[3], row_gap);
            near(claude.rect[0], grid.rect[0]);
        }
        assert!(els.iter().all(|e| e.key.as_deref() != Some("usage-limit-opencode")));
        let bounds = rule(".lc-usage__agent").split_once("padding: ").unwrap().1;
        let (top, sides) = bounds.split_once("px ").unwrap();
        let sides: f32 = sides.split_once("px").unwrap().0.parse().unwrap();
        let top: f32 = top.parse().unwrap();
        let border = number(rule(".lc-usage__agent"), "border");
        let mark_size: f32 = TSX.split_once("<RuntimeMark runtime={runtime} size={").unwrap().1.split_once('}').unwrap().0.parse().unwrap();
        for (id, label, card) in [("codex", "Codex CLI", codex), ("antigravity", "Antigravity", agy), ("claude", "Claude Code", claude)] {
            near(card.rect[2], width);
            near(card.radius, number(TOKENS, "--lc-radius-card"));
            near(card.border_width, border);
            assert_eq!(card.fill, l.c("chip-bg"));
            assert_eq!(card.border, l.c("border-hairline"));
            let mark = keyed(&els, &format!("usage-limit-{id}-mark"));
            near(mark.rect[2], mark_size);
            near(mark.rect[3], mark_size);
            near(mark.rect[0] - card.rect[0], sides + border);
            let head = keyed(&els, &format!("usage-limit-{id}-head"));
            near(head.rect[1] - card.rect[1], top + border);
            let name = words(&els, label);
            near(name.rect[0] - mark.rect[0] - mark.rect[2], number(rule(".lc-usage__agentname"), "gap"));
            assert_eq!(name.text_color, Some(l.c("text-name")));
        }
        assert_eq!(words(&els, "67% left").text_color, Some(l.c("text-secondary")));
    }
}

// case: UsageDialog.tsx:150–176 and shell.css:24104–24172 — live and expired windows have distinct geometry and receipts.
#[test]
fn usage_limits_show_usage_fills_left_figures_reset_and_reading_ink() {
    let mut rt = window(true);
    for _ in 0..32 { rt.frame(0.05); }
    let l = crate::look::controls::Look::new(true);
    let els = rt.elements();
    let css_bar = rule(".lc-usage__bar");
    let bar_height = number(css_bar, "height");
    let radius = number(css_bar, "border-radius");
    let gap = number(rule(".lc-usage__window"), "gap");
    for (name, label, figure, fill, used) in [
        ("5-hour window", "5-hour window", "80% left", "text-secondary", 0.20),
        ("weekly window", "Weekly window", "15% left", "amber", 0.85),
        ("monthly window", "Monthly window", "0% left", "red", 1.0),
    ] {
        let key = format!("usage-limit-codex-{name}");
        let bar = keyed(&els, &key);
        let bar_fill = keyed(&els, &format!("{key}-fill"));
        let head = keyed(&els, &format!("{key}-head"));
        assert_eq!((bar.role, bar.label.as_deref()), ("meter", Some(format!("{label} used").as_str())));
        assert_eq!(bar.fill, l.c("hover-surface-strong"));
        assert_eq!(bar_fill.fill, l.c(fill));
        near(bar.rect[3], bar_height);
        near(bar.radius, radius);
        near(bar_fill.rect[2], bar.rect[2] * used);
        near(bar.rect[1] - head.rect[1] - head.rect[3], gap);
        assert_eq!(words(&els, figure).text_color, Some(l.c("text-secondary")));
        near(words(&els, figure).rect[0] + words(&els, figure).rect[2], bar.rect[0] + bar.rect[2]);
    }
    assert!(els.iter().all(|e| e.key.as_deref() != Some("usage-limit-codex-previous window")));
    let reset_figure = words(&els, "reset since");
    assert_eq!(reset_figure.text_color, Some(l.c("text-secondary")));
    let reset = keyed(&els, "usage-limit-codex-previous window-resets");
    assert!(reset.text.as_deref().unwrap().starts_with("reset "));
    assert_eq!(reset.text_color, Some(l.c("text-secondary")));
    let live_reset = keyed(&els, "usage-limit-claude-5-hour window-resets");
    assert!(live_reset.text.as_deref().unwrap().starts_with("Resets "));
    assert_eq!(live_reset.text_color, Some(l.c("text-muted")));
    let read = keyed(&els, "usage-limit-codex-read");
    assert!(read.text.as_deref().unwrap().starts_with("Read from your account at "));
    assert_eq!(read.text_color, Some(l.c("text-muted")));
    assert_eq!(read.border, l.c("border-hairline"));
    near(read.border_width, number(rule(".lc-usage__read"), "border-top"));
    assert!(els.iter().all(|e| e.key.as_deref() != Some("usage-limit-antigravity-read")));
}

// case: shell.css:24076–24081 — auto-fill reflows at the minimum card size; an empty column still owns its slot.
#[test]
fn usage_limits_reflow_at_electrons_minimum_width() {
    let min: f32 = rule(".lc-usage__limits").split_once("minmax(").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let gap: f32 = rule(".lc-usage__limits").split_once("gap: ").unwrap().1.split_once("px ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let three = 3.0 * min + 2.0 * gap;
    // Measure the real dialog body; its inset on both sides is 24px plus the 1px frame edge.
    let shell = number(rule(".lc-dialog"), "border");
    let dialog_inset: f32 = rule(".lc-usage__body").split_once("padding: ").unwrap().1
        .split_whitespace().nth(1).unwrap().trim_end_matches("px").parse().unwrap();
    let gutters = 2.0 * (shell + dialog_inset);
    let mut rt = Runtime::new(fixture(), |s, _| view(s, &Palette::new(true)), (three + gutters - 1., 900.0), Env::new(true, 1.0));
    for _ in 0..32 { rt.frame(0.05); }
    let els = rt.elements();
    assert!(keyed(&els, "usage-limit-claude").rect[1] > keyed(&els, "usage-limit-codex").rect[1]);
    rt.set_viewport((three + gutters, 900.0), 1.0);
    for _ in 0..32 { rt.frame(0.05); }
    let els = rt.elements();
    let (codex, claude) = (keyed(&els, "usage-limit-codex"), keyed(&els, "usage-limit-claude"));
    near(codex.rect[1], claude.rect[1]);
    near(codex.rect[2], min);

    rt.update(|s, _| s.usage_panel.readings.retain(|(key, _)| key == "codex"));
    for _ in 0..32 { rt.frame(0.05); }
    near(keyed(&rt.elements(), "usage-limit-codex").rect[2], min);
}

// case: antigravity-usage-is-read-without-a-turn.test.ts:64; UsageDialog.tsx:142–176.
// The real catalog format includes multiple model groups, mixed reset suffixes and a final provenance instant.
#[test]
fn usage_limits_keep_a_real_antigravity_readings_model_groups_and_reset_times() {
    const CATALOG_CASE: &str = include_str!("../../../desktop/src/main/antigravity-usage-is-read-without-a-turn.test.ts");
    let said = CATALOG_CASE.split_once("expect(antigravityUsageText(answer())).toBe('").unwrap().1.split_once("')").unwrap().0;
    let mut rt = window(true);
    rt.update(|s, _| {
        s.usage_panel.readings = vec![("antigravity".to_owned(), format!("{said} · as of 2026-09-27T05:00:00.000Z"))];
    });
    for _ in 0..32 { rt.frame(0.05); }
    let els = rt.elements();
    let card = keyed(&els, "usage-limit-antigravity");
    let meters = els.iter().filter(|e| e.path.starts_with(&card.path) && e.role == "meter" && !e.exiting)
        .map(|e| e.label.as_deref().unwrap()).collect::<Vec<_>>();
    assert_eq!(meters, [
        "Gemini: 5-hour window used", "Gemini: weekly window used", "Claude and GPT: 5-hour window used", "Claude and GPT: weekly window used",
    ]);
    for (window, figure, has_reset) in [
        ("Gemini: 5-hour window", "95% left", true),
        ("Gemini: weekly window", "67% left", true),
        ("Claude and GPT: 5-hour window", "100% left", false),
        ("Claude and GPT: weekly window", "20% left", true),
    ] {
        let prefix = format!("usage-limit-antigravity-{window}");
        let head = keyed(&els, &format!("{prefix}-head"));
        assert!(words(&els, figure).path.starts_with(&head.path));
        let reset_key = format!("{prefix}-resets");
        assert_eq!(els.iter().any(|e| e.key.as_deref() == Some(reset_key.as_str())), has_reset);
    }
    let read = keyed(&els, "usage-limit-antigravity-read");
    assert!(read.text.as_deref().unwrap().starts_with("Read from your account at "));
}

// case: UsageDialog.tsx:144–168 and shell.css:24084–24121 — long account and window names shrink and wrap inside a
// 226px limit card instead of overflowing past its padding or pushing the percent figure out.
#[test]
fn usage_limit_card_long_account_and_window_names_wrap_inside_card() {
    let mut s = fixture();
    s.agent_accounts.accounts.push(locust_core::agent_accounts::Account {
        id: "work".into(),
        agent: locust_core::agent_accounts::Agent::Claude,
        name: "Work engineering workspace account".into(),
        state: locust_core::agent_accounts::AccountState::Ready,
    });
    s.usage_panel.readings = vec![(
        "claude:work".into(),
        "Claude and GPT: weekly window 20% left".into(),
    )];
    let mut rt = Runtime::with_text(
        s,
        |s, cx| view_at(s, &Palette::new(cx.system_dark()), chrono::DateTime::parse_from_rfc3339("2026-09-27T23:10:00Z").unwrap().into()),
        (276.0, 900.0),
        Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    for _ in 0..32 { rt.frame(0.05); }
    let els = rt.elements();
    let card = keyed(&els, "usage-limit-claude:work");
    let inner_right = card.rect[0] + card.rect[2] - 16.0;
    let account_label = words(&els, "Claude Code · Work engineering workspace account");
    assert!(account_label.rect[0] + account_label.rect[2] <= inner_right + 0.5, "account label stays inside card: {account_label:?} in {card:?}");
    assert!(account_label.rect[3] > type_::BODY.line_height * 1.5, "account label wraps onto multiple lines: {account_label:?}");
    let window_label = words(&els, "Claude and GPT: weekly window");
    let figure = words(&els, "20% left");
    assert!(window_label.rect[0] + window_label.rect[2] <= figure.rect[0] + 0.5, "window name yields before figure: {window_label:?} vs {figure:?}");
    assert!(window_label.rect[3] > type_::BODY.line_height * 1.5, "window name wraps onto multiple lines: {window_label:?}");
    assert!(figure.rect[0] + figure.rect[2] <= inner_right + 0.5, "percent figure stays inside card: {figure:?} in {card:?}");
}

/// A window's long name wraps in its card, and what is left stays inside the card's edge.
#[test]
fn a_long_window_name_wraps_beside_what_is_left() {
    let mut rt = Runtime::with_text(State::default(), |_: &State, _| {
        let l = crate::look::controls::Look::new(true);
        let long = "weekly window shared by every model on this account".to_owned();
        col().w_full().h_full().child(col().key("narrow").w(200.0).child(plan_meter(&l, "acc", UsageWindow { name: long, percent: 20, remaining: None, resets: None, expired: false })))
    }, (400.0, 300.0), Env::new(true, 1.0), rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.frame(0.0);
    let els = rt.elements();
    let card = keyed(&els, "narrow").rect;
    let name = els.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Weekly window"))).expect("the name").rect;
    let left = words(&els, &format!("80{USAGE_PERCENT_LEFT}")).rect;
    assert!(name[3] > 24.0, "the name takes more than one line: {name:?}");
    assert!(name[0] + name[2] <= left[0] + 0.5 && left[0] + left[2] <= card[0] + card[2] + 0.5, "{name:?} {left:?} in {card:?}");
}
