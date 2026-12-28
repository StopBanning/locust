//! FileViewer's isolated Page/Source surface (FileViewer.tsx:104–138, 157–184, 319–335).
use super::*;
use crate::browser::{Command, Host, Profile, Shared};
use crate::look::{controls::Look, icons};
use locust_core::browser_point::{BrowserPoint, PointAnswer};
use std::sync::{Arc, Mutex, mpsc};
use std::path::{Path, PathBuf};

const REGISTER: &str = "This page runs here, in a frame of its own: it cannot reach Locust, your files or your accounts.";
const POINT: &str = "Point at a part of the page to ask about it";
const STOP: &str = "Stop pointing";
const RELOAD: &str = "Reload the page";
const HINT: &str = "Click a part of the page to ask about it. Esc stops.";

#[derive(Clone, Debug, Eq, PartialEq)]
struct Owner {
    path: String,
    folder: PathBuf,
    conversation: Option<String>,
    workspace_hint: Option<PathBuf>,
}

// shell.css:21214–21234: the status floats over the frame, inset 16px on either side.
const HINT_SIDE_INSET: f32 = 16.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PointHint {
    pub rect: [f32; 4],
    pub words: String,
    pub horizontal: f32,
    pub vertical: f32,
    pub radius: f32,
    pub size: f32,
    pub ink: rune::Color,
    pub fill: rune::Color,
    pub edge: rune::Color,
    pub shadow: Option<rune::Shadow>,
    pub frosted: bool,
}

impl PointHint {
    /// The label as the window shows it, with everything in it this much larger than it was laid out.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn in_window(&self, zoom: f32) -> Self {
        if zoom == 1. { return self.clone(); }
        let mut paint = self.clone();
        paint.rect = crate::browser::in_window(self.rect, zoom);
        for length in [&mut paint.horizontal, &mut paint.vertical, &mut paint.radius, &mut paint.size] { *length *= zoom; }
        if let Some(shadow) = &mut paint.shadow {
            for length in [&mut shadow.x, &mut shadow.y, &mut shadow.blur] { *length *= zoom; }
        }
        paint
    }
}

#[derive(Default)]
pub(super) struct FilePage {
    // Separate from the Browser panel's host, sign-in profiles, IPC and tools.
    host: Option<Shared>,
    owner: Option<Owner>,
    tab: Option<u64>,
    picking: Option<mpsc::Receiver<PointAnswer>>,
    positioned_hint: Option<PointHint>,
    said: Option<String>,
    /// What this page put on the viewer's own refusal line, so that only its own words are taken off it again.
    told: Option<String>,
    #[cfg(target_os = "macos")]
    sync_pending: bool,
}

fn owner(s: &State) -> Option<Owner> {
    let (file, body) = s.file_view.as_ref()?;
    if body.is_err() || !locust_core::page_preview::is_page_path(Path::new(&file.path)) {
        return None;
    }
    let conversation = crate::composer_wiring::conversation_draft_key(s);
    if s.file_view_draft.as_ref().is_some_and(|held| conversation.as_ref() != Some(held)) {
        return None;
    }
    let workspace_hint = selected_conversation(s).and_then(|(t, _)| t.folder.as_deref()).map(PathBuf::from);
    Some(Owner {
        path: file.path.clone(),
        folder: reply_actions::viewer_folder(s)?,
        conversation,
        workspace_hint,
    })
}

fn available(s: &State) -> bool {
    cfg!(any(target_os = "macos", test))
        && !s.demo
        && locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "browser").is_none()
}

/// Says why a page is not shown, or what went wrong in one that is, on the viewer's refusal line under its heading.
/// App.tsx:2341–2343 swallows the reason and stays on the source; its words are the ones DocPreview.tsx:57,64 and
/// ReplyPage.tsx:38,70 do show, in `.lc-viewer__refusal`'s amber (shell.css:21690–21695).
fn tell(s: &mut State, why: String) {
    s.handed_file_refusal = Some(("file-reader".into(), why.clone()));
    s.file_view_page.told = Some(why);
}

