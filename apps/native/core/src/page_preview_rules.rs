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
pub const BLOCK_RULES: &str = r#"[
{"trigger":{"url-filter":"^https?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^wss?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^ftp://"},"action":{"type":"block"}}
]"#;

/// What becomes of a navigation a previewed page, or a frame inside it, asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Go {
    Allow,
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
/// `allow-top-navigation`, and its filter refuses the rest of the web.
pub fn navigation(page: &str, to: &str) -> Go {
    if own(page, to) { return Go::Allow; }
    Go::Refuse
}

#[cfg(test)]
#[path = "page_preview_rules_tests.rs"]
mod tests;
