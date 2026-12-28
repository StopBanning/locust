//! Speed 1, row 2: a resting window does no disk reads for the browser, and an open browser still sees a changed folder.
use super::*;

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Dirs(std::path::PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dirs() -> Dirs {
    let root = std::env::temp_dir().join(format!(
        "locust-browser-rest-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    for sub in ["native", "electron", "one", "two"] {
        std::fs::create_dir_all(root.join(sub)).unwrap();
    }
    Dirs(root)
}

fn reads() -> usize {
    READS.with(|n| n.get())
}

/// A window with a teammate selected whose folder is `folder`, over the data in `d`.
fn window(d: &Dirs, folder: &str) -> State {
    let mut s = State::default();
    s.data = Some(crate::store::Store::new(d.0.join("native"), d.0.join("electron")).unwrap());
    s.teammates = vec![Teammate {
        id: "scout".into(),
        name: "Scout".into(),
        role: String::new(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: String::new(),
        folder: Some(d.0.join(folder).to_string_lossy().into_owned()),
    }];
    s.conversations.insert("scout".into(), Default::default());
    s
}

#[test]
fn a_closed_browser_reads_nothing_at_rest() {
    let d = dirs();
    let mut s = window(&d, "one");
    let before = reads();
    for _ in 0..100 {
        assert_eq!(keep_up(&mut s), RESTING, "closed with no tabs, it looks again only once a second");
    }
    assert_eq!(reads(), before, "a hundred resting polls read nothing from disk");
    assert_eq!(crate::invariants::lock(&s.browser.host).workspace, None);
}

#[test]
fn an_open_browser_reads_once_a_second_and_sees_a_changed_folder_at_once() {
    let d = dirs();
    let mut s = window(&d, "one");
    crate::invariants::lock(&s.browser.host).open = true;
    let before = reads();
    assert_eq!(keep_up(&mut s), BUSY);
    let one = d.0.join("one").canonicalize().unwrap();
    assert_eq!(crate::invariants::lock(&s.browser.host).workspace.as_deref(), Some(one.as_path()));
    let after_first = reads();
    assert!(after_first > before);
    for _ in 0..100 {
        keep_up(&mut s);
    }
    assert_eq!(reads(), after_first, "polls within the second read nothing more");
    // The person moves the teammate to another folder: the next poll looks it up.
    s.teammates[0].folder = Some(d.0.join("two").to_string_lossy().into_owned());
    keep_up(&mut s);
    let two = d.0.join("two").canonicalize().unwrap();
    assert_eq!(crate::invariants::lock(&s.browser.host).workspace.as_deref(), Some(two.as_path()));
}

#[test]
fn a_resting_window_s_poll_looks_at_the_browser_again_only_once_a_second() {
    let d = dirs();
    let mut s = window(&d, "one");
    TEST_ATTACHED.with(|a| a.set(true));
    // Past the first poll's setup, which installs this window's browser as every later turn's browser tools
    // (`browser_tools::install`, kept for the whole process): left installed by a test, each Codex turn any other test
    // started afterwards carried `mcp_servers.locust_browser`, which the fake agent refuses outside read-only, and six
    // window tests failed in the whole-package run (harden-1, 27 Nov). This test is about how soon poll looks again.
    s.browser.initialized = true;
    let before = reads();
    poll(&mut s, &mut Tx::default());
    assert_eq!(s.browser.look_again, RESTING, "not every 100 ms while the browser is closed");
    assert_eq!(reads(), before);
    crate::invariants::lock(&s.browser.host).open = true;
    poll(&mut s, &mut Tx::default());
    assert_eq!(s.browser.look_again, BUSY, "an open browser follows its pages");
}

#[test]
fn a_closed_browser_with_a_sign_ins_list_still_looks_again_only_once_a_second() {
    let d = dirs();
    let mut s = window(&d, "one");
    // A teammate's own sign-ins were listed while the browser was open; it is closed now, with no tabs.
    crate::invariants::lock(&s.browser.host).profiles = vec![("scout".into(), "Scout".into())];
    assert_eq!(keep_up(&mut s), RESTING, "the list is kept up to date, but nothing shows that needs 100 ms");
    let h = crate::invariants::lock(&s.browser.host);
    assert!(h.profiles.is_empty(), "the list was read again: no teammate in this data folder has its own sign-ins");
}

#[test]
fn a_closed_browser_s_tabs_are_looked_at_once_a_second_unless_one_is_at_work() {
    let d = dirs();
    let mut s = window(&d, "one");
    let host = s.browser.host.clone();
    let tab = crate::invariants::lock(&host).add(Profile(None)).unwrap();
    crate::invariants::lock(&host).open = false;
    let settle = |loading: bool| {
        let mut h = crate::invariants::lock(&host);
        let t = h.tabs.iter_mut().find(|t| t.id == tab).unwrap();
        t.commands.clear();
        t.loading = loading;
    };
    settle(false);
    assert_eq!(keep_up(&mut s), RESTING, "left behind, it needs no 100 ms");
    settle(true);
    assert_eq!(keep_up(&mut s), BUSY, "a page still loading");
    settle(false);
    crate::invariants::lock(&host).tabs[0].commands.push_back(crate::browser::Command::Reload);
    assert_eq!(keep_up(&mut s), BUSY, "a press not yet carried out");
    settle(false);
    let ticket = crate::invariants::lock(&host).begin_activity(crate::browser::Activity { teammate: "scout".into(), action: "reads", detail: None });
    // The person closes the browser while the teammate still works in it.
    crate::invariants::lock(&host).open = false;
    assert_eq!(keep_up(&mut s), BUSY, "a teammate at work");
    crate::invariants::lock(&host).end_activity(ticket);
    assert_eq!(keep_up(&mut s), RESTING);
    crate::invariants::lock(&host).open = true;
    assert_eq!(keep_up(&mut s), BUSY, "opened again");
}

#[test]
fn other_frames_do_not_queue_a_trail_of_browser_wakes() {
    let mut rt = rune::Runtime::new(State::default(), |_, _| col(), (300.0, 200.0), rune::Env::new(true, 1.0));
    rt.state.browser.initialized = true;
    // Test this browser's timing on the real Rune clock, not macOS's native view attachment.
    rt.poll = Some(|s, now, tx| {
        s.frame_clock = now;
        plan_next_look(s, tx);
        false
    });
    {
        let mut h = crate::invariants::lock(&rt.state.browser.host);
        h.add(Profile(None)).unwrap();
        h.open = true;
    }
    rt.frame(0.0);
    let first = rt.wake_deadline().unwrap();
    assert_eq!(first, BUSY.as_secs_f64());
    for _ in 0..9 { rt.frame(0.01); }
    assert_eq!(rt.wake_deadline(), Some(first));
    rt.frame(0.02);
    assert!(rt.wake_deadline().unwrap() >= 0.2, "a tab is polled again when its deadline passes");
}

// Where no browser view can live (no Mac), the panel's poll asks the window for no wake: there is nothing to follow, and a
// look each second kept a resting window framing (122 times a minute on Linux, Speed 3's minute test on PR #13).
#[cfg(not(target_os = "macos"))]
#[test]
fn with_no_browser_view_to_follow_the_poll_asks_no_wake() {
    let d = dirs();
    let mut s = window(&d, "one");
    // Set up already, so the poll installs no browser tools for the whole test process.
    s.browser.initialized = true;
    let mut rt = rune::Runtime::new(s, |_, _| rune::col(), (400.0, 300.0), rune::Env::new(true, 1.0));
    rt.update(|s, tx| {
        poll(s, tx);
    });
    assert_eq!(rt.wake_deadline(), None, "no wake asked for a browser with no view");
    // It still kept the host up to date (keep_up), which a page reads its folder through.
    assert_eq!(rt.state.browser.look_again, RESTING, "the poll looked, it only asked no wake");
}

// Job 135 D: no native view needs a follow-up poll before a tab exists.
#[test]
fn a_mounted_tabless_browser_requests_no_timed_poll() {
    let mut rt = rune::Runtime::new(State::default(), |_, _| col(), (300.0, 200.0), rune::Env::new(true, 1.0));
    rt.poll = Some(|s, now, tx| {
        s.frame_clock = now;
        plan_next_look(s, tx);
        false
    });
    rt.frame(0.0);
    assert_eq!(rt.wake_deadline(), None, "tabless browser must not request a timed poll");
    crate::invariants::lock(&rt.state.browser.host).open = true;
    rt.frame(0.01);
    assert_eq!(rt.wake_deadline(), None, "open but tabless also needs no timed poll");
    let id = crate::invariants::lock(&rt.state.browser.host).add(Profile(None)).unwrap();
    rt.frame(0.01);
    assert!(rt.wake_deadline().is_some(), "a new tab must be followed");
    {
        let mut h = crate::invariants::lock(&rt.state.browser.host);
        h.tabs.retain(|tab| tab.id != id);
    }
    rt.frame(1.0);
    assert_eq!(rt.wake_deadline(), None, "the last tab's wake must not recur");
}

// Electron browser-host.ts:398–426 applies bounds to the native child view.
#[test]
fn a_native_browser_frame_is_only_pushed_when_it_changes() {
    let mut frame = NativeFrame::default();
    let mut sent = Vec::new();
    let unchanged = [1.0, 5.0, 10.0, 20.0];
    let moved = [1.0, 6.0, 10.0, 20.0];
    for next in [unchanged, unchanged, moved, moved] {
        frame.apply(next, |f| sent.push(f));
    }
    assert_eq!(sent, [unchanged, moved], "no redundant native frame writes; a moved tab still receives its new bounds");
}

// Electron browser-host.ts:654–664 notifies state immediately on a new tab.
#[test]
fn the_host_wakes_once_on_the_first_tab_and_again_after_the_last_closes() {
    let mut host = crate::browser::Host::default();
    let wakes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = wakes.clone();
    host.wake_first_tab = Some(std::sync::Arc::new(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }));
    host.add(Profile(None)).unwrap();
    host.add(Profile(None)).unwrap();
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
    host.tabs.clear();
    host.add(Profile(None)).unwrap();
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 2);
}
