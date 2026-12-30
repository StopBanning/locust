//! The main view boundary (Electron's WindowFallback.tsx). This catches unwindable view construction panics,
//! not handler, layout, GPU, or process faults.
use super::*;
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
};

#[derive(Default)]
pub(super) struct Boundary {
    failed: Cell<bool>,
    waker: Option<Waker>,
    #[cfg(test)]
    fail_next: Cell<bool>,
}

impl Boundary {
    pub(super) fn failed(&self) -> bool {
        self.failed.get()
    }

    #[cfg(test)]
    pub(super) fn throw_if_asked(&self) {
        if self.fail_next.replace(false) {
            panic!("the window test's private draw error");
        }
    }

    pub(super) fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }
}

/// The live main window and its window tests use the same draw entry.
pub(super) fn main_window_spec(size: (f32, f32)) -> AppSpec<State> {
    AppSpec {
        setup: Some(super::setup),
        poll: Some(super::poll),
        on_key: Some(super::on_key),
        ..AppSpec::new("Locust", size, State::default, draw)
    }
}

/// The real AppSpec view, and only the view. Once the normal tree throws, do not ask it to
/// draw again until the person reloads. Rust's panic hook logs the fault out of band.
pub(super) fn draw(s: &State, cx: &mut Cx<State>) -> El {
    if !s.window_fallback.failed() {
        let attempt = catch_unwind(AssertUnwindSafe(|| super::view(s, cx)));
        if let Ok(tree) = attempt {
            // The old window must not linger as exit art under the recovery screen.
            return tree.transition(rune::Transition::none());
        }
        s.window_fallback.failed.set(true);
        #[cfg(target_os = "macos")]
        crate::browser_mac::hide_for_window_failure();
    }
    failed(s.appearance.unwrap_or_else(|| cx.system_dark()))
}

fn reload(s: &mut State) {
    let Some(waker) = s.window_fallback.waker.clone() else {
        return;
    };
    // Discard the failed presentation, not the engine. The browser and phone hosts are already
    // registered in this process and may serve running turns. Keep them, with the browser hidden.
    // The shell and own-command host is also window-owned here; Reload must not kill its processes.
    let mut fresh = State::default();
    fresh.engine = s.engine;
    fresh.native_appearance = s.native_appearance;
    // The draft owner and its actual words/files are not the failed view.
    // Normal setup's draft switch will park this box under the *old* key
    // if it opens a different one, and recover the appropriate saved box.
    fresh.drafts = std::mem::take(&mut s.drafts);
    fresh.draft = std::mem::take(&mut s.draft);
    fresh.draft.focused = false;
    fresh.attached = std::mem::take(&mut s.attached);
    fresh.draft_return_note = s.draft_return_note.take();
    fresh.send_refusal = s.send_refusal.take();
    fresh.refused_notes = std::mem::take(&mut s.refused_notes);
    // What waits with a draft: page parts, notes on a change, tagged teammates, and the warning on a link's words.
    fresh.page_points = std::mem::take(&mut s.page_points);
    fresh.diff_notes = std::mem::take(&mut s.diff_notes);
    fresh.tagged = std::mem::take(&mut s.tagged);
    fresh.from_link = s.from_link;
    fresh.link_words = s.link_words.take();
    // An attachment placement already requested still belongs to its
    // captured DraftTarget; moving the draft map also carries its alias.
    fresh.text_attachment_jobs = std::mem::take(&mut s.text_attachment_jobs);
    fresh.attaching = !fresh.text_attachment_jobs.is_empty();

    if fresh.engine.is_none() {
        // A first engine choice already under way must not be started twice.
        fresh.team = std::mem::take(&mut s.team);
    }
    fresh.background_runs = std::mem::take(&mut s.background_runs);
    fresh.background_runs.open = false;
    fresh.last_restore = s.last_restore.take();
    fresh.window_crash_notice = s.window_crash_notice;
    #[cfg(any(test, target_os = "macos"))]
    { fresh.quit_guard.tray = s.quit_guard.tray.take(); }
    fresh.browser = std::mem::take(&mut s.browser);
    crate::invariants::lock(&fresh.browser.host).open = false;
    fresh.phone_anywhere = s.phone_anywhere.take();
    fresh.phone_anywhere_link = std::mem::take(&mut s.phone_anywhere_link);
    crate::terminal_panel::keep_workers(&mut s.terminal, &mut fresh.terminal);
    crate::settings_panel::keep_update_service(s, &mut fresh);
    *s = fresh;
    // Normal startup reloads the profile from disk, restarts presentation jobs, and wires their wakeups.
    super::setup_presentation(s, waker, false);
}

fn failed(dark: bool) -> El {
    let l = crate::look::controls::Look::new(dark);
    let (heading_font, body_font, button_font) = l.window_fallback_type();
    // CSS ch is the advance of "0" in this face, not a fraction of the font size.
    let measure = crate::look::controls::ch_width(body_font,44.0);
    const RELOAD: &str = "Reload the window";
    // shell.css:23048–23049. Rune paints the ring inside the box; CSS lays out the border in addition to the padding.
    const RELOAD_BORDER: f32 = 1.0;
    const RELOAD_PAD_X: f32 = 14.0;
    const RELOAD_PAD_Y: f32 = 6.0;
    let now = rune::Transition::none();
    col()
        .key("window-failed")
        .role("alert")
        .w_full()
        .h_full()
        .transition(now)
        .center()
        .gap(l.t.px("space-4"))
        .padding(l.t.px("space-7"))
        .fill(l.c("bg-app"))
        .child(
            text("Locust could not draw this window")
                .key("window-failed-title")
                .transition(now)
                .role("heading")
                .level(1)
                .color(l.c("text-primary"))
                .font(heading_font)
                .align(rune::Align::Center)
                .wrap(),
        )
        .child(
            text("Your conversations and teammates are saved. Reloading draws the window again.")
                .key("window-failed-body")
                .transition(now)
                .max_w(measure)
                .color(l.c("text-secondary"))
                .font(body_font)
                .align(rune::Align::Center)
                .wrap(),
        )
        .child(
            row()
                .key("window-reload")
                .transition(now)
                .px(RELOAD_PAD_X + RELOAD_BORDER)
                .py(RELOAD_PAD_Y + RELOAD_BORDER)
                .center()
                .radius(l.t.px("radius-control"))
                .border(RELOAD_BORDER, l.c("border-control"))
                .hover_border(l.c("border-hover"))
                .fill(l.c("bg-control"))
                .hover_group()
                .focus_ring(2.0, 2.0, l.c("focus-ring"))
                .role("button")
                .label(RELOAD)
                .focusable(true)
                .child(
                    text(RELOAD)
                        .transition(now)
                        .font(button_font)
                        .color(l.c("text-control-fg"))
                        .group_color(l.c("text-primary")),
                )
                .on_press(reload)
                // An HTML button clicks on Enter when focused (WindowFallback.tsx:37–39).
                // Rune already handles Space; don't make Reload the unfocused window's default.
                .on_key(|s: &mut State, event, tx| {
                    if event.key != Key::Enter || event.mods != rune::Mods::default() {
                        return false;
                    }
                    if !tx.key_repeat() {
                        reload(s);
                    }
                    true
                }),
        )
}

#[cfg(test)]
#[path = "window_fallback_tests.rs"]
mod tests;
