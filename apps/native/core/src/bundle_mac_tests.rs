//! `scripts/bundle-mac.sh`, run as Colin runs it (Cutover 2 row 3). A stand-in `cargo` first on PATH stands for the
//! release build: it notes what it was asked and what LOCUST_BUILD_COMMIT it saw, and leaves a small signed Mach-O
//! (a copy of /usr/bin/true) where the build's binary goes. Everything after it is the script's own: the icon, the
//! Info.plist, the ad-hoc signature, and in release mode the disk image Electron's Mac updater installs
//! (apps/desktop/src/main/mac-self-update.ts: the newest `Locust-<x.y.z>-mac-<arm64|x64>.dmg`, a `Locust.app` at its
//! root). Nothing is uploaded, and nothing here goes near /Applications.

use std::path::{Path, PathBuf};
use std::process::Command;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/bundle-mac.sh")
}

/// The window crate's own version, read from its manifest the plain way (the first `version = ` after `[package]`).
fn crate_version() -> String {
    let manifest = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml")).unwrap();
    let package = manifest.split("[package]").nth(1).expect("a [package] table");
    package
        .lines()
        .find_map(|line| line.trim().strip_prefix("version = ").map(|v| v.trim_matches('"').to_owned()))
        .expect("a package version")
}

fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" }
}

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("bundle-mac-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

const STD_NOTICES: &str = "<h1>Copyright notices for a stand-in standard library</h1>\n";

/// A stand-in `rustc` in `bin`, whose toolchain is a folder in `root` with the standard library's notices in it.
fn stand_in_rustc(root: &Path, bin: &Path) {
    let docs = root.join("toolchain/share/doc/rust");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("COPYRIGHT-library.html"), STD_NOTICES).unwrap();
    let rustc = bin.join("rustc");
    std::fs::write(&rustc, format!("#!/bin/sh\n[ \"$*\" = '--print sysroot' ] && echo '{}'\n", root.join("toolchain").display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&rustc, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A stand-in `cargo` in `bin`: `build` is the caller's script, and `tree` and `metadata` tell of three libraries beside
/// Locust's own, from a folder in `root` that holds their licence, so no real library's folder is read: one under a
/// permissive licence, and two under the MPL, as crates.io published it and from a folder of the repository.
fn stand_in_cargo(root: &Path, bin: &Path, build: &str) {
    stand_in_rustc(root, bin);
    let library = root.join("a-library-1.2.3");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join("LICENSE-MIT"), LIBRARY_LICENCE).unwrap();
    let package = |name: &str, version: &str, folder: &Path, licence: &str, source: &str| {
        format!(
            r#"{{"name":"{name}","version":"{version}","license":"{licence}","license_file":null,"repository":null,"source":{source},"manifest_path":"{}/Cargo.toml"}}"#,
            folder.display()
        )
    };
    let metadata = format!(
        r#"{{"packages":[{},{},{},{}]}}"#,
        package("locust-native", "0.0.1", root, "MIT", r#""registry+a""#),
        package("a-library", "1.2.3", &library, "MIT", r#""registry+a""#),
        package("an-mpl-library", "4.5.6", &library, "MPL-2.0", r#""registry+https://github.com/rust-lang/crates.io-index""#),
        package("a-changed-library", "7.8.9", &library, "MPL-2.0", "null"),
    );
    std::fs::write(root.join("metadata.json"), metadata).unwrap();
    let cargo = bin.join("cargo");
    std::fs::write(
        &cargo,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n  tree) printf 'locust-native v0.0.1\\na-library v1.2.3\\nan-mpl-library v4.5.6\\na-changed-library v7.8.9\\n'; exit ;;\n  metadata) cat '{}'; exit ;;\nesac\n{build}",
            root.join("metadata.json").display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
}

const LIBRARY_LICENCE: &str = "Copyright (c) 2026 A Library's Author <author@example.com>\n\nPermission is hereby granted, by the stand-in.\n";

const RECALL: [(&str, &str); 2] = [("model.onnx", "a stand-in model\n"), ("vocab.txt", "a\nstand-in\nvocabulary\n")];

/// A repository in `root` with what a release reads from its own: the real scripts, manifest, icon, notices and list of
/// changes, a stand-in recall model, and a list of Rust libraries the real `rust-notices.py` wrote from the stand-in
/// `cargo` in `bin`. A release refuses a list that is out of date, and the repository's own names the real libraries.
fn stand_in_repo(root: &Path, bin: &Path) -> PathBuf {
    let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let repo = root.join("repo");
    for file in [
        "apps/native/scripts/bundle-mac.sh",
        "apps/native/scripts/check-mac-bundle.py",
        "apps/native/scripts/rust-notices.py",
        "apps/native/Cargo.toml",
        "apps/native/Cargo.lock",
        "design/locust-desktop/brand/app-icon/icon-1024.png",
        "THIRD_PARTY_NOTICES.md",
        "CHANGELOG.md",
    ] {
        let to = repo.join(file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(real.join(file), &to).unwrap_or_else(|e| panic!("{file}: {e}"));
    }
    let fonts = "apps/native/assets/fonts";
    std::fs::create_dir_all(repo.join(fonts).parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(real.join(fonts).canonicalize().unwrap(), repo.join(fonts)).unwrap();
    let recall = repo.join("apps/desktop/resources/recall");
    std::fs::create_dir_all(&recall).unwrap();
    for (name, text) in RECALL {
        std::fs::write(recall.join(name), text).unwrap();
    }
    let listed = Command::new("python3")
        .arg(repo.join("apps/native/scripts/rust-notices.py"))
        .env("PATH", path_with(bin))
        .output()
        .unwrap();
    assert!(listed.status.success(), "{}", String::from_utf8_lossy(&listed.stderr));
    repo
}

fn path_with(bin: &Path) -> String {
    format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display())
}

struct Bundled {
    out: PathBuf,
    cargo_log: String,
    said: String,
}

/// Runs the script with `args`, with LOCUST_BUILD_COMMIT set to `commit` or unset, the build standing in. A release runs
/// in a repository of its own ([`stand_in_repo`]).
fn bundle(root: &Path, args: &[&str], commit: Option<&str>) -> Bundled {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = root.join("cargo.log");
    stand_in_cargo(
        root,
        &bin,
        &format!(
            "printf 'args=%s\\ncommit=%s\\n' \"$*\" \"${{LOCUST_BUILD_COMMIT-(unset)}}\" > '{}'\n\
             p=release; [ \"$2\" = --profile ] && p=$3; mkdir -p \"$CARGO_TARGET_DIR/$p\" && cp /usr/bin/true \"$CARGO_TARGET_DIR/$p/locust-native\"\n",
            log.display()
        ),
    );
    let script = if args.contains(&"--release") { stand_in_repo(root, &bin).join("apps/native/scripts/bundle-mac.sh") } else { script() };
    let out = root.join("out");
    let mut command = Command::new("/bin/sh");
    command
        .arg(script)
        .args(args)
        .env("PATH", path_with(&bin))
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env_remove("LOCUST_BUILD_COMMIT")
        .env_remove("LOCUST_NATIVE_LINKS");
    if let Some(commit) = commit {
        command.env("LOCUST_BUILD_COMMIT", commit);
    }
    let done = command.output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "bundle-mac.sh {args:?} failed: {said}");
    Bundled { out, cargo_log: std::fs::read_to_string(&log).unwrap_or_default(), said }
}

/// The app holds the repository's third-party notices, whole, and the Rust libraries' (scripts/rust-notices.py): each
/// library in the build, and its licence as its author wrote it. One whose licence asks for it says where its source is,
/// and one Locust builds from a copy of its own says that instead. The standard library's notices are the toolchain's.
fn holds_the_notices(app: &Path) {
    let ours = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../THIRD_PARTY_NOTICES.md")).unwrap();
    let packed = app.join("Contents/Resources/THIRD_PARTY_NOTICES.md");
    assert_eq!(std::fs::read(&packed).unwrap_or_else(|e| panic!("{}: {e}", packed.display())), ours);
    let rust = app.join("Contents/Resources/THIRD_PARTY_NOTICES_RUST.md");
    let rust = std::fs::read_to_string(&rust).unwrap_or_else(|e| panic!("{}: {e}", rust.display()));
    assert!(rust.contains("| a-library | 1.2.3 | MIT | LICENSE-MIT (text-"), "{rust}");
    assert!(rust.contains(LIBRARY_LICENCE.trim_end()), "{rust}");
    let line = |who: &str| rust.lines().find(|line| line.starts_with(&format!("- {who}, MPL-2.0"))).unwrap_or_else(|| panic!("{who}: {rust}"));
    assert_eq!(
        line("an-mpl-library 4.5.6"),
        "- an-mpl-library 4.5.6, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/an-mpl-library/4.5.6/download"
    );
    let changed = line("a-changed-library 7.8.9");
    assert!(changed.contains("any file changed in it has to be offered too") && !changed.contains("unchanged"), "{changed}");
    assert_eq!(std::fs::read_to_string(app.join("Contents/Resources/COPYRIGHT-library.html")).unwrap(), STD_NOTICES);
}

fn plist_value(plist: &Path, key: &str) -> String {
    let read = Command::new("/usr/bin/plutil").args(["-extract", key, "raw", "-o", "-"]).arg(plist).output().unwrap();
    assert!(read.status.success(), "{key} in {}: {}", plist.display(), String::from_utf8_lossy(&read.stderr));
    String::from_utf8_lossy(&read.stdout).trim().to_owned()
}

/// The disk image mounted read-only where only this test looks, and detached again whatever happens.
struct Mounted(PathBuf);
impl Drop for Mounted {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&self.0).output();
    }
}

fn mount(image: &Path, at: &Path) -> Mounted {
    std::fs::create_dir_all(at).unwrap();
    let attached = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
        .arg(at)
        .arg(image)
        .output()
        .unwrap();
    assert!(attached.status.success(), "{}", String::from_utf8_lossy(&attached.stderr));
    Mounted(at.to_owned())
}

fn visible_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    names
}

#[test]
fn release_mode_makes_a_locust_app_with_electrons_id_and_this_crates_version_in_the_disk_image_electrons_updater_takes() {
    let root = temp_root("release");
    let version = crate_version();
    let made = bundle(&root, &["--release", "--out", root.join("out").to_str().unwrap()], Some("abc1234def"));

    // The build was asked for the product profile (Cargo.toml: size-first, PR #137), and was handed the commit.
    assert!(made.cargo_log.contains("args=build --profile product"), "{}", made.cargo_log);
    assert!(made.cargo_log.contains("commit=abc1234def"), "{}", made.cargo_log);

    // The app: Locust.app, Electron's bundle id (so macOS's permissions stay with the same app), this crate's version.
    let app = made.out.join("Locust.app");
    let plist = app.join("Contents/Info.plist");
    assert_eq!(plist_value(&plist, "CFBundleIdentifier"), "com.automatedworkflow.locust");
    assert_eq!(plist_value(&plist, "CFBundleName"), "Locust");
    assert_eq!(plist_value(&plist, "CFBundleShortVersionString"), version);
    let executable = plist_value(&plist, "CFBundleExecutable");
    assert!(app.join("Contents/MacOS").join(&executable).is_file(), "{executable}");
    assert!(app.join("Contents/Resources/icon.icns").is_file());
    holds_the_notices(&app);
    holds_the_changes(&app);
    // Memory recall's model travels with the app; without it no release is made (the test below).
    for (name, text) in RECALL {
        assert_eq!(std::fs::read_to_string(app.join("Contents/Resources/recall").join(name)).unwrap_or_default(), text, "{name}");
    }
    // Electron's Locust claims locust:// links; the copy that takes its place does too.
    assert_eq!(plist_value(&plist, "CFBundleURLTypes.0.CFBundleURLSchemes.0"), "locust");
    assert!(!made.out.join("Locust Native.app").exists(), "{:?}", visible_names(&made.out));

    // The disk image: the exact name Electron's updater looks for, and a Locust.app at its root.
    let image_name = format!("Locust-{version}-mac-{}.dmg", arch());
    let image = made.out.join(&image_name);
    assert!(image.is_file(), "no {image_name} in {:?}: {}", visible_names(&made.out), made.said);
    // Beside it, what the publisher marks a Rust image from (_tools/publish-downloads.mjs): the app, the name, the bytes.
    let receipt = std::fs::read_to_string(made.out.join(format!("{image_name}.locust-app.json"))).unwrap();
    let sha256 = {
        use sha2::Digest;
        sha2::Sha256::digest(std::fs::read(&image).unwrap()).iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    let receipt: serde_json::Value = serde_json::from_str(&receipt).unwrap();
    assert_eq!(receipt, serde_json::json!({ "locust_app": "rust", "name": image_name, "sha256": sha256 }));
    let mounted = mount(&image, &root.join("mnt"));
    let names = visible_names(&mounted.0);
    assert!(names.contains(&"Locust.app".to_owned()), "{names:?}");
    assert!(names.iter().all(|n| n == "Locust.app" || n == "Applications"), "{names:?}");
    let packed = mounted.0.join("Locust.app/Contents/Info.plist");
    assert_eq!(plist_value(&packed, "CFBundleIdentifier"), "com.automatedworkflow.locust");
    assert_eq!(plist_value(&packed, "CFBundleShortVersionString"), version);
    // What a Rust copy asks of an update before it takes it (mac_self_update.rs): the key and the word it looks for.
    let updater = include_str!("mac_self_update.rs");
    let key = updater.split("const APP_KEY: &str = \"").nth(1).and_then(|rest| rest.split('"').next()).unwrap();
    let word = include_str!("updates.rs").split("pub const RUST_APP: &str = \"").nth(1).and_then(|rest| rest.split('"').next()).unwrap();
    assert_eq!(plist_value(&packed, key), word);
    assert!(mounted.0.join("Locust.app/Contents/MacOS").join(&executable).is_file());
    holds_the_notices(&mounted.0.join("Locust.app"));
    drop(mounted);
    let _ = std::fs::remove_dir_all(&root);
}

/// The list of changes "What's new" reads, whole.
fn holds_the_changes(app: &Path) {
    let ours = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../CHANGELOG.md")).unwrap();
    let packed = app.join("Contents/Resources/CHANGELOG.md");
    assert!(std::fs::read(&packed).unwrap_or_else(|e| panic!("{}: {e}", packed.display())) == ours, "{} is not the repository's", packed.display());
}

/// A release whose list of Rust libraries is out of date, or whose recall model was never staged, is refused before
/// there is an image: it says which, and leaves nothing to publish.
#[test]
fn a_release_with_a_stale_list_or_no_recall_model_makes_no_disk_image() {
    let root = temp_root("refused");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    stand_in_cargo(&root, &bin, "p=release; [ \"$2\" = --profile ] && p=$3; mkdir -p \"$CARGO_TARGET_DIR/$p\" && cp /usr/bin/true \"$CARGO_TARGET_DIR/$p/locust-native\"\n");
    let repo = stand_in_repo(&root, &bin);
    let list = repo.join("THIRD_PARTY_NOTICES_RUST.md");
    let listed = std::fs::read_to_string(&list).unwrap();
    let out = root.join("out");
    let release = || {
        let done = Command::new("/bin/sh")
            .arg(repo.join("apps/native/scripts/bundle-mac.sh"))
            .args(["--release", "--out", out.to_str().unwrap()])
            .env("PATH", path_with(&bin))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .env_remove("LOCUST_BUILD_COMMIT")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(!done.status.success(), "{said}");
        let left = if out.exists() { visible_names(&out) } else { Vec::new() };
        assert!(left.iter().all(|name| !name.contains(".dmg")), "{left:?}");
        said
    };

    std::fs::write(&list, listed.replace("a-library", "another-library")).unwrap();
    let said = release();
    assert!(said.contains("THIRD_PARTY_NOTICES_RUST.md is not what these libraries' own files say now"), "{said}");

    std::fs::write(&list, listed).unwrap();
    std::fs::remove_file(repo.join("apps/desktop/resources/recall/vocab.txt")).unwrap();
    let said = release();
    assert!(said.contains("Missing or empty Contents/Resources/recall/vocab.txt."), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_preview_keeps_its_own_name_and_id_takes_the_crate_version_too_and_makes_no_disk_image() {
    let root = temp_root("preview");
    let made = bundle(&root, &["--out", root.join("out").to_str().unwrap()], None);

    // No commit set: none is made up for the build.
    assert!(made.cargo_log.contains("args=build --release"), "{}", made.cargo_log);
    assert!(made.cargo_log.contains("commit=(unset)"), "{}", made.cargo_log);

    let plist = made.out.join("Locust Native.app/Contents/Info.plist");
    assert_eq!(plist_value(&plist, "CFBundleIdentifier"), "lol.locust.native.preview");
    assert_eq!(plist_value(&plist, "CFBundleName"), "Locust Native");
    assert_eq!(plist_value(&plist, "CFBundleShortVersionString"), crate_version());
    // Beside Electron's Locust, the preview leaves locust:// links alone unless asked.
    let links = Command::new("/usr/bin/plutil").args(["-extract", "CFBundleURLTypes", "raw", "-o", "-"]).arg(&plist).output().unwrap();
    assert!(!links.status.success());
    let app = made.out.join("Locust Native.app");
    holds_the_notices(&app);
    holds_the_changes(&app);
    // Memory recall's model travels with the app; where it has not been staged, the script says the app has none.
    let staged = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../desktop/resources/recall");
    let staged = RECALL.iter().all(|(name, _)| staged.join(name).is_file());
    for (name, _) in RECALL {
        assert_eq!(app.join("Contents/Resources/recall").join(name).is_file(), staged, "{name}");
    }
    assert_eq!(made.said.contains("has no memory-recall model"), !staged, "{}", made.said);
    assert_eq!(visible_names(&made.out), vec!["Locust Native.app".to_owned()]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_argument_it_does_not_know_stops_it_before_anything_is_built() {
    let root = temp_root("unknown");
    let done = Command::new("/bin/sh")
        .arg(script())
        .arg("--relase")
        .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", root.join("bin").display()))
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .unwrap();
    assert!(!done.status.success());
    assert!(String::from_utf8_lossy(&done.stderr).contains("--relase"));
    assert!(!root.join("target").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// The script beside a repository of its own that has no notices, or empty ones: it stops in every mode, says which file
/// is missing, builds nothing and leaves no app.
#[test]
fn without_the_third_party_notices_it_stops_before_anything_is_built() {
    let root = temp_root("nonotices");
    let repo = root.join("repo");
    let (native, bin) = (repo.join("apps/native"), root.join("bin"));
    std::fs::create_dir_all(native.join("scripts")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::copy(script(), native.join("scripts/bundle-mac.sh")).unwrap();
    std::fs::write(native.join("Cargo.toml"), "[package]\nname = \"locust-native\"\nversion = \"1.2.3\"\n").unwrap();
    let cargo = bin.join("cargo");
    std::fs::write(&cargo, format!("#!/bin/sh\ntouch '{}'\n", root.join("built").display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
    let notices = repo.join("THIRD_PARTY_NOTICES.md");
    for empty in [false, true] {
        if empty {
            std::fs::write(&notices, "").unwrap();
        }
        for mode in [&["--release"][..], &["--buddy"], &[]] {
            let done = Command::new("/bin/sh")
                .arg(native.join("scripts/bundle-mac.sh"))
                .args(mode)
                .args(["--out", root.join("out").to_str().unwrap()])
                .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
                .env("CARGO_TARGET_DIR", root.join("target"))
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&done.stderr).into_owned();
            assert!(!done.status.success(), "{mode:?}: {said}");
            assert!(said.contains("no third-party notices at") && said.contains("THIRD_PARTY_NOTICES.md"), "{mode:?}: {said}");
            assert!(!root.join("built").exists(), "{mode:?} was built");
            assert!(!root.join("out").exists(), "{mode:?} left an app");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The libraries' licences cannot be gathered (here cargo cannot name the libraries): it stops, says so and leaves no app.
#[test]
fn without_the_rust_libraries_licences_it_makes_no_app() {
    let root = temp_root("norustnotices");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    stand_in_rustc(&root, &bin);
    let cargo = bin.join("cargo");
    std::fs::write(&cargo, "#!/bin/sh\n[ \"$1\" = build ] || exit 101\np=release; [ \"$2\" = --profile ] && p=$3; mkdir -p \"$CARGO_TARGET_DIR/$p\" && cp /usr/bin/true \"$CARGO_TARGET_DIR/$p/locust-native\"\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
    for mode in [&["--release"][..], &["--buddy"], &[]] {
        let done = Command::new("/bin/sh")
            .arg(script())
            .args(mode)
            .args(["--out", root.join("out").to_str().unwrap()])
            .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(!done.status.success(), "{mode:?}: {said}");
        assert!(said.contains("the Rust libraries' licences could not be gathered"), "{mode:?}: {said}");
        assert!(!root.join("out").exists(), "{mode:?} left an app");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A toolchain with no notices for the standard library, or no toolchain to ask: it stops before anything is built.
#[test]
fn without_the_standard_librarys_notices_it_stops_before_anything_is_built() {
    let root = temp_root("nostdnotices");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    stand_in_cargo(&root, &bin, &format!("touch '{}'\n", root.join("built").display()));
    for gone in [root.join("toolchain/share/doc/rust/COPYRIGHT-library.html"), bin.join("rustc")] {
        std::fs::remove_file(&gone).unwrap();
        for mode in [&["--release"][..], &["--buddy"], &[]] {
            let done = Command::new("/bin/sh")
                .arg(script())
                .args(mode)
                .args(["--out", root.join("out").to_str().unwrap()])
                .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
                .env("CARGO_TARGET_DIR", root.join("target"))
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&done.stderr).into_owned();
            assert!(!done.status.success(), "{mode:?}, no {}: {said}", gone.display());
            assert!(!root.join("built").exists(), "{mode:?} was built: {said}");
            assert!(!root.join("out").exists(), "{mode:?} left an app");
            if gone.ends_with("COPYRIGHT-library.html") {
                assert!(said.contains("no notices for Rust's standard library at"), "{mode:?}: {said}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_disk_image_that_cannot_be_made_stops_it_saying_why_and_leaves_no_image() {
    let root = temp_root("noimage");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // A stand-in `hdiutil` that fails the way the real one did on the big drive.
    let hdiutil = bin.join("hdiutil");
    std::fs::write(&hdiutil, "#!/bin/sh\necho 'hdiutil: create failed - No space left on device'\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&hdiutil, std::fs::Permissions::from_mode(0o755)).unwrap();
    stand_in_cargo(&root, &bin, "p=release; [ \"$2\" = --profile ] && p=$3; mkdir -p \"$CARGO_TARGET_DIR/$p\" && cp /usr/bin/true \"$CARGO_TARGET_DIR/$p/locust-native\"\n");
    let repo = stand_in_repo(&root, &bin);
    let out = root.join("out");
    let done = Command::new("/bin/sh")
        .arg(repo.join("apps/native/scripts/bundle-mac.sh"))
        .args(["--release", "--out", out.to_str().unwrap()])
        .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env_remove("LOCUST_BUILD_COMMIT")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(!done.status.success(), "{said}");
    assert!(said.contains("the disk image could not be made") && said.contains("No space left on device"), "{said}");
    assert!(!out.join(format!("Locust-{}-mac-{}.dmg", crate_version(), arch())).exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_image_macos_refuses_while_it_makes_another_is_asked_for_again_and_given_up_after_the_fifth() {
    for (refusals, asked) in [(2, 3), (99, 5)] {
        let root = temp_root("imageagain");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let count = root.join("asked");
        // A stand-in `hdiutil` that says what the real one said with ten images being made at once.
        let hdiutil = bin.join("hdiutil");
        std::fs::write(
            &hdiutil,
            format!(
                "#!/bin/sh\n[ \"$1\" = create ] || exit 0\necho x >> '{0}'\nif [ $(wc -l < '{0}') -le {refusals} ]; then echo 'hdiutil: create failed - Directory not empty'; exit 1; fi\nfor last; do :; done\necho image > \"$last\"\n",
                count.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hdiutil, std::fs::Permissions::from_mode(0o755)).unwrap();
        stand_in_cargo(&root, &bin, "p=release; [ \"$2\" = --profile ] && p=$3; mkdir -p \"$CARGO_TARGET_DIR/$p\" && cp /usr/bin/true \"$CARGO_TARGET_DIR/$p/locust-native\"\n");
        let repo = stand_in_repo(&root, &bin);
        let out = root.join("out");
        let done = Command::new("/bin/sh")
            .arg(repo.join("apps/native/scripts/bundle-mac.sh"))
            .args(["--release", "--out", out.to_str().unwrap()])
            .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .env_remove("LOCUST_BUILD_COMMIT")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        let made = asked > refusals;
        assert_eq!(std::fs::read_to_string(&count).unwrap().lines().count(), asked, "{said}");
        assert_eq!(done.status.success(), made, "{said}");
        assert_eq!(out.join(format!("Locust-{}-mac-{}.dmg", crate_version(), arch())).exists(), made);
        assert!(made || said.contains("the disk image could not be made") && said.contains("Directory not empty"), "{said}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn an_image_macos_leaves_attached_after_making_it_is_let_go_and_no_other_is() {
    // After a refusal as well as after a success: `hdiutil create` leaves either attached.
    for refusals in [0, 1] {
        let root = temp_root("imageheld");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // A stand-in `hdiutil` whose `create` leaves its image attached as the real one did, beside somebody else's.
        let hdiutil = bin.join("hdiutil");
        write_script(
            &hdiutil,
            &format!(
                "#!/bin/sh\nD='{0}'\ncase \"$1\" in\n\
                 create) for last; do :; done; echo image > \"$last\"; echo \"$last\" > \"$D/held\"; echo x >> \"$D/asked\"\n\
                 if [ $(wc -l < \"$D/asked\") -le {refusals} ]; then echo 'hdiutil: create failed - Directory not empty'; exit 1; fi ;;\n\
                 info) printf 'image-path      : /tmp/another.dmg\\n/dev/disk5\\tGUID_partition_scheme\\t\\n'\n\
                 if [ -f \"$D/held\" ]; then printf 'image-path      : %s\\n/dev/disk77\\tGUID_partition_scheme\\t\\n/dev/disk77s1\\tx\\t\\n' \"$(cat \"$D/held\")\"; fi ;;\n\
                 detach) echo \"$2\" >> \"$D/detached\"; [ \"$2\" = /dev/disk77 ] && rm -f \"$D/held\" ;;\nesac\n",
                root.display()
            ),
        );
        stand_in_cargo(&root, &bin, "p=release; [ \"$2\" = --profile ] && p=$3; mkdir -p \"$CARGO_TARGET_DIR/$p\" && cp /usr/bin/true \"$CARGO_TARGET_DIR/$p/locust-native\"\n");
        let repo = stand_in_repo(&root, &bin);
        let out = root.join("out");
        let done = Command::new("/bin/sh")
            .arg(repo.join("apps/native/scripts/bundle-mac.sh"))
            .args(["--release", "--out", out.to_str().unwrap()])
            .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .env_remove("LOCUST_BUILD_COMMIT")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(done.status.success(), "{said}");
        assert!(out.join(format!("Locust-{}-mac-{}.dmg", crate_version(), arch())).exists());
        assert!(!root.join("held").exists(), "still attached: {said}");
        let let_go = std::fs::read_to_string(root.join("detached")).unwrap();
        assert_eq!(let_go.lines().collect::<Vec<_>>(), vec!["/dev/disk77"; refusals + 1], "{said}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

fn write_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn the_buddy_bundle_is_its_own_app() {
    let root = temp_root("buddy");
    let made = bundle(&root, &["--buddy", "--out", root.join("out").to_str().unwrap()], None);

    // Its own small app, beside nothing else: no Locust Native, no disk image.
    assert_eq!(visible_names(&made.out), vec!["Locust Buddy.app".to_owned()]);
    let app = made.out.join("Locust Buddy.app");
    let plist = app.join("Contents/Info.plist");
    assert_eq!(plist_value(&plist, "CFBundleIdentifier"), "lol.locust.buddy.preview");
    assert_eq!(plist_value(&plist, "CFBundleName"), "Locust Buddy");
    assert_eq!(plist_value(&plist, "CFBundleExecutable"), "locust-buddy");
    assert_eq!(plist_value(&plist, "CFBundleShortVersionString"), crate_version());
    // An accessory: no Dock icon.
    assert_eq!(plist_value(&plist, "LSUIElement"), "true");
    // The build's binary, copied under the name that selects the buddy, and signed.
    assert!(app.join("Contents/MacOS/locust-buddy").is_file());
    assert!(!app.join("Contents/MacOS/locust-native").exists());
    assert!(app.join("Contents/Resources/icon.icns").is_file());
    holds_the_notices(&app);
    let signed = Command::new("/usr/bin/codesign").args(["--verify", "--deep"]).arg(&app).output().unwrap();
    assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
    // It listens and speaks aloud, but never records: no microphone string, and no locust:// links.
    for key in ["NSMicrophoneUsageDescription", "CFBundleURLTypes"] {
        let read = Command::new("/usr/bin/plutil").args(["-extract", key, "raw", "-o", "-"]).arg(&plist).output().unwrap();
        assert!(!read.status.success(), "{key} should be absent");
    }
    // One build, the same one as the others'.
    assert!(made.cargo_log.contains("args=build --release"), "{}", made.cargo_log);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_ordinary_bundle_is_unchanged() {
    // Control: without --buddy the app is the one it always was, an executable of its own name, no LSUIElement, the
    // microphone string, and nothing of the buddy beside it.
    let root = temp_root("ordinary");
    let made = bundle(&root, &["--out", root.join("out").to_str().unwrap()], None);
    assert_eq!(visible_names(&made.out), vec!["Locust Native.app".to_owned()]);
    let app = made.out.join("Locust Native.app");
    let plist = app.join("Contents/Info.plist");
    assert_eq!(plist_value(&plist, "CFBundleExecutable"), "locust-native");
    assert_eq!(plist_value(&plist, "CFBundleIdentifier"), "lol.locust.native.preview");
    assert!(plist_value(&plist, "NSMicrophoneUsageDescription").contains("microphone"));
    assert!(app.join("Contents/MacOS/locust-native").is_file());
    assert!(!app.join("Contents/MacOS/locust-buddy").exists());
    let read = Command::new("/usr/bin/plutil").args(["-extract", "LSUIElement", "raw", "-o", "-"]).arg(&plist).output().unwrap();
    assert!(!read.status.success(), "LSUIElement should be absent");
    let plain = std::fs::read_to_string(&plist).unwrap();
    assert!(!plain.contains("buddy") && !plain.contains("Buddy"), "{plain}");
    // The whole Info.plist, byte for byte as it was before --buddy existed.
    let version = crate_version();
    let was = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n\
<key>CFBundleName</key><string>Locust Native</string>\n<key>CFBundleDisplayName</key><string>Locust Native</string>\n\
<key>CFBundleIdentifier</key><string>lol.locust.native.preview</string>\n<key>CFBundleExecutable</key><string>locust-native</string>\n\
<key>CFBundleIconFile</key><string>icon</string>\n<key>CFBundlePackageType</key><string>APPL</string>\n\
<key>CFBundleShortVersionString</key><string>{version}</string>\n<key>CFBundleVersion</key><string>{version}</string>\n\
<key>LSMinimumSystemVersion</key><string>13.0</string>\n<key>NSHighResolutionCapable</key><true/>\n\
<key>NSMicrophoneUsageDescription</key><string>Locust uses the microphone only while you use voice typing or a voice call.</string>\n\n\
</dict></plist>\n"
    );
    assert_eq!(plain, was);
    let _ = std::fs::remove_dir_all(&root);
}
