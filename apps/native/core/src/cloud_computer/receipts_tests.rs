use super::super::{CloudComputerHost, CommandAnswer, GhRequest, GitRequest};
use super::*;
use crate::cloud_turns::{CloudComputerError, CloudComputers};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture {
    root: PathBuf,
    local: PathBuf,
    electron: PathBuf,
}

impl Fixture {
    fn new(contents: Option<&str>) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "locust-owned-test-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("native")).unwrap();
        fs::create_dir(root.join("desktop")).unwrap();
        let local = root.join("native/cloud-ownership.json");
        let electron = root.join("desktop/cloud-turns.json");
        if let Some(contents) = contents {
            fs::write(&electron, contents).unwrap();
        }
        Self {
            root,
            local,
            electron,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const EMPTY: &str = r#"{"turns":{},"tasks":{}}"#;
fn answer(code: i32, stdout: &str) -> CommandAnswer {
    CommandAnswer {
        code,
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}
fn reason(error: CloudComputerError) -> String {
    match error {
        CloudComputerError::Other(message) => message,
        _ => panic!("wrong error"),
    }
}
fn no_git(_: GitRequest<'_>) -> CommandAnswer {
    panic!("receipt operations do not call git")
}

#[test]
fn find_recognizes_the_electron_machine_for_only_its_recorded_repository() {
    let contents = r#"{"turns":{"m_123":{"taskId":"t_abc123"}},"tasks":{
        "t_abc123":{"taskId":"t_abc123","codespace":"owned-space","repo":"Acme/hearth"}
    }}"#;
    let f = Fixture::new(Some(contents));
    let gh = |req: GhRequest<'_>| {
        assert_eq!(req.args[1], "list");
        answer(
            0,
            r#"[{"name":"owned-space","displayName":"locust-hearth","repository":"acme/hearth","state":"Available"},{"name":"lookalike-space","displayName":"locust-hearth","repository":"other/hearth","state":"Available"}]"#,
        )
    };
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(
        host.find("ACME/HEARTH").unwrap().unwrap().name,
        "owned-space"
    );
    assert!(host.find("other/hearth").is_err());
    assert_eq!(fs::read_to_string(&f.electron).unwrap(), contents);
    assert_eq!(
        fs::read_dir(f.electron.parent().unwrap()).unwrap().count(),
        1
    );
    drop(host);
    fs::remove_file(&f.electron).unwrap();
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(
        host.find("acme/hearth").unwrap().unwrap().name,
        "owned-space"
    );
}

#[test]
fn make_persists_ownership_and_does_not_purchase_a_second_computer() {
    let f = Fixture::new(Some(EMPTY));
    let makes = AtomicUsize::new(0);
    let gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "list" if makes.load(Ordering::Relaxed) == 0 => answer(0, "[]"),
        "list" => answer(
            0,
            r#"[{"name":"made-space","displayName":"locust-hearth","repository":"acme/hearth"}]"#,
        ),
        "create" => {
            makes.fetch_add(1, Ordering::Relaxed);
            answer(0, "made-space\n")
        }
        other => panic!("unexpected request: {other}"),
    };
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(host.make("acme/hearth", None).unwrap(), "made-space");
    drop(host);
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(host.make("acme/hearth", None).unwrap(), "made-space");
    assert_eq!(makes.load(Ordering::Relaxed), 1);
}

#[test]
fn broken_ownership_does_not_reach_create() {
    let gh = |_: GhRequest<'_>| panic!("unreadable receipt contacted GitHub");
    for contents in [Some("{"), Some(r#"{"tasks":{},"turns":null}"#)] {
        let f = Fixture::new(contents);
        assert!(CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).is_err());
        assert!(!f.local.exists());
    }

    let f = Fixture::new(Some(EMPTY));
    fs::write(&f.local, "{").unwrap();
    assert!(CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).is_err());
    fs::remove_file(&f.local).unwrap();
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    fs::remove_file(&f.local).unwrap();
    assert!(host.make("acme/hearth", None).is_err());
}

#[test]
fn uncertain_create_stays_blocked_after_reopen() {
    let f = Fixture::new(Some(EMPTY));
    let makes = AtomicUsize::new(0);
    let gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "list" => answer(0, "[]"),
        "create" => {
            makes.fetch_add(1, Ordering::Relaxed);
            answer(-1, "")
        }
        other => panic!("unexpected request: {other}"),
    };
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert!(host.make("acme/hearth", None).is_err());
    drop(host);
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(reason(host.make("acme/hearth", None).unwrap_err()), PENDING);
    assert_eq!(makes.load(Ordering::Relaxed), 1);
}

