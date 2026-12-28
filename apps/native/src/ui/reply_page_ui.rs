//! A whole web page in a reply, running (Electron `ReplyPage.tsx`, 0.553): framed, with its code a tab away and a Reload
//! to start it again. It runs as a new page in its turn's card does (page_card_ui.rs), from a folder of its own.
//!
//! Where no page can run inside the window (off a Mac, or beside the conversation), the code stays a code block with
//! "Open the page", which runs it in the browser panel.

use super::*;
use locust_core::reply_page::{REPLY_PAGES_FOLDER, is_whole_page, write_reply_page};

pub(super) const OPEN_THE_PAGE: &str = "Open the page";
/// ReplyPage.tsx:45, in a frame that has the tab it names.
pub(super) const NOT_OPENED: &str = "This page could not be opened. Its code is in the Code tab.";
const NOT_OPENED_BESIDE: &str = "This page could not be opened. Its code is in the reply.";
const PAGE_TAB: &str = "Page";
const CODE_TAB: &str = "Code";
const LIVE: &str = "Live · try it";
const RELOAD: &str = "Reload";

/// The page with these words on disk, and the folder that holds only it.
pub(super) fn written(s: &State, html: &str) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let path = write_reply_page(html, &s.data.as_ref()?.root().join(REPLY_PAGES_FOLDER))?;
    let folder = path.parent()?.to_path_buf();
    Some((path, folder))
}

/// A page's frame, drawn before the Markdown around it, which hands over only the block it stands in for.
pub(super) struct ReplyStage {
    source: Arc<str>,
    key: String,
    bar: El,
    /// The page itself; None while its Code tab is the chosen one.
    page: Option<El>,
    palette: Palette,
}
pub(super) type Stages = std::collections::HashMap<usize, ReplyStage>;

/// The frames of the whole pages in a reply, by their code block's place in it; none where no page can run in a reply.
pub(super) fn stages(s: &State, prepared: &str, p: &Palette) -> Stages {
    // A whole page opens with a tag (`is_whole_page`).
    if !prepared.contains('<') || !crate::page_card_ui::runs_in_replies(s) { return Default::default(); }
    crate::diagram::framed_code(prepared, |code| is_whole_page(code, None)).into_iter()
        .filter_map(|(index, code)| Some((index, stage(s, code, p)?))).collect()
}

/// ReplyPage.tsx:51-93 and shell.css:23131-23210: the bar with its two tabs, then the page on its stage.
fn stage(s: &State, source: Arc<str>, p: &Palette) -> Option<ReplyStage> {
    use crate::page_card_ui::Stage;
    let l = crate::look::controls::Look::of(p);
    let hash = crate::reply_actions::body_key(&source);
    let key = format!("reply-page/{hash:x}/{}", s.view_memo.nth_reply_page(hash));
    let on_code = s.reply_page_code.contains(&key);
    let words = crate::reply_figure::words(&l);
    let tab = |name: &'static str, code: bool| {
        let page = key.clone();
        crate::reply_figure::tab(&l, format!("{key}/tab-{name}"), name, code == on_code, move |s: &mut State, _: &mut Tx| {
            if code { s.reply_page_code.insert(page.clone()); } else { s.reply_page_code.remove(&page); }
        })
    };
    let mut bar = crate::reply_figure::bar(&l, format!("{key}/bar")).child(
        crate::reply_figure::track(&l, format!("{key}/tabs"), "Show the page or its code")
            .child(tab(PAGE_TAB, false)).child(tab(CODE_TAB, true)),
    ).child(rune::spacer());
    let page = if on_code {
        // Native's own: a code block's Copy, in the bar where nothing can lie under it.
        bar = bar.child(crate::reply_actions::copy_code_button(s, &source, "the page's code", p).key(format!("{key}/copy")));
        None
    } else {
        // `.lc-replypage__wait`: a paragraph of the reply, 24 above and below, 14 at its sides.
        let prose = type_::prose(&s.settings_panel.settings.reply_size);
        let wait = |words: &str| text(words.to_owned()).key(format!("{key}/framewait")).font(prose).color(l.c("text-muted"))
            .w_full().px(14.0).py(24.0).wrap_anywhere();
        Some(match crate::page_card_ui::stage(s, &key, "index.html", Some(source.clone()), wait)? {
            Stage::Refused(why) => wait(&why),
            Stage::Frame { frame, running } => {
                if running {
                    let page = key.clone();
                    bar = bar.child(text(LIVE).key(format!("{key}/live")).font(words).color(l.c("text-muted"))).child(
                        crate::reply_figure::action(&l, format!("{key}/reload"), RELOAD, move |s: &mut State, tx: &mut Tx| {
                            crate::page_card_ui::again(s, &page);
                            tx.wake_after(Duration::ZERO);
                        }).help("Start the page again"),
                    );
                }
                // `.lc-replypage__frame`: as wide as the reply, 16 by 10, and never more than 70vh. An empty box makes the
                // height: a limit on the page's own would take its width down with it, which CSS does not.
                let mut stage = col().key(format!("{key}/page")).role("region").label("The page in this reply, running").w_full()
                    .child(el().w_full().aspect_ratio(16.0 / 10.0).shrink_weight(1.0))
                    .child(col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).child(frame));
                if let Some(high) = rune::memo::window_layout_with("app-window", |r| r[3]).filter(|high| *high > 0.0) {
                    stage = stage.max_h(high * 0.7);
                }
                stage
            }
        })
    };
    Some(ReplyStage { source, key, bar, page, palette: *p })
}

