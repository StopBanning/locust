use super::*;
use rune::{Env, Runtime};
use std::sync::Arc;

fn window() -> Runtime<State> {
    let spec = main_window_spec((850.0, 570.0));
    Runtime::new((spec.init)(), spec.view, spec.size, Env::new(true, 1.0))
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

// case: draws its children while nothing has failed
#[test]
fn the_main_entry_draws_its_app_without_a_failure() {
    let mut rt = window();
    rt.frame(0.0);
    assert!(rt.find("app-body").is_some());
    assert!(rt.find("window-failed").is_none());
}

// case: once a render throws, says what happened and offers the reload
#[test]
fn a_fault_replaces_the_window_and_has_no_native_panic_details() {
    let mut rt = window();
    rt.frame(0.0);
    rt.update(|s, _| s.window_fallback.fail_next.set(true));
    rt.frame(0.0);
    assert_eq!(
        words(&rt),
        [
            "Locust could not draw this window",
            "Your conversations and teammates are saved. Reloading draws the window again.",
            "Reload the window",
        ],
    );
    assert!(rt.find("app-body").is_none());
    assert!(rt.find("window-reload").is_some());
}

#[test]
fn unrelated_redraws_do_not_try_the_failed_view_again() {
    let mut rt = window();
    rt.update(|s, _| s.window_fallback.fail_next.set(true));
    rt.frame(0.0);
    rt.update(|s, _| s.appearance = Some(false));
    rt.frame(0.0);
    assert!(rt.find("window-failed").is_some());
    assert!(rt.find("app-body").is_none());
}

// The child owns its profile and does not start the app's process-wide hosts.
fn isolated_store(test: &str) -> Option<store::Store> {
    const CHILD: &str = "LOCUST_WINDOW_FALLBACK_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root = std::env::temp_dir().join(format!("locust-window-fallback-{}-{test}", std::process::id()));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .env("LOCUST_NATIVE_ENGINE", "1")
            .env("LOCUST_NATIVE_DATA", root.join("native"))
            .env("LOCUST_ELECTRON_DATA", root.join("electron"))
            .status().unwrap();
        let _ = std::fs::remove_dir_all(root);
        assert!(status.success(), "isolated main window profile test: {test}");
        return None;
    }
    Some(store::Store::local().unwrap())
}

fn saved_row() -> composer::QueuedRow {
    composer::QueuedRow {
        id: "waiting-new-profile".into(),
        key: "mission-saved".into(),
        text: "a queued draft stays on disk".into(),
        origin: composer::Origin::Person,
        attachments: Vec::new(), issue: None, restored: false,
        held: None, retry_at: None, wait_for: None, tries: None,
    }
}

fn wait_for_queue_read(rt: &mut Runtime<State>, wake: &std::sync::mpsc::Receiver<()>, what: &str) {
    assert!(rt.state.queue_io.reading(), "{what} never started the saved-queue read");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.queue_io.reading() {
        // Other startup jobs share this waker; only the real queue poll can finish the read.
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(!left.is_zero(), "{what}: saved-queue read did not finish");
        wake.recv_timeout(left).unwrap_or_else(|e| panic!("{what}: saved-queue read did not finish: {e}"));
        rt.update(|s, tx| { crate::composer_wiring::poll_queue_io(s, tx); });
    }
    rt.frame(0.0);
}

