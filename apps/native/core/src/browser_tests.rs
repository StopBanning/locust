use super::*;
use crate::{
    browser::{Host, bounded_log, resolve},
    page_preview::Pages,
};
use std::{fs, path::PathBuf, sync::atomic::AtomicUsize};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "locust-p13-test-{}",
            crate::native::uuid_v4().unwrap()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn host() -> Shared {
    let mut h = Host::default();
    h.profiles = vec![
        ("codec".into(), "Codec".into()),
        ("argon".into(), "Argon".into()),
    ];
    Arc::new(Mutex::new(h))
}
#[test]
fn addresses_match_electron_web_and_loopback_rules() {
    for (raw, url) in [
        (" https://example.com/docs ", "https://example.com/docs"),
        ("localhost:3000/app", "http://localhost:3000/app"),
        ("127.0.0.1:8000/", "http://127.0.0.1:8000/"),
        ("[::1]:8080/", "http://[::1]:8080/"),
        ("example.com", "https://example.com/"),
        ("example.com:8080/a", "https://example.com:8080/a"),
    ] {
        assert_eq!(resolve(raw, None).unwrap().as_str(), url, "{raw}");
    }
    for scheme in [
        "javascript",
        "data",
        "vbscript",
        "blob",
        "chrome",
        "chrome-extension",
        "devtools",
        "about",
        "view-source",
        "ws",
        "wss",
        "ftp",
        "mailto",
        "tel",
        "locust-page",
    ] {
        let err = resolve(&format!("{scheme}:test"), None).unwrap_err();
        assert_eq!(
            err,
            format!(
                "The {scheme}: scheme is not allowed in the Locust browser. The current page stayed open."
            )
        );
    }
    assert!(
        resolve("", None)
            .unwrap_err()
            .starts_with("Enter a web address")
    );
    assert!(resolve("http://[bad", None).is_err());
    assert!(
        resolve("file:///tmp/x.html", None)
            .unwrap_err()
            .starts_with("Local file URLs require")
    );
}
#[test]
fn workspace_paths_and_symlinks_cannot_escape() {
    let t = Temp::new();
    let workspace = t.0.join("workspace");
    fs::create_dir(&workspace).unwrap();
    let inside = workspace.join("index.html");
    fs::write(&inside, "inside").unwrap();
    let outside = t.0.join("outside.html");
    fs::write(&outside, "outside").unwrap();
    assert_eq!(
        resolve("./index.html", Some(&workspace))
            .unwrap()
            .to_file_path()
            .unwrap(),
        crate::child_paths::ordinary(&inside.canonicalize().unwrap()).unwrap()
    );
    assert_eq!(resolve("./index.html", Some(&workspace)).unwrap().to_file_path().unwrap().canonicalize().unwrap(), inside.canonicalize().unwrap());
    assert_eq!(
        resolve("index.html?q=1#part", Some(&workspace))
            .unwrap()
            .query(),
        Some("q=1")
    );
    assert!(resolve("../outside.html", Some(&workspace)).is_err());
    // Creating symlinks without elevation is Unix-only.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, workspace.join("escape.html")).unwrap();
        assert!(resolve("./escape.html", Some(&workspace)).is_err());
        std::os::unix::fs::symlink(&t.0, workspace.join("escape-dir")).unwrap();
        assert!(resolve("./escape-dir/not-yet.html", Some(&workspace)).is_err());
    }
}
#[test]
fn navigation_loads_the_requested_local_page_section() {
    let t = Temp::new();
    fs::write(t.0.join("index.html"), "<h1 id='part'>Section</h1>").unwrap();
    let mut h = Host { places: Some(Default::default()), workspace: Some(t.0.clone()), ..Default::default() };
    let id = h.add(Profile(None)).unwrap();
    for person in [true, false] {
        h.navigate(id, "./index.html?q=one%20two#part", person).unwrap();
        let Some(Command::Load(address)) = h.tabs[0].commands.pop_front() else { panic!("no load") };
        let url = url::Url::parse(&address).unwrap();
        assert_eq!(url.scheme(), "locust-page");
        assert_eq!(url.query(), Some("q=one%20two"));
        assert_eq!(url.fragment(), Some("part"));
        assert!(h.load_matches(id, &address));
        let mount = h.preview_mount(id).unwrap();
        assert_eq!(h.read_preview(id, mount, &address).status, 200);
    }
}

