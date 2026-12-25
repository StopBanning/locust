//! The main window's own hide/reopen lifecycle, with an AppKit host in production.
//! Electron main/index.ts:11345–11407,11417–11429,11500–11515.

use super::*;
use crate::{State, StatusTone};
use rune::{Latest, Tx, Waker};
use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

type Pick = Box<dyn Fn(&str) + Send + Sync>;
type Host = MenuBar<Box<dyn TrayHost>>;
type Mount = Box<dyn Fn(Pick) -> Result<Host, String>>;
const BEAT: Duration = Duration::from_secs(5); // Electron main/index.ts:11398.

trait Window {
    fn hide(&self);
    fn visible(&self) -> bool;
    fn show(&self);
    fn focus(&self);
    fn quit(&self);
}

impl Window for rune::AppHandle<State> {
    fn hide(&self) { self.hide(); }
    fn visible(&self) -> bool { self.is_visible() }
    fn show(&self) { self.show(); }
    fn focus(&self) { self.focus(); }
    fn quit(&self) { self.quit(); }
}

struct Mounted {
    host: Host,
    picks: Receiver<String>,
    saw_hidden: bool,
    next_beat: f64,
}

/// A menu bar session belongs to this window, not the process. Only the AppKit/UI thread
/// touches the tray. Async reading and menu callbacks wake the window instead of borrowing it.
pub(crate) struct WindowTray {
    window: Box<dyn Window>,
    mount: Mount,
    mounted: Option<Mounted>,
    background_start: bool,
    dock_count: usize,
    set_badge: Box<dyn Fn(&str)>,
    waker: Option<Waker>,
    words: Latest<Words>,
    now_local: fn() -> chrono::DateTime<chrono::Local>,
}

struct Words {
    names: Vec<String>,
    live_runs: usize,
    next_due: Option<String>,
    away: Option<String>,
}

impl WindowTray {
    fn new(window: impl Window + 'static, mount: impl Fn(Pick) -> Result<Host, String> + 'static, background_start: bool) -> Self {
        Self {
            window: Box::new(window), mount: Box::new(mount), mounted: None,
            background_start, dock_count: 0, set_badge: Box::new(|_| {}), waker: None, words: Latest::default(), now_local: chrono::Local::now,
        }
    }

    fn hide(&mut self) -> Result<(), String> {
        if self.mounted.is_none() {
            let (send, picks) = mpsc::channel();
            let wake = self.waker.clone();
            let mut host = (self.mount)(Box::new(move |id| {
                if send.send(id.to_owned()).is_ok() && let Some(wake) = &wake { wake(); }
            }))?;
            // A failed or slow routine read must not leave a hidden window with no way back.
            let items = tray_menu("", None).into_iter().filter(|item| item.id != DUE).collect::<Vec<_>>();
            host.set_base_menu(items);
            self.mounted = Some(Mounted {
                host, picks, saw_hidden: !self.window.visible(), next_beat: f64::NEG_INFINITY,
            });
        }
        self.window.hide();
        if let Some(wake) = &self.waker { wake(); }
        Ok(())
    }

    fn badge(&mut self, count: usize) {
        if count != self.dock_count {
            self.dock_count = count;
            (self.set_badge)(&if count == 0 { String::new() } else { count.to_string() });
        }
    }

    fn leave(&mut self) {
        self.mounted = None;
        self.words.cancel();
    }
}

impl TrayDoor for RefCell<&mut WindowTray> {
    fn leave_tray(&self) { self.borrow_mut().leave(); }
    fn show_window(&self) { self.borrow().window.show(); }
    fn focus_window(&self) { self.borrow().window.focus(); }
    fn quit(&self) { self.borrow().window.quit(); }
}

