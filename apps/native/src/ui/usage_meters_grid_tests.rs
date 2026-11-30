//! UsageMeters.tsx, inline: `.lc-meters`' small table (shell.css `.lc-meters` .. `.lc-meters__read`), drawn where
//! Electron mounts it -- Settings > AI agents' signed-in agent row (Screens.tsx:2407-2411) and an added account
//! (AgentAccountsSettings.tsx:94). Every expected size and colour is read from Electron's stylesheet and tokens.
//! The repository's shell.css matches 3f8b2e0b2 in every rule read here (the two differ only outside these rules).
use super::*;
use locust_core::agents::{Auth, Found, Probe};
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// The declarations of `selector`'s own rule in shell.css (the rule that starts a line with exactly that selector).
fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let start = SHELL_CSS.find(&head).unwrap_or_else(|| panic!("no `{selector}` rule in shell.css")) + head.len();
    let body = &SHELL_CSS[start..];
    &body[..body.find('}').expect("a closed rule")]
}

/// One declaration's value in `selector`'s rule.
fn decl(selector: &str, property: &str) -> String {
    rule(selector)
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .find(|(p, _)| p.trim() == property)
        .map(|(_, v)| v.trim().to_owned())
        .unwrap_or_else(|| panic!("`{selector}` has no `{property}`"))
}

fn px(value: &str) -> f32 {
    value.trim().strip_suffix("px").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{value} is not px"))
}

/// `var(--lc-x)` read through the tokens, as a colour.
fn token_colour(l: &crate::look::controls::Look, value: &str) -> Color {
    let name = value.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value} is not a token"));
    l.c(name)
}

fn token_px(l: &crate::look::controls::Look, value: &str) -> f32 {
    let name = value.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value} is not a token"));
    l.t.px(name)
}

fn at(when: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(when).unwrap().with_timezone(&chrono::Utc)
}

const NOW: &str = "2026-10-09T22:00:00.000Z";
/// Three windows: calm, pressing (88% used), spent; an "as of" line.
const SAID: &str = "5-hour window 30% used · weekly window 88% used · resets 2026-10-10T20:49:00.000Z · Gemini: weekly window 100% used · resets 2026-10-11T20:49:00.000Z · as of 2026-10-09T21:53:00.000Z";

