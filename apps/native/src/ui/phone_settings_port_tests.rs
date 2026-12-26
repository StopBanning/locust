use super::*;
use crate::settings_pages::SettingsPageId;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn css_rule(selector: &str, property: &str) -> f32 {
    let block = CSS.split_once(selector).unwrap().1.split_once('}').unwrap().0;
    block.split(';').find_map(|decl| {
        let (key, value) = decl.trim().split_once(':')?;
        (key == property).then(|| value.trim().strip_suffix("px").unwrap().parse().unwrap())
    }).unwrap()
}

fn render(mut s: State) -> Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::App);
    let mut rt = Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1200.0, 4200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} was not drawn in Settings"))
}

fn words(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter_map(|e| (!e.exiting).then_some(e.text).flatten()).collect::<Vec<_>>().join("\n")
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let point = rt.find(key).unwrap_or_else(|| panic!("{key} is not in Settings"));
    rt.pointer_down(point.0, point.1);
    rt.pointer_up(point.0, point.1);
    rt.frame(1.0);
}

// Code-only: PhoneSettings.tsx:104–126. Unlike a missing service notice, the off line and the
// choice of a way are both present before the settings have answered.
#[test]
fn the_phone_setting_reads_off_even_before_a_host_answers() {
    let mut rt = render(State::default());
    assert_eq!(element(&rt, "phone-lede").text.as_deref(), Some(
        "Off. Turn it on to check on your teammates from your phone, answer approval cards and send the next message."
    ));
    assert_eq!(element(&rt, "phone-switch").label.as_deref(), Some("Use Locust from your phone"));
    assert!(!words(&rt).contains("Your phone opens when Locust runs on its own engine."));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("more-phone")));
    press(&mut rt, "phone-way-wifi");
    assert!(rt.state.phone_picked_wifi);
    assert!(rt.state.phone_anywhere.is_none(), "picking a way before turning it on pairs nothing");
}

// Code-only CSS measurement: shell.css .lc-segmented and .lc-phone__qr; no Electron layout case.
#[test]
fn the_phone_ways_share_one_track_and_the_qr_matches_the_css_square() {
    let mut s = State::default();
    s.settings_panel.phone = Some(PhoneSettings {
        enabled: true, url: Some("http://192.168.1.10:47740/#PairPhone123".into()),
        ..Default::default()
    });
    let rt = render(s);
    let box_el = element(&rt, "phone-settings-box");
    let ways = element(&rt, "phone-ways");
    let wifi = element(&rt, "phone-way-wifi");
    let qr = element(&rt, "phone-code");
    let box_radius = css_rule(".lc-settings__pane .lc-settings__section--line {\n  max-width: 680px;", "border-radius");
    let track_radius = css_rule(".lc-segmented {", "border-radius");
    let button_height = css_rule(".lc-segmented > .lc-button {", "height");
    let side = css_rule(".lc-phone__qr {", "width");
    let radius = css_rule(".lc-phone__qr {", "border-radius");
    assert_eq!(box_el.radius, box_radius);
    assert_eq!(ways.role, "radiogroup");
    assert_eq!(ways.radius, track_radius);
    assert_eq!(wifi.rect[3], button_height);
    assert_eq!(ways.rect[3], button_height + 2.0 * css_rule(".lc-segmented {", "padding"));
    let track_hex = TOKENS.split_once("--lc-segment-thumb:").unwrap().1.split_once(';').unwrap().0.trim();
    assert_eq!(wifi.fill, rune::color::hex(track_hex).unwrap());
    assert_eq!(qr.rect[2], side);
    assert_eq!(qr.rect[3], side);
    assert_eq!(qr.radius, radius);
    let shown = words(&rt);
    assert!(shown.contains("On. Scan the code with your phone’s camera"));
    assert_eq!(shown.contains("The first time, Windows may ask whether Locust can use your network."), cfg!(target_os = "windows"));
    assert!(shown.contains("Anyone who scans this code"), "the safety notice remains on every platform");
    assert!(!shown.contains("http://192.168.1.10:47740/#PairPhone123"), "Electron renders the code, not a URL row");
}

// Code-only: PhoneSettings.tsx:161–177. One device with Full window on is enough, even if another is off.
#[test]
fn the_browser_hint_only_appears_for_a_phone_that_has_the_full_window() {
    let mut s = State::default();
    let mut link = disabled_anywhere();
    link.enabled = true;
    link.devices.push(PairedDeviceView {
        id: "sample".into(), name: "iPhone".into(), added: "2026-11-28T00:00:00.000Z".into(),
        seen: None, online: false, alerts: false, desk: Some(false), github: false,
    });
    s.phone_anywhere = Some(link);
    let mut rt = render(s);
    let hint = "With Full window on, open app.locust.lol/desk in that device’s browser: the whole window, while this computer shows that it is open there.";
    assert!(!words(&rt).contains(hint));
    assert_eq!(element(&rt, "phone-desk-sample").label.as_deref(), Some("Let iPhone open the full window"));
    rt.update(|s, _| s.phone_anywhere.as_mut().unwrap().devices[0].desk = Some(true));
    rt.frame(1.0);
    assert_eq!(element(&rt, "phone-full-window-note").text.as_deref(), Some(hint));
}

