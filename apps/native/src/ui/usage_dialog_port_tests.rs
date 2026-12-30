//! The dialog's extra renderer cases that are not the heatmap tests in usage-is-drawn.test.tsx.
use super::*;
use chrono::{DateTime, TimeZone, Utc};
use rune::{Env, Runtime};

fn fixture_clock() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 10, 12, 0, 0).unwrap()
}

fn populated() -> State {
    let mut s = State::default();
    s.usage_panel.open = true;
    let mut summary = usage_summary(&[], UsageRange::Days30, fixture_clock().with_timezone(&chrono::Local));
    summary.turns = 2_468;
    summary.models.push(usage::UsageModel {
        runtime: "claude".into(),
        model: "opus".into(),
        turns: 1_234,
        tokens: Default::default(),
        pay: Default::default(),
    });
    s.usage_panel.summary = Some(Ok(summary));
    s
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| {
        if s.usage_panel.open {
            view_at(s, &Palette::new(true), fixture_clock()).modal(true, close)
        } else {
            col()
        }
    }, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing press target {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn keyed(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|el| el.text).collect()
}

fn named<'a>(node: &'a serde_json::Value, role: &str, name: &str) -> Option<&'a serde_json::Value> {
    if node["role"] == role && node["name"] == name {
        return Some(node);
    }
    node["children"].as_array()?.iter().find_map(|child| named(child, role, name))
}

// case: UsageDialog.tsx:82–104,234–239 — Usage names its dialog and either Close dismisses it.
#[test]
fn the_named_usage_dialog_closes_from_either_of_its_two_real_buttons() {
    for key in ["usage-close-head", "usage-close-foot"] {
        let mut rt = window(populated());
        let dialog = keyed(&rt, "usage-dialog");
        assert_eq!((dialog.role, dialog.label.as_deref()), ("dialog", Some("Usage")));
        let close_button = keyed(&rt, key);
        assert_eq!((close_button.role, close_button.label.as_deref()), ("button", Some("Close")));
        assert!(close_button.focusable, "{key}: Close is keyboard reachable");
        press(&mut rt, key);
        assert!(!rt.state.usage_panel.open, "{key}: activated without dismissing Usage");
        assert!(rt.find("usage-dialog").is_none());
    }
}

// case: UsageDialog.tsx:87–100 — "Which days" exposes every range as a radio and updates the checked range on a press.
#[test]
fn the_range_controls_are_named_checked_radios_that_change_on_press() {
    let mut rt = window(populated());
    let group = keyed(&rt, "usage-range");
    assert_eq!((group.role, group.label.as_deref()), ("radiogroup", Some("Which days")));
    for (id, label) in [("7d", "7 days"), ("30d", "30 days"), ("all", "All time")] {
        let item = keyed(&rt, &format!("usage-range-{id}"));
        assert_eq!((item.role, item.label.as_deref()), ("radio", Some(label)));
        assert!(item.focusable, "{label} is keyboard reachable");
    }
    let checked = |rt: &Runtime<State>, label: &str| {
        let tree = rt.accessibility_json();
        let group = named(&tree, "radio-group", "Which days").expect("the range group's accessible name");
        // Rune maps the element's ARIA radio role to AccessKit's RadioButton.
        let radio = named(group, "radio-button", label)
            .unwrap_or_else(|| panic!("the range radio's accessible name: {label}"));
        assert!(radio["actions"].as_array().is_some_and(|actions| actions.iter().any(|action| action == "click")),
            "{label}: available to activate through accessibility");
        let states = radio["states"].as_array().expect("the range radio's checked state");
        let checked = states.iter().any(|state| state == "checked");
        assert_ne!(checked, states.iter().any(|state| state == "unchecked"), "{label}: exactly one checked state");
        checked
    };
    assert!(checked(&rt, "30 days") && !checked(&rt, "7 days"));
    press(&mut rt, "usage-range-7d");
    assert_eq!(rt.state.usage_panel.range, UsageRange::Days7, "the mounted choice changes the range");
    assert!(checked(&rt, "7 days") && !checked(&rt, "30 days"));
    press(&mut rt, "usage-range-all");
    assert_eq!(rt.state.usage_panel.range, UsageRange::All);
    assert!(checked(&rt, "All time") && !checked(&rt, "7 days"));
}

