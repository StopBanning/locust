//! What a previewed page may reach (`renderer/src/a-page-opens-running.test.tsx` and
//! `main/a-page-runs-in-its-own-frame.test.ts`), judged by the rules WebKit is handed.
use super::*;
use serde_json::Value;

const VIEWER: &str = include_str!("../../../desktop/src/renderer/src/components/FileViewer.tsx");
const MAIN: &str = include_str!("../../../desktop/src/main/index.ts");
const PAGE: &str = "locust-page://0123456789abcdef01234567/index.html";

fn go(to: &str) -> Go { navigation(PAGE, to, false) }

fn rules() -> Vec<Value> { serde_json::from_str(BLOCK_RULES).expect("the rules are JSON") }

/// What WebKit does with a load, read from the rules themselves: the last rule about it wins.
fn blocked(address: &str, kind: &str) -> bool {
    rules().iter().fold(false, |held, rule| {
        let about = rule["trigger"]["resource-type"].as_array().is_none_or(|kinds| kinds.iter().any(|k| k == kind));
        let filter = rule["trigger"]["url-filter"].as_str().expect("every rule names addresses");
        if !about || !regex::Regex::new(&format!("(?i){filter}")).unwrap().is_match(address) { return held; }
        match rule["action"]["type"].as_str() {
            Some("block") => true,
            Some("ignore-previous-rules") => false,
            other => panic!("not a rule this preview uses: {other:?}"),
        }
    })
}

const KINDS: [&str; 10] = ["document", "image", "style-sheet", "script", "font", "raw", "svg-document", "media", "ping", "websocket"];

/// Not one kind of load reaches the address, and the page cannot go there either.
fn unreachable(address: &str) {
    for kind in KINDS { assert!(blocked(address, kind), "{kind} loads {address}"); }
    assert_eq!(go(address), Go::Refuse, "{address}");
}

// WebKit's own compiler refused `^(https?|wss?|ftp)://`, so no page was ever shown (measured 21 Dec 2026, macOS 27).
#[test]
fn every_rule_is_one_webkit_compiles() {
    for rule in rules() {
        let filter = rule["trigger"]["url-filter"].as_str().unwrap();
        assert!(filter.is_ascii(), "{filter}");
        for unsupported in ["|", "{", "\\b", "\\d", "\\w", "(?"] {
            assert!(!filter.contains(unsupported), "WebKit does not compile {unsupported} in {filter}");
        }
    }
}

// case: runs a page in a sandboxed frame at its own address, with Page and Source
#[test]
fn a_page_moves_only_among_its_own_pages_as_electrons_sandbox_without_top_navigation() {
    let sandbox = VIEWER.split_once("sandbox=\"").unwrap().1.split_once('"').unwrap().0;
    assert!(!sandbox.contains("allow-top-navigation"), "{sandbox}");
    assert_eq!(go("locust-page://0123456789abcdef01234567/about.html"), Go::Allow);
    assert_eq!(go("locust-page://0123456789abcdef01234567/deep/index.html?a=1#part"), Go::Allow);
    // Not another page's folder, not the web, not a file, not another app, not nothing.
    for away in [
        "locust-page://76543210fedcba9876543210/index.html",
        "https://example.com/",
        "file:///etc/hosts",
        "mailto:someone@example.com",
        "javascript:alert(1)",
        "about:blank",
        "",
    ] {
        assert_eq!(go(away), Go::Refuse, "{away}");
    }
    // And a tab that is not showing a page has no folder to be inside of.
    assert_eq!(navigation("", "locust-page://0123456789abcdef01234567/index.html", false), Go::Refuse);
    assert_eq!(navigation("https://example.com/", "https://example.com/next", false), Go::Refuse);
}

// case: a page’s own frame, or anything it embedded, but never the app’s window
#[test]
fn a_frame_the_page_embedded_is_held_to_the_same_rules() {
    // Every navigation in a preview is judged, frames included, by the page the tab shows.
    assert!(crate::browser::navigation_is_checked(false, "https://www.youtube.com/embed/x", true));
    unreachable("https://www.youtube.com/embed/x");
    assert_eq!(go("locust-page://0123456789abcdef01234567/frame.html"), Go::Allow);
}

// case: reaches no other site: what it read cannot leave
#[test]
fn reaches_no_other_site_what_it_read_cannot_leave() {
    for site in ["https://example.com/", "http://127.0.0.1:8123/collect?secret=1", "https://www.youtube.com/embed/x", "wss://cdn.jsdelivr.net/socket", "ws://127.0.0.1:8123/", "ftp://example.com/x"] {
        unreachable(site);
    }
    // Its own files still load, and what it makes for itself.
    for mine in ["locust-page://0123456789abcdef01234567/css/style.css", "data:image/png;base64,AA", "blob:locust-page://0123456789abcdef01234567/1"] {
        for kind in KINDS { assert!(!blocked(mine, kind), "{kind} {mine}"); }
    }
}

