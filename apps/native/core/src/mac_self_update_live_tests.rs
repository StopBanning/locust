//! The Rust app keeps updating itself (Cutover 2 row 4): `this_mac` with its real seams, the download, the commands
//! that open the disk image and copy its app, the swap started apart from the app, and the quit that lets it run.
//! Electron's `main/mac-self-update.ts` is the model.
//!
//! Nothing here fetches from the network or goes near /Applications. The releases list and the disk image are served
//! by a file server on 127.0.0.1 in this test process; the release's address is Locust's own downloads address, which
//! only this crate's test build sends to that server (`fetch_address`). The app being replaced is a copy of this test
//! binary inside a `Locust.app` in a temp folder, run as the app would run: `this_mac` finds that bundle from its own
//! path. `open`, which the swap script calls to reopen Locust, is a stand-in that writes down what it was asked to open.

use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Set only on the copy of this binary the end-to-end test runs as the app: the releases list's address.
const CHILD_FEED: &str = "LOCUST_TEST_SELF_UPDATE_FEED";
const NEW_VERSION: &str = "999.0.0";

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("self-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" }
}

/// A file server on this machine only, for as long as the test runs: each path answers with its bytes, anything else
/// with 404. Returns its address (`http://127.0.0.1:<port>`).
fn serve(files: HashMap<String, Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut chunk = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&chunk[..n]),
                }
            }
            let line = String::from_utf8_lossy(&request).lines().next().unwrap_or_default().to_owned();
            let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
            let (status, body) = match files.get(&path) {
                Some(body) => ("200 OK", body.clone()),
                None => ("404 Not Found", b"not here".to_vec()),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    base
}

