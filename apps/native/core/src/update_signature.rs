//! A Mac update is Locust's own, or it is not installed (Electron `main/update-signature.ts`, 13 Dec 2026; the code
//! review's S3, Colin: "our own key").
//!
//! The size and SHA-256 a Mac copy checks its download against come from the same place as the download itself: the
//! release list on Locust's downloads (`updates::newer_mac_release`). Whoever could change that list could change both,
//! and every Mac copy would install what they put there. So each disk image is also signed as it is published, with a
//! key that never leaves the Mac that publishes Locust (`_tools/update-signature.mjs`, `publish-downloads.mjs --mac`).
//! A copy checks the signature with the public half below before it downloads anything, and installs nothing without
//! one (`MacUpdater::prepare`).
//!
//! What is signed is one short text naming the version, the image's file name and its SHA-256, so a signature cannot
//! be carried over to another version, chip or file.

use ring::signature::{ED25519, UnparsedPublicKey};

/// The public half of Locust's update-signing key: an Ed25519 key, as DER (SubjectPublicKeyInfo) in base64. The same
/// text as Electron's `UPDATE_SIGNING_KEY`, which `update_signature_tests` holds it to.
pub const UPDATE_SIGNING_KEY: &str = "MCowBQYDK2VwAyEAHWP02p/u5jHfO5MeVc4lByOacJNcNQA4HbaYkY/jHCE=";

/// What an Ed25519 key's DER SubjectPublicKeyInfo holds before the key's 32 bytes (RFC 8410).
const ED25519_SPKI_PREFIX: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];

/// The 32 bytes of an Ed25519 public key given as DER SubjectPublicKeyInfo in base64, or None for anything else.
pub fn ed25519_public_key(spki_base64: &str) -> Option<[u8; 32]> {
    let der = crate::relay_crypto::from_base64url(spki_base64).ok()?;
    der.strip_prefix(ED25519_SPKI_PREFIX.as_slice())?.try_into().ok()
}

/// The text a Mac image's signature is made over, word for word what `_tools/update-signature.mjs` signs.
pub fn update_manifest(version: &str, name: &str, sha256: &str) -> String {
    format!("locust-update-v1\n{version}\n{name}\n{sha256}\n")
}

/// Whether `signature` (`ed25519:` and its 64 bytes in base64) was made over `manifest` with the key `public_key`.
pub fn update_signature_holds(manifest: &str, signature: Option<&str>, public_key: &[u8; 32]) -> bool {
    let Some(encoded) = signature.and_then(|text| text.strip_prefix("ed25519:")) else {
        return false;
    };
    // What Electron accepts and nothing else: 86 characters of base64, then two '='.
    let text = encoded.as_bytes();
    let base64 = |b: &u8| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/';
    if text.len() != 88 || !text.ends_with(b"==") || !text[..86].iter().all(base64) {
        return false;
    }
    crate::relay_crypto::from_base64url(encoded).is_ok_and(|bytes| {
        UnparsedPublicKey::new(&ED25519, public_key).verify(manifest.as_bytes(), &bytes).is_ok()
    })
}

/// What Settings says when an update is refused for not being signed with Locust's own key: fixed words only, whatever
/// the refusal itself said (Electron `main/update-signature.ts` `NOT_LOCUSTS_OWN`, main 1e1b39a78, 13 Dec 2026).
pub const NOT_LOCUSTS_OWN: &str = "The update is not signed with Locust's own key, so it was not installed.";

/// Keys made for a test, and signatures as the release step makes them: the private half of Locust's own key is on
/// one Mac only, and never in a test. The window's tests reach these through the `test-hooks` feature.
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_signing {
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub fn new_key() -> Ed25519KeyPair {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).expect("a test key");
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("a test key")
    }

    /// The key's public half, as `MacUpdaterOptions::update_key` takes it.
    pub fn public(key: &Ed25519KeyPair) -> [u8; 32] {
        key.public_key().as_ref().try_into().expect("an Ed25519 public key is 32 bytes")
    }

    /// The key's public half as the app holds Locust's (`UPDATE_SIGNING_KEY`): DER SubjectPublicKeyInfo in base64.
    pub fn public_spki(key: &Ed25519KeyPair) -> String {
        let mut der = super::ED25519_SPKI_PREFIX.to_vec();
        der.extend_from_slice(key.public_key().as_ref());
        standard_base64(&der)
    }

    /// `ed25519:` and the signature over `update_manifest` in base64, as `_tools/update-signature.mjs` writes it.
    pub fn sign(key: &Ed25519KeyPair, version: &str, name: &str, sha256: &str) -> String {
        let signature = key.sign(super::update_manifest(version, name, sha256).as_bytes());
        format!("ed25519:{}", standard_base64(signature.as_ref()))
    }

    fn standard_base64(bytes: &[u8]) -> String {
        let text = crate::relay_crypto::to_base64url(bytes).replace('-', "+").replace('_', "/");
        let pad = (4 - text.len() % 4) % 4;
        format!("{text}{}", "=".repeat(pad))
    }
}

#[cfg(test)]
#[path = "update_signature_tests.rs"]
mod update_signature_tests;
