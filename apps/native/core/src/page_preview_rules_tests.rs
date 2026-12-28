//! What a previewed page may reach (`renderer/src/a-page-opens-running.test.tsx` and
//! `main/a-page-runs-in-its-own-frame.test.ts`), judged by the rules WebKit is handed.
use super::*;
use serde_json::Value;

const VIEWER: &str = include_str!("../../../desktop/src/renderer/src/components/FileViewer.tsx");
const MAIN: &str = include_str!("../../../desktop/src/main/index.ts");
const PAGE: &str = "locust-page://0123456789abcdef01234567/index.html";

fn go(to: &str) -> Go { navigation(PAGE, to, false, false) }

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

/// What WebKit answers when every switch took.
fn all_off() -> Vec<(String, bool)> {
    MUST_BE_OFF.iter().chain(&ALSO_OFF).map(|key| ((*key).to_owned(), false)).collect()
}

// docs/NETWORK.md, "HTML FileViewer on Mac": what the block rules do not see is switched off, or the page is not shown.
#[test]
fn a_page_is_shown_only_when_every_way_round_the_rules_is_off() {
    // WebRTC, WebTransport and the connection a pressed link opens; then the Paste button and the screen.
    for key in ["PeerConnectionEnabled", "WebTransportEnabled", "LinkPreconnect", "DOMPasteAccessRequestsEnabled", "ScreenCaptureEnabled"] {
        assert!(turns_off(key), "{key} is left on");
        let mut on = all_off();
        on.iter_mut().find(|(named, _)| named == key).unwrap().1 = true;
        assert!(!isolated(&on), "shown with {key} on");
        let missing: Vec<_> = all_off().into_iter().filter(|(named, _)| named != key).collect();
        assert!(!isolated(&missing), "shown where WebKit has no {key} to turn off");
    }
    assert!(isolated(&all_off()));
    assert!(!isolated(&[]));
    // Where one of the others is missing, WebKit has nothing to refuse and the page is still shown.
    let required: Vec<_> = MUST_BE_OFF.iter().map(|key| ((*key).to_owned(), false)).collect();
    assert!(isolated(&required));
    for key in ["GeolocationAPIEnabled", "SpeechRecognitionEnabled", "WebAuthenticationEnabled", "WebShareEnabled"] { assert!(turns_off(key), "{key}"); }
    // Nothing a page needs goes with them.
    for key in ["JavaScriptEnabled", "WebGLEnabled", "LocalStorageEnabled", "FullScreenEnabled"] { assert!(!turns_off(key), "{key}"); }
}

// WebKit's view keeps the settings it was made with, so they are closed first, and in a preview only.
#[test]
fn the_view_is_made_with_the_ways_round_already_off_and_ordinary_tabs_keep_theirs() {
    let host = include_str!("../../src/browser_mac.rs");
    let made = host.split_once("\nfn page(").unwrap().1.split_once("\n}\n").unwrap().0;
    let closed = made.find("let closed_in = !preview || close_in(&config.preferences());").expect("a preview is closed in");
    assert!(closed < made.find("WKWebView::initWithFrame_configuration(").unwrap());
    let refused = made.find("if !closed_in {").expect("a page that is not closed in is refused");
    assert!(made[refused..].split_once("} else if preview {").unwrap().0.contains("cannot_show(id, rules::NOT_ISOLATED)"));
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
    assert_eq!(navigation("", "locust-page://0123456789abcdef01234567/index.html", false, false), Go::Refuse);
    assert_eq!(navigation("https://example.com/", "https://example.com/next", false, false), Go::Refuse);
}

// case: a page’s own frame, or anything it embedded, but never the app’s window
#[test]
fn a_frame_the_page_embedded_is_held_to_the_same_rules() {
    // Electron asks of each request whether a previewed page made it, because one filter serves its whole window. Here a
    // preview has a web view and rules of its own, so what is left to hold is that its frames are under them too.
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

/// The kinds of load that only ever ask, and never send.
const LIBRARY: [&str; 3] = ["script", "style-sheet", "font"];

/// Electron's own list (main/page-preview.ts), read from its file.
fn library_hosts() -> Vec<&'static str> {
    let electron = include_str!("../../../desktop/src/main/page-preview.ts");
    let list = electron.split_once("export const PAGE_LIBRARY_HOSTS:").unwrap().1.split_once("= [").unwrap().1.split_once(']').unwrap().0;
    list.split('\'').skip(1).step_by(2).collect()
}