#[test]
fn reload_reads_saved_state_and_keeps_the_browser_host() {
    // case: WindowFallback.tsx:37; conversationQueue.ts:15–20; a-restored-queue-waits-for-send.test.ts:21 — Reload reads, but does not send, the saved queue.
    let Some(store) = isolated_store("window_fallback::tests::reload_reads_saved_state_and_keeps_the_browser_host") else { return; };
    let (wake, ready) = std::sync::mpsc::channel();
    let mut rt = window();
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        super::super::setup_presentation(s, Arc::new(move || { let _ = wake.send(()); }), false);
    });
    let browser = rt.state.browser.host.clone();
    rt.update(|s, _| {
        s.draft.replace_text("old window state");
        s.window_fallback.fail_next.set(true);
    });
    rt.frame(0.0);
    assert!(rt.find("window-failed").is_some());

    // A saved change between the fault and Reload proves we do not just retry the same State.
    let mut prefs = workspace_settings::load_appearance(&store);
    prefs.theme = workspace_settings::ThemeChoice::Light;
    workspace_settings::save_appearance(&store, prefs).unwrap();
    composer::write_queue(&store, &[saved_row()]).unwrap();
    let (x, y) = rt.find("window-reload").expect("Reload button on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);

    assert!(rt.find("window-failed").is_none());
    assert!(rt.find("app-body").is_some());
    assert_eq!(rt.state.appearance, Some(false));
    assert_eq!(rt.state.engine, Some(Kind::Native), "Reload does not replace the running engine");
    assert!(rt.state.draft.text.is_empty());
    wait_for_queue_read(&mut rt, &ready, "Reload");
    assert_eq!(rt.state.queue_rows.len(), 1);
    assert_eq!(rt.state.queue_rows[0].text, "a queued draft stays on disk");
    assert!(rt.state.queue_rows[0].restored, "a reload does not auto-send the saved draft");
    assert_eq!(composer::read_queue(&store).unwrap()[0].text, "a queued draft stays on disk");
    assert!(Arc::ptr_eq(&browser, &rt.state.browser.host));
    assert_eq!(workspace_settings::load_appearance(&store), prefs);
}

// case: useConversationQueue.ts:9–18; conversationQueue.ts:15–19 — mounting starts the real disk read and publishes restored rows.
#[test]
fn starting_the_window_reads_its_saved_queue_without_a_send() {
    let Some(store) = isolated_store("window_fallback::tests::starting_the_window_reads_its_saved_queue_without_a_send") else { return; };
    let expected = saved_row();
    composer::write_queue(&store, &[expected.clone()]).unwrap();
    let (wake, ready) = std::sync::mpsc::channel();
    let mut rt = window();
    rt.update(|s, _| {
        s.engine = Some(Kind::Native);
        s.browser.initialized = true;
        super::super::setup_presentation(s, Arc::new(move || { let _ = wake.send(()); }), true);
    });
    wait_for_queue_read(&mut rt, &ready, "the window's startup");
    let [restored] = rt.state.queue_rows.as_slice() else { panic!("startup did not restore exactly one row"); };
    assert_eq!(restored.id, expected.id);
    assert_eq!(restored.key, expected.key);
    assert_eq!(restored.text, expected.text);
    assert!(restored.restored);
    assert!(rt.state.flight.is_none());
    assert!(!rt.state.sending.is_pending());
    assert_eq!(composer::read_queue(&store).unwrap()[0].id, expected.id);
}

#[test]
fn a_failed_window_does_not_poll_its_hidden_tools() {
    let mut rt = window();
    rt.update(|s, _| {
        s.demo = true;
        s.browser.initialized = true;
        s.window_fallback.fail_next.set(true);
    });
    rt.frame(0.0);
    assert!(rt.find("window-failed").is_some());
    let poll = main_window_spec((850.0, 570.0)).poll.unwrap();
    rt.update(|s, tx| {
        let before = s.frame_clock;
        assert!(!poll(s, 42.0, tx));
        assert_eq!(s.frame_clock, before, "the hidden main view was not polled");
    });
}

#[test]
fn the_recovery_screen_centres_its_single_outlined_button() {
    // Source-only look check: Electron shell.css:23019–23065 and tokens.css:223,231,234,583.
    let mut rt = window();
    rt.update(|s, _| s.window_fallback.fail_next.set(true));
    rt.frame(0.0);
    let all = rt.elements();
    let node = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let screen = node("window-failed");
    let button = node("window-reload");
    assert_eq!(screen.role, "alert");
    assert_eq!(screen.rect[2..], [850.0, 570.0]);
    assert_eq!(button.role, "button");
    assert_eq!(button.opacity, 1.0, "the recovery control shows in the first frame");
    assert!(button.focusable);
    assert_eq!(button.radius, 7.0);
    assert_eq!(button.border_width, 1.0);
    let centered = |rect: [f32; 4]| (rect[0] + rect[2] / 2.0 - 425.0).abs() < 0.5;
    assert!(centered(node("window-failed-title").rect));
    assert!(centered(node("window-failed-body").rect));
    assert!(centered(button.rect));
    assert!(node("window-failed-title").rect[1] < node("window-failed-body").rect[1]);
    assert!(node("window-failed-body").rect[1] < button.rect[1]);
    assert_eq!(all.iter().filter(|e| e.role == "button").count(), 1);
}