thread_local! {
    /// The reading and appearance `drawn` hands its view (a view is a plain function, so it cannot capture them).
    static DRAWING: std::cell::Cell<(&'static str, bool)> = const { std::cell::Cell::new(("", true)) };
}

fn meters_view(_: &State, _: &mut rune::Cx<State>) -> El {
    let (said, dark) = DRAWING.with(std::cell::Cell::get);
    let l = crate::look::controls::Look::new(dark);
    col().padding(20.0).child(crate::agent_card_ui::usage_meters(&l, said, at(NOW)))
}

fn drawn(said: &'static str, dark: bool) -> Runtime<State> {
    DRAWING.with(|d| d.set((said, dark)));
    let mut rt = Runtime::new(State::default(), meters_view, (900.0, 300.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn by_key(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

#[test]
fn the_windows_stand_in_one_table_names_then_44px_bars_then_figures() {
    let rt = drawn(SAID, true);
    let l = crate::look::controls::Look::new(true);
    let columns = decl(".lc-meters", "grid-template-columns");
    let bar_w = px(columns.split_whitespace().nth(1).expect("three columns"));
    assert_eq!(bar_w, px(&decl(".lc-meter__bar", "width")));
    let gap = decl(".lc-meters", "gap");
    let mut gaps = gap.split_whitespace().map(px);
    let (row_gap, col_gap) = (gaps.next().unwrap(), gaps.next().unwrap());

    let names: Vec<_> = (0..3).map(|i| by_key(&rt, &format!("usage-meter-{i}-name"))).collect();
    let bars: Vec<_> = (0..3).map(|i| by_key(&rt, &format!("usage-meter-{i}-bar"))).collect();
    let figures: Vec<_> = (0..3).map(|i| by_key(&rt, &format!("usage-meter-{i}-figure"))).collect();
    // `max-content`: the names' column is as wide as the longest name, in `.lc-meter__name`'s size.
    let name_size = token_px(&l, &decl(".lc-meter__name", "font-size"));
    let longest = names
        .iter()
        .map(|n| rune::text::content_widths(n.text.as_deref().unwrap(), &[], rune::TextStyle { size: name_size, ..type_::BODY }).1.ceil())
        .fold(0.0f32, f32::max);
    for i in 0..3 {
        assert_eq!(names[i].rect[0], names[0].rect[0], "the names share a column");
        assert_eq!(bars[i].rect[0], names[0].rect[0] + longest + col_gap, "every bar starts after the longest name, {col_gap} on");
        assert_eq!(bars[i].rect[2], bar_w);
        assert_eq!(figures[i].rect[0], bars[i].rect[0] + bar_w + col_gap, "the figures stand in line after the bars");
    }
    // Each window its own grid row, `row_gap` between rows: never two side by side.
    for i in 1..3 {
        let above = by_key(&rt, &format!("usage-meter-{}", i - 1));
        let this = by_key(&rt, &format!("usage-meter-{i}"));
        assert_eq!(this.rect[1], above.rect[1] + above.rect[3] + row_gap, "row {i}");
    }
    // `margin-top: 3px` above the table: the view pads its column 20, so the first window starts 20 + 3 down.
    let all = rt.elements();
    let table = all.iter().find(|e| e.key.as_deref() == Some("usage-meters")).unwrap();
    let column = &all[table.parent.expect("the view's column")];
    assert_eq!(by_key(&rt, "usage-meter-0").rect[1], column.rect[1] + 20.0 + px(&decl(".lc-meters", "margin-top")));
}

#[test]
fn a_bar_is_44_by_4_rounded_2_on_the_card_edge_track() {
    for dark in [true, false] {
        let rt = drawn(SAID, dark);
        let l = crate::look::controls::Look::new(dark);
        let bar = by_key(&rt, "usage-meter-0-bar");
        assert_eq!(bar.rect[3], px(&decl(".lc-meter__bar", "height")));
        assert_eq!(bar.radius, px(&decl(".lc-meter__bar", "border-radius")));
        assert_eq!(bar.fill, token_colour(&l, &decl(".lc-meter__bar", "background")), "dark {dark}: the track");
        // 30% used fills 30% of the bar (UsageMeters.tsx:36 `width: min(100, percent)%`).
        let fill = by_key(&rt, "usage-meter-0-fill");
        assert!((fill.rect[2] - bar.rect[2] * 0.30).abs() < 0.01, "{} of {}", fill.rect[2], bar.rect[2]);
        assert_eq!(fill.fill, token_colour(&l, &decl(".lc-meter__fill", "background")), "a calm window's fill");
    }
}

#[test]
fn the_figure_is_mono_caption_tabular_and_muted_while_calm() {
    for dark in [true, false] {
        let rt = drawn(SAID, dark);
        let l = crate::look::controls::Look::new(dark);
        let figure = by_key(&rt, "usage-meter-0-figure");
        assert_eq!(figure.text.as_deref(), Some("70% left"));
        assert_eq!(figure.text_color, Some(token_colour(&l, &decl(".lc-meter__figure", "color"))), "dark {dark}");
        assert_eq!(decl(".lc-meter__figure", "font-family"), "var(--lc-font-mono)");
        assert_eq!(decl(".lc-meter__figure", "font-variant-numeric"), "tabular-nums");
        let size = token_px(&l, &decl(".lc-meter__figure", "font-size"));
        // On the line height the page inherits from `body` (shell.css:29, `--lc-leading-prose`).
        let leading: f32 = l.t.raw("leading-prose").parse().unwrap();
        let style = rune::TextStyle { size, ..l.ty.mono }.features("'tnum' 1").lh(size * leading);
        assert!(matches!(style.family, rune::Family::Mono), "the mono face");
        assert_eq!(crate::agent_card_ui::meter_figure_type(&l), style);
        // As laid out: the widest figure's own width in that face (the figure column is max-content).
        let widest = (0..3)
            .map(|i| rune::text::content_widths(by_key(&rt, &format!("usage-meter-{i}-figure")).text.as_deref().unwrap(), &[], style).1.ceil())
            .fold(0.0f32, f32::max);
        assert_eq!(figure.rect[2], widest);
    }
}

#[test]
fn a_pressing_or_spent_window_wears_amber_or_red_text_on_its_figure_and_amber_or_red_on_its_bar() {
    for dark in [true, false] {
        let rt = drawn(SAID, dark);
        let l = crate::look::controls::Look::new(dark);
        let pressing = by_key(&rt, "usage-meter-1-figure");
        assert_eq!(pressing.text.as_deref(), Some("12% left"));
        assert_eq!(pressing.text_color, Some(token_colour(&l, &decl(".lc-meter.is-pressing .lc-meter__figure", "color"))), "dark {dark}");
        assert_eq!(by_key(&rt, "usage-meter-1-fill").fill, token_colour(&l, &decl(".lc-meter.is-pressing .lc-meter__fill", "background")));
        let spent = by_key(&rt, "usage-meter-2-figure");
        assert_eq!(spent.text.as_deref(), Some("0% left"));
        assert_eq!(spent.text_color, Some(token_colour(&l, &decl(".lc-meter.is-spent .lc-meter__figure", "color"))), "dark {dark}");
        assert_eq!(by_key(&rt, "usage-meter-2-fill").fill, token_colour(&l, &decl(".lc-meter.is-spent .lc-meter__fill", "background")));
        // The figure is never the saturated bar colour (tokens.css: amber-text / red-text differ from amber / red).
        assert_ne!(pressing.text_color, Some(l.c("amber")));
        assert_ne!(spent.text_color, Some(l.c("red")));
    }
}

#[test]
fn a_reset_window_says_reset_since_in_secondary_across_the_bar_and_figure_columns() {
    // The weekly window's reset (2026-10-09T20:49) has passed by NOW.
    const RESET: &str = "5-hour window 30% used · weekly window 90% used · resets 2026-10-09T20:49:00.000Z";
    let rt = drawn(RESET, true);
    let l = crate::look::controls::Look::new(true);
    let reset = by_key(&rt, "usage-meter-1-figure");
    // UsageMeters.tsx:27: the words alone; the time is the tooltip's.
    assert_eq!(reset.text.as_deref(), Some("reset since"));
    assert_eq!(reset.text_color, Some(token_colour(&l, &decl(".lc-meter.is-reset .lc-meter__figure", "color"))));
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("usage-meter-1-bar")), "no bar for a reset window");
    // `grid-column: 2 / -1`: it starts where the bars start.
    assert_eq!(decl(".lc-meter.is-reset .lc-meter__figure", "grid-column"), "2 / -1");
    assert_eq!(reset.rect[0], by_key(&rt, "usage-meter-0-bar").rect[0]);
    assert_eq!(crate::agent_card_ui::meter_figure_type(&l).size, token_px(&l, &decl(".lc-meter__figure", "font-size")));
}

#[test]
fn as_of_is_its_own_row_across_the_table_in_mono_caption_muted() {
    let rt = drawn(SAID, true);
    let l = crate::look::controls::Look::new(true);
    assert_eq!(decl(".lc-meters__read", "grid-column"), "1 / -1");
    let read = by_key(&rt, "usage-meters-read");
    assert!(read.text.as_deref().is_some_and(|t| t.starts_with("as of ")), "{:?}", read.text);
    assert_eq!(read.text_color, Some(token_colour(&l, &decl(".lc-meters__read", "color"))));
    let last = by_key(&rt, "usage-meter-2");
    let row_gap = px(decl(".lc-meters", "gap").split_whitespace().next().unwrap());
    assert_eq!(read.rect[1], last.rect[1] + last.rect[3] + row_gap, "below the last window, never beside it");
    assert_eq!(read.rect[0], by_key(&rt, "usage-meter-0-name").rect[0]);
    // The mono caption on the inherited body line (shell.css:29), not the 13px reading face the meters' names use.
    let size = token_px(&l, &decl(".lc-meters__read", "font-size"));
    assert_eq!(decl(".lc-meters__read", "font-family"), "var(--lc-font-mono)");
    let leading: f32 = l.t.raw("leading-prose").parse().unwrap();
    let style = rune::TextStyle { size, ..l.ty.mono }.lh(size * leading);
    let (_, h) = rune::text::measure(read.text.as_deref().unwrap(), &[], style, None);
    assert_eq!(read.rect[3], h, "the read line's height is the mono caption's");
    assert_ne!(h, rune::text::measure(read.text.as_deref().unwrap(), &[], type_::BODY, None).1);
}

fn agent(id: &str, name: &str) -> Found {
    Found {
        id: id.into(),
        display_name: name.into(),
        installed: true,
        version: Some("1.0.0".into()),
        auth: Auth::Authenticated,
        ready: true,
        status: Probe::Ready,
        unsupported_note: None,
        through_cli: false,
        checking: false,
    }
}

#[test]
fn the_signed_in_agent_row_in_settings_shows_its_own_meters() {
    let mut s = State::default();
    s.settings_panel.agents = Some(vec![agent("codex", "Codex CLI"), agent("claude", "Claude Code")]);
    s.usage_readings.insert("codex".into(), "5-hour window 30% used · weekly window 88% used".into());
    // An added account's reading is that account's, not the row's.
    s.usage_readings.insert("claude:account_00000000000000000000000000000000".into(), "5-hour window 50% used".into());
    let mut rt = Runtime::new(
        s,
        |s, _| crate::agents_section::section(s, &Palette::new(true)),
        (1100.0, 1400.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let all = rt.elements();
    let meters = all.iter().position(|e| e.key.as_deref() == Some("agents-usage-codex")).expect("Codex's row draws its reading");
    let row = all.iter().position(|e| e.key.as_deref() == Some("agents-row-codex")).expect("Codex's row");
    let mut up = all[meters].parent;
    let mut inside = false;
    while let Some(i) = up {
        if i == row {
            inside = true;
            break;
        }
        up = all[i].parent;
    }
    assert!(inside, "the meters sit inside Codex's own row");
    let tip = all[meters].help.as_deref().unwrap_or_default();
    assert_eq!(tip, locust_core::usage_words::usage_window_sentence("5-hour window 30% used · weekly window 88% used", chrono::Utc::now()), "the whole sentence is the tooltip");
    assert!(all.iter().all(|e| e.key.as_deref() != Some("agents-usage-claude")), "Claude Code's own sign-in has no reading");
    // It comes after the update line's place and before anything under it: under the name.
    let name = all.iter().position(|e| e.text.as_deref() == Some("Codex CLI")).unwrap();
    assert!(all[meters].rect[1] > all[name].rect[1]);
}