#[cfg_attr(test, allow(dead_code))]
pub(crate) fn application(app: rune::App<State>, background: bool) -> rune::App<State> {
    #[cfg(target_os = "macos")]
    let app = app.standard_menus_with_file_close()
        // Electron v44.7.0 lib/browser/api/menu-item-roles.ts:89–92,101–103,211–217,229–231.
        .menu_item(rune::MenuItem::new("Delete", |_, tx| {
            tx.send_key(rune::KeyEvent { key: rune::Key::Delete, mods: rune::Mods::default() });
        }).menu("Edit").before_action("selectAll:"))
        .menu_item(rune::MenuItem::new("Toggle Full Screen", |_, tx| tx.toggle_full_screen())
            .menu("View").key_equivalent("ctrl+cmd+f".parse().expect("full screen equivalent")).keys_first())
        .menu_item(rune::MenuItem::new("Zoom", |_, tx| tx.toggle_maximized()).menu("Window"))
        .menu_item(rune::MenuItem::separator().menu("Window"))
        .menu_item(rune::MenuItem::new("Bring All to Front", |_, _| crate::os_hosts::bring_all_to_front()).menu("Window"));
    let handle = app.handle();
    let app = app.init(move || {
        let mut s = State::default();
        #[cfg(target_os = "macos")]
        { s.native_appearance = Some(crate::os_hosts::set_app_appearance); }
        let tray = WindowTray::new(handle, |pick| crate::os_hosts::menu_bar(pick), background);
        #[cfg(target_os = "macos")]
        let tray = WindowTray { set_badge: Box::new(crate::os_hosts::set_dock_badge), ..tray };
        s.quit_guard.tray = Some(tray);
        s
    }).on_close_request(close_requested).on_reopen(reopen);
    // The windowless host still runs setup and poll. Normal closes are intercepted and only
    // a successful mount hides it, so terminal sessions and runtime work stay with this state.
    if background { app.windowless() } else { app.keep_running() }
}

pub(crate) fn close_requested(s: &mut State, tx: &mut Tx) -> bool {
    crate::quit_guard_dialog::request_window_close(s, tx);
    true
}

pub(crate) fn setup(s: &mut State, waker: Waker) {
    let Some(tray) = &mut s.quit_guard.tray else { return };
    tray.words.set_waker(waker.clone());
    tray.waker = Some(waker);
    if std::mem::take(&mut tray.background_start) && !hide(s) {
        let tray = s.quit_guard.tray.as_ref().expect("startup tray state");
        tray.window.show();
        tray.window.focus();
    }
}

/// Call only after the close was accepted. If the icon couldn't be made, keep the user's
/// current window visible instead of hiding their last way back in.
pub(crate) fn hide(s: &mut State) -> bool {
    let Some(tray) = &mut s.quit_guard.tray else { return false };
    let was_visible = tray.window.visible();
    match tray.hide() {
        Ok(()) => {
            s.quit_guard.kept_in_background = true;
            // Login in the background was never a visit to the window.
            if was_visible {
                crate::home_panel::save_attention(s);
                crate::save_window_bounds();
            }
            true
        }
        Err(why) => {
            s.status = why;
            s.status_tone = StatusTone::Red;
            false
        }
    }
}

/// The window closed with nothing to ask about: it goes, and Locust stays in the Dock with no menu bar icon.
/// Rune restores a quiet window on Dock reopen; a waiting conversation can also direct the reopen.
pub(crate) fn close_to_dock(s: &mut State) -> bool {
    let Some(tray) = &s.quit_guard.tray else { return false };
    let was_visible = tray.window.visible();
    tray.window.hide();
    if let Some(wake) = &tray.waker { wake(); }
    if was_visible {
        crate::home_panel::save_attention(s);
        crate::save_window_bounds();
    }
    true
}

/// Use the same list as the title bar. The existing data wake also runs while the window is hidden.
pub(crate) fn sync_badge(s: &mut State) {
    if s.quit_guard.tray.is_some() {
        let count = crate::rail::needs_you_items(s).len();
        if let Some(tray) = &mut s.quit_guard.tray {
            tray.badge(count);
        }
    }
}

/// A notification without a mission still brings the window forward.
pub(crate) fn bring_forward(s: &mut State) {
    if let Some(tray) = &mut s.quit_guard.tray {
        tray.leave();
        tray.window.show();
        tray.window.focus();
        s.quit_guard.kept_in_background = false;
    }
}

/// Electron main/index.ts:11240–11252,11508–11516 and App.tsx:8684–8687: a Dock activation
/// opens the first conversation wait, even with the window already visible. Tray menu Open is separate.
pub(crate) fn reopen(s: &mut State, _has_visible: bool, tx: &mut Tx) -> bool {
    use locust_core::needs_you::NeedsYouItem;

    let waiting = crate::rail::needs_you_items(s).into_iter().find_map(|item| match item {
        NeedsYouItem::Approval { mission_id, .. } | NeedsYouItem::Decision { mission_id, .. } => Some(mission_id),
        _ => None,
    });
    if let Some(id) = waiting.as_deref() {
        let already_open = crate::pages::is(s, crate::pages::Page::Conversation)
            && (s.ledger.as_ref().is_some_and(|pane| pane.snapshot.tip == id)
                || crate::selected_conversation(s).is_some_and(|(_, conv)| conv.conversation_id.as_deref() == Some(id)));
        if !already_open {
            crate::open_pressed_notification(s, tx, Some(id.to_owned()));
        }
    }
    let Some(tray) = &mut s.quit_guard.tray else { return false };
    if tray.mounted.is_some() {
        act(OPEN, &RefCell::new(tray));
        s.quit_guard.kept_in_background = false;
        return true;
    }
    if waiting.is_some() && !tray.window.visible() {
        tray.window.show();
        tray.window.focus();
        return true;
    }
    false
}

