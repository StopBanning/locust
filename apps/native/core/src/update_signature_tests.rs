//! A Mac update is Locust's own (Electron `main/a-mac-update-is-locusts-own.test.ts`, 13 Dec 2026). The updater's
//! side is in `mac_self_update.rs`'s tests.

use super::test_signing::{new_key, public, public_spki, sign};
use super::*;
use crate::updates::{DOWNLOADS, newer_mac_release};
use serde_json::json;

const NAME: &str = "Locust-0.884.0-mac-arm64.dmg";

fn sha() -> String {
    "ab".repeat(32)
}

/// A file of this repository, read as it is checked in.
fn repo_file(path: &str) -> String {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").join(path);
    std::fs::read_to_string(&file).unwrap_or_else(|why| panic!("{}: {why}", file.display()))
}

// case: the release step signs exactly what the app checks
#[test]
fn the_release_step_signs_exactly_what_the_app_checks() {
    // The release step builds the same text, word for word.
    assert!(repo_file("_tools/update-signature.mjs").contains("return `locust-update-v1\\n${version}\\n${name}\\n${sha256}\\n`"));
    let sha = sha();
    let manifest = update_manifest("0.884.0", NAME, &sha);
    assert_eq!(manifest, format!("locust-update-v1\n0.884.0\n{NAME}\n{sha}\n"));
    let key = new_key();
    let signature = sign(&key, "0.884.0", NAME, &sha);
    assert!(signature.len() == 96 && signature.starts_with("ed25519:") && signature.ends_with("=="), "{signature}");
    assert!(update_signature_holds(&manifest, Some(signature.as_str()), &public(&key)));
    assert!(!update_signature_holds(&manifest, Some(signature.as_str()), &public(&new_key())));
    assert!(!update_signature_holds(&manifest, None, &public(&key)));
}

// case: trusts one Ed25519 public key, built into the app
#[test]
fn trusts_one_ed25519_public_key_built_into_the_app() {
    let built_in = ed25519_public_key(UPDATE_SIGNING_KEY).expect("an Ed25519 public key");
    // The same key as Electron's, so both apps trust the one key the release step signs with.
    let electron = repo_file("apps/desktop/src/main/update-signature.ts");
    assert!(electron.contains(&format!("export const UPDATE_SIGNING_KEY = '{UPDATE_SIGNING_KEY}'")), "Electron trusts another key");
    // A key made anywhere else signs nothing the built-in one accepts.
    let sha = sha();
    let elsewhere = sign(&new_key(), "0.884.0", NAME, &sha);
    assert!(!update_signature_holds(&update_manifest("0.884.0", NAME, &sha), Some(elsewhere.as_str()), &built_in));
    // A key written the way the app holds its own reads back to the same 32 bytes; anything else is no key.
    let key = new_key();
    assert_eq!(ed25519_public_key(&public_spki(&key)), Some(public(&key)));
    assert_eq!(ed25519_public_key("bm90IGEga2V5"), None);
}

// case: a release names its image and carries its signature to the updater
#[test]
fn a_release_names_its_image_and_carries_its_signature_to_the_updater() {
    let sha = sha();
    let signature = sign(&new_key(), "0.884.0", NAME, &sha);
    let image = json!({
        "name": NAME,
        "browser_download_url": format!("{DOWNLOADS}{NAME}"),
        "digest": format!("sha256:{sha}"),
        "locust_signature": signature,
    });
    let found = newer_mac_release(&json!([{ "tag_name": "0.884.0", "assets": [image.clone()] }]), "0.883.1", "arm64")
        .expect("a newer release");
    assert_eq!(found.name.as_deref(), Some(NAME));
    assert_eq!(found.sha256.as_deref(), Some(sha.as_str()));
    assert_eq!(found.signature.as_deref(), Some(signature.as_str()));
    let mut not_one = image;
    not_one["locust_signature"] = json!(42);
    let found = newer_mac_release(&json!([{ "tag_name": "0.884.0", "assets": [not_one] }]), "0.883.1", "arm64")
        .expect("a newer release");
    assert_eq!(found.signature, None);
}

// case: the release step signs each Mac image before any goes up, and only with the key the app trusts
#[test]
fn the_release_step_signs_each_mac_image_before_any_goes_up_and_only_with_the_key_the_app_trusts() {
    let publish = repo_file("_tools/publish-downloads.mjs");
    let between = |from: &str, to: &str| -> String {
        let start = publish.find(from).unwrap_or_else(|| panic!("no {from}"));
        let end = publish.find(to).unwrap_or_else(|| panic!("no {to}"));
        publish[start..end].to_owned()
    };
    let mac = between("if (macDir !== undefined)", "} else if (linuxDir !== undefined)");
    assert!(mac.contains("signUpdate(key, version, name, sha256)"), "{mac}");
    assert!(mac.find("signUpdate(") < mac.find("await upload(name, file)"), "{mac}");
    assert!(mac.contains("locust_signature: signature"), "{mac}");
    let key_check = between("function updateSigningKey()", "if (macDir !== undefined)");
    assert!(key_check.contains("publicHalf(pem) !== trusted"), "{key_check}");
    assert!(key_check.contains("/UPDATE_SIGNING_KEY = '([A-Za-z0-9+/=]+)'/"), "{key_check}");
}
