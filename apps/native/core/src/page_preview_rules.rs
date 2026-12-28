//! What a page shown in a preview may load, open and go to (Electron: the `sandbox` of FileViewer.tsx's frame,
//! `main/page-preview.ts` and the one web filter in `main/index.ts`). Decisions only: `src/browser_mac.rs` asks them
//! from WebKit's delegate, so a test needs no window.
use super::{PAGE_SCHEME, Response, decode};
use std::path::Path;
use url::Url;

/// The name WebKit keeps the compiled rules under. Change it whenever the rules change.
pub const BLOCK_RULES_NAME: &str = "locust-native-preview-v3";
/// WebKit's content rules for a preview: no web address loads, whatever asks for it, but for a library, a stylesheet or
/// a font from Electron's eight hosts (`PAGE_LIBRARY_HOSTS` in main/page-preview.ts). One scheme or host to a rule,
/// because WebKit refuses a whole list that holds a `|` ("Disjunctions are not supported yet"), and a page whose rules
/// did not compile is never loaded.
///
/// Electron tells loading from sending by the request's method. WebKit's `request-method` does not: on macOS 27.2 a rule
/// for "get" let a POST, a beacon and a worker's POST through (22 Dec 2026). So the KIND of load is what is let in. A
/// script, a stylesheet and a font are only ever asked for with GET, and a redirect to another host is refused by the
/// first rule. That is narrower than Electron, where a page may also `fetch` or show a picture from the eight hosts.
///
/// The last rule lets a page ASK for a new window (`window.open`), which WebKit otherwise drops before Locust hears of
/// it. It loads nothing: the delegate never makes that window, and puts `link_ask` to the person instead.
pub const BLOCK_RULES: &str = r#"[
{"trigger":{"url-filter":"^https?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^wss?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^ftp://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^https://cdnjs\\.cloudflare\\.com/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^https://cdn\\.jsdelivr\\.net/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^https://unpkg\\.com/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^https://esm\\.sh/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^https://cdn\\.tailwindcss\\.com/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^https://code\\.jquery\\.com/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^https://fonts\\.googleapis\\.com/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^https://fonts\\.gstatic\\.com/","resource-type":["script","style-sheet","font"]},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":".*","resource-type":["popup"]},"action":{"type":"ignore-previous-rules"}}
]"#;

/// WebKit features no preview is shown without turning off: `BLOCK_RULES` does not see what they send, or they put a
/// question over Locust that a page may not ask. Turned off in the preview's own settings, they are gone from every frame
/// and worker the page can make, so nothing in the page brings them back. Each was watched on macOS 27 (21 Dec 2026):
/// the first two send UDP and TCP past the rules; the third connects to a link's address, and looks its name up, when
/// the link is only pressed and the press is then refused; the fourth holds the page still behind a Paste button; the
/// last asks to record the screen.
pub const MUST_BE_OFF: [&str; 5] =
    ["PeerConnectionEnabled", "WebTransportEnabled", "LinkPreconnect", "DOMPasteAccessRequestsEnabled", "ScreenCaptureEnabled"];
/// Turned off too where WebKit has them. A page is shown without these switches, because WebKit or Locust refuses the
/// first two anyway, and a person has to agree to the others.
pub const ALSO_OFF: [&str; 4] = ["GeolocationAPIEnabled", "SpeechRecognitionEnabled", "WebAuthenticationEnabled", "WebShareEnabled"];
/// What a person is told when a page may not be shown because its isolation is not whole.
pub const NOT_ISOLATED: &str = "Local preview isolation could not be installed. The page was not loaded.";

/// Said over a page that tried to leave its folder. The page goes on, and a viewer has no address bar to try instead.
pub const STAYED: &str = "This page tried to go to another address. Locust stopped it.";

/// Whether a preview turns the WebKit feature `key` off.
pub fn turns_off(key: &str) -> bool {
    MUST_BE_OFF.contains(&key) || ALSO_OFF.contains(&key)
}