fn read_words(
    (store, running, flight, roster, away, clock): (
        Option<locust_core::store::Store>, Vec<String>, Option<String>, Vec<(String, String)>,
        Option<String>, fn() -> chrono::DateTime<chrono::Local>,
    ),
) -> Words {
    let (live_runs, names) = if running.is_empty() {
        let name = flight.as_ref().and_then(|id| roster.iter().find(|(member, _)| id == member));
        (usize::from(flight.is_some()), name.into_iter().map(|(_, name)| name.clone()).collect())
    } else {
        let names = running.iter().filter_map(|id| {
            let owner = locust_core::people::owner_of(store.as_ref()?, id)?;
            roster.iter().find(|(member, _)| *member == owner).map(|(_, name)| name.clone())
        }).collect();
        (running.len(), names)
    };
    // If the file is unreadable, Electron leaves a built menu alone (index.ts:11378–11395).
    let next_due = match store {
        None => Some(locust_core::routines::schedule::next_routine_due_line(&[], clock())),
        Some(store) => locust_core::routines::list(&store).ok().and_then(|all| {
            all["routines"].as_array().map(|routines| locust_core::routines::schedule::next_routine_due_line(routines, clock()))
        }),
    };
    Words { names, live_runs, next_due, away }
}

fn install_available(s: &State) -> bool {
    s.settings_panel.update.phase == locust_core::updates::AppUpdatePhase::Ready
        && !s.settings_panel.install_pending && !s.settings_panel.update_installing
        && !crate::settings_panel::update_check_pending(s)
}

pub(crate) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if s.quit_guard.tray.is_none() { return false; }
    let engine = crate::drawn_engine_presentation(s);
    let offer = install_available(s);
    let Some(tray) = &mut s.quit_guard.tray else { return false };
    let Some(mounted) = &mut tray.mounted else { return false };
    mounted.host.set_update_offer(offer);
    if let Ok(id) = mounted.picks.try_recv() {
        if id == INSTALL {
            // A shown menu can be stale. Recheck the held state and use the
            // exact checked install path (its worker asks the current service).
            if !offer { return false; }
            bring_forward(s);
            // Even if a turn is live (and the composer banner hidden), the
            // ordinary Updates page shows the same install refusal.
            crate::settings_panel::open(s);
            crate::quit_to_install::press(s, tx, crate::update_banner::request_install);
            return true;
        }
        let leaves = matches!(id.as_str(), OPEN | AWAY | QUIT);
        act(&id, &RefCell::new(&mut *tray));
        if leaves {
            s.quit_guard.kept_in_background = false;
            if id == QUIT {
                s.quit_guard.confirmed = true;
                s.quit_guard.quit_requested = true;
            }
            return true;
        }
    }
    let Some(mounted) = &mut tray.mounted else { return false };
    if tray.window.visible() {
        if mounted.saw_hidden {
            tray.leave();
            s.quit_guard.kept_in_background = false;
            return true;
        }
    } else {
        mounted.saw_hidden = true;
    }
    if let Some(words) = tray.words.take() {
        let names = words.names.iter().map(String::as_str).collect::<Vec<_>>();
        if let Some(due) = words.next_due {
            mounted.host.say(&names, words.live_runs, &due, words.away.as_deref());
        } else {
            mounted.host.host.set_tooltip(&tray_line(&names, words.live_runs));
        }
    }
    if now >= mounted.next_beat {
        mounted.next_beat = now + BEAT.as_secs_f64();
        let store = s.data.clone();
        let Some(answer) = engine else { tx.wake_after(BEAT); return false };
        let running = answer.running.clone();
        let flight = s.flight.as_ref().map(|flight| flight.teammate_id.clone());
        let roster = s.teammates.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        let away = locust_core::away::away_line(s.home.away.as_ref().map(locust_core::away::away_counts));
        tray.words.request((store, running, flight, roster, away, tray.now_local), read_words);
        tx.wake_after(BEAT);
    }
    false
}

pub(crate) fn dispose(s: &mut State) -> bool {
    let Some(tray) = &mut s.quit_guard.tray else { return false };
    let was_visible = tray.window.visible();
    tray.leave();
    tray.badge(0);
    was_visible
}

#[cfg(test)]
#[path = "tray_window_tests.rs"]
mod tests;
