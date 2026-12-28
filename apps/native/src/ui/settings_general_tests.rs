//! Live hour 1, faults 22 and 23: General is grouped and has no gap before "Your account", and the header says what is
//! running, as Electron's (`ScreenHeader title="Settings" meta="Locust 0.882.0 · local only"`).
use super::*;

fn drawn(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1200.0, 5000.0), rune::Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn general() -> State {
    let mut s = State::default();
    door_scene(&mut s);
    s.home.current_version = "0.882.0".into();
    s
}

fn texts(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

#[test]
fn the_header_says_settings_and_what_is_running() {
    // Electron's words, for an installed build and for a development one.
    assert_eq!(settings_meta("0.882.0", false), "Locust 0.882.0 · local only");
    assert_eq!(settings_meta("0.882.0", true), "Locust 0.882.0 · development build · local only");
    let said = texts(&drawn(general()));
    assert!(said.iter().any(|t| t == "Settings"), "{said:?}");
    // A made-up scene draws an installed build, as Electron's reference capture does.
    let meta = settings_meta("0.882.0", false);
    assert!(said.iter().any(|t| *t == meta), "{meta:?} in {said:?}");
    let mut real = general();
    real.demo = false;
    let said = texts(&drawn(real));
    let meta = settings_meta("0.882.0", cfg!(debug_assertions));
    assert!(said.iter().any(|t| *t == meta), "a real window says what it is: {meta:?} in {said:?}");
}

#[test]
fn the_header_names_the_version_this_build_is_when_home_has_not_been_told_one() {
    let mut s = general();
    s.home.current_version.clear();
    let said = texts(&drawn(s));
    let meta = settings_meta(env!("CARGO_PKG_VERSION"), false);
    assert!(said.iter().any(|t| *t == meta), "{meta:?} in {said:?}");
}

#[test]
fn the_lines_to_add_locust_by_hand_stay_shut_until_pressed() {
    let mut rt = drawn(general());
    let said = texts(&rt).join("\n");
    assert!(said.contains(BY_HAND), "{said}");
    assert!(!said.contains("claude mcp add"), "the commands are not drawn while it is shut: {said}");
    let (x, y) = rt.find(BY_HAND_KEY).expect("the fold's line");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let opened = texts(&rt).join("\n");
    assert!(opened.contains("claude mcp add"), "{opened}");
}

#[test]
fn nothing_but_the_sections_own_spacing_stands_between_a_section_and_the_one_after() {
    // The gap before "Your account" was a whole screen of commands standing open above it.
    let rt = drawn(general());
    let all = rt.elements();
    let heading = all.iter().find(|e| e.text.as_deref() == Some("Your account")).expect("Your account");
    let above = all
        .iter()
        .filter(|e| !e.exiting && e.rect[3] > 0.0 && e.rect[0] > 200.0 && e.rect[1] + e.rect[3] <= heading.rect[1] + 0.5)
        .map(|e| e.rect[1] + e.rect[3])
        .fold(0.0f32, f32::max);
    assert!(heading.rect[1] - above < 40.0, "{}px of nothing before Your account", heading.rect[1] - above);
    let door = all.iter().find(|e| e.key.as_deref() == Some("door-card")).expect("the door's lines are one card");
    assert!(door.rect[1] + door.rect[3] < heading.rect[1], "the card ends above Your account: {:?} {:?}", door.rect, heading.rect);
    assert!(door.rect[3] < 400.0, "the card is the three switches and one line, not the commands: {:?}", door.rect);
}

#[test]
fn updates_mounts_the_box_and_wraps_the_controls_inside_it() {
    use locust_core::updates::AppUpdatePhase;
    use rune::{Env, Runtime};
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    assert!(css.contains("max-width: 680px;\n  margin: 0 0 20px;\n  padding: 14px var(--lc-settings-box-pad);"));
    assert!(css.contains("--lc-settings-box-pad: 16px;"));
    assert!(css.contains("gap: var(--lc-space-3);\n}\n\n.lc-retention__plan"));
    assert!(tokens.contains("--lc-space-3: 6px;"));
    for width in [1200.0, 470.0] {
        let mut s = general();
        s.settings_panel.update.phase = AppUpdatePhase::Ready;
        s.settings_panel.update.available_version = Some("1.2.3".into());
        let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (width, 7000.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let nodes = rt.elements();
        let by_key = |key: &str| nodes.iter().find(|n| n.key.as_deref() == Some(key)).unwrap();
        let card = by_key("settings-updates-box");
        let title = by_key("settings-update-heading");
        let row = by_key("settings-update-control-row");
        let check = by_key("settings-update-check");
        let install = by_key("settings-update-install");
        let beta = by_key("settings-update-beta-row");
        let receipt = by_key("settings-update-receipt");
        let l = crate::look::controls::Look::new(true);
        assert_eq!(card.fill, l.c("text-primary").alpha(0.035));
        assert_eq!(card.radius, 12.0);
        assert!((title.rect[0] - card.rect[0] - 16.0).abs() < 0.25);
        assert!((title.rect[1] - card.rect[1] - 14.0).abs() < 0.25);
        assert!(row.rect[1] < beta.rect[1] && beta.rect[1] < receipt.rect[1]);
        assert!((beta.rect[3] - 44.0).abs() < 0.25);
        assert!((check.rect[3] - 30.0).abs() < 0.25);
        assert!(check.focusable && install.focusable);
        if width == 1200.0 {
            assert!((card.rect[2] - 680.0).abs() < 0.25);
            // The words stop at 58ch, so words, 93, 131 and two gaps of 6 are wider than the card's 648: the second
            // button wraps to a line of its own, as a wrapping row does in the browser.
            let words = by_key("settings-update-line");
            assert!(words.rect[2] + 6.0 + check.rect[2] + 6.0 + install.rect[2] > 648.0);
            assert!((check.rect[0] - words.rect[0] - words.rect[2] - 6.0).abs() < 0.25);
            assert!((install.rect[0] - words.rect[0]).abs() < 0.25);
            assert!((install.rect[1] - words.rect[1] - words.rect[3] - 6.0).abs() < 0.25);
        } else {
            assert!(install.rect[1] >= check.rect[1] + check.rect[3]);
            for control in [check, install] {
                assert!(control.rect[0] + control.rect[2] <= card.rect[0] + card.rect[2] - 15.75);
            }
        }
    }
}

#[test]
fn updates_disclosure_stays_muted_and_the_version_link_changes_ink_on_hover() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let early = css.find(".lc-settings__more > summary:hover { color: var(--lc-text-secondary); }").unwrap();
    let later = css.rfind(".lc-settings__pane .lc-settings__more > summary {").unwrap();
    assert!(early < later && css[later..].split_once('}').unwrap().0.contains("color: var(--lc-text-muted);"));
    let mut rt = drawn(general());
    let l = crate::look::controls::Look::new(true);
    let node = |rt: &rune::Runtime<State>, key: &str| rt.elements().into_iter()
        .find(|node| node.key.as_deref() == Some(key)).unwrap();
    let hover = |rt: &mut rune::Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        for _ in 0..6 { rt.frame(0.05); }
    };
    hover(&mut rt, "how-it-works-updates");
    assert_eq!(node(&rt, "settings-updates-more-label").text_color, Some(l.c("text-muted")));

    assert!(css.contains("color: var(--lc-text-primary);\n  text-decoration: underline;\n  text-underline-offset: 2px;"));
    let draws_ink = |rt: &rune::Runtime<State>, color: rune::Color| {
        let [x, y, w, h] = node(rt, "settings-update-whats-new-ink").rect;
        rt.instances.iter().any(|glyph| {
            let [gx, gy, gw, gh] = glyph.rect;
            let (cx, cy) = (gx + gw / 2.0, gy + gh / 2.0);
            glyph.params[1] == rune::render::KIND_GLYPH
                && (x..x + w).contains(&cx) && (y..y + h).contains(&cy)
                && [color.premul(1.0), color.premul_srgb(1.0)].into_iter().any(|rgba| {
                    glyph.fill.into_iter().zip(rgba).all(|(a, b)| (a - b).abs() < 0.001)
                })
        })
    };
    let underline = "settings-update-whats-new-underline";
    assert!(draws_ink(&rt, l.c("text-secondary")));
    assert_eq!(node(&rt, underline).opacity, 0.0);
    hover(&mut rt, "settings-update-whats-new");
    assert!(draws_ink(&rt, l.c("text-primary")));
    assert_eq!(node(&rt, underline).opacity, 1.0);
}

