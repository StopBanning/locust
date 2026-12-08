//! The managed policy shown in the real General page body.
use super::*;
use locust_core::org_policy::{use_policy_on_this_thread, PolicyState};
use rune::{ElementInfo, Env, FontSmoothing, Runtime};
use serde_json::json;

struct PolicyGuard;
impl Drop for PolicyGuard {
    fn drop(&mut self) {
        use_policy_on_this_thread(None);
    }
}

fn general(policy: PolicyState, dark: bool, smoothing: FontSmoothing, width: f32) -> Runtime<State> {
    let _policy = PolicyGuard;
    use_policy_on_this_thread(Some(policy));
    let mut state = State::default();
    crate::pages::show(&mut state, crate::pages::Page::Settings);
    state.settings_panel.page = Some(SettingsPageId::App);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(state, |s, cx| view(s, &Palette::new(cx.system_dark())),
        (width, 1600.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn policy(value: serde_json::Value) -> PolicyState {
    PolicyState {
        present: true,
        path: "/admin/Locust/policy.json".into(),
        policy: value.as_object().unwrap().clone(),
        error: None,
    }
}

fn find(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} missing from General"))
}

#[test]
fn names_the_policy_file_and_uses_the_full_setting_labels() {
    // case: organizationPolicy.tsx:16–20, 27–30 (managed-controls-say-who-set-them.test.tsx:19–28).
    let rt = general(policy(json!({
        "monthlyLimitUsd": 10, "otherApps": false, "terminal": true, "browser": false, "accounts": true
    })), true, FontSmoothing::Off, 1215.0);
    assert_eq!(find(&rt, "org-policy-path").text.as_deref(), Some("/admin/Locust/policy.json"));
    let words: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    for expected in [
        "Maximum monthly limit per teammate (USD): $10 a month",
        "Access from other AI apps, the locust command and editors: Off",
        "Terminal panel: Allowed",
        "Browser panel: Off",
        "Added agent accounts: Allowed",
    ] {
        assert!(words.iter().any(|s| s == expected), "missing setting: {expected}");
    }
}

#[test]
fn shows_an_unlabelled_policy_setting_by_its_key_instead_of_the_version() {
    // case: organizationPolicy.tsx:16–25, 30 (the entries loop uses the raw key fallback).
    let rt = general(policy(json!({"version": 1, "otherApps": false, "chatApps": false, "terminal": true})),
        true, FontSmoothing::Off, 1215.0);
    let chat = find(&rt, "org-policy-setting-chatApps");
    assert!(find(&rt, "org-policy-setting-otherApps").rect[1] < chat.rect[1]);
    assert!(chat.rect[1] < find(&rt, "org-policy-setting-terminal").rect[1]);
    assert!(rt.elements().into_iter().any(|e| e.text.as_deref() == Some("chatApps: Off")));
    assert!(!rt.elements().into_iter().any(|e| e.key.as_deref() == Some("org-policy-setting-version")));
}

#[test]
fn general_shows_no_policy_when_absent_and_the_empty_and_restart_notes_when_present() {
    // case: organizationPolicy.tsx:24, 31–32.
    let mut input = policy(json!({ "version": 1 }));
    let rt = general(input.clone(), false, FontSmoothing::Off, 1215.0);
    assert_eq!(find(&rt, "org-policy-empty").text.as_deref(), Some("This policy sets no restrictions."));
    assert_eq!(find(&rt, "org-policy-restart").text.as_deref(),
        Some("Your choices can be more restrictive. Policy changes take effect when Locust restarts."));
    assert!(find(&rt, "org-policy-empty").rect[1] < find(&rt, "org-policy-restart").rect[1]);
    input.present = false;
    let rt = general(input, false, FontSmoothing::Off, 1215.0);
    assert!(!rt.elements().into_iter().any(|e| e.key.as_deref() == Some("org-policy-section")));
}

#[test]
fn unreadable_policy_keeps_its_normal_heading_and_path_and_an_amber_alert() {
    // case: organizationPolicy.tsx:27–29, shell.css:19128–19130, 25808–25813.
    for dark in [false, true] {
        // Drive the same read failure as the app, without creating or touching the policy path.
        let broken = locust_core::org_policy::read_policy("/admin/Locust/policy.json",
            &|_| Err(std::io::ErrorKind::PermissionDenied.into()), &mut |_| {});
        let rt = general(broken, dark, FontSmoothing::Off, 1215.0);
        let colors = crate::look::controls::Look::new(dark);
        let heading = find(&rt, "org-policy-heading");
        let path = find(&rt, "org-policy-path");
        let alert = find(&rt, "org-policy-alert");
        assert_eq!(heading.text_color, Some(colors.c("text-primary")));
        assert_eq!(path.text.as_deref(), Some("/admin/Locust/policy.json"));
        assert_eq!(alert.role, "alert");
        assert_eq!(alert.text_color, Some(colors.c("amber-text")));
        assert_eq!(alert.text.as_deref(), Some("Locust cannot use the organization policy at /admin/Locust/policy.json. The file could not be read. No turns or connections will start until your administrator fixes it and Locust is restarted."));
        assert!(heading.rect[1] < path.rect[1] && path.rect[1] < alert.rect[1]);
        assert!(!rt.elements().into_iter().any(|e| e.key.as_deref() == Some("org-policy-restart")));
    }
}

#[test]
fn the_policy_list_hangs_its_markers_and_sets_its_name_in_settings_heading_type() {
    // case: organizationPolicy.tsx:27–30; shell.css:24–30, 25707–25716, 25808–25813.
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    assert!(CSS.contains("margin: 0 0 4px;\n  font-size: 13px;\n  font-weight: 600;"));
    assert!(CSS.contains("padding: 14px var(--lc-settings-box-pad);"));
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [false, true] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let rt = general(policy(json!({ "allowedAgents": ["codex"] })),
                dark, smoothing, 1900.0);
            let section = find(&rt, "org-policy-section");
            let heading = find(&rt, "org-policy-heading");
            let line = find(&rt, "org-policy-setting-allowedAgents");
            let list = find(&rt, "org-policy-list");
            assert_eq!(list.role, "list");
            assert_eq!(line.role, "listitem");
            assert!((line.rect[0] - list.rect[0] - 40.0).abs() < 0.1);
            assert!((heading.rect[0] - section.rect[0] - 16.0).abs() < 0.1);
            assert!((heading.rect[3] - 13.0 * 1.55).abs() < 0.5, "heading is a single 13px/1.55 line");
            let marker = find(&rt, "org-policy-marker-allowedAgents");
            assert!((marker.rect[0] - line.rect[0] + 15.0).abs() < 0.1);
            assert_eq!(&marker.rect[2..], &[4.0, 4.0]);
            assert_eq!(marker.radius, 2.0);
            let words = "Allowed AI agents: Codex CLI";
            let label = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap();
            let body = type_::BODY_INHERITED.lh(13.5 * 1.55);
            let (w, _) = rune::text::measure(words, &[rune::Span::new(0, "Allowed AI agents".len()).weight(700.0)], body, None);
            assert!((label.rect[2] - w).abs() <= 1.0, "drawn label width {} vs bold label width {w}", label.rect[2]);
        }
    }
}

#[test]
fn every_known_setting_is_listed_in_electrons_parser_order_whatever_the_file_order() {
    // case: main/organization-policy.ts:75–81: the parser rebuilds the policy in a fixed order, and
    // organizationPolicy.tsx:30 lists its entries in that order.
    let rt = general(policy(json!({"version": 1, "accounts": true, "browser": false, "terminal": true, "cloud": false,
        "chatApps": false, "phone": true, "otherApps": false, "monthlyLimitUsd": 12.5, "highestMode": "plan",
        "allowedModels": {"codex": ["*"]}, "allowedAgents": ["codex"]})), true, FontSmoothing::Off, 1215.0);
    let order = ["allowedAgents", "allowedModels", "highestMode", "monthlyLimitUsd", "otherApps", "phone", "chatApps",
        "cloud", "terminal", "browser", "accounts"];
    let tops: Vec<f32> = order.iter().map(|key| find(&rt, &format!("org-policy-setting-{key}")).rect[1]).collect();
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "rows out of Electron's order: {tops:?}");
}
