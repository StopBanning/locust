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
            background_start, waker: None, words: Latest::default(), now_local: chrono::Local::now,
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
            host.host.set_menu(&items);
            self.mounted = Some(Mounted {
                host, picks, saw_hidden: !self.window.visible(), next_beat: f64::NEG_INFINITY,
            });
        }
        self.window.hide();
        if let Some(wake) = &self.waker { wake(); }
        Ok(())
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
    let handle = app.handle();
    let app = app.init(move || {
        let mut s = State::default();
        s.quit_guard.tray = Some(WindowTray::new(handle, |pick| crate::os_hosts::menu_bar(pick), background));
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
/// The Dock icon brings the same window back (Rune's own reopening: `reopen` below answers only for the icon).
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

pub(crate) fn reopen(s: &mut State, _has_visible: bool, _: &mut Tx) -> bool {
    let Some(tray) = s.quit_guard.tray.as_mut().filter(|tray| tray.mounted.is_some()) else { return false };
    act(OPEN, &RefCell::new(tray));
    s.quit_guard.kept_in_background = false;
    true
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

pub(crate) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(tray) = &mut s.quit_guard.tray else { return false };
    let Some(mounted) = &mut tray.mounted else { return false };
    if let Ok(id) = mounted.picks.try_recv() {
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
        let running = locust_core::engine_api::api().running();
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
    was_visible
}

#[cfg(test)]
#[path = "tray_window_tests.rs"]
mod tests;