fn untell(s: &mut State) {
    let Some(told) = s.file_view_page.told.take() else { return };
    if s.handed_file_refusal.as_ref().is_some_and(|(scope, said)| scope == "file-reader" && *said == told) {
        s.handed_file_refusal = None;
    }
}

/// Reads what the page's own host has to say. A page that cannot be shown gives way to its source, as Electron's viewer
/// does, with the reason above it; any smaller trouble is said over the page, which goes on running.
fn hear(s: &mut State) -> bool {
    let Some(place) = s.file_view_page.owner.clone().filter(|place| visible(s, place)) else { return false };
    let Some(host) = &s.file_view_page.host else { return false };
    let mut held = crate::invariants::lock(host);
    let failed = held.tabs.iter_mut().find(|t| Some(t.id) == s.file_view_page.tab).and_then(|t| t.failed.take());
    let said = held.error.take();
    drop(held);
    if failed.is_some() { select(s, &place, false); }
    let Some(why) = failed.or(said) else { return false };
    tell(s, why);
    true
}

pub(super) fn opened(s: &mut State) {
    close(s);
    if available(s) && let Some(place) = owner(s) {
        // App.tsx:2336–2341: when the host grants a local page address the current file opens running.
        let prior = s.file_view_page.host.as_ref().map_or(0, |host| crate::invariants::lock(host).next);
        let wake = crate::invariants::lock(&s.browser.host).wake_first_tab.clone();
        let mut fresh = Host { workspace: Some(place.folder.clone()), data_root: s.data.as_ref().map(|store| store.root().to_path_buf()), next: prior, wake_first_tab: wake, ..Default::default() };
        let absolute = crate::file_menu::rooted_path(&place.path, place.folder.to_str());
        let Ok(tab) = fresh.add(Profile(None)) else { return };
        if let Err(why) = fresh.open_page(tab, Path::new(&absolute), &place.folder) {
            tell(s, why);
            return;
        }
        let host = s.file_view_page.host.get_or_insert_with(|| Arc::new(Mutex::new(Host::default())));
        *crate::invariants::lock(host) = fresh;
        s.file_view_page.owner = Some(place);
        s.file_view_page.tab = Some(tab);
        #[cfg(target_os = "macos")]
        { s.file_view_page.sync_pending = true; }
    }
}

/// A retained file-viewer page from the copy must release its handle
/// too. Do not close the viewer for a different folder.
pub(super) fn close_copy_pages(s: &mut State, roots: &[PathBuf]) {
    let Some(host) = &s.file_view_page.host else { return };
    let closed = crate::invariants::lock(host).close_pages_in_roots(roots);
    if s.file_view_page.tab.is_some_and(|id| closed.contains(&id)) { close(s); }
}

pub(super) fn close(s: &mut State) {
    untell(s);
    if let Some(host) = &s.file_view_page.host {
        let mut host = crate::invariants::lock(host);
        if let Some(id) = s.file_view_page.tab.take() {
            host.close(id);
        }
        host.open = false;
        host.rect = [0.; 4];
        host.workspace = None;
        #[cfg(target_os = "macos")]
        { s.file_view_page.sync_pending = true; }
    }
    s.file_view_page.owner = None;
    s.file_view_page.positioned_hint = None;
    s.file_view_page.picking = None;
    s.file_view_page.said = None;
}

fn current(s: &State, expected: &Owner) -> bool {
    s.file_view_page.owner.as_ref() == Some(expected) && owner(s).as_ref() == Some(expected)
        && crate::pages::is(s, crate::pages::Page::Conversation)
}

fn visible(s: &State, expected: &Owner) -> bool {
    current(s, expected) && !reply_actions::history::showing(s)
}

