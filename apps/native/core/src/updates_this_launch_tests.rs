//! What one launch brings to its update service: whether it may update itself at all
//! (`main/a-driven-copy-never-updates-the-installed-app.test.ts`), and the lane saved before it (main/index.ts:9540-9547
//! and 9723).
use super::test_support::*;
use super::*;
use std::sync::atomic::AtomicUsize;

const FEED: &str = "https://feed.test/r.json";

fn argv(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn driven() -> Vec<String> {
    argv(&["Locust", "--remote-debugging-port=9333", "--user-data-dir=/tmp/p"])
}

fn may(args: &[String], set: &[(&str, &str)]) -> bool {
    may_update_itself(args, &|name| set.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned()))
}

// case: is never done by a launch a script drives
#[test]
fn is_never_done_by_a_launch_a_script_drives() {
    assert!(!may(&driven(), &[]));
    assert!(!may(&argv(&["Locust", "--remote-debugging-port"]), &[]));
}

// case: is done by a person’s launch, as before (control)
#[test]
fn is_done_by_a_persons_launch_as_before_control() {
    assert!(may(&argv(&["Locust"]), &[]));
    assert!(may(&argv(&["Locust", "--workspace=/w"]), &[]));
}

// case: is still done by the update smokes, which say so, and by a drive that asks
#[test]
fn is_still_done_by_the_update_smokes_which_say_so_and_by_a_drive_that_asks() {
    assert!(may(&driven(), &[("LOCUST_MAC_UPDATE_TEST_DMG", "/x.dmg")]));
    assert!(may(&driven(), &[("LOCUST_LINUX_UPDATE_TEST_FEED", "http://127.0.0.1:1/")]));
    assert!(may(&driven(), &[("LOCUST_UPDATE_ITSELF", "1")]));
    assert!(!may(&driven(), &[("LOCUST_UPDATE_ITSELF", "0")]), "only 1 asks for it");
}

/// Rust's own rule; Electron has none like it.
#[test]
fn a_copy_started_on_other_data_does_not_update_itself_unless_it_asks_by_name() {
    let person = argv(&["Locust"]);
    let on_other_data = ("LOCUST_NATIVE_DATA", "/tmp/drive/data");
    assert!(!may(&person, &[on_other_data]));
    assert!(!may(&person, &[on_other_data, ("LOCUST_MAC_UPDATE_TEST_DMG", "/x.dmg")]), "only LOCUST_UPDATE_ITSELF=1 asks for it here");
    assert!(!may(&person, &[on_other_data, ("LOCUST_UPDATE_ITSELF", "0")]));
    assert!(may(&person, &[on_other_data, ("LOCUST_UPDATE_ITSELF", "1")]));
    assert!(may(&person, &[("LOCUST_NATIVE_DATA", "")]), "set and empty is the app's own folder");
    assert!(!this_launch(Some(FEED), None, &person, &|name| (name == on_other_data.0).then(|| on_other_data.1.to_owned())).updates_itself);
}

fn service(feed: Option<&str>, launch: Launch, made: &Arc<AtomicUsize>, updater: &FakeUpdater) -> UpdateService<Box<dyn UpdaterLike>> {
    let (made, updater) = (Arc::clone(made), updater.clone());
    let mac = move |_: &str| {
        made.fetch_add(1, Ordering::SeqCst);
        Some(updater)
    };
    app_update_service_telling(feed, mac, launch, "0.883.0", Arc::new(|| 0), Arc::new(|_| {}), None)
}

// case: holds back the Mac swap and the Windows download alike
// Electron reads main/index.ts for this; here the service itself is asked. Its Windows half has no Rust updater.
#[test]
fn holds_back_the_mac_swap_and_the_windows_download_alike() {
    let (made, updater) = (Arc::new(AtomicUsize::new(0)), FakeUpdater::new());
    let held = service(Some(FEED), Launch { updates_itself: false, lane: TESTER_LANE }, &made, &updater);
    assert_eq!(made.load(Ordering::SeqCst), 0, "the self-updater, which clears old downloads as it is made, is not made");
    assert_eq!(held.state().phase, AppUpdatePhase::Unsupported);
    assert_eq!(held.state().held_back, Some(HeldBack::Driven));
    let _ = held.check();
    assert_eq!(updater.check_calls(), 0);
    assert!(held.keep_looking().is_none(), "and no timer is set");

    // A person's launch with the same feed has it, and a driven copy with no feed says only that.
    let person = service(Some(FEED), Launch { updates_itself: true, lane: TESTER_LANE }, &made, &updater);
    assert_eq!((made.load(Ordering::SeqCst), person.state().phase), (1, AppUpdatePhase::Idle));
    let no_feed = service(None, Launch { updates_itself: false, lane: TESTER_LANE }, &made, &updater);
    assert_eq!((made.load(Ordering::SeqCst), no_feed.state().held_back), (1, Some(HeldBack::NoFeed)));
}

#[test]
fn the_lane_chosen_before_is_the_one_a_launch_starts_on() {
    let root = std::env::temp_dir().join(format!("locust-update-lane-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let file = root.join("data").join(UPDATE_LANE_FILE);
    assert_eq!(read_update_lane(&file), TESTER_LANE, "nothing chosen yet");

    write_update_lane(&file, UpdateLane { every_build: true }).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"everyBuild":true}"#, "the file Electron writes");
    let (made, updater) = (Arc::new(AtomicUsize::new(0)), FakeUpdater::new());
    let beta = service(Some(FEED), Launch { updates_itself: true, lane: read_update_lane(&file) }, &made, &updater);
    assert!(beta.state().every_build);
    assert!(updater.allow_prerelease());
    assert_eq!(updater.channel().as_deref(), Some("beta"));

    write_update_lane(&file, UpdateLane { every_build: false }).unwrap();
    assert_eq!(read_update_lane(&file), TESTER_LANE);
    for unreadable in ["", "{", "[]", r#"{"everyBuild":"yes"}"#] {
        std::fs::write(&file, unreadable).unwrap();
        assert_eq!(read_update_lane(&file), TESTER_LANE, "{unreadable:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_launch_is_what_its_arguments_allow_on_the_saved_lane_which_only_a_copy_with_a_feed_reads() {
    let folder = std::env::temp_dir().join(format!("locust-update-lane-launch-{}", std::process::id()));
    let file = folder.join(UPDATE_LANE_FILE);
    write_update_lane(&file, UpdateLane { every_build: true }).unwrap();
    let person = this_launch(Some(FEED), Some(&file), &argv(&["Locust"]), &|_| None);
    let script = this_launch(Some(FEED), Some(&file), &driven(), &|_| None);
    let no_feed = this_launch(None, Some(&file), &argv(&["Locust"]), &|_| None);
    let no_folder = this_launch(Some(FEED), None, &argv(&["Locust"]), &|_| None);
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!((person.updates_itself, person.lane.every_build), (true, true));
    assert_eq!((script.updates_itself, script.lane.every_build), (false, true));
    assert_eq!(no_feed.lane, TESTER_LANE);
    assert_eq!(no_folder.lane, TESTER_LANE);
}

/// The app's own service is made for this launch: this process's arguments and environment, and the lane file it is given.
/// Read from the source, since a test cannot change its own process's arguments.
#[test]
fn the_apps_own_service_is_made_for_this_launch() {
    let source = include_str!("updates.rs");
    let body = &source[source.find("pub fn this_copys_update_service(").expect("the service")..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    assert!(body.contains("this_launch(feed, lane_file, &std::env::args().collect::<Vec<_>>(), &|name| std::env::var(name).ok()),"), "{body}");
}
