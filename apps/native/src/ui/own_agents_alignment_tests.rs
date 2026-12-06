//! No Electron test pins these boxes. The production Settings pane and its controls are measured
//! against shell.css, including the inline summary's containing line and the buttons' border boxes.
use super::*;
use locust_core::acp_agents::AcpAgent;
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

fn settings(dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    s.appearance = Some(dark);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    s.own_agents.agents = Some(vec![AcpAgent {
        id: "acp_goose".into(), name: "Goose".into(), command_line: "goose acp".into(), answer: None, tested_at: None,
    }]);
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(s, |s, cx| view(s, &Palette::new(cx.system_dark())),
        (976.0, 3800.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn keyed(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn near(actual: f32, expected: f32) {
    // CSS subpixel boxes can round differently at scale 1; this still catches a single-pixel move.
    assert!((actual - expected).abs() < 0.9, "expected {expected}, got {actual}");
}

fn appearances(mut check: impl FnMut(bool, Runtime<State>)) {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            check(dark, settings(dark, smoothing));
        }
    }
}

#[test]
fn acp_more_leaves_a_description_line_before_the_saved_rows() {
    appearances(|_, rt| {
        // shell.css:12435–12451,25770–25778,25788–25793: 13×1.55 description line,
        // 12×1.55 summary, and the 4px saved-list margin.
        let summary = keyed(&rt, "how-it-works-acp-agents");
        let lede = keyed(&rt, "acp-agents-lede");
        let kept = keyed(&rt, "acp-agent-kept");
        near(summary.rect[3], 12.0 * 1.55);
        near(kept.rect[1] - (lede.rect[1] + lede.rect[3]), 10.0 + 13.0 * 1.55 + 4.0);
        assert!(summary.rect[2] < 100.0, "the inline summary must not fill its 648px line: {summary:?}");
    });
}

#[test]
fn acp_only_the_inline_summary_opens_how_it_works() {
    appearances(|_, mut rt| {
        // Screens.tsx's More uses a summary. The box outside that summary is not a control.
        let [x, y, w, h] = keyed(&rt, "how-it-works-acp-agents").rect;
        rt.pointer_down(x + w + 40.0, y + h / 2.0);
        rt.pointer_up(x + w + 40.0, y + h / 2.0);
        rt.frame(0.016);
        assert!(!rt.state.settings_panel.folds.is_open("acp-agents"));
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.016);
        assert!(rt.state.settings_panel.folds.is_open("acp-agents"));
    });
}

#[test]
fn acp_action_buttons_reserve_the_css_borders_inside_their_boxes() {
    appearances(|_, rt| {
        let elements = rt.elements();
        for (key, words, padding, height) in [
            ("acp-agent-remove-acp_goose", "Remove", 12.0, 30.0),
            ("acp-agent-test", "Test", 12.0, 30.0),
            ("acp-agent-add", "Add agent", 16.0, 32.0),
        ] {
            let button = keyed(&rt, key);
            let [x, y, w, h] = button.rect;
            // AcpAgentsSettings.tsx:53–65,111–129 and shell.css:686–697,11317–11326:
            // the label gets the horizontal padding and a 1px border on either side.
            let label = elements.iter().find(|e| e.text.as_deref() == Some(words)
                && e.rect[0] > x && e.rect[0] + e.rect[2] < x + w
                && e.rect[1] >= y && e.rect[1] < y + h).unwrap_or_else(|| panic!("label {words}"));
            near(h, height);
            near(label.rect[0] - x, padding + 1.0);
            near(x + w - (label.rect[0] + label.rect[2]), padding + 1.0);
        }
        near(keyed(&rt, "acp-agent-add").rect[1], keyed(&rt, "acp-agent-test").rect[1]);
    });
}

#[test]
fn acp_disabled_primary_action_is_quieter_than_disabled_test() {
    appearances(|_, rt| {
        // AcpAgentsSettings.tsx:115,127; shell.css:710–713,11338–11341.
        let test = keyed(&rt, "acp-agent-test");
        let add = keyed(&rt, "acp-agent-add");
        assert!(!test.focusable && !add.focusable);
        assert!((test.opacity - 0.5).abs() < 0.001);
        assert!((add.opacity - 0.38).abs() < 0.001);
    });
}

#[test]
fn acp_keeps_the_text_and_caret_in_the_middle_of_the_single_line_inputs() {
    // No Electron geometry case. AcpAgentsSettings.tsx:101–110 uses input elements,
    // not textareas. shell.css:24–29,10821–10844 distinguishes their line boxes.
    appearances(|_, mut rt| {
        for key in ["acp-agent-name", "acp-agent-command"] {
            let [x, y, w, h] = keyed(&rt, key).rect;
            near(h, 34.0);
            rt.pointer_down(x + w * 0.5, y + h * 0.5);
            rt.pointer_up(x + w * 0.5, y + h * 0.5);
            rt.paste("A test word");
            rt.frame(0.016);
            let entry = keyed(&rt, key);
            let [_, at, _, tall] = entry.caret.expect("the real field owns a caret");
            let center = entry.rect[1] + entry.rect[3] * 0.5;
            // Fonts have different ascent/descent metrics. They share the centered line box.
            assert!((at + tall * 0.5 - center).abs() < 2.0, "{key}: {entry:?}");
        }
    });
}
