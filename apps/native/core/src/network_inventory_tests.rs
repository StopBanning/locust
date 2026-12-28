//! Source-based network disclosure guard, as in Electron. None of these tests sends a connection.
use std::{collections::BTreeMap, fs, path::Path};

const NETWORK: &str = include_str!("../../../../docs/NETWORK.md");

/// Explicit Rust transport constructors and the call sites they broker. A read of a file,
/// Unix socket, or an IPC engine method named "request" isn't a network endpoint.
const SITES: &[(&str, usize, &str)] = &[
    ("core/src/antigravity_cascade.rs", 1, "Antigravity's own local server"),
    ("core/src/buddy/listener.rs", 1, "Codex Buddy's loopback listener"),
    ("core/src/chat_discord.rs", 1, "Your teammates in Discord"),
    ("core/src/chat_http.rs", 2, "Native's shared HTTPS transport"),
    ("core/src/chat_slack.rs", 1, "Your teammates in Slack"),
    // Electron the-network-is-written-down.test.ts:77 (`cloud-computer.ts`): a free port here, checked and asked once.
    ("core/src/cloud_computer/runner.rs", 2, "Locust picks a free port on `127.0.0.1`"),
    ("core/src/cli_client.rs", 1, "Native's local CLI bridge"),
    ("core/src/cloud_computer/runner.rs", 2, "Your cloud computer"),
    ("core/src/door.rs", 3, "Let your other AI apps use Locust"),
    ("core/src/engine.rs", 1, "Native's local engine bridge"),
    ("core/src/github_issues.rs", 1, "Pictures on a GitHub issue"),
    ("core/src/mac_self_update.rs", 2, "Its own updates (Mac)"),
    ("core/src/pet_gallery.rs", 1, "The pet gallery"),
    ("core/src/phone_github.rs", 1, "Signing in with GitHub, for Locust in a browser"),
    ("core/src/phone_server.rs", 1, "Your phone"),
    ("core/src/profile_sync.rs", 1, "Your account: a copy on Locust's relay"),
    ("core/src/runtime/opencode_commands.rs", 1, "OpenCode's local server"),
    ("core/src/runtime/opencode_serve.rs", 1, "OpenCode's local server"),
    ("core/src/voice_http.rs", 1, "OpenAI voice typing"),
    ("core/src/voice_typing.rs", 1, "OpenAI voice typing"),
    ("src/ui/backup_section.rs", 1, "Every connection, listed"),
    ("src/ui/issue_list.rs", 1, "The issue a conversation was started from"),
    ("src/ui/terminal_panel.rs", 1, "Links in the terminal"),
    ("src/ui/update_banner.rs", 1, "Its own updates (Mac)"),
];

fn source_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn scan(dir: &Path, found: &mut BTreeMap<String, usize>) {
    let reaches = crate::invariants::regex(r"(?:\bureq::AgentBuilder::new\(|\bureq::request\(|\bTcpListener::bind\(|\bTcpStream::connect\(|\.ws\.connect\(|\btx\.open_url\(|\.send\(TranscriptionRequest\s*\{|\.request\(&req\.method)");
    let test_module = crate::invariants::regex(r"(?m)^#\[cfg\(test\)\]\s*\n(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{");
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap();
        if name.contains("tests") { continue; }
        if path.is_dir() {
            scan(&path, found);
        } else if path.extension().is_some_and(|part| part == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            // Inline test modules are conventionally at EOF; fixture requests are not product sites.
            let source = test_module.find(&source).map_or(source.as_str(), |m| &source[..m.start()]);
            let count = source.lines().filter(|line| {
                let words = line.trim_start();
                !words.starts_with("//") && !words.starts_with('*') && reaches.is_match(words)
            }).count();
            if count > 0 {
                let rel = path.strip_prefix(source_root()).unwrap().to_string_lossy().replace('\\', "/");
                found.insert(rel, count);
            }
        }
    }
}

#[test]
fn finds_the_files_that_do_and_no_others_each_with_as_many_places_as_listed() {
    // case: finds the files that do, and no others, each with as many places as listed
    // Electron: apps/desktop/src/main/the-network-is-written-down.test.ts:80–92.
    let mut found = BTreeMap::new();
    for dir in ["core/src", "src"] {
        scan(&source_root().join(dir), &mut found);
    }
    let listed = SITES.iter().map(|(path, count, _)| (path.to_string(), *count)).collect();
    assert_eq!(found, listed, "Native network source inventory changed");
}

#[test]
fn names_each_in_the_document() {
    // case: names each in the document
    // Electron: apps/desktop/src/main/the-network-is-written-down.test.ts:94–96.
    for &(file, _, words) in SITES {
        assert!(NETWORK.contains(words), "{file}: missing disclosure {words}");
    }
}

#[test]
fn each_chat_app_has_one_fixed_https_destination_and_a_stand_in_only_on_this_computer() {
    // case: each chat app has one fixed HTTPS destination, and a stand-in only on this computer
    // Electron: apps/desktop/src/main/the-network-is-written-down.test.ts:108–121.
    for (api, exact, name) in [
        (crate::chat_discord::DISCORD_API, "https://discord.com", "`discord.com`"),
        (crate::chat_slack::SLACK_API, "https://slack.com", "`slack.com`"),
        (crate::chat_telegram::TELEGRAM_API, "https://api.telegram.org", "`api.telegram.org`"),
    ] {
        assert_eq!(api, exact, "the chat app destination is fixed");
        assert!(NETWORK.contains(name), "{api} is not disclosed");
    }
    let host = include_str!("chat_host.rs");
    for opts in [
        "DiscordOptions { http: http.clone(), ws: ws.clone(), api: None, version: None }",
        "SlackOptions { http: http.clone(), ws, api: None }",
        "TelegramOptions { http, api: None, poll_seconds: None }",
    ] {
        assert!(host.contains(opts), "the product host does not accept an alternate API: {opts}");
    }
    let accepts = crate::chat_http::chat_socket_destination;
    for (domain, good) in [("discord.gg", "wss://gateway.discord.gg/"), ("slack.com", "wss://socket.slack.com/")] {
        assert!(accepts(good, false, domain));
        assert!(!accepts("wss://unrelated.invalid/", false, domain));
        assert!(!accepts(good, true, domain), "stand-ins stay on this computer");
        assert!(accepts("ws://127.0.0.1:8000/", true, domain));
    }
    for (source, actual) in [
        (include_str!("chat_discord.rs"), "chat_socket_destination(url, local, \"discord.gg\")"),
        (include_str!("chat_slack.rs"), "chat_socket_destination(url, local, \"slack.com\")"),
    ] {
        assert!(source.contains(actual), "the gateway caller uses the fixed domain constraint");
    }
}

