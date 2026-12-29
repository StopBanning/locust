//! A new web page, running in its turn's card (DocPreview.tsx:43-72 `PagePreview`): the FileViewer's isolated web view
//! (browser_mac.rs, core `page_preview::rules`), one for each card that shows, cut to the conversation's scroll.
//!
//! A web view is no part of what Rune draws: it lies over the window until it is taken away. So a page runs only while
//! the last build drew its card (`ViewMemo::drew_page`), in the conversation that is open, with part of it in sight.
//! Once it folds or the conversation changes, its view is let go, and it starts afresh when it is back. One that is only
//! scrolled away stays open, hidden, and comes back where it was: the last three do, and only while the files they were
//! made from are the same. (Electron's frame lives as long as its card is mounted, DocPreview.tsx:66-71.)
//!
//! A whole page written into a reply runs the same way, in the reply (ReplyPage.tsx; reply_page_ui.rs draws its frame).
//!
//! What opens over a page is under its view, so the view gives way there to a still picture of the page, drawn in the
//! card beneath it (core `page_still`). A picture is kept in memory, the newest one of each card, while its card is drawn.
use super::*;
use crate::browser::{Host, Place, Round, Profile, Shared};
use crate::look::controls::Look;
use locust_core::page_still::{self, Gives, Still, meets};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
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
    comparison: Option<crate::compare_view::PageOwner>,
}

/// A page's card, as a build drew it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Drawn {
    path: String,
    owner: Owner,
    /// A page a reply holds (ReplyPage.tsx): its own words, written to a folder of its own when it starts.
    html: Option<Arc<str>>,
}

#[cfg(test)]
impl Drawn {
    pub(crate) fn comparison(&self) -> Option<&crate::compare_view::PageOwner> { self.owner.comparison.as_ref() }
}

/// What stands where a page runs.
pub(super) enum Stage {
    /// The frame it runs in, and whether it has its address yet.
    Frame { frame: El, running: bool },
    Refused(String),
}

enum Shown {
    Running(u64),
    Refused(String),
}

struct Card {
    drawn: Drawn,
    shown: Shown,
    still: Still,
    /// The number of its first picture, taken once it has loaded.
    first: Option<u64>,
    /// Started again behind the picture it left, and until when that may stand there without its first paint.
    behind: Option<f64>,
    /// Since when it has been out of sight, once it had loaded.
    away: Option<f64>,
    /// Since when only its picture has been seen.
    covered: Option<f64>,
}

/// A card's picture, where the web view lands it and the card draws it.
#[derive(Default)]
pub(crate) struct Held {
    pixels: rune::Pixels,
    landed: AtomicU64,
}

impl Held {
    /// Picture number `number` has come, or could not be taken. One older than what is here is dropped.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))] // only a Mac takes pictures
    pub(crate) fn land(&self, number: u64, picture: Option<page_still::Picture>) {
        if number <= self.landed() { return; }
        if let Some(page_still::Picture { width, height, rgba }) = picture { self.pixels.set(width, height, rgba); }
        self.landed.store(number, Ordering::Relaxed);
    }
    fn landed(&self) -> u64 {
        self.landed.load(Ordering::Relaxed)
    }
    fn holds(&self) -> bool {
        self.pixels.size().0 > 0
    }
}

struct Kept {
    key: String,
    drawn: Drawn,
    held: Arc<Held>,
    /// The number of the newest picture asked for, when that was, and the page's size then.
    asked: u64,
    at: f64,
    size: [f32; 2],
}

impl Kept {
    /// Lets the picture go, and any still on its way.
    fn empty(&self) {
        self.held.landed.store(self.asked, Ordering::Relaxed);
        self.held.pixels.set(0, 0, Vec::new());
    }
}

