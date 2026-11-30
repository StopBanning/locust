//! UsageDialog.tsx, drawn: the dialog frame (shell.css `.lc-dialog`, `.lc-usage`), its head with the range and the X,
//! the sections, the heatmap, the limit cards, the models table and the foot. Every expected size and colour is read
//! from Electron's stylesheet and tokens; the repository's shell.css matches 3f8b2e0b2 in every rule read here.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// The declarations of `selector`'s own rule (the rule that starts a line with exactly that selector).
fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let start = SHELL_CSS.find(&head).unwrap_or_else(|| panic!("no `{selector}` rule in shell.css")) + head.len();
    let body = &SHELL_CSS[start..];
    &body[..body.find('}').expect("a closed rule")]
}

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

/// The px values of a shorthand (`12px 12px 12px 20px`), each `var(--lc-x)` read through the tokens.
fn pxs(l: &crate::look::controls::Look, value: &str) -> Vec<f32> {
    value.split_whitespace().map(|v| if v.starts_with("var(") { token_px(l, v) } else if v == "0" { 0.0 } else { px(v) }).collect()
}

fn token(value: &str) -> &str {
    value.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value} is not a token"))
}

fn token_colour(l: &crate::look::controls::Look, value: &str) -> Color {
    l.c(token(value))
}

fn token_px(l: &crate::look::controls::Look, value: &str) -> f32 {
    l.t.px(token(value))
}

