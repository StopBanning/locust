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
fn api_ok(body: &str) -> CommandAnswer {
    answer(
        0,
        &format!("HTTP/2.0 200 OK\nX-Oauth-Scopes: codespace, repo\r\n\r\n{body}"),
    )
}

fn account_for(req: &GhRequest<'_>, machine: &str) -> CommandAnswer {
    assert_eq!(
        &req.args[..4],
        ["api", "--hostname", "github.com", "--include"]
    );
    if req.args[4] == "user" {
        api_ok(r#"{"id":42}"#)
    } else {
        assert_eq!(&req.args[4], &format!("user/codespaces/{machine}"));
        api_ok(
            &json!({"name":machine,"owner":{"id":42},"repository":{"full_name":"acme/hearth"}})
                .to_string(),
        )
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
        if req.args[0] == "api" {
            return account_for(&req, "owned-space");
        }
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
    assert_eq!(
        ReceiptFile(f.local.clone())
            .read()
            .unwrap()
            .2
            .get("owned-space"),
        Some(&42)
    );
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
        "--hostname" => account_for(&req, "made-space"),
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
    assert_eq!(
        ReceiptFile(f.local.clone())
            .read()
            .unwrap()
            .2
            .get("made-space"),
        Some(&42)
    );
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
        "--hostname" => account_for(&req, "made-space"),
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

// GitHub said no, so nothing was made: the repository is not locked out of cloud computers for good.
#[test]
fn a_create_github_refused_can_be_tried_again() {
    let f = Fixture::new(Some(EMPTY));
    let makes = AtomicUsize::new(0);
    let gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "--hostname" => account_for(&req, "made-space"),
        "list" => answer(0, "[]"),
        "create" => match makes.fetch_add(1, Ordering::Relaxed) {
            0 => answer(1, "error creating codespace: HTTP 402: spending limit reached"),
            _ => answer(1, "error creating codespace: failed to get codespace: HTTP 404: Not Found"),
        },
        other => panic!("unexpected request: {other}"),
    };
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert!(host.make("acme/hearth", None).is_err());
    // The second is asked for. It may have been made before the line about reading it, so it stays marked.
    assert_ne!(reason(host.make("acme/hearth", None).unwrap_err()), PENDING);
    assert_eq!(makes.load(Ordering::Relaxed), 2);
    assert_eq!(reason(host.make("acme/hearth", None).unwrap_err()), PENDING);
    assert_eq!(makes.load(Ordering::Relaxed), 2);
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
            if req.args[0] == "api" {
                return account_for(&req, "made-space");
            }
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
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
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

#[derive(Clone, Copy)]
enum Check {
    Gone,
    Present,
    PresentThenGone,
    DifferentAccount,
    SignedOut,
    NoScope,
    ConflictingScope,
    OrgRestriction,
    Timeout,
    Network,
    Forbidden,
    RateLimited,
    Exhausted404,
    InvalidRateHeader,
    Other404,
    NoRepoAccess,
    ListedInRepo,
    PartialRepoPage,
    PaginatedRepoPage,
    AccountChanged,
}

fn from_github(code: i32, status: &str, headers: &str, json: &str, stderr: &str) -> CommandAnswer {
    CommandAnswer {
        code,
        stdout: format!("HTTP/2.0 {status}\n{headers}\r\n{json}").into_bytes(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

const SCOPES: &str = "X-Oauth-Scopes: codespace, repo\r\n";
const NOT_FOUND: &str = "gh: Not Found (HTTP 404)\n";
const NAMED: &str = "owned-space";
const REPO: &str = "acme/hearth";

struct Protocol {
    check: Check,
    accounts: AtomicUsize,
    detail: AtomicUsize,
    removes: AtomicUsize,
}

impl Protocol {
    fn new(check: Check) -> Self {
        Self {
            check,
            accounts: 0.into(),
            detail: 0.into(),
            removes: 0.into(),
        }
    }

    fn reply(&self, req: GhRequest<'_>) -> CommandAnswer {
        if req.args[0] == "codespace" {
            return match req.args[1].as_str() {
                "list" => answer(0, "[]"),
                "delete" => {
                    assert_eq!(&req.args[2..], ["-c", NAMED, "--force"]);
                    self.removes.fetch_add(1, Ordering::Relaxed);
                    if matches!(self.check, Check::DifferentAccount) {
                        answer(0, "")
                    } else {
                        answer(1, "")
                    }
                }
                _ => panic!("reconciliation must not start another computer"),
            };
        }
        assert_eq!(
            &req.args[..4],
            ["api", "--hostname", "github.com", "--include"]
        );
        assert_eq!(req.timeout, std::time::Duration::from_secs(30));
        match req.args[4].as_str() {
            "user" => {
                let prev = self.accounts.fetch_add(1, Ordering::Relaxed);
                match self.check {
                    Check::SignedOut => from_github(
                        1,
                        "401 Unauthorized",
                        "",
                        r#"{"message":"Requires authentication"}"#,
                        "",
                    ),
                    Check::DifferentAccount => api_ok(r#"{"id":99}"#),
                    Check::AccountChanged if prev > 0 => api_ok(r#"{"id":99}"#),
                    _ => api_ok(r#"{"id":42}"#),
                }
            }
            "user/codespaces/owned-space" => {
                self.detail.fetch_add(1, Ordering::Relaxed);
                match self.check {
                    Check::Present => account_for(&req, NAMED),
                    Check::PresentThenGone if self.removes.load(Ordering::Relaxed) == 0 => {
                        account_for(&req, NAMED)
                    }
                    Check::Timeout => answer(-1, ""),
                    Check::Network => answer(1, ""),
                    Check::Forbidden => {
                        from_github(1, "403 Forbidden", SCOPES, r#"{"message":"Forbidden"}"#, "")
                    }
                    Check::RateLimited => from_github(
                        1,
                        "429 Too Many Requests",
                        SCOPES,
                        r#"{"message":"Too Many Requests"}"#,
                        "",
                    ),
                    Check::NoScope => from_github(
                        1,
                        "404 Not Found",
                        "X-Oauth-Scopes: repo\r\n",
                        r#"{"message":"Not Found"}"#,
                        NOT_FOUND,
                    ),
                    Check::ConflictingScope => from_github(
                        1,
                        "404 Not Found",
                        "X-Oauth-Scopes: codespace\r\nX-OAuth-Scopes: repo\r\n",
                        r#"{"message":"Not Found"}"#,
                        NOT_FOUND,
                    ),
                    Check::OrgRestriction => from_github(
                        1,
                        "404 Not Found",
                        "X-Oauth-Scopes: codespace\r\nX-Github-Sso: required\r\n",
                        r#"{"message":"Not Found"}"#,
                        NOT_FOUND,
                    ),
                    // A masked 404 with an exhausted or malformed limit is not proof of deletion.
                    Check::Exhausted404 => from_github(
                        1,
                        "404 Not Found",
                        "X-Oauth-Scopes: codespace\r\nX-RateLimit-Remaining: 00\r\n",
                        r#"{"message":"Not Found"}"#,
                        NOT_FOUND,
                    ),
                    Check::InvalidRateHeader => from_github(
                        1,
                        "404 Not Found",
                        "X-Oauth-Scopes: codespace\r\nX-RateLimit-Remaining: unknown\r\n",
                        r#"{"message":"Not Found"}"#,
                        NOT_FOUND,
                    ),
                    Check::Other404 => from_github(
                        1,
                        "404 Not Found",
                        SCOPES,
                        r#"{"message":"Does not match"}"#,
                        NOT_FOUND,
                    ),
                    _ => from_github(
                        1,
                        "404 Not Found",
                        "X-Oauth-Scopes: codespace, repo\r\nVary: Accept\r\nVary: Accept-Encoding\r\n",
                        r#"{"message":"Not Found","status":"404"}"#,
                        NOT_FOUND,
                    ),
                }
            }
            "repos/acme/hearth/codespaces" => match self.check {
                Check::NoRepoAccess => from_github(
                    1,
                    "404 Not Found",
                    SCOPES,
                    r#"{"message":"Not Found"}"#,
                    NOT_FOUND,
                ),
                Check::ListedInRepo => {
                    api_ok(r#"{"total_count":1,"codespaces":[{"name":"owned-space"}]}"#)
                }
                Check::PartialRepoPage => api_ok(r#"{"total_count":10,"codespaces":[]}"#),
                Check::PaginatedRepoPage => from_github(
                    0,
                    "200 OK",
                    "X-Oauth-Scopes: codespace\r\nLink: <https://api.github.com/next>; rel=\"next\"\r\n",
                    r#"{"total_count":0,"codespaces":[]}"#,
                    "",
                ),
                _ => api_ok(r#"{"total_count":0,"codespaces":[]}"#),
            },
            _ => panic!("wrong endpoint"),
        }
    }
}

fn old_receipt(f: &Fixture, bound: bool) {
    let mut data = json!({"version":1, "owned":{NAMED: REPO},"pending":false});
    if bound {
        data["accounts"] = json!({NAMED:42});
    }
    fs::write(&f.local, data.to_string()).unwrap();
}

#[test]
fn named_absence_clears_only_that_receipt_without_creating() {
    let f = Fixture::new(Some(EMPTY));
    old_receipt(&f, true);
    let protocol = Protocol::new(Check::Gone);
    let gh = |req: GhRequest<'_>| protocol.reply(req);
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(
        reason(host.find(REPO).unwrap_err()),
        super::super::reconcile::CLEARED
    );
    assert_eq!(protocol.detail.load(Ordering::Relaxed), 1);
    assert_eq!(protocol.accounts.load(Ordering::Relaxed), 2);
    let reopened = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert!(reopened.creation_receipts().is_empty());
    assert!(reopened.find(REPO).unwrap().is_none());
}

#[test]
fn ambiguous_provider_answers_never_clear_a_receipt() {
    for check in [
        Check::Present,
        Check::DifferentAccount,
        Check::SignedOut,
        Check::NoScope,
        Check::ConflictingScope,
        Check::OrgRestriction,
        Check::Timeout,
        Check::Network,
        Check::Forbidden,
        Check::RateLimited,
        Check::Exhausted404,
        Check::InvalidRateHeader,
        Check::Other404,
        Check::NoRepoAccess,
        Check::ListedInRepo,
        Check::PartialRepoPage,
        Check::PaginatedRepoPage,
        Check::AccountChanged,
    ] {
        let f = Fixture::new(Some(EMPTY));
        old_receipt(&f, true);
        let protocol = Protocol::new(check);
        let gh = |req: GhRequest<'_>| protocol.reply(req);
        let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
        let before = fs::read(&f.local).unwrap();
        assert!(host.find(REPO).is_err());
        assert_eq!(fs::read(&f.local).unwrap(), before);
    }
}

#[test]
fn already_gone_remove_succeeds_only_for_a_confirmed_owner() {
    for (bound, check, expected) in [
        (true, Check::Gone, true),
        (true, Check::PresentThenGone, true),
        (false, Check::Gone, false),
        (true, Check::DifferentAccount, false),
        (true, Check::NoScope, false),
        (true, Check::Timeout, false),
    ] {
        let f = Fixture::new(Some(EMPTY));
        old_receipt(&f, bound);
        let protocol = Protocol::new(check);
        let gh = |req: GhRequest<'_>| protocol.reply(req);
        let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
        assert_eq!(host.remove(NAMED).is_ok(), expected);
        assert_eq!(
            protocol.removes.load(Ordering::Relaxed),
            usize::from(matches!(check, Check::PresentThenGone))
        );
        let reopened =
            CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
        assert_eq!(reopened.creation_receipts().is_empty(), expected);
    }
}

#[test]
fn unbound_absent_legacy_receipt_is_not_assigned_to_current_login() {
    let f = Fixture::new(Some(EMPTY));
    old_receipt(&f, false);
    let protocol = Protocol::new(Check::Gone);
    let gh = |req: GhRequest<'_>| protocol.reply(req);
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(
        reason(host.find(REPO).unwrap_err()),
        super::super::reconcile::UNBOUND
    );
    assert_eq!(host.creation_receipts()[NAMED], REPO);
}

#[test]
fn a_read_of_other_receipts_does_not_wait_for_an_in_flight_writer() {
    let f = Fixture::new(Some(EMPTY));
    old_receipt(&f, true);
    let held = ReceiptFile(f.local.clone());
    let lock = held.update().unwrap();
    let gh = |_: GhRequest<'_>| panic!("opening receipts must not reach gh");
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(host.creation_receipts()[NAMED], REPO);
    assert!(held.update().is_err());
    drop(lock);
}

#[test]
fn an_uncertain_create_only_holds_its_own_repository_across_hosts() {
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;
    const OTHER: &str = "acme/porch";
    const OTHER_NAME: &str = "porch-space";
    const CHILD: &str = "LOCUST_RECEIPT_EXTERNAL_CHILD";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        let gh = |_: GhRequest<'_>| panic!("external repository busy must refuse before gh");
        let other = CloudComputerHost::open_receipts(
            &gh,
            &no_git,
            &root.join("native/cloud-ownership.json"),
            &root.join("desktop/cloud-turns.json"),
        )
        .unwrap();
        let same = other.make("Acme/HEARTH", None);
        assert!(
            reason(same.unwrap_err()).contains("busy"),
            "the same repository is still taken across hosts, regardless of case"
        );
        return;
    }
    let f = Fixture::new(Some(EMPTY));
    let (entered, waiting) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let resume = Mutex::new(resume);
    let creates = Mutex::new(Vec::new());
    let gh = |req: GhRequest<'_>| {
        if req.args[0] == "api" {
            return match req.args[4].as_str() {
                "user" => api_ok(r#"{"id":42}"#),
                "user/codespaces/porch-space" => api_ok(
                    &json!({"name":OTHER_NAME,"owner":{"id":42},"repository":{"full_name":OTHER}})
                        .to_string(),
                ),
                _ => panic!("wrong detail lookup"),
            };
        }
        match req.args[1].as_str() {
            "list" => answer(0, "[]"),
            "create" => {
                let repo = &req.args[3];
                creates.lock().unwrap().push(repo.clone());
                if repo.eq_ignore_ascii_case(REPO) {
                    entered.send(()).unwrap();
                    resume
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(30))
                        .ok();
                    answer(-1, "")
                } else {
                    assert_eq!(repo, OTHER);
                    answer(0, OTHER_NAME)
                }
            }
            "delete" => {
                assert_eq!(&req.args[2..], ["-c", OTHER_NAME, "--force"]);
                answer(0, "")
            }
            _ => panic!("unexpected request"),
        }
    };
    let open = || CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    std::thread::scope(|scope| {
        let release = release; // Also unblocks the worker if a fixture assertion panics.
        let first = open();
        let paid = scope.spawn(move || first.make(REPO, None));
        waiting.recv_timeout(Duration::from_secs(30)).unwrap();
        let other = open();
        let (_, module) = module_path!().split_once("::").unwrap();
        let test =
            format!("{module}::an_uncertain_create_only_holds_its_own_repository_across_hosts");
        let external = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &test])
            .env(CHILD, &f.root)
            .output()
            .unwrap();
        let made = other.make(OTHER, None);
        let snapshot = read_json(&f.local).unwrap();
        let removed = other.remove(OTHER_NAME);
        release.send(()).unwrap();
        let output = String::from_utf8_lossy(&external.stdout);
        assert!(
            external.status.success() && output.contains("1 passed"),
            "{output}"
        );
        assert!(
            paid.join().unwrap().is_err(),
            "the first provider reply is uncertain"
        );
        assert_eq!(made.unwrap(), OTHER_NAME);
        removed.unwrap();
        assert_eq!(snapshot["owned"][OTHER_NAME], OTHER);
        assert_eq!(snapshot["accounts"][OTHER_NAME], 42);
        assert_eq!(snapshot["pending"], true, "legacy readers must fail closed");
        assert_eq!(snapshot["pendingRepos"], json!([REPO]));
    });
    let reopened = open();
    assert_eq!(reason(reopened.make(REPO, None).unwrap_err()), PENDING);
    assert_eq!(reopened.make(OTHER, None).unwrap(), OTHER_NAME);
    assert_eq!(*creates.lock().unwrap(), [REPO, OTHER, OTHER]);
    let snapshot = read_json(&f.local).unwrap();
    assert_eq!(snapshot["pendingRepos"], json!([REPO]));
    assert_eq!(snapshot["owned"][OTHER_NAME], OTHER);
}

#[test]
fn v1_legacy_uncertain_create_still_blocks_every_repository() {
    let f = Fixture::new(Some(EMPTY));
    fs::write(&f.local, r#"{"version":1,"owned":{},"pending":true}"#).unwrap();
    let gh = |req: GhRequest<'_>| {
        assert_eq!(&req.args[..2], ["codespace", "list"]);
        answer(0, "[]")
    };
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    for repo in [REPO, "different/porch"] {
        assert_eq!(reason(host.make(repo, None).unwrap_err()), PENDING);
    }
    assert!(read_json(&f.local).unwrap().get("pendingRepos").is_none());
}

#[test]
fn noncanonical_or_inconsistent_pending_repo_sets_fail_closed() {
    let f = Fixture::new(Some(EMPTY));
    for (flag, repos) in [
        (true, json!([])),
        (true, json!(["ACME/hearth"])),
        (true, json!(["acme/hearth", "acme/hearth"])),
        (true, json!(["not a repository"])),
        (false, json!([REPO])),
    ] {
        fs::write(
            &f.local,
            json!({"version":1,"owned":{},"pending":flag,"pendingRepos":repos}).to_string(),
        )
        .unwrap();
        let gh = |_: GhRequest<'_>| panic!("invalid ownership must not reach the provider");
        assert!(CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).is_err());
    }
}

#[test]
fn an_older_provider_reply_merges_into_the_latest_receipts() {
    const OTHER: &str = "acme/porch";
    let f = Fixture::new(Some(EMPTY));
    let second_gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "list" => answer(0, "[]"),
        "create" => answer(0, "porch-space"),
        "--hostname" => match req.args[4].as_str() {
            "user" => api_ok(r#"{"id":42}"#),
            "user/codespaces/porch-space" => api_ok(
                &json!({"name":"porch-space","owner":{"id":42},"repository":{"full_name":OTHER}})
                    .to_string(),
            ),
            _ => panic!("unexpected detail request"),
        },
        _ => panic!("unexpected provider request"),
    };
    let first_gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "list" => answer(0, "[]"),
        "create" => {
            let other =
                CloudComputerHost::open_receipts(&second_gh, &no_git, &f.local, &f.electron)
                    .unwrap();
            assert_eq!(other.make(OTHER, None).unwrap(), "porch-space");
            answer(0, "made-space")
        }
        "--hostname" => account_for(&req, "made-space"),
        _ => panic!("unexpected provider request"),
    };
    let host = CloudComputerHost::open_receipts(&first_gh, &no_git, &f.local, &f.electron).unwrap();
    assert_eq!(host.make(REPO, None).unwrap(), "made-space");
    let saved = read_json(&f.local).unwrap();
    assert_eq!(
        saved["owned"],
        json!({"porch-space":OTHER,"made-space":REPO})
    );
    assert_eq!(saved["accounts"], json!({"porch-space":42,"made-space":42}));
    assert_eq!(saved["pending"], false);
    assert!(saved.get("pendingRepos").is_none());
}

#[test]
fn owned_refresh_needs_only_the_account_scoped_list_while_repo_gate_is_held() {
    let f = Fixture::new(Some(EMPTY));
    old_receipt(&f, true);
    let receipt = ReceiptFile(f.local.clone());
    let held = receipt.operation(REPO).unwrap();
    let (done, finish) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let gh = |req: GhRequest<'_>| {
                assert_eq!(req.args[0], "codespace", "a verified ordinary read must not ask /user again");
                assert_eq!(req.args[1], "list");
                answer(0, r#"[{"name":"owned-space","displayName":"locust-hearth","repository":"acme/hearth","state":"Available"}]"#)
            };
            let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
            let _ = done.send(host.find(REPO));
        });
        let read = finish.recv_timeout(std::time::Duration::from_secs(30));
        drop(held);
        assert_eq!(read.unwrap().unwrap().unwrap().name, NAMED);
    });
}

#[test]
fn refresh_during_create_ignores_an_early_listed_name_until_its_receipt_lands() {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Mutex, mpsc};
    let f = Fixture::new(Some(EMPTY));
    let started = AtomicBool::new(false);
    let (entered, observe) = mpsc::sync_channel(1);
    let (release, wait) = mpsc::sync_channel(1);
    let wait = Mutex::new(wait);
    let makes = AtomicUsize::new(0);
    let gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "--hostname" => answer(1, ""),
        "list" if started.load(Ordering::Acquire) => answer(
            0,
            r#"[{"name":"owned-space","displayName":"locust-hearth","repository":"acme/hearth","state":"Available"}]"#,
        ),
        "list" => answer(0, "[]"),
        "create" => {
            makes.fetch_add(1, Ordering::Relaxed);
            started.store(true, Ordering::Release);
            let _ = entered.try_send(());
            let _ = wait
                .lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(30));
            answer(0, "owned-space\n")
        }
        other => panic!("unexpected fake request {other}"),
    };
    // Initialize the file before either worker opens it.
    let host = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    std::thread::scope(|scope| {
        let create = scope.spawn(|| host.make(REPO, None));
        observe
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap();
        let (done, finish) = mpsc::channel();
        let done_scope = done.clone();
        let f = &f;
        scope.spawn(move || {
            let reader =
                CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
            let _ = done_scope.send(reader.find(REPO));
        });
        let refreshing = finish.recv_timeout(std::time::Duration::from_secs(30));
        release.send(()).unwrap();
        assert_eq!(create.join().unwrap().unwrap(), NAMED);
        assert!(refreshing.unwrap().unwrap().is_none());
        assert_eq!(makes.load(Ordering::Relaxed), 1);
    });
}

