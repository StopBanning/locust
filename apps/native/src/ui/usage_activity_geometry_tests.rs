//! The Usage body through its mounted view, measured against the Electron rules.
use super::*;
use chrono::{TimeZone, Utc};
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &'static str {
    let start = format!("\n{selector} {{");
    CSS.rsplit_once(&start).map(|(_, body)| body)
        .and_then(|body| body.split_once('}').map(|(body, _)| body))
        .unwrap_or_else(|| panic!("Electron rule: {selector}"))
}

fn property(selector: &str, property: &str) -> &'static str {
    rule(selector).split(';').filter_map(|line| line.trim().split_once(':'))
        .find(|(name, _)| *name == property).map(|(_, value)| value.trim())
        .unwrap_or_else(|| panic!("Electron rule: {selector} {property}"))
}

fn px(word: &str) -> f32 {
    word.trim_end_matches("px").parse().expect("a CSS length")
}

fn near(actual: f32, expected: f32, label: &str) {
    assert!((actual - expected).abs() < 0.1, "{label}: {actual} != {expected}");
}

fn fixed_clock() -> chrono::DateTime<Utc> { Utc.with_ymd_and_hms(2026, 10, 9, 18, 0, 0).unwrap() }

fn shown(dark: bool) -> Runtime<State> {
    let now = fixed_clock();
    let mut s = State::default();
    scene(&mut s);
    let mut summary = usage_summary(&[], UsageRange::Days30, now.with_timezone(&chrono::Local));
    summary.turns = 1240;
    summary.conversations = 117;
    summary.active_days = 5;
    for (day, turns) in summary.heatmap.iter_mut().rev().zip([4, 3, 2, 1, 0]) {
        day.turns = turns;
    }
    s.usage_panel.summary = Some(Ok(summary));
    s.appearance = Some(dark);
    let mut rt = Runtime::new(s, |s, _| view_at(s, &Palette::new(s.appearance.unwrap()), fixed_clock()),
        (1215.0, 950.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn keyed<'a>(all: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn word<'a>(all: &'a [ElementInfo], said: &str) -> &'a ElementInfo {
    all.iter().find(|e| e.text.as_deref() == Some(said)).unwrap_or_else(|| panic!("missing {said}"))
}

// case: UsageDialog.tsx:113–130 — the heatmap and two-column fact grid at normal dialog width, with the section header above.
#[test]
fn usage_activity_has_electrons_section_and_fact_grid_geometry() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let all = shown(true).elements();
    let title = word(&all, "Activity");
    let head = &all[title.parent.expect("the shared section head")];
    let note = word(&all, "the last 30 days");
    near(note.rect[0] - title.rect[0] - title.rect[2], px(property(".lc-usage__sectionhead", "gap")), "section head gap");
    let heat = keyed(&all, "usage-heatmap");
    let facts = keyed(&all, "usage-activity-facts");
    near(heat.rect[1] - head.rect[1] - head.rect[3], px(property(".lc-usage__section", "gap")), "header to activity");
    near(facts.rect[0] - heat.rect[0] - heat.rect[2], px(property(".lc-usage__activity", "gap").split_whitespace().last().unwrap()), "heatmap left of facts");
    near(facts.rect[1], heat.rect[1], "heatmap and facts align at top");
    for (label, value) in [("Turns", "1,240"), ("Conversations", "117"), ("Active days", "5 of 30")] {
        let a = word(&all, label);
        let b = word(&all, value);
        near(a.rect[0], b.rect[0], label);
        near(b.rect[1] - a.rect[1] - a.rect[3], px(property(".lc-usage__stats > div", "gap")), "number below its label");
        near(b.rect[3], px(property(".lc-usage__stats dd", "font-size")) * property(".lc-usage__stats dd", "line-height").parse::<f32>().unwrap(), "number's line box");
    }
    near(word(&all, "Turns").rect[1], word(&all, "Conversations").rect[1], "two stats in each row");
    near(word(&all, "Turns").rect[0], word(&all, "Active days").rect[0], "first column is aligned");
}

// case: UsageDialog.tsx:247–291 — palette tokens, week pitch, month/weekday placement, today's ring, the legend and per-day title.
#[test]
fn usage_heatmap_matches_electrons_five_shades_ring_labels_and_day_title() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let cell = px(property(".lc-heat__cell", "width"));
    let pitch = cell + px(property(".lc-heat__grid", "gap"));
    let radius = px(property(".lc-heat__cell", "border-radius"));
    let token = |selector: &str| -> &'static str {
        property(selector, "background").strip_prefix("var(--lc-").unwrap().trim_end_matches(')')
    };
    for dark in [true, false] {
        let rt = shown(dark);
        let all = rt.elements();
        let look = crate::look::controls::Look::new(dark);
        let week = keyed(&all, "heat-week-0");
        near(keyed(&all, "heat-week-1").rect[0] - week.rect[0], pitch, "weekly pitch");
        for (i, date) in ["2026-10-05", "2026-10-06", "2026-10-07", "2026-10-08", "2026-10-09"].into_iter().enumerate() {
            let square = keyed(&all, &format!("heat-cell-{date}"));
            let selector = if i == 0 { ".lc-heat__cell".to_owned() } else { format!(".lc-heat__cell.is-{i}") };
            assert_eq!(square.fill, look.c(token(&selector)), "day shade {i}");
            near(square.rect[2], cell, "cell width");
            near(square.rect[3], px(property(".lc-heat__cell", "height")), "cell height");
            near(square.radius, radius, "cell rounding");
            assert_eq!(keyed(&all, &format!("heat-legend-{i}")).fill, square.fill);
            let said = if i == 0 { "nothing".to_owned() } else { usage::plural(i as u64, "turn") };
            assert_eq!(square.help.as_deref(), Some(format!("{}: {said}", usage::day_label(date)).as_str()));
        }
        let heat = keyed(&all, "usage-heatmap");
        let legend = word(&all, "Less");
        near(legend.rect[0] - heat.rect[0], px(property(".lc-heat__legend", "margin-left")), "legend aligns with cells");
        assert!(legend.rect[0] < word(&all, "More").rect[0]);
        let oct = word(&all, "Oct");
        assert!(oct.rect[1] < week.rect[1] && oct.rect[0] >= week.rect[0]);
        for (day, index) in [("Mon", 1.), ("Wed", 3.), ("Fri", 5.)] {
            let label = word(&all, day);
            near(label.rect[1] - week.rect[1], index * pitch, day);
            near(label.rect[0] + label.rect[2], week.rect[0] - px(property(".lc-heat__body", "gap")), "right-aligned weekday track");
        }
        let today = keyed(&all, "heat-today");
        let date = keyed(&all, "heat-cell-2026-10-09");
        assert_eq!(today.rect, date.rect, "the ring belongs to today's square");
        let pose = rt.presented_pose("heat-today").expect("today's ring");
        let ring = pose.shadows().first().expect("outer CSS ring");
        let css_ring = property(".lc-heat__cell.is-today", "box-shadow");
        near(ring.spread, px(css_ring.split_whitespace().nth(3).unwrap()), "one-point outside ring");
        let ring_ink = css_ring.split_whitespace().last().unwrap().strip_prefix("var(--lc-").unwrap().trim_end_matches(')');
        assert_eq!(ring.color, look.c(ring_ink));
    }
}
