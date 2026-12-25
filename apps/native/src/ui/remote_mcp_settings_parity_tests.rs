//! Draws General Settings, not an isolated copy of the RemoteMcpSettings component.
//! Electron shell.css at 3f8b2e0b2:12897–12927,25614–25622,25747–25771.
use super::*;
use crate::settings_pages::SettingsPageId;
use rune::{Cx, ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &'static str {
    CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn line_px(selector: &str, property: &str) -> f32 {
    rule(selector).lines()
        .find_map(|l| l.trim().strip_prefix(&format!("{property}: ")))
        .and_then(|l| l.split_once("px"))
        .unwrap().0.parse().unwrap()
}

fn settings(on: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::App);
    s.remote_mcp = Some(RemoteMcpState {
        enabled: on,
        address: on.then(|| "https://app.locust.lol/v1/room/abc/mcp".into()),
        apps: vec![],
        asking: vec![],
        message: None,
    });
    let mut rt = Runtime::new(s, |s, _: &mut Cx<State>| crate::settings_panel::view(s, &Palette::new(true)),
        (1200.0, 2600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0);
    rt
}

fn get<'a>(all: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

// Code-only: RemoteMcpSettings.tsx:57–66 decides these words, placement, and the absence of a disclosure.
#[test]
fn the_remote_mcp_lede_names_both_states_on_the_settings_row() {
    let cases = [
        (false, "Off. Turn on to use your team from Claude on the web, Claude Duet, or any app that takes a remote MCP server."),
        (true, concat!("On. Claude on the web, Claude Duet and other apps that take a remote MCP server can use your team ",
            "through Locust’s relay, by the same rules as an app on this computer. Each one connects only after you ",
            "allow it on a card here.")),
    ];
    for (on, words) in cases {
        let all = settings(on).elements();
        let lede = get(&all, "remote-mcp-lede");
        let switch = get(&all, "remote-mcp-switch");
        assert_eq!(lede.text.as_deref(), Some(words));
        assert_eq!(switch.label.as_deref(), Some("Use your team from anywhere"));
        assert!(!all.iter().any(|e| e.key.as_deref() == Some("more-remote-mcp")));
    }
}

// Code-only: the Settings override, not the base .lc-settingline--sub, owns these dimensions.
#[test]
fn remote_mcp_is_a_full_width_subrow_of_the_local_apps_box() {
    let all = settings(false).elements();
    let wrap = get(&all, "remote-mcp-door-box");
    let sub = get(&all, "remote-mcp");
    let rule_el = get(&all, "remote-mcp-rule");
    let row = get(&all, "remote-mcp-row");
    let title = get(&all, "remote-mcp-title");
    let off = get(&all, "remote-mcp-lede");
    let rect = |e: &ElementInfo| e.target;
    let settings_box = ".lc-settings__pane .lc-settings__section--line";
    let sub_style = ".lc-settings__pane .lc-settingline--sub";
    let after = line_px(sub_style, "padding");
    assert_eq!(wrap.radius, line_px(settings_box, "border-radius"));
    assert_eq!(wrap.fill, crate::look::tokens(true).color("text-primary").alpha(0.035));
    assert!(rule(".lc-settings__pane").contains("--lc-settings-box: color-mix(in srgb, var(--lc-text-primary) 3.5%, transparent)"));
    assert!(rule(sub_style).contains("top left / 100% 1px no-repeat"));
    assert!(sub.path.starts_with(&wrap.path));
    assert_eq!(rect(rule_el)[2], rect(row)[2], "rule runs the width of this row");
    assert_eq!(rect(rule_el)[3], 1.0);
    assert_eq!(rect(row)[1] - rect(rule_el)[1], after);
    assert_eq!(rect(title)[0], rect(rule_el)[0], "no additional left indent");
    assert_eq!(rect(off)[1] - (rect(title)[1] + rect(title)[3]),
        line_px(".lc-settings__pane .lc-settingline__text", "gap"));
}

// Code-only: CopyButton.tsx:40–49 and .lc-mcp-setup__copy decide icon, accessible name and hit box.
#[test]
fn remote_mcp_an_address_has_its_small_copy_control_at_the_top_right() {
    let all = settings(true).elements();
    let copy = get(&all, "remote-mcp-copy");
    let address = get(&all, "remote-mcp-address");
    let style = ".lc-mcp-setup__copy";
    assert_eq!(copy.label.as_deref(), Some("Copy the address"));
    assert_eq!(copy.fill, rune::Color::TRANSPARENT);
    assert_eq!(copy.target[2], line_px(style, "min-width"));
    assert_eq!(copy.target[3], line_px(style, "height"));
    assert_eq!(copy.target[1], address.target[1]);
    assert!(copy.target[0] > address.target[0]);
}

// case: RemoteMcpSettings.tsx:49–52,63–64,80–87 — both real settings controls stay disabled
// on the previous snapshot until the host's reply is delivered; disconnected reply retains it.
#[test]
fn a_remote_mcp_request_holds_the_switch_and_every_remove_until_the_reply() {
    // This window has no pairing of its own; another remote test's must not answer its polls.
    let _no_pairing = super::without_service();
    let mut rt = settings(true);
    let (send, receive) = std::sync::mpsc::channel();
    rt.update(|s, _| {
        s.remote_mcp.as_mut().unwrap().apps.push(RemoteMcpApp {
            id: "fixture".into(), name: "Fixture app".into(), host: "example.invalid".into(),
            added: "2026-11-28T00:00:00.000Z".into(), used: None,
        });
        s.phone_anywhere_link.remote_mcp_change = Some(receive);
    });
    rt.frame(0.0);
    let all = rt.elements();
    assert!(!get(&all, "remote-mcp-switch").focusable);
    assert!(!get(&all, "remote-mcp-remove-fixture").focusable);
    for key in ["remote-mcp-switch", "remote-mcp-remove-fixture"] {
        assert!(!rt.accessibility_action(key, rune::accesskit::Action::Click, None), "pending {key} cannot act");
    }
    assert!(!poll(&mut rt.state));
    drop(send);
    rt.update(|s, _| assert!(poll(s)));
    rt.frame(0.0);
    let all = rt.elements();
    assert!(get(&all, "remote-mcp-switch").focusable);
    assert!(get(&all, "remote-mcp-remove-fixture").focusable);
    assert_eq!(rt.state.remote_mcp.as_ref().unwrap().apps[0].id, "fixture");
}

// RemoteMcpSettings.tsx:47–63: an unreturned first answer is not Off.
// The mounted switch refuses a press without inventing a service snapshot.
#[test]
fn job216_remote_mcp_switch_waits_for_the_first_real_state() {
    let _no_pairing = super::without_service();
    let mut rt = Box::new(settings(false));
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.remote_mcp = None;
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let unknown = get(&rt.elements(), "remote-mcp-switch").clone();
    assert!(!unknown.focusable);
    let (x, y) = rt.find("remote-mcp-switch").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.remote_mcp.is_none(), "unknown did not become an empty known state");
    assert!(rt.state.phone_anywhere_link.remote_mcp_change.is_none());
    // Land the actual receipt shape through the same poll as a normal request.
    let (send, receive) = std::sync::mpsc::channel();
    rt.state.phone_anywhere_link.remote_mcp_change = Some(receive);
    send.send(RemoteMcpState {
        enabled: false, address: None, apps: vec![], asking: vec![], message: None,
    }).unwrap();
    rt.update(|s, _| assert!(poll(s)));
    rt.frame(0.0);
    assert!(get(&rt.elements(), "remote-mcp-switch").focusable);
}

#[test]
fn job231_d_remote_mcp_note_measures_unrounded_ch() {
    for dark in [true,false] {
        let mut rt=Runtime::with_text(State::default(), move |_,_| {
            col().w_full().child(settings_note(&crate::look::controls::Look::new(dark),"A note that is long enough to wrap. ".repeat(20)).key("actual-remote-note"))
        }, (1000.0,600.0), Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES));
        rt.frame(0.0);
        let all=rt.elements();
        let note=get(&all,"actual-remote-note");
        let sty=note.text_style.unwrap();
        let mut fonts=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
        // .lc-settings__note 58ch, shell.css:25730–36; Figtree zero glyph.
        let expected=58.0*fonts.layout_rich("0",&[],sty,1.0,None).full_width();
        assert!((note.target[2]-expected).abs()<0.6, "{} != {expected}", note.target[2]);
    }
}
