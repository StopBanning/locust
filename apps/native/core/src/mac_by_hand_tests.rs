//! `MAC_RELEASE_CHANNEL` (main/index.ts:6424-6436): the newer release a Mac copy that cannot replace itself is told
//! about. The list is given to it here; nothing is fetched.
use super::*;
use serde_json::{Value, json};
use std::cell::Cell;

const DISK_IMAGE: &str = "/Volumes/Locust 0.405.0/Locust.app/Contents/MacOS/Locust";
const MOVED_AWAY: &str = "/private/var/folders/x/AppTranslocation/1234/d/Locust.app/Contents/MacOS/Locust";
const INSTALLED: &str = "/Applications/Locust.app/Contents/MacOS/Locust";
const URL: &str = "https://dl.locust.lol/Locust-0.406.0-mac-arm64.dmg";

fn list(app: Option<&str>) -> Value {
    let mut image = json!({ "name": "Locust-0.406.0-mac-arm64.dmg", "browser_download_url": URL });
    if let Some(app) = app {
        image["locust_app"] = json!(app);
    }
    json!([{ "tag_name": "v0.406.0", "assets": [image] }])
}

/// What is offered to the copy at `exec` on 0.405.0, and how many times the list was asked for.
fn offered(exec: &str, writable: bool, answer: Result<Value, String>) -> (Option<crate::updates::MacRelease>, usize) {
    let asked = Cell::new(0);
    let found = by_hand_for(exec, |_| writable, "0.405.0", "arm64", || {
        asked.set(asked.get() + 1);
        answer
    });
    (found, asked.get())
}

#[test]
fn a_copy_that_cannot_replace_itself_is_told_of_a_newer_release() {
    for (exec, writable) in [(DISK_IMAGE, true), (MOVED_AWAY, true), (INSTALLED, false)] {
        let (found, asked) = offered(exec, writable, Ok(list(Some(RUST_APP))));
        let found = found.unwrap_or_else(|| panic!("nothing offered to {exec}"));
        assert_eq!((found.version.as_str(), found.url.as_str(), asked), ("0.406.0", URL, 1), "{exec}");
    }
}

#[test]
fn a_copy_that_updates_itself_and_a_build_run_from_its_folder_ask_for_nothing() {
    for exec in [INSTALLED, "/Users/someone/locust/target/release/locust-native"] {
        assert_eq!(offered(exec, true, Ok(list(Some(RUST_APP)))), (None, 0), "{exec}");
    }
    assert_eq!(offered("/Users/someone/locust/target/release/locust-native", false, Ok(list(Some(RUST_APP)))), (None, 0));
}

#[test]
fn a_release_that_does_not_say_it_is_the_rust_app_is_not_offered() {
    assert_eq!(offered(DISK_IMAGE, true, Ok(list(None))), (None, 1), "Electron's image has the same name");
    assert_eq!(offered(DISK_IMAGE, true, Ok(list(Some("electron")))), (None, 1));
}

#[test]
fn a_list_that_cannot_be_read_or_has_nothing_newer_offers_nothing() {
    assert_eq!(offered(DISK_IMAGE, true, Err("offline".into())), (None, 1));
    assert_eq!(offered(DISK_IMAGE, true, Ok(json!({ "message": "Not Found" }))), (None, 1));
    let same = by_hand_for(DISK_IMAGE, |_| true, "0.406.0", "arm64", || Ok(list(Some(RUST_APP))));
    assert_eq!(same, None);
}
