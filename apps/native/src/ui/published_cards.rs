//! A card for each thing a reply says a teammate published (Electron `PublishedCards.tsx`, 0.727): what it is, its
//! name, where it lives, and Open, which goes through the same check as every link in a reply. A refusal is said
//! beside the card that was pressed. The detection is `locust_core::published_links`, kept per reply text so drawing
//! does not read it again.

use super::*;
use locust_core::published_links::{NO_BROWSER, NOT_OPENED, Published, is_web_link, published_in};
use locust_core::recent_cache::RecentCache;
use std::sync::Mutex;

static FOUND: Mutex<Option<RecentCache<u64, Vec<Published>>>> = Mutex::new(None);

#[cfg(test)]
thread_local! {
    static FINDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn found_in(body: &str) -> Vec<Published> {
    // `published_in`'s own first question, asked before the kept answers: a long conversation has more replies than they
    // hold, and each would push out one that names something.
    if !body.contains("https://") {
        return Vec::new();
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    body.hash(&mut hasher);
    let key = hasher.finish();
    let mut held = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    let map = held.get_or_insert_with(|| RecentCache::new(256));
    if let Some(known) = map.get(&key) {
        return known.clone();
    }
    #[cfg(test)]
    FINDS.with(|n| n.set(n.get()+1));
    let items = published_in(body);
    map.insert(key, items.clone());
    items
}

/// Open a reply's web address in the person's browser, or say why not (Electron's openLink).
pub(super) fn open_web_link(s: &mut State, url: &str) {
    s.desktop_link_request = s.desktop_link_request.wrapping_add(1);
    s.link_refusal = None;
    if !is_web_link(url) {
        s.link_refusal = Some((url.to_owned(), NOT_OPENED.into()));
        return;
    }
    launch_browser_url(s, url);
}

/// Open a visible web link whose receipt is drawn by this surface (not the
/// protected reply/commit handler that consumes its immediate return).
pub(super) fn open_web_link_later(s: &mut State, url: &str) {
    launch_visible(s, url, is_web_link(url));
}

/// Open one of the app's own fixed outbound links (Electron's isOutboundLink guard).
pub(super) fn open_outbound_link(s: &mut State, url: &str) {
    launch_visible(s, url, locust_core::published_links::is_outbound_link(url));
}

fn launch_visible(s: &mut State, url: &str, allowed: bool) {
    s.desktop_link_request = s.desktop_link_request.wrapping_add(1);
    let request = s.desktop_link_request;
    s.link_refusal = None;
    if !allowed {
        s.link_refusal = Some((url.to_owned(), NOT_OPENED.into()));
        return;
    }
    #[cfg(test)]
    if !crate::desktop_open_ui::has_test_external() {
        s.opened_links.push(url.to_owned());
        return;
    }
    let visit = s.page_visit;
    let draft = crate::conversation_draft_key(s);
    let address = url.to_owned();
    crate::desktop_open_ui::external(s, address.clone(), move |s, answer| {
        if s.desktop_link_request == request && s.page_visit == visit && crate::conversation_draft_key(s) == draft && answer.is_err() {
            s.link_refusal = Some((address, NO_BROWSER.into()));
        }
    });
}

fn launch_browser_url(s: &mut State, url: &str) {
    if cfg!(test) {
        s.opened_links.push(url.to_owned());
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let opened = locust_core::desktop_open::external(url, locust_core::desktop_open::Completion::Started).is_ok();
    // Protected reply/commit call sites take the exact refusal immediately;
    // Windows activation needs an owned asynchronous receipt before it can open.
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let opened = false;
    if !opened {
        s.link_refusal = Some((url.to_owned(), NO_BROWSER.into()));
    }
}

pub(super) fn cards(s: &State, body: &str, p: &Palette) -> Option<El> {
    let items = found_in(body);
    if items.is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    // Electron shell.css:8311–8322, tokens.css:573–575.
    let mut out = col().w_full().max_w(560.0).self_start().mt(l.t.px("space-3"))
        .gap(l.t.px("space-2")).key("published").label("What this reply links to");
    for (index, item) in items.into_iter().enumerate() {
        out = out.child(card_for_reply(s, &l, index, item));
    }
    Some(out)
}

fn card_for_reply(s: &State, l: &crate::look::controls::Look, index: usize, item: Published) -> El {
    let url = item.url.clone();
    let detail = format!("{} · {}", item.kind, item.host);
    // PublishedCards.tsx:28–53: the visible contents name the button; its URL is the title.
    let name = format!("{} {detail} Open", item.title);
    let context = crate::conversation_draft_key(s);
    // PublishedCards.tsx:28–57, shell.css:8325–8383; controls.rs is deliberately unchanged.
    let title_style = rune::TextStyle { weight: 600.0, ..type_::BODY_INHERITED }
        .lh(type_::BODY_INHERITED.size * type_::LEADING);
    let card = row()
        .w_full().gap(l.t.px("space-4")).px(12.0).py(10.0).center_y()
        .radius(l.t.px("radius-control")).fill(l.c("bg-raised"))
        .border(1.0, l.c("border-hairline")).border_layout().hover_border(l.c("border-strong"))
        .focusable(true).focus_ring(2.0, 2.0, l.c("border-strong"))
        .key(format!("published-{index}")).role("button")
        .label(name).help(item.url.clone())
        .child(crate::look::controls::glyph(l, &crate::look::icons::FILE, 16.0, Some(l.c("text-secondary")))
            .key("published-mark"))
        .child(col().grow(1.0).shrink().min_w(0.0)
            .child(text(item.title).font(title_style).color(l.c("text-primary")).truncate().key("published-title"))
            .child(text(detail).font(type_::BODY)
                .color(l.c("text-muted")).truncate().key("published-description")))
        .child(text("Open").font(type_::BODY).color(l.c("text-secondary")).no_wrap().key("published-open"))
        .on_press(move |s: &mut State| {
            // A drawn link belongs to this conversation. Do not open it after navigation but before redraw.
            if crate::conversation_draft_key(s) == context {
                open_web_link_later(s, &url);
            }
        });

    // Electron keys the item by URL rather than by its position (PublishedCards.tsx:19).
    let mut wrapper = col().w_full().gap(l.t.px("space-1")).key(format!("published-item-{}", item.url)).child(card);
    if let Some((refused_url, why)) = &s.link_refusal
        && *refused_url == item.url
    {
        // shell.css:16403–16406, inherited body size and leading from shell.css:25–29.
        let size = type_::BODY_INHERITED.size * 0.86;
        let refusal = rune::TextStyle { size, ..type_::BODY }.lh(size * type_::LEADING);
        wrapper = wrapper.child(text(why.clone()).font(refusal).color(l.c("amber-text"))
            .ml(size * 0.4).wrap().role("status").key("published-refusal"));
    }
    wrapper
}

#[cfg(test)]
#[path = "published_cards_tests.rs"]
mod published_cards_tests;

#[cfg(test)]
#[path = "published_cards_port_tests.rs"]
mod port_tests;