thread_local! {
    /// The appearance `opened` hands its view (a view is a plain function and cannot capture it).
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn usage_view(s: &State, _: &mut rune::Cx<State>) -> El {
    let dark = DARK.with(std::cell::Cell::get);
    // As main.rs mounts it: inside a scrim that fills the window and centres it.
    el().w_full().h_full().center().child(view(s, &Palette::new(dark)))
}

fn opened_at(dark: bool, size: (f32, f32), change: impl FnOnce(&mut State)) -> Runtime<State> {
    DARK.with(|d| d.set(dark));
    let mut s = State::default();
    scene(&mut s);
    s.usage_panel.readings = vec![
        ("claude".into(), "5-hour window 30% used · resets 2099-10-10T20:49:00.000Z · weekly window 88% used · as of 2026-10-09T21:53:00.000Z".into()),
        ("codex".into(), "5-hour window 40% used · week window 22% left".into()),
        ("antigravity".into(), "Gemini: weekly window 67% left".into()),
    ];
    change(&mut s);
    let mut rt = Runtime::new(s, usage_view, size, Env::new(dark, 1.0));
    for _ in 0..3 {
        rt.frame(0.05);
    }
    rt
}

fn opened(dark: bool) -> Runtime<State> {
    opened_at(dark, (1200.0, 1400.0), |_| {})
}

fn by_key(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn texted(rt: &Runtime<State>, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no text {words:?}"))
}

#[test]
fn the_dialog_is_820_wide_raised_2_on_the_dialog_edge_with_radius_14() {
    for dark in [true, false] {
        let rt = opened(dark);
        let l = crate::look::controls::Look::new(dark);
        let dialog = by_key(&rt, "usage-dialog");
        assert_eq!(dialog.rect[2], px(&decl(".lc-usage", "width")), "dark {dark}");
        assert_eq!(dialog.radius, px(&decl(".lc-dialog", "border-radius")));
        assert_eq!(dialog.fill, token_colour(&l, &decl(".lc-dialog", "background")));
        assert_eq!(decl(".lc-dialog", "border"), "1px solid var(--lc-dialog-edge)");
        assert_eq!(dialog.border, l.c("dialog-edge"));
        assert_eq!(dialog.border_width, 1.0);
    }
}

#[test]
fn on_a_small_window_the_dialog_keeps_a_space_8_margin_and_only_its_body_scrolls() {
    let l = crate::look::controls::Look::new(true);
    let max_w = decl(".lc-dialog", "max-width");
    let margin = token_px(&l, max_w.strip_prefix("calc(100% - ").and_then(|v| v.strip_suffix(')')).expect("calc(100% - …)"));
    assert_eq!(decl(".lc-dialog", "max-height"), max_w);
    let (w, h) = (700.0, 500.0);
    let rt = opened_at(true, (w, h), |_| {});
    let dialog = by_key(&rt, "usage-dialog");
    assert_eq!(dialog.rect[2], w - margin, "max-width: calc(100% - --lc-space-8)");
    assert_eq!(dialog.rect[3], h - margin, "max-height: calc(100% - --lc-space-8)");
    assert_eq!(dialog.rect[1], margin / 2.0);
    // The head's X and the foot's Close stay inside the dialog; the sections run on under the foot.
    let close = by_key(&rt, "usage-close");
    let foot_close = by_key(&rt, "usage-foot-close");
    assert!(close.rect[1] >= dialog.rect[1] && close.rect[1] + close.rect[3] <= dialog.rect[1] + dialog.rect[3]);
    assert!(foot_close.rect[1] + foot_close.rect[3] <= dialog.rect[1] + dialog.rect[3], "the foot is pinned");
    let models = by_key(&rt, "usage-models");
    assert!(models.visible[3] < models.rect[3], "the body scrolls under the foot");
}

#[test]
fn the_head_is_one_row_title_sub_range_and_a_28px_x() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let title = by_key(&rt, "dialog-title");
    let sub = by_key(&rt, "dialog-sub");
    let range = by_key(&rt, "usage-range");
    let close = by_key(&rt, "usage-close");
    assert_eq!(title.text.as_deref(), Some("Usage"));
    assert_eq!(title.text_color, Some(token_colour(&l, &decl(".lc-dialog__title", "color"))));
    assert_eq!(sub.text_color, Some(token_colour(&l, &decl(".lc-dialog__sub", "color"))));
    // `.lc-dialog__title`: 15px, 600, -0.01em.
    assert_eq!(type_::DIALOG_TITLE.size, px(&decl(".lc-dialog__title", "font-size")));
    assert_eq!(type_::DIALOG_TITLE.weight, decl(".lc-dialog__title", "font-weight").parse::<f32>().unwrap());
    assert_eq!(type_::DIALOG_TITLE.tracking, -0.01 * px(&decl(".lc-dialog__title", "font-size")));
    let (w, _) = rune::text::measure("Usage", &[], type_::DIALOG_TITLE, None);
    assert_eq!(title.rect[2], w, "drawn at that size");
    // One row: the same centre line.
    let mid = |e: &rune::ElementInfo| e.rect[1] + e.rect[3] / 2.0;
    for e in [&sub, &range, &close] {
        assert!((mid(e) - mid(&title)).abs() < 1.0, "{:?} sits on the title's row", e.key);
    }
    let pad = pxs(&l, &decl(".lc-dialog__head", "padding"));
    let dialog = by_key(&rt, "usage-dialog");
    assert_eq!(title.rect[0], dialog.rect[0] + 1.0 + pad[3], "20 in from the edge");
    assert_eq!(close.rect[2], px(&decl(".lc-dialog__close", "width")));
    assert_eq!(close.rect[3], px(&decl(".lc-dialog__close", "height")));
    assert_eq!(close.rect[0] + close.rect[2], dialog.rect[0] + dialog.rect[2] - 1.0 - pad[1], "the X 12 from the right edge");
    // `.lc-usage__range + .lc-dialog__close { margin-left: 4px }`.
    assert_eq!(close.rect[0], range.rect[0] + range.rect[2] + px(&decl(".lc-usage__range + .lc-dialog__close", "margin-left")));
    assert!(title.rect[1] - dialog.rect[1] >= pad[0], "{}", title.rect[1] - dialog.rect[1]);
}

#[test]
fn the_range_is_a_radio_group_on_the_segment_track_with_the_chosen_one_on_the_thumb() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let track = by_key(&rt, "usage-range");
    assert_eq!(track.radius, px(&decl(".lc-segmented", "border-radius")));
    assert_eq!(track.fill, token_colour(&l, &decl(".lc-segmented", "background")));
    assert_eq!(track.role, "radiogroup");
    let chosen = by_key(&rt, "usage-range-30d");
    let other = by_key(&rt, "usage-range-7d");
    assert_eq!(chosen.role, "radio");
    assert_eq!(chosen.rect[3], px(&decl(".lc-segmented > .lc-button", "height")));
    assert_eq!(chosen.radius, px(&decl(".lc-segmented > .lc-button", "border-radius")));
    assert_eq!(chosen.fill, token_colour(&l, &decl(".lc-segmented > .lc-button.is-active,\n.lc-segmented > .lc-button.is-active:hover:not(:disabled)", "background")));
    assert_eq!(other.fill.a, 0.0, "the others are clear");
    // The gap and the padding: 2 each.
    let gap = px(&decl(".lc-segmented", "gap"));
    assert_eq!(chosen.rect[0], other.rect[0] + other.rect[2] + gap);
    assert_eq!(other.rect[0], track.rect[0] + px(&decl(".lc-segmented", "padding")));
    // Words at weight 500, primary when chosen, muted otherwise.
    assert_eq!(type_::MEDIUM.weight, decl(".lc-segmented > .lc-button", "font-weight").parse::<f32>().unwrap());
    let words = |key: &str| rt.elements().into_iter().filter(|e| e.parent.is_some_and(|p| rt.elements()[p].key.as_deref() == Some(key))).find_map(|e| e.text_color).unwrap();
    assert_eq!(words("usage-range-30d"), token_colour(&l, &decl(".lc-segmented > .lc-button.is-active,\n.lc-segmented > .lc-button.is-active:hover:not(:disabled)", "color")));
    assert_eq!(words("usage-range-7d"), token_colour(&l, &decl(".lc-segmented > .lc-button", "color")));
    let tree = rt.accessibility_json();
    fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"] == key {
            return Some(node);
        }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    let radio = find(&tree, "usage-range-30d").expect("the radio in the tree");
    assert!(radio["states"].as_array().is_some_and(|states| states.iter().any(|st| st == "checked")), "the chosen range is checked: {radio}");
}

