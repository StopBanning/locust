// case: the addon is built after the bundle on a Mac, unpacked from the archive, loaded from beside the main bundle
// Electron af9822642 apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:245–256.
// Native links the AppKit implementation into its executable instead: no Node addon, asar
// loading, or development backdrop path. The particular JPEG must ship in the real product binary.
#[test]
fn the_bundle_copies_the_built_native_glass_and_its_embedded_picture_without_a_drive_override() {
    const SOURCE: &str = include_str!("../src/ui/window_glass.rs");
    const SCRIPT: &str = include_str!("../scripts/bundle-mac.sh");
    const MAIN: &str = include_str!("../src/main.rs");
    const ART: &[u8] = include_bytes!("../../desktop/resources/glass-rainbow.jpg");

    let binary = std::fs::read(env!("CARGO_BIN_EXE_locust-native")).unwrap();
    // Anchor at the first varied bytes after the JPEG header; scan only actual byte matches.
    let anchor = &ART[128..160];
    assert!(
        binary.windows(anchor.len()).enumerate().any(|(at, bytes)| bytes == anchor
            && at.checked_sub(128).and_then(|start| binary.get(start..start + ART.len())) == Some(ART)),
        "the product executable includes the exact shipped Rainbow JPEG"
    );
    let build = SCRIPT.find("cargo build --profile product").unwrap();
    let copy = SCRIPT.find(r#"cp "$TARGET/$PROFILE/locust-native" "$APP/Contents/MacOS/$EXE""#)
        .expect("the bundle signs the built executable with its AppKit code and picture");
    let sign = SCRIPT.find(r#"codesign --force --sign - "$APP""#).unwrap();
    assert!(build < copy && copy < sign, "the bundle signs the built executable with its AppKit code and picture");
    assert!(!SOURCE.contains("LOCUST_GLASS_BACKDROP") && !MAIN.contains("LOCUST_GLASS_BACKDROP"),
        "no installed build reads the replay-only picture override");
}
