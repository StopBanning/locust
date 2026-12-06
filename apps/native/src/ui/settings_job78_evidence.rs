//! Synthetic Settings captures for the Job 78 before/after review. This calls the real page.
use super::*;
use crate::settings_pages::SettingsPageId;

#[test]
fn render_job78_settings_evidence() {
    let Some(path) = std::env::var_os("LOCUST_JOB78_SETTINGS_PNG").map(std::path::PathBuf::from) else { return };
    let part = std::env::var("LOCUST_JOB78_SETTINGS_PART").unwrap();
    let theme = std::env::var("LOCUST_JOB78_SETTINGS_THEME").unwrap();
    let mut s = State::default();
    crate::settings_panel::scene(&mut s);
    s.demo = true;
    s.browser.initialized = true;
    s.appearance = Some(theme == "dark");
    s.settings_panel.theme = if theme == "dark" {
        locust_core::workspace_settings::ThemeChoice::Dark
    } else {
        locust_core::workspace_settings::ThemeChoice::Light
    };
    s.home.current_version = env!("CARGO_PKG_VERSION").into();
    s.settings_panel.settings.relay = true;
    s.settings_panel.settings.relay_hop_cap = 12;
    s.settings_panel.login_item.available = true;
    s.settings_panel.voice.platform = Some("darwin");
    s.settings_panel.page = Some(match part.as_str() {
        "shell" => SettingsPageId::Appearance,
        "connectors" => {
            s.connectors.connectors = Some(Vec::new());
            SettingsPageId::Connectors
        }
        "carry" => {
            s.settings_panel.carry_choices = ["codex", "claude", "opencode"]
                .into_iter().map(str::to_owned).collect();
            SettingsPageId::Runtimes
        }
        "startup" | "report" => SettingsPageId::App,
        "team" => SettingsPageId::Relay,
        "privacy" | "trash" => {
            s.settings_panel.privacy.trash.held = Some(Ok(vec![]));
            SettingsPageId::Privacy
        }
        "types" => SettingsPageId::Chat,
        _ => panic!("unknown Settings evidence part: {part}"),
    });
    // The fake Electron agents page contains more rows. For this crop choose a height
    // at which both panes overflow and reserve their scrollbar lane.
    let dims = (947.0, if part == "carry" { 1362.0 } else { 1562.0 });
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Settings evidence", dims, State::default,
            |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())))
    };
    let app = rune::App::new(spec).init(move || s).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let tree = path.with_extension("json");
    let mut args = ["--snap", path.to_str().unwrap(), "--tree", tree.to_str().unwrap(),
        "--theme", &theme, "--at", if part == "report" { "1" } else { "0" }, "--scale", "1"]
        .map(str::to_owned).to_vec();
    if part == "report" {
        // The Report section is below the first viewport. Scroll the real pane before capturing,
        // keeping the same viewport width and scrollbar condition as the other General capture.
        let events = path.with_extension("wheel.json");
        std::fs::write(&events, r#"[{"type":"wheel","t":0.1,"x":550,"y":900,"dy":-700}]"#).unwrap();
        args.extend(["--script".to_owned(), events.to_str().unwrap().to_owned()]);
    }
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into()));
}
