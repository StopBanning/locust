//! Geometry from ChatAppsSettings.tsx and TelegramSettings.tsx with the pane's CSS, through the live App mount.
use super::*;
use super::chat_app_row_port_tests::{declaration, element, points};
use locust_core::chat_apps::{ChatAppBot, ChatAppLink};
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SUMMARY: &str = "how-it-works-chat-apps";
const SUMMARY_TEXT: &str = "how-it-works-chat-apps-text";

fn fixture(dark: bool) -> State {
    let mut s = State::default();
    s.appearance = Some(dark);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.settings_panel.search.text = "Chat apps".into();
    s.chat_apps.telegram = ChatAppSettings {
        connected: true,
        bot: Some(ChatAppBot {
            username: "fixture_bot".into(), name: "Fixture".into(), invite: None, team: None, open: None,
        }),
        link: Some(ChatAppLink {
            url: "https://t.me/fixture_bot?start=fixture".into(), until: "2099-11-08T16:24:00Z".into(),
        }),
        ..Default::default()
    };
    s
}

fn window(dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(
        fixture(dark), |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
        (1215.0, 1900.0), Env::new(dark, 1.0), fonts,
    );
    rt.frame(0.0);
    rt
}

fn bottom(e: &ElementInfo) -> f32 { e.rect[1] + e.rect[3] }

fn near(actual: f32, expected: f32) {
    // Chromium truncates each line to a 1/64 px layout unit. Rune rounds to the closest one.
    assert!((actual - expected).abs() < 0.20, "wanted {expected}, got {actual}");
}

#[test]
fn chat_apps_how_it_works_is_flush_and_uses_only_its_own_line_height() {
    // No Electron case pins the disclosure's geometry; read the more-specific CSS for a line section.
    let margin = points(declaration(CSS, ".lc-settings__pane .lc-settings__section--line .lc-settings__more", "margin-top"));
    let summary_pane = CSS.split_once(r#"/* "How it works": a quiet line"#).unwrap().1;
    let summary_size = points(declaration(summary_pane, ".lc-settings__pane .lc-settings__more > summary", "font-size"));
    let leading = points("var(--lc-leading-prose)");
    let parent_size = points(declaration(CSS, ".lc-settings__more", "font-size"));
    let marker = points(declaration(CSS, ".lc-settings__more > summary::before", "width"));
    let gap = points(declaration(CSS, ".lc-settings__more > summary", "gap"));
    for dark in [true, false] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let rt = window(dark, smoothing);
            let list = element(&rt, "chat-apps-list");
            let fold = element(&rt, "chat-apps-more");
            let summary = element(&rt, SUMMARY);
            let words = element(&rt, "chat-apps-more-words");
            let marker_el = element(&rt, "chat-apps-more-marker");
            let outer = element(&rt, "chat-apps-box");
            near(fold.rect[1] - bottom(&list), margin);
            near(fold.rect[3], parent_size * leading);
            near(outer.rect[1] + outer.rect[3] - bottom(&fold), 14.0); // shell.css's section padding.
            near(summary.rect[0], list.rect[0]);
            near(words.rect[0] - summary.rect[0], marker + gap);
            near(marker_el.rect[2], marker);
            near(words.rect[3], summary_size * leading);
            assert_eq!(summary.expanded, Some(false));
            assert!(summary.focusable);
        }
    }
}

