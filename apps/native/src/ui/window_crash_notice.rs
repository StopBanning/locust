use super::*;
use crate::look::controls::{Look, Tone, button};
use locust_core::window_run::WindowRun;
use std::sync::OnceLock;

static RUN: OnceLock<WindowRun> = OnceLock::new();

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Notice {
    #[default]
    Unchecked,
    Hidden,
    Visible,
}

pub(super) fn start(store: &locust_core::store::Store) {
    if let Some(run) = WindowRun::start(store) {
        let _ = RUN.set(run);
    }
}

pub(super) fn close() {
    if let Some(run) = RUN.get() {
        run.close();
    }
}

pub(super) fn poll(s: &mut State, tx: &Tx) -> bool {
    if s.window_crash_notice != Notice::Unchecked
        || !tx.shown()
        || s.page == pages::Page::Boot
        || s.elsewhere_cover.covered
        || s.gallery
        || s.icon_gallery
    {
        return false;
    }
    // A launch into the menu bar should leave the receipt for a visible window.
    let found = RUN.get().is_some_and(WindowRun::take_crashes);
    s.window_crash_notice = if found {
        Notice::Visible
    } else {
        Notice::Hidden
    };
    found
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    if s.window_crash_notice != Notice::Visible {
        return None;
    }
    let l = Look::of(p);
    Some(row_notices::status_banner(
        &l,
        "window-crash-notice",
        text("Locust closed unexpectedly last time. Everything it had saved is still here.")
            .key("window-crash-notice-words")
            .font(l.ty.body)
            .color(l.c("text-secondary")),
        [
            button(&l, "Report a problem", Tone::Neutral, false)
                .key("window-crash-report")
                .on_press(|s: &mut State| feedback_dialog::open(s, None)),
            button(&l, "Dismiss", Tone::Neutral, false)
                .key("window-crash-dismiss")
                .on_press(|s: &mut State| s.window_crash_notice = Notice::Hidden),
        ],
    ))
}
