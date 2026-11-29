//! The window's tests never reach the person's keychain. On 28 Nov a gate's window tests asked the real keychain, prompt
//! after prompt on the person's screen: the engine's own tests are cfg(test), but the window's tests link the engine
//! without it, so the engine's keychain reader thought it was in the app.

#[test]
fn a_window_test_never_reaches_the_persons_keychain() {
    use locust_core::own_models::{MacKeychain, SecretBox};
    assert!(std::env::var_os("LOCUST_TEST_ROOT").is_some(), "window tests run under the isolated test runner");
    // Asked first: with the keychain within reach, the lines after it would ask the real one.
    assert!(!MacKeychain.available(), "a window test reached for the person's keychain");
    assert!(MacKeychain.seal("x").is_err() && MacKeychain.open("keychain:x").is_err());
}