#[test]
fn a_range_read_once_is_held_and_a_problem_is_muted_and_said_as_an_alert() {
    let mut rt = opened(true);
    let thirty = rt.state.usage_panel.summary.clone().unwrap().unwrap();
    // No store: the 7-day read fails; the 30-day one already read stays on screen when picked again.
    rt.state.usage_panel.range = UsageRange::Days7;
    rt.state.usage_panel.summary = None;
    rt.invalidate();
    rt.frame(0.05);
    assert!(rt.find("usage-adding").is_some(), "Adding it up… while nothing is held for the range");
    super::pick(&mut rt.state, UsageRange::Days30);
    rt.invalidate();
    rt.frame(0.05);
    assert_eq!(rt.state.usage_panel.summary.clone().unwrap().unwrap(), thirty, "the held range is shown again");
    super::pick(&mut rt.state, UsageRange::Days7);
    rt.invalidate();
    rt.frame(0.05);
    let l = crate::look::controls::Look::new(true);
    let problem = by_key(&rt, "usage-problem");
    assert_eq!(problem.role, "alert");
    assert_eq!(problem.text_color, Some(token_colour(&l, &decl(".lc-usage__empty", "color"))), "muted, not red");
}

#[test]
fn sections_sit_30_apart_each_heading_beside_its_note() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let activity = by_key(&rt, "usage-activity");
    let limits = by_key(&rt, "usage-limits");
    assert_eq!(limits.rect[1], activity.rect[1] + activity.rect[3] + px(&decl(".lc-usage__body", "gap")));
    let pad = pxs(&l, &decl(".lc-usage__body", "padding"));
    let dialog = by_key(&rt, "usage-dialog");
    assert_eq!(activity.rect[0], dialog.rect[0] + 1.0 + pad[1], "24 in");
    let heading = by_key(&rt, "usage-activity-heading");
    let note = by_key(&rt, "usage-activity-note");
    assert_eq!(heading.text_color, Some(token_colour(&l, &decl(".lc-usage__heading", "color"))));
    assert_eq!(note.text_color, Some(token_colour(&l, &decl(".lc-usage__headnote", "color"))));
    assert_eq!(note.rect[0], heading.rect[0] + heading.rect[2] + px(&decl(".lc-usage__sectionhead", "gap")), "side by side");
    assert_eq!(type_::SECTION_HEADING.size, token_px(&l, &decl(".lc-usage__heading", "font-size")));
    assert_eq!(heading.rect[2], rune::text::measure("Activity", &[], type_::SECTION_HEADING, None).0);
}

