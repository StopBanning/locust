//! ChatAppRow.tsx:11-45: while the App section is mounted, each row reads again when its app reports a change
//! (`onChanged`), asks once per mount for a pairing link when a bot with no chat has none (`asked`), and asks for a
//! fresh one when its code or link runs out. No network, credential or wall clock: the host and the time are given.
use super::*;
use super::chat_app_row_port_tests::window;
use std::cell::Cell;

thread_local! {
    static PAIRS: Cell<u32> = const { Cell::new(0) };
    static READS: std::cell::RefCell<std::sync::Arc<std::sync::atomic::AtomicU32>> = std::cell::RefCell::new(Default::default());
}

fn bot(until: Option<&str>, chat: bool) -> ChatAppSettings {
    ChatAppSettings {
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "example-bot".into(), name: "Example bot".into(), team: None, invite: None, open: None,
        }),
        chat: chat.then(|| locust_core::chat_apps::ChatAppChat {
            name: "A member".into(), username: None, paired_at: "2026-11-29T00:00:00Z".into(),
        }),
        code: until.map(|u| locust_core::chat_apps::ChatAppCode { code: "123456".into(), until: u.into() }),
        connected: true,
        ..Default::default()
    }
}

fn counting(s: &mut State) {
    PAIRS.with(|p| p.set(0));
    let reads=std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    READS.with(|r|*r.borrow_mut()=reads.clone());
    s.chat_apps.change_for_test = Some(|change, _| {
        if matches!(change, Change::Pair) { PAIRS.with(|p| p.set(p.get() + 1)); }
        None
    });
    s.chat_apps.read_for_test = Some(std::sync::Arc::new(move |_| { reads.fetch_add(1,std::sync::atomic::Ordering::SeqCst); Some(ChatAppSettings::default()) }));
}

const NOW: i64 = 1_796_083_200_000; // 2026-12-01T00:00:00Z
const LATER: &str = "2026-12-01T00:05:00Z";
const GONE: &str = "2026-11-30T23:59:00Z";

// case: ChatAppRow.tsx:16-18 a change the app reports is read again by the open section
#[test]
fn a_change_the_host_reports_is_read_again() {
    let mut s = State::default();
    counting(&mut s);
    assert_eq!(follow(&mut s, 0, NOW), (false, None), "nothing reported, nothing read");
    assert_eq!(READS.with(|r|r.borrow().load(std::sync::atomic::Ordering::SeqCst)), 0);
    let (changed, _) = follow(&mut s, 1, NOW);
    assert!(changed);
    finish_read_test(&mut s);
    assert_eq!(READS.with(|r|r.borrow().load(std::sync::atomic::Ordering::SeqCst)), 3, "each of the three apps read again");
    follow(&mut s, 1, NOW);
    assert_eq!(READS.with(|r|r.borrow().load(std::sync::atomic::Ordering::SeqCst)), 3, "the same count is not read twice");
}

// case: ChatAppRow.tsx:33-37 a bot with no chat and no pairing asks for one link, once per mount
#[test]
fn an_unpaired_bot_with_no_pairing_asks_for_one_link_per_mount() {
    let mut s = State::default();
    counting(&mut s);
    s.chat_apps.telegram = bot(None, false);
    assert!(follow(&mut s, 0, NOW).0);
    follow(&mut s, 0, NOW);
    assert_eq!(PAIRS.with(Cell::get), 1, "asked once, however often it is polled");
    s.chat_apps.clear_copied(); // what leaving the section does (settings_chat_apps_lifecycle.rs forget_forms)
    follow(&mut s, 0, NOW);
    assert_eq!(PAIRS.with(Cell::get), 2, "a new mount asks again");
}