/// What is open over the window, as the last build laid it out.
#[derive(Default)]
struct Over {
    /// Something over all of it, or something whose place is not known.
    whole: bool,
    parts: Vec<[f32; 4]>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Take {
    #[cfg_attr(test, allow(dead_code))]
    tab: u64,
    number: u64,
    held: Arc<Held>,
}

impl Card {
    /// Whether the last build drew this card, for the conversation and folder it was started in.
    fn stands(&self, key: &str, drawn: &BTreeMap<String, Drawn>, s: &State) -> bool {
        drawn.get(key) == Some(&self.drawn) && current(s, &self.drawn.owner)
    }
}

#[derive(Default)]
pub(super) struct PageCards {
    // Separate from the Browser panel's host and the FileViewer's: no sign-in profiles, IPC or tools.
    host: Option<Shared>,
    cards: BTreeMap<String, Card>,
    /// Where each drawn card's page was last laid out.
    rects: HashMap<String, [f32; 4]>,
    kept: RefCell<Vec<Kept>>,
    over: RefCell<Over>,
    /// Lets a test draw what a Mac draws: no web view is made in one.
    #[cfg(test)]
    pub here: bool,
    /// Lets a test stand in for the web view's pictures: what was asked for, to land by hand.
    #[cfg(test)]
    takes: Option<Vec<Take>>,
}

impl PageCards {
    #[cfg(test)]
    pub(super) fn host(&self) -> Option<&Shared> {
        self.host.as_ref()
    }
    fn runs(&self, tab: u64) -> bool {
        self.host.as_ref().is_some_and(|host| crate::invariants::lock(host).tabs.iter().any(|t| t.id == tab))
    }
    /// Where the picture of the card at `key` is drawn from, empty until there is one.
    fn held(&self, key: &str, drawn: &Drawn) -> Arc<Held> {
        let mut kept = self.kept.borrow_mut();
        if let Some(one) = kept.iter().find(|one| one.key == key && one.drawn == *drawn) { return one.held.clone(); }
        let held = Arc::new(Held::default());
        kept.push(Kept { key: key.to_owned(), drawn: drawn.clone(), held: held.clone(), asked: 0, at: 0.0, size: [0.0; 2] });
        held
    }
    /// Whether the page in `tab` has something to picture: it has loaded, in a view.
    fn pictured(&self, tab: u64) -> bool {
        #[cfg(test)]
        let views = self.takes.is_some();
        #[cfg(all(not(test), target_os = "macos"))]
        let views = crate::browser_mac::is_attached();
        #[cfg(all(not(test), not(target_os = "macos")))]
        let views = false;
        views && self.host.as_ref().is_some_and(|host| {
            crate::invariants::lock(host).tabs.iter().any(|t| t.id == tab && !t.loading && t.commands.is_empty() && !t.url.is_empty())
        })
    }
}

/// Seconds since the first page was looked at.
#[cfg(not(test))]
fn clock() -> f64 {
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed().as_secs_f64()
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
        comparison: None,
    })
}

fn current(s: &State, drawn: &Owner) -> bool {
    match &drawn.comparison {
        Some(comparison) => comparison.current(s),
        None => owner(s).as_ref() == Some(drawn),
    }
}

pub(super) fn comparison_here(s: &State) -> bool {
    here(s) && crate::pages::is(s, crate::pages::Page::Compare)
}

/// CompareView.tsx:431–434; shell.css:15040–15049. Same isolated host and
/// still-picture lifecycle as the thread, but its own exact recorded owner.
pub(super) fn comparison_page(s: &State, l: &Look, key: &str, name: &str, path: &str, comparison: crate::compare_view::PageOwner) -> Option<El> {
    if !comparison_here(s) || !comparison.current(s) { return None; }
    let owner = Owner { conversation: comparison.mission().to_owned(), folder: None, comparison: Some(comparison) };
    let wait = |words: &str| text(words.to_owned()).key(format!("{key}/framewait")).font(l.ty.body).color(l.c("text-muted"))
        .w_full().padding(l.t.px("space-5")).wrap_anywhere();
    let mut card = col().key(format!("{key}/page")).role("region").label(format!("The page {name} made, running"))
        .w_full().min_w(0.0).border(1.0, l.c("border-card")).border_layout().radius(l.t.px("radius-card")).clip_rounded(l.t.px("radius-card"));
    match stage_owned(s, key, Drawn { path: path.to_owned(), owner, html: None }, &wait)? {
        Stage::Refused(why) => card = card.child(wait(&why)),
        Stage::Frame { frame, .. } => card = card.child(col().w_full().h(420.0).child(frame)),
    }
    Some(card)
}

