// Local stand-ins only: the ScoutAway owner sees exactly the reads and
// receipts a Github adapter supplies. No process, credential or transport.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

const REPO: &str = "fixture/example";
const ROOM: &str = "made-up-room";
const SCRIPT: &str = "// fixture program\n";
const DEFAULT_COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("scout-away-owner255-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

struct Relay;
impl ScoutAwayRelay for Relay {
    fn room(&self) -> Option<(String, String)> { Some(("https://relay.test".into(), ROOM.into())) }
    fn connected(&self) -> bool { true }
    fn away_open(&self, _: &str) -> bool { true }
    fn away_close(&self) -> bool { true }
    fn keep_away_alerts(&self) -> bool { true }
    fn post(&self, _: &str, _: &str) -> bool { true }
}

#[derive(Default)]
struct GhState {
    fail_ref_update: bool,
    fail_pr_creation: bool,
    existing_pr: Option<Value>,
    on_default: Option<(String, String)>,
    split_default: bool,
    bad_default_ref: Option<&'static str>,
    workflow_state: Option<String>,
    workflow_path: Option<String>,
    carried_script: Option<String>,
    enables: usize,
    fail_delete: bool,
    fail_disable: bool,
    fail_close_pr: bool,
    secret_list: Option<Value>,
    workflow_list: Option<Value>,
    pr_receipt: Option<Value>,
    deletes: usize,
    disables: usize,
    closes_pr: usize,
    reads: usize,
    creates: usize,
    branch_updates: usize,
    branch_creates: usize,
}
struct Gh(Arc<Mutex<GhState>>);
impl ScoutAwayGh for Gh {
    fn run(&self, args: &[&str], _: &str, _: Option<&str>) -> Result<String, String> {
        let line = args.join(" ");
        let mut st = self.0.lock().unwrap();
        if args.first() == Some(&"repo") {
            return Ok(json!({"nameWithOwner":REPO,"visibility":"PUBLIC","defaultBranchRef":{"name":"main"},"viewerPermission":"ADMIN"}).to_string());
        }
        if line == "api user --jq .login" { return Ok("fixture".into()); }
        if line == format!("api repos/{REPO}/git/ref/heads/main") {
            let (name, kind, sha) = match st.bad_default_ref {
                Some("name") => ("refs/heads/another", "commit", DEFAULT_COMMIT),
                Some("type") => ("refs/heads/main", "blob", DEFAULT_COMMIT),
                Some("sha") => ("refs/heads/main", "commit", "main"),
                _ => ("refs/heads/main", "commit", DEFAULT_COMMIT),
            };
            return Ok(json!({"ref":name,"object":{"type":kind,"sha":sha}}).to_string());
        }
        if line.contains("/contents/") {
            let Some((workflow, script)) = &st.on_default else { return Err("not on default".into()); };
            // A moving branch can answer the proposed file on each request
            // even though no single commit has them both.
            if st.split_default {
                if line.contains("?ref=main") {
                    return Ok(if line.contains(AWAY_WORKFLOW_PATH) { away_workflow(1) } else { SCRIPT.into() });
                }
                if !line.contains(&format!("?ref={DEFAULT_COMMIT}")) { return Err("unknown commit".into()); }
            }
            if line.contains(AWAY_WORKFLOW_PATH) {
                return Ok(if args.contains(&"--jq") {"existing-sha".into()} else {workflow.clone()});
            }
            return Ok(script.clone());
        }
        if line.contains("/actions/workflows/locust-scout.yml") {
            let state = st.workflow_state.as_deref().ok_or("workflow state unknown")?;
            return Ok(json!({"path":st.workflow_path.as_deref().unwrap_or(AWAY_WORKFLOW_PATH),"state":state}).to_string());
        }
        if line.starts_with("workflow enable") { st.enables += 1; return Err("no confirmed enable".into()); }
        if line.contains("/git/ref/heads/main") { return Ok("base1".into()); }
        if line.contains("/git/commits/base1") { return Ok(json!({"tree":{"sha":"tree0"}}).to_string()); }
        if line.contains("/git/trees") { return Ok(json!({"sha":"tree1"}).to_string()); }
        if line.contains("/git/commits") { return Ok(json!({"sha":"commit1"}).to_string()); }
        if line.contains("/git/refs") && args.contains(&"PATCH") {
            st.branch_updates += 1;
            return if st.fail_ref_update { Err("branch update not confirmed".into()) } else { Ok("{}".into()) };
        }
        if line.contains("/git/refs") && args.contains(&"POST") {
            st.branch_creates += 1;
            return if st.fail_ref_update { Err("branch already exists".into()) } else { Ok("{}".into()) };
        }
        if line.contains("/pulls") && args.contains(&"POST") {
            st.creates += 1;
            if st.fail_pr_creation { return Err("PR creation reply lost".into()); }
            return Ok(json!({"url":format!("https://github.com/{REPO}/pull/12"),"number":12}).to_string());
        }
        if line.starts_with("secret delete") {
            st.deletes += 1;
            return if st.fail_delete { Err("delete could not be confirmed".into()) } else { Ok("".into()) };
        }
        if line.starts_with("workflow disable") {
            st.disables += 1;
            return if st.fail_disable { Err("disable could not be confirmed".into()) } else { Ok("".into()) };
        }
        if line.starts_with("pr close") {
            st.closes_pr += 1;
            return if st.fail_close_pr { Err("close could not be confirmed".into()) } else { Ok("".into()) };
        }
        if line.contains("/actions/secrets") {
            return st.secret_list.as_ref().map(Value::to_string).ok_or_else(|| "secret list unknown".into());
        }
        if line.contains("/actions/workflows") {
            return st.workflow_list.as_ref().map(Value::to_string).ok_or_else(|| "workflow list unknown".into());
        }
        if line.ends_with("/pulls/12") {
            return st.pr_receipt.as_ref().map(Value::to_string).ok_or_else(|| "pull request unknown".into());
        }
        if line.contains("/pulls") && args.contains(&"GET") {
            st.reads += 1;
            return Ok(st.existing_pr.clone().unwrap_or_else(|| json!([])).to_string());
        }
        Ok(String::new())
    }
}
fn owner(dir: &Temp, gh: Arc<Mutex<GhState>>) -> ScoutAway {
    let script = gh.clone();
    ScoutAway::new(ScoutAwayDeps {
        file: dir.0.join(SCOUT_AWAY_FILE),
        folder: Arc::new(|| Some("/fixture".into())),
        gh: Arc::new(Gh(gh)),
        relay: Arc::new(|| Some(Arc::new(Relay) as Arc<dyn ScoutAwayRelay>)),
        script: Arc::new(move || script.lock().unwrap().carried_script.clone().unwrap_or_else(|| SCRIPT.into())),
        tz: Arc::new(|| "UTC".into()),
        now: Arc::new(|| DateTime::<Utc>::UNIX_EPOCH),
    })
}

fn pr() -> Value {
    json!({"number":13,"html_url":format!("https://github.com/{REPO}/pull/13"),"state":"open",
        "head":{"ref":AWAY_BRANCH,"sha":"commit1","repo":{"full_name":REPO}},
        "base":{"ref":"main","repo":{"full_name":REPO}}})
}

#[test]
fn f1906_a_lost_pr_reply_reads_the_exact_existing_pr_once_without_another_create() {
    let dir = Temp::new();
    let gh = Arc::new(Mutex::new(GhState { fail_pr_creation: true, existing_pr: Some(json!([pr()])), ..Default::default() }));
    let away = owner(&dir, gh.clone());
    assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Waiting { pr, .. }
        if pr == format!("https://github.com/{REPO}/pull/13")));
    let disk: Value = serde_json::from_slice(&fs::read(dir.0.join(SCOUT_AWAY_FILE)).unwrap()).unwrap();
    assert_eq!(disk["pr"]["number"], 13);
    let st = gh.lock().unwrap();
    assert_eq!((st.creates, st.reads), (1, 1));
}

