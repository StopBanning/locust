//! ChatAppsSettings.tsx:176–190. There is no Electron CSS/managed-state size case, so read the rules directly.
use super::*;
use super::chat_app_row_port_tests::{declaration, element, points, window};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

#[test]
fn the_chat_apps_settings_line_and_first_rule_use_electrons_gaps() {
    let rt = window(|_| {});
    let heading = element(&rt, "chat-apps-heading");
    let lede = element(&rt, "chat-apps-lede");
    let line = element(&rt, "chat-apps-heading-line");
    let list = element(&rt, "chat-apps-list");
    let bottom = |e: &rune::ElementInfo| e.rect[1] + e.rect[3];
    assert_eq!(lede.rect[1] - bottom(&heading), points(declaration(CSS, ".lc-settings__pane .lc-settingline__text", "gap")));
    let margin = declaration(CSS, ".lc-chatapps", "margin").split(" 0").next().unwrap();
    assert_eq!(list.rect[1] - bottom(&line), points(margin));
    assert!(heading.rect[0] == list.rect[0] && lede.rect[0] == list.rect[0]);
    assert_eq!(lede.text_color, Some(crate::look::tokens(true).color("text-secondary")));
}

#[test]
fn the_organization_note_replaces_the_chat_apps_controls_not_the_heading() {
    let rt = window(|s| s.chat_apps.managed = true);
    assert_eq!(element(&rt, "chat-apps-heading").text.as_deref(), Some("Chat apps"));
    assert_eq!(element(&rt, "chat-apps-lede").text.as_deref(), Some("Set by your organization"));
    assert!(rt.find("chat-apps-list").is_none());
    assert!(rt.find("chat-app-toggle-discord").is_none());
}

fn render_chat_fixture(file: &str, crop: &str) {
    let dir = std::env::var_os("JOB47_RENDER_DIR").expect("set JOB47_RENDER_DIR");
    let init = || {
        let mut s = State::default();
        scene(&mut s);
        s
    };
    let view = |s: &State, _: &mut Cx<State>| col().w_full().h_full()
        .fill(crate::look::tokens(true).color("bg-app")).child(section(s, &Palette::new(true)).w(720.0));
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Chat apps", (720.0, 950.0), init, view) };
    rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING), rune::tooling::Args::parse_from(vec![
        "--snap".into(), std::path::PathBuf::from(dir).join(file).to_string_lossy().into_owned(),
        "--crop".into(), crop.into(), "--scale".into(), "1".into(), "--at".into(), "1".into(),
    ]));
}


#[test]
#[ignore = "opt-in image evidence in a dedicated process"]
fn render_job47_chat_apps() {
    render_chat_fixture("chat-apps.png", "chat-apps-section");
}

#[test]
#[ignore = "opt-in image evidence in a dedicated process"]
fn render_job47_chat_app_row() {
    render_chat_fixture("chat-app-row.png", "chat-app-discord");
}