// case: loads a library, a stylesheet and a font from the common hosts
#[test]
fn loads_a_library_a_stylesheet_and_a_font_from_the_common_hosts() {
    for (address, kind) in [
        ("https://cdnjs.cloudflare.com/ajax/libs/d3/7.9.0/d3.min.js", "script"),
        ("https://cdn.jsdelivr.net/npm/chart.js@4", "script"),
        ("https://fonts.googleapis.com/css2?family=Inter", "style-sheet"),
        ("https://fonts.gstatic.com/s/inter/v1/a.woff2", "font"),
        ("https://CDN.JSDELIVR.NET/npm/x", "script"),
    ] {
        assert!(!blocked(address, kind), "{kind} {address}");
        // Loaded into the page, never gone to.
        assert_eq!(go(address), Go::Refuse, "{address}");
    }
}

// case: never sends, even to a host it may load from
#[test]
fn never_sends_even_to_a_host_electron_loads_from() {
    // WebKit's rules match no method that can be relied on, so no rule names one: every kind of load that can carry a
    // body or a method of the page's choosing stays blocked.
    for rule in rules() { assert!(rule["trigger"].get("request-method").is_none(), "{rule}"); }
    for host in library_hosts() {
        for kind in KINDS.iter().filter(|kind| !LIBRARY.contains(kind)) {
            assert!(blocked(&format!("https://{host}/npm/x"), kind), "{kind} {host}");
        }
    }
    // And no rule lets anything of the web in without saying which kinds.
    for rule in rules().iter().filter(|rule| rule["action"]["type"] == "ignore-previous-rules") {
        let kinds: Vec<_> = rule["trigger"]["resource-type"].as_array().expect("an exemption names its kinds").iter().map(|kind| kind.as_str().unwrap()).collect();
        assert!(kinds == ["popup"] || kinds == LIBRARY, "{rule}");
    }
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
    assert_eq!(navigation(PAGE, "https://example.com/", true, false), Go::NewWindow);
    assert!(!blocked("https://example.com/", "popup"));
    let past: Vec<_> = rules().into_iter().filter(|rule| rule["action"]["type"] != "block").collect();
    // The others let a library in from one of Electron's eight hosts (page-preview.ts:189-210), and no window.
    let (libraries, asking): (Vec<_>, Vec<_>) = past.into_iter().partition(|rule| rule["trigger"]["resource-type"] == serde_json::json!(LIBRARY));
    assert_eq!(libraries.len(), library_hosts().len(), "{libraries:?}");
    assert_eq!(asking.len(), 1, "{asking:?}");
    assert_eq!(asking[0]["trigger"]["resource-type"], serde_json::json!(["popup"]));
    for host in library_hosts() { assert!(blocked(&format!("https://{host}/"), "document"), "{host}"); }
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

// FileViewer.tsx: `allow-modals`. The boxes are Electron's own (its JavaScript dialogs), not words of Locust's.
#[test]
fn a_page_may_say_and_ask_as_electrons_sandbox_lets_it() {
    assert!(VIEWER.contains("allow-modals"));
    let said = alert("Saved.\nTwice.");
    assert_eq!((said.message.as_str(), said.detail.as_str(), said.buttons), ("Saved.\nTwice.", "", &["OK"][..]));
    assert_eq!(said.keys(), ["\r"]);
    let asked = confirm("Delete it?");
    assert_eq!((asked.message.as_str(), asked.buttons), ("Delete it?", &["OK", "Cancel"][..]));
    assert_eq!(asked.keys(), ["\r", "\u{1b}"]);
    assert_eq!(asked.pressed(0), CONFIRMED);
    // A sheet that went away unanswered is never a yes.
    for stray in [1, -2000, 7] { assert_ne!(asked.pressed(stray), CONFIRMED, "{stray}"); }
}

// FileViewer.tsx: `allow-downloads`.
#[test]
fn a_page_may_offer_its_own_files_and_what_it_made_and_no_other() {
    assert!(VIEWER.contains("allow-downloads"));
    for new_window in [false, true] {
        let get = |to: &str| navigation(PAGE, to, new_window, true);
        assert_eq!(get("locust-page://0123456789abcdef01234567/data.csv"), Go::Save);
        assert_eq!(get("blob:locust-page://0123456789abcdef01234567/6c1f"), Go::Download);
        assert_eq!(get("data:text/plain,hi"), Go::Download);
        for other in ["https://example.com/e.txt", "https://cdn.jsdelivr.net/npm/x", "locust-page://76543210fedcba9876543210/data.csv", "blob:https://example.com/6c1f", "blob:locust-page://76543210fedcba9876543210/6c1f", "file:///etc/hosts", ""] {
            assert_eq!(get(other), Go::Refuse, "{other}");
        }
    }
    // Only as a download: neither is a place a page goes.
    for made in ["blob:locust-page://0123456789abcdef01234567/6c1f", "data:text/html,hi"] { assert_eq!(go(made), Go::Refuse, "{made}"); }
    assert_eq!(navigation("", "data:text/plain,hi", false, true), Go::Refuse);
}

#[test]
fn a_file_is_offered_under_one_plain_name() {
    for (given, offered) in [
        ("prices.csv", "prices.csv"),
        ("../../.ssh/config", "_._.._.ssh_config"),
        (".zshrc", "_zshrc"),
        ("a:b\\c.txt", "a_b_c.txt"),
        ("invoice\u{202e}fdp.app", "invoice_fdp.app"),
        ("two\nlines.txt", "two_lines.txt"),
        ("  ", "download"),
        ("", "download"),
    ] {
        assert_eq!(file_name(given), offered, "{given:?}");
    }
}

#[test]
fn only_a_file_the_page_may_read_is_saved() {
    let answer = |status: u16| Response { status, body: b"a,b".to_vec(), mime: "text/plain".into() };
    let at = |path: &str| format!("locust-page://0123456789abcdef01234567/{path}");
    assert_eq!(own_file(&at("data/my%20prices.csv?v=2"), answer(200)), Some(("my prices.csv".into(), b"a,b".to_vec())));
    assert_eq!(own_file(&at(""), answer(200)).unwrap().0, "index.html");
    for refused in [400, 403, 404, 413] { assert_eq!(own_file(&at(".env"), answer(refused)), None, "{refused}"); }
}

#[test]
fn a_finished_download_replaces_the_file_the_person_agreed_to_replace() {
    let folder = std::env::temp_dir().join(format!("locust-keep-download-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (waiting, chosen) = (folder.join("waiting"), folder.join("chosen.txt"));
    std::fs::write(&waiting, "new").unwrap();
    std::fs::write(&chosen, "old").unwrap();
    let kept = keep_download(&waiting, &chosen);
    let now = std::fs::read_to_string(&chosen);
    let left = waiting.exists();
    let missing = keep_download(&waiting, &chosen);
    // A place it cannot be put: the download is still there to be saved again.
    std::fs::write(&waiting, "whole").unwrap();
    assert!(keep_download(&waiting, &folder.join("gone/chosen.txt")).is_err());
    assert_eq!(std::fs::read_to_string(&waiting).unwrap(), "whole");
    let after = std::fs::read_to_string(&chosen);
    std::fs::remove_dir_all(&folder).unwrap();
    kept.unwrap();
    assert_eq!((now.unwrap().as_str(), left), ("new", false));
    assert!(missing.is_err() && after.unwrap() == "new", "nothing to keep leaves the file alone");
}

// case: every host a previewed page may load from, and no other
#[test]
fn every_host_a_previewed_page_may_load_from_is_written_down_and_no_other() {
    let hosts = library_hosts();
    assert_eq!(hosts.len(), 8);
    let doc = include_str!("../../../../docs/NETWORK.md");
    assert!(doc.contains("eight public hosts"));
    let said = doc.split_once("**A web page in the preview.**").unwrap().1.split_once("## What stays").unwrap().0;
    for host in &hosts {
        assert!(said.contains(&format!("`{host}`")), "{host}");
        for kind in LIBRARY { assert!(!blocked(&format!("https://{host}/library"), kind), "{kind} {host}"); }
        for scheme in ["http", "wss", "ws", "ftp"] { unreachable(&format!("{scheme}://{host}/library")); }
    }
    // The rules let in those eight and nothing else: one rule each, for that host alone.
    let mut let_in: Vec<_> = rules().iter().filter(|rule| rule["trigger"]["resource-type"][0] == "script")
        .map(|rule| rule["trigger"]["url-filter"].as_str().unwrap().to_owned()).collect();
    let mut expected: Vec<_> = hosts.iter().map(|host| format!("^https://{}/", host.replace('.', "\\."))).collect();
    let_in.sort();
    expected.sort();
    assert_eq!(let_in, expected);
    unreachable("https://example.test/not-on-the-list");
    assert!(!blocked("locust-page://0123456789abcdef01234567/local.js", "script"));
}

#[test]
fn the_mac_preview_passes_its_block_rules_before_the_view_becomes_ready() {
    // The host is macOS-only; this checks the actual boundary call and ordering,
    // not that Linux has installed or evaluated any WebKit rules.
    let host = include_str!("../../src/browser_mac.rs");
    let builder = host.split_once("\nfn page(").unwrap().1.split_once("\n}\n").unwrap().0;
    let callback = builder.split_once("Some(rule) if error.is_null()").unwrap().1;
    let added = callback.find("controller.addContentRuleList(rule)").unwrap();
    let ready = callback.find("ready2.set(true)").unwrap();
    assert!(added < ready, "the rule list must be installed before the view is ready");
    let call = builder.split_once("store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(").unwrap().1;
    assert!(call.contains("Some(&NSString::from_str(rules::BLOCK_RULES))"));
}
