use super::*;
use chrono::{TimeZone, Utc};
use rune::{Cx, ElementInfo, Env, Runtime};
use serde_json::Value;

#[derive(Default)]
struct Page {
    report: Option<CloudUsage>,
    opened: Vec<&'static str>,
    dark: bool,
}

fn draw(page: &Page, _: &mut Cx<Page>) -> El {
    view(page.report.as_ref(), page.dark, |since| since.format("%-d %b").to_string(),
        |p: &mut Page, url| p.opened.push(url)).unwrap_or_else(el)
}

fn mounted(report: Option<CloudUsage>, dark: bool) -> Runtime<Page> {
    let mut rt = Runtime::new(Page { report, dark, ..Page::default() }, draw, (640.0, 315.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn read_fixture() -> CloudUsage {
    let file = std::env::temp_dir().join(format!("locust-cloud-hours-{}-{}.json",
        std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap()));
    std::fs::write(&file, r#"{"tasks":{},"turns":{},"use":{"2026-10":{"locust-hearth-one":[["2026-10-13T15:00:00Z","2026-10-13T17:17:36Z"]]}}}"#).unwrap();
    let report = locust_core::cloud_turns::recorded_usage(&file, Utc.with_ymd_and_hms(2026, 10, 13, 18, 0, 0).unwrap());
    std::fs::remove_file(file).unwrap();
    report.expect("read one month of recorded fixture usage")
}

fn item(rt: &Runtime<Page>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn meter(node: &Value) -> Option<&Value> {
    if node["role"] == "meter" && node["name"] == "Hours used this month" {
        return Some(node);
    }
    node["children"].as_array()?.iter().find_map(meter)
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.1, "expected {expected}, saw {actual}");
}

#[test]
// case: says about how many this month against what GitHub includes, with a meter and GitHub a click away
fn shows_recorded_hours_with_a_meter_and_the_exact_hours_button() {
    // CloudComputers.tsx:30–39 and shell.css:22938–22946. No provider or external opener.
    let report = read_fixture();
    assert_eq!(report.hours, 2.46);
    for dark in [true, false] {
        let mut rt = mounted(Some(report.clone()), dark);
        let look = crate::look::controls::Look::new(dark);
        let card = item(&rt, "cloud-hours");
        let track = item(&rt, "cloud-hours-meter");
        let fill = item(&rt, "cloud-hours-meter-fill");
        let line = item(&rt, "cloud-hours-line");
        let note = item(&rt, "cloud-hours-note");
        let button = item(&rt, "cloud-hours-exact");
        assert_eq!(line.text.as_deref(), Some("About 2.5 hours of the 60 GitHub includes free, or 90 with Pro"));
        assert_eq!(line.text_color, Some(look.c("text-secondary")));
        assert_eq!(card.fill, look.c("bg-raised"));
        assert_eq!(card.border, look.c("border-card"));
        near(card.radius, look.t.px("radius-card"));
        near(track.rect[0] - card.rect[0], look.t.px("space-6") + 1.0);
        near(track.rect[3], 6.0);
        near(track.radius, 3.0);
        assert_eq!(track.fill, look.c("bg-control"));
        assert_eq!(fill.fill, look.c("green"));
        near(fill.rect[2] / track.rect[2] * 100.0, 4.1);
        let a11y = rt.accessibility_json();
        assert_eq!(meter(&a11y).expect("accessible meter")["range"], serde_json::json!([2.5, 0.0, 60.0, null]));
        assert!(button.focusable);
        assert_eq!(button.label.as_deref(), Some("Exact hours on GitHub"));
        let note = note.text.unwrap();
        assert!(note.contains("Your own terminal there and your other codespaces count only on GitHub."));
        assert!(!note.contains("Counted since"));
        assert!(rt.state.opened.is_empty(), "never opens from rendering");
        let [x, y, w, h] = button.rect;
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.pointer_up(x + w / 2., y + h / 2.);
        rt.frame(0.016);
        assert_eq!(rt.state.opened, ["https://github.com/settings/billing/summary"]);
    }
}

#[test]
// case: says when the first month is counted from
fn shows_the_first_counted_day_and_keeps_a_tiny_measure_visible() {
    let report = CloudUsage { hours: 0.05, words: "a few minutes".into(), by_computer: Default::default(),
        since: Some("2026-10-13T15:00:00.000Z".into()) };
    let rt = mounted(Some(report), true);
    assert!(item(&rt, "cloud-hours-line").text.unwrap().starts_with("About a few minutes of the 60 GitHub includes"));
    let at = DateTime::parse_from_rfc3339("2026-10-13T15:00:00.000Z").unwrap().with_timezone(&Local);
    assert!(item(&rt, "cloud-hours-note").text.unwrap().ends_with(&format!(" Counted since {}.", at.format("%-d %b"))));
    let track = item(&rt, "cloud-hours-meter");
    let fill = item(&rt, "cloud-hours-meter-fill");
    near(fill.rect[2] / track.rect[2] * 100.0, 1.0);
}

#[test]
fn does_not_draw_a_meter_before_locust_has_recorded_usage() {
    let rt = mounted(None, true);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("cloud-hours")));
}