#[test]
fn f1906_a_failed_branch_write_never_creates_or_adopts_a_pr() {
    let dir = Temp::new();
    let gh = Arc::new(Mutex::new(GhState { fail_ref_update: true, existing_pr: Some(json!([pr()])), ..Default::default() }));
    let away = owner(&dir, gh.clone());
    assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Off { .. }));
    let st = gh.lock().unwrap();
    assert_eq!((st.branch_creates, st.branch_updates), (1, 1));
    assert_eq!((st.creates, st.reads), (0, 0));
}

#[test]
fn f1906_an_unrelated_or_ambiguous_open_pr_never_authorizes_adoption() {
    let mut variants = Vec::new();
    for (field, bad) in [
        ("head.ref", json!("other-branch")), ("head.sha", json!("old-commit")),
        ("head.repo.full_name", json!("other/example")), ("base.ref", json!("other-branch")),
        ("base.repo.full_name", json!("other/example")), ("state", json!("closed")),
        ("html_url", json!("https://github.com/other/example/pull/13")),
        ("number", json!(0)),
    ] {
        let mut value = pr();
        let mut leaf = &mut value;
        for part in field.split('.') { leaf = &mut leaf[part]; }
        *leaf = bad;
        variants.push(json!([value]));
    }
    variants.push(json!([pr(), pr()]));
    for existing in variants {
        let dir = Temp::new();
        let gh = Arc::new(Mutex::new(GhState { fail_pr_creation: true, existing_pr: Some(existing), ..Default::default() }));
        let away = owner(&dir, gh.clone());
        assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Off { .. }));
        let st = gh.lock().unwrap();
        assert_eq!((st.creates, st.reads), (1, 1));
    }
}