fn select(s: &mut State, expected: &Owner, page: bool) {
    if !current(s, expected) || s.file_view_page.tab.is_some() == page { return; }
    let Some(host) = &s.file_view_page.host else { return };
    let mut host = crate::invariants::lock(host);
    let mut refused = None;
    if let Some(tab) = s.file_view_page.tab.take() {
        host.close(tab);
        host.rect = [0.; 4];
        host.open = false;
        host.workspace = None;
    } else if let Ok(tab) = host.add(Profile(None)) {
        host.workspace = Some(expected.folder.clone());
        let path = crate::file_menu::rooted_path(&expected.path, expected.folder.to_str());
        match host.open_page(tab, Path::new(&path), &expected.folder) {
            Ok(()) => s.file_view_page.tab = Some(tab),
            Err(why) => {
                host.close(tab);
                host.open = false;
                refused = Some(why);
            }
        }
    }
    drop(host);
    #[cfg(target_os = "macos")]
    { s.file_view_page.sync_pending = true; }
    s.file_view_page.positioned_hint = None;
    s.file_view_page.picking = None;
    if s.file_view_page.tab.is_some() {
        s.file_view_page.said = None;
        untell(s);
    }
    if let Some(why) = refused { tell(s, why); }
}

fn reload(s: &mut State, expected: &Owner) {
    if !current(s, expected) || s.file_view_page.tab.is_none() { return; }
    // FileViewer.tsx:180,329–331 remounts the frame at the original src, not at a descendant
    // page the person opened later. The current frame and any waiting pick go away with it.
    select(s, expected, false);
    select(s, expected, true);
}

fn command(s: &State, command: Command) -> bool {
    let Some(host) = &s.file_view_page.host else { return false };
    let mut host = crate::invariants::lock(host);
    let Some(tab) = host.tabs.iter_mut().find(|t| Some(t.id) == s.file_view_page.tab) else { return false };
    tab.commands.push_back(command);
    true
}

fn point(s: &mut State, expected: &Owner) {
    if !visible(s, expected) { return; }
    if s.file_view_page.picking.is_some() {
        command(s, Command::CancelPoint);
    } else {
        let (reply, answer) = mpsc::sync_channel(1);
        if command(s, Command::Point { reply }) {
            s.file_view_page.positioned_hint = None;
            s.file_view_page.said = None;
            s.file_view_page.picking = Some(answer);
        }
    }
}

fn page_quote(name: &str, point: &BrowserPoint) -> String {
    // shared/page-pick.ts:60–71 uses a fence longer than the longest backtick run, not the page's own fence.
    let mut shown = 0;
    let end = point.html().char_indices().find_map(|(offset, c)| {
        let next = shown + c.len_utf16();
        if next > locust_core::browser_point::MAX_POINTED_HTML { return Some(offset); }
        shown = next;
        None
    }).unwrap_or(point.html().len());
    let left = point.html_length().saturating_sub(shown);
    let html = point.html()[..end].replace("\r\n", "\n");
    let mut longest = 0;
    let mut count = 0;
    for c in html.bytes() {
        if c == b'`' { count += 1; longest = longest.max(count); } else { count = 0; }
    }
    let fence = "`".repeat((longest + 1).max(3));
    let mut quote = format!("> About this part of {name}: `{}`\n> {fence}html\n", point.selector().replace('`', "'"));
    for line in html.split('\n') {
        quote.push_str("> ");
        quote.push_str(line);
        quote.push('\n');
    }
    quote.push_str(&format!("> {fence}"));

    if left > 0 {
        quote.push_str(&format!("\n> ({left} more characters of its code not shown)"));
    }
    quote
}

