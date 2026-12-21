//! A new web page, running in its turn's card (DocPreview.tsx:43-72 `PagePreview`): the FileViewer's isolated web view
//! (browser_mac.rs, core `page_preview::rules`), one for each card that shows, cut to the conversation's scroll.
//!
//! A web view is no part of what Rune draws: it lies over the window until it is taken away. So a page runs only while
//! the last build drew its card (`ViewMemo::drew_page`), in the conversation that is open, with part of it in sight.
//! Once it folds, scrolls away or the conversation changes, its view is let go, and it starts afresh when it is back.
use super::*;
use crate::browser::{Host, Place, Profile, Shared};
use crate::look::controls::Look;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// DocPreview.tsx:64, until the page has its address.
pub(super) const OPENING: &str = "Opening the page…";
const NO_FOLDER: &str = "This conversation has no folder, so the page has nowhere to run.";
/// `.lc-docpreview__frame { height: 360px }` (shell.css:21251-21258), its line at the bottom inside that
/// (`box-sizing: border-box`, shell.css:14).
pub(super) const FRAME_H: f32 = 360.0;

/// The conversation a card was drawn in, and the folder its turns ran in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Owner {
    conversation: String,
    folder: Option<PathBuf>,
}

/// A page's card, as a build drew it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Drawn {
    path: String,
    owner: Owner,
}

enum Shown {
    Running(u64),
    Refused(String),
}

struct Card {
    drawn: Drawn,
    shown: Shown,
}

impl Card {
    /// Whether the last build drew this card, for the conversation and folder it was started in.
    fn stands(&self, key: &str, drawn: &BTreeMap<String, Drawn>, owner: Option<&Owner>) -> bool {
        drawn.get(key) == Some(&self.drawn) && owner == Some(&self.drawn.owner)
    }
}

#[derive(Default)]
pub(super) struct PageCards {
    // Separate from the Browser panel's host and the FileViewer's: no sign-in profiles, IPC or tools.
    host: Option<Shared>,
    cards: BTreeMap<String, Card>,
    /// Where each drawn card's page was last laid out.
    rects: HashMap<String, [f32; 4]>,
    /// Lets a test draw what a Mac draws: no web view is made in one.
    #[cfg(test)]
    pub here: bool,
}

impl PageCards {
    fn runs(&self, tab: u64) -> bool {
        self.host.as_ref().is_some_and(|host| crate::invariants::lock(host).tabs.iter().any(|t| t.id == tab))
    }
}

/// Whether this window can run a page inside its card: on a Mac. Elsewhere, and in a drawn example, the card's Page opens
/// it in the browser.
#[cfg(not(test))]
fn here(s: &State) -> bool {
    cfg!(target_os = "macos") && !s.demo
}
#[cfg(test)]
fn here(s: &State) -> bool {
    s.page_cards.here && !s.demo
}

fn owner(s: &State) -> Option<Owner> {
    if !crate::pages::is(s, crate::pages::Page::Conversation) {
        return None;
    }
    Some(Owner {
        conversation: crate::composer_wiring::conversation_draft_key(s)?,
        folder: crate::activity_drawers::foot_workspace(s).map(PathBuf::from),
    })
}

/// The card's page: the frame it runs in, or the line that stands there instead. None where no page can run in its card:
/// off a Mac, and in a transcript that is not the open conversation.
pub(super) fn page(s: &State, l: &Look, key: &str, name: &str, path: &str) -> Option<El> {
    if !here(s) || !s.view_memo.drew_page(key, || Some(Drawn { path: path.to_owned(), owner: owner(s)? })) {
        return None;
    }
    // `.lc-docpreview__framewait` (shell.css:21260-21265): padded 12, 13 muted.
    let wait = |words: &str| text(words.to_owned()).key(format!("{key}/framewait")).font(l.ty.body).color(l.c("text-muted")).w_full().wrap_anywhere();
    let running = match s.page_cards.cards.get(key).map(|card| &card.shown) {
        Some(Shown::Refused(why)) => {
            return Some(col().key(format!("{key}/page")).w_full().padding(l.t.px("space-5")).child(wait(why)));
        }
        shown => shown.is_some(),
    };
    let mut frame = col().key(format!("{key}/frame")).w_full().grow(1.0).min_h(0.0);
    frame = if running {
        frame.fill(rune::Color::WHITE)
    } else {
        // At the frame's height from the start, so that a page let go and started again moves nothing in the scroll.
        frame.padding(l.t.px("space-5")).child(wait(OPENING))
    };
    let at = key.to_owned();
    let frame = frame.on_layout_tx(move |s: &mut State, rect, tx| {
        let moved = s.page_cards.rects.insert(at.clone(), rect) != Some(rect);
        let settled = s.page_cards.cards.get(&at).is_some_and(|card| match card.shown {
            Shown::Running(tab) => s.page_cards.runs(tab),
            Shown::Refused(_) => true,
        });
        if moved || !settled {
            // The view goes along now; whether it still shows is the poll's to say.
            place(s);
            tx.wake_after(Duration::ZERO);
        }
        tx.live_only();
    });
    Some(col().key(format!("{key}/page")).role("region").label(format!("{name}, running"))
        .w_full().h(FRAME_H)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-card")).border_layout()
        .child(frame))
}