#[test]
fn unwritable_receipt_blocks_create_before_it_can_cost_anything() {
    let f = Fixture::new(Some(EMPTY));
    let gh = |req: GhRequest<'_>| {
        assert_eq!(req.args[1], "list");
        fs::remove_file(&f.local).unwrap();
        fs::create_dir(&f.local).unwrap();
        answer(0, "[]")
    };
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(
        reason(host.make("acme/hearth", None).unwrap_err()),
        UNWRITABLE
    );
}

#[test]
fn missing_electron_file_or_directory_seeds_empty_native_receipts() {
    for missing_parent in [false, true] {
        let calls = AtomicUsize::new(0);
        let gh = |req: GhRequest<'_>| {
            calls.fetch_add(1, Ordering::Relaxed);
            match req.args[1].as_str() {
                "list" => answer(0, "[]"),
                "create" => answer(0, "made-space\n"),
                other => panic!("unexpected request: {other}"),
            }
        };
        let f = Fixture::new(None);
        if missing_parent {
            fs::remove_dir(f.electron.parent().unwrap()).unwrap();
        }
        let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
        assert!(host.creation_receipts().is_empty());
        assert!(f.local.is_file());
        assert!(!f.electron.exists());
        assert_eq!(f.electron.parent().unwrap().exists(), !missing_parent);
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert_eq!(host.make("acme/hearth", None).unwrap(), "made-space");
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        drop(host);
        let reopened =
            CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
        assert_eq!(
            reopened.creation_receipts().get("made-space").unwrap(),
            "acme/hearth"
        );
        assert!(!f.electron.exists());
        assert_eq!(calls.load(Ordering::Relaxed), 2);
    }
}

#[test]
fn an_invalid_electron_parent_or_file_is_not_an_empty_import() {
    let gh = |_: GhRequest<'_>| panic!("import must not call gh");
    let f = Fixture::new(None);
    let parent = f.electron.parent().unwrap();
    fs::remove_dir(parent).unwrap();
    fs::write(parent, "not a directory").unwrap();
    assert!(CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).is_err());
    assert!(!f.local.exists());
    fs::remove_file(parent).unwrap();
    fs::create_dir(parent).unwrap();
    fs::create_dir(&f.electron).unwrap();
    assert!(CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).is_err());
    assert!(!f.local.exists());
}

#[test]
fn empty_import_does_not_adopt_or_duplicate_a_matching_unreceipted_machine() {
    let f = Fixture::new(None);
    let gh = |req: GhRequest<'_>| {
        assert_eq!(req.args[1], "list");
        answer(
            0,
            r#"[{"name":"existing-space","displayName":"locust-hearth","repository":"acme/hearth"}]"#,
        )
    };
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert!(host.find("acme/hearth").is_err());
    assert!(host.make("acme/hearth", None).is_err());
    assert!(host.creation_receipts().is_empty());
}

#[cfg(unix)]
#[test]
fn inaccessible_electron_directory_is_not_an_empty_import() {
    use std::os::unix::fs::PermissionsExt;
    let gh = |_: GhRequest<'_>| panic!("import must not call gh");
    let f = Fixture::new(Some(EMPTY));
    let parent = f.electron.parent().unwrap();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o600)).unwrap();
    // Root can still traverse the directory; use ENOTDIR coverage there.
    let failure = fs::symlink_metadata(&f.electron).err();
    let opened = failure
        .as_ref()
        .map(|_| CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron));
    fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).unwrap();
    if let (Some(error), Some(opened)) = (failure, opened) {
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(opened.is_err());
        assert!(!f.local.exists());
    }
}

#[cfg(unix)]
#[test]
fn transaction_unlocks_even_if_a_child_inherited_the_description() {
    let f = Fixture::new(Some(EMPTY));
    let (file, _) = ReceiptFile::open(&f.local, &f.electron).unwrap();
    let lock = file.lock().unwrap();
    // dup shares the open file description, like a child before its exec.
    let inherited = lock.0.try_clone().unwrap();
    assert!(
        file.lock().is_err(),
        "a live transaction cannot be interrupted"
    );
    drop(lock);
    assert!(
        file.lock().is_ok(),
        "a completed transaction releases its lock"
    );
    drop(inherited);
}