pub(super) fn escape(s: &State, event: &KeyEvent) -> bool {
    matches!(event.key, Key::Escape)
        && s.file_view_page.picking.is_some()
        && s.file_view_page.owner.as_ref().is_some_and(|place| visible(s, place))
        && command(s, Command::CancelPoint)
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(place) = s.file_view_page.owner.as_ref() && !visible(s, place) {
        // Scope errors (a different folder/conversation or closed file) retire the ephemeral surface and all answers.
        // A temporarily occluded page (a different app tab or showing history) is hidden instead.
        if owner(s).as_ref() != Some(place) {
            close(s);
            changed = true;
        } else if s.file_view_page.picking.take().is_some() {
            s.file_view_page.positioned_hint = None;
            command(s, Command::CancelPoint);
            changed = true;
        }
    }
    let answer = s.file_view_page.picking.as_ref().and_then(|recv| match recv.try_recv() {
        Ok(answer) => Some(answer),
        Err(mpsc::TryRecvError::Disconnected) => Some(PointAnswer::Nothing),
        Err(mpsc::TryRecvError::Empty) => None,
    });
    if let Some(answer) = answer {
        s.file_view_page.positioned_hint = None;
        s.file_view_page.picking = None;
        if let Some(place) = s.file_view_page.owner.as_ref().filter(|place| visible(s, place)) {
            match answer {
                PointAnswer::Nothing => {}
                PointAnswer::Refused { message, .. } => s.file_view_page.said = Some(message),
                PointAnswer::Picked { point, png } => {
                    // App.tsx:11191–11201 and Composer.tsx:1367–1370: insert a quote in this same box, keep typed words,
                    // and add a possible screenshot, never dispatch it.
                    let quote = page_quote(&crate::file_menu::file_base_name(&place.path), &point);
                    let prior = if s.draft.text.trim().is_empty() { "" } else { &s.draft.text };
                    s.draft.replace_text(format!("{quote}\n\n{prior}"));
                    if let Some(png) = png && let Some(path) = crate::page_points_ui::keep_picture(s, "viewer-part", &png) {
                        s.attached.push(path);
                    }
                }
            }
        }
        changed = true;
    }
    #[cfg(target_os = "macos")]
    if let Some(host) = &s.file_view_page.host {
        if s.file_view_page.tab.is_some() || std::mem::take(&mut s.file_view_page.sync_pending) {
            let shown = s.file_view_page.owner.as_ref().is_some_and(|place| visible(s, place));
            { let mut host = crate::invariants::lock(host); host.occluded = !shown || crate::browser_panel::occluded(s); host.zoom = tx.view_zoom(); }
            match crate::browser_mac::sync_file_preview(host, s.file_view_page.positioned_hint.as_ref()) {
                Ok(moved) => changed |= moved,
                // A test has no window for a view to live in, and no page fails there for want of one.
                Err(why) if crate::browser_mac::is_attached() => {
                    if let Some(tab) = s.file_view_page.tab { crate::invariants::lock(host).cannot_show(tab, &why); }
                }
                Err(_) => {}
            }
            if shown {
                // The existing browser host cadence while a WebKit request or pointer action is live; never wakes an idle window.
                if let Some(tab) = crate::invariants::lock(host).tabs.first() && (tab.loading || !tab.commands.is_empty() || s.file_view_page.picking.is_some()) {
                    tx.wake_after(crate::browser_panel::BUSY);
                }
            }
        }
    }
    changed |= hear(s);
    let _ = tx;
    changed
}

fn tab_choice(l: &Look, key: &str, words: &str, checked: bool) -> El {
    // shell.css:21267–21269: scoped padding and caption size over the shared segmented radio states.
    let colors = if checked { l.c("text-primary") } else { l.c("text-muted") };
    let mut e = row().key(key.to_owned()).role("radio").checked(checked).label(words.to_owned()).focusable(true)
        .center().h(24.0).min_w(34.0).focus_ring(1.0, 0.0, l.c("focus-ring"))
        .px(l.t.px("space-3")).py(2.0).radius(crate::look::shape::SEGMENTED_CONTROL_CHOICE)
        .hover_group().cursor(rune::Cursor::Pointer)
        .child(text(words.to_owned()).font(rune::TextStyle { size: l.t.px("text-mono-caption"), weight: 500., ..type_::BODY })
            .color(colors).group_color(if checked { colors } else { l.c("text-secondary") }));
    if !checked { e = e.hover(l.c("hover-surface")); }
    if checked {
        e = e.fill(l.c("segment-thumb"));
        for shadow in l.t.shadows("segment-thumb-shadow") { e = e.box_shadow(shadow); }
    }
    crate::look::press::hover_fade(e, crate::look::press::Fade::SEGMENT)
}