#[test]
fn whats_new_opens_from_a_search_too() {
    let mut s = general();
    s.settings_panel.page = Some(SettingsPageId::App);
    s.settings_panel.search.replace_text("updates");
    let mut rt = drawn(s);
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::App));
    let (x, y) = rt.find("settings-update-whats-new").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::WhatsNew));
}

#[test]
fn general_leaves_electrons_section_margin_between_the_standalone_settings() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let selector = ".lc-settings__pane .lc-settings__section,\n.lc-settings__pane .lc-settings__section--line {";
    let rule = css.rsplit_once(selector).unwrap().1.split_once('}').unwrap().0;
    let margin: f32 = rule.split_once("margin: 0 0 ").unwrap().1
        .split_once("px;").unwrap().0.parse().unwrap();
    let rt = drawn(general());
    let nodes = rt.elements();
    let keys = ["Startup", "Updates", "Report a problem", "Help"].map(section_key);
    // The contact boxes have the same external margin, rather than a
    // child margin plus the stack gap (28) or merely the stack gap (8).
    let contact_keys = [DOOR_HEADING, crate::your_account_section::HEADING, crate::phone_section::HEADING, "Chat apps"].map(section_key);
    for pair in contact_keys.windows(2) {
        let r = |key: &str| nodes.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect;
        let (a, b) = (r(&pair[0]), r(&pair[1]));
        assert!((b[1] - a[1] - a[3] - margin).abs() < 0.25, "{pair:?}: wrong section gap");
    }
    let rects = keys.map(|key| nodes.iter().find(|e| e.key.as_deref() == Some(key.as_str())).unwrap().rect);
    for pair in rects.windows(2) {
        let gap = pair[1][1] - pair[0][1] - pair[0][3];
        assert!((gap - margin).abs() < 0.25, "expected {margin}px, drew {gap}px");
    }
    // Screens.tsx:3479–3488: the remote row is inside the same box, not a
    // separate section. The old fixture had no remote state and bypassed this
    // actual box entirely. Measure the outside gap from the painted box.
    let mut with_remote = general();
    with_remote.remote_mcp=Some(locust_core::remote_mcp::RemoteMcpState {
        enabled:false,address:None,apps:vec![],pending_removals: vec![], asking: vec![],message:None,
    });
    let rt=drawn(with_remote);
    let nodes=rt.elements();
    let r=|key:&str|nodes.iter().find(|e|!e.exiting && e.key.as_deref()==Some(key)).expect(key).rect;
    let door=r("remote-mcp-door-box");
    let remote=r("remote-mcp");
    let next=r(&section_key(crate::your_account_section::HEADING));
    assert!((door[1]+door[3]-(remote[1]+remote[3])-14.0).abs()<0.5,
        "the remote row is inside the shared box's 14px bottom pad");
    assert!((next[1]-door[1]-door[3]-margin).abs()<0.5,
        "the actual drawn shared box leaves only the 20px section margin: door {door:?}, next {next:?}");

}