/// The card's page: the frame it runs in, or the line that stands there instead. None where no page can run in its card:
/// off a Mac, and in a transcript that is not the open conversation.
pub(super) fn page(s: &State, l: &Look, key: &str, name: &str, path: &str) -> Option<El> {
    // `.lc-docpreview__framewait` (shell.css:21260-21265): padded 12, 13 muted.
    let wait = |words: &str| text(words.to_owned()).key(format!("{key}/framewait")).font(l.ty.body).color(l.c("text-muted"))
        .w_full().padding(l.t.px("space-5")).wrap_anywhere();
    match stage(s, key, path, None, wait)? {
        Stage::Refused(why) => Some(col().key(format!("{key}/page")).w_full().child(wait(&why))),
        Stage::Frame { frame, .. } => Some(col().key(format!("{key}/page")).role("region").label(format!("{name}, running"))
            .w_full().h(FRAME_H)
            .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-card")).border_layout()
            .child(frame)),
    }
}

/// Whether a page a reply holds can run in the reply itself: on a Mac, in the open conversation.
pub(super) fn runs_in_replies(s: &State) -> bool {
    here(s) && owner(s).is_some()
}

/// Where the page at `path`, or the one whose words are `html`, runs: a frame that fills what it is put in, `wait`'s line
/// in it until the page has its address. None as for [`page`].
pub(super) fn stage(s: &State, key: &str, path: &str, html: Option<Arc<str>>, wait: impl Fn(&str) -> El) -> Option<Stage> {
    if !here(s) { return None; }
    stage_owned(s, key, Drawn { path: path.to_owned(), owner: owner(s)?, html }, wait)
}

fn stage_owned(s: &State, key: &str, drawn: Drawn, wait: impl Fn(&str) -> El) -> Option<Stage> {
    if !s.view_memo.drew_page(key, || Some(drawn.clone())) { return None; }
    let held = s.page_cards.held(key, &drawn);
    let running = match s.page_cards.cards.get(key).filter(|card| card.drawn == drawn).map(|card| &card.shown) {
        Some(Shown::Refused(why)) => return Some(Stage::Refused(why.clone())),
        shown => shown.is_some(),
    };
    let mut frame = col().key(format!("{key}/frame")).w_full().grow(1.0).min_h(0.0);
    frame = if running || held.holds() {
        frame.fill(rune::Color::WHITE)
    } else {
        // At the frame's height from the start, so that a page let go and started again moves nothing in the scroll.
        frame.child(wait(OPENING))
    };
    // Under the web view for as long as there is one, so that it only ever has to go, or come back.
    let frame = frame.child(el().key(format!("{key}/still")).absolute(0.0, 0.0).w_full().h_full().pixels(&held.pixels).a11y_hidden());
    let at = key.to_owned();
    let layout = move |s: &mut State, rect, tx: &mut Tx| {
        let moved = s.page_cards.rects.insert(at.clone(), rect) != Some(rect);
        let settled = s.page_cards.cards.get(&at).is_some_and(|card| match card.shown {
            Shown::Running(tab) => s.page_cards.runs(tab),
            Shown::Refused(_) => true,
        });
        if follow_zoom(s, tx) || moved || !settled {
            // The view goes along now; whether it still shows is the poll's to say.
            place(s);
            tx.wake_after(Duration::ZERO);
        }
        tx.live_only();
    };
    // Scroll layout is delivered during the glide, and on the first
    // layout when a previously running cell gains its page. Compare adds
    // the live body shift when placing the stage, rather than waiting
    // until a drawn-layout spring has settled.
    let frame = frame.on_layout_tx(layout);
    Some(Stage::Frame { frame, running })
}

/// Starts the page in the card at `key` again, at the address it has (ReplyPage.tsx's Reload gives its frame a new run).
pub(super) fn again(s: &mut State, key: &str) {
    let Some(Shown::Running(tab)) = s.page_cards.cards.get(key).map(|card| &card.shown) else { return };
    let Some(host) = &s.page_cards.host else { return };
    if let Some(tab) = crate::invariants::lock(host).tabs.iter_mut().find(|t| t.id == *tab)
        && !matches!(tab.commands.back(), Some(crate::browser::Command::Load(_) | crate::browser::Command::Reload))
    {
        tab.commands.push_back(crate::browser::Command::Reload);
    }
}