pub(super) fn chrome(s: &State, l: &Look, head: El) -> El {
    let Some(place) = s.file_view_page.owner.as_ref().filter(|place| current(s, place)) else { return head };
    let running = s.file_view_page.tab.is_some();
    let tabs = crate::settings_panel::components::segmented(l, "file-reader/pagetabs", "Show the page or its source",
        [("file-reader/page", "Page", true), ("file-reader/source", "Source", false)].map(|(key, words, page)| {
            let place = place.clone();
            tab_choice(l, key, words, running == page).on_press_tx(move |s: &mut State, tx| {
                select(s, &place, page);
                tx.wake_after(Duration::ZERO);
            })
        }));
    let mut head = head.child(tabs);
    if running {
        let pointing = s.file_view_page.picking.is_some();
        let name = if pointing { STOP } else { POINT };
        let target = crate::browser_panel::viewer_action_active(l, &icons::TARGET, "file-reader/point", name, name, false, pointing);
        head = head.child(target.checked(pointing).on_press_tx({
            let place = place.clone();
            move |s: &mut State, tx| {
                let starting = s.file_view_page.picking.is_none();
                point(s, &place);
                if starting && s.file_view_page.picking.is_some() {
                    tx.focus_key("file-reader/frame");
                }
                tx.wake_after(Duration::ZERO);
            }
        })).child(crate::browser_panel::viewer_action(l, &icons::REFRESH, "file-reader/reload", RELOAD, RELOAD, false)
            .on_press_tx({
                let place = place.clone();
                move |s: &mut State, tx| {
                    reload(s, &place);
                    tx.wake_after(Duration::ZERO);
                }
            }));
    }
    head
}

/// FileViewer.tsx:363–370 and ColouredCode.tsx:30–46. The original file bytes
/// form a single preformatted surface; colouring never inserts prefixes or alters its width.
pub(super) fn source_body(l: &Look, source: &str) -> El {
    use rune_kit::syntax::{Highlighter, Paint, Syntax};
    thread_local! {
        static HTML: Highlighter = Highlighter::new(|_, code| rune_kit::syntax::html_source(code));
    }
    // codeColors.ts:98–99,158–160 measures the plain fallback in UTF-16 units.
    const MAX_COLOURED_CHARACTERS: usize = 60_000;
    let spans = if source.encode_utf16().take(MAX_COLOURED_CHARACTERS + 1).count() <= MAX_COLOURED_CHARACTERS {
        let highlights = HTML.with(|html| html.highlight(Some("html"), source));
        // shell.css:1544–1561 and the pinned HTML grammar in codeColors.ts:37,140–143.
        highlights.iter().filter_map(|(range, paint)| {
            let ink = match paint {
                Paint::Color(color) => *color,
                // The pinned HTML grammar leaves its brackets in the code's own ink.
                Paint::Kind(Syntax::Punctuation) => return None,
                Paint::Kind(kind) => crate::look::code_ink::code_ink(l.dark, *kind)?,
            };
            Some(rune::Span::new(range.start, range.end).color(ink))
        }).collect()
    } else {
        vec![]
    };
    // shell.css:21192–21197 gives the vertical viewer its inset. :21484–21491
    // gives only the pre its x-scroll, on the inherited pane ground.
    let code = rune::rich(source.to_owned(), spans).key("file-reader/html-source")
        .font(type_::REPLY_CODE).color(l.c("text-secondary")).no_wrap().selectable(true);
    // Chromium's pre keeps the final newline in the text but does not lay out an
    // extra blank row for it. Keep those bytes available to selection and copy.
    let code = if source.is_empty() || source.ends_with('\n') {
        code.h(source.lines().count() as f32 * type_::REPLY_CODE.line_px())
    } else { code };
    col().key("file-reader/code").w_full().grow(1.0).min_h(0.0)
        .padding(l.t.px("space-5")).scroll(ScrollSpec { stick_bottom: false })
        .child(col().key("file-reader/html-source-scroll").w_full().min_w(0.0).scroll_x().child(code))
}

