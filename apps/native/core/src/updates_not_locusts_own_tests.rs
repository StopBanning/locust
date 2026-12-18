//! What the window says when an update is refused for its signature (Electron main c29efbfd1,
//! `main/a-windows-or-linux-update-is-locusts-own.test.ts:299-345`, "what the window says"; the change is 1e1b39a78,
//! `main/updates.ts` `on('error')` and `main/update-signature.ts` `NOT_LOCUSTS_OWN`, 13 Dec 2026). The file is about
//! Windows and Linux, but these three cases are the update service's, which a Mac copy runs too: its own updater throws
//! the same `NotLocustsOwn` for an unsigned release (mac-self-update.ts:204).
use super::test_support::*;
use super::*;
use crate::update_signature::NOT_LOCUSTS_OWN;

/// Electron's fake: a check that finds a newer version (the test's `VERSION`) from 0.883.1.
fn found() -> FakeUpdater {
    FakeUpdater::with_check(|| {
        Ok(Some(CheckForUpdatesResult {
            update_info: UpdateInfo { version: "0.884.0".into(), files: None },
            is_update_available: Some(true),
            download_result: None,
        }))
    })
}

// case: says an update was refused for not being Locust's own, in one fixed sentence of its own
#[test]
fn says_an_update_was_refused_for_not_being_locusts_own_in_one_fixed_sentence_of_its_own() {
    let updater = found();
    let service = create_update_service(default_options(updater.clone(), "0.883.1", true));
    service.check();
    updater.emit("error", Some(EventPayload::not_locusts_own("a message from somewhere, https://example.test/path")));
    assert_eq!(service.state().phase, AppUpdatePhase::Failed);
    assert_eq!(service.state().message.as_deref(), Some(NOT_LOCUSTS_OWN));
    // Electron's words (update-signature.ts on main c29efbfd1), not the refusal's own.
    assert_eq!(NOT_LOCUSTS_OWN, "The update is not signed with Locust's own key, so it was not installed.");
}

// case: offers no Restart and install once the waiting download is refused
#[test]
fn offers_no_restart_and_install_once_the_waiting_download_is_refused() {
    let updater = found();
    let service = create_update_service(default_options(updater.clone(), "0.883.1", true));
    service.check();
    updater.emit("update-downloaded", Some(EventPayload::version("0.884.0")));
    assert_eq!(service.state().phase, AppUpdatePhase::Ready);
    updater.emit("error", Some(EventPayload::not_locusts_own("refused")));
    assert_eq!(service.state().phase, AppUpdatePhase::Failed);
    assert_eq!(service.state().message.as_deref(), Some(NOT_LOCUSTS_OWN));
    let refused = service.install();
    assert_eq!(refused.error().map(|e| e.code.as_str()), Some("UPDATE_NOT_READY"));
    assert!(updater.installs().is_empty(), "nothing is installed");
    // And the next look does not bring Restart and install back for the refused download.
    service.check();
    assert_eq!(service.state().phase, AppUpdatePhase::Available);
}

// case: any other failure still says only which step failed
#[test]
fn any_other_failure_still_says_only_which_step_failed() {
    let updater = found();
    let service = create_update_service(default_options(updater.clone(), "0.883.1", true));
    service.check();
    updater.emit("error", Some(EventPayload::error("net::ERR_CONNECTION_RESET at https://dl.locust.lol/")));
    assert_eq!(service.state().phase, AppUpdatePhase::Failed);
    assert_eq!(
        service.state().message.as_deref(),
        Some("The update could not be downloaded. Locust will try again at its next check.")
    );
}

/// A Mac copy's own updater, refusing an unsigned release (mac-self-update.ts:204 throws `NotLocustsOwn`): Settings
/// says the fixed sentence, not "could not be downloaded", and nothing is downloaded.
#[test]
fn a_mac_copy_refusing_an_unsigned_release_says_it_is_not_locusts_own() {
    use crate::mac_self_update::{MacUpdaterOptions, create_mac_updater};
    use crate::update_signature::test_signing::{new_key, public};
    use std::sync::atomic::AtomicUsize;

    let root = std::env::temp_dir().join(format!("locust-not-own-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&root);
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(root.clone());
    let name = "Locust-0.884.0-mac-arm64.dmg";
    // A release with its size and digest but no signature (the list of mac-releases.json's shape).
    let list = serde_json::json!([{
        "tag_name": "0.884.0",
        "assets": [{
            "name": name,
            "browser_download_url": format!("https://dl.locust.lol/{name}"),
            "size": 4,
            "digest": format!("sha256:{}", "0".repeat(64)),
        }]
    }]);
    let downloads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&downloads);
    let updater = create_mac_updater(MacUpdaterOptions {
        current_version: "0.883.1".into(),
        arch: "arm64".into(),
        bundle: root.join("Locust.app"),
        cache_folder: root.join("cache"),
        quit: Arc::new(|| {}),
        pid: None,
        fetch_releases: Some(Arc::new(move || Ok(list.clone()))),
        download: Some(Arc::new(move |_url, _to, _on_percent| {
            counted.fetch_add(1, Ordering::SeqCst);
            Err("no download in this test".into())
        })),
        run: None,
        start_swap: None,
        test_image: None,
        relaunch: Vec::new(),
        update_key: Some(public(&new_key())),
    });
    let service = create_update_service(UpdateServiceOptions {
        updater,
        current_version: "0.883.1".into(),
        supported: true,
        held_back: None,
        check_only: false,
        package_url: None,
        live_mission_count: Arc::new(|| 0),
        request_quit: Arc::new(|_| {}),
        on_state_change: None,
        every_build: false,
    });
    service.check();
    // The download runs on its own thread (UpdateService::look); wait for its answer, a bounded number of looks.
    for _ in 0..500 {
        if service.state().phase == AppUpdatePhase::Failed {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(service.state().phase, AppUpdatePhase::Failed);
    assert_eq!(service.state().message.as_deref(), Some(NOT_LOCUSTS_OWN));
    assert_eq!(downloads.load(Ordering::SeqCst), 0, "nothing downloaded");
}
