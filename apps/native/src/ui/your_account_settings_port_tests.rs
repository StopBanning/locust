use super::*;
use crate::settings_pages::SettingsPageId;
use locust_core::your_account::SignedInAccount;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn css_value<'a>(source: &'a str, selector: &str, property: &str) -> &'a str {
    let block = source.split_once(selector).unwrap().1.split_once('}').unwrap().0;
    block.split(';').find_map(|decl| {
        let (key, value) = decl.trim().split_once(':')?;
        (key == property).then_some(value.trim())
    }).unwrap()
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} was not drawn in Settings"))
}

fn render(mut s: State) -> Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::App);
    let mut rt = Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1200.0, 4200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn with_key() -> State {
    let mut s = State::default();
    s.settings_panel.account.status.signed_in = Some(SignedInAccount { login: "octo".into() });
    s.settings_panel.account.status.has_key = true;
    s
}

// Code-only: no Electron case covers a retained key after the switch is off (YourAccountSettings.tsx:93–103).
#[test]
fn the_retained_copy_is_said_beside_the_off_switch_without_pressing_more() {
    let rt = render(with_key());
    let note = element(&rt, "account-sync-note");
    assert_eq!(note.text.as_deref(), Some("Off. Your copy stays as it was; turning sync on again needs no new code."));
    let switch = element(&rt, "account-switch");
    assert_eq!(switch.label.as_deref(), Some("Keep a copy on Locust’s relay"));
    let line = element(&rt, "account-sync-line");
    assert_eq!(line.rect[1] + line.rect[3] / 2.0, switch.rect[1] + switch.rect[3] / 2.0);
    assert!(note.rect[0] < switch.rect[0]);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("more-account-sync")));
}

// Code-only CSS measurement: shell.css .lc-settings__section box and .lc-settings__pane .lc-settings__note.
// YourAccountSettings.tsx:170 uses green on reported success and amber on failure or an unconfirmed result.
#[test]
fn the_account_box_and_its_saved_copy_note_take_their_size_and_tone_from_css() {
    let mut s = with_key();
    s.settings_panel.account.status.message = Some("Copy saved.".into());
    s.settings_panel.account.status.good = Some(true);
    let mut rt = render(s);
    let box_el = element(&rt, "your-account-settings-box");
    let root = element(&rt, "your-account-section");
    let saved = element(&rt, "account-message");
    let box_selector = ".lc-settings__pane .lc-settings__section--line {\n  max-width: 680px;";
    let radius: f32 = css_value(CSS, box_selector, "border-radius").trim_end_matches("px").parse().unwrap();
    let note_selector = ".lc-settings__pane .lc-settings__note {\n  max-width: 58ch;";
    let size: f32 = css_value(CSS, note_selector, "font-size").trim_end_matches("px").parse().unwrap();
    let leading: f32 = css_value(CSS, note_selector, "line-height").parse().unwrap();
    let green_rule = css_value(CSS, ".lc-tone-green.lc-tone-green {", "color");
    let green_token = green_rule.strip_prefix("var(").unwrap().strip_suffix(')').unwrap();
    let green = rune::color::hex(css_value(TOKENS, ":root {", green_token)).unwrap();
    assert_eq!(box_el.radius, radius);
    let padding: f32 = CSS.split_once("--lc-settings-box-pad:").unwrap().1.split_once(';').unwrap().0
        .trim().trim_end_matches("px").parse().unwrap();
    assert_eq!(root.rect[0] - box_el.rect[0], padding, "shell.css --lc-settings-box-pad on .lc-settings__pane");
    assert!((saved.rect[3] - size * leading).abs() < 1.0, "{:?}", saved.rect);
    assert_eq!(saved.text_color, Some(green));

    rt.update(|s, _| s.settings_panel.account.status.good = Some(false));
    rt.frame(1.0);
    let amber_rule = css_value(CSS, ".lc-tone-amber.lc-tone-amber {", "color");
    let amber_token = amber_rule.strip_prefix("var(").unwrap().strip_suffix(')').unwrap();
    let amber = rune::color::hex(css_value(TOKENS, ":root {", amber_token)).unwrap();
    assert_eq!(element(&rt, "account-message").text_color, Some(amber));
}

// Code-only: YourAccountSettings.tsx:49,67–76,170. The fixture deliberately has no account host.
#[test]
fn account_read_and_sync_failures_show_their_different_messages_without_changing_the_copy() {
    let mut s = with_key();
    // What a refused read leaves; phone_section.rs `job217_account_unknown_read_…` drives a real one through the worker.
    s.settings_panel.account.failure = Some(READ_FAILED.to_owned());
    let mut rt = render(s);
    assert_eq!(element(&rt, "account-message").text.as_deref(), Some("Your account could not be read. Nothing changed."));
    let (x, y) = rt.find("account-switch").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
    assert_eq!(element(&rt, "account-message").text.as_deref(), Some("That did not finish. Nothing changed."));
    assert!(rt.state.settings_panel.account.status.has_key);
    assert_eq!(rt.state.settings_panel.account.status.sync, AccountSyncState::Off);
}