/// Whether a page may be shown, from what WebKit says of each feature after the switching (its key, and whether it is
/// still on). A feature this WebKit does not name counts as on: nobody can say it is closed.
pub fn isolated(after: &[(String, bool)]) -> bool {
    MUST_BE_OFF.iter().all(|key| {
        let mut said = after.iter().filter(|(named, _)| named == key).peekable();
        said.peek().is_some() && said.all(|(_, on)| !on)
    })
}

/// What becomes of a navigation a previewed page, or a frame inside it, asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Go {
    Allow,
    /// On to the new-window question; nothing is loaded.
    NewWindow,
    /// A download of a file in the page's own folder, which Locust reads and saves itself: WebKit's downloader does not
    /// know the page's scheme ("unsupported URL").
    Save,
    /// A download of something the page made (`blob:`, `data:`), which WebKit saves where the person chooses.
    Download,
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

/// Whether `to` holds what the page at `page` made itself.
fn made_by(page: &str, to: &str) -> bool {
    match to.split_once(':') {
        Some(("data", _)) => token(page).is_some(),
        Some(("blob", made)) => own(page, made),
        _ => false,
    }
}

/// A page goes to its own folder's pages and nowhere else, itself and its frames alike: Electron's sandbox has no
/// `allow-top-navigation`, and its filter refuses the rest of the web. A link to a new window (`new_window`: WebKit names
/// no frame for it) only gets as far as `link_ask`. A `download` is the page's own file or something it made, never a
/// web address.
pub fn navigation(page: &str, to: &str, new_window: bool, download: bool) -> Go {
    if download {
        if own(page, to) { return Go::Save; }
        return if made_by(page, to) { Go::Download } else { Go::Refuse };
    }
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

/// The button of `confirm` that says yes to the page.
pub const CONFIRMED: usize = 0;

/// A page's `alert()`, as Electron shows it: the page's words over one OK.
pub fn alert(words: &str) -> Dialog {
    Dialog { message: words.into(), detail: String::new(), buttons: &["OK"], default: None, cancel: 0 }
}

/// A page's `confirm()`, as Electron shows it. `prompt()` shows nothing and answers null in both apps.
pub fn confirm(words: &str) -> Dialog {
    Dialog { message: words.into(), detail: String::new(), buttons: &["OK", "Cancel"], default: None, cancel: 1 }
}

/// A name a page gave a file, made safe to offer: one plain name, not hidden, with nothing in it that reads backwards.
pub fn file_name(suggested: &str) -> String {
    let mut name: String = suggested.trim().chars().map(|c| match c {
        '/' | '\\' | ':' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '_',
        c if c.is_control() => '_',
        c => c,
    }).collect();
    if name.starts_with('.') { name.replace_range(..1, "_"); }
    if name.is_empty() { "download".into() } else { name }
}

/// The file at the page's own `address`, to be saved under its own name. None for one the page may not read, so a
/// refusal's words are never saved as if they were the file.
pub fn own_file(address: &str, answer: Response) -> Option<(String, Vec<u8>)> {
    if answer.status != 200 { return None; }
    let path = decode(Url::parse(address).ok()?.path()).ok()?;
    let last = path.rsplit('/').next().filter(|last| !last.is_empty()).unwrap_or("index.html");
    Some((file_name(last), answer.body))
}

/// Puts a finished download where the person chose, over a file they agreed to replace. WebKit will not write over one
/// itself, so what it downloads waits in `waiting` until it is whole.
pub fn keep_download(waiting: &Path, chosen: &Path) -> std::io::Result<()> {
    if std::fs::rename(waiting, chosen).is_ok() { return Ok(()); }
    // Another disk: copied whole beside the chosen file, then put over it. A copy that fails (the drive is full, or gone)
    // leaves the file they had, and the download still waiting.
    let beside = chosen.with_file_name(format!(".locust-download-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    if let Err(e) = std::fs::copy(waiting, &beside).and_then(|_| std::fs::rename(&beside, chosen)) {
        let _ = std::fs::remove_file(&beside);
        return Err(e);
    }
    let _ = std::fs::remove_file(waiting);
    Ok(())
}

#[cfg(test)]
#[path = "page_preview_rules_tests.rs"]
mod tests;