fn write_executable(path: &Path, body: &str) {
    std::fs::write(path, body).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// macOS can leave an image attached after making it (scripts/bundle-mac.sh `let_go_of_image`), and it then holds memory
/// until the Mac restarts. This one's own disk is let go, and nobody else's.
fn let_go_of(image: &Path) {
    let hdiutil = |args: &[&str]| Command::new("/usr/bin/hdiutil").args(args).output().unwrap();
    let ours = || {
        let said = String::from_utf8_lossy(&hdiutil(&["info"]).stdout).into_owned();
        let mut mine = false;
        said.lines().find_map(|line| {
            if let Some(path) = line.strip_prefix("image-path") {
                let path = Path::new(path.trim_start_matches([' ', ':']));
                mine = path == image || path.canonicalize().ok().is_some_and(|path| image.canonicalize().ok() == Some(path));
            }
            (mine && line.starts_with("/dev/disk")).then(|| line.split_whitespace().next().unwrap_or_default().to_owned())
        })
    };
    for _ in 0..3 {
        let Some(disk) = ours() else { return };
        if !hdiutil(&["detach", &disk, "-force"]).status.success() {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    assert_eq!(ours(), None, "{} is still attached", image.display());
}

/// A disk image holding a `Locust.app` whose executable says `marker`, as a release's would: the Rust app's own, which
/// says so in its Info.plist as scripts/bundle-mac.sh has it say, or Electron's, which has no such key.
fn release_image(root: &Path, marker: &str, rust: bool) -> PathBuf {
    let source = root.join("release-source");
    let _ = std::fs::remove_dir_all(&source);
    let mark = if rust { format!("<key>{APP_KEY}</key><string>{RUST_APP}</string>") } else { String::new() };
    let app = source.join("Locust.app/Contents");
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    std::fs::write(
        app.join("Info.plist"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>lol.locust.test.self-update</string>\
             <key>CFBundleExecutable</key><string>locust-native</string>{mark}</dict></plist>"
        ),
    )
    .unwrap();
    write_executable(&app.join("MacOS/locust-native"), marker);
    let image = root.join(format!("Locust-{NEW_VERSION}-mac-{}.dmg", arch()));
    // macOS refuses one now and then with "Directory not empty" while other images are being made, and makes it when asked
    // again (as scripts/bundle-mac.sh does). Not -quiet: that hides why.
    for tries_left in (0..5).rev() {
        let made = Command::new("/usr/bin/hdiutil")
            .args(["create", "-volname", "Locust", "-format", "UDZO", "-ov", "-srcfolder"])
            .arg(&source)
            .arg(&image)
            .output()
            .unwrap();
        let_go_of(&image);
        if made.status.success() {
            break;
        }
        let said = String::from_utf8_lossy(&made.stderr).into_owned();
        assert!(tries_left > 0 && said.contains("Directory not empty"), "{said}");
    }
    image
}

/// The copy of this test binary that runs as the app: it is `this_mac`'s caller, exactly as the window's update service
/// is (updates.rs `this_copys_update_service`). Ignored unless the end-to-end test below starts it.
#[test]
#[ignore = "run only as the app, by the_app_downloads_a_newer_locust_from_its_feed_swaps_it_in_after_it_quits_and_opens_it"]
fn as_the_app() {
    let Ok(feed) = std::env::var(CHILD_FEED) else { return };
    let mut updater = this_mac(&feed, env!("CARGO_PKG_VERSION")).expect("a Locust.app in a folder this copy can write");
    let percents: Arc<Mutex<Vec<f64>>> = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&percents);
    updater.on(
        "download-progress",
        Arc::new(move |payload: Option<EventPayload>| {
            if let Some(percent) = payload.and_then(|p| p.percent) {
                seen.lock().unwrap().push(percent);
            }
        }),
    );
    let found = updater.check_for_updates().expect("the releases list answers").expect("a result");
    println!("found {}", found.update_info.version);
    updater.download_update().expect("downloaded, checked against the release and staged");
    println!("staged, last percent {:?}", percents.lock().unwrap().last());
    updater.quit_and_install(Some(true), Some(true));
    // The app quits as the swap is handed over. A copy still here has not, and the swap would wait on it.
    println!("still running after quit_and_install");
    std::thread::sleep(Duration::from_secs(90));
    std::process::exit(3);
}

#[test]
fn the_app_downloads_a_newer_locust_from_its_feed_swaps_it_in_after_it_quits_and_opens_it() {
    let root = temp_root("live");
    let marker = format!("#!/bin/sh\n# the new Locust {NEW_VERSION}\n");
    let image = release_image(&root, &marker, true);
    let image_bytes = std::fs::read(&image).unwrap();
    let image_name = image.file_name().unwrap().to_string_lossy().into_owned();

    // The releases list, the shape `newer_mac_release` reads, with the image at Locust's downloads address, signed as
    // the release step signs it with a key made for this test, whose public half the app is given (`TEST_UPDATE_KEY`).
    let key = crate::update_signature::test_signing::new_key();
    let digest = format!("{:x}", Sha256::digest(&image_bytes));
    let releases = serde_json::json!([{
        "tag_name": NEW_VERSION,
        "assets": [{
            "name": image_name,
            "browser_download_url": format!("{}{image_name}", crate::updates::DOWNLOADS),
            "size": image_bytes.len(),
            "digest": format!("sha256:{digest}"),
            "locust_signature": crate::update_signature::test_signing::sign(&key, NEW_VERSION, &image_name, &digest),
            "locust_app": RUST_APP,
        }]
    }]);
    let mut files = HashMap::new();
    files.insert("/releases".to_owned(), serde_json::to_vec(&releases).unwrap());
    files.insert(format!("/{image_name}"), image_bytes.clone());
    let base = serve(files);

    // This copy, as the app: the test binary inside a Locust.app, in a folder it can write.
    let apps = root.join("Apps");
    let macos = apps.join("Locust.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    let running = macos.join("locust-native");
    std::fs::copy(std::env::current_exe().unwrap(), &running).unwrap();

    // `open`, as the swap script calls it, writes down what it was asked to open.
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let opened = root.join("opened.txt");
    write_executable(&bin.join("open"), &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", opened.display()));

    let data = root.join("data");
    let mut child = Command::new(&running)
        .args(["mac_self_update::live_tests::as_the_app", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env(CHILD_FEED, format!("{base}/releases"))
        .env(TEST_DOWNLOADS, &base)
        .env(TEST_UPDATE_KEY, crate::update_signature::test_signing::public_spki(&key))
        .env("LOCUST_NATIVE_DATA", &data)
        .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut said = String::new();
    let _ = child.stdout.take().unwrap().read_to_string(&mut said);
    let _ = child.stderr.take().unwrap().read_to_string(&mut said);
    let status = status.unwrap_or_else(|| panic!("the app never quit once the swap was handed over: {said}"));
    assert!(said.contains(&format!("found {NEW_VERSION}")), "{said}");
    assert!(said.contains("staged, last percent Some(100.0)"), "{said}");
    assert!(!said.contains("still running"), "{said}");
    assert!(status.success(), "{status:?}: {said}");

    // The download stayed in the app's own data folder, the bytes the release states.
    assert_eq!(std::fs::read(data.join("mac-updates").join(&image_name)).unwrap(), image_bytes);

    // The swap, once the app had gone: the new app in the old one's place, and opened.
    let deadline = Instant::now() + Duration::from_secs(30);
    // The file is there a moment before its line is.
    while !std::fs::read_to_string(&opened).is_ok_and(|said| said.ends_with('\n')) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let app = apps.join("Locust.app");
    assert_eq!(std::fs::read_to_string(&opened).unwrap_or_default().trim(), app.display().to_string(), "{said}");
    assert_eq!(std::fs::read_to_string(&running).unwrap(), marker);
    assert!(!apps.join(".Locust-update.app").exists());
    assert!(!apps.join("Locust.app.replaced").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// A PAIR OF IMAGES, one the Rust app's and one Electron's: the same name, version and signing key, real disk images
/// opened by the real `hdiutil`, `plutil` and `ditto`. Only the Rust one is taken, whatever the list says of the other,
/// and the running app is the same, byte for byte, after each refusal.
#[test]
fn an_electron_image_signed_with_the_same_key_is_refused_on_the_list_and_again_once_opened_and_the_running_app_is_untouched() {
    let root = temp_root("pair");
    let key = crate::update_signature::test_signing::new_key();
    let image_name = format!("Locust-{NEW_VERSION}-mac-{}.dmg", arch());
    let running = root.join("Apps/Locust.app/Contents/MacOS/locust-native");
    std::fs::create_dir_all(running.parent().unwrap()).unwrap();
    std::fs::write(&running, "the running Locust").unwrap();
    let staged = root.join("Apps/.Locust-update.app");

    // (the image is the Rust app's, the list says so) -> the refusal, and whether the image was fetched to find it out
    for (rust, listed, refused, fetched) in [
        (false, None, Some(ENTRY_NOT_RUST), false),
        (false, Some("electron"), Some(ENTRY_NOT_RUST), false),
        (false, Some(RUST_APP), Some(IMAGE_NOT_RUST), true),
        (true, None, Some(ENTRY_NOT_RUST), false),
        (true, Some(RUST_APP), None, true),
    ] {
        let case = format!("the Rust image: {rust}, the list says: {listed:?}");
        let marker = if rust { "the new Rust Locust" } else { "an Electron Locust" };
        let image = release_image(&root, marker, rust);
        let bytes = std::fs::read(&image).unwrap();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let mut list = serde_json::json!([{
            "tag_name": NEW_VERSION,
            "assets": [{
                "name": image_name,
                "browser_download_url": format!("{}{image_name}", crate::updates::DOWNLOADS),
                "size": bytes.len(),
                "digest": format!("sha256:{digest}"),
                "locust_signature": crate::update_signature::test_signing::sign(&key, NEW_VERSION, &image_name, &digest),
            }]
        }]);
        if let Some(listed) = listed {
            list[0]["assets"][0]["locust_app"] = listed.into();
        }
        let (downloads, swaps, quits, ran) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)), Arc::new(Mutex::new(Vec::new())));
        let (downloads_in, swaps_in, quits_in, ran_in) = (downloads.clone(), swaps.clone(), quits.clone(), ran.clone());
        let updater = create_mac_updater(MacUpdaterOptions {
            current_version: "0.883.0".into(),
            arch: arch().into(),
            bundle: root.join("Apps/Locust.app"),
            cache_folder: root.join("cache"),
            quit: Arc::new(move || { quits_in.fetch_add(1, Ordering::SeqCst); }),
            pid: None,
            fetch_releases: Some(Arc::new(move || Ok(list.clone()))),
            download: Some(Arc::new(move |_, to, _| {
                downloads_in.fetch_add(1, Ordering::SeqCst);
                std::fs::write(to, &bytes).map_err(|e| e.to_string())
            })),
            run: Some(Arc::new(move |command, args| {
                ran_in.lock().unwrap().push(format!("{command} {}", args.first().unwrap_or(&"")));
                run_command(command, args)
            })),
            start_swap: Some(Arc::new(move |script, _| {
                let _ = std::fs::remove_file(script);
                swaps_in.fetch_add(1, Ordering::SeqCst);
            })),
            test_image: None,
            relaunch: Vec::new(),
            update_key: Some(crate::update_signature::test_signing::public(&key)),
        });
        // As the app holds it: the update service, with what Settings and the banner are told.
        let service = crate::updates::create_update_service(crate::updates::UpdateServiceOptions {
            updater,
            current_version: "0.883.0".into(),
            supported: true,
            held_back: None,
            check_only: false,
            package_url: None,
            live_mission_count: Arc::new(|| 0),
            request_quit: Arc::new(|then| if let Some(then) = then { then() }),
            on_state_change: None,
            every_build: false,
        });
        service.check();
        let deadline = Instant::now() + Duration::from_secs(60);
        use crate::updates::AppUpdatePhase::{Failed, Ready};
        while !matches!(service.state().phase, Failed | Ready) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let (state, ran) = (service.state(), ran.lock().unwrap().clone());
        assert_eq!(downloads.load(Ordering::SeqCst), u64::from(fetched), "{case}");
        let installed = service.install();
        assert_eq!(std::fs::read_to_string(&running).unwrap(), "the running Locust", "{case}");
        assert!(!root.join("Apps/Locust.app.replaced").exists(), "{case}");
        match refused {
            Some(why) => {
                assert_eq!(state.phase, Failed, "{case}");
                assert_eq!(state.message.as_deref(), Some(crate::updates::NOT_THE_RUST_APP), "{case}: {why}");
                assert!(!staged.exists(), "{case}: nothing of it lands beside the running app");
                assert!(!ran.iter().any(|line| line.starts_with("ditto")), "{case}: {ran:?}");
                assert_eq!(ran.is_empty(), !fetched, "{case}: {ran:?}");
                // What was opened to look at is closed again.
                assert_eq!(ran.contains(&"hdiutil attach".to_owned()), ran.contains(&"hdiutil detach".to_owned()), "{case}: {ran:?}");
                assert!(installed.error().is_some(), "{case}: no Restart and install");
                assert_eq!((swaps.load(Ordering::SeqCst), quits.load(Ordering::SeqCst)), (0, 0), "{case}");
            }
            None => {
                assert_eq!(state.phase, Ready, "{case}: {state:?}");
                assert_eq!(std::fs::read_to_string(staged.join("Contents/MacOS/locust-native")).unwrap(), marker);
                assert!(installed.error().is_none(), "{case}");
                assert_eq!((swaps.load(Ordering::SeqCst), quits.load(Ordering::SeqCst)), (1, 1), "{case}");
            }
        }
    }
    assert_eq!(
        crate::updates::NOT_THE_RUST_APP,
        "The update is a different Locust app from this one, so it was not installed. This copy is unchanged."
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// An image the list marks as the Rust app's and that is not: opened and refused once, it is not fetched again by the
/// hourly look, which still says so. The same version with another image is, and so is the first when the person asks.
#[test]
fn an_image_refused_as_not_the_rust_app_is_not_downloaded_again_until_the_image_changes_or_the_person_asks() {
    use crate::updates::{AppUpdatePhase, NOT_THE_RUST_APP, UPDATE_CHECK_EVERY_MS, UpdateService, UpdateServiceOptions};
    let root = temp_root("refused-once");
    let key = crate::update_signature::test_signing::new_key();
    let image_name = format!("Locust-{NEW_VERSION}-mac-{}.dmg", arch());
    let image = |marker: &str| std::fs::read(release_image(&root, marker, false)).unwrap();
    let (first, second) = (image("an Electron Locust"), image("another Electron Locust, longer"));
    assert_ne!(first, second);
    let listed = |bytes: &[u8]| {
        let digest = format!("{:x}", Sha256::digest(bytes));
        serde_json::json!([{ "tag_name": NEW_VERSION, "assets": [{
            "name": image_name,
            "browser_download_url": format!("{}{image_name}", crate::updates::DOWNLOADS),
            "size": bytes.len(),
            "digest": format!("sha256:{digest}"),
            "locust_signature": crate::update_signature::test_signing::sign(&key, NEW_VERSION, &image_name, &digest),
            "locust_app": RUST_APP,
        }] }])
    };
    let served = Arc::new(Mutex::new((listed(&first), first.clone())));
    let (looks, downloads) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let (served_list, served_image, looks_in, downloads_in) = (served.clone(), served.clone(), looks.clone(), downloads.clone());
    // The folder the app is in, where the updater puts its lock beside the copy it stages.
    std::fs::create_dir_all(root.join("Apps")).unwrap();
    let updater = create_mac_updater(MacUpdaterOptions {
        current_version: "0.883.0".into(),
        arch: arch().into(),
        bundle: root.join("Apps/Locust.app"),
        cache_folder: root.join("cache"),
        quit: Arc::new(|| panic!("nothing is installed")),
        pid: None,
        fetch_releases: Some(Arc::new(move || {
            looks_in.fetch_add(1, Ordering::SeqCst);
            Ok(served_list.lock().unwrap().0.clone())
        })),
        download: Some(Arc::new(move |_, to, _| {
            downloads_in.fetch_add(1, Ordering::SeqCst);
            std::fs::write(to, &served_image.lock().unwrap().1).map_err(|e| e.to_string())
        })),
        run: Some(Arc::new(run_command)),
        start_swap: None,
        test_image: None,
        relaunch: Vec::new(),
        update_key: Some(crate::update_signature::test_signing::public(&key)),
    });
    let refusals = Arc::new(AtomicU64::new(0));
    let refusals_in = refusals.clone();
    // Boxed, as the app holds it.
    let service: UpdateService<Box<dyn UpdaterLike>> = crate::updates::create_update_service(UpdateServiceOptions {
        updater: Box::new(updater),
        current_version: "0.883.0".into(),
        supported: true,
        held_back: None,
        check_only: false,
        package_url: None,
        live_mission_count: Arc::new(|| 0),
        request_quit: Arc::new(|_| {}),
        on_state_change: Some(Arc::new(move |state| {
            if state.phase == AppUpdatePhase::Failed {
                refusals_in.fetch_add(1, Ordering::SeqCst);
            }
        })),
        every_build: false,
    });
    let _hourly = service.start_periodic_checks();
    // Looks once, and waits for what came of it: each look here ends in one refusal. A look made while the one before is
    // still ending asks nothing, so it is made again until the releases list has been read.
    let looked = |look: &dyn Fn()| {
        let (read, refused) = (looks.load(Ordering::SeqCst), refusals.load(Ordering::SeqCst));
        let deadline = Instant::now() + Duration::from_secs(60);
        while looks.load(Ordering::SeqCst) == read {
            assert!(Instant::now() < deadline, "no look was made: {:?}", service.state());
            look();
            // Given time to reach the list before another is made. A second look in the gap between the list being read
            // and this loop seeing it counts twice, which a busy Mac showed once (22 Dec 2026).
            let asked = Instant::now();
            while looks.load(Ordering::SeqCst) == read && asked.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        while refusals.load(Ordering::SeqCst) == refused {
            assert!(Instant::now() < deadline, "the look came to nothing: {:?}", service.state());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((looks.load(Ordering::SeqCst), refusals.load(Ordering::SeqCst)), (read + 1, refused + 1));
        assert_eq!(service.state().message.as_deref(), Some(NOT_THE_RUST_APP));
        downloads.load(Ordering::SeqCst)
    };
    let press = || {
        service.check();
    };
    let an_hour = || service.advance_timers_by_ms(UPDATE_CHECK_EVERY_MS);

    assert_eq!(looked(&an_hour), 1, "the first look opens it");
    assert_eq!(looked(&an_hour), 1, "an hour later it is known");
    assert_eq!(looked(&an_hour), 1, "and the looks go on");
    *served.lock().unwrap() = (listed(&second), second);
    assert_eq!(looked(&an_hour), 2, "the same version with another image is looked at");
    assert_eq!(looked(&an_hour), 2);
    *served.lock().unwrap() = (listed(&first), first);
    assert_eq!(looked(&an_hour), 2, "the first is still known");
    assert_eq!(looked(&press), 3, "a press of Check now tries again");
    assert_eq!(looked(&an_hour), 3);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_real_download_writes_every_byte_and_counts_up_to_100() {
    let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let mut files = HashMap::new();
    files.insert("/image.dmg".to_owned(), body.clone());
    let base = serve(files);
    let root = temp_root("download");
    let to = root.join("image.dmg");
    let percents = Mutex::new(Vec::new());
    download_release(&format!("{base}/image.dmg"), &to, &|p| percents.lock().unwrap().push(p)).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), body);
    let percents = percents.into_inner().unwrap();
    assert_eq!(percents.last(), Some(&100));
    assert!(percents.windows(2).all(|w| w[0] < w[1]), "{percents:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_that_is_not_there_says_what_answered_and_leaves_no_file() {
    let base = serve(HashMap::new());
    let root = temp_root("missing");
    let to = root.join("image.dmg");
    let err = download_release(&format!("{base}/gone.dmg"), &to, &|_| {}).unwrap_err();
    assert_eq!(err, "The download answered 404.");
    assert!(!to.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_that_reaches_no_server_fails_and_leaves_no_file() {
    // A port nothing listens on: bound, read, then let go.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let root = temp_root("unreachable");
    let to = root.join("image.dmg");
    let result = download_release(&format!("http://127.0.0.1:{port}/image.dmg"), &to, &|_| {});
    assert!(result.is_err(), "a download that never connected was taken as done");
    assert!(!to.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_real_run_says_how_a_command_ended_and_what_it_said() {
    let ran = run_command("/bin/sh", &["-c", "echo said; echo complained >&2; exit 3"]);
    assert_eq!(ran.code, Some(3));
    assert!(ran.output.contains("said") && ran.output.contains("complained"), "{}", ran.output);
    let ok = run_command("/bin/sh", &["-c", "exit 0"]);
    assert_eq!(ok.code, Some(0));
    let missing = run_command("/nowhere/no-such-command", &[]);
    assert_eq!(missing.code, None);
    assert!(!missing.output.is_empty());
}

#[test]
fn the_swap_runs_apart_from_the_app_with_its_arguments_so_the_app_quitting_does_not_take_it_down() {
    let root = temp_root("swap");
    let script = root.join("swap.sh");
    let said = root.join("said.txt");
    write_executable(
        &script,
        &format!("#!/bin/sh\nprintf '%s\\n' \"$(ps -o pgid= -p $$ | tr -d ' ')\" \"$@\" > '{}.tmp' && mv '{0}.tmp' '{0}'\n", said.display()),
    );
    start_swap(&script, &["4242".to_owned(), "/x/Locust.app".to_owned(), "/x/.Locust-update.app".to_owned()]);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !said.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let lines: Vec<String> = std::fs::read_to_string(&said).unwrap().lines().map(str::to_owned).collect();
    let ours = Command::new("/bin/ps").args(["-o", "pgid=", "-p", &std::process::id().to_string()]).output().unwrap();
    let ours = String::from_utf8_lossy(&ours.stdout).trim().to_owned();
    assert_eq!(&lines[1..], ["4242", "/x/Locust.app", "/x/.Locust-update.app"]);
    assert_ne!(lines[0], ours, "the swap runs in its own process group");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_that_stops_half_way_says_so_and_leaves_no_half_file() {
    // A server that promises 1000 bytes, sends 10, and hangs up.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut chunk = [0u8; 1024];
            let _ = stream.read(&mut chunk);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n0123456789");
        }
    });
    let root = temp_root("half");
    let to = root.join("image.dmg");
    let err = download_release(&format!("{base}/image.dmg"), &to, &|_| {}).unwrap_err();
    assert!(!err.is_empty());
    assert!(!to.exists(), "a half-written image was left behind");
    let _ = std::fs::remove_dir_all(&root);
}