// Code-only: PhoneSettings.tsx:61–79,116. Drive the actual read and Pair button without a service.
#[test]
fn phone_read_and_change_failures_keep_the_old_state_visible() {
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    read(&mut s);
    let mut rt = render(s);
    assert_eq!(element(&rt, "phone-error").text.as_deref(), Some("This setting could not be read. It is unchanged."));
    let mut previous = disabled_anywhere();
    previous.enabled = true;
    rt.update(|s, _| s.phone_anywhere = Some(previous.clone()));
    rt.frame(0.1);
    press(&mut rt, "phone-pair");
    let failure = element(&rt, "phone-error");
    assert_eq!(failure.role, "status");
    assert_eq!(failure.text.as_deref(), Some("This setting could not be changed. It is unchanged."));
    assert_eq!(rt.state.phone_anywhere.as_ref(), Some(&previous));
}

// case: PhoneSettings.tsx:142–156 — success says Copied for this code in either pairing branch.
#[test]
fn the_live_phone_copy_receipt_belongs_to_each_pairing_link() {
    use locust_core::phone_anywhere::PairingCode;
    for desk in [false, true] {
        let url = format!("https://example.invalid/fixture#{desk}");
        let mut s = State::default();
        let mut link = disabled_anywhere();
        link.enabled = true;
        link.code = Some(PairingCode { url: url.clone(), until: "2099-01-01T00:00:00.000Z".into(), desk });
        s.phone_anywhere = Some(link);
        let mut rt = render(s);
        let memory = rune::clipboard::memory();
        rt.use_clipboard(&memory);
        assert_eq!(element(&rt, "phone-copy").label.as_deref(), Some("Copy the link"));
        assert!(rt.accessibility_action("phone-copy", rune::accesskit::Action::Click, None));
        for _ in 0..3 { rt.frame(0.0); }
        assert_eq!(memory.text().as_ref().map(|text| text.as_str()), Some(url.as_str()));
        assert_eq!(element(&rt, "phone-copy").label.as_deref(), Some("Copied"));
        rt.update(|s, _| s.phone_anywhere.as_mut().unwrap().code.as_mut().unwrap().url.push_str("-new"));
        rt.frame(0.0);
        assert_eq!(element(&rt, "phone-copy").label.as_deref(), Some("Copy the link"));
    }
}

// PhoneSettings.tsx:142–156: both real copy buttons acknowledge success for
// 2,500ms, and a refused write (even identical to the old clipboard) says nothing.
#[test]
fn job210_phone_pairing_copy_is_a_2500ms_receipt_for_each_link() {
    use locust_core::phone_anywhere::PairingCode;
    for desk in [false, true] {
        let url = format!("https://example.invalid/fixture#{desk}");
        let mut s = State::default();
        let mut link = disabled_anywhere();
        link.enabled = true;
        link.code = Some(PairingCode { url: url.clone(), until: "2099-01-01T00:00:00.000Z".into(), desk });
        s.phone_anywhere = Some(link);
        // No phone host, no network; only the real drawn Settings controls.
        s.phone_anywhere_link.started = true;
        let mut rt = render(s);
        rt.poll = Some(poll_window);
        let memory = rune::clipboard::memory();
        rt.use_clipboard(&memory);
        assert!(rt.accessibility_action("phone-copy", rune::accesskit::Action::Click, None));
        for _ in 0..4 { rt.frame(0.0); }
        assert_eq!(memory.text().as_ref().map(|t| t.as_str()), Some(url.as_str()));
        assert_eq!(element(&rt, "phone-copy").label.as_deref(), Some("Copied"));
        let wake = rt.wake_deadline().expect("the actual copy schedules a wake at 2.5s");
        assert!((wake - 2.5).abs() < 0.01, "copy deadline is 2500ms, was {wake}");
        rt.frame(2.499);
        assert_eq!(element(&rt, "phone-copy").label.as_deref(), Some("Copied"));
        rt.frame(0.002);
        assert_eq!(element(&rt, "phone-copy").label.as_deref(), Some("Copy the link"));
        assert!(rt.wake_deadline().is_none(), "one receipt, no more data wake");

        memory.fail_writes(Some("refused"));
        assert!(rt.accessibility_action("phone-copy", rune::accesskit::Action::Click, None));
        for _ in 0..4 { rt.frame(0.0); }
        assert_eq!(element(&rt, "phone-copy").label.as_deref(), Some("Copy the link"), "old identical content is not a successful write");
        assert!(rt.wake_deadline().is_none());
    }
}
