//! DOM-measured Locust MCP setup layout and the real Settings disclosure.
use super::*;
use rune::{Env, FontSmoothing, Runtime};

#[test]
fn the_setup_takes_the_css_reading_width_and_the_note_line_height() {
    // No Electron geometry case. LocustMcpSettings.tsx:126–147 and shell.css:12890–12928,
    // 13182–13232,25743–25750. Chrome: 446.125px, 12px before first paragraph, 17.03125px
    // line box, four-point Copy gap; the two-line block is 34.0625px.
    for dark in [true, false] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let mut s = State::default();
            s.appearance = Some(dark);
            s.settings_panel.voice.platform = Some("linux");
            crate::pages::show(&mut s, crate::pages::Page::Settings);
            s.settings_panel.page = Some(SettingsPageId::App);
            s.settings_panel.door = Some(locust_core::door::State {
                settings: locust_core::door::Settings { enabled: true, ..Default::default() },
                claude_command: Some("claude mcp add locust /fixture/locust".into()),
                codex_config: Some("[mcp_servers.locust]\ncommand = \"/fixture/locust\"".into()),
                openclaw_command: Some("openclaw mcp list".into()), message: None,
            });
            let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let mut window = Runtime::with_text(s, |s, cx| view(s, &Palette::new(cx.system_dark())),
                (976.0, 2500.0), Env::new(dark, 1.0), fonts);
            window.frame(0.0);
            let (x, y) = window.find(BY_HAND_KEY).expect("the real Settings page has the disclosure");
            assert!(window.find("door-setup-instructions").is_none());
            window.pointer_down(x, y);
            window.pointer_up(x, y);
            window.frame(0.02);
            let nodes = window.elements();
            let key = |key: &str| nodes.iter().find(|n| !n.exiting && n.key.as_deref() == Some(key)).unwrap();
            let words = |words: &str| nodes.iter().find(|n| !n.exiting && n.text.as_deref() == Some(words)).unwrap();
            let box_ = key("door-setup-instructions").rect;
            let summary = key(BY_HAND_KEY).rect;
            let note = words("Claude Code — run this in a terminal:").rect;
            let code = words("[mcp_servers.locust]\ncommand = \"/fixture/locust\"").rect;
            let copy = nodes.iter().find(|n| n.label.as_deref() == Some("Copy the Codex settings")).unwrap().rect;
            assert!((box_[2] - 446.125).abs() < 0.75, "{box_:?}");
            assert!((note[1] - summary[1] - summary[3] - 12.0).abs() < 0.1, "{note:?} {summary:?}");
            assert!((code[3] - 34.0625).abs() < 0.07, "{code:?}");
            assert_eq!([copy[2], copy[3]], [26.0, 26.0]);
            assert!((copy[0] - code[0] - code[2] - 4.0).abs() < 0.1, "{copy:?} {code:?}");
            assert!((copy[1] - code[1]).abs() < 0.1);
        }
    }
}
