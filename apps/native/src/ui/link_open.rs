//! A `locust://new?prompt=...` link opens Home with its message in the box (Electron App.tsx's link
//! effect and Composer's `fromLink`, 0.770). Never sent: Send is the person's. The box says the words came from a link
//! until they are sent or cleared. Rune hands the link and its arrival time over (`App::on_open_url_at`), the one
//! that launched the app too; what it holds is `locust_core::locust_link`'s to read.

use super::*;
use locust_core::locust_link::{FROM_A_LINK, LocustLink, parse_locust_link};
use std::time::{Duration, Instant};

/// The hook Rune calls with each link the system opens with this app.
pub(super) fn opened(s: &mut State, url: &str, at: Instant, _tx: &mut Tx) {
    if let Some(link) = parse_locust_link(url) { s.pending_link = Some((link, at)); }
}

#[cfg(test)]
pub(super) fn open(s: &mut State, url: &str) {
    if let Some(link) = parse_locust_link(url) { show(s, link); }
}

fn show(s: &mut State, link: LocustLink) {
    // App.tsx:8033–8038 (3f8b2e0b2): the same workroom as Home, with nobody
    // selected. Navigate before filling so the departing draft keeps its own
    // words, attached files, notes and picked page parts.
    crate::home_panel::open_home(s);
    s.selected = usize::MAX;
    s.rooms.notice = None;
    // The Home box may already hold a draft. Its words go after the link,
    // and its attachments stay where navigation restored them.
    // An earlier link's words make room for this one's; the person's never do.
    let own = match s.link_words.take().filter(|_| s.from_link) {
        Some(last) => last.taken_from(&s.draft.text).unwrap_or_else(|| s.draft.text.clone()),
        None => s.draft.text.clone(),
    };
    let words = composer::Drafts::restored_text(&link.prompt, &own);
    s.recall_at = -1;
    s.draft.replace_text(words);
    s.draft.focused = true;
    s.from_link = true;
    s.link_words = Some(LinkWords { link: link.prompt, own });
}

/// What a link put in Home's box, and what the box held before it.
pub(super) struct LinkWords { link: String, own: String }

impl LinkWords {
    /// The box without the link's words, or nothing when they were edited and can't be told apart.
    fn taken_from(&self, text: &str) -> Option<String> {
        if text == self.link { return Some(String::new()); }
        text.strip_prefix(&self.link)?.strip_prefix("\n\n").map(str::to_owned)
    }
}

/// The note's Clear takes the link's words away and leaves the person's own.
fn clear(s: &mut State) {
    let left = s.link_words.take().map(|last| last.taken_from(&s.draft.text).unwrap_or(last.own)).unwrap_or_default();
    s.draft.replace_text(left);
    s.from_link = false;
}

/// Sent or emptied: the note goes once the box is empty, and does not come back with what is typed next.
pub(super) fn poll(s: &mut State) -> bool {
    poll_at(s, Instant::now())
}

pub(super) fn poll_at(s: &mut State, now: Instant) -> bool {
    // Electron locust-links.ts:43–53: take the newest once, including at one minute; later is too late.
    if let Some((link, at)) = s.pending_link.take()
        && now.saturating_duration_since(at) <= Duration::from_secs(60)
    {
        show(s, link);
        return true;
    }
    clear_if_empty(s)
}

/// Send may clear the Home box and leave the page in the same handler, before
/// the next poll. Do not let its old notice appear with a later Home draft.
pub(super) fn clear_if_empty(s: &mut State) -> bool {
    if s.from_link && crate::pages::is(s, crate::pages::Page::Home) && s.draft.text.trim().is_empty() {
        s.from_link = false;
        s.link_words = None;
        return true;
    }
    false
}

/// The note over the box, with its Clear.
pub(super) fn note(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    if !crate::pages::is(s, crate::pages::Page::Home) || !s.from_link || s.draft.text.trim().is_empty() {
        return None;
    }
    Some(
        row()
            .w_full()
            .gap(6.0)
            .px(10.0)
            .py(6.0)
            .center_y()
            .radius(l.t.px("radius-control"))
            .border(1.0, l.c("border-card"))
            .key("from-a-link")
            .role("status")
            .child(crate::look::controls::glyph(l, &crate::look::icons::LINK, 12.0, Some(l.c("text-muted"))))
            .child(text(FROM_A_LINK).font(l.ty.body).color(l.c("text-secondary")).grow(1.0))
            .child(
                text("Clear")
                    .font(l.ty.body)
                    .color(l.c("text-primary"))
                    .key("from-a-link-clear")
                    .role("button")
                    .on_press(clear),
            ),
    )
}
