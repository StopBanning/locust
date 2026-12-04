//! The paired picture fixtures use the discovery response seeded in electron-refs.mjs (TEAM and READY).
use super::*;

fn assert_ready_in_scenes(names: &[&str]) {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for name in names {
        let (_, scene) = crate::SCENES.iter().find(|(candidate, _)| candidate == name)
            .unwrap_or_else(|| panic!("missing paired scene {name}"));
        for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
            for dark in [false, true] {
                for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
                    let mut state = State::default();
                    scene(&mut state);
                    state.appearance = Some(dark);
                    state.browser.initialized = true;
                    let agents = state.settings_panel.agents.as_deref().unwrap_or_default();
                    let ids: Vec<_> = agents.iter().filter(|row| locust_core::agents::connected(row))
                        .map(|row| row.id.clone()).collect();
                    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
                    fonts.set_font_smoothing(smoothing);
                    let mut rt = rune::Runtime::with_text(state, crate::view, size, rune::Env::new(dark, 1.0), fonts);
                    rt.frame(0.0);
                    rt.frame(0.6);
                    let words = rt.elements().into_iter()
                        .find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-ready-words"))
                        .unwrap_or_else(|| panic!("{name} sidebar did not draw its ready count"));
                    assert_eq!(words.text.as_deref(), Some("3 agents ready"), "{name}: {size:?}, {dark}, {smoothing:?}");
                    assert_eq!(ids, ["codex", "antigravity", "opencode"], "{name} uses Electron's discovery fixture");
                }
            }
        }
    }
}

#[test]
fn empty_and_team_picture_feet_show_the_three_fixture_agents() {
    assert_ready_in_scenes(&["empty", "empty-light", "people", "people-light"]);
}

#[test]
fn settings_picture_feet_keep_the_discovery_reading_after_opening_settings() {
    assert_ready_in_scenes(&["settings", "settings-light"]);
}

#[test]
fn live_and_finished_thread_picture_feet_show_the_three_fixture_agents() {
    assert_ready_in_scenes(&["thread-quiet", "thread-stop", "thread-steps", "thread-failed", "thread-command"]);
}

// electron-refs.mjs captures Electron on a Mac, where VoiceButton.tsx:145–150 keeps the mic. The paired
// scenes must say so themselves: falling back to the host would drop the mic on Linux, where CI pins them.
#[test]
fn the_paired_composer_scenes_describe_a_mac_whatever_the_host() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for name in ["empty", "empty-light", "context-menu", "context-menu-light", "thread-rich", "thread-rich-light",
        "thread-quiet", "thread-stop", "thread-steps", "thread-failed", "thread-command", "thread-next", "thread-plan"]
    {
        let (_, scene) = crate::SCENES.iter().find(|(candidate, _)| *candidate == name)
            .unwrap_or_else(|| panic!("missing paired scene {name}"));
        let mut state = State::default();
        scene(&mut state);
        assert_eq!(state.voice.stated_platform(), Some("darwin"), "{name} must not fall back to the host platform");
        state.browser.initialized = true;
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
        let mut rt = rune::Runtime::with_text(state, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0), fonts);
        rt.frame(0.0);
        rt.frame(0.6);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some("Voice typing")),
            "{name} draws Electron's mic");
    }
}
