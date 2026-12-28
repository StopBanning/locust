// Local stand-ins only: the ScoutAway owner sees exactly the reads and
// receipts a Github adapter supplies. No process, credential or transport.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

const REPO: &str = "fixture/example";
const ROOM: &str = "made-up-room";
const SCRIPT: &str = "// fixture program\n";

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
        if line.contains("/contents/") { return Err("not on default".into()); }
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
        if line.contains("/pulls") && args.contains(&"GET") {
            st.reads += 1;
            return Ok(st.existing_pr.clone().unwrap_or_else(|| json!([])).to_string());
        }
        Ok(String::new())
    }
}
fn owner(dir: &Temp, gh: Arc<Mutex<GhState>>) -> ScoutAway {
    ScoutAway::new(ScoutAwayDeps {
        file: dir.0.join(SCOUT_AWAY_FILE),
        folder: Arc::new(|| Some("/fixture".into())),
        gh: Arc::new(Gh(gh)),
        relay: Arc::new(|| Some(Arc::new(Relay))),
        script: Arc::new(|| SCRIPT.into()),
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