#[test]
fn f1901_an_old_default_file_or_disabled_workflow_is_not_a_running_away_look() {
    let dir = Temp::new();
    let gh = Arc::new(Mutex::new(GhState {
        on_default: Some((away_workflow(1), "// old away program".into())),
        workflow_state: Some("disabled_manually".into()),
        ..Default::default()
    }));
    let away = owner(&dir, gh.clone());
    assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Waiting { .. }));
    gh.lock().unwrap().workflow_state = Some("active".into());
    assert!(matches!(away.status(true), ScoutAwayStatus::Waiting { .. }), "the old script is not this PR's contents");
    gh.lock().unwrap().on_default = Some((away_workflow(2), SCRIPT.into()));
    assert!(matches!(away.status(true), ScoutAwayStatus::Waiting { .. }), "the workflow itself must match too");
    {
        let mut st = gh.lock().unwrap();
        st.on_default = Some((away_workflow(1), SCRIPT.into()));
        st.workflow_state = None;
    }
    assert!(matches!(away.status(true), ScoutAwayStatus::Waiting { .. }), "unreadable active state is unknown");
    {
        let mut st = gh.lock().unwrap();
        st.workflow_state = Some("active".into());
        st.workflow_path = Some(".github/workflows/other.yml".into());
    }
    assert!(matches!(away.status(true), ScoutAwayStatus::Waiting { .. }), "another workflow's active state proves nothing");
    {
        let mut st = gh.lock().unwrap();
        st.workflow_state = Some("disabled_manually".into());
        st.workflow_path = None;
    }
    assert!(matches!(away.status(true), ScoutAwayStatus::Waiting { .. }), "both files may be merged while the workflow stays disabled");
    // This is an observation of an externally completed deliberate action,
    // not a new enable request emitted by the periodic status read.
    gh.lock().unwrap().workflow_state = Some("active".into());
    assert!(matches!(away.status(true), ScoutAwayStatus::On { .. }));
    assert_eq!(gh.lock().unwrap().enables, 0);
}

#[test]
fn f1901_merge_confirmation_uses_the_saved_script_not_a_newly_installed_version() {
    let dir = Temp::new();
    let gh = Arc::new(Mutex::new(GhState::default()));
    assert!(matches!(owner(&dir, gh.clone()).set(ScoutAwaySet::On), ScoutAwayStatus::Waiting { .. }));
    {
        let mut st = gh.lock().unwrap();
        st.on_default = Some((away_workflow(1), SCRIPT.into()));
        st.workflow_state = Some("active".into());
        st.carried_script = Some("// locally newer version".into());
    }
    assert!(matches!(owner(&dir, gh).status(true), ScoutAwayStatus::On { outdated: true, .. }),
        "the saved PR really arrived; a new application version does not invalidate its merge");
}

#[test]
fn f1903_known_absent_secret_and_disabled_or_absent_workflow_finish_cleanup_without_another_write() {
    for absent in [false, true] {
        let dir = Temp::new();
        let gh = Arc::new(Mutex::new(GhState::default()));
        let away = owner(&dir, gh.clone());
        assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Waiting { .. }));
        {
            let mut st = gh.lock().unwrap();
            st.on_default = Some((away_workflow(1), SCRIPT.into()));
            st.workflow_state = Some("active".into());
        }
        assert!(matches!(away.status(true), ScoutAwayStatus::On { .. }));
        {
            let mut st = gh.lock().unwrap();
            st.fail_delete = true;
            st.fail_disable = true;
            st.secret_list = Some(json!({"total_count":0,"secrets":[]}));
            st.workflow_list = Some(if absent {
                json!({"total_count":0,"workflows":[]})
            } else {
                json!({"total_count":1,"workflows":[{"path":AWAY_WORKFLOW_PATH,"state":"disabled_manually"}]})
            });
        }
        assert!(matches!(away.set(ScoutAwaySet::Off), ScoutAwayStatus::Off { .. }));
        assert!(!dir.0.join(SCOUT_AWAY_FILE).exists());
        let st = gh.lock().unwrap();
        assert_eq!((st.deletes, st.disables), (1, 1), "read back once, no repeated mutation");
    }
}