#[test]
fn tabs_close_select_and_keep_page_on_refusal() {
    let mut h = Host::default();
    let a = h.add(Profile(None)).unwrap();
    let b = h.add(Profile(None)).unwrap();
    assert_eq!(h.active, Some(b));
    h.navigate(a, "https://example.com", true).unwrap();
    let before = h.tabs[0].commands.len();
    assert!(h.navigate(a, "javascript:alert(1)", true).is_err());
    assert_eq!(h.tabs[0].commands.len(), before);
    h.close(b);
    assert_eq!(h.active, Some(a));
    h.close(a);
    assert_eq!(h.active, None);
}
#[test]
fn every_run_can_see_and_use_only_its_own_profile() {
    let host = host();
    let a = crate::invariants::lock(&host)
        .add(Profile(Some("codec".into())))
        .unwrap();
    let b = crate::invariants::lock(&host)
        .add(Profile(Some("argon".into())))
        .unwrap();
    let shared = crate::invariants::lock(&host).add(Profile(None)).unwrap();
    let profile = Profile(Some("codec".into()));
    assert_eq!(
        execute(
            &host,
            &profile,
            "browser_tabs",
            &json!({}),
            &|_, _| panic!("read must not ask"),
            &|| false
        )
        .unwrap()
        .as_array()
        .unwrap()
        .len(),
        1
    );
    for id in [b, shared] {
        for name in [
            "browser_open",
            "browser_console",
            "browser_network",
            "browser_back",
            "browser_forward",
        ] {
            assert!(
                execute(
                    &host,
                    &profile,
                    name,
                    &json!({"tab_id":format!("tab_{id}"),"url":"https://example.com"}),
                    &|_, _| panic!("foreign profile must be refused before approval"),
                    &|| false
                )
                .is_err()
            );
        }
    }
    assert!(crate::invariants::lock(&host).scoped(a, &profile).is_ok());
    assert!(
        crate::invariants::lock(&host)
            .add(Profile(Some("missing".into())))
            .is_err()
    );
}
#[test]
fn browser_permissions_deny_before_effect_and_recheck_closed_tabs() {
    let host = host();
    let profile = Profile(Some("codec".into()));
    let id = crate::invariants::lock(&host).add(profile.clone()).unwrap();
    let args = json!({"url":"https://example.com/","tab_id":format!("tab_{id}")});
    let asks = AtomicUsize::new(0);
    assert!(
        execute(
            &host,
            &profile,
            "browser_open",
            &args,
            &|title, detail| {
                assert_eq!(title, "Open https://example.com in the browser?");
                assert!(!detail.is_empty());
                asks.fetch_add(1, Ordering::SeqCst);
                Ok(false)
            },
            &|| false
        )
        .is_err()
    );
    assert_eq!(asks.load(Ordering::SeqCst), 1);
    assert!(crate::invariants::lock(&host).tabs[0].commands.is_empty());
    assert!(
        execute(
            &host,
            &profile,
            "browser_open",
            &args,
            &|_, _| {
                crate::invariants::lock(&host).close(id);
                Ok(true)
            },
            &|| false
        )
        .is_err()
    );
}
#[test]
fn local_tool_navigation_does_not_ask_but_cancel_and_org_refusal_win() {
    let host = host();
    let profile = Profile(Some("codec".into()));
    crate::invariants::lock(&host).add(profile.clone()).unwrap();
    let args = json!({"url":"localhost:3000"});
    assert!(
        execute(
            &host,
            &profile,
            "browser_open",
            &args,
            &|_, _| panic!("loopback is safe"),
            &|| false
        )
        .is_ok()
    );
    assert!(
        execute(
            &host,
            &profile,
            "browser_open",
            &args,
            &|_, _| panic!("cancelled"),
            &|| true
        )
        .is_err()
    );
    crate::invariants::lock(&host).refusal = Some("The browser panel is off.".into());
    assert_eq!(
        execute(
            &host,
            &profile,
            "browser_console",
            &json!({}),
            &|_, _| panic!("policy refusal"),
            &|| false
        )
        .unwrap_err(),
        "The browser panel is off."
    );
}
#[test]
fn logs_are_bounded_and_scoped_for_teammate_readers() {
    let host = host();
    let profile = Profile(Some("codec".into()));
    crate::invariants::lock(&host).add(profile.clone()).unwrap();
    {
        let mut h = crate::invariants::lock(&host);
        for i in 0..105 {
            bounded_log(&mut h.tabs[0].console, json!({"message":i}));
            bounded_log(&mut h.tabs[0].network, json!({"url":i}));
        }
    }
    for name in ["browser_console", "browser_network"] {
        let entries = execute(
            &host,
            &profile,
            name,
            &json!({}),
            &|_, _| panic!("reading logs never asks"),
            &|| false,
        )
        .unwrap();
        assert_eq!(entries.as_array().unwrap().len(), 100);
        assert_eq!(
            entries[0][if name == "browser_console" {
                "message"
            } else {
                "url"
            }],
            5
        );
    }
    assert!(
        execute(
            &host,
            &profile,
            "browser_type",
            &json!({}),
            &|_, _| panic!("unsupported mutation cannot ask or run"),
            &|| false
        )
        .is_err()
    );
}
fn page() -> (Temp, Pages, String, PathBuf) {
    let temp = Temp::new();
    let site = temp.0.join("site");
    fs::create_dir(&site).unwrap();
    let page = site.join("index.html");
    fs::write(&page, "<h1>Page</h1>").unwrap();
    let mut pages = Pages::default();
    let url = pages.url_for(&page, Some(&temp.0)).unwrap();
    (temp, pages, url, site)
}
#[test]
fn previews_have_capability_hosts_and_only_serve_the_page_folder() {
    let (t, pages, url, site) = page();
    assert_eq!(pages.read(&url, Some(&t.0)).body, b"<h1>Page</h1>");
    fs::write(t.0.join("README.md"), "outside").unwrap();
    for path in [
        "../README.md",
        "..%2fREADME.md",
        "%2e%2e/README.md",
        "%00",
        "%GG",
    ] {
        assert_ne!(
            pages
                .read(&url.replace("index.html", path), Some(&t.0))
                .status,
            200,
            "{path}"
        );
    }
    assert_eq!(
        pages
            .read("locust-page://unknown/index.html", Some(&t.0))
            .status,
        404
    );
    assert_eq!(pages.read(&url, None).status, 403);
    assert_eq!(pages.read(&url, Some(&site.join("not-there"))).status, 403);
}
#[test]
fn previews_reject_hidden_keys_secret_folders_and_resolved_aliases() {
    let (t, pages, url, site) = page();
    for dir in [".git", "secrets", "data"] {
        fs::create_dir(site.join(dir)).unwrap();
    }
    for path in [
        ".env",
        ".env.local",
        ".git/config",
        ".npmrc",
        "secrets/token.txt",
        "server.pem",
        "deploy.key",
        "id_rsa",
        "id_ed25519.pub",
        "credentials.json",
        "service-account-prod.json",
    ] {
        fs::write(site.join(path), "secret").unwrap();
        assert_eq!(
            pages
                .read(&url.replace("index.html", path), Some(&t.0))
                .status,
            403,
            "{path}"
        );
    }
    for path in [
        "data/prices.json",
        "tokens.css",
        "keyboard.js",
        "monkey.png",
    ] {
        fs::write(site.join(path), "fine").unwrap();
        assert_eq!(
            pages
                .read(&url.replace("index.html", path), Some(&t.0))
                .status,
            200,
            "{path}"
        );
    }
    // Creating symlinks without elevation is Unix-only.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(site.join(".env"), site.join("dotenv.txt")).unwrap();
        assert_eq!(
            pages
                .read(&url.replace("index.html", "dotenv.txt"), Some(&t.0))
                .status,
            403
        );
        fs::write(t.0.join("outside.txt"), "secret").unwrap();
        std::os::unix::fs::symlink(t.0.join("outside.txt"), site.join("escape.txt")).unwrap();
        assert_ne!(
            pages
                .read(&url.replace("index.html", "escape.txt"), Some(&t.0))
                .status,
            200
        );
    }
}
#[test]
fn previews_enforce_extension_size_index_and_mime() {
    let (t, mut pages, url, site) = page();
    let large = fs::File::create(site.join("large.bin")).unwrap();
    large.set_len(64 * 1024 * 1024 + 1).unwrap();
    assert_eq!(
        pages
            .read(&url.replace("index.html", "large.bin"), Some(&t.0))
            .status,
        413
    );
    fs::create_dir(site.join("sub")).unwrap();
    fs::write(site.join("sub/index.html"), "sub").unwrap();
    assert_eq!(
        pages
            .read(&url.replace("index.html", "sub/"), Some(&t.0))
            .body,
        b"sub"
    );
    assert!(pages.read(&url, Some(&t.0)).mime.starts_with("text/html"));
    fs::write(site.join("style.css"), "x").unwrap();
    assert!(
        pages
            .url_for(&site.join("style.css"), Some(&t.0))
            .unwrap_err()
            .starts_with("Only a web page")
    );
    let outside = Temp::new();
    fs::write(outside.0.join("x.html"), "x").unwrap();
    assert!(
        pages
            .url_for(&outside.0.join("x.html"), Some(&t.0))
            .is_err()
    );
}
#[test]
fn native_browser_approval_asks_and_records_without_saved_rule_store_access() {
    let channel = crate::approval::Channel::new();
    let worker = channel.clone();
    let thread = std::thread::spawn(move || {
        worker.ask_browser(
            "browser-test-mission",
            "Open another site?",
            "No field values",
            &|| false,
        )
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while channel.waiting().is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let request = channel.waiting().remove(0);
    assert_eq!(request.runtime, "browser");
    assert!(crate::approval::asks_every_time(&request));
    assert!(!crate::approval::can_save_allow_rule(&request));
    channel
        .decide(crate::approval::Answer::Decision {
            approval_id: request.approval_id,
            decision: crate::approval::Decision::Deny,
            reason: None,
        })
        .unwrap();
    assert!(!thread.join().unwrap().unwrap());
    assert_eq!(channel.take_recorded().len(), 1);
}
#[test]
fn electron_gate_categories_and_safe_search_are_preserved() {
    let trusted = std::collections::HashSet::new();
    for (action, element, key, expected) in [
        (
            "type",
            json!({"name":"Password","type":"password"}),
            "",
            "credential",
        ),
        ("type", json!({"name":"Card number"}), "", "credential"),
        ("select", json!({"name":"Bank account"}), "", "credential"),
        (
            "click",
            json!({"name":"Sign in","submit":true}),
            "",
            "submit",
        ),
        ("click", json!({"name":"Place order"}), "", "purchase"),
        ("click", json!({"name":"Send message"}), "", "send"),
        (
            "click",
            json!({"name":"Report","download":true}),
            "",
            "download",
        ),
        (
            "click",
            json!({"name":"Docs","href":"https://other.example/docs"}),
            "",
            "leave-origin",
        ),
        (
            "press",
            json!({"name":"Password","type":"password"}),
            "Enter",
            "credential",
        ),
        ("press", json!({"name":"Pay now"}), "Enter", "purchase"),
        ("press", json!({"name":"Send reply"}), "Return", "send"),
    ] {
        assert_eq!(
            crate::browser::actions::gate(action, &element, key, "https://example.com", &trusted)
                .unwrap()
                .0,
            expected,
            "{action} {element}"
        );
    }
    for (action, element, key) in [
        (
            "type",
            json!({"name":"Search documentation","type":"search"}),
            "",
        ),
        ("click", json!({"name":"Search","submit":true}), ""),
        (
            "press",
            json!({"name":"Search","role":"searchbox","submit":true}),
            "Enter",
        ),
        ("click", json!({"name":"Docs","href":"/docs"}), ""),
    ] {
        assert!(
            crate::browser::actions::gate(action, &element, key, "https://example.com", &trusted)
                .is_none(),
            "{element}"
        );
    }
}
#[test]
fn policy_browser_false_and_malformed_boolean_close_the_gate() {
    let path = std::path::Path::new("/synthetic/policy.json");
    assert_eq!(
        crate::browser::policy_refusal(&json!({"browser":false}), path).unwrap(),
        "The browser panel is off. Set by your organization (browser in /synthetic/policy.json). Nothing was started."
    );
    for value in [
        json!([]),
        json!({"browser":"true"}),
        json!({"version":2}),
        json!({"accounts":0}),
    ] {
        assert!(crate::browser::policy_refusal(&value, path).is_some());
    }
    assert!(crate::browser::policy_refusal(&json!({"browser":true}), path).is_none());
}
#[test]
fn forgetting_a_profile_closes_only_its_tabs() {
    let mut h = Host::default();
    h.profiles = vec![
        ("codec".into(), "Codec".into()),
        ("argon".into(), "Argon".into()),
    ];
    let codec = h.add(Profile(Some("codec".into()))).unwrap();
    let argon = h.add(Profile(Some("argon".into()))).unwrap();
    let shared = h.add(Profile(None)).unwrap();
    h.forget(Profile(Some("codec".into())));
    assert!(!h.tabs.iter().any(|t| t.id == codec));
    assert!(h.tabs.iter().any(|t| t.id == argon));
    assert!(h.tabs.iter().any(|t| t.id == shared));
    assert_eq!(h.forgotten, vec![Profile(Some("codec".into()))]);
}

#[test]
fn only_the_main_frame_is_held_to_the_address_rules_as_electron_does() {
    use crate::browser::navigation_is_checked;
    assert!(navigation_is_checked(true, "https://example.test/", false));
    assert!(navigation_is_checked(true, "javascript:alert(1)", false));
    // A site's own frames and about:blank are its business (Electron's will-navigate is main-frame only).
    assert!(!navigation_is_checked(false, "about:blank", false));
    assert!(!navigation_is_checked(false, "blob:https://example.test/1", false));
    assert!(!navigation_is_checked(true, "about:blank", false));
    // A preview tab may show only its own pages, frames included.
    assert!(navigation_is_checked(false, "https://elsewhere.test/", true));
    assert!(navigation_is_checked(true, "about:blank", true));
}
#[test]
fn opens_a_page_locust_runs_at_its_own_address_which_an_address_typed_in_may_not_name() {
    let t = Temp::new();
    let site = t.0.join("site");
    fs::create_dir(&site).unwrap();
    fs::write(site.join("index.html"), "<h1>Page</h1>").unwrap();
    let mut host = Host::default();
    let id = host.add(Profile(None)).unwrap();
    host.open_page(id, &site.join("index.html"), &t.0).unwrap();
    let Some(Command::Load(url)) = host.tabs[0].commands.pop_front() else { panic!("nothing was loaded") };
    assert!(url.starts_with("locust-page://") && url.ends_with("/index.html"), "{url}");
    assert_eq!(host.read_preview(id, &url, &url).body, b"<h1>Page</h1>");
    // What a person types never names the scheme, and a page outside the folder is not opened.
    assert!(host.navigate(id, &url, true).is_err());
    let outside = Temp::new();
    fs::write(outside.0.join("x.html"), "<p>").unwrap();
    assert!(host.open_page(id, &outside.0.join("x.html"), &t.0).is_err());
    assert!(host.tabs[0].commands.is_empty());
}

// case: browser-host.ts:789–805,854–878 — activity lasts through approval and clears even on refusal.
#[test]
fn a_browser_tool_exposes_its_actual_lifetime_without_changing_approval() {
    let host: Shared = Arc::default();
    {
        let mut h = crate::invariants::lock(&host);
        h.add(Profile(None)).unwrap();
        h.open = false;
    }
    let target = "https://example.com/";
    let result = execute_for_teammate(&host, &Profile(None), "buddy", "browser_open",
        &json!({"url": target}), &|_, _| {
            let h = crate::invariants::lock(&host);
            assert!(h.open, "the tool brings up the browser before the host asks");
            let (_, active) = h.activities.last_key_value().expect("a pending tool shows its action");
            assert_eq!((active.teammate.as_str(), active.action, active.detail.as_deref()),
                ("buddy", "Opening page", Some(target)));
            Ok(false)
        }, &|| false);
    assert!(result.is_err(), "the person's refusal remains binding");
    let h = crate::invariants::lock(&host);
    assert!(h.activities.is_empty(), "the rejected tool is no longer active");
    assert_eq!(h.activity_revision, 2, "both activity changes invalidate once");
    assert!(h.tabs[0].url.is_empty());
}

#[test]
fn a_page_that_cannot_be_shown_says_so_in_its_own_tab_and_wakes_the_window() {
    let woken = Arc::new(AtomicUsize::new(0));
    let mut h = Host::default();
    let (page, other) = (h.add(Profile(None)).unwrap(), h.add(Profile(None)).unwrap());
    let count = woken.clone();
    h.wake_first_tab = Some(Arc::new(move || { count.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }));
    h.cannot_show(page, "Not loaded.");
    assert_eq!(h.error.as_deref(), Some("Not loaded."));
    let failed = |h: &Host, id| h.tabs.iter().find(|t| t.id == id).unwrap().failed.clone();
    assert_eq!((failed(&h, page).as_deref(), failed(&h, other)), (Some("Not loaded."), None));
    // Trouble in a page that runs is said without calling the page a failure.
    h.say("That file was not saved: no room".into());
    assert_eq!((h.error.as_deref(), failed(&h, other)), (Some("That file was not saved: no room"), None));
    assert_eq!(woken.load(std::sync::atomic::Ordering::Relaxed), 2);
    // An answer about a page already closed is about nothing on screen.
    h.close(page);
    h.error = None;
    h.cannot_show(page, "Not loaded.");
    assert_eq!((h.error.as_deref(), failed(&h, other)), (None, None));
}

#[test]
fn a_scrolling_page_wakes_the_window_once_and_only_while_it_is_watched() {
    let woken = Arc::new(AtomicUsize::new(0));
    let mut h = Host::default();
    let page = h.add(Profile(None)).unwrap();
    let count = woken.clone();
    h.wake_first_tab = Some(Arc::new(move || { count.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }));
    let said = || woken.load(std::sync::atomic::Ordering::Relaxed);
    h.page_scrolled(page);
    assert_eq!((h.tabs[0].scrolled, said()), (false, 0), "none of it is seen in a picture");
    h.tabs[0].watched = true;
    for _ in 0..5 { h.page_scrolled(page); }
    assert_eq!((h.tabs[0].scrolled, said()), (true, 1));
    h.tabs[0].scrolled = false;
    h.page_scrolled(page);
    assert_eq!(said(), 2, "looked at since");
}

#[test]
fn a_page_is_told_from_one_whose_files_have_changed() {
    let fixture = Temp::new();
    let folder = fixture.0.canonicalize().unwrap();
    std::fs::write(folder.join("index.html"), "one").unwrap();
    let mut h = Host { places: Some(Default::default()), workspace: Some(folder.clone()), ..Default::default() };
    let page = h.add(Profile(None)).unwrap();
    h.open_page(page, std::path::Path::new("index.html"), &folder).unwrap();
    let Some(Command::Load(url)) = h.tabs[0].commands.pop_front() else { panic!("its address") };
    let style = url.replace("index.html", "style.css?v=1");
    h.page_reads(page, &url, &url);
    h.page_reads(page, &url, &style);
    assert!(!h.page_changed(page));
    std::fs::write(folder.join("style.css"), "p{}").unwrap();
    assert!(h.page_changed(page), "one that was not there when it asked");
    h.page_reads(page, &url, &style);
    assert!(!h.page_changed(page), "read again since");
    std::fs::write(folder.join("index.html"), "three").unwrap();
    assert!(h.page_changed(page));
    h.page_reads(page, &url, &url);
    std::fs::remove_file(folder.join("index.html")).unwrap();
    assert!(h.page_changed(page), "gone");
    // Whatever it asks for, there is no climbing out of its folder. Nothing is read or served here either way.
    assert_eq!(h.preview_stamp(page, &url.replace("index.html", "..%2F..%2Fetc%2Fhosts")), None);
    h.page_reads(page, &url, &url);
    for n in 0..300 { h.page_reads(page, &url, &url.replace("index.html", &format!("{n}.js"))); }
    assert!(h.page_changed(page), "too many to follow");
    // The browser's own tabs are not followed.
    h.places = None;
    h.tabs[0].read.clear();
    h.page_reads(page, &url, &url);
    assert!(h.tabs[0].read.is_empty());
    // Windows deliberately holds the mounted root so it cannot be renamed/deleted.
    // Drop the host and its capabilities before removing the fixture.
    drop(h);
    drop(fixture);
}

/// Both mounted card pages remain live, each with its own exact folder, even as another page is opened.
#[test]
fn two_mounted_pages_keep_their_own_folder_and_revoke_only_the_one_closed() {
    let a = Temp::new();
    let b = Temp::new();
    fs::write(a.0.join("index.html"), "page a").unwrap();
    fs::write(b.0.join("index.html"), "page b").unwrap();
    let mut h = Host { places: Some(Default::default()), workspace: Some(a.0.clone()), ..Default::default() };
    let one = h.add(Profile(None)).unwrap();
    h.open_page(one, &a.0.join("index.html"), &a.0).unwrap();
    let Some(Command::Load(first)) = h.tabs[0].commands.pop_front() else { panic!("first was not mounted") };
    h.workspace = Some(b.0.clone());
    let two = h.add(Profile(None)).unwrap();
    h.open_page(two, &b.0.join("index.html"), &b.0).unwrap();
    let Some(Command::Load(second)) = h.tabs[1].commands.pop_front() else { panic!("second was not mounted") };
    assert_eq!(h.read_preview(one, &first, &first).body, b"page a");
    assert_eq!(h.read_preview(two, &second, &second).body, b"page b");
    // An address is not an authority. Even a known valid token for the other page is refused.
    assert_ne!(h.read_preview(two, &second, &first).status, 200);
    assert_ne!(h.read_preview(one, &first, &second).status, 200);
    h.close(one);
    assert_eq!(h.read_preview(one, &first, &first).status, 404);
    assert_eq!(h.read_preview(two, &second, &second).body, b"page b");
}

#[test]
fn reopening_a_page_in_the_same_or_new_tab_revokes_the_old_token_even_for_the_same_folder() {
    let t = Temp::new();
    fs::write(t.0.join("index.html"), "one").unwrap();
    fs::write(t.0.join("other.html"), "two").unwrap();
    let mut h = Host { workspace: Some(t.0.clone()), ..Default::default() };
    let a = h.add(Profile(None)).unwrap();
    h.open_page(a, &t.0.join("index.html"), &t.0).unwrap();
    let Some(Command::Load(one)) = h.tabs[0].commands.pop_front() else { panic!("first page") };
    h.open_page(a, &t.0.join("other.html"), &t.0).unwrap();
    let Some(Command::Load(two)) = h.tabs[0].commands.pop_front() else { panic!("second page") };
    assert_ne!(url::Url::parse(&one).unwrap().host_str(), url::Url::parse(&two).unwrap().host_str());
    assert_eq!(h.read_preview(a, &two, &one).status, 404);
    assert_eq!(h.read_preview(a, &one, &two).status, 404, "a late prior view cannot read the new mount");
    assert_eq!(h.read_preview(a, &two, &two).body, b"two");
    let b = h.add(Profile(None)).unwrap();
    h.open_page(b, &t.0.join("index.html"), &t.0).unwrap();
    let Some(Command::Load(three)) = h.tabs[1].commands.pop_front() else { panic!("third page") };
    assert_ne!(url::Url::parse(&three).unwrap().host_str(), url::Url::parse(&two).unwrap().host_str());
    assert_eq!(h.read_preview(a, &two, &three).status, 404);
    assert_eq!(h.read_preview(b, &three, &two).status, 404);

    h.navigate(a, "https://example.test/", true).unwrap(); // only queues; no network
    assert_eq!(h.read_preview(a, &two, &two).status, 404);
    h.close(b);
    assert_eq!(h.read_preview(b, &three, &three).status, 404);
}

#[cfg(unix)]
#[test]
fn mounted_page_refuses_climbs_and_links_even_when_the_target_is_in_its_own_folder() {
    let t = Temp::new();
    let outside = Temp::new();
    fs::write(t.0.join("index.html"), "page").unwrap();
    fs::write(t.0.join("fine.txt"), "fine").unwrap();
    fs::write(outside.0.join("fine.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(t.0.join("fine.txt"), t.0.join("alias.txt")).unwrap();
    std::os::unix::fs::symlink(outside.0.join("fine.txt"), t.0.join("outside.txt")).unwrap();
    std::os::unix::fs::symlink(t.0.join("index.html"), t.0.join("alias.html")).unwrap();
    let mut h = Host { places: Some(Default::default()), workspace: Some(t.0.clone()), ..Default::default() };
    let id = h.add(Profile(None)).unwrap();
    assert!(h.open_page(id, &t.0.join("alias.html"), &t.0).is_err());
    assert!(h.navigate(id, "./alias.html", true).is_err(), "typed path must not erase the link before granting");
    h.open_page(id, &t.0.join("index.html"), &t.0).unwrap();
    let Some(Command::Load(url)) = h.tabs[0].commands.pop_front() else { panic!("no page") };
    let resource = |path| url.replace("index.html", path);
    assert_eq!(h.read_preview(id, &url, &resource("fine.txt")).body, b"fine");
    for reach in ["../index.html", "%2e%2e/index.html", "..%2findex.html", "alias.txt", "outside.txt"] {
        assert_ne!(h.read_preview(id, &url, &resource(reach)).status, 200, "{reach}");
        assert_eq!(h.preview_stamp(id, &resource(reach)), None, "{reach}");
    }
}

#[cfg(unix)]
#[test]
fn mounted_page_never_reads_the_old_folder_after_its_name_is_replaced() {
    let t = Temp::new();
    let root = t.0.join("site");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("index.html"), "old folder").unwrap();
    let mut h = Host::default();
    let id = h.add(Profile(None)).unwrap();
    h.open_page(id, &root.join("index.html"), &root).unwrap();
    let Some(Command::Load(url)) = h.tabs[0].commands.pop_front() else { panic!("no page") };
    assert_eq!(h.read_preview(id, &url, &url).body, b"old folder");
    fs::rename(&root, t.0.join("moved")).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("index.html"), "another folder").unwrap();
    assert_ne!(h.read_preview(id, &url, &url).status, 200);
    assert_eq!(h.preview_stamp(id, &url), None);
}

#[test]
fn one_card_never_tracks_the_other_cards_resource_changes() {
    let a = Temp::new();
    let b = Temp::new();
    fs::write(a.0.join("index.html"), "a").unwrap();
    fs::write(b.0.join("index.html"), "b").unwrap();
    let mut h = Host { places: Some(Default::default()), ..Default::default() };
    let one = h.add(Profile(None)).unwrap();
    let two = h.add(Profile(None)).unwrap();
    h.open_page(one, &a.0.join("index.html"), &a.0).unwrap();
    h.open_page(two, &b.0.join("index.html"), &b.0).unwrap();
    let Some(Command::Load(first)) = h.tabs[0].commands.pop_front() else { panic!("first") };
    let Some(Command::Load(second)) = h.tabs[1].commands.pop_front() else { panic!("second") };
    h.page_reads(one,&first,&first);
    for n in 0..300 {
        h.page_reads(one,&first,&second.replace("index.html", &format!("{n}.js")));
    }
    h.page_reads(two,&second,&second);
    fs::write(b.0.join("index.html"), "changed b").unwrap();
    assert!(!h.page_changed(one), "foreign token cannot enter this page's read list");
    assert!(h.page_changed(two), "its own resource did change");
}

#[test]
fn mounted_page_cannot_make_profile_root_a_page_folder_or_keep_authority_after_policy_refusal() {
    let t = Temp::new();
    let private = t.0.join("profile");
    let project = t.0.join("project");
    let reply = private.join("reply-pages").join("made-up");
    fs::create_dir_all(&reply).unwrap();
    fs::create_dir_all(&project).unwrap();
    fs::write(private.join("index.html"), "private").unwrap();
    fs::write(project.join("index.html"), "project").unwrap();
    fs::write(reply.join("index.html"), "reply").unwrap();
    let mut h = Host { data_root: Some(private.clone()), workspace: Some(project.clone()), ..Default::default() };
    let tab = h.add(Profile(None)).unwrap();
    h.open_page(tab, &project.join("index.html"), &project).unwrap();
    let Some(Command::Load(address)) = h.tabs[0].commands.pop_front() else { panic!("project") };
    assert!(h.open_page(tab, &private.join("index.html"), &private).is_err());
    assert_eq!(h.read_preview(tab, &address, &address).body, b"project");
    h.open_page(tab, &reply.join("index.html"), &reply).unwrap();
    let Some(Command::Load(address)) = h.tabs[0].commands.pop_front() else { panic!("reply") };
    assert_eq!(h.read_preview(tab, &address, &address).body, b"reply");
    h.refusal = Some("The browser panel is off.".into());
    assert_ne!(h.read_preview(tab, &address, &address).status, 200);
}

#[cfg(unix)]
#[test]
fn a_profile_reply_directory_that_points_outside_is_not_a_grant() {
    let root = Temp::new();
    let outside = Temp::new();
    fs::write(outside.0.join("index.html"), "outside").unwrap();
    std::os::unix::fs::symlink(&outside.0, root.0.join("reply-pages")).unwrap();
    let mut h = Host { data_root: Some(root.0.clone()), ..Default::default() };
    let tab = h.add(Profile(None)).unwrap();
    let linked = root.0.join("reply-pages");
    assert!(h.open_page(tab, &linked.join("index.html"), &linked).is_err());
}

#[test]
fn webview_late_load_and_history_cannot_use_a_replacement_mount_or_revoke_it() {
    let t = Temp::new();
    fs::write(t.0.join("index.html"), "first").unwrap();
    fs::write(t.0.join("other.html"), "next").unwrap();
    let mut h = Host { places: Some(Default::default()), ..Default::default() };
    let tab = h.add(Profile(None)).unwrap();
    h.open_page(tab, &t.0.join("index.html"), &t.0).unwrap();
    let first = h.preview_mount(tab).unwrap().to_owned();
    h.open_page(tab, &t.0.join("other.html"), &t.0).unwrap();
    let second = h.preview_mount(tab).unwrap().to_owned();
    assert!(!h.load_matches(tab, &first), "a late history/load cannot consume the replacement mount");
    assert!(!h.load_matches(tab, "https://example.test/"), "a stale nonlocal command is not a local grant");
    assert!(h.load_matches(tab, &second));
    assert!(!h.mount_matches(tab, Some(&first)));
    assert!(!h.preview_response_allowed(tab, Some(&first), &second), "the delayed response must use the old delegate");
    assert!(!h.preview_response_allowed(tab, Some(&second), "https://example.test/"), "a redirect cannot replace a preview with web content");
    assert!(h.preview_response_allowed(tab, Some(&second), &second));
    h.page_reads(tab, &first, &second.replace("other.html", "style.css"));
    fs::write(t.0.join("style.css"), "new style").unwrap();
    assert!(!h.page_changed(tab), "an old delegate's stamp cannot attach to the new view");
    assert_eq!(h.read_preview(tab, &first, &second).status, 404);
    assert!(!h.observed_page_url(tab, Some(&first), "https://example.test/"), "the old view must hide");
    assert_eq!(h.read_preview(tab, &second, &second).body, b"next", "the late callback must not revoke the new view");
    assert!(h.observed_page_url(tab, Some(&second), &second));
    assert!(!h.observed_page_url(tab, Some(&second), "https://example.test/"), "unexpected external commit revokes even if navigation policy was bypassed");
    assert_eq!(h.read_preview(tab, &second, &second).status, 404);
    assert!(!h.load_matches(tab, &second), "an expired history entry cannot be loaded again");
    assert!(!h.preview_response_allowed(tab, None, &second), "an ordinary view has no local grant");
    assert!(!h.observed_page_url(tab, None, &second), "an ordinary view cannot show an expired local history entry");
}

/// The page script on a page made of plain objects: `page` makes `e`, the element the ref names, and says what happened.
fn on_a_page(page: &str, args: serde_json::Value) -> (serde_json::Value, Vec<String>) {
    let probe = dom(json!({"action": "probe", "ref": "@e1"}));
    let script = format!(r#"
        const did = [];
        const make = (tagName, more = {{}}) => ({{ tagName, isConnected: true, type: '', attrs: {{}}, options: [], form: null, parent: null,
            getAttribute(n) {{ return this.attrs[n] ?? null }}, hasAttribute(n) {{ return n in this.attrs }}, focus() {{}},
            closest(list) {{ for (let at = this; at; at = at.parent) if (list.toUpperCase().split(',').includes(at.tagName)) return at; return null }},
            dispatchEvent(ev) {{ did.push(ev.type + (ev.key ? ':' + ev.key : '')); return !(ev.cancelable && this.takes) }},
            click() {{ did.push('click ' + tagName) }}, ...more }});
        globalThis.Event = class {{ constructor(type, o) {{ Object.assign(this, o, {{ type }}) }} }};
        globalThis.KeyboardEvent = globalThis.Event;
        globalThis.document = {{ getElementById: () => null }};
        const form = {{ action: 'https://a.example/', requestSubmit() {{ did.push('submit') }} }};
        {page}
        globalThis.__locustRefs = [e];
        const meta = JSON.parse({probe});
        const args = {args};
        args.expected = meta;
        let failed = null;
        try {{ {act} }} catch (why) {{ failed = why.message }}
        console.log(JSON.stringify({{ meta, did, failed, value: e.value ?? null }}));
    "#, act = include_str!("browser_dom.js").replace("ARGUMENT", "args"));
    let out = std::process::Command::new("node").arg("-e").arg(script).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let said: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let did = said["did"].as_array().unwrap().iter().map(|one| one.as_str().unwrap().to_owned()).collect();
    (said, did)
}

// A chat box that sends from its own key handler says so; submitting its form as well would send the message twice.
#[test]
fn enter_a_page_handles_itself_is_not_also_a_submit() {
    let press = |key: &str| json!({"action": "press", "ref": "@e1", "key": key});
    let (_, did) = on_a_page("const e = make('TEXTAREA', { form, takes: true });", press("Enter"));
    assert_eq!(did, ["keydown:Enter", "keyup:Enter"]);
    // One that leaves it to the browser is submitted once, whichever name the key was given.
    for key in ["Enter", "Return", "enter"] {
        let (_, did) = on_a_page("const e = make('INPUT', { form, type: 'text' });", press(key));
        assert_eq!(did, ["keydown:Enter", "submit", "keyup:Enter"], "{key}");
    }
    let (_, did) = on_a_page("const e = make('BUTTON', { form, type: 'button' });", press("Enter"));
    assert_eq!(did, ["keydown:Enter", "click BUTTON", "keyup:Enter"], "a plain button in a form never submits it");
}

// Enter on "Delete account" does what a click on it does, so it asks what a click asks.
#[test]
fn enter_on_a_button_asks_what_a_click_on_it_asks() {
    let none = std::collections::HashSet::new();
    let here = "https://a.example/settings";
    let asks = |action: &str, element: serde_json::Value, key: &str| crate::browser::actions::gate(action, &element, key, here, &none).map(|(kind, title, _)| (kind, title));
    let button = json!({"tag": "button", "role": "button", "name": "Delete account", "type": "button"});
    assert_eq!(asks("press", button.clone(), "Enter"), asks("click", button.clone(), ""));
    assert_eq!(asks("press", button.clone(), " return "), Some(("submit", "Submit \"Delete account\" on a.example?".to_owned())));
    assert_eq!(asks("press", button, "Tab"), None);
    let away = json!({"tag": "a", "role": "link", "name": "More", "href": "https://b.example/"});
    assert_eq!(asks("press", away, "Enter").map(|(kind, _)| kind), Some("leave-origin"));
}

#[test]
fn a_list_is_chosen_from_by_what_it_shows_and_never_blanked() {
    let page = "const e = make('SELECT', { value: 'US', options: [{ value: 'US', text: 'United States' }, { value: 'CA', text: ' Canada ' }] });";
    let choose = |value: &str| on_a_page(page, json!({"action": "select", "ref": "@e1", "value": value}));
    for shown in ["CA", "Canada"] {
        let (said, did) = choose(shown);
        assert_eq!((said["value"].as_str(), did), (Some("CA"), vec!["input".to_owned(), "change".to_owned()]));
    }
    let (said, did) = choose("Kanada");
    assert_eq!((said["value"].as_str(), did.len()), (Some("US"), 0));
    assert_eq!(said["failed"], "That option is not in this list. Nothing was changed.");
}

// The picture inside a submit button is that button.
#[test]
fn what_is_inside_a_button_asks_as_the_button_does() {
    let page = "const button = make('BUTTON', { form, type: 'submit', innerText: '' }); const e = make('SPAN', { attrs: { role: 'img', 'aria-label': 'Continue' }, parent: button });";
    let (said, _) = on_a_page(page, json!({"action": "click", "ref": "@e1"}));
    assert_eq!((&said["meta"]["tag"], &said["meta"]["submit"], &said["meta"]["name"]), (&json!("button"), &json!(true), &json!("Continue")));
    assert!(crate::browser::actions::gate("click", &said["meta"], "", "https://a.example/", &Default::default()).is_some());
}

#[test]
fn a_running_teammates_local_page_uses_its_own_folder_with_another_project_shown() {
    let t = Temp::new();
    let run = t.0.join("running-project");
    let shown = t.0.join("shown-project");
    fs::create_dir(&run).unwrap();
    fs::create_dir(&shown).unwrap();
    fs::write(run.join("index.html"), b"the running project").unwrap();
    fs::write(shown.join("index.html"), b"the shown project").unwrap();
    let host = host();
    let profile = Profile(Some("codec".into()));
    let id = {
        let mut h = crate::invariants::lock(&host);
        h.workspace = Some(shown.clone());
        h.add(profile.clone()).unwrap()
    };
    let result = execute_for_run(&host, &profile, "codec", "browser_open",
        &json!({"url":"index.html","tab_id":format!("tab_{id}")}), Some(&run),
        &|_, _| panic!("the already authorized local project needs no web approval"), &|| false).unwrap();
    assert_eq!(url::Url::parse(result["opened"].as_str().unwrap()).unwrap().to_file_path().unwrap()
        .canonicalize().unwrap(), run.join("index.html").canonicalize().unwrap());
    let mut h = crate::invariants::lock(&host);
    let Some(Command::Load(mount)) = h.tabs[0].commands.pop_front() else { panic!("missing local mount") };
    assert_eq!(h.read_preview(id, &mount, &mount).body, b"the running project");
    assert!(h.preview_belongs_to(id, &mount, &run));
    assert!(!h.preview_belongs_to(id, &mount, &shown));
    assert_eq!(h.workspace.as_deref(), Some(shown.as_path()));
    let other = crate::child_paths::ordinary(&shown.join("index.html").canonicalize().unwrap()).unwrap();
    let other = url::Url::from_file_path(other).unwrap().to_string();
    drop(h);
    assert!(execute_for_run(&host, &profile, "codec", "browser_open",
        &json!({"url":other,"tab_id":format!("tab_{id}")}), Some(&run),
        &|_, _| panic!("a different local project cannot ask its way into the mount"), &|| false).is_err());
    let mut h = crate::invariants::lock(&host);
    assert!(h.tabs[0].commands.is_empty());
    assert_eq!(h.read_preview(id, &mount, &mount).body, b"the running project");
    h.navigate(id, "index.html", true).unwrap();
    let Some(Command::Load(person_mount)) = h.tabs[0].commands.pop_front() else { panic!("missing chooser mount") };
    assert_eq!(h.read_preview(id, &person_mount, &person_mount).body, b"the shown project");
    assert!(!h.preview_belongs_to(id, &person_mount, &run));
}