#[test]
fn repository_mutation_refuses_an_external_owner_without_stranding_the_local_gate() {
    let f = Fixture::new(Some(EMPTY));
    let file = ReceiptFile(f.local.clone());
    let external = lock_file(&file.operation_path(REPO).unwrap()).unwrap();
    // Another process has only the OS lock, never this process's local gate.
    assert!(file.operation(REPO).is_err());
    drop(external);
    assert!(file.operation(REPO).is_ok());
}

#[test]
fn two_owned_workers_wait_then_recheck_the_paid_claim_without_creating_twice() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    use std::sync::{Mutex, mpsc};
    use std::time::{Duration, Instant};

    let f = Fixture::new(Some(EMPTY));
    let (entered, observe) = mpsc::sync_channel(1);
    let (release, wait) = mpsc::sync_channel(1);
    let wait = Mutex::new(wait);
    let makes = AtomicUsize::new(0);
    let gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "--hostname" => answer(1, ""),
        "list" => answer(0, "[]"),
        "create" => {
            makes.fetch_add(1, Ordering::Relaxed);
            let _ = entered.try_send(());
            let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(30));
            answer(-1, "")
        }
        other => panic!("unexpected fake request {other}"),
    };
    let open = || CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    let key = ReceiptFile(f.local.clone()).operation_path(REPO).unwrap();
    std::thread::scope(|scope| {
        let release = release;
        let owner = open();
        let first = scope.spawn(move || owner.make(REPO, None));
        observe.recv_timeout(Duration::from_secs(30)).unwrap();
        let other = open();
        let (done, completion) = mpsc::channel();
        scope.spawn(move || {
            let _ = done.send(other.make("Acme/HEARTH", None));
        });
        let ceiling = Instant::now() + Duration::from_secs(30);
        while !LOCAL_WAITERS.lock().unwrap().contains(&key) {
            assert!(
                matches!(completion.try_recv(), Err(mpsc::TryRecvError::Empty)),
                "another own request refused rather than waited"
            );
            assert!(Instant::now() < ceiling);
            std::thread::yield_now();
        }
        assert_eq!(makes.load(Ordering::Relaxed), 1);
        release.send(()).unwrap();
        assert!(first.join().unwrap().is_err());
        let settled = completion.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(reason(settled.unwrap_err()), PENDING);
        assert_eq!(makes.load(Ordering::Relaxed), 1);
    });
}

