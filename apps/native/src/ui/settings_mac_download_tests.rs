use super::*;
use locust_core::mac_self_update::{CommandOutput, MacUpdaterOptions, create_mac_updater};
use locust_core::update_signature::test_signing::{new_key, public, sign};
use locust_core::updates::{DOWNLOAD_FAILED_MESSAGE, DOWNLOADS, RUST_APP};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const DISK_IMAGE: &[u8] = b"the entirely made-up bytes of a Mac Locust installer";
const DOWNLOAD_PERCENT: u8 = 43;

#[derive(Debug)]
struct AppDirectory(PathBuf);

impl Drop for AppDirectory {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

struct Download {
    started: Receiver<Option<AppUpdateState>>,
    continued: mpsc::Sender<()>,
    progressed: Receiver<()>,
    settled: Receiver<AppUpdateState>,
    svc: Service,
    feed_calls: Arc<AtomicUsize>,
    _directory: Arc<AppDirectory>,
}

fn mac_download(fail: bool) -> Download {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let directory = Arc::new(AppDirectory(std::env::temp_dir().join(format!(
        "locust-settings-mac-download-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
    ))));
    std::fs::create_dir_all(&directory.0).unwrap();
    let (before, started) = mpsc::channel();
    let (continued, advance) = mpsc::channel();
    let (at_percent, progressed) = mpsc::channel();
    let (done, settled) = mpsc::channel();
    let advance = Mutex::new(advance);
    let receipts = Arc::new(Mutex::new(Vec::<AppUpdateState>::new()));
    let observed = receipts.clone();
    let feed_calls = Arc::new(AtomicUsize::new(0));
    let fetches = feed_calls.clone();
    let running = directory.clone();
    let found = format!("Locust-{NEW}-mac-arm64.dmg");
    let digest = format!("sha256:{:x}", Sha256::digest(DISK_IMAGE));
    let url = format!("{DOWNLOADS}{found}");
    // Signed as the release step signs it, with a key made for the test (update_signature.rs).
    let key = new_key();
    let signature = sign(&key, NEW, &found, digest.trim_start_matches("sha256:"));

    let updater = create_mac_updater(MacUpdaterOptions {
        current_version: OLD.to_owned(),
        arch: "arm64".to_owned(),
        bundle: directory.0.join("Locust.app"),
        cache_folder: directory.0.join("images"),
        quit: Arc::new(|| panic!("the update check must not quit")),
        pid: None,
        fetch_releases: Some(Arc::new(move || {
            fetches.fetch_add(1, Ordering::SeqCst);
            Ok(serde_json::json!([{
                "tag_name": NEW,
                "assets": [{"name": found, "browser_download_url": url,
                            "size": DISK_IMAGE.len(), "digest": digest, "locust_signature": signature,
                            "locust_app": RUST_APP}],
            }]))
        })),
        download: Some(Arc::new(move |address, file, percent| {
            let _keep_directory = &running;
            assert_eq!(address, format!("{DOWNLOADS}Locust-{NEW}-mac-arm64.dmg"));
            let receipt = observed.lock().unwrap().last().cloned();
            let published = receipt.as_ref().is_some_and(|r| r.phase == AppUpdatePhase::Available);
            let _ = before.send(receipt);
            // With the old inline check the host has not announced Available yet.
            // Refuse instead of waiting for a check that cannot return; the assertion fails.
            if !published { return Err("the download started before the release was announced".to_owned()); }
            if advance.lock().unwrap().recv().is_err() { return Err("test ended".to_owned()); }
            percent(DOWNLOAD_PERCENT);
            let _ = at_percent.send(());
            if advance.lock().unwrap().recv().is_err() { return Err("test ended".to_owned()); }
            if fail { return Err("the fixture download failed".to_owned()); }
            std::fs::write(file, DISK_IMAGE).map_err(|why| why.to_string())
        })),
        run: Some(Arc::new(|program, args| {
            match (program, args.first().copied()) {
                ("hdiutil", Some("attach")) => std::fs::create_dir_all(Path::new(args.last().unwrap()).join("Locust.app")).unwrap(),
                ("ditto", _) => std::fs::create_dir_all(args[1]).unwrap(),
                ("hdiutil", Some("detach")) | ("xattr", _) => {},
                // The image says it is the Rust app, as scripts/bundle-mac.sh writes it.
                ("plutil", _) => return CommandOutput { code: Some(0), output: format!("{RUST_APP}\n") },
                _ => panic!("the test does not run {program}"),
            }
            CommandOutput { code: Some(0), output: String::new() }
        })),
        start_swap: Some(Arc::new(|_, _| panic!("nothing is installed during the check"))),
        test_image: None,
        relaunch: Vec::new(),
        update_key: Some(public(&key)),
    });
    let svc = create_update_service(UpdateServiceOptions {
        updater: Box::new(updater) as Box<dyn UpdaterLike>,
        current_version: OLD.to_owned(),
        supported: true,
        held_back: None,
        check_only: false,
        package_url: None,
        live_mission_count: Arc::new(|| 0),
        request_quit: Arc::new(|_| panic!("an update check must not ask to restart")),
        on_state_change: Some(Arc::new(move |state| {
            receipts.lock().unwrap().push(state.clone());
            if matches!(state.phase, AppUpdatePhase::Ready | AppUpdatePhase::Failed) {
                let _ = done.send(state.clone());
            }
        })),
        every_build: false,
    });
    Download { started, continued, progressed, settled, svc, feed_calls, _directory: directory }
}

fn run_check(d: &Download) -> Runtime<State> {
    let mut rt = window(d.svc.clone());
    press(&mut rt, "settings-update-check");
    rt.frame(0.016);
    assert!(rt.state.settings_panel.update_jobs.checking(), "the actual Settings press asked the host");
    rt.update(wait_for_work);
    let available = d.svc.state();
    assert_eq!(available.phase, AppUpdatePhase::Available, "the completed press delivered the found release");
    assert_eq!(available.available_version.as_deref(), Some(NEW));
    let start = d.started.recv().expect("the real Mac updater called its downloader").expect("the host published its receipt");
    assert_eq!(start.phase, AppUpdatePhase::Available);
    assert_eq!(start.available_version.as_deref(), Some(NEW));
    frame(&mut rt);
    assert_eq!(words(&rt), "Version 0.823.0 is available. Downloading it now.");
    assert!(element(&rt, "settings-update-check").focusable, "the check returned before the downloader was released");
    assert!(rt.find("settings-update-install").is_none());
    d.continued.send(()).unwrap();
    d.progressed.recv().unwrap();
    frame(&mut rt);
    assert_eq!(words(&rt), "Downloading 0.823.0 · 43%");
    assert!(rt.find("settings-update-install").is_none());
    rt
}

// case: finds the newer release, downloads it, checks it, and stages its app beside the running one
// a-mac-updates-itself.test.ts:76–86; the app receipts are updates.ts:251–275,315–330,385–395.
#[test]
fn settings_mac_check_returns_before_the_real_updaters_download_and_shows_its_receipts() {
    let d = mac_download(false);
    let mut rt = run_check(&d);
    // A new check during the transfer must not clear the receipt or start a second install writer.
    let again = d.svc.check();
    assert_eq!(again.data().unwrap().phase, AppUpdatePhase::Downloading);
    assert_eq!(d.feed_calls.load(Ordering::SeqCst), 1);
    d.continued.send(()).unwrap();
    let final_receipt = d.settled.recv().unwrap();
    assert_eq!(final_receipt.phase, AppUpdatePhase::Ready);
    assert_eq!(final_receipt.available_version.as_deref(), Some(NEW));
    frame(&mut rt);
    assert_eq!(words(&rt), "Version 0.823.0 is downloaded and ready to install. Locust closes while it installs and opens again by itself in a minute or two.");
    assert!(element(&rt, "settings-update-install").focusable);
    assert!(d._directory.0.join(".Locust-update.app").is_dir(), "fake commands staged the verified image");
}

// case: is said as a download that failed, and nothing is left unhandled
// updates.test.ts:266–277, updates.ts:277–296,330. The fake downloader fails after its real percentage callback.
#[test]
fn settings_mac_download_failure_stays_failed_and_never_offers_install() {
    let d = mac_download(true);
    let mut rt = run_check(&d);
    d.continued.send(()).unwrap();
    let final_receipt = d.settled.recv().unwrap();
    assert_eq!(final_receipt.phase, AppUpdatePhase::Failed);
    assert_eq!(final_receipt.message.as_deref(), Some(DOWNLOAD_FAILED_MESSAGE));
    frame(&mut rt);
    assert_eq!(words(&rt), "The update could not be downloaded. Locust will try again at its next check.");
    assert!(rt.find("settings-update-install").is_none());
    assert!(element(&rt, "settings-update-check").focusable);
    frame(&mut rt);
    assert_eq!(d.svc.state(), final_receipt);
    assert_eq!(words(&rt), "The update could not be downloaded. Locust will try again at its next check.");
    assert!(!d._directory.0.join(".Locust-update.app").exists());
}

#[test]
fn job256_f1209_mac_release_reader_has_no_beta_lane_control() {
    let d = mac_download(false);
    let rt = Box::new(window(d.svc.clone()));
    assert!(rt.find("settings-update-beta-builds").is_none(), "the Mac release reader does not select a beta lane");
    assert!(rt.find("settings-update-check").is_some(), "checking for a release still works");
    assert_eq!(d.feed_calls.load(Ordering::SeqCst), 0, "showing the page did not ask for releases");
}

#[test]
fn job256_f1209_an_old_beta_press_cannot_write_or_look_on_an_updater_without_lanes() {
    let d = mac_download(false);
    let (ordinary, _host) = fake(false, false);
    let mut rt = Box::new(window(ordinary));
    let (x,y) = rt.find("settings-update-beta-builds").expect("the lane-capable stand-in still has its switch");
    rt.pointer_down(x,y);
    rt.state.settings_panel.update = d.svc.state();
    rt.state.settings_panel.update_service = Some(d.svc.clone());
    rt.pointer_up(x,y); rt.frame(0.016);
    assert!(rt.state.settings_panel.update_jobs.lane.is_none(), "the old press must not schedule a lane change");
    assert!(rt.find("settings-update-beta-builds").is_none());
    assert!(!d.svc.state().every_build);
    assert_eq!(d.feed_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn job256_f1209_a_queued_beta_choice_cannot_migrate_to_an_updater_without_lanes() {
    let d = mac_download(false);
    let (ordinary, host) = fake(false, false);
    let mut rt = Box::new(window(ordinary));
    press(&mut rt, "settings-update-check"); rt.frame(0.016);
    host.active.recv().expect("the older check is held");
    press(&mut rt, "settings-update-beta-builds"); rt.frame(0.016);
    assert_eq!(rt.state.settings_panel.update_jobs.next_lane, Some(true));
    rt.state.settings_panel.update = d.svc.state();
    rt.state.settings_panel.update_service = Some(d.svc.clone());
    host.finish.send(()).unwrap();
    rt.update(wait_for_work); frame(&mut rt);
    assert_eq!(d.feed_calls.load(Ordering::SeqCst),0,"a stale choice never looks at the new non-lane feed");
    assert!(!d.svc.state().every_build);
}
