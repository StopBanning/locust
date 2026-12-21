//! The native sheets a previewed page brings up, over the window the page is in. The words, the buttons and when to ask
//! are `page_preview::rules`; this only shows them. Nothing here holds the browser host's lock while a sheet is up.
use locust_core::page_preview::rules::{self, Dialog};
use objc2::MainThreadOnly;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use objc2_web_kit::WKWebView;
use std::cell::{Cell, RefCell};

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
fn show(view: &WKWebView, dialog: &Dialog, tell: impl FnOnce(usize) + 'static) {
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