/// The part of the window a page may be seen through: the conversation's scroll, less the strip at its end where the way
/// back down or "Ask about this" stands, which a web view would cover.
fn viewport(s: &State, owner: &Owner) -> [f32; 4] {
    if !current(s, owner) { return [0.0; 4]; }
    match &owner.comparison {
        Some(_) => crate::compare_view::page_viewport(s),
        None => s.prompt_rail.viewport_rect,
    }
}

fn through(s: &State, owner: &Owner) -> [f32; 4] {
    if owner.comparison.is_some() { return viewport(s, owner); }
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

/// The part of the window where the page in this card, or its picture, shows.
fn page_rect(s: &State, key: &str, owner: &Owner) -> Option<[f32; 4]> {
    let mut rect = *s.page_cards.rects.get(key)?;
    if let Some(comparison) = &owner.comparison { rect[1] += comparison.body_shift(s); }
    Some(rect)
}

fn seen(s: &State, key: &str, owner: &Owner) -> Option<[f32; 4]> {
    let place = Place { rect: page_rect(s, key, owner)?, through: viewport(s, owner), ..Default::default() };
    place.cut().map(|(seen, _)| seen)
}

/// A dialog is open: each is on a scrim over the whole window. The Browser panel's page gives way to them too.
pub(super) fn dialog_open(s: &State, p: &Palette) -> bool {
    s.palette_open || s.usage_panel.open || s.keyboard_sheet.open || s.save_record.open || s.import_dialog.open
        || s.scout.invite_open || s.feedback_dialog.open || s.group_settings.open || s.quit_guard.open
        || s.people_panel.share_card_open || s.tune_card.is_some() || s.cloud_computer.setup.is_some()
        || crate::setup_card::layer(s, p).is_some()
        || crate::home_panel::splash_shown(s)
        || crate::routines_panel::dialog_layer(s, p).is_some()
        || crate::people_panel::teammate_dialog(s, p).is_some()
}

/// What is open over the window, where it lies by `rect_of`. A web view would lie over it, so the pages it meets give way
/// until it closes. A new menu, card or dialog that can reach over the conversation belongs in one of these lists; one
/// whose place is not known counts as over all of it.
fn over(s: &State, rect_of: impl Fn(&str) -> Option<[f32; 4]>) -> Over {
    let p = Palette::new(s.appearance.unwrap_or(true));
    let mut over = Over { whole: dialog_open(s, &p), parts: Vec::new() };
    if over.whole { return over; }
    let menu = crate::context_menu::panel_key(s);
    let sub = s.row_menu.as_ref().and_then(|menu| menu.sub_key());
    let note = crate::voice_panel::mic_notice_key(s);
    let room = crate::pages::is(s, crate::pages::Page::Rooms);
    let task = s.rooms.open_task_menu.as_ref().filter(|_| room).map(|task| format!("room-task-menu-{task}"));
    let open: [(bool, &[&str]); 17] = [
        // The composer's menus, and the cards over its chips.
        (s.model_menu.is_some(), &["model-picker"]),
        (s.mode_menu, &[if crate::compare_view::comparing(s) { "comparison-mode-menu" } else { "mode-menu" }]),
        (crate::compare_view::pick_place(s).is_some(), &["compare-model-picker"]),
        (crate::compare_view::comparison_effort_menu(s, &Look::of(&p)).is_some(), &["compare-effort-menu"]),
        // It has no size of its own: its two droplets and their words float off its corner.
        (s.plus_menu, &["plus-attach", "plus-folder", "plus-attach-words", "plus-folder-words"]),
        (s.reference_menu, &["folder-menu"]),
        (s.compare.mode_menu, &["compare-mode-menu"]),
        (s.chip_hover && s.model_menu.is_none() && !s.usage_readings.is_empty(), &["model-chip-card"]),
        (crate::runtime_commands_ui::menu(s, &p).is_some(), &["context-ring-menu"]),
        (note.is_some(), &[note.unwrap_or_default()]),
        // A room's.
        (room && s.rooms.menu_open, &["room-menu"]),
        (task.is_some(), &[task.as_deref().unwrap_or_default()]),
        // The window's.
        (s.find_open && crate::pages::is(s, crate::pages::Page::Conversation), &["find-box"]),
        (crate::context_menu::is_open(s), &[menu.as_str()]),
        (sub.is_some(), &[sub.as_deref().unwrap_or_default()]),
        (s.rail_open.is_some(), &["rail-flyout"]),
        (s.prompt_rail.hovered.is_some(), &["prompt-rail-tip"]),
    ];
    // Their shadow is part of them: as far as half its blur, past which there is little left to see.
    let shadow = Look::new(s.appearance.unwrap_or(true)).t.shadows("shadow-menu")[0];
    let reach = shadow.blur / 2.0;
    for key in open.iter().filter(|(open, _)| *open).flat_map(|(_, keys)| keys.iter()) {
        match rect_of(key) {
            Some([x, y, w, h]) if w > 0.0 && h > 0.0 => {
                let up = (reach - shadow.y).max(0.0);
                over.parts.push([x - reach, y - up, w + 2.0 * reach, h + up + reach + shadow.y]);
            }
            _ => over.whole = true,
        }
    }
    over
}

/// The places [`over`] finds, or None when it takes the whole window.
#[cfg(test)]
pub(super) fn covered_by(s: &State, rect_of: impl Fn(&str) -> Option<[f32; 4]>) -> Option<Vec<[f32; 4]>> {
    let over = over(s, rect_of);
    (!over.whole).then_some(over.parts)
}

/// How much of its page the card at `key` gives up to what lies over it, or to the picture it starts again behind.
fn wanted(s: &State, key: &str, card: &Card, now: f64) -> Gives {
    if card.behind.is_some_and(|until| now < until) && !card.first.is_some_and(|first| s.page_cards.held(key, &card.drawn).landed() >= first) {
        return Gives::All;
    }
    // Out of sight it is pictured as it was left, then hidden.
    let Some(seen) = seen(s, key, &card.drawn.owner) else { return Gives::All };
    let over = s.page_cards.over.borrow();
    if over.whole || over.parts.iter().any(|part| meets(*part, seen)) {
        Gives::All
    } else if meets(seen, through(s, &card.drawn.owner)) && seen[1] + seen[3] <= through(s, &card.drawn.owner)[1] + through(s, &card.drawn.owner)[3] {
        Gives::Nothing
    } else {
        Gives::Strip
    }
}

/// The organization's own word against running a page.
fn refused() -> Option<String> {
    locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "browser")
}