pub(super) fn page_body(s: &State, l: &Look) -> Option<El> {
    let owner = s.file_view_page.owner.as_ref().filter(|place| current(s, place))?.clone();
    s.file_view_page.tab?;
    // FileViewer.tsx:319–335 and shell.css:21206–21234. The frame always fills the pane;
    // the hint is outside the flow and AppKit paints a non-hitting twin above its child web view.
    let hint = hint(s, l, &owner);
    Some(col().key("file-reader/pagewrap").w_full().grow(1.0).min_h(0.0).fill(rune::Color::WHITE)
        .child(col().key("file-reader/frame").label(format!("{}, running", crate::file_menu::file_base_name(&owner.path)))
            .focusable(s.file_view_page.picking.is_some())
            .w_full().grow(1.0).min_h(0.0)
            .on_layout_tx(move |s: &mut State, rect, tx| {
                if visible(s, &owner) && let Some(host) = &s.file_view_page.host {
                    let mut host = crate::invariants::lock(host);
                    if host.rect != rect {
                        host.rect = rect;
                        tx.wake_after(Duration::ZERO);
                    }
                }
            }))
        .children(hint))
}

fn hint(s: &State, l: &Look, owner: &Owner) -> Option<El> {
    let (words, ink) = s.file_view_page.picking.is_some().then_some((HINT, l.c("text-primary")))
        .or_else(|| s.file_view_page.said.as_deref().map(|said| (said, l.c("amber-text"))))?;
    let frosted = crate::window_glass::liquid(s);
    let paint = PointHint {
        rect: [0.; 4],
        words: words.to_owned(), ink,
        horizontal: l.t.px("space-4"),
        vertical: l.t.px("space-2"),
        radius: l.t.px("radius-control"),
        size: l.t.px("text-description"),
        fill: if frosted { crate::window_glass::liquid_float(l.dark) } else { l.c("bg-control") },
        edge: if frosted { crate::window_glass::liquid_washes(l.dark).2 } else { l.c("border-control") },
        frosted,
        shadow: l.t.shadows("shadow-pending").first().copied(),
    };
    let owner = owner.clone();
    // shell.css:21214–21234 gives the status no transition; the first refusal frame is already amber.
    let mut label = text(words.to_owned()).key("file-reader/pagehint").role("status").wrap()
        .motion(rune::Spring::NONE).transition(rune::Transition::none())
        .px(paint.horizontal).py(paint.vertical).radius(paint.radius)
        .border(1.0, paint.edge).fill(paint.fill).border_layout()
        .font((rune::TextStyle { size: paint.size, ..type_::BODY }).lh(paint.size * type_::LEADING)).color(paint.ink);
    if let Some(host) = &s.file_view_page.host {
        let width = crate::invariants::lock(host).rect[2];
        if width > 0. {
            // CSS's shrink-to-fit absolute width starts at left:50%, then translation centers the result.
            label = label.max_w((width * 0.5).min((width - 2. * HINT_SIDE_INSET).max(0.))).min_w(0.);
        }
    }
    if let Some(shadow) = paint.shadow {
        label = label.box_shadow(shadow);
    }
    let label = crate::window_glass::frosted_surface(s, l.dark, label).on_layout_tx(move |s: &mut State, rect, tx| {
        if !visible(s, &owner) { return; }
        // An absent hint, or an old queued layout decision, must not leave an AppKit overlay behind.
        let said_now = if s.file_view_page.picking.is_some() { Some(HINT) } else { s.file_view_page.said.as_deref() };
        if said_now != Some(paint.words.as_str()) { return; }
        let mut placed = paint.clone();
        placed.rect = rect;
        if s.file_view_page.positioned_hint.as_ref() != Some(&placed) {
            s.file_view_page.positioned_hint = Some(placed);
            tx.wake_after(Duration::ZERO);
        }
    });
    // The band comes and goes at once with its status: an element fades in over 0.2 s unless told not to.
    Some(row().key("file-reader/pagehint-band").transition(rune::Transition::none())
        .pin(Some(HINT_SIDE_INSET), Some(l.t.px("space-4")), Some(HINT_SIDE_INSET), None)
        .center().child(label))
}

pub(super) fn register() -> &'static str { REGISTER }

#[cfg(test)]
pub(super) fn test_host(s: &State) -> Option<&Shared> { s.file_view_page.host.as_ref() }

#[cfg(test)]
#[path = "file_view_page_tests.rs"]
mod tests;
