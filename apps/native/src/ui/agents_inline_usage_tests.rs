//! Settings > AI agents mounts the reading beneath the regular sign-in.
use super::*;

const NOW: &str = "2026-12-17T14:20:00.000Z";
const READING: &str = "5-hour window 35% used · weekly window 86% used · monthly window 100% used · previous window 75% used · resets 2026-12-17T12:00:00.000Z · as of 2026-12-17T14:05:00.000Z";
const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn date(s: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc)
}

fn fixture() -> State {
    use locust_core::agents::{Auth, Probe};
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    s.settings_panel.agents = Some([("codex", "Codex CLI"), ("cursor", "Cursor Agent")].into_iter().map(|(id, name)| Found {
        id: id.into(), display_name: name.into(), installed: true, version: Some("1.2.3".into()),
        auth: Auth::Authenticated, ready: true, status: Probe::Ready, unsupported_note: None, through_cli: false, checking: false,
    }).collect());
    s.usage_readings.insert("codex".into(), READING.into());
    // An added account is not evidence about the runtime's regular sign-in.
    s.usage_readings.insert(locust_core::agent_accounts::usage_key("cursor", Some("work")), "weekly window 10% used".into());
    s.scene_live_now_ms = Some(date(NOW).timestamp_millis());
    s.demo = true;
    s
}

fn settings(s: &State, cx: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(cx.system_dark()))
}

fn element<'a>(elements: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("not mounted: {key}"))
}

fn rule(selector: &str) -> &str {
    CSS.split_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn pixels(rule: &str, property: &str) -> f32 {
    rule.split_once(&format!("{property}: ")).unwrap().1.split_once("px").unwrap().0.parse().unwrap()
}

fn near(a: f32, b: f32) {
    assert!((a-b).abs() <= 0.6, "expected {b}, drew {a}");
}

// case: Screens.tsx:2393–2412; UsageMeters.tsx:16–41; shell.css:24563–24634.
#[test]
fn the_regular_signed_in_row_shows_its_own_usage_windows_with_electrons_layout_and_words() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = rune::Runtime::with_text(fixture(), settings, (976.0, 900.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.frame(0.0);
    let els = rt.elements();
    let codex = element(&els, "agents-row-codex");
    let meter = element(&els, "agents-inline-usage-codex");
    assert!(meter.path.starts_with(&codex.path), "meter belongs on the regular Codex row");
    assert!(els.iter().any(|e| e.key.as_deref() == Some("agents-row-cursor")));
    assert!(els.iter().all(|e| e.key.as_deref() != Some("agents-inline-usage-cursor")),
        "no usage on this sign-in, despite an added account's reading");
    let tooltip = locust_core::usage_words::usage_window_sentence(READING, date(NOW));
    assert_eq!(meter.help.as_deref(), Some(tooltip.as_str()));

    let l = crate::look::controls::Look::new(true);
    let bar = rule(".lc-meter__bar");
    let width = pixels(bar, "width");
    let height = pixels(bar, "height");
    let radius = pixels(bar, "border-radius");
    let (_, gap) = rule(".lc-meters").split_once("gap: ").unwrap();
    let (row_gap, column_gap) = gap.split_once("px ").unwrap();
    let row_gap: f32 = row_gap.parse().unwrap();
    let column_gap: f32 = column_gap.split_once("px").unwrap().0.parse().unwrap();
    let first_track = element(&els, "settings-meter-0-track");
    for (i, (label, figure, used, ink, fill)) in [
        ("5-hour", "35% used", 0.35, "text-muted", "text-secondary"),
        ("Weekly", "86% used", 0.86, "amber-text", "amber"),
        ("Monthly", "100% used", 1.0, "red-text", "red"),
    ].into_iter().enumerate() {
        let name = element(&els, &format!("settings-meter-{i}-name"));
        let number = element(&els, &format!("settings-meter-{i}-figure"));
        let track = element(&els, &format!("settings-meter-{i}-track"));
        let used_bar = element(&els, &format!("settings-meter-{i}-fill"));
        assert_eq!(name.text.as_deref(), Some(label));
        assert_eq!(number.text.as_deref(), Some(figure));
        assert_eq!(number.text_color, Some(l.c(ink)));
        assert_eq!(used_bar.fill, l.c(fill));
        assert_eq!(track.fill, l.c("border-card"));
        near(track.rect[0], first_track.rect[0]);
        near(track.rect[2], width);
        near(track.rect[3], height);
        near(track.radius, radius);
        near(used_bar.rect[2], width * used);
        near(track.rect[0] - (name.rect[0] + name.rect[2]), column_gap);
        near(number.rect[0] - (track.rect[0] + track.rect[2]), column_gap);
        if i > 0 {
            let previous = element(&els, &format!("settings-meter-{}", i - 1));
            let current = element(&els, &format!("settings-meter-{i}"));
            near(current.rect[1] - (previous.rect[1] + previous.rect[3]), row_gap);
        }
    }
    let reset = element(&els, "settings-meter-3-figure");
    assert_eq!(reset.text.as_deref(), Some("reset since"));
    assert_eq!(reset.text_color, Some(l.c("text-secondary")));
    near(reset.rect[0], first_track.rect[0]);
    assert!(els.iter().all(|e| e.key.as_deref() != Some("settings-meter-3-track")));
    let read = element(&els, "settings-meters-read");
    let instant = locust_core::usage_words::usage_window_label("2026-12-17T14:05:00.000Z", date(NOW));
    assert_eq!(read.text.as_deref(), Some(format!("as of {instant}").as_str()));

    rt.update(|s, _| { s.usage_readings.remove("codex"); });
    rt.frame(0.0);
    assert!(rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("agents-inline-usage-codex")),
        "removing the reading removes the live meter even during its exit animation");
}

#[test]
fn render_agents_inline_usage_reference() {
    let Some(path) = std::env::var_os("LOCUST_JOB150_USAGE_PNG") else { return };
    // Tooling's HEADLESS setup is process-wide. Evidence runs this test alone.
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("AI agents usage evidence", (976.0, 900.0), fixture, settings)
    };
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let path = path.to_str().unwrap();
    let args = ["--snap", path, "--crop", "agents-row-codex", "--theme", "dark", "--at", "0", "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}