fn start(s: &mut State, drawn: &Drawn) -> Result<u64, String> {
    if let Some(why) = refused() { return Err(why); }
    // A reply's page is in a folder of its own, outside every project (reply_page.rs): it needs none from the conversation.
    let (absolute, folder) = match &drawn.html {
        Some(html) => crate::reply_page_ui::written(s, html).ok_or(crate::reply_page_ui::NOT_OPENED)?,
        None if drawn.owner.comparison.is_some() => drawn.owner.comparison.as_ref().unwrap().open_target(s, &drawn.path)?,
        None => {
            let folder = drawn.owner.folder.clone().ok_or(NO_FOLDER)?;
            (PathBuf::from(crate::file_menu::rooted_path(&drawn.path, folder.to_str())), folder)
        }
    };
    let wake = crate::invariants::lock(&s.browser.host).wake_first_tab.clone();
    let data_root = s.data.as_ref().map(|store| store.root().to_path_buf());
    let host = s.page_cards.host.get_or_insert_with(|| Arc::new(Mutex::new(Host { places: Some(HashMap::new()), ..Default::default() })));
    let mut host = crate::invariants::lock(host);
    host.wake_first_tab = wake;
    host.data_root = data_root;
    let tab = host.add(Profile(None))?;
    let opened = host.open_page(tab, &absolute, &folder);
    if opened.is_err() { host.close(tab); }
    opened.map(|()| tab)
}

/// Drop only mounted cards whose exact copy directory is being retired.
pub(super) fn close_copy_pages(s: &mut State, roots: &[PathBuf]) {
    let Some(host) = &s.page_cards.host else { return };
    let closed = crate::invariants::lock(host).close_pages_in_roots(roots);
    let keys: Vec<_> = s.page_cards.cards.iter().filter_map(|(key, card)| {
        matches!(card.shown, Shown::Running(tab) if closed.contains(&tab)).then_some(key.clone())
    }).collect();
    for key in keys { let_go(s, &key); }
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
        // Out of sight there is nobody to tell, and the line is shorter than the page: it is tried again once it is back.
        if card.away.is_none() { card.shown = Shown::Refused(why); }
        changed = true;
    }
    if let Some(said) = said {
        s.status = said;
        s.status_tone = StatusTone::Amber;
        changed = true;
    }
    changed
}

