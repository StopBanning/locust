//! App.tsx:7957–7998,8053–8068,10746–10756 at 3f8b2e0b2: a successful
//! conversation menu action answers for four seconds, a refused terminal
//! open for eight. These receipts are independent of the composer's notes.
use super::*;
use std::time::Duration;

const ROW_HOLD: Duration = Duration::from_secs(4);
const TERMINAL_HOLD: Duration = Duration::from_secs(8);

struct Receipt {
    words: String,
    /// Starts on the first data frame after the receipt, as the effect does
    /// after rendering. An earlier receipt's deadline never erases this one.
    until: Option<f64>,
}

#[derive(Default)]
pub(super) struct Panel {
    row: Option<Receipt>,
    terminal_error: Option<Receipt>,
}

fn say(slot: &mut Option<Receipt>, words: String, tx: &mut Tx) {
    // React's same string state does not restart its effect.
    if slot.as_ref().is_some_and(|old| old.words == words) {
        return;
    }
    *slot = Some(Receipt { words, until: None });
    tx.wake_after(Duration::ZERO);
}

impl Panel {
    pub(super) fn success(&mut self, words: String, tx: &mut Tx) {
        say(&mut self.row, words, tx);
    }

    pub(super) fn begin_terminal(&mut self) {
        self.terminal_error = None;
    }

    pub(super) fn refuse_terminal(&mut self, words: String, tx: &mut Tx) {
        say(&mut self.terminal_error, words, tx);
    }

    #[cfg(test)]
    pub(super) fn terminal_error(&self) -> Option<&str> {
        self.terminal_error.as_ref().map(|notice| notice.words.as_str())
    }
}

fn tick(slot: &mut Option<Receipt>, hold: Duration, now: f64, tx: &mut Tx) -> bool {
    let Some(receipt) = slot.as_mut() else { return false };
    match receipt.until {
        None => {
            receipt.until = Some(now + hold.as_secs_f64());
            tx.wake_after(hold);
            false
        }
        Some(until) if now >= until => {
            *slot = None;
            true
        }
        Some(_) => false,
    }
}

pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    // Both deadlines are checked, never short-circuit the second one.
    tick(&mut s.row_notices.row, ROW_HOLD, now, tx)
        | tick(&mut s.row_notices.terminal_error, TERMINAL_HOLD, now, tx)
}

/// The same single rule and inset as .lc-diagnostic (shell.css:10609–10617);
/// App.tsx:10746–10756 names its icon, tone, and screen-reader role.
fn line(p: &Palette, receipt: &Receipt, refusal: bool) -> El {
    let l = crate::look::controls::Look::of(p);
    let (key, icon, ink, role, live) = if refusal {
        ("terminal-open-error", &crate::look::icons::CODE, l.c("amber-text"), "alert", rune::LiveRegion::Assertive)
    } else {
        ("row-action-notice", &crate::look::icons::CHECK, l.c("green-text"), "status", rune::LiveRegion::Polite)
    };
    row().key(key).role(role).label(receipt.words.clone()).live_region(live)
        .w_full().shrink_weight(0.0).items_start().gap(l.t.px("space-4")).pl(l.t.px("space-4"))
        .border_sides([0.0, 0.0, 0.0, 2.0], l.c("border-card")).border_layout()
        .child(crate::look::controls::glyph(&l, icon, 12.0, Some(ink)))
        .child(text(receipt.words.clone()).font(type_::BODY).color(ink).grow(1.0).shrink().wrap_anywhere().selectable(true))
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    if s.row_notices.row.is_none() && s.row_notices.terminal_error.is_none() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    // TerminalError is above the green RowNotice, before KeychainNote.
    Some(col().key("row-receipts").w_full().shrink_weight(0.0).gap(l.t.px("space-4"))
        .children(s.row_notices.terminal_error.as_ref().map(|receipt| line(p, receipt, true)))
        .children(s.row_notices.row.as_ref().map(|receipt| line(p, receipt, false))))
}

pub(super) fn status_banner(
    l: &look::controls::Look,
    key: &'static str,
    words: El,
    actions: impl IntoIterator<Item = El>,
) -> El {
    row()
        .key(key)
        .role("status")
        .live_region(rune::LiveRegion::Polite)
        .w_full()
        .center_y()
        .gap(l.t.px("space-3"))
        .px(l.t.px("space-5"))
        .py(l.t.px("space-2"))
        .child(words.grow(1.0).shrink().wrap())
        .children(actions)
}
