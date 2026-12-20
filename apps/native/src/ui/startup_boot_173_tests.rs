use super::*;

// case: SplashApp.tsx:31–48,50–64; main/index.ts:11222–11261 at 3f8b2e0b2: real discovery and a hard cap.
#[test]
fn startup_splash_is_held_by_discovery_then_leaves_without_a_second_sweep() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Home);
    begin_startup_boot(&mut s, false);
    assert!(crate::pages::is(&s, crate::pages::Page::Boot));
    assert!(!update_startup_boot(&mut s, 350));
    assert!(s.home.boot.finished.is_none());
    s.settings_panel.agents = Some(vec![locust_core::agents::Found {
        id: "codex".into(), display_name: "Codex".into(), installed: true,
        version: Some("0.50.0".into()), auth: locust_core::agents::Auth::Unknown,
        ready: false, status: locust_core::agents::Probe::AuthRequired,
        unsupported_note: None, through_cli: false, checking: false,
    }]);
    assert!(update_startup_boot(&mut s, 400));
    let rows = &s.home.boot_view.as_ref().unwrap().rows;
    assert_eq!(rows[0].result.as_deref(), Some(boot_view::SIGN_IN_REQUIRED));
    let dissolve_end = 400 + boot_view::SETTLE_DELAY_MS + boot_view::SETTLE_MS
        + boot_view::SETTLED_HOLD_MS + boot_view::DISSOLVE_MS;
    assert!(update_startup_boot(&mut s, dissolve_end));
    assert!(crate::pages::is(&s, crate::pages::Page::Home));
    assert!(s.home.boot_started.is_none());
    assert_eq!(s.settings_panel.agents.as_ref().unwrap().len(), 1);
    begin_startup_boot(&mut s, false);
    s.settings_panel.agents = None;
    assert!(update_startup_boot(&mut s, 12_000));
    assert!(crate::pages::is(&s, crate::pages::Page::Home));
}

// case: main/index.ts:11222–11244 at 3f8b2e0b2: the switch and a background launch skip the splash.
#[test]
fn startup_splash_stays_out_of_off_and_background_launches() {
    let mut s = State::default();
    s.settings_panel.settings.tube = "off".into();
    begin_startup_boot(&mut s, false);
    assert!(s.home.boot_started.is_none());
    assert!(!crate::pages::is(&s, crate::pages::Page::Boot));
    s.settings_panel.settings.tube = "full".into();
    begin_startup_boot(&mut s, true);
    assert!(s.home.boot_started.is_none());
    assert!(!crate::pages::is(&s, crate::pages::Page::Boot));
}