/// The part of the window a page may be seen through: the conversation's scroll, less the strip at its end where the way
/// back down or "Ask about this" stands, which a web view would cover.
fn through(s: &State) -> [f32; 4] {
    let [x, y, w, h] = s.prompt_rail.viewport_rect;
    let strip = if s.thread_away || s.selection_ask.is_some() {
        let l = Look::new(s.appearance.unwrap_or(true));
        // jump_to_bottom.rs: 30 high, this far up, ringed by 4.
        l.t.px("space-7") + l.t.px("space-4") + 30.0 + 4.0
    } else {
        0.0
    };
    [x, y, w, (h - strip).max(0.0)]
}

/// Whether any of the page in this card shows.
fn in_sight(s: &State, key: &str) -> bool {
    s.page_cards.rects.get(key).is_some_and(|rect| Place { rect: *rect, through: through(s) }.cut().is_some())
}

/// Something is open over the conversation. A web view would lie over it, so the pages step aside until it closes. A new
/// menu, card or dialog that can reach over the conversation belongs in this list.
fn covered(s: &State) -> bool {
    let p = Palette::new(s.appearance.unwrap_or(true));
    // The composer's menus, and the cards over its chips.
    s.model_menu.is_some() || s.mode_menu || s.plus_menu || s.reference_menu || s.compare.mode_menu
        || (s.chip_hover && !s.usage_readings.is_empty())
        || crate::runtime_commands_ui::menu(s, &p).is_some()
        || crate::voice_panel::mic_notice(s, &p).is_some()
        // The window's.
        || s.row_menu.is_some() || s.rail_open.is_some() || s.prompt_rail.hovered.is_some()
        || s.palette_open || s.usage_panel.open || s.keyboard_sheet.open || s.save_record.open || s.import_dialog.open
        || s.scout.invite_open || s.feedback_dialog.open || s.group_settings.open || s.quit_guard.open
        || s.people_panel.share_card_open || s.tune_card.is_some()
        || crate::setup_card::layer(s, &p).is_some()
        || crate::home_panel::splash_shown(s)
        || crate::routines_panel::dialog_layer(s, &p).is_some()
        || crate::people_panel::teammate_dialog(s, &p).is_some()
}

fn start(s: &mut State, drawn: &Drawn) -> Result<u64, String> {
    if let Some(why) = locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "browser") {
        return Err(why);
    }
    let folder = drawn.owner.folder.clone().ok_or(NO_FOLDER)?;
    let wake = crate::invariants::lock(&s.browser.host).wake_first_tab.clone();
    let host = s.page_cards.host.get_or_insert_with(|| Arc::new(Mutex::new(Host { places: Some(HashMap::new()), ..Default::default() })));
    let mut host = crate::invariants::lock(host);
    host.wake_first_tab = wake;
    host.workspace = Some(folder.clone());
    let tab = host.add(Profile(None))?;
    let absolute = crate::file_menu::rooted_path(&drawn.path, folder.to_str());
    let opened = host.open_page(tab, Path::new(&absolute), &folder);
    if opened.is_err() { host.close(tab); }
    opened.map(|()| tab)
}

fn let_go(s: &mut State, key: &str) {
    let Some(card) = s.page_cards.cards.remove(key) else { return };
    if let (Shown::Running(tab), Some(host)) = (card.shown, &s.page_cards.host) {
        crate::invariants::lock(host).close(tab);
    }
    if s.page_cards.cards.is_empty() && let Some(host) = &s.page_cards.host {
        // Nothing runs, so nothing may be read.
        let mut host = crate::invariants::lock(host);
        host.workspace = None;
        host.preview = Default::default();
    }
}