#[test]
fn configured_general_controls_stay_inside_their_sections_at_minimum_width() {
    use locust_core::your_account::AccountSyncState;

    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - 268.0;
    for (sync, phone_on, scout_on) in [
        (AccountSyncState::Off, false, false),
        (AccountSyncState::On, true, true),
    ] {
        let mut s = State::default();
        crate::settings_reference_scenes::general(&mut s);
        s.settings_panel.account.status.sync = sync;
        s.settings_panel.account.status.syncing = phone_on;
        let phone = s.settings_panel.phone.as_mut().unwrap();
        phone.enabled = phone_on;
        phone.url = phone_on.then(|| "http://example.invalid:47740/#example".into());
        s.scout.state.as_mut().unwrap().settings.on = scout_on;

        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = rune::Runtime::with_text(s, |s, _| view(s, &Palette::new(true)),
            (width, 3400.0), rune::Env::new(true, 1.0), fonts);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let nodes = rt.elements();
        let get = |key: &str| nodes.iter().find(|n| n.key.as_deref() == Some(key)).unwrap();
        for (section, key) in [
            ("settings-section-your-account", "account-switch"),
            ("settings-section-your-phone", "phone-switch"),
            ("settings-section-scout-keeps-watch", "scout-setting-switch"),
        ] {
            let section = get(section);
            let control = get(key);
            assert!(control.rect[0] >= section.rect[0] + 15.75, "{key}");
            assert!(control.rect[0] + control.rect[2] <= section.rect[0] + section.rect[2] - 15.75, "{key}");
        }
        if phone_on {
            assert!(!get("account-sync-now").focusable);
        }
    }
}