#[test]
fn chat_apps_telegram_pairing_aligns_to_the_row_body_not_the_phone_sections_margin() {
    // CSS geometry; the separate named Telegram test covers the link and exact QR module grid.
    let qr_w = points(declaration(CSS, ".lc-phone__qr", "width"));
    let qr_h = points(declaration(CSS, ".lc-phone__qr", "height"));
    let pair_gap = points(declaration(CSS, ".lc-phone", "gap"));
    let row_gap = points(declaration(CSS, ".lc-chatapp", "gap"));
    let row_pad = points(declaration(CSS, ".lc-chatapp", "padding-block"));
    let row_border = points(declaration(CSS, ".lc-chatapp", "border-bottom").split_whitespace().next().unwrap());
    let list_rule = points(declaration(CSS, ".lc-chatapps", "border-top").split_whitespace().next().unwrap());
    let section_selector = ".lc-settings__pane .lc-settings__section,\n.lc-settings__pane .lc-settings__section--line";
    let section_pad = points(declaration(CSS, section_selector, "padding").split_whitespace().next().unwrap());
    let list_margin = points(declaration(CSS, ".lc-chatapps", "margin").split_whitespace().next().unwrap());
    for dark in [true, false] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let rt = window(dark, smoothing);
            let head = element(&rt, "chat-app-head-telegram");
            let body = element(&rt, "chat-app-body-telegram");
            let pair = element(&rt, "chat-telegram-pair");
            let side = element(&rt, "chat-telegram-pair-side");
            let qr = element(&rt, "phone-code");
            let outer = element(&rt, "chat-apps-box");
            let heading = element(&rt, "chat-apps-heading-line");
            let names = ["discord", "slack", "telegram"];
            let all_heads: f32 = names.iter().map(|name| element(&rt, &format!("chat-app-head-{name}")).rect[3]).sum();
            let boxes_up_to_qr = section_pad + heading.rect[3] + list_margin + list_rule
                + all_heads + 5.0 * row_pad + 2.0 * row_border + row_gap;
            near(qr.rect[1] - outer.rect[1], boxes_up_to_qr);
            near(body.rect[1] - bottom(&head), row_gap);
            near(pair.rect[1], body.rect[1]);
            assert_eq!(qr.rect, [head.rect[0], side.rect[1], qr_w, qr_h]);
            near(side.rect[0] - (qr.rect[0] + qr_w), pair_gap);
        }
    }
}

#[test]
fn chat_apps_setup_button_padding_is_inside_the_rule_and_its_press_opens_only_its_steps() {
    // CSS box sizing at the real App mount, and the disclosure's real press (ChatAppRow.tsx's setup button).
    let horizontal = points(declaration(CSS, ".lc-button", "padding").split_whitespace().nth(1).unwrap());
    let height = points(declaration(CSS, ".lc-button", "height"));
    let border = points(declaration(CSS, ".lc-button", "border").split_whitespace().next().unwrap());
    for dark in [true, false] {
        let mut rt = window(dark, FontSmoothing::Off);
        let setup = element(&rt, "chat-app-toggle-discord");
        let label = rt.elements().into_iter().find(|e| {
            !e.exiting && e.text.as_deref() == Some("Set up") && e.path.starts_with(&setup.path) && e.path != setup.path
        }).unwrap();
        near(label.rect[0] - setup.rect[0], horizontal + border);
        near(setup.rect[3], height);
        let (x, y) = rt.find("chat-app-toggle-discord").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.find("chat-discord-token").is_some());
        assert!(rt.find("chat-slack-app-token").is_none());
        assert_eq!(element(&rt, "chat-app-toggle-discord").expanded, Some(true));
    }
}

#[test]
fn chat_apps_how_it_works_rejects_a_press_from_a_frame_that_was_left() {
    // Screens.tsx:1395–1400 uses a real details summary, not a host action.
    let mut rt = window(true, FontSmoothing::Off);
    let (x, y) = rt.find(SUMMARY).unwrap();
    let press = |rt: &mut Runtime<State>| {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    };
    // Navigation updates state before the old disclosure has been redrawn.
    if crate::pages::is(&rt.state, crate::pages::Page::Settings) {
        crate::pages::show(&mut rt.state, crate::pages::Page::Conversation);
    }
    press(&mut rt);
    assert!(!rt.state.settings_panel.folds.is_open("chat-apps"));
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
    rt.frame(0.0);

    rt.update(|s, _| s.chat_apps.clear_copied());
    press(&mut rt);
    assert_eq!(element(&rt, SUMMARY).expanded, Some(false));
    assert!(rt.find(SUMMARY_TEXT).is_none());
    press(&mut rt);
    assert_eq!(element(&rt, SUMMARY).expanded, Some(true));
    assert!(rt.find(SUMMARY_TEXT).is_some());
    press(&mut rt);
    assert_eq!(element(&rt, SUMMARY).expanded, Some(false));
    assert!(rt.find(SUMMARY_TEXT).is_none());
}

