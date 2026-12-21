//! Mounted Settings rows, compared against pinned Electron 3f8b2e0b2.
use super::*;
use rune::{ElementInfo, Env, Runtime};

fn window(dark: bool, page: SettingsPageId, configure: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(page);
    configure(&mut s);
    let mut rt = Runtime::with_text(s, |s, cx| view(s, &Palette::new(cx.system_dark())), (1219.0, 800.0),
        Env::new(dark, 1.0), rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.frame(0.0);
    rt
}

fn find(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no mounted element {key}"))
}

fn with_text(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("no mounted text {words:?}"))
}

fn under(rt: &Runtime<State>, row: &ElementInfo, words: &str) -> ElementInfo {
    let child = with_text(rt, words);
    assert!(child.path.starts_with(&format!("{}/", row.path)), "{child:?} is not inside {}", row.path);
    child
}

fn assert_no_key(rt: &Runtime<State>, key: &str) {
    assert!(rt.elements().into_iter().all(|el| el.exiting || el.key.as_deref() != Some(key)), "{key} mounted");
}

fn has_text(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().any(|el| !el.exiting && el.text.as_deref() == Some(words))
}

#[test]
fn job180_a36_the_local_door_says_off_in_the_row_even_before_any_host_read() {
    // LocustMcpSettings.tsx:51–59: both loading and a completed disabled read use the inline Off lede.
    const OFF: &str = "Off. No local server is listening.";
    for dark in [true, false] {
        let look = crate::look::controls::Look::new(dark);
        let loading = window(dark, SettingsPageId::App, |s| s.settings_panel.door = None);
        let description = under(&loading, &find(&loading, "door-setting-readonly"), OFF);
        // shell.css:25730–25736 styles the lede with text-secondary ink.
        assert_eq!(description.text_color, Some(look.c("text-secondary")));
        assert!(!find(&loading, "door-switch").focusable);
        let disabled = window(dark, SettingsPageId::App, |s| {
            s.settings_panel.door = Some(locust_core::door::State::default());
        });
        let row = find(&disabled, "settings-line-let-your-other-ai-apps-use-locust");
        let description = under(&disabled, &row, OFF);
        assert_eq!(description.text_color, Some(look.c("text-secondary")));
        assert_no_key(&disabled, "more-door");
        let enabled = window(dark, SettingsPageId::App, |s| {
            let mut state = locust_core::door::State::default();
            state.settings.enabled = true;
            s.settings_panel.door = Some(state);
        });
        assert!(!has_text(&enabled, OFF));
        let control = enabled.elements().into_iter().find(|el| el.role == "switch" && el.label.as_deref() == Some(DOOR_HEADING)).unwrap();
        assert!(control.focusable);
    }
}

#[test]
fn job180_a37_general_keeps_the_talk_section_only_on_windows() {
    // Screens.tsx:3547–3557 places it between Voice typing and Scout; TalkShortcutSetting.tsx:28 is Windows-only.
    for (platform, shown) in [("darwin", false), ("linux", false), ("win32", true)] {
        let rt = window(true, SettingsPageId::App, |s| s.settings_panel.platform_for_test = Some(platform));
        let voice = find(&rt, "settings-section-voice-typing").rect;
        let scout = find(&rt, "settings-section-scout-keeps-watch").rect;
        assert!(scout[1] > voice[1], "{platform}");
        if shown {
            let talk = find(&rt, "settings-section-talk-from-any-app");
            assert!(talk.rect[1] > voice[1] && talk.rect[1] < scout[1], "{platform}: {talk:?}");
            under(&rt, &talk, "Talk from any app");
        } else {
            assert_no_key(&rt, "settings-section-talk-from-any-app");
            assert!(!has_text(&rt, "Talk from any app"), "{platform}");
        }
    }
}

#[test]
fn job180_a39_auto_mode_uses_the_inline_state_paragraph_and_one_explanation() {
    // Screens.tsx:2863–2869, 2875–2878, 2884–2889; shell.css:25730–25736.
    const OFF: &str = "Off. Teammates may change files inside the project folder and nowhere else.";
    const ON: &str = "On. A run started in Auto goes ahead without asking and is not kept to the project folder.";
    for dark in [true, false] {
        let rt = window(dark, SettingsPageId::Teammates, |_| {});
        let row = find(&rt, "settings-line-auto-mode");
        let lede = under(&rt, &row, OFF);
        assert_eq!(lede.text_color, Some(crate::look::controls::Look::new(dark).c("text-secondary")));
        let switcher = find(&rt, "settings-auto-mode");
        assert!(lede.rect[0] + lede.rect[2] <= switcher.rect[0], "lede must not go under the switch");
        assert_no_key(&rt, "more-auto-mode");
        assert_eq!(find(&rt, "how-it-works-auto-mode").expanded, Some(false));
        let rt = window(dark, SettingsPageId::Teammates, |s| s.settings_panel.settings.auto_mode = true);
        under(&rt, &find(&rt, "settings-line-auto-mode"), ON);
        assert!(!has_text(&rt, OFF));
        assert_eq!(find(&rt, "how-it-works-auto-mode").expanded, Some(false));
    }
}
