//! Fail closed if tests bypass the Cargo runner or request non-temporary stores.
use std::path::{Path, PathBuf};

/// Windows canonicalize returns verbatim disk/UNC paths; the runner gives the
/// child ordinary absolute paths. Only those two equivalent spellings may be
/// compared. Device namespaces have no such equivalence.
#[cfg(any(windows, test))]
fn windows_ordinary(path: &str) -> Option<String> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        let mut components = rest.split('\\');
        if components.next().is_none_or(str::is_empty) || components.next().is_none_or(str::is_empty) {
            return None;
        }
        return Some(format!(r"\\{rest}"));
    }
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        return (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
            .then(|| rest.to_owned());
    }
    if path.starts_with(r"\\.\") {
        return None;
    }
    Some(path.to_owned())
}

fn comparable(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    { Some(PathBuf::from(windows_ordinary(path.to_str()?)?)) }
    #[cfg(not(windows))]
    { Some(path.to_owned()) }
}

fn inside(path: &Path, root: &Path) -> bool {
    comparable(path).zip(comparable(root)).is_some_and(|(path, root)| {
        path.is_absolute() && root.is_absolute() && path.starts_with(root)
    })
}

pub fn require_temporary(path: &Path) {
    let root = std::env::var_os("LOCUST_TEST_ROOT")
        .expect("Test isolation guard: use cargo test with the configured isolated runner");
    let root = Path::new(&root).canonicalize().expect("test root");
    let mut normalized = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            std::path::Component::CurDir => {}
            other => normalized.push(other),
        }
    }
    assert!(
        inside(&normalized, &root),
        "Test isolation guard refused {}",
        path.display()
    );
    // Use the real path spelling to resolve its existing ancestor: normalizing
    // a name for comparison must never be permission to follow another target.
    let mut ancestor = path;
    loop {
        match std::fs::symlink_metadata(ancestor) {
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                ancestor = ancestor.parent().expect("test path must be absolute");
            }
            Err(_) => panic!("Test isolation guard refused {}", path.display()),
        }
    }
    let resolved = ancestor.canonicalize()
        .unwrap_or_else(|_| panic!("Test isolation guard refused {}", path.display()));
    assert!(
        inside(&resolved, &root),
        "Test isolation guard refused {}",
        path.display()
    );
}

#[test]
fn home_and_native_data_are_temporary() {
    for name in [
        "HOME",
        "LOCUST_NATIVE_DATA",
        "XDG_CONFIG_HOME",
        "APPDATA",
        "CODEX_HOME",
    ] {
        require_temporary(Path::new(&std::env::var_os(name).expect(name)));
    }
    #[cfg(windows)]
    for name in ["USERPROFILE", "LOCALAPPDATA", "TMP", "TEMP", "TMPDIR", "CLAUDE_CONFIG_DIR", "GH_CONFIG_DIR"] {
        require_temporary(Path::new(&std::env::var_os(name).expect(name)));
    }
}

#[test]
#[should_panic(expected = "Test isolation guard refused")]
fn guard_rejects_non_temporary_store_paths() {
    require_temporary(Path::new(
        "/Users/locust/Library/Application Support/@teammate/desktop-native",
    ));
}

/// The guard is asked about both folders a store is given, not one of them twice.
#[test]
fn a_store_is_refused_when_either_of_its_folders_is_not_temporary() {
    let root = PathBuf::from(std::env::var_os("LOCUST_TEST_ROOT").unwrap()).canonicalize().unwrap();
    let (inside, outside) = (root.join("two-folders"), root.parent().unwrap().join("not-the-test-root"));
    let made = |native: &Path, electron: &Path| {
        let (native, electron) = (native.to_owned(), electron.to_owned());
        std::panic::catch_unwind(move || drop(crate::store::Store::new(native, electron)))
    };
    assert!(made(&inside.join("native"), &inside.join("electron")).is_ok());
    assert!(made(&inside.join("native"), &outside).is_err(), "Electron's folder is asked about too");
    assert!(made(&outside, &inside.join("electron")).is_err());
}

#[test]
fn job249_windows_verbatim_spellings_match_only_disk_and_unc_names() {
    for (plain, verbatim) in [
        (r"C:\test\profile", r"\\?\C:\test\profile"),
        (r"\\host\share\test\profile", r"\\?\UNC\host\share\test\profile"),
    ] {
        assert_eq!(windows_ordinary(plain).as_deref(), Some(plain));
        assert_eq!(windows_ordinary(verbatim).as_deref(), Some(plain));
    }
    for untrusted in [r"\\.\PhysicalDrive0", r"\\?\GLOBALROOT\Device\HarddiskVolume1",
                      r"\\?\C:relative", r"\\?\UNC\host\", r"\\?\Volume{name}\"] {
        assert_eq!(windows_ordinary(untrusted), None);
    }
}

#[cfg(windows)]
#[test]
fn job249_runner_windows_plain_root_and_verbatim_existing_ancestor_agree() {
    let root = PathBuf::from(std::env::var_os("LOCUST_TEST_ROOT").unwrap());
    require_temporary(&root.join("not-created").join("yet"));
    let canonical = root.canonicalize().unwrap();
    require_temporary(&canonical.join("not-created").join("yet"));
    let escaped = root.parent().unwrap().join("not-the-test-root");
    assert!(std::panic::catch_unwind(|| require_temporary(&escaped)).is_err());
}

#[cfg(unix)]
#[test]
fn job249_runner_refuses_dangling_and_resolved_ancestor_outside_its_root() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let root = PathBuf::from(std::env::var_os("LOCUST_TEST_ROOT").unwrap());
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let link = root.join(format!("guard-outside-{}-{n}", std::process::id()));
    std::os::unix::fs::symlink(root.parent().unwrap(), &link).unwrap();
    assert!(std::panic::catch_unwind(|| require_temporary(&link.join("not-created"))).is_err());
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(root.parent().unwrap().join("not-existing-locust-isolation"), &link).unwrap();
    assert!(std::panic::catch_unwind(|| require_temporary(&link)).is_err());
    std::fs::remove_file(&link).unwrap();
}