#[test]
fn chat_app_status_notes_use_electrons_reading_width() {
    // case: ChatAppRow.tsx:76–77; shell.css:24643,25729–25736 use a 58ch note, not the whole row.
    let notes = CSS.split_once("/* What a setting is doing, said one size down").unwrap().1;
    assert_eq!(declaration(notes, ".lc-settings__pane .lc-settings__note", "max-width"), "58ch");
    let message = "Check that the app is connected on this computer. ".repeat(6);
    for dark in [true, false] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let mut rt = window(dark, smoothing);
            rt.update(|s, _| {
                s.chat_apps.discord.message = Some(message.clone());
                s.chat_apps.read_for_test = Some(std::sync::Arc::new(|app| {
                    (app != ChatAppId::Discord).then(ChatAppSettings::default)
                }));
                reload(s);
            });
            finish_read_test(&mut rt.state);
            rt.invalidate();
            rt.frame(0.0);
            let row = element(&rt, "chat-app-discord");
            let note = element(&rt, "chat-app-message-discord");
            let failure = element(&rt, "chat-app-failure-discord");
            assert!(row.rect[2] > CHAT_NOTE_CAP + 30.0, "the row is wide enough to exercise the note cap");
            near(note.rect[2], CHAT_NOTE_CAP);
            near(failure.rect[2], CHAT_NOTE_CAP);
            assert_eq!(note.text.as_deref(), Some(message.as_str()));
            assert_eq!(failure.role, "status");
            assert_eq!(failure.text.as_deref(), Some("This setting could not be read. It is unchanged."));
        }
    }
}

#[test]
fn chat_apps_more_marker_turns_on_electrons_curve_then_goes_idle() {
    // case: shell.css:12454–12460 rotates the actual More marker over 120ms ease.
    let transition = declaration(CSS, ".lc-settings__more > summary::before", "transition");
    let mut parts = transition.split_whitespace();
    assert_eq!(parts.next(), Some("transform"));
    let seconds = parts.next().unwrap().trim_end_matches("ms").parse::<f64>().unwrap() / 1000.0;
    assert_eq!(parts.next(), Some("ease"));
    let angle = |rt: &Runtime<State>| rt.presented_pose("chat-apps-more-marker").expect("the More marker").rotation();
    let quarter = std::f32::consts::FRAC_PI_2;
    for dark in [true, false] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let mut s = fixture(dark);
            s.chat_apps.telegram = ChatAppSettings::default();
            let mut rt = Runtime::new(s, |s, cx| chat_more(s, &crate::look::controls::Look::new(cx.system_dark())),
                (680.0, 850.0), Env::new(dark, 1.0));
            rt.set_font_smoothing(smoothing);
            rt.frame(0.0);
            assert_eq!(angle(&rt), 0.0);
            for open in [true, false] {
                let (x, y) = rt.find(SUMMARY).unwrap();
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.pointer_leave();
                rt.frame(0.0);
                assert_eq!(rt.state.settings_panel.folds.is_open("chat-apps"), open);
                assert_eq!(angle(&rt), if open { 0.0 } else { quarter });
                assert!(rt.frame(seconds / 2.0));
                let mid = angle(&rt);
                // CSS ease (0.25, 0.1, 0.25, 1) has progressed about 80% at half the duration.
                let progress = if open { mid / quarter } else { 1.0 - mid / quarter };
                assert!((progress - 0.8024).abs() < 0.02, "the disclosure needs CSS ease; midpoint was {mid}");
                rt.frame(seconds / 2.0 + 0.001);
                assert!((angle(&rt) - if open { quarter } else { 0.0 }).abs() < 0.001);
                // Allow the final settled paint; no continued transition on the paragraph.
                rt.frame(0.016);
                assert!(!rt.frame(0.016), "the completed disclosure asks for no more frames: {:?}", rt.elements()
                    .into_iter().filter(|e| e.moving).map(|e| (e.key, e.role)).collect::<Vec<_>>());
            }
        }
    }
}