/// Whether the page is hidden, WebKit's `setHidden`: its picture is up, as the page now is, and it is out of sight or has
/// been covered for a while. One that is back in sight stays so until `poll` has seen whether its files have changed.
fn rests(s: &State, key: &str, card: &Card, now: f64) -> bool {
    let kept = s.page_cards.kept.borrow();
    let Some(one) = kept.iter().find(|one| one.key == key && one.drawn == card.drawn) else { return false };
    let pictured = card.first.is_some() && one.held.landed() >= one.asked
        && s.page_cards.rects.get(key).is_some_and(|r| [r[2], r[3]] == one.size);
    pictured && card.still.gives == Gives::All && (card.away.is_some() || card.covered.is_some_and(|since| now - since >= page_still::REST_AFTER))
}

/// The corners the page's card cuts it to: all of them in a comparison's cell (shell.css:15040-15044), the lower two
/// under the bar of a page written in a reply (:23131-23137), none in a turn's card, where the page has a line and a foot
/// below it.
fn round(drawn: &Drawn) -> Round {
    let (top, bottom) = (drawn.owner.comparison.is_some(), drawn.owner.comparison.is_some() || drawn.html.is_some());
    if !bottom { return Round::default(); }
    // Inside the card's line.
    let radius = crate::look::controls::Look::new(true).t.px("radius-card") - 1.0;
    Round { radius, top, bottom }
}

/// The window's contents were made larger or smaller: whether the pages have yet to follow. A picture taken at the other
/// size shows the page laid out for another width.
fn follow_zoom(s: &mut State, tx: &Tx) -> bool {
    let zoom = tx.view_zoom();
    let Some(host) = &s.page_cards.host else { return false };
    if std::mem::replace(&mut crate::invariants::lock(host).zoom, zoom) == zoom { return false; }
    for one in s.page_cards.kept.get_mut() { one.size = [0.0; 2]; }
    true
}