#[test]
fn a_list_started_before_create_does_not_treat_the_new_receipt_as_stale() {
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;
    let f = Fixture::new(Some(EMPTY));
    let (entered, observed) = mpsc::sync_channel(1);
    let (release, wait) = mpsc::sync_channel(1);
    let wait = Mutex::new(wait);
    let lists = AtomicUsize::new(0);
    let proofs = AtomicUsize::new(0);
    let gh = |req: GhRequest<'_>| match req.args[1].as_str() {
        "list" => {
            if lists.fetch_add(1, Ordering::Relaxed) == 0 {
                entered.send(()).unwrap();
                wait.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(30))
                    .unwrap();
            }
            answer(0, "[]")
        }
        "--hostname" => {
            proofs.fetch_add(1, Ordering::Relaxed);
            answer(1, "")
        }
        "create" => answer(0, NAMED),
        other => panic!("unexpected fake request: {other}"),
    };
    let open = || CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    std::thread::scope(|scope| {
        let release = release;
        let refresh = open();
        let read = scope.spawn(move || refresh.find(REPO));
        observed.recv_timeout(Duration::from_secs(30)).unwrap();
        let created = open().make(REPO, None);
        release.send(()).unwrap();
        assert_eq!(created.unwrap(), NAMED);
        assert!(read.join().unwrap().unwrap().is_none());
    });
    assert_eq!(
        proofs.load(Ordering::Relaxed),
        1,
        "only the create checked account identity"
    );
    assert_eq!(open().creation_receipts()[NAMED], REPO);
}