#[test]
fn the_numbers_are_two_columns_each_label_over_its_17px_figure_beside_the_heatmap() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let heat = by_key(&rt, "usage-heatmap");
    let turns = by_key(&rt, "usage-stat-turns");
    let convs = by_key(&rt, "usage-stat-conversations");
    let days = by_key(&rt, "usage-stat-active-days");
    assert!(turns.rect[0] >= heat.rect[0] + heat.rect[2], "beside the heatmap, after it");
    assert_eq!(convs.rect[1], turns.rect[1], "two columns");
    let gaps = pxs(&l, &decl(".lc-usage__stats", "gap"));
    assert_eq!(convs.rect[0], turns.rect[0] + turns.rect[2] + gaps[1]);
    assert_eq!(days.rect[1], turns.rect[1] + turns.rect[3] + gaps[0]);
    let figure = texted(&rt, &crate::usage::number(rt.state.usage_panel.summary.clone().unwrap().unwrap().turns as f64));
    let label = texted(&rt, "Turns");
    assert!(figure.rect[1] > label.rect[1], "the figure under its label");
    assert_eq!(figure.text_color, Some(token_colour(&l, &decl(".lc-usage__stats dd", "color"))));
    assert_eq!(label.text_color, Some(token_colour(&l, &decl(".lc-usage__stats dt", "color"))));
    assert_eq!(type_::STAT_FIGURE.size, px(&decl(".lc-usage__stats dd", "font-size")));
    assert_eq!(type_::STAT_FIGURE.weight, decl(".lc-usage__stats dd", "font-weight").parse::<f32>().unwrap());
    assert_eq!(decl(".lc-usage__stats dd", "font-variant-numeric"), "tabular-nums");
    assert_eq!(type_::STAT_FIGURE.features, "'tnum' 1");
    assert_eq!(figure.rect[3], rune::text::measure("1", &[], type_::STAT_FIGURE, None).1);
}

#[test]
fn heat_cells_are_13px_radius_3_in_the_heat_tokens_today_ringed_and_each_day_says_itself() {
    for dark in [true, false] {
        let rt = opened(dark);
        let l = crate::look::controls::Look::new(dark);
        let today = rt.state.usage_panel.summary.clone().unwrap().unwrap().today;
        let cell = by_key(&rt, &format!("heat-cell-{today}"));
        assert_eq!(cell.rect[2], px(&decl(".lc-heat__cell", "width")));
        assert_eq!(cell.rect[3], px(&decl(".lc-heat__cell", "height")));
        assert_eq!(cell.radius, px(&decl(".lc-heat__cell", "border-radius")));
        assert!(cell.help.as_deref().is_some_and(|h| h.contains(": ")), "the day's own tooltip: {:?}", cell.help);
        for level in 0..=4 {
            let swatch = by_key(&rt, &format!("heat-legend-{level}"));
            let selector = if level == 0 { ".lc-heat__cell".to_owned() } else { format!(".lc-heat__cell.is-{level}") };
            assert_eq!(swatch.fill, token_colour(&l, &decl(&selector, "background")), "dark {dark}, level {level}");
        }
        let ring = by_key(&rt, "heat-today");
        assert_eq!(decl(".lc-heat__cell.is-today", "box-shadow"), "0 0 0 1px var(--lc-focus-edge-box)");
        assert_eq!(ring.border, l.c("focus-edge-box"));
        assert_eq!(ring.border_width, 1.0);
        // Weekdays: a 24 column, 6 from the grid; months and legend 30 in.
        let week = by_key(&rt, "heat-week-0");
        let heat = by_key(&rt, "usage-heatmap");
        assert_eq!(week.rect[0], heat.rect[0] + px(&decl(".lc-heat__weekdays", "width")) + px(&decl(".lc-heat__body", "gap")));
        let legend = by_key(&rt, "heat-legend");
        assert_eq!(legend.rect[0], heat.rect[0] + px(&decl(".lc-heat__legend", "margin-left")));
    }
}

