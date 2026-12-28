//! Screens.tsx's ProblemReport: a read-only log receipt and the two computer actions.
use super::*;
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

fn draw(state: State, dark: bool, smooth: FontSmoothing) -> Runtime<State> {
    let mut rt = Runtime::new(state, |s, cx| settings_section(s, &Palette::new(cx.system_dark())),
        (680.0, 800.0), Env::new(dark, 1.0));
    rt.set_font_smoothing(smooth);
    rt.frame(0.0);
    rt
}

fn node(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

#[test]
fn report_draws_the_own_profiles_log_receipt_and_byte_count() {
    // Screens.tsx:1519–1526, main/index.ts:6578–6587, status.ts:677–687.
    let dir = crate::tests::TempDir::new();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let mut state = State::default();
    state.data = Some(store.clone());
    let path = locust_core::diagnostic_log::log_path(store.root());
    let rt = draw(state, true, FontSmoothing::On);
    assert_eq!(node(&rt, "settings-problem-log-path").text.as_deref(), path.to_str());
    assert_eq!(node(&rt, "settings-problem-log-size").text.as_deref(), Some("nothing yet"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![b'x'; 10 * 1024 + 700]).unwrap();
    let rt = draw(rt.state, false, FontSmoothing::Off);
    assert_eq!(node(&rt, "settings-problem-log-size").text.as_deref(), Some("11 KB"));
}

#[test]
fn report_places_the_fold_between_the_log_receipt_and_the_two_buttons() {
    // Screens.tsx:1517–1558 and shell.css:2826–2850,9514–9516,20540–20544.
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let mut rt = draw(State::default(), dark, smoothing);
            let receipt = node(&rt, "settings-problem-report-receipt");
            let path = node(&rt, "settings-problem-log-path");
            let size = node(&rt, "settings-problem-log-size");
            let fold = node(&rt, "how-it-works-report-a-problem");
            let send = node(&rt, "settings-send-feedback");
            let show = node(&rt, "settings-show-log");
            assert!(receipt.rect[1] + receipt.rect[3] <= fold.rect[1]);
            // Grid's 6px row gap after a single line (body 13 * 1.55, or label 12 * 1.55 plus 2px).
            assert!((26.0..27.0).contains(&(size.rect[1] - path.rect[1])));
            assert!(fold.rect[1] + fold.rect[3] <= send.rect[1]);
            assert_eq!(send.rect[1], show.rect[1]);
            let gap = crate::look::tokens(dark).px("space-2");
            assert!((show.rect[0] - send.rect[0] - send.rect[2] - gap).abs() < 0.02);
            assert_eq!(fold.expanded, Some(false));
            press(&mut rt, "how-it-works-report-a-problem");
            assert_eq!(node(&rt, "how-it-works-report-a-problem").expanded, Some(true));
            assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("what happened, never what was said"))));
        }
    }
}

#[test]
fn settings_feedback_has_no_conversation_and_two_presses_keep_the_first_draft() {
    // Screens.tsx:1535–1544,1558. A Settings report never adds a conversation.
    let mut rt = draw(State::default(), true, FontSmoothing::Off);
    press(&mut rt, "settings-send-feedback");
    assert!(rt.state.feedback_dialog.open);
    assert!(rt.state.feedback_dialog.conversation.is_none());
    assert!(rt.state.feedback_dialog.last_sent.is_none());
    rt.state.feedback_dialog.description.replace_text("a local draft".to_owned());
    let generation = rt.state.feedback_dialog.generation;
    press(&mut rt, "settings-send-feedback");
    assert_eq!(rt.state.feedback_dialog.generation, generation);
    assert_eq!(rt.state.feedback_dialog.description.text, "a local draft");
}

#[test]
fn a_long_log_path_wraps_inside_general_at_the_minimum_window_width() {
    let dir = crate::tests::TempDir::new();
    let store = crate::store::Store::new(dir.0.join("x".repeat(150)), dir.0.join("electron")).unwrap();
    let mut state = State::default();
    state.data = Some(store.clone());
    crate::pages::show(&mut state, crate::pages::Page::Settings);
    state.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    // MIN_WINDOW_WIDTH minus the full 268px desktop sidebar (tokens.css --lc-sidebar-width).
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - 268.0;
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(state, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (width, 4000.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    let card = node(&rt, "settings-problem-report-box");
    let path = node(&rt, "settings-problem-log-path");
    let receipt = node(&rt, "settings-problem-report-receipt");
    let title = rt.elements().into_iter().find(|e| e.path.starts_with(&receipt.path)
        && e.text.as_deref() == Some("Log")).unwrap();
    assert_eq!(path.text.as_deref(), locust_core::diagnostic_log::log_path(store.root()).to_str());
    assert!((title.rect[1] - path.rect[1]).abs() < 0.25);
    assert!((title.rect[3] - 13.0 * 1.55).abs() < 0.5);
    assert!(path.rect[3] > 2.0 * 13.0 * 1.55, "{path:?}");
    let inner_end = card.rect[0] + card.rect[2] - 16.0;
    assert!(path.rect[0] + path.rect[2] <= inner_end + 0.25);
    for key in ["settings-send-feedback", "settings-show-log"] {
        let control = node(&rt, key);
        assert!(control.rect[0] >= card.rect[0] + 15.75);
        assert!(control.rect[0] + control.rect[2] <= inner_end + 0.25);
    }
}