/// What the pages' host has to say. One that cannot be shown gives way to the reason, where it would have run; any
/// smaller trouble is said on the window's own line, and the page goes on running.
fn hear(s: &mut State) -> bool {
    let Some(host) = s.page_cards.host.clone() else { return false };
    let mut host = crate::invariants::lock(&host);
    let mut said = host.error.take();
    let mut changed = false;
    for card in s.page_cards.cards.values_mut() {
        let Shown::Running(id) = card.shown else { continue };
        let Some(why) = host.tabs.iter_mut().find(|t| t.id == id).and_then(|t| t.failed.take()) else { continue };
        host.close(id);
        if said.as_ref() == Some(&why) { said = None; }
        card.shown = Shown::Refused(why);
        changed = true;
    }
    if let Some(said) = said {
        s.status = said;
        s.status_tone = StatusTone::Amber;
        changed = true;
    }
    changed
}

/// Puts each running page where its card is now.
fn place(s: &State) {
    let Some(host) = s.page_cards.host.clone() else { return };
    let (through, occluded) = (through(s), covered(s));
    {
        let mut host = crate::invariants::lock(&host);
        host.occluded = occluded;
        host.places = Some(s.page_cards.cards.iter().filter_map(|(key, card)| {
            let Shown::Running(tab) = card.shown else { return None };
            Some((tab, Place { rect: *s.page_cards.rects.get(key)?, through }))
        }).collect());
    }
    #[cfg(target_os = "macos")]
    match crate::browser_mac::sync_cards(&host) {
        Err(why) if crate::browser_mac::is_attached() => {
            let mut host = crate::invariants::lock(&host);
            let tabs: Vec<u64> = host.tabs.iter().map(|t| t.id).collect();
            for tab in tabs { host.cannot_show(tab, &why); }
        }
        // A test has no window for a view to live in, and no page fails there for want of one.
        _ => {}
    }
}

/// A page is on its way, or has just failed: only then is it looked at again.
fn on_its_way(host: &Host) -> bool {
    host.tabs.iter().any(|t| t.loading || !t.commands.is_empty() || t.failed.is_some())
}

/// The window was drawn anew. A web view is not taken away with its card, and no frame need follow this one, so a page
/// whose card is gone is closed here, and one that something now covers steps aside.
pub(super) fn built(s: &State) {
    if s.page_cards.cards.is_empty() { return; }
    let (drawn, owner) = (s.view_memo.drawn_pages(), owner(s));
    if let Some(host) = &s.page_cards.host {
        let mut host = crate::invariants::lock(host);
        for (key, card) in &s.page_cards.cards {
            if let Shown::Running(tab) = card.shown && !card.stands(key, &drawn, owner.as_ref()) { host.close(tab); }
        }
    }
    place(s);
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let drawn = s.view_memo.drawn_pages();
    if drawn.is_empty() && s.page_cards.cards.is_empty() {
        return false;
    }
    let owner = owner(s);
    s.page_cards.rects.retain(|key, _| drawn.contains_key(key));
    let mut changed = false;
    let gone: Vec<String> = s.page_cards.cards.iter().filter(|(key, card)| {
        // A refusal stays while its card does: it is shorter than the frame, and taking it away would move the scroll.
        !card.stands(key, &drawn, owner.as_ref()) || match card.shown {
            // Closed by `built` while its card was away, or out of sight now.
            Shown::Running(tab) => !s.page_cards.runs(tab) || !in_sight(s, key),
            Shown::Refused(_) => false,
        }
    }).map(|(key, _)| key.clone()).collect();
    for key in &gone {
        let_go(s, key);
        changed = true;
    }
    for (key, page) in &drawn {
        if owner.as_ref() != Some(&page.owner) || s.page_cards.cards.contains_key(key) || !in_sight(s, key) { continue; }
        let shown = start(s, page).map_or_else(Shown::Refused, Shown::Running);
        s.page_cards.cards.insert(key.clone(), Card { drawn: page.clone(), shown });
        changed = true;
    }
    place(s);
    changed |= hear(s);
    #[cfg(target_os = "macos")]
    if crate::browser_mac::is_attached()
        && let Some(host) = &s.page_cards.host
        && on_its_way(&crate::invariants::lock(host))
    {
        tx.wake_after(crate::browser_panel::BUSY);
    }
    let _ = tx;
    changed
}

#[cfg(test)]
#[path = "page_card_ui_tests.rs"]
mod tests;