#[test]
fn the_update_feed_the_mac_release_list_the_verdict_file_the_pet_gallery_and_the_report_page() {
    // case: the update feed, the Mac release list, the verdict file, the pet gallery and the report page
    // Electron: apps/desktop/src/main/the-network-is-written-down.test.ts:127–137.
    assert_eq!(crate::updates::DOWNLOADS, "https://dl.locust.lol/");
    assert_eq!(crate::updates::MAC_RELEASES_API, "https://dl.locust.lol/mac-releases.json");
    assert_eq!(crate::agent_updates::CANARY_VERDICTS_URL, "https://dl.locust.lol/runtime-canary.json");
    assert_eq!(crate::pet_library::CATALOG_INDEX_URL, "https://openpets.dev/pets/catalog.v3.json");
    assert_eq!(crate::report_problem::REPORT_DESTINATION, "https://github.com/StopBanning/locust/issues/new");
    for address in ["dl.locust.lol", "dl.locust.lol/mac-releases.json", "dl.locust.lol/runtime-canary.json", "openpets.dev"] {
        assert!(NETWORK.contains(address), "the documented host includes {address}");
    }
    assert!(NETWORK.contains("open a public GitHub issue"));
}

#[test]
fn every_package_locust_installs_with_npm() {
    // case: every package Locust installs with npm
    // Electron: apps/desktop/src/main/the-network-is-written-down.test.ts:145–150.
    let expected = [
        ("opencode", "opencode-ai"), ("claude", "@anthropic-ai/claude-code"),
        ("codex", "@openai/codex"), ("copilot", "@github/copilot"), ("kilo", "@kilocode/cli"),
    ];
    let source = include_str!("agents.rs");
    assert_eq!(source.matches("RuntimeInstall::Npm(\"").count(), expected.len(), "every npm literal is inventoried");
    for (id, package) in expected {
        assert_eq!(crate::agents::install_package(id).as_deref(), Some(package));
        assert!(NETWORK.contains(&format!("`{package}`")), "npm destination {package} is not documented");
    }
    assert!(crate::agents::install_package("cursor").is_none());
}

// The chat gateways hand this process a WebSocket URL to dial (Electron discord.ts:17 dials gateway.discord.gg; Slack's
// apps.connections.open names a host under slack.com). Only a host UNDER the provider's domain is that provider: a
// name that merely ends in its letters, or the bare domain, is someone else's.
#[test]
fn a_chat_socket_goes_only_to_a_host_under_its_providers_domain() {
    let accepts = crate::chat_http::chat_socket_destination;
    for domain in ["discord.gg", "slack.com"] {
        assert!(accepts(&format!("wss://gateway.{domain}/"), false, domain));
        assert!(!accepts(&format!("wss://evil{domain}/"), false, domain), "a lookalike name is not the provider");
        assert!(!accepts(&format!("wss://{domain}/"), false, domain), "the bare domain hands out no socket");
        assert!(!accepts(&format!("wss://.{domain}/"), false, domain));
    }
}

#[test]
fn the_html_file_viewer_runs_on_the_existing_local_preview_transport_only() {
    let viewer = include_str!("../../src/ui/file_view_page.rs");
    let host = include_str!("../../src/browser_mac.rs");
    assert!(NETWORK.contains("HTML FileViewer on Mac."));
    assert!(viewer.contains("fresh.open_page(tab, Path::new(&absolute), &place.folder)"));
    assert!(viewer.contains("sync_file_preview(host, ") && host.contains("sync_in(shared, &FILE_PREVIEW, hint, true)"));
    assert!(!viewer.contains("browser_tools::") && !viewer.contains(".navigate("));
    assert!(host.contains("WKWebsiteDataStore::nonPersistentDataStore"));
    // The preview opens no new page. Its delegate's mount must still be current,
    // and only a non-preview may queue another load in the same tab.
    let new_window = host.split_once("unsafe fn new_window(").unwrap().1
        .split_once("unsafe fn alert(").unwrap().0;
    let (ordinary, preview) = new_window.split_once("} else if current").unwrap();
    assert!(ordinary.contains(".mount_matches(self.ivars().id, self.ivars().mount.as_deref())"));
    assert!(ordinary.contains("if current && !self.ivars().preview {\n                let url = unsafe { action.request().URL() }"));
    assert!(ordinary.contains("tab.commands.push_back(Command::Load("));
    assert!(!preview.contains("Command::Load(") && preview.contains("dialogs::ask_to_open("));
    // The scheme/resource and Save paths must take the same requesting mount,
    // not the host's active tab or a token selected by the request URL.
    assert!(host.contains("h.read_preview(self.ivars().id, mount, &address)"));
    let save = include_str!("../../src/page_dialogs_mac.rs");
    assert!(save.contains(".read_preview(id, mount, address)"));
}
