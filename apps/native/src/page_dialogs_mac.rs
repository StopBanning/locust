//! The native sheets a previewed page brings up, over the window the page is in. The words, the buttons and when to ask
//! are `page_preview::rules`; this only shows them. Nothing here holds the browser host's lock while a sheet is up.
use crate::browser::Shared;
use locust_core::page_preview::rules::{self, Dialog};
use objc2::MainThreadOnly;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSModalResponseOK, NSSavePanel, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use objc2_web_kit::WKWebView;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

thread_local! {
    /// One question about a link at a time for the whole window, as Electron's `askingToOpen`: a page that keeps opening
    /// windows, or is reloaded with a question up, gets one.
    static ASKING: Cell<bool> = const { Cell::new(false) };
}

/// Told exactly once: with what the person chose, or with `otherwise` when the sheet went away unanswered.
struct Answer<T> {
    tell: RefCell<Option<Box<dyn FnOnce(T)>>>,
    otherwise: Cell<Option<T>>,
}
impl<T> Answer<T> {
    fn new(otherwise: T, tell: impl FnOnce(T) + 'static) -> Self {
        Self { tell: RefCell::new(Some(Box::new(tell))), otherwise: Cell::new(Some(otherwise)) }
    }
    fn give(&self, answer: T) {
        let tell = self.tell.take();
        if let Some(tell) = tell { tell(answer); }
    }
}
impl<T> Drop for Answer<T> {
    fn drop(&mut self) {
        if let Some(otherwise) = self.otherwise.take() { self.give(otherwise); }
    }
}

/// Shows `dialog` as a sheet and tells which button was pressed: Cancel where there is no window to show it over.
pub(super) fn show(view: &WKWebView, dialog: &Dialog, tell: impl FnOnce(usize) + 'static) {
    let answer = Answer::new(dialog.cancel, tell);
    let Some(window) = view.window() else { return };
    let alert = NSAlert::new(view.mtm());
    alert.setMessageText(&NSString::from_str(&dialog.message));
    alert.setInformativeText(&NSString::from_str(&dialog.detail));
    for (index, (words, key)) in dialog.buttons.iter().zip(dialog.keys()).enumerate() {
        let button = alert.addButtonWithTitle(&NSString::from_str(words));
        button.setKeyEquivalent(&NSString::from_str(key));
        if dialog.default == Some(index) && dialog.cancel == index { button.highlight(true); }
    }
    let dialog = dialog.clone();
    let done = block2::RcBlock::new(move |response: NSModalResponse| {
        answer.give(dialog.pressed(response - NSAlertFirstButtonReturn));
    });
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&done));
}

/// A previewed page opened a new window at `address`: the person is asked, and only their yes opens it, in their browser.
pub(super) fn ask_to_open(view: &WKWebView, address: &str) {
    let Some(ask) = rules::link_ask(address, ASKING.get()) else { return };
    ASKING.set(true);
    let address = address.to_owned();
    show(view, &ask, move |pressed| {
        ASKING.set(false);
        if pressed == rules::OPEN_IT && let Some(url) = NSURL::URLWithString(&NSString::from_str(&address)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    });
}

/// Asks where to keep a file, starting in Downloads, as Electron does for a download nothing else handles. None when the
/// person cancels, and where there is no window to ask over.
pub(super) fn choose(view: &WKWebView, name: &str, tell: impl FnOnce(Option<PathBuf>) + 'static) {
    let answer = Answer::new(None, tell);
    let Some(window) = view.window() else { return };
    let panel = NSSavePanel::savePanel(view.mtm());
    panel.setNameFieldStringValue(&NSString::from_str(name));
    panel.setCanCreateDirectories(true);
    let downloads = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(|home| PathBuf::from(home).join("Downloads"));
    if let Some(downloads) = downloads.filter(|folder| folder.is_dir()) {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&downloads.to_string_lossy()))));
    }
    let asked = panel.clone();
    let done = block2::RcBlock::new(move |response: NSModalResponse| {
        let place = if response == NSModalResponseOK { asked.URL().and_then(|place| place.path()) } else { None };
        answer.give(place.map(|place| PathBuf::from(place.to_string())));
    });
    panel.beginSheetModalForWindow_completionHandler(&window, &done);
}

/// Saves a file of the page's own folder where the person chooses: read as the page itself reads it, so what the preview
/// never serves is never saved either.
pub(super) fn save_own(view: &WKWebView, host: &Shared, id: u64, mount: &str, address: &str) {
    let answer = crate::invariants::lock(host).read_preview(id, mount, address);
    let Some((name, body)) = rules::own_file(address, answer) else { return };
    let host = host.clone();
    choose(view, &name, move |place| {
        if let Some(place) = place && let Err(why) = std::fs::write(place, &body) {
            crate::invariants::lock(&host).say(format!("That file was not saved: {why}"));
        }
    });
}
