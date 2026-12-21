//! What a page shown in a preview may load, open and go to (Electron: the `sandbox` of FileViewer.tsx's frame,
//! `main/page-preview.ts` and the one web filter in `main/index.ts`). Decisions only: `src/browser_mac.rs` asks them
//! from WebKit's delegate, so a test needs no window.
use super::PAGE_SCHEME;
use url::Url;

/// The name WebKit keeps the compiled rules under. Change it whenever the rules change.
pub const BLOCK_RULES_NAME: &str = "locust-native-preview-v2";
/// WebKit's content rules for a preview: no web address loads, whatever asks for it. One scheme to a rule, because
/// WebKit refuses a whole list that holds a `|` ("Disjunctions are not supported yet"), and a page whose rules did
/// not compile is never loaded.
///
/// The last rule lets a page ASK for a new window (`window.open`), which WebKit otherwise drops before Locust hears of
/// it. It loads nothing: the delegate never makes that window, and puts `link_ask` to the person instead.
pub const BLOCK_RULES: &str = r#"[
{"trigger":{"url-filter":"^https?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^wss?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^ftp://"},"action":{"type":"block"}},
{"trigger":{"url-filter":".*","resource-type":["popup"]},"action":{"type":"ignore-previous-rules"}}
]"#;

/// What becomes of a navigation a previewed page, or a frame inside it, asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Go {
    Allow,
    /// On to the new-window question; nothing is loaded.
    NewWindow,
    Refuse,
}

/// The folder token of a page's own address; none for any other address.
fn token(address: &str) -> Option<String> {
    let address = Url::parse(address).ok()?;
    if address.scheme() != PAGE_SCHEME { return None; }
    address.host_str().map(str::to_owned)
}

/// Whether `to` is in the folder the page at `page` was served from.
fn own(page: &str, to: &str) -> bool {
    token(page).is_some_and(|folder| token(to) == Some(folder))
}

/// A page goes to its own folder's pages and nowhere else, itself and its frames alike: Electron's sandbox has no
/// `allow-top-navigation`, and its filter refuses the rest of the web. A link to a new window (`new_window`: WebKit names
/// no frame for it) only gets as far as `link_ask`.
pub fn navigation(page: &str, to: &str, new_window: bool) -> Go {
    if new_window { return Go::NewWindow; }
    if own(page, to) { return Go::Allow; }
    Go::Refuse
}

/// A native question over the window, as Electron hands one to `dialog.showMessageBox`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dialog {
    pub message: String,
    pub detail: String,
    pub buttons: &'static [&'static str],
    /// The button chosen from the start, where one is.
    pub default: Option<usize>,
    /// The button Escape presses, and the answer when nobody gives one.
    pub cancel: usize,
}

impl Dialog {
    /// Each button's key, as Electron's Mac message box sets them: Return for the default (the first, where none is
    /// named), then Escape over it for Cancel where there is a choice. So where Cancel is the default, Return opens
    /// nothing.
    pub fn keys(&self) -> Vec<&'static str> {
        (0..self.buttons.len()).map(|index| {
            if self.buttons.len() > 1 && index == self.cancel { "\u{1b}" }
            else if index == self.default.unwrap_or(0) { "\r" }
            else { "" }
        }).collect()
    }

    /// The button a sheet's answer means, counted from its first; Cancel for an answer that is none of them.
    pub fn pressed(&self, from_first: isize) -> usize {
        usize::try_from(from_first).ok().filter(|index| *index < self.buttons.len()).unwrap_or(self.cancel)
    }
}

/// The button of `link_ask` that opens the address.
pub const OPEN_IT: usize = 0;
/// How much of a long address is shown, in UTF-16 units as Electron counts them.
const SHOWN_ADDRESS: usize = 300;

/// ASKED FIRST (main/index.ts, 0.482). A page reads its folder and may send nothing; an address it opens could carry what
/// it read, and a page can open one on load. So the person sees the address and chooses. Only a web address is asked
/// about, and one question at a time (`asking`); anything else is refused without a word.
pub fn link_ask(to: &str, asking: bool) -> Option<Dialog> {
    let web = ["http://", "https://"].iter().any(|scheme| to.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)));
    if !web || asking { return None; }
    let units: Vec<u16> = to.encode_utf16().collect();
    let shown = if units.len() <= SHOWN_ADDRESS {
        to.to_owned()
    } else {
        format!("{}… ({} more characters)", String::from_utf16_lossy(&units[..SHOWN_ADDRESS]), units.len() - SHOWN_ADDRESS)
    };
    Some(Dialog {
        message: "This page wants to open a website in your browser.".into(),
        detail: format!("{shown}\n\nAn address can carry what the page read in your folder. Open it only if you expected this link."),
        buttons: &["Open in your browser", "Cancel"],
        default: Some(1),
        cancel: 1,
    })
}

#[cfg(test)]
#[path = "page_preview_rules_tests.rs"]
mod tests;