#[test]
fn f1903_unknown_or_partial_cleanup_reads_never_prove_absence() {
    for list in [None, Some(json!({"total_count":1,"secrets":[],"workflows":[]})),
        Some(json!({"total_count":0})), Some(json!({"total_count":1,"secrets":[{"name":AWAY_SECRET}],"workflows":[{"path":AWAY_WORKFLOW_PATH,"state":"active"}]}))] {
        let dir = Temp::new();
        let gh = Arc::new(Mutex::new(GhState::default()));
        let away = owner(&dir, gh.clone());
        assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Waiting { .. }));
        {
            let mut st = gh.lock().unwrap();
            st.on_default = Some((away_workflow(1), SCRIPT.into()));
            st.workflow_state = Some("active".into());
        }
        assert!(matches!(away.status(true), ScoutAwayStatus::On { .. }));
        {
            let mut st = gh.lock().unwrap();
            st.fail_delete = true;
            st.fail_disable = true;
            st.secret_list = list.clone();
            st.workflow_list = list;
        }
        assert!(matches!(away.set(ScoutAwaySet::Off), ScoutAwayStatus::Cleaning { .. }));
        assert!(dir.0.join(SCOUT_AWAY_FILE).exists(), "unknown cleanup must remain durable");
        assert!(away.for_phone().is_none(), "the held cleanup must not expose its key");
    }
}

#[test]
fn f1903_a_known_closed_unmerged_pr_is_done_but_an_active_merged_one_is_not() {
    for merged in [false, true] {
        let dir = Temp::new();
        let gh = Arc::new(Mutex::new(GhState::default()));
        let away = owner(&dir, gh.clone());
        assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Waiting { .. }));
        let mut receipt = pr();
        receipt["number"] = json!(12);
        receipt["html_url"] = json!(format!("https://github.com/{REPO}/pull/12"));
        receipt["state"] = json!("closed");
        receipt["merged"] = json!(merged);
        {
            let mut st = gh.lock().unwrap();
            st.fail_close_pr = true;
            st.pr_receipt = Some(receipt);
            st.workflow_list = Some(json!({"total_count":1,"workflows":[{"path":AWAY_WORKFLOW_PATH,"state":"active"}]}));
        }
        let status = away.set(ScoutAwaySet::Off);
        if merged {
            assert!(matches!(status, ScoutAwayStatus::Cleaning { .. }));
            assert!(dir.0.join(SCOUT_AWAY_FILE).exists());
        } else {
            assert!(matches!(status, ScoutAwayStatus::Off { .. }));
            assert!(!dir.0.join(SCOUT_AWAY_FILE).exists());
        }
        let st = gh.lock().unwrap();
        assert_eq!(st.closes_pr, 1);
        assert_eq!(st.disables, 0, "do not add a new mutation from an uncertain PR closure");
    }
}

#[test]
fn f1901_two_files_from_different_default_commits_do_not_confirm_setup() {
    let dir = Temp::new();
    let gh = Arc::new(Mutex::new(GhState::default()));
    let away = owner(&dir, gh.clone());
    assert!(matches!(away.set(ScoutAwaySet::On), ScoutAwayStatus::Waiting { .. }));
    {
        let mut st = gh.lock().unwrap();
        st.workflow_state = Some("active".into());
        st.on_default = Some((away_workflow(1), "// other script".into()));
        st.split_default = true;
    }
    assert!(matches!(away.status(true), ScoutAwayStatus::Waiting { .. }),
        "the old workflow and a newer script from different commits are not one receipt");
    {
        let mut st = gh.lock().unwrap();
        st.split_default = false;
        st.on_default = Some((away_workflow(1), SCRIPT.into()));
    }
    for bad in ["name", "type", "sha"] {
        gh.lock().unwrap().bad_default_ref = Some(bad);
        assert!(matches!(away.status(true), ScoutAwayStatus::Waiting { .. }), "{bad}");
    }
    gh.lock().unwrap().bad_default_ref = None;
    assert!(matches!(away.status(true), ScoutAwayStatus::On { .. }));
    assert_eq!(gh.lock().unwrap().enables, 0);
}