/// The frame that stands for this code block, once the block has closed (ThreadItems.tsx:438-441).
pub(super) fn stage_of(stages: &std::cell::RefCell<Stages>, index: usize, frame: &rune_kit::CodeFrame<'_>) -> Option<El> {
    if frame.open || !is_whole_page(frame.source, frame.language) { return None; }
    let stage = stages.borrow_mut().remove(&index)?;
    if *stage.source != *frame.source { return None; }
    let l = crate::look::controls::Look::of(&stage.palette);
    let body = stage.page.unwrap_or_else(|| {
        crate::reply_figure::code(&l, format!("{}/code", stage.key), frame.source, frame.language, &stage.palette)
    });
    Some(crate::reply_figure::frame(&l, stage.key).child(stage.bar).child(body))
}

/// The control over a code block that is a whole page, once the block has fully arrived.
pub(super) fn control(source: &str, language: Option<&str>, open: bool, index: usize, p: &Palette) -> Option<El> {
    if open || !is_whole_page(source, language) {
        return None;
    }
    let html = source.to_owned();
    let open = move |s: &mut State, _: &mut Tx| open_page(s, &html);
    Some(
        el().key(format!("reply-page-{index}"))
            .role("button")
            .label(OPEN_THE_PAGE)
            .focusable(true)
            .child(text(OPEN_THE_PAGE).font(type_::LABEL).color(p.green))
            .on_press_tx(open.clone())
            .on_key(crate::sidebar::enter_on_conversation_button(open)),
    )
}

pub(super) fn open_page(s: &mut State, html: &str) {
    let opened = written(s, html).ok_or_else(|| NOT_OPENED_BESIDE.to_owned())
        .and_then(|(path, folder)| run_beside(s, &path, &folder));
    if let Err(why) = opened {
        s.status = why;
        s.status_tone = StatusTone::Muted;
    }
}

/// Runs the page at `path` in the browser panel beside the conversation, at its own `locust-page` address under
/// `folder` (page_preview): the same way a reply's page, a teammate's new page and the viewer's Page open.
pub(super) fn run_beside(s: &mut State, path: &std::path::Path, folder: &std::path::Path) -> Result<(), String> {
    let mut host = crate::invariants::lock(&s.browser.host);
    if let Some(store) = s.data.as_ref() {
        host.data_root = Some(store.root().to_path_buf());
        if host.namespace.is_empty() {
            host.namespace = store.root().to_string_lossy().into_owned();
        }
    }
    let tab = match host.active {
        Some(id) => id,
        None => host.add(crate::browser::Profile(None))?,
    };
    host.open_page(tab, path, folder)?;
    host.open = true;
    Ok(())
}

/// The Page of a web page in the file viewer and on its turn's card: what it is and where it runs.
pub(super) const RUNS_APART: &str = "It runs at its own address in the browser beside the conversation, and cannot reach Locust, your files or your accounts.";
pub(super) const RUN_THE_PAGE: &str = "Page";

/// The Page control for a web page at `path` (relative to the conversation's folder, or absolute): runs it beside the
/// conversation, or says why not where the person is looking.
pub(super) fn page_control(key: String, path: String, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    crate::look::controls::button(&l, RUN_THE_PAGE, crate::look::controls::Tone::Neutral, false)
        .key(key)
        .on_press(move |s: &mut State| {
            // Where the conversation ran, as Changes and the file links beside it have it, not where a new one would.
            let folder = crate::thread_view::conversation_folder(s).map(|path| path.to_string_lossy().into_owned());
            let Some(folder) = folder else {
                s.status = "This conversation has no folder, so the page has nowhere to run.".into();
                s.status_tone = StatusTone::Muted;
                return;
            };
            if !locust_core::page_preview::is_page_path(std::path::Path::new(&path)) {
                s.status = "Only a web page (.html) opens as a page.".into();
                s.status_tone = StatusTone::Muted;
                return;
            }
            let absolute = std::path::PathBuf::from(crate::file_menu::rooted_path(&path, Some(&folder)));
            let folder_path = std::path::Path::new(&folder);
            match run_beside(s, &absolute, folder_path) {
                Ok(()) => {
                    crate::invariants::lock(&s.browser.host).workspace =
                        Some(folder_path.canonicalize().unwrap_or_else(|_| folder_path.to_path_buf()));
                }
                Err(why) => {
                    s.status = why;
                    s.status_tone = StatusTone::Muted;
                }
            }
        })
}

#[cfg(test)]
#[path = "reply_page_ui_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "reply_page_stage_tests.rs"]
mod stage_tests;