// case: UsageDialog.tsx:107–110,234–239 — loading and a rejected read retain the footer, with disclosure in its title.
#[test]
fn adding_and_failed_reads_keep_the_counted_from_footer_without_a_duplicate_caption() {
    let mut s = populated();
    s.usage_panel.summary = None;
    let rt = window(s);
    let note = keyed(&rt, "usage-counted");
    assert_eq!(note.text.as_deref(), Some(USAGE_COUNTED));
    assert_eq!(note.help.as_deref(), Some(USAGE_FOOT_TITLE));
    assert!(words(&rt).iter().any(|text| text == USAGE_ADDING));

    let mut s = State::default();
    open(&mut s); // no bridge/store: drive the actual open and read-refusal path
    let rt = window(s);
    let alert = rt.elements().into_iter().find(|e| e.role == "alert").expect("read refusal is exposed as an alert");
    assert_eq!(alert.text.as_deref(), Some(USAGE_READ_FAIL));
    assert_eq!(keyed(&rt, "usage-counted").text.as_deref(), Some(USAGE_COUNTED));
    assert!(!words(&rt).iter().any(|text| text == USAGE_FOOT_TITLE), "the scope is help, not a second line");
}

// case: main/index.ts:7365–7375 and UsageDialog.tsx:107–108 — a host refusal is the record-specific alert.
#[test]
fn an_unreadable_usage_record_has_electrons_host_failure_words() {
    use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let path = std::env::temp_dir().join(format!("locust-usage-record-refusal-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&path).unwrap();
    let root = Temp(path);
    let store = locust_core::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    fs::create_dir_all(store.root()).unwrap();
    fs::write(store.root().join("mission-ledger"), "this is a file, not a ledger directory").unwrap();
    let mut s = State::default();
    s.data = Some(store);
    open(&mut s);
    let mut rt = window(s);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while rt.state.usage_panel.loading {
        assert!(std::time::Instant::now() < limit, "usage host did not answer");
        rt.update(|s, _| { poll(s); });
        rt.frame(0.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let alert = rt.elements().into_iter().find(|e| e.role == "alert").expect("the host refusal is an alert");
    assert_eq!(alert.text.as_deref(), Some("Usage could not be read from the record on this machine."));
}

// case: UsageDialog.tsx:113–136,182–185,251 — Activity, Limits and Models are headed regions; the grid precedes the facts.
#[test]
fn the_heatmap_has_its_accessible_name_before_the_activity_facts() {
    let rt = window(populated());
    let all = rt.elements();
    let headings: Vec<_> = all.iter().filter(|node| node.role == "heading").filter_map(|node| node.text.as_deref()).collect();
    assert_eq!(headings, ["Activity", "Limits", "Models"]);
    for name in headings {
        let part = keyed(&rt, &format!("usage-section-{name}"));
        assert_eq!((part.role, part.label.as_deref()), ("region", Some(name)));
    }
    let at = |key: &str| all.iter().position(|node| node.key.as_deref() == Some(key)).expect("activity part");
    let grid = &all[at("usage-heatmap")];
    assert_eq!(grid.role, "img");
    assert!(grid.label.as_deref().unwrap().starts_with("Turns a day over the last twelve weeks;"));
    assert!(at("usage-heatmap") < at("usage-activity-facts"), "Activity reads the grid first, then the facts");
}

// case: UsageDialog.tsx:138–176 — provider summary uses the same meter, reset and read receipts.
#[test]
fn a_non_claude_or_codex_runtime_has_the_named_meter_and_read_receipt() {
    let mut s = populated();
    s.usage_panel.readings = vec![
        ("codex".into(), "week window 22% left".into()),
        ("opencode".into(), "5-hour window 40% used · resets 2099-11-10T12:00:00.000Z · as of 2026-11-10T11:00:00.000Z".into()),
    ];
    let rt = window(s);
    assert!(words(&rt).iter().any(|text| text == "OpenCode"));
    assert!(words(&rt).iter().any(|text| text == "Codex CLI"), "Limits uses Electron's full runtime name");
    assert!(words(&rt).iter().any(|text| text == "40% used"));
    assert!(words(&rt).iter().any(|text| text.starts_with("Resets ")));
    assert!(words(&rt).iter().any(|text| text.starts_with("Read from your account at ")));
    assert!(named(&rt.accessibility_json(), "meter", "5-hour window used").is_some());
}

// case: UsageDialog.tsx:190–224 — the Models table has six headers, a named model with its ID as help, and an actual share bar.
#[test]
fn the_models_table_reads_real_cells_with_a_friendly_model_and_a_visible_share() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let rt = window(populated());
    assert_eq!(keyed(&rt, "usage-model-table").role, "table");
    let all = rt.elements();
    let headers: Vec<_> = all.iter().filter(|row| row.role == "columnheader").filter_map(|row| row.text.as_deref()).collect();
    assert_eq!(headers, ["Model", "Share of turns", "Turns", "Tokens", "Cached", "Paid by"]);
    assert_eq!(all.iter().filter(|row| row.role == "cell").count(), 6);
    assert!(all.iter().any(|node| node.text.as_deref() == Some("Opus") && node.help.as_deref() == Some("opus")));
    assert!(words(&rt).iter().any(|word| word == "Claude Code"));
    assert!(words(&rt).iter().any(|word| word == "50%"));
    assert!(keyed(&rt, "usage-model-share-fill").rect[2] > 0.0, "one half is painted, not just said");
}

// case: UsageDialog.tsx:220–223,234–239 — grouped turn totals, a dash for no tokens, and one scoped receipt.
#[test]
fn model_counts_and_successful_footer_use_electrons_words_without_the_home_summary() {
    let rt = window(populated());
    let all = rt.elements();
    let cells: Vec<_> = all.iter().filter(|node| node.role == "cell").collect();
    assert_eq!(cells.len(), 6, "one full Models row");
    assert_eq!(cells[2].text.as_deref(), Some("1,234"));
    assert_eq!(cells[3].text.as_deref(), Some("—"));
    let receipt = keyed(&rt, "usage-counted");
    assert_eq!(receipt.text.as_deref(),
        Some("Nothing spent beyond your plans and free models. Counted from Locust's record on this machine."));
    assert_eq!(receipt.help.as_deref(), Some(USAGE_FOOT_TITLE));
    let summary = rt.state.usage_panel.summary.as_ref().unwrap().as_ref().unwrap();
    assert!(!words(&rt).contains(&usage_line_facts(summary)), "Usage does not repeat the Home totals line");
}

// case: UsageDialog.tsx:120–126 — the Active days fact reads the active count of the selected span's full day count.
#[test]
fn active_days_reads_the_exact_active_count_out_of_the_full_range() {
    let mut s = populated();
    let summary = s.usage_panel.summary.as_mut().unwrap().as_mut().unwrap();
    summary.active_days = 9;
    summary.range_days = 30;
    let rt = window(s);
    let nodes = rt.elements();
    let label = nodes.iter().find(|el| el.text.as_deref() == Some("Active days")).expect("Active days fact");
    let row = label.parent.expect("the fact's rendered row");
    let rendered: Vec<_> = nodes.iter().filter(|el| el.parent == Some(row)).filter_map(|el| el.text.as_deref()).collect();
    assert_eq!(rendered, ["Active days", "9 of 30"], "Active days must show both counts, in that order");
}

// case: UsageDialog.tsx:57–75,87–99 — picking the current range leaves its cached summary and radio selection alone.
#[test]
fn choosing_the_current_usage_range_preserves_the_summary_and_does_not_reload() {
    let mut s = populated();
    s.usage_panel.range = UsageRange::Days7;
    // A pre-read summary with no live reader: any reload deterministically replaces it with a refusal,
    // without consulting the wall clock or a host. The other range below proves the press reaches the reader.
    let mut summary = usage_summary(&[], UsageRange::Days7, fixture_clock().with_timezone(&chrono::Local));
    summary.turns = 73;
    s.usage_panel.summary = Some(Ok(summary));
    let mut rt = window(s);
    let checked = |rt: &Runtime<State>, label: &str| {
        let tree = rt.accessibility_json();
        let group = named(&tree, "radio-group", "Which days").expect("the current dialog owns its range controls");
        let radio = named(group, "radio-button", label).expect("named range radio");
        radio["states"].as_array().expect("range radio states").iter().any(|state| state == "checked")
    };
    assert!(checked(&rt, "7 days") && !checked(&rt, "30 days"));
    press(&mut rt, "usage-range-7d");
    assert_eq!(rt.state.usage_panel.range, UsageRange::Days7, "reselecting must keep the active range");
    assert!(checked(&rt, "7 days") && !checked(&rt, "30 days"), "reselecting must keep the radio selected");
    assert!(matches!(&rt.state.usage_panel.summary, Some(Ok(summary)) if summary.range == UsageRange::Days7 && summary.turns == 73),
        "reselecting a checked radio must not reload and replace its cached summary");
    assert!(!rt.state.usage_panel.loading);
    assert!(words(&rt).iter().any(|word| word == "73"), "the current summary is still rendered");

    press(&mut rt, "usage-range-30d");
    assert_eq!(rt.state.usage_panel.range, UsageRange::Days30);
    assert!(checked(&rt, "30 days") && !checked(&rt, "7 days"));
    assert!(matches!(&rt.state.usage_panel.summary, Some(Err(error)) if error == USAGE_READ_FAIL),
        "an actual range change reaches the same reader and replaces the old summary");
    assert!(rt.elements().iter().any(|el| el.role == "alert" && el.text.as_deref() == Some(USAGE_READ_FAIL)));
}

#[test]
fn usage_header_close_draws_the_thirteen_point_electron_icon() {
    let mut rt = window(populated());
    rt.settle_all();
    rt.frame(0.0);
    let glyph = keyed(&rt, "usage-close-glyph");
    let button = keyed(&rt, "usage-close-head");
    assert_eq!(glyph.rect[2..], [13.0, 13.0]);
    assert_eq!(button.rect[2..], [28.0, 28.0]);
}

#[test]
fn a_limit_whose_reset_passes_updates_on_the_next_render_of_the_open_dialog() {
    let mut s = populated();
    s.usage_panel.readings = vec![("claude".into(),
        "5-hour window 100% used · resets 2026-11-10T12:01:00.000Z".into())];
    // Beside the state: the dialog's own buttons know only `State`.
    thread_local!(static CLOCK: std::cell::Cell<DateTime<Utc>> = std::cell::Cell::new(fixture_clock()));
    let mut rt = Runtime::new(s, |s, _| view_at(s, &Palette::new(true), CLOCK.get()),
        (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let has = |rt: &Runtime<State>, text| rt.elements().iter().any(|e| e.text.as_deref() == Some(text));
    assert!(has(&rt, "100% used"));
    assert!(rt.elements().iter().any(|e| e.role == "meter"));
    CLOCK.set(CLOCK.get() + chrono::Duration::minutes(2));
    rt.invalidate();
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.state.usage_panel.open);
    assert!(has(&rt, "reset since"));
    assert!(rt.elements().iter().all(|e| e.exiting || e.role != "meter"));
}