// case: never sends, even to a host it may load from
#[test]
fn never_sends_even_to_a_host_electron_loads_from() {
    // WebKit's rules here know no method, so nothing is sent because nothing is asked for at all.
    for rule in rules() { assert!(rule["trigger"].get("request-method").is_none(), "{rule}"); }
    unreachable("https://cdn.jsdelivr.net/npm/x");
}

// case: and a look-alike address is not the host
#[test]
fn a_look_alike_address_is_not_the_host() {
    for address in [
        "http://cdn.jsdelivr.net/npm/x",
        "https://cdn.jsdelivr.net.evil.example/npm/x",
        "https://user:pass@cdn.jsdelivr.net/npm/x", // Electron's made-up address. public-guard: allow
        "https://cdn.jsdelivr.net:8443/npm/x",
    ] {
        unreachable(address);
    }
    assert_eq!(go("not an address"), Go::Refuse);
    // Nor is a look-alike of the page's own address its folder.
    for address in ["locust-page://0123456789abcdef01234567.evil.example/index.html", "locust-pages://0123456789abcdef01234567/index.html", "https://0123456789abcdef01234567/index.html"] {
        assert_eq!(go(address), Go::Refuse, "{address}");
    }
}

// main/index.ts, `setWindowOpenHandler` (0.425, asked first since 0.482). Electron has no unit test of it.
#[test]
fn a_new_window_only_ever_becomes_a_question() {
    // Both ways a page opens one reach the question: a link to a new window through the navigation, window.open through
    // the block rules. Nothing but that asking gets past them.
    assert_eq!(navigation(PAGE, "https://example.com/", true), Go::NewWindow);
    assert!(!blocked("https://example.com/", "popup"));
    let past: Vec<_> = rules().into_iter().filter(|rule| rule["action"]["type"] != "block").collect();
    assert_eq!(past.len(), 1, "{past:?}");
    assert_eq!(past[0]["trigger"]["resource-type"], serde_json::json!(["popup"]));
}

#[test]
fn a_web_link_is_asked_about_in_electrons_words() {
    let ask = link_ask("https://example.com/?q=1", false).unwrap();
    assert_eq!(ask.detail, "https://example.com/?q=1\n\nAn address can carry what the page read in your folder. Open it only if you expected this link.");
    assert!(MAIN.contains(&format!("message: '{}'", ask.message)), "{}", ask.message);
    assert!(MAIN.contains("detail: `${shown}\\n\\nAn address can carry what the page read in your folder. Open it only if you expected this link.`"));
    assert!(MAIN.contains(&format!("buttons: ['{}', '{}'],\n        defaultId: 1,\n        cancelId: 1,", ask.buttons[0], ask.buttons[1])));
    assert_eq!((ask.default, ask.cancel, ask.buttons[OPEN_IT]), (Some(1), 1, "Open in your browser"));
    assert_eq!(ask.keys(), ["", "\u{1b}"], "Return never opens it");
}

#[test]
fn only_a_web_address_is_asked_about_and_one_at_a_time() {
    assert!(link_ask("HTTP://example.com/", false).is_some());
    assert!(link_ask("https://example.com/", true).is_none(), "one question at a time");
    for other in ["locust-page://0123456789abcdef01234567/b.html", "mailto:someone@example.com", "file:///etc/hosts", "javascript:alert(1)", "about:blank", "httpx://example.com", ""] {
        assert!(link_ask(other, false).is_none(), "{other}");
    }
}

#[test]
fn a_long_address_is_cut_and_says_by_how_much() {
    let address = |length: usize| format!("https://example.com/{}", "a".repeat(length - 20));
    let whole = link_ask(&address(300), false).unwrap();
    assert!(whole.detail.starts_with(&format!("{}\n\n", address(300))));
    let cut = link_ask(&address(345), false).unwrap();
    assert!(cut.detail.starts_with(&format!("{}… (45 more characters)\n\n", address(300))), "{}", cut.detail);
}

#[test]
fn an_answer_that_is_no_button_is_cancel() {
    let ask = link_ask("https://example.com/", false).unwrap();
    assert_eq!((ask.pressed(0), ask.pressed(1)), (OPEN_IT, 1));
    // NSModalResponseAbort and Stop, counted from the first button, and one past the last.
    for stray in [-2001, -2000, -1, 2] { assert_eq!(ask.pressed(stray), 1, "{stray}"); }
}