#[test]
fn each_reading_is_a_card_on_the_chip_fill_with_a_6px_bar_and_its_resets_caption() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let claude = by_key(&rt, "usage-limit-claude");
    let codex = by_key(&rt, "usage-limit-codex");
    let gemini = by_key(&rt, "usage-limit-antigravity");
    assert_eq!(claude.fill, token_colour(&l, &decl(".lc-usage__agent", "background")));
    assert_eq!(claude.border, l.c("border-hairline"));
    assert_eq!(claude.radius, token_px(&l, &decl(".lc-usage__agent", "border-radius")));
    // `repeat(auto-fill, minmax(226px, 1fr))` with a 28 column gap: three across in 770.
    let gaps = pxs(&l, &decl(".lc-usage__limits", "gap"));
    assert_eq!(codex.rect[1], claude.rect[1]);
    assert_eq!(codex.rect[0], claude.rect[0] + claude.rect[2] + gaps[1]);
    assert!(claude.rect[2] >= 226.0);
    // Antigravity gets the same card, its runtime's own name.
    assert_eq!(gemini.rect[1], claude.rect[1]);
    assert!(texted(&rt, "Antigravity").rect[1] >= gemini.rect[1]);
    let bar = by_key(&rt, "usage-limit-claude-5-hour window");
    assert_eq!(bar.rect[3], px(&decl(".lc-usage__bar", "height")));
    assert_eq!(bar.radius, px(&decl(".lc-usage__bar", "border-radius")));
    assert_eq!(bar.fill, token_colour(&l, &decl(".lc-usage__bar", "background")));
    let resets = by_key(&rt, "usage-limit-claude-5-hour window-resets");
    assert_eq!(resets.text_color, Some(token_colour(&l, &decl(".lc-usage__resets", "color"))));
    assert_eq!(type_::CAPTION.size, token_px(&l, &decl(".lc-usage__resets", "font-size")));
    // The figure: 13 at 500, secondary.
    let figure = by_key(&rt, "usage-limit-claude-5-hour window-figure");
    assert_eq!(figure.text_color, Some(token_colour(&l, &decl(".lc-usage__percent", "color"))));
    assert_eq!(type_::MEDIUM.weight, decl(".lc-usage__percent", "font-weight").parse::<f32>().unwrap());
    // The "as of" line: a hairline over it.
    let read = by_key(&rt, "usage-limit-claude-read");
    assert_eq!(read.border, l.c("border-hairline"), "{:?}", read.text);
    assert_eq!(read.text_color, Some(token_colour(&l, &decl(".lc-usage__read", "color"))));
}