/// Puts each running page where its card is now, less what it gives up.
pub(super) fn place(s: &State) {
    let Some(host) = s.page_cards.host.clone() else { return };
    let now = clock();
    let places = s.page_cards.cards.iter().filter_map(|(key, card)| {
        let Shown::Running(tab) = card.shown else { return None };
        if !current(s, &card.drawn.owner) { return None; }
        let whole = viewport(s, &card.drawn.owner);
        let wanted = wanted(s, key, card, now);
        // With no place of its own, a page is hidden (browser_mac.rs `sync_in`).
        if (wanted == Gives::All || card.away.is_some()) && rests(s, key, card, now) { return None; }
        let through = match card.still.now(wanted, s.page_cards.pictured(tab)) {
            Gives::Nothing => whole,
            Gives::Strip => through(s, &card.drawn.owner),
            Gives::All => [whole[0], whole[1], 0.0, 0.0],
        };
        Some((tab, Place { rect: page_rect(s, key, &card.drawn.owner)?, through, round: round(&card.drawn) }))
    }).collect();
    crate::invariants::lock(&host).places = Some(places);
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
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn on_its_way(host: &Host) -> bool {
    host.tabs.iter().any(|t| t.loading || !t.commands.is_empty() || t.failed.is_some())
}

/// The window was drawn anew, and `rect_of` says where a build laid out an element. A web view is not taken away with its
/// card, and no frame need follow this one, so a page whose card is gone is closed here. One that something now covers
/// gives way, at once where it has no picture to give way to; else the next frame sees to that.
pub(super) fn built(s: &State, rect_of: impl Fn(&str) -> Option<[f32; 4]>) {
    if s.page_cards.cards.is_empty() && s.page_cards.kept.borrow().is_empty() { return; }
    *s.page_cards.over.borrow_mut() = over(s, rect_of);
    let drawn = s.view_memo.drawn_pages();
    let mut wake = None;
    if let Some(host) = &s.page_cards.host {
        let mut host = crate::invariants::lock(host);
        for (key, card) in &s.page_cards.cards {
            if let Shown::Running(tab) = card.shown && !card.stands(key, &drawn, s) { host.close(tab); }
        }
        wake = host.wake_first_tab.clone();
    }
    place(s);
    let now = clock();
    let due = to_look_at(s, now)
        || s.page_cards.kept.borrow().iter().any(|one| drawn.get(&one.key) != Some(&one.drawn));
    if due && let Some(wake) = wake { wake(); }
}

/// Whether a page has something to picture that `look` has not seen to: it has just loaded, or has to give way.
fn to_look_at(s: &State, now: f64) -> bool {
    s.page_cards.cards.iter().any(|(key, card)| {
        matches!(card.shown, Shown::Running(tab) if s.page_cards.pictured(tab)) && (card.first.is_none() || card.still.due(wanted(s, key, card, now)))
    })
}

/// The pictures: which are to be taken, and how much each page gives up now that some have come. Says how long until the
/// next look, where nothing else brings one.
fn look(s: &mut State, now: f64) -> (Vec<Take>, Option<f64>) {
    let (mut takes, mut soonest) = (Vec::new(), None::<f64>);
    let mut soon = |wait: f64| soonest = Some(soonest.map_or(wait, |s| s.min(wait)));
    let each: Vec<_> = s.page_cards.cards.iter().filter_map(|(key, card)| {
        let Shown::Running(tab) = card.shown else { return None };
        Some((key.clone(), tab, wanted(s, key, card, now), s.page_cards.pictured(tab)))
    }).collect();
    let PageCards { host, cards, kept, rects, .. } = &mut s.page_cards;
    let Some(host) = host else { return (takes, None) };
    let mut host = crate::invariants::lock(host);
    let kept = kept.get_mut();
    for (key, id, wanted, pictured) in each {
        let (Some(card), Some(tab)) = (cards.get_mut(&key), host.tabs.iter_mut().find(|t| t.id == id)) else { continue };
        let Some(one) = kept.iter_mut().find(|one| one.key == key && one.drawn == card.drawn) else { continue };
        let landed = one.held.landed();
        let mut take = card.still.step(wanted, pictured, one.asked + 1, landed, now);
        if pictured && card.first.is_none() {
            card.first = Some(one.asked + 1);
            take = true;
        }
        let size = rects.get(&key).map_or(one.size, |r| [r[2], r[3]]);
        // The strip is seen beside the page it is a picture of, so it follows the page's scroll; and a window made wider
        // under a dialog is not to stretch what is behind it.
        tab.watched = pictured && wanted == Gives::Strip;
        let stale = tab.scrolled || (pictured && card.still.gives != Gives::Nothing && size != one.size);
        if stale && landed >= one.asked {
            let rest = one.at + page_still::AGAIN - now;
            if rest <= 0.0 { take = true; } else { soon(rest); }
        }
        if !tab.watched || take { tab.scrolled = false; }
        if take {
            (one.asked, one.at, one.size) = (one.asked + 1, now, size);
            takes.push(Take { tab: id, number: one.asked, held: one.held.clone() });
        }
        card.covered = (card.still.gives == Gives::All).then(|| card.covered.unwrap_or(now));
        if let Some(rest) = card.covered.map(|since| since + page_still::REST_AFTER - now).filter(|rest| *rest > 0.0) { soon(rest); }
        if let Some(wait) = card.still.wait(landed, now) { soon(wait); }
        if let Some(until) = card.behind.filter(|_| card.still.gives == Gives::All) && until > now { soon(until - now); }
    }
    // The newest few: a page out of sight goes back to the white ground, and one that is seen in its picture keeps it.
    let mut held: Vec<&Kept> = kept.iter().filter(|one| one.held.holds()).collect();
    held.sort_by(|a, b| b.at.total_cmp(&a.at));
    for one in held.iter().skip(page_still::MOST_PICTURES) {
        if cards.get(&one.key).is_none_or(|card| card.still == Still::default()) { one.empty(); }
    }
    (takes, soonest)
}

/// Notes which pages have gone out of sight and which are back. Says which are to be closed: one whose process has ended;
/// one that comes back to files that have changed, or to a refusal, so that it is started, or not, as a new one is; and
/// the one unused the longest once there are too many.
fn away(s: &mut State, now: f64) -> Vec<String> {
    let sight: Vec<(String, bool)> = s.page_cards.cards.iter().map(|(key, card)| (key.clone(), seen(s, key, &card.drawn.owner).is_some())).collect();
    let PageCards { host: Some(host), cards, .. } = &mut s.page_cards else { return Vec::new() };
    let host = crate::invariants::lock(host);
    let (mut close, mut out) = (Vec::new(), Vec::new());
    for (key, in_sight) in sight {
        let Some(card) = cards.get_mut(&key) else { continue };
        let Shown::Running(tab) = card.shown else { continue };
        if host.tabs.iter().any(|t| t.id == tab && t.lost) {
            close.push(key);
        } else if !in_sight {
            out.push((*card.away.get_or_insert(now), key));
        } else if card.away.take().is_some() && (refused().is_some() || host.page_changed(tab)) {
            close.push(key);
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    close.extend(out.into_iter().skip(page_still::MOST_AWAY).map(|(_, key)| key));
    close
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let drawn = s.view_memo.drawn_pages();
    if drawn.is_empty() && s.page_cards.cards.is_empty() && s.page_cards.kept.get_mut().is_empty() {
        return false;
    }
    // A card whose place in the layout stays the same is told of no new one, but the window shows it elsewhere: `place`,
    // below, puts it there.
    follow_zoom(s, tx);
    s.page_cards.rects.retain(|key, _| drawn.contains_key(key));
    s.page_cards.kept.get_mut().retain(|one| drawn.get(&one.key) == Some(&one.drawn));
    let (mut changed, now) = (false, clock());
    let leaving = away(s, now);
    let gone: Vec<String> = s.page_cards.cards.iter().filter(|(key, card)| {
        // A refusal stays while its card does: it is shorter than the frame, and taking it away would move the scroll.
        !card.stands(key, &drawn, s) || match card.shown {
            // Closed by `built` while its card was away; or out of sight before it had loaded, with nothing to come back to.
            Shown::Running(tab) => !s.page_cards.runs(tab) || leaving.contains(key) || (card.first.is_none() && seen(s, key, &card.drawn.owner).is_none()),
            Shown::Refused(_) => false,
        }
    }).map(|(key, _)| key.clone()).collect();
    for key in &gone {
        let_go(s, key);
        changed = true;
    }
    for (key, page) in &drawn {
        if !current(s, &page.owner) || s.page_cards.cards.contains_key(key) || seen(s, key, &page.owner).is_none() { continue; }
        let shown = start(s, page).map_or_else(Shown::Refused, Shown::Running);
        let behind = s.page_cards.held(key, page).holds().then(|| now + page_still::START_PATIENCE);
        let still = if behind.is_some() { Still::behind() } else { Still::default() };
        s.page_cards.cards.insert(key.clone(), Card { drawn: page.clone(), shown, still, first: None, behind, away: None, covered: None });
        changed = true;
    }
    let (takes, soonest) = look(s, now);
    place(s);
    // Once each view is where it belongs, and with its host let go.
    for one in takes { take(s, one); }
    // `place` is what hears that a page has loaded, and nothing else need bring the next look.
    if to_look_at(s, now) { tx.wake_after(Duration::ZERO); }
    if let Some(wait) = soonest { tx.wake_after(Duration::from_secs_f64(wait)); }
    changed |= hear(s);
    #[cfg(target_os = "macos")]
    if crate::browser_mac::is_attached()
        && let Some(host) = &s.page_cards.host
        && on_its_way(&crate::invariants::lock(host))
    {
        tx.wake_after(crate::browser_panel::BUSY);
    }
    changed
}

fn take(s: &mut State, one: Take) {
    #[cfg(test)]
    if let Some(takes) = &mut s.page_cards.takes { takes.push(one); }
    #[cfg(all(not(test), target_os = "macos"))]
    {
        let wake = s.page_cards.host.as_ref().and_then(|host| crate::invariants::lock(host).wake_first_tab.clone());
        crate::browser_mac::picture_card(one.tab, one.number, one.held, wake);
    }
    // No view, so no picture is ever asked for.
    #[cfg(all(not(test), not(target_os = "macos")))]
    let _ = (s, one);
}

#[cfg(test)]
thread_local! { static CLOCK: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) }; }
#[cfg(test)]
fn clock() -> f64 { CLOCK.get() }

#[cfg(test)]
#[path = "page_card_ui_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "page_still_ui_tests.rs"]
mod still_tests;