#[test]
fn an_older_list_miss_cannot_probe_or_clear_a_replacement_receipt() {
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;
    const REPLACEMENT: &str = "replacement-space";
    let f = Fixture::new(Some(EMPTY));
    old_receipt(&f, true);
    let (entered, observed) = mpsc::sync_channel(1);
    let (release, wait) = mpsc::sync_channel(1);
    let wait = Mutex::new(wait);
    let gh = |req: GhRequest<'_>| {
        assert_eq!(
            &req.args[..2],
            ["codespace", "list"],
            "do not probe a name absent from the original snapshot"
        );
        entered.send(()).unwrap();
        wait.lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        answer(0, "[]")
    };
    let open = || CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron).unwrap();
    std::thread::scope(|scope| {
        let release = release;
        let refresh = open();
        let read = scope.spawn(move || refresh.find(REPO));
        observed.recv_timeout(Duration::from_secs(30)).unwrap();
        {
            let file = ReceiptFile(f.local.clone());
            let _operation = file.operation(REPO).unwrap();
            let mut update = file.update_wait().unwrap();
            update.owned.remove(NAMED);
            update.accounts.remove(NAMED);
            update.owned.insert(REPLACEMENT.into(), REPO.into());
            update.accounts.insert(REPLACEMENT.into(), 42);
            update.save().unwrap();
        }
        release.send(()).unwrap();
        assert_eq!(
            reason(read.join().unwrap().unwrap_err()),
            super::super::reconcile::UNCLEAR
        );
    });
    assert_eq!(
        open().creation_receipts(),
        BTreeMap::from([(REPLACEMENT.into(), REPO.into())])
    );
}

// Electron cloud-turns.ts:429 records the repository and computer together for each task.
#[test]
fn opening_receipts_refuses_one_computer_recorded_against_two_repositories() {
    let contents = r#"{"turns":{},"tasks":{
        "t_abc123":{"taskId":"t_abc123","codespace":"owned-space","repo":"acme/hearth"},
        "t_def456":{"taskId":"t_def456","codespace":"owned-space","repo":"other/hearth"}
    }}"#;
    let f = Fixture::new(Some(contents));
    let gh = |_: GhRequest<'_>| panic!("opening receipts must not call GitHub");
    let result = CloudComputerHost::open_receipts(&gh, &no_git, &f.local, &f.electron);
    let Err(error) = result else { panic!("conflicting repository ownership was accepted") };
    assert_eq!(error, UNREADABLE);
    assert!(!f.local.exists(), "the conflicting ownership was not published");
    assert_eq!(fs::read_to_string(&f.electron).unwrap(), contents);
}