#[test]
fn the_models_table_has_six_columns_numbers_right_aligned_and_a_dash_for_no_tokens() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let summary = rt.state.usage_panel.summary.clone().unwrap().unwrap();
    let head = by_key(&rt, "usage-models-head");
    for words in ["Model", "Share of turns", "Turns", "Tokens", "Cached", "Paid by"] {
        // "Turns" is a stat's label too: the head's own cell is the one inside the head row.
        let cell = rt.elements().into_iter()
            .find(|e| e.text.as_deref() == Some(words) && e.rect[1] >= head.rect[1] && e.rect[1] < head.rect[1] + head.rect[3])
            .unwrap_or_else(|| panic!("{words} in the head row"));
        assert_eq!(cell.text_color, Some(token_colour(&l, &decl(".lc-usage__models th", "color"))));
    }
    assert_eq!(type_::CAPTION_MEDIUM.size, token_px(&l, &decl(".lc-usage__models th", "font-size")));
    assert_eq!(head.border, l.c("border-hairline"));
    // The friendly name, the raw id on hover, the runtime beside it.
    let first = &summary.models[0];
    let name = by_key(&rt, "usage-model-0-name");
    assert_eq!(name.text.as_deref(), Some(locust_core::teammate_tooltip::model_display_name(&first.runtime, &first.model).as_str()));
    assert_eq!(name.help.as_deref(), Some(first.model.as_str()));
    assert_eq!(name.text_color, Some(token_colour(&l, &decl(".lc-usage__modelname", "color"))));
    let runtime = by_key(&rt, "usage-model-0-runtime");
    assert_eq!(runtime.text_color, Some(token_colour(&l, &decl(".lc-usage__runtime", "color"))));
    // The share bar: 72 by 5 on the card edge.
    let share = by_key(&rt, "usage-model-0-share");
    assert_eq!(share.rect[2], px(&decl(".lc-usage__sharebar", "width")));
    assert_eq!(share.rect[3], px(&decl(".lc-usage__sharebar", "height")));
    assert_eq!(share.fill, token_colour(&l, &decl(".lc-usage__sharebar", "background")));
    // Turns, tokens and cached end at the same right edge; a model that reported no tokens says "—".
    let ends: Vec<f32> = (0..summary.models.len()).map(|n| { let c = by_key(&rt, &format!("usage-model-{n}-c1")); c.rect[0] + c.rect[2] }).collect();
    assert!(ends.windows(2).all(|w| (w[0] - w[1]).abs() < 0.5), "right-aligned: {ends:?}");
    let td = by_key(&rt, "usage-model-0-c1");
    assert_eq!(td.text_color, Some(token_colour(&l, &decl(".lc-usage__models td", "color"))));
    let row = by_key(&rt, "usage-model-0");
    let pad = pxs(&l, &decl(".lc-usage__models td", "padding"));
    assert!((row.rect[3] - (pad[0] + pad[2] + td.rect[3])).abs() < 4.0, "10 above and under: {}", row.rect[3]);
    assert_eq!(crate::usage::number(12_345.0), "12,345", "comma-grouped turns");
}

#[test]
fn a_model_with_no_tokens_says_a_dash() {
    let rt = opened_at(true, (1200.0, 1400.0), |s| {
        let turns = vec![UsageTurn {
            at: chrono::Local::now().to_rfc3339(),
            runtime: "cursor".into(),
            model: "auto".into(),
            conversation: "c9".into(),
            input_tokens: None,
            output_tokens: None,
            cache_read_tokens: None,
            cache_write_tokens: None,
            usd: None,
            premium_requests: None,
            plan: false,
        }];
        s.usage_panel.summary = Some(Ok(usage_summary(&turns, UsageRange::Days30, chrono::Local::now())));
    });
    assert_eq!(by_key(&rt, "usage-model-0-c2").text.as_deref(), Some("—"), "UsageDialog.tsx:221 `tokens === 0 ? '—'`");
}

#[test]
fn the_foot_says_what_was_spent_and_the_record_with_the_scope_on_hover_and_close_on_the_right() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let summary = rt.state.usage_panel.summary.clone().unwrap().unwrap();
    let note = by_key(&rt, "usage-note");
    assert_eq!(note.text.as_deref(), Some(format!("{} {}", spent_sentence(&summary), USAGE_COUNTED).as_str()));
    assert_eq!(note.help.as_deref(), Some(USAGE_FOOT_TITLE));
    assert_eq!(note.text_color, Some(token_colour(&l, &decl(".lc-usage__note", "color"))));
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some(USAGE_FOOT_TITLE)), "the scope is the hover, not a paragraph");
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some(crate::usage::usage_line_facts(&summary).as_str())), "no facts line");
    let close = by_key(&rt, "usage-foot-close");
    let dialog = by_key(&rt, "usage-dialog");
    let pad = pxs(&l, &decl(".lc-dialog__foot", "padding"));
    assert_eq!(close.rect[0] + close.rect[2], dialog.rect[0] + dialog.rect[2] - 1.0 - pad[1], "Close on the right");
    assert_eq!(close.rect[3], px(&decl(".lc-button", "height")));
    assert_eq!(close.fill, token_colour(&l, &decl(".lc-button", "background")));
}
