use super::*;
use locust_core::your_account::{AccountAsk, ElsewhereCopies, SignedInAccount};
use rune::{ElementInfo, Env, KeyEvent, Runtime};

const DELETE: &str = "account-delete-copy";
const BRING: &str = "account-bring-button";
const APPROVE: &str = "account-approve-room";

fn draw(other_copy: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    let acct = &mut s.settings_panel.account;
    acct.status.signed_in = Some(SignedInAccount { login: "fixture".into() });
    acct.status.has_key = !other_copy;
    acct.status.asks = vec![AccountAsk { room: "room".into(), name: "Other computer".into(), match_code: "MATCH".into() }];
    if other_copy {
        acct.status.elsewhere = Some(ElsewhereCopies { computers: 1, at: "2026-10-31T18:00:00Z".into() });
        acct.recovery_input.replace_text("fixture-only");
    }
    let mut rt = Runtime::new(s, |s, _| {
        super::super::section_at(s, &Palette::new(true), 1_793_469_600_000)
    }, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key)).expect(key)
}

fn label(rt: &Runtime<State>, key: &str, expected: &str) {
    assert_eq!(element(rt, key).label.as_deref(), Some(expected));
}

fn press_at(rt: &mut Runtime<State>, key: &str, at: u64) {
    rt.state.settings_panel.account.arms.milliseconds = at;
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn failure(rt: &Runtime<State>, expected: Option<&str>) {
    assert_eq!(rt.state.settings_panel.account.failure.as_deref(), expected);
}

#[test]
fn a_quick_second_press_cannot_delete_the_copy_but_400ms_is_a_new_decision() {
    // ArmedButton.tsx:17,51–52,61–72; YourAccountSettings.tsx:150–151.
    let mut rt = draw(false);
    press_at(&mut rt, DELETE, 0);
    label(&rt, DELETE, "Delete it");
    failure(&rt, None);
    press_at(&mut rt, DELETE, 399);
    label(&rt, DELETE, "Delete it");
    failure(&rt, None);
    press_at(&mut rt, DELETE, 400);
    label(&rt, DELETE, "Delete my copy on Locust’s relay");
    failure(&rt, Some(CHANGE_FAILED)); // The confirmed press reached the unavailable account host.
}

#[test]
fn clicking_the_recovery_field_disarms_bring_it_here() {
    // ArmedButton.tsx:54,61–69; YourAccountSettings.tsx:120,122–127.
    let mut rt = draw(true);
    press_at(&mut rt, BRING, 0);
    label(&rt, BRING, "Restart and bring it");
    press_at(&mut rt, "account-code-input", 500);
    label(&rt, BRING, "Bring your Locust here");
    press_at(&mut rt, BRING, 600);
    failure(&rt, None);
    press_at(&mut rt, BRING, 1000);
    failure(&rt, Some(CHANGE_FAILED));
}

#[test]
fn escape_disarms_approve_and_it_still_takes_two_new_presses() {
    // ArmedButton.tsx:55–59,61–69; YourAccountSettings.tsx:162–163.
    let mut rt = draw(false);
    press_at(&mut rt, APPROVE, 0);
    label(&rt, APPROVE, "Approve it");
    rt.key(KeyEvent { key: Key::Escape, mods: Default::default() });
    rt.frame(0.016);
    label(&rt, APPROVE, "Approve Other computer");
    press_at(&mut rt, APPROVE, 500);
    failure(&rt, None);
    press_at(&mut rt, APPROVE, 900);
    failure(&rt, Some(CHANGE_FAILED));
}

#[test]
fn a_old_approve_press_cannot_confirm_after_the_match_code_changes() {
    let mut rt = draw(false);
    press_at(&mut rt, APPROVE, 0);
    rt.state.settings_panel.account.status.asks[0].match_code = "NEW".into();
    // Do not give the old control a redraw first.
    press_at(&mut rt, APPROVE, 500);
    failure(&rt, None);
    label(&rt, APPROVE, "Approve Other computer");
}

#[test]
fn leaving_settings_discards_the_pending_confirmation_when_the_account_is_remounted() {
    let mut rt = draw(false);
    press_at(&mut rt, DELETE, 0);
    rt.update(|s, _| {
        crate::pages::show(s, crate::pages::Page::Conversation);
        super::super::read(s);
        crate::pages::show(s, crate::pages::Page::Settings);
    });
    rt.frame(0.016);
    label(&rt, DELETE, "Delete my copy on Locust’s relay");
    press_at(&mut rt, DELETE, 600);
    failure(&rt, None);
}

#[test]
fn a_recovery_input_that_becomes_too_short_disarms_the_button() {
    let mut rt = draw(true);
    press_at(&mut rt, BRING, 0);
    rt.update(|s, _| {
        s.settings_panel.account.recovery_input.replace_text("too short");
        drop_disabled_bring(s);
    });
    rt.frame(0.016);
    label(&rt, BRING, "Bring your Locust here");
    rt.update(|s, _| {
        s.settings_panel.account.recovery_input.replace_text("another-fixture");
    });
    rt.frame(0.016);
    press_at(&mut rt, BRING, 500);
    label(&rt, BRING, "Restart and bring it");
    failure(&rt, None);
}

#[test]
fn clicking_out_and_back_before_a_frame_does_not_confirm_bring_it_here() {
    // ArmedButton.tsx:54,67–69: the second press after blur is a new question.
    let mut rt = draw(true);
    press_at(&mut rt, BRING, 0);
    let (ix, iy) = rt.find("account-code-input").unwrap();
    rt.pointer_down(ix, iy);
    rt.pointer_up(ix, iy);
    press_at(&mut rt, BRING, 600);
    label(&rt, BRING, "Restart and bring it");
    failure(&rt, None);
    press_at(&mut rt, BRING, 1000);
    failure(&rt, Some(CHANGE_FAILED));
}

/// ArmedButton.tsx:40–69 keeps its first press in the button's own state, which React drops when the button
/// unmounts: Settings closing (App.tsx:9761) or General giving way to another page. The window's own paths, not a
/// click elsewhere, so no blur reaches the button first.
#[test]
fn closing_settings_forgets_an_armed_delete() {
    let mut rt = draw(false);
    press_at(&mut rt, DELETE, 0);
    label(&rt, DELETE, "Delete it");
    rt.update(|s, tx| {
        crate::settings_panel::sync_code_font(s, tx); // Settings shown: marks it for the unmount.
        crate::pages::show(s, crate::pages::Page::Conversation);
        crate::settings_panel::sync_code_font(s, tx);
    });
    assert!(rt.state.settings_panel.account.arms.at.is_empty(), "the armed press went with the page");
}

#[test]
fn leaving_general_for_another_settings_page_forgets_an_armed_delete() {
    let mut rt = draw(false);
    rt.update(|s, tx| crate::settings_panel::land(s, tx));
    press_at(&mut rt, DELETE, 0);
    label(&rt, DELETE, "Delete it");
    rt.update(|s, tx| {
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
        crate::settings_panel::land(s, tx);
    });
    assert!(rt.state.settings_panel.account.arms.at.is_empty(), "the armed press went with General");
}

/// ArmedButton.tsx:40-69 lives inside General: once Settings has closed the button is gone, so a press from the last
/// frame drawn before that (a press that lands before the next frame) neither arms it nor confirms it.
#[test]
fn a_press_from_a_frame_drawn_before_settings_closed_neither_arms_nor_confirms() {
    // The same press with Settings still shown arms the button: the press reaches it.
    let mut shown = draw(false);
    let (x, y) = shown.find(DELETE).expect(DELETE);
    shown.pointer_down(x, y);
    shown.pointer_up(x, y);
    shown.frame(0.016);
    assert!(!shown.state.settings_panel.account.arms.at.is_empty(), "the press arms Delete while General is shown");

    let mut rt = draw(false);
    crate::pages::show(&mut rt.state, crate::pages::Page::Conversation);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.settings_panel.account.arms.at.is_empty(), "nothing armed on a page no longer shown");
    failure(&rt, None);
}