// case: ChatAppRow.tsx:38-41 a pairing that runs out is replaced, and one still running is waited for
#[test]
fn a_running_pairing_is_waited_for_and_an_ended_one_replaced() {
    let mut s = State::default();
    counting(&mut s);
    s.chat_apps.telegram = bot(Some(LATER), false);
    let (changed, wait) = follow(&mut s, 0, NOW);
    assert!(!changed);
    assert_eq!(wait, Some(std::time::Duration::from_secs(300)), "woken when it runs out");
    assert_eq!(PAIRS.with(Cell::get), 0);
    s.chat_apps.telegram = bot(Some(GONE), false);
    assert!(follow(&mut s, 0, NOW).0);
    assert_eq!(PAIRS.with(Cell::get), 1);
}

#[test]
fn a_code_that_cannot_be_renewed_is_asked_for_every_half_minute_not_every_poll() {
    let mut s = State::default();
    counting(&mut s);
    s.chat_apps.discord = bot(Some(GONE), false);
    follow(&mut s, 0, NOW);
    let (changed, wait) = follow(&mut s, 0, NOW + 1_000);
    assert_eq!((changed, wait), (false, Some(std::time::Duration::from_secs(29))));
    assert_eq!(PAIRS.with(Cell::get), 1);
    follow(&mut s, 0, NOW + 31_000);
    assert_eq!(PAIRS.with(Cell::get), 2);
}

// case: ChatAppRow.tsx:32-33 a paired app, or one with no bot, asks for nothing
#[test]
fn a_paired_app_or_one_with_no_bot_asks_for_nothing() {
    let mut s = State::default();
    counting(&mut s);
    s.chat_apps.telegram = bot(Some(GONE), true);
    s.chat_apps.discord = ChatAppSettings::default();
    assert_eq!(follow(&mut s, 0, NOW), (false, None));
    assert_eq!(PAIRS.with(Cell::get), 0);
}

// case: Screens.tsx:3521-3542 the rows follow their apps only while the App section is mounted
#[test]
fn the_window_follows_the_apps_only_while_the_app_section_is_shown() {
    let mut rt = window(|s| {
        counting(s);
        // Opening the section reads every app again (settings_panel.rs land): the host answers with the bot.
        s.chat_apps.read_for_test = Some(std::sync::Arc::new(|app| Some(if app == ChatAppId::Telegram { bot(None, false) } else { ChatAppSettings::default() })));
        s.chat_apps.telegram = bot(None, false);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Appearance);
        s.settings_panel.search.text.clear(); // the helper searches "Chat apps", which lands on the App section
    });
    rt.update(|s, tx| { crate::settings_panel::land(s, tx); crate::poll(s, 0.0, tx); });
    assert_eq!(PAIRS.with(Cell::get), 0, "another section is up: nothing asked");
    rt.update(|s, tx| {
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
        crate::settings_panel::land(s, tx);
        crate::poll(s, 0.0, tx);
    });
    finish_read_test(&mut rt.state);
    rt.update(|s,tx|{let _=crate::poll(s,0.0,tx);});
    assert_eq!(PAIRS.with(Cell::get), 1, "the window's own poll asked for the link");
}

// case: ChatAppRow.tsx:107-115 the "Copied" label goes back by itself once its 2,500 ms are up
#[test]
fn an_ended_copied_label_is_dropped_by_the_windows_poll_and_a_running_one_kept() {
    let mut rt = window(|s| {
        let past = std::time::Instant::now().checked_sub(std::time::Duration::from_millis(1)).unwrap();
        s.chat_apps.copied.insert(ChatAppId::Telegram, past);
        s.chat_apps.copied.insert(ChatAppId::Discord, std::time::Instant::now() + std::time::Duration::from_secs(60));
    });
    let mut changed = false;
    rt.update(|s, tx| { changed = crate::poll(s, 0.0, tx); });
    assert!(changed, "the window draws again when a label ends");
    assert!(!rt.state.chat_apps.copied.contains_key(&ChatAppId::Telegram));
    assert!(rt.state.chat_apps.copied.contains_key(&ChatAppId::Discord), "a label still running stays");
}