#[test]
fn minimum_width_general_contains_account_phone_and_scout_receipts() {
    use locust_core::phone_anywhere::{PairedDeviceView, PairingCode};

    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - 268.0;
    let refusal = "The request could not finish. ".repeat(14);
    // Screens.tsx:3493–3518,3557–3560; PhoneSettings.tsx:137–181;
    // YourAccountSettings.tsx:84–90,164–169; ScoutSetting.tsx:227–242.
    for (which, section, names) in [
        ("signed out", "your-account-settings-box", &["account-heading"][..]),
        ("sign-in failed", "phone-settings-box", &["phone-anywhere-status"][..]),
        ("not paired", "phone-settings-box", &["phone-pair"][..]),
        ("pairing code", "phone-settings-box", &["phone-code", "phone-copy"][..]),
        ("one paired device", "phone-settings-box", &["phone-device-fixture", "phone-remove-fixture"][..]),
        ("sync failed", "your-account-settings-box", &["account-message"][..]),
        ("Scout off", "scout-setting", &["scout-setting-switch"][..]),
        ("Scout refusal", "scout-setting", &["scout-model-said"][..]),
    ] {
        let mut s = State::default();
        crate::settings_reference_scenes::general(&mut s);
        let phone = s.phone_anywhere.as_mut().unwrap();
        phone.enabled = true;
        phone.connected = true;
        match which {
            "signed out" => s.settings_panel.account.status.signed_in = None,
            "sign-in failed" => phone.message = Some(refusal.clone()),
            "pairing code" => phone.code = Some(PairingCode {
                url: "https://example.invalid/#pairing-fixture".into(), until: "2099-01-01T00:00:00Z".into(), desk: false,
            }),
            "one paired device" => phone.devices.push(PairedDeviceView {
                id: "fixture".into(), name: "A phone for checking a long device name ".repeat(6),
                added: "2026-12-01T00:00:00Z".into(), seen: None, online: true, alerts: false, desk: None, github: false,
            }),
            "sync failed" => {
                s.settings_panel.account.status.message = Some(refusal.clone());
                s.settings_panel.account.status.good = Some(false);
            }
            "Scout off" => s.scout.state.as_mut().unwrap().settings.on = false,
            "Scout refusal" => s.scout.state.as_mut().unwrap().model_said = Some(refusal.clone()),
            _ => {}
        }
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = rune::Runtime::with_text(s, |s, _| view(s, &Palette::new(true)),
            (width, 4200.0), rune::Env::new(true, 1.0), fonts);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let nodes = rt.elements();
        let get = |key: &str| nodes.iter().find(|n| n.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{which}: {key} was not drawn"));
        let card = get(section).rect;
        for key in names {
            let e = get(key);
            assert!(e.rect[0] >= card[0] - 0.25 && e.rect[0] + e.rect[2] <= card[0] + card[2] + 0.25, "{which}: {e:?}");
            assert!(e.rect[1] >= card[1] - 0.25 && e.rect[1] + e.rect[3] <= card[1] + card[3] + 0.25, "{which}: {e:?}");
        }
        match which {
            "signed out" => assert!(nodes.iter().all(|e| e.key.as_deref() != Some("account-switch"))),
            "sign-in failed" | "sync failed" => assert_eq!(get(names[0]).text.as_deref(), Some(refusal.as_str())),
            "Scout refusal" => assert_eq!(get(names[0]).text.as_deref(), Some(format!("Last look: {refusal}").trim_end())),
            _ => {}
        }
    }
}

// Screens.tsx:3663–3677 and shell.css:3788–3817,18802–18843.
// Real Beta builds control in General, not a standalone approximation.
#[test]
fn job237_beta_builds_switch_has_electrons_on_and_off_track_and_knob() {
    use locust_core::updates::AppUpdatePhase;
    let _fonts=rune::text::with_families("Figtree","Geist Mono");
    for on in [false,true] {
        let mut s=general();
        s.settings_panel.update.phase=AppUpdatePhase::Ready;
        s.settings_panel.update.available_version=Some("1.2.3".into());
        s.settings_panel.update.every_build=on;
        let mut rt=Box::new(drawn(s));
        rt.settle_all();rt.frame(0.016);
        let all=rt.elements();
        let track=all.iter().find(|e|!e.exiting&&e.key.as_deref()==Some("settings-update-beta-builds")).expect("actual Beta builds switch");
        let path=format!("{}/",track.path);
        let child=|key:&str|all.iter().find(|e|!e.exiting&&e.path.starts_with(&path)&&e.key.as_deref()==Some(key)).expect(key);
        let knob=child("switch-knob");let ink=child("switch-knob-on-ink");
        assert_eq!(track.role,"switch");assert_eq!(track.label.as_deref(),Some("Beta builds"));
        assert!(track.visible[2]>0.0&&track.visible[3]>0.0&&knob.visible[2]>0.0&&knob.visible[3]>0.0);
        assert_eq!([track.rect[2],track.rect[3]],[32.0,18.0]);
        assert_eq!([knob.rect[2],knob.rect[3]],[14.0,14.0]);
        assert_eq!(knob.radius,7.0);
        assert!((knob.rect[0]-track.rect[0]-if on {16.0}else{2.0}).abs()<0.1);
        assert!((knob.rect[1]-track.rect[1]-2.0).abs()<0.1);
        let l=crate::look::controls::Look::new(true);
        assert_eq!(crate::look::controls::switch_track_is_on(&all,track,&l),on);
        assert_eq!(knob.fill,l.c("switch-knob"));
        assert_eq!(ink.fill,l.c("switch-knob-on"));
        assert!((ink.opacity-if on {1.0}else{0.0}).abs()<0.001);
    }
}
