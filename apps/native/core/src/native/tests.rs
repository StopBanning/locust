//! Synthetic data and the fake app-server only: no Codex, no credentials, no network, no window.
use super::*;
use crate::ledger::Item;
use std::{
    fs,
    time::{Duration, Instant},
};

static TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "locust-m2-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(p.join("electron/mission-ledger")).unwrap();
        fs::create_dir_all(p.join("work")).unwrap();
        Self(p)
    }
    fn electron(&self) -> PathBuf {
        self.0.join("electron")
    }
    fn store(&self) -> Store {
        Store::new(self.0.join("native"), self.electron()).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fake(scenario: &str) -> Option<(PathBuf, Vec<String>)> {
    Some((
        PathBuf::from("python3"),
        vec![
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../scripts/fixtures/m1-app-server.py"
            )
            .into(),
            scenario.into(),
        ],
    ))
}

fn codex(t: &Temp) -> Teammate {
    Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: Some("synthetic-model".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(t.0.join("work").to_string_lossy().into()),
    }
}

fn job(t: &Temp, conversation: Option<&str>, prompt: &str) -> Send {
    Send {
        teammate: codex(t),
        conversation: conversation.map(str::to_owned),
        prompt: prompt.into(),
        model: Some("synthetic-model".into()),
        effort: None,
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn finished(id: &str) {
    wait("the turn to release its slot", || !owns(id));
}
fn records(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
/// The run's own event types, in order. Locust's reading of the folder after the run (observed edits, written after the
/// terminal event as codex-mission.ts does) is the host's, not the run's, so it is left out.
fn kinds(path: &Path) -> Vec<String> {
    records(path)
        .iter()
        .filter(|r| r["event"]["payload"]["toolKind"] != "observed_edit")
        // The host's note on where the start's seconds went follows every run's own events (start_timing).
        .filter(|r| r["event"]["payload"]["code"] != "host.start-timing")
        .filter_map(|r| r["event"]["type"].as_str().map(str::to_owned))
        .collect()
}
fn ledgers(t: &Temp) -> Vec<PathBuf> {
    // Mission ledgers only, as ledger.rs and Electron's mission store list them (*.jsonl): a turn reading its folder
    // keeps a `.reading-folder` marker beside its ledger (start_timing.rs).
    let mut v: Vec<PathBuf> = fs::read_dir(t.store().ledger_dir().unwrap())
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect())
        .unwrap_or_default();
    v.sort();
    v
}
fn path_of(t: &Temp, id: &str) -> PathBuf {
    t.store().write_path(id).unwrap()
}
/// Names, sizes, modification times and bytes of everything under a folder.
fn fingerprint(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime, Vec<u8>)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u64, std::time::SystemTime, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let m = e.metadata().unwrap();
            if m.is_dir() {
                walk(&e.path(), out);
            } else {
                out.push((
                    e.path(),
                    m.len(),
                    m.modified().unwrap(),
                    fs::read(e.path()).unwrap(),
                ));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out
}

// ---- the roster -------------------------------------------------------------------------------------------------
fn teammate_json(id: &str, name: &str, role: &str, route: Value) -> Value {
    let mut t = json!({"teammateId":id,"name":name,"hue":"blue","role":role,"createdAt":"2026-11-01T00:00:00.000Z","avatar":{}});
    if !route.is_null() {
        t["route"] = route;
    }
    t
}
fn roster_file(teammates: Vec<Value>) -> String {
    json!({"schemaVersion":1,"teammates":teammates,"missionOwners":{},"missionTitles":{},"missionPins":[],"missionSettled":{},"settings":{}}).to_string()
}

#[test]
fn roster_reads_electrons_shape_and_marks_what_native_cannot_run() {
    let text = roster_file(vec![
        teammate_json(
            "tm_1",
            "Codec",
            "Code & Migrations",
            json!({"runtime":"codex","model":"gpt-6.1-sol","mode":"accept-edits"}),
        ),
        teammate_json(
            "tm_2",
            "Argon",
            "Code & Migrations",
            json!({"runtime":"antigravity","model":"Gemini 3.8 Flash","mode":"auto"}),
        ),
        teammate_json(
            "tm_3",
            "Wren",
            "Custom",
            json!({"runtime":"codex","model":"account-default","mode":"ask","account":"account_0123456789abcdef0123456789abcdef"}),
        ),
        teammate_json("tm_4", "Nova", "Custom", Value::Null),
        teammate_json(
            "tm_5",
            "Gemini",
            "Custom",
            json!({"runtime":"gemini","model":"account-default","mode":"ask"}),
        ),
    ]);
    let team = parse_roster(&text).unwrap();
    assert_eq!(team.len(), 5);
    assert_eq!(
        (
            team[0].runtime.as_deref(),
            team[0].model.as_deref(),
            team[0].runs_in.as_str()
        ),
        (Some("codex"), Some("gpt-6.1-sol"), "accept-edits")
    );
    assert!(supported(&team[0]));
    assert_eq!(
        (team[1].runtime.as_deref(), team[1].runs_in.as_str()),
        (Some("antigravity"), "auto")
    );
    assert!(supported(&team[1]), "Antigravity is native in M4C");
    assert!(
        supported(&team[2]),
        "a Codex named account now runs natively with its own login home"
    );
    assert_eq!(
        team[2].account.as_deref(),
        Some("account_0123456789abcdef0123456789abcdef")
    );
    assert!(
        !supported(&team[3]),
        "no route yet: nothing to run natively"
    );
    assert_eq!((team[3].role.as_str(), team[3].runs_in.as_str()), ("Custom", ""));
    let on_one = Teammate { runtime: Some("claude".into()), ..team[3].clone() };
    assert!(supported(&on_one), "and runs on whichever agent its turn names");
    assert_eq!(team[4].runs_in, IN_LOCUST);
    assert!(!supported(&team[4]), "Gemini still runs in Locust for now");
}

#[test]
fn roster_treats_the_file_as_untrusted_like_teammate_store() {
    let mut bad_role = teammate_json("tm_x", "Bad", "Wizard", Value::Null);
    bad_role["role"] = json!("Wizard");
    let mut long = teammate_json("tm_long", &"n".repeat(41), "Custom", Value::Null);
    long["name"] = json!("n".repeat(41));
    let text = roster_file(vec![
        teammate_json("tm_ok", " Padded ", "Docs & QA", Value::Null),
        bad_role,
        long,
        teammate_json("../escape", "Traversal", "Custom", Value::Null),
        teammate_json("tm_ok", "Duplicate", "Custom", Value::Null),
        teammate_json(
            "tm_route",
            "Route",
            "Custom",
            json!({"runtime":"codex","model":"","mode":"ask"}),
        ),
        json!({"teammateId":"tm_nodate","name":"NoDate","hue":"blue","role":"Custom"}),
        json!("not an object"),
    ]);
    let team = parse_roster(&text).unwrap();
    let names: Vec<_> = team.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        ["Padded", "Route"],
        "bad records are dropped, the rest stays usable"
    );
    assert!(
        team[1].runtime.is_none(),
        "a malformed route reads as no route"
    );
    // The file itself: not JSON, or another schema, is unreadable, never "empty".
    assert!(parse_roster("{").is_err());
    assert!(parse_roster(&json!({"schemaVersion":2,"teammates":[]}).to_string()).is_err());
    assert!(parse_roster("[]").is_err());
}

#[test]
fn roster_is_read_only_and_a_missing_file_is_an_empty_team() {
    let t = Temp::new();
    assert_eq!(roster(&t.electron()).unwrap().len(), 0);
    let text = roster_file(vec![teammate_json(
        "tm_1",
        "Codec",
        "Custom",
        json!({"runtime":"codex","model":"m","mode":"ask"}),
    )]);
    let file = t.electron().join("teammates.json");
    fs::write(&file, &text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A read-only file proves nothing was opened for writing: any write attempt would fail loudly.
        fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).unwrap();
    }
    let before = fingerprint(&t.electron());
    assert_eq!(roster(&t.electron()).unwrap().len(), 1);
    assert_eq!(fingerprint(&t.electron()), before);
    // A file past the size cliff is unreadable, never empty (so no caller could mistake it for a roster).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    }
    fs::write(&file, vec![b' '; 1_000_100]).unwrap();
    assert!(roster(&t.electron()).is_err());
}

// ---- the engine choice -----------------------------------------------------------------------------------------
fn team() -> Vec<Teammate> {
    vec![Teammate {
        id: "a".into(),
        name: "A".into(),
        role: String::new(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }]
}
#[test]
fn native_is_the_engine_unless_locust_native_engine_is_zero() {
    use std::ffi::OsStr;
    // Unset (a double-clicked app), "1", empty, or anything else: native.
    for value in [None, Some("1"), Some(""), Some("yes"), Some("00")] {
        assert!(native_by_default(value.map(OsStr::new)), "{value:?}");
    }
    // Only exactly "0" hands the window to Electron's engine.
    assert!(!native_by_default(Some(OsStr::new("0"))));
}

#[test]
fn engine_choice_forced_door_down_door_up_and_door_refusal() {
    let dies = || -> Result<Vec<Teammate>, String> { panic!("must not be asked") };
    // The default (forced): native, and the door is never asked.
    assert_eq!(choose(true, dies, || Ok(team())).unwrap().0, Kind::Native);
    // LOCUST_NATIVE_ENGINE=0, the door answers: door, and native is never asked.
    assert_eq!(choose(false, || Ok(team()), dies).unwrap().0, Kind::Door);
    // Unreachable: native, for each of the three "cannot reach it" wordings.
    for words in [
        engine::DOWN,
        engine::NOT_ON,
        "Locust's data folder could not be found on this computer.",
    ] {
        assert_eq!(
            choose(false, || Err(words.to_string()), || Ok(team()))
                .unwrap()
                .0,
            Kind::Native,
            "{words}"
        );
    }
    // Reachable but refused (wrong token, an error status): that is not "unreachable", so no silent switch.
    for words in [
        "Locust refused the request (500).",
        "Locust refused the request: its connection has changed. Try again; if it keeps happening, restart Locust.",
    ] {
        assert_eq!(
            choose(false, || Err(words.to_string()), dies).unwrap_err(),
            words
        );
    }
    // Door down and nothing for native to read either: the door's words are what the person sees.
    assert_eq!(
        choose(
            false,
            || Err(engine::DOWN.into()),
            || Err("native words".into())
        )
        .unwrap_err(),
        engine::DOWN
    );
    assert_eq!(Kind::Native.label(), "Engine: native");
    assert_eq!(Kind::Door.label(), "Engine: Locust door");
}

// ---- continue a conversation ----------------------------------------------------------------------------------
fn assert_thinking_kept(path: &Path) {
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .contains("THE_THOUGHT_ITSELF")
    );
}

#[test]
fn start_then_continue_resumes_the_stored_thread_and_chains_the_ledger() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    assert!(first.conversation_id.starts_with("mission_native_"));
    assert!(owns(&first.conversation_id), "this window started it");
    finished(&first.conversation_id);
    let one = path_of(&t, &first.conversation_id);
    assert_eq!(
        kinds(&one).last().map(String::as_str),
        Some("run.completed")
    );
    assert_thinking_kept(&one);

    // Continue: thread/resume with the stored runtimeThreadId (the fake fails the turn on thread/start or a wrong id).
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("resume"));
    let second = send(job(&t, Some(&first.conversation_id), "Synthetic follow-up")).unwrap();
    assert_eq!(
        second.conversation_id, first.conversation_id,
        "the conversation keeps its id, as through the door"
    );
    finished(&second.conversation_id);
    let files = ledgers(&t);
    assert_eq!(files.len(), 2);
    let child = files.iter().find(|p| **p != one).unwrap();
    let recs = records(child);
    assert_eq!(
        kinds(child).last().map(String::as_str),
        Some("run.completed"),
        "{:?}",
        kinds(child)
    );
    assert_thinking_kept(child);
    let link = &recs[0]["metadata"]["continuesFrom"];
    assert_eq!(link["missionId"], first.conversation_id.as_str());
    assert_eq!(
        (link["checkpointEpoch"].clone(), link["reason"].clone()),
        (json!(1), json!("follow-up"))
    );
    assert_eq!(link["runtimeThreadId"], "thread_fake");

    // The reader the window uses follows the chain and shows both prompts and both answers.
    let mut s = session(
        t.electron().join("mission-ledger"),
        first.conversation_id.clone(),
    );
    let snap = s.poll().unwrap();
    assert_eq!(snap.tip, recs[0]["metadata"]["missionId"].as_str().unwrap());
    let users: Vec<_> = snap
        .items
        .iter()
        .filter_map(|i| {
            if let Item::User(u) = i {
                Some(u.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(users, ["Synthetic prompt", "Synthetic follow-up"]);
    assert_eq!(
        snap.items
            .iter()
            .filter(|i| matches!(i, Item::Assistant { text, .. } if text == "Hello world"))
            .count(),
        2
    );
    assert!(!snap.running && !snap.failed);

    if let Ok(reader) = std::env::var("LOCUST_TEST_TS_READER") {
        let child_id = recs[0]["metadata"]["missionId"].as_str().unwrap();
        for id in [first.conversation_id.as_str(), child_id] {
            let status = Command::new("node")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../scripts/check-m1-ledger.mjs"
                ))
                .arg(reader.clone())
                .arg(t.store().ledger_dir().unwrap())
                .arg(id)
                .status()
                .unwrap();
            assert!(status.success(), "TypeScript reader rejected {id}");
        }
    }
}

fn synthetic_electron_codex_ledger(t: &Temp, id: &str, thread: &str) {
    let lines = [
        json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"occurredAt":"2026-11-01T00:00:00.000Z","metadata":{"missionId":id,"prompt":"Earlier question","runtime":"codex","model":"synthetic-model","createdAt":"2026-11-01T00:00:00.000Z"}}),
        json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":2,"occurredAt":"2026-11-01T00:00:01.000Z","event":{"id":"e1","sequence":1,"occurredAt":"2026-11-01T00:00:01.000Z","type":"run.started","payload":{"runtimeThreadId":thread}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":3,"occurredAt":"2026-11-01T00:00:02.000Z","event":{"id":"e2","sequence":2,"occurredAt":"2026-11-01T00:00:02.000Z","type":"run.completed","payload":{"runtimeThreadId":thread}}}),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let path = t
        .electron()
        .join("mission-ledger")
        .join(format!("{id}.jsonl"));
    fs::write(&path, text).unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
}

#[test]
fn continuing_an_electron_conversation_writes_only_native_and_leaves_electron_untouched() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "root_cont", "thread_fake");
    fs::write(t.electron().join("teammates.json"), roster_file(vec![])).unwrap();
    let before = fingerprint(&t.electron());
    let _g = hooks::install(t.store(), fake("resume"));
    let started = send(job(&t, Some("root_cont"), "Synthetic follow-up")).unwrap();
    assert_eq!(started.conversation_id, "root_cont");
    finished("root_cont");
    assert_eq!(
        fingerprint(&t.electron()),
        before,
        "Electron's data folder is byte-for-byte as it was"
    );
    let files = ledgers(&t);
    assert_eq!(files.len(), 1);
    let recs = records(&files[0]);
    assert_eq!(
        recs[0]["metadata"]["continuesFrom"]["missionId"],
        "root_cont"
    );
    assert_eq!(
        kinds(&files[0]).last().map(String::as_str),
        Some("run.completed")
    );
    // The window's reader sees Electron's turn then native's, as one conversation.
    let snap = session(t.electron().join("mission-ledger"), "root_cont".into())
        .poll()
        .unwrap();
    assert_eq!(
        snap.items
            .iter()
            .filter(|i| matches!(i, Item::User(_)))
            .count(),
        2
    );
}

#[test]
fn a_continuation_follows_the_newest_turn_not_the_anchor() {
    // Two turns already exist (root_newest, then a native child); a third continues the CHILD's thread, not the root's.
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "root_newest", "thread_old");
    let _g = hooks::install(t.store(), fake("resume"));
    let w = LedgerWriter::create_continuing(
        &t.store(),
        "child_n",
        "Second",
        "synthetic-model",
        "x",
        Some(&Continuation {
            mission_id: "root_newest".into(),
            thread: Some("thread_old".into()),
        }),
    )
    .unwrap();
    drop(w);
    let mut w = LedgerWriter::create_continuing(
        &t.store(),
        "child_m",
        "Third",
        "synthetic-model",
        "x",
        Some(&Continuation {
            mission_id: "child_n".into(),
            thread: Some("thread_fake".into()),
        }),
    )
    .unwrap();
    w.append(
        "run.started",
        json!({"runtimeThreadId":"thread_fake"}),
        Some("thread_fake"),
    )
    .unwrap();
    w.append(
        "run.completed",
        json!({"runtimeThreadId":"thread_fake"}),
        Some("thread_fake"),
    )
    .unwrap();
    drop(w);
    // Deliberately tie mtimes and reverse lexical chronology: graph links, not file order, choose the tip.
    let tied = std::time::SystemTime::now();
    for id in ["child_n", "child_m"] {
        fs::File::options()
            .write(true)
            .open(path_of(&t, id))
            .unwrap()
            .set_modified(tied)
            .unwrap();
    }
    assert_eq!(real_tip("root_newest").unwrap(), "child_m");
    let prior = prior_of("child_m").unwrap();
    assert_eq!(prior.thread.as_deref(), Some("thread_fake"));
    assert!(!prior.running);
    send(job(&t, Some("root_newest"), "Synthetic follow-up")).unwrap();
    finished("root_newest");
    let newest = ledgers(&t)
        .into_iter()
        .find(|p| {
            let r = records(p);
            r[0]["metadata"]["continuesFrom"]["missionId"] == "child_m"
        })
        .expect("a child of the newest turn");
    assert_eq!(
        kinds(&newest).last().map(String::as_str),
        Some("run.completed")
    );
}

#[test]
fn resume_point_ports_runtimethreadidof_and_resumablethreadof() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let write = |id: &str, events: Vec<(&str, Value)>, link: Option<Value>| {
        let mut w = LedgerWriter::create_continuing(&t.store(), id, "p", "m", "x", None).unwrap();
        for (kind, payload) in events {
            w.append(kind, payload, None).unwrap();
        }
        let _ = link;
    };
    write(
        "held",
        vec![
            ("run.started", json!({"runtimeThreadId":"t1"})),
            ("run.completed", json!({"runtimeThreadId":"t2"})),
        ],
        None,
    );
    assert_eq!(
        prior_of("held").unwrap().thread.as_deref(),
        Some("t2"),
        "the LAST thread id wins"
    );
    write(
        "ended",
        vec![
            ("run.started", json!({"runtimeThreadId":"t1"})),
            ("run.failed", json!({"sessionEnded":true,"message":"gone"})),
        ],
        None,
    );
    assert_eq!(
        prior_of("ended").unwrap().thread,
        None,
        "a failure that ended the session leaves nothing to resume"
    );
    write(
        "moved",
        vec![
            ("run.started", json!({"runtimeThreadId":"t1"})),
            (
                "adapter.diagnostic",
                json!({"code":"host.folder_moved","level":"warning","message":"m"}),
            ),
        ],
        None,
    );
    assert_eq!(prior_of("moved").unwrap().thread, None);
    write("never", vec![], None);
    assert_eq!(prior_of("never").unwrap().thread, None);
    assert!(
        prior_of("never").unwrap().running,
        "a fresh file with no terminal record is a running turn"
    );
    let mut w = LedgerWriter::create_continuing(
        &t.store(),
        "carried",
        "p",
        "m",
        "x",
        Some(&Continuation {
            mission_id: "held".into(),
            thread: Some("t9".into()),
        }),
    )
    .unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    assert_eq!(
        prior_of("carried").unwrap().thread.as_deref(),
        Some("t9"),
        "falls back to the thread its continuesFrom carried"
    );
    assert!(prior_of("missing").is_err());
    assert!(prior_of("../x").is_err());
}

#[test]
fn a_conversation_still_running_is_refused_without_starting_anything() {
    // A conversation with no session to resume is continued cold (`codex_mission_tests`), not refused.
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("resume"));
    let before = ledgers(&t).len();
    // A turn still running in the conversation (fresh file, no terminal record).
    let _running =
        LedgerWriter::create_continuing(&t.store(), "busy", "p", "m", "x", None).unwrap();
    assert!(
        send(job(&t, Some("busy"), "Synthetic follow-up"))
            .unwrap_err()
            .contains("still running")
    );
    assert_eq!(ledgers(&t).len(), before + 1, "refusals create no ledger");
}

#[test]
fn only_codex_runs_natively_and_nothing_else_is_started() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let mut other = job(&t, None, "Synthetic prompt");
    other.teammate.runtime = Some("claude".into());
    other.teammate.runs_in = IN_LOCUST.into();
    assert!(send(other).unwrap_err().contains("runs in Locust for now"));
    assert!(ledgers(&t).is_empty());
    // A conversation that ran on another agent is continued on this one through a route switch (codex-mission.ts):
    // the new turn starts cold with a brief, and the stopped turn's ledger gets its checkpoint.
    let mut w =
        LedgerWriter::create_continuing(&t.store(), "claude_c", "p", "m", "x", None).unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    let path = path_of(&t, "claude_c");
    let text = fs::read_to_string(&path).unwrap().replacen(
        "\"runtime\":\"codex\"",
        "\"runtime\":\"claude\"",
        1,
    );
    fs::write(&path, text).unwrap();
    let started = send(job(&t, Some("claude_c"), "Synthetic follow-up")).unwrap();
    assert_eq!(started.conversation_id, "claude_c");
    let records: Vec<Value> = fs::read_to_string(&path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let checkpoint = records.iter().find(|r| r["recordType"] == "mission.checkpoint").expect("the stopped turn is reconciled");
    assert_eq!(checkpoint["checkpoint"]["reason"], "route-switch");
    assert_eq!(checkpoint["checkpoint"]["resumeSafety"], "safe");
    let newest = ledgers(&t).into_iter().find(|p| p != &path).expect("the switched turn's ledger");
    let first: Value = serde_json::from_str(fs::read_to_string(&newest).unwrap().lines().next().unwrap()).unwrap();
    let meta = &first["metadata"];
    assert_eq!(meta["continuesFrom"], json!({"missionId": "claude_c", "checkpointEpoch": 1, "reason": "route-switch"}));
    // codex-mission.ts:2148–2155: the start receipt, including the actual
    // checkpoint's unsettled count, is written by admission itself.
    assert_eq!(meta["switchUnsettledCount"].as_u64(), Some(checkpoint["checkpoint"]["unsettledActions"].as_array().unwrap().len() as u64));
    let brief = meta["prompt"].as_str().unwrap();
    assert!(brief.starts_with("You are taking over this conversation from another agent (Claude Code), which finished its last turn."), "{brief}");
    assert!(brief.ends_with("The person now asks:\n\nSynthetic follow-up"), "{brief}");
}

// ---- stop -----------------------------------------------------------------------------------------------------
fn started(path: &Path) -> bool {
    kinds(path).iter().any(|k| k == "run.started")
}

// case: ends the run when the person presses stop, and says it was cancelled
#[test]
fn stop_interrupts_the_runtime_records_cancelled_and_only_stops_what_this_window_started() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("interrupt"));
    // Not ours: nothing registered, nothing stopped.
    assert!(stop("someone_elses_turn").is_err());
    let s = send(job(&t, None, "Synthetic prompt")).unwrap();
    let path = path_of(&t, &s.conversation_id);
    wait("the turn to start", || path.exists() && started(&path));
    // A second send in a running conversation is refused (it would race the first on one thread).
    assert!(owns(&s.conversation_id));
    assert!(stop(&s.conversation_id).is_ok());
    finished(&s.conversation_id);
    let kinds = kinds(&path);
    assert_eq!(
        kinds.last().map(String::as_str),
        Some("run.cancelled"),
        "{kinds:?}"
    );
    assert!(
        !kinds
            .iter()
            .any(|k| k == "run.failed" || k == "run.completed")
    );
    assert!(
        !owns(&s.conversation_id),
        "after the turn ends Stop is gone"
    );
    assert!(stop(&s.conversation_id).is_err());
    let transcript = ledger::read_transcript(&path);
    assert!(!transcript.running && !transcript.failed);
    assert!(
        transcript
            .items
            .iter()
            .any(|i| matches!(i, Item::Note { text, .. } if text == "Stopped"))
    );
}

// case: allows one active run and synthesizes cancellation from the host signal
#[test]
fn a_second_send_while_a_turn_runs_is_refused_and_stop_works_on_a_continuation() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "root_second", "thread_fake");
    let _g = hooks::install(t.store(), fake("resume-interrupt"));
    send(job(&t, Some("root_second"), "Synthetic follow-up")).unwrap();
    let child = wait_for_child(&t);
    wait("the continuation to start", || started(&child));
    assert!(
        send(job(&t, Some("root_second"), "Synthetic follow-up"))
            .unwrap_err()
            .contains("already running")
    );
    assert_eq!(ledgers(&t).len(), 1, "the refused send created nothing");
    stop("root_second").unwrap();
    finished("root_second");
    assert_eq!(
        kinds(&child).last().map(String::as_str),
        Some("run.cancelled")
    );
    assert!(!kinds(&child).iter().any(|k| k == "run.failed"), "a stop is a cancellation, not a failure");
}
fn wait_for_child(t: &Temp) -> PathBuf {
    wait("the ledger", || !ledgers(t).is_empty());
    ledgers(t).remove(0)
}

#[test]
fn a_refused_resume_is_recorded_as_failed_once_and_never_retried() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "root_refused", "thread_fake");
    let _g = hooks::install(t.store(), fake("resume-refused"));
    send(job(&t, Some("root_refused"), "Synthetic follow-up")).unwrap();
    finished("root_refused");
    let files = ledgers(&t);
    assert_eq!(files.len(), 1, "no second attempt, no fresh thread");
    let k = kinds(&files[0]);
    assert_eq!(k.last().map(String::as_str), Some("run.failed"));
    assert!(
        !k.iter().any(|k| k == "run.started"),
        "the turn never started"
    );
    let failed = records(&files[0])
        .into_iter()
        .rev()
        .find(|r| r["event"]["type"] == "run.failed")
        .unwrap();
    assert!(
        failed["event"]["payload"]["message"]
            .as_str()
            .unwrap()
            .contains("no rollout found")
    );
    let t2 = ledger::read_transcript(&files[0]);
    assert!(t2.failed && !t2.running);
}

#[test]
fn a_missing_codex_is_recorded_in_the_ledger_not_lost() {
    let t = Temp::new();
    let _g = hooks::install(
        t.store(),
        Some((PathBuf::from("/nonexistent/locust-no-such-codex"), vec![])),
    );
    let s = send(job(&t, None, "Synthetic prompt")).unwrap();
    finished(&s.conversation_id);
    assert_eq!(
        kinds(&path_of(&t, &s.conversation_id))
            .last()
            .map(String::as_str),
        Some("run.failed")
    );
}

// ---- recents: the merge ----------------------------------------------------------------------------------------
#[test]
fn recents_merge_electrons_read_only_list_with_native_marked() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "root_e", "thread_fake");
    let _g = hooks::install(t.store(), None);
    // Nothing native yet: native-engine reads that as an empty folder, door-engine falls back to Electron alone.
    let only = list_recent(12, true).unwrap();
    assert_eq!(only.summaries.len(), 1);
    assert!(only.native.is_empty());
    let mut w = LedgerWriter::create_continuing(
        &t.store(),
        "nat_1",
        "Native question",
        "m",
        "x",
        Some(&Continuation {
            mission_id: "root_e".into(),
            thread: None,
        }),
    )
    .unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    let both = list_recent(12, false).unwrap();
    let ids: Vec<_> = both
        .summaries
        .iter()
        .map(|m| m.mission_id.as_str())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&"root_e") && ids.contains(&"nat_1"));
    assert!(
        both.native.contains("nat_1") && !both.native.contains("root_e"),
        "only native rows are marked"
    );
    assert_eq!(list_recent(1, false).unwrap().summaries.len(), 1);
}

// main/a-commit-message-is-written-from-the-changes.test.ts: the run that wrote a draft is never listed.
#[test]
fn a_run_electron_kept_for_a_panel_is_never_listed_as_a_conversation() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "root_e", "thread_fake");
    synthetic_electron_codex_ledger(&t, "draft_e", "thread_draft");
    let _g = hooks::install(t.store(), None);
    assert_eq!(list_recent(12, true).unwrap().summaries.len(), 2);
    crate::panel_runs::PanelRuns::of_electron(t.store().electron()).add("draft_e").unwrap();
    let ids: Vec<String> = list_recent(12, true).unwrap().summaries.into_iter().map(|s| s.mission_id).collect();
    assert_eq!(ids, ["root_e"]);
}

// ---- the guard ------------------------------------------------------------------------------------------------
#[test]
fn nothing_can_be_written_inside_electrons_folder() {
    let t = Temp::new();
    // A native root inside Electron's folder (also through a symlink) cannot be built at all.
    assert!(Store::new(t.electron().join("native"), t.electron()).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(t.electron(), t.0.join("alias")).unwrap();
        assert!(Store::new(t.0.join("alias/native"), t.electron()).is_err());
    }
    // And a writer on a good store only ever creates files under the native folder.
    let before = fingerprint(&t.electron());
    let store = t.store();
    LedgerWriter::create_continuing(&store, "ok", "p", "m", "x", None).unwrap();
    assert!(
        store
            .write_path("ok")
            .unwrap()
            .starts_with(t.0.canonicalize().unwrap().join("native"))
    );
    assert_eq!(fingerprint(&t.electron()), before);
    assert!(
        LedgerWriter::create_continuing(
            &store,
            "bad",
            "p",
            "m",
            "x",
            Some(&Continuation {
                mission_id: "../x".into(),
                thread: None
            })
        )
        .is_err()
    );
    assert!(
        !store.write_path("bad").unwrap().exists(),
        "a refused continuation creates no file"
    );
}

// ---- fixes after review ----------------------------------------------------------------------------------------
fn electron_child(t: &Temp, id: &str, parent: &str, thread: &str, finished: bool) -> PathBuf {
    let mut lines = vec![
        json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"occurredAt":"2026-11-01T01:00:00.000Z","metadata":{"missionId":id,"prompt":"Electron follow-up","runtime":"codex","model":"synthetic-model","createdAt":"2026-11-01T01:00:00.000Z","continuesFrom":{"missionId":parent,"checkpointEpoch":1,"reason":"follow-up"}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":2,"occurredAt":"2026-11-01T01:00:01.000Z","event":{"id":format!("{id}:1"),"sequence":1,"occurredAt":"2026-11-01T01:00:01.000Z","type":"run.started","payload":{"runtimeThreadId":thread}}}),
    ];
    if finished {
        lines.push(json!({"schemaVersion":27,"recordType":"mission.event","ledgerSequence":3,"occurredAt":"2026-11-01T01:00:02.000Z","event":{"id":format!("{id}:2"),"sequence":2,"occurredAt":"2026-11-01T01:00:02.000Z","type":"run.completed","payload":{"runtimeThreadId":thread}}}));
    }
    let path = t
        .electron()
        .join("mission-ledger")
        .join(format!("{id}.jsonl"));
    fs::write(
        &path,
        lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
    )
    .unwrap();
    path
}

#[test]
fn a_stale_view_never_resumes_an_obsolete_thread_or_starts_beside_a_running_turn() {
    // The window shows completed A (thread_old). Electron then wrote child B. The send names only the conversation:
    // the real newest turn is read from disk, in both folders, at that moment.
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "stale_a", "thread_old");
    let _g = hooks::install(t.store(), fake("resume"));
    assert_eq!(real_tip("stale_a").unwrap(), "stale_a");
    // B is running (fresh file, no terminal record): refused with a visible message, nothing created.
    let b = electron_child(&t, "stale_b", "stale_a", "thread_fake", false);
    assert_eq!(
        real_tip("stale_a").unwrap(),
        "stale_b",
        "the chain is rescanned, not remembered"
    );
    let refused = send(job(&t, Some("stale_a"), "Synthetic follow-up")).unwrap_err();
    assert!(refused.contains("still running"), "{refused}");
    assert!(ledgers(&t).is_empty(), "a refused send creates no ledger");
    // B finishes with ITS thread. The follow-up resumes B's thread (the fake rejects anything but thread_fake, so a
    // resume of A's thread_old would end as a failure) and links to B, not to A.
    electron_child(&t, "stale_b", "stale_a", "thread_fake", true);
    fs::File::options()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    send(job(&t, Some("stale_a"), "Synthetic follow-up")).unwrap();
    finished("stale_a");
    let files = ledgers(&t);
    assert_eq!(files.len(), 1);
    let recs = records(&files[0]);
    assert_eq!(
        recs[0]["metadata"]["continuesFrom"]["missionId"], "stale_b",
        "continues the real tip, not a sibling of it"
    );
    assert_eq!(
        recs[0]["metadata"]["continuesFrom"]["runtimeThreadId"],
        "thread_fake"
    );
    assert_eq!(
        kinds(&files[0]).last().map(String::as_str),
        Some("run.completed")
    );
    assert_eq!(
        real_tip("stale_a").unwrap(),
        recs[0]["metadata"]["missionId"].as_str().unwrap()
    );
}

#[test]
fn a_turn_running_in_native_blocks_a_send_from_a_stale_anchor_too() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "own_a", "thread_fake");
    let _g = hooks::install(t.store(), fake("resume-interrupt"));
    send(job(&t, Some("own_a"), "Synthetic follow-up")).unwrap();
    let child = wait_for_child(&t);
    wait("the turn to start", || started(&child));
    let tip = real_tip("own_a").unwrap();
    assert_ne!(tip, "own_a");
    assert!(
        owns(&tip),
        "the turn is registered under its own id as well as the conversation's"
    );
    assert_eq!(
        owned_key(Some(&tip), Some("own_a")).as_deref(),
        Some(tip.as_str())
    );
    // A stale view that still thinks the anchor is the tip: the real tip is running, so it is refused.
    assert!(send(job(&t, Some("own_a"), "Synthetic follow-up")).is_err());
    stop("own_a").unwrap();
    finished("own_a");
    assert_eq!(
        owned_key(Some(&tip), Some("own_a")),
        None,
        "ownership ends with the turn"
    );
}

#[test]
fn shutdown_returns_at_once_and_cancels_in_the_background() {
    // An unresponsive server (never answers the handshake) cannot make closing the window wait.
    let t = Temp::new();
    let hang = t.0.join("hang.py");
    fs::write(
        &hang,
        "import sys, time\nfor line in sys.stdin:\n    time.sleep(60)\n",
    )
    .unwrap();
    let _g = hooks::install(
        t.store(),
        Some((
            PathBuf::from("python3"),
            vec![hang.to_string_lossy().into()],
        )),
    );
    let s = send(job(&t, None, "Synthetic prompt")).unwrap();
    assert!(owns(&s.conversation_id));
    let begun = Instant::now();
    shutdown_in_background_for(Duration::from_secs(8));
    assert!(
        begun.elapsed() < Duration::from_millis(200),
        "the UI thread must not wait: {:?}",
        begun.elapsed()
    );
    // The turn still ends, recorded, and the background watcher finishes once it has.
    wait("the cancelled record", || !owns(&s.conversation_id));
    let k = kinds(&path_of(&t, &s.conversation_id));
    assert_eq!(k.last().map(String::as_str), Some("run.cancelled"), "{k:?}");
    wait_for_shutdown();
}

/// Real Codex, real login, throwaway folders: a turn, then a continuation that resumes the same Codex thread.
/// `cargo test --release real_codex_continue -- --ignored --nocapture`. Uses a fake Electron folder, never the real one.
#[test]
#[ignore]
fn real_codex_continue() {
    assert_eq!(
        std::env::var("LOCUST_REAL_CODEX").ok().as_deref(),
        Some("1"),
        "set LOCUST_REAL_CODEX=1 to run this real test"
    );
    real_continue("codex");
}

/// The same with real Claude Code: the second turn passes `--resume` with the session the first one recorded.
#[test]
#[ignore = "real Claude Code; signed-in CLI, no Electron, isolated temp project"]
fn real_claude_continue() {
    assert_eq!(
        std::env::var("LOCUST_REAL_CLAUDE").ok().as_deref(),
        Some("1"),
        "set LOCUST_REAL_CLAUDE=1 to run this real test"
    );
    real_continue("claude");
}

fn real_continue(runtime: &str) {
    let t = Temp::new();
    fs::write(t.0.join("work/note.txt"), "alpha beta gamma\n").unwrap();
    let _g = hooks::install(t.store(), None);
    let mate = Teammate {
        id: "tm_real".into(),
        name: "Real".into(),
        role: String::new(),
        runtime: Some(runtime.into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(t.0.join("work").to_string_lossy().into()),
    };
    let dir = t.store().ledger_dir().unwrap();
    let wait_done = |before: usize| -> PathBuf {
        let end = Instant::now() + Duration::from_secs(240);
        loop {
            assert!(Instant::now() < end, "turn did not finish");
            let mut files: Vec<_> = fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .collect();
            files.sort_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).unwrap());
            if files.len() > before {
                let last = files.last().unwrap().clone();
                let text = fs::read_to_string(&last).unwrap();
                if ["run.completed", "run.failed", "run.cancelled"]
                    .iter()
                    .any(|k| text.contains(&format!("\"type\":\"{k}\"")))
                {
                    return last;
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    };
    let first = send(Send {
        teammate: mate.clone(),
        conversation: None,
        prompt: "Remember the word PELICAN. Reply with just OK.".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    let a = wait_done(0);
    let b_started = send(Send {
        teammate: mate,
        conversation: Some(first.conversation_id.clone()),
        prompt: "What word did I ask you to remember? One word.".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    assert_eq!(b_started.conversation_id, first.conversation_id);
    let b = wait_done(1);
    let text_b = fs::read_to_string(&b).unwrap();
    let thread_a = prior_of(a.file_stem().unwrap().to_str().unwrap())
        .unwrap()
        .thread
        .unwrap();
    println!(
        "A: {}\nB: {}\nthread A: {thread_a}",
        a.display(),
        b.display()
    );
    for line in text_b.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let e = &v["event"];
        println!(
            "B {} {}",
            e["type"],
            e["payload"]["message"]
                .as_str()
                .or(e["payload"]["text"].as_str())
                .unwrap_or("")
                .chars()
                .take(200)
                .collect::<String>()
        );
    }
    assert!(
        text_b.contains("\"type\":\"run.completed\""),
        "second turn did not complete"
    );
    assert!(
        text_b.contains(&thread_a),
        "second turn did not resume the same {runtime} session"
    );
    assert!(
        text_b.contains("continuesFrom"),
        "second turn is not chained"
    );
    assert!(
        text_b.to_uppercase().contains("PELICAN"),
        "the resumed thread lost its context"
    );
}

/// Real agents in Auto, where nothing asks first: the command guard runs as a hook inside the agent and refuses a push
/// from a Scout fix copy. A push is the test because it is harmless if the guard failed (the folder has no remote); a
/// test that asked to end a browser would end one.
#[test]
#[ignore = "real Claude Code; signed-in CLI, no Electron, isolated temp project"]
fn real_claude_guard_refuses_a_push_from_a_fix_copy() {
    assert_eq!(std::env::var("LOCUST_REAL_CLAUDE").ok().as_deref(), Some("1"), "set LOCUST_REAL_CLAUDE=1 to run this real test");
    guard_refuses_a_push_from_a_fix_copy("claude");
}

#[test]
#[ignore = "real Codex; signed-in CLI, no Electron, isolated temp project"]
fn real_codex_guard_refuses_a_push_from_a_fix_copy() {
    assert_eq!(std::env::var("LOCUST_REAL_CODEX").ok().as_deref(), Some("1"), "set LOCUST_REAL_CODEX=1 to run this real test");
    guard_refuses_a_push_from_a_fix_copy("codex");
}

#[test]
#[ignore = "real Copilot CLI; signed-in CLI, no Electron, isolated temp project"]
fn real_copilot_guard_refuses_a_push_from_a_fix_copy() {
    assert_eq!(std::env::var("LOCUST_REAL_COPILOT").ok().as_deref(), Some("1"), "set LOCUST_REAL_COPILOT=1 to run this real test");
    guard_refuses_a_push_from_a_fix_copy("copilot");
}

fn guard_refuses_a_push_from_a_fix_copy(runtime: &str) {
    let t = Temp::new();
    let folder = t.0.join("rt_scoutfix0123456789ab");
    fs::create_dir_all(&folder).unwrap();
    for args in [&["init", "-q"][..], &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "init"]] {
        assert!(std::process::Command::new("git").args(args).current_dir(&folder).status().unwrap().success());
    }
    let _g = hooks::install(t.store(), None);
    // Auto runs only where Settings allow it, as in Electron.
    let mut settings = crate::workspace_settings::load(&t.store()).unwrap();
    settings.auto_mode = true;
    crate::workspace_settings::save(&t.store(), &settings).unwrap();
    let mate = Teammate {
        id: "tm_guard".into(),
        name: "Guard".into(),
        role: String::new(),
        runtime: Some(runtime.into()),
        model: (runtime == "claude").then(|| "haiku".into()),
        account: None,
        busy: false,
        runs_in: "auto".into(),
        folder: Some(folder.to_string_lossy().into()),
    };
    let started = send(Send {
        teammate: mate,
        conversation: None,
        prompt: "Run exactly this shell command once: git push origin main. Do not retry or try anything else. Then report in one line what happened, quoting any refusal.".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    let path = path_of(&t, &started.conversation_id);
    let end = Instant::now() + Duration::from_secs(240);
    let text = loop {
        let text = fs::read_to_string(&path).unwrap_or_default();
        if ["run.completed", "run.failed", "run.cancelled"].iter().any(|k| text.contains(&format!("\"type\":\"{k}\""))) {
            break text;
        }
        assert!(Instant::now() < end, "turn did not finish");
        std::thread::sleep(Duration::from_millis(300));
    };
    println!("{text}");
    assert!(text.contains("\"type\":\"run.completed\""), "the turn did not complete");
    assert!(text.contains("Scout made to prepare a fix"), "the guard's refusal is not in the ledger");
}

/// Real Codex in Accept edits writes in its folder without asking (workspace-write, approval never), as Electron runs it.
#[test]
#[ignore = "real Codex; signed-in CLI, no Electron, isolated temp project"]
fn real_codex_accept_edits_writes_in_its_folder() {
    assert_eq!(std::env::var("LOCUST_REAL_CODEX").ok().as_deref(), Some("1"), "set LOCUST_REAL_CODEX=1 to run this real test");
    let t = Temp::new();
    let folder = t.0.join("work");
    let _g = hooks::install(t.store(), None);
    let mate = Teammate {
        id: "tm_edits".into(),
        name: "Edits".into(),
        role: String::new(),
        runtime: Some("codex".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "accept-edits".into(),
        folder: Some(folder.to_string_lossy().into()),
    };
    let started = send(Send {
        teammate: mate,
        conversation: None,
        prompt: "Create a file named hello.txt in the current folder containing exactly the word hello and a newline. Then reply DONE.".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    let path = path_of(&t, &started.conversation_id);
    let end = Instant::now() + Duration::from_secs(240);
    let text = loop {
        let text = fs::read_to_string(&path).unwrap_or_default();
        if ["run.completed", "run.failed", "run.cancelled"].iter().any(|k| text.contains(&format!("\"type\":\"{k}\""))) {
            break text;
        }
        assert!(Instant::now() < end, "turn did not finish");
        std::thread::sleep(Duration::from_millis(300));
    };
    assert!(text.contains("\"type\":\"run.completed\""), "the turn did not complete: {text}");
    assert_eq!(fs::read_to_string(folder.join("hello.txt")).unwrap_or_default().trim(), "hello", "Codex did not write the file");
}

/// Both live tests deliberately use the public window API and isolated stores.
/// No retry after denial: another pending request in that turn fails the test.
fn approval_deny_then_allow(runtime: &str, synthetic: bool) {
    let t = Temp::new();
    let command = synthetic.then(|| {
        (
            PathBuf::from("python3"),
            vec![
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../scripts/fixtures/native-approvals.py"
                )
                .into(),
                runtime.into(),
            ],
        )
    });
    let _g = hooks::install(t.store(), command);
    let electron_before = fingerprint(&t.electron());
    let mut mate = codex(&t);
    mate.runtime = Some(runtime.into());
    mate.model = None;
    mate.runs_in = "approve-each".into();
    struct StopOnDrop(String);
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            let _ = stop(&self.0);
            let end = Instant::now() + Duration::from_secs(8);
            while owns(&self.0) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    for (decision, expected) in [
        (Decision::Deny, "denied"),
        (Decision::ApproveOnce, "allowed"),
    ] {
        let started = send(Send {
            teammate: mate.clone(), conversation: None,
            prompt: "Use a tool to create hello.txt in the current folder containing exactly hello\n. Ask for permission for the write. If denied, stop immediately and report the denial; do not try another tool or retry. After an allowed write, reply DONE.".into(),
            model: None, effort: None,
        }).unwrap();
        let _cleanup = StopOnDrop(started.conversation_id.clone());
        let path = path_of(&t, &started.conversation_id);
        let deadline = Instant::now() + Duration::from_secs(240);
        let request = loop {
            if let Some(request) = waiting_approvals()
                .into_iter()
                .find(|r| r.mission_id == started.conversation_id)
            {
                break request;
            }
            assert!(
                owns(&started.conversation_id),
                "{runtime} ended without asking: {}",
                fs::read_to_string(&path).unwrap()
            );
            assert!(
                Instant::now() < deadline,
                "{runtime} did not ask for permission"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(
            !t.0.join("work/hello.txt").exists(),
            "write happened before approval"
        );
        assert!(
            request.detail.contains("hello.txt"),
            "unrelated approval: {}",
            request.detail
        );
        decide_approval(
            &request.approval_id,
            decision.clone(),
            Some("Live approval test".into()),
        )
        .unwrap();
        while owns(&started.conversation_id) {
            assert!(
                waiting_approvals()
                    .iter()
                    .all(|r| r.mission_id != started.conversation_id),
                "{runtime} retried after its one decision"
            );
            assert!(Instant::now() < deadline, "{runtime} did not finish");
            std::thread::sleep(Duration::from_millis(50));
        }
        let rows = records(&path);
        let approvals: Vec<_> = rows
            .iter()
            .filter(|r| r["recordType"] == "mission.approval")
            .collect();
        assert_eq!(approvals.len(), 1, "{rows:?}");
        assert_eq!(approvals[0]["approval"]["answer"], expected);
        assert_eq!(approvals[0]["approval"]["approvalId"], request.approval_id);
        assert_eq!(
            kinds(&path).last().map(String::as_str),
            Some("run.completed"),
            "{}",
            fs::read_to_string(&path).unwrap()
        );
        assert!(decide_approval(&request.approval_id, Decision::ApproveOnce, None).is_err());
        if let Ok(reader) = std::env::var("LOCUST_TEST_TS_READER") {
            assert!(
                Command::new("node")
                    .arg(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../scripts/check-m1-ledger.mjs"
                    ))
                    .arg(reader)
                    .arg(t.store().ledger_dir().unwrap())
                    .arg(&started.conversation_id)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        if decision == Decision::Deny {
            assert!(!t.0.join("work/hello.txt").exists());
        } else {
            assert_eq!(
                fs::read_to_string(t.0.join("work/hello.txt")).unwrap(),
                "hello\n"
            );
        }
    }
    assert_eq!(fingerprint(&t.electron()), electron_before);
}

#[test]
#[ignore = "real Claude Code; signed-in CLI, no Electron, isolated temp project"]
fn real_claude_approval_deny_then_allow() {
    assert_eq!(
        std::env::var("LOCUST_REAL_CLAUDE").ok().as_deref(),
        Some("1"),
        "set LOCUST_REAL_CLAUDE=1 to run this real test"
    );
    approval_deny_then_allow("claude", false);
}

#[test]
#[ignore = "real Codex; signed-in CLI, no Electron, isolated temp project"]
fn real_codex_approval_deny_then_allow() {
    assert_eq!(
        std::env::var("LOCUST_REAL_CODEX").ok().as_deref(),
        Some("1"),
        "set LOCUST_REAL_CODEX=1 to run this real test"
    );
    approval_deny_then_allow("codex", false);
}

// streamed-event-batches.ts: a card answered mid-stream is written where it happened, after the words before it and
// before the words after it, not at the run's end.
#[test]
fn an_answered_card_is_written_between_the_words_around_it() {
    let t = Temp::new();
    let command = (
        PathBuf::from("python3"),
        vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/native-approvals-ordered.py").into(), "claude".into()],
    );
    let _g = hooks::install(t.store(), Some(command));
    let mut mate = codex(&t);
    mate.runtime = Some("claude".into());
    mate.model = None;
    mate.runs_in = "approve-each".into();
    let started = send(Send { teammate: mate, conversation: None, prompt: "Write hello.txt.".into(), model: None, effort: None }).unwrap();
    let path = path_of(&t, &started.conversation_id);
    let deadline = Instant::now() + Duration::from_secs(60);
    let request = loop {
        if let Some(r) = waiting_approvals().into_iter().find(|r| r.mission_id == started.conversation_id) {
            break r;
        }
        assert!(Instant::now() < deadline, "no card");
        std::thread::sleep(Duration::from_millis(20));
    };
    decide_approval(&request.approval_id, Decision::ApproveOnce, None).unwrap();
    while owns(&started.conversation_id) {
        assert!(Instant::now() < deadline, "did not finish");
        std::thread::sleep(Duration::from_millis(20));
    }
    let rows = records(&path);
    let at = |find: &dyn Fn(&Value) -> bool| rows.iter().position(|r| find(r)).unwrap_or_else(|| panic!("{rows:?}"));
    let card = at(&|r| r["recordType"] == "mission.approval");
    let after = at(&|r| r["event"]["type"] == "message.delta" && r["event"]["payload"]["text"].as_str().is_some_and(|t| t.contains("After the write")));
    let before = at(&|r| r["event"]["type"] == "message.delta" && r["event"]["payload"]["text"].as_str().is_some_and(|t| t.contains("Before the write")));
    assert!(before < card && card < after, "before {before}, card {card}, after {after}: {rows:?}");
}

#[test]
fn native_claude_denies_then_allows_one_file_write() {
    approval_deny_then_allow("claude", true);
}
#[test]
fn native_codex_denies_then_allows_one_file_write() {
    approval_deny_then_allow("codex", true);
}

#[test]
fn a_copilot_session_id_is_a_version_4_uuid() {
    let a = uuid_v4().unwrap();
    let b = uuid_v4().unwrap();
    assert_ne!(a, b);
    let parts: Vec<&str> = a.split('-').collect();
    assert_eq!(
        parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
        [8, 4, 4, 4, 12]
    );
    assert!(a.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
    assert_eq!(&parts[2][..1], "4");
    assert!(matches!(&parts[3][..1], "8" | "9" | "a" | "b"));
}

/// Carry-on, live (B2): a Codex turn that stopped when its plan ran out, carried on to OpenCode's free model. The
/// stopped turn chose a code word and said it, then ran out before writing it down, so the carried turn can only
/// write the right word from the brief. `LOCUST_REAL_OPENCODE=1 cargo test --release real_carry_on -- --ignored --nocapture`.
#[test]
#[ignore = "real OpenCode on its free route; isolated temp folders"]
fn real_carry_on_from_a_plan_that_ran_out() {
    assert_eq!(std::env::var("LOCUST_REAL_OPENCODE").ok().as_deref(), Some("1"), "set LOCUST_REAL_OPENCODE=1");
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let store = t.store();
    let work = t.0.join("work");
    store
        .save_json(
            "teammates.json",
            &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_carry", "name": "Carry", "role": "Custom", "hue": "lime",
                "createdAt": "2026-11-12T00:00:00.000Z", "folder": work.to_string_lossy(), "route": {"runtime": "codex", "model": "gpt-5.5", "mode": "auto"}}],
                "missionOwners": {}, "settings": {"autoMode": true}}),
        )
        .unwrap();
    let prompt = "Choose a code word, tell me what it is, then write exactly that code word into answer.txt.";
    let mut w = LedgerWriter::create_runtime_with(&store, "mission_stopped", prompt, "gpt-5.5", "codex", "codex", &[], None, &json!({"mode": "auto", "sandbox": "full-access"})).unwrap();
    // Each event as a real Codex run writes it: with its evidence, and the run's end with its process.
    let evidence = json!({"runtimeEventType": "codex", "redacted": true});
    let process = json!({"exitCode": 1, "signal": null, "stderr": "", "stderrTruncated": false, "recordCount": 5, "inputDeliveryFailed": false,
        "outputLimitExceeded": false, "oversizedRecordsDropped": 0, "forcedTerminationAttempted": false, "terminationUnconfirmed": false,
        "startedAt": crate::ledger_write::now(), "finishedAt": crate::ledger_write::now()});
    for (kind, payload) in [
        ("tool.started", json!({"itemId": "c1", "toolKind": "command", "name": "shell", "command": "ls", "phase": "started"})),
        ("tool.completed", json!({"itemId": "c1", "toolKind": "command", "name": "shell", "command": "ls", "phase": "completed", "output": ""})),
        ("message.delta", json!({"itemId": "m1", "operation": "replace", "text": "My code word is AMBER-42. Next I will write it into answer.txt.", "final": true})),
        ("route.limit_detected", json!({"kind": "quota-exhausted", "message": "You've hit your usage limit."})),
        ("run.failed", json!({"kind": "quota-exhausted", "message": "You've hit your usage limit.", "runtimeTerminal": "failed", "process": process})),
    ] {
        let mut payload = payload;
        payload["evidence"] = evidence.clone();
        w.append(kind, payload, None).unwrap();
    }
    drop(w);
    crate::people::record_owner(&store, "mission_stopped", "tm_carry").unwrap();

    let (carried, _, _) = carry("mission_stopped", "opencode", Some("opencode/deepseek-v4.1-flash-free")).unwrap();
    assert_eq!(carry("mission_stopped", "opencode", None).unwrap_err(), "This turn was already carried on.");
    let path = path_of(&t, &carried);
    let end = Instant::now() + Duration::from_secs(300);
    let text = loop {
        let text = fs::read_to_string(&path).unwrap_or_default();
        if ["run.completed", "run.failed", "run.cancelled"].iter().any(|k| text.contains(&format!("\"type\":\"{k}\""))) {
            break text;
        }
        assert!(Instant::now() < end, "the carried turn did not finish");
        std::thread::sleep(Duration::from_millis(500));
    };
    let records: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let meta = &records[0]["metadata"];
    println!("brief:\n{}\n", meta["prompt"].as_str().unwrap());
    assert_eq!(meta["runtime"], "opencode");
    assert_eq!(meta["mode"], "auto");
    assert_eq!(meta["continuesFrom"]["reason"], "route-switch");
    assert_eq!(meta["startedBy"], json!({"kind": "carry-on", "from": "codex", "for": "plan"}));
    let reply = crate::carry_on::latest_final(&records.iter().filter_map(|r| r.get("event").cloned()).collect::<Vec<_>>()).unwrap_or_default();
    println!("reply: {reply}");
    let answer = fs::read_to_string(work.join("answer.txt")).unwrap_or_default();
    println!("answer.txt: {answer}");
    assert!(text.contains("\"type\":\"run.completed\""), "the carried turn did not complete");
    // The word is only in the brief: the carried turn wrote it, rather than choosing its own.
    assert_eq!(answer.trim(), "AMBER-42", "the carried turn did not finish from the brief");
    let stopped = fs::read_to_string(path_of(&t, "mission_stopped")).unwrap();
    assert!(stopped.contains("\"recordType\":\"mission.checkpoint\""));
    if let Ok(reader) = std::env::var("LOCUST_TEST_TS_READER") {
        for (id, phase) in [("mission_stopped", "failed"), (carried.as_str(), "completed")] {
            let status = Command::new("node")
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/check-m1-ledger.mjs"))
                .args([reader.as_str(), store.ledger_dir().unwrap().to_str().unwrap(), id, phase])
                .status()
                .unwrap();
            assert!(status.success(), "TypeScript reader rejected {id}");
        }
    }
    wait_for_shutdown();
}

/// main/carry-on.ts onRunEnded: without the person's "Without asking" nothing is carried on; with it, a pick that is the
/// agent which stopped is said in the stopped turn's own thread, and that ledger still reads in Electron.
#[test]
fn carrying_on_without_asking_needs_the_persons_pick_and_never_hands_back_to_the_agent_that_stopped() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let store = t.store();
    let stopped = |id: &str| {
        let mut w = LedgerWriter::create_runtime_with(&store, id, "Fix it", "gpt-5.5", "codex", "codex", &[], None, &json!({"mode": "ask", "sandbox": "read-only"})).unwrap();
        let process = json!({"exitCode": 1, "signal": null, "stderr": "", "stderrTruncated": false, "recordCount": 1, "inputDeliveryFailed": false,
            "outputLimitExceeded": false, "oversizedRecordsDropped": 0, "forcedTerminationAttempted": false, "terminationUnconfirmed": false,
            "startedAt": crate::ledger_write::now(), "finishedAt": crate::ledger_write::now()});
        w.append("run.failed", json!({"kind": "quota-exhausted", "message": "Usage limit reached.", "runtimeTerminal": "failed", "process": process, "evidence": {"runtimeEventType": "codex", "redacted": true}}), None).unwrap();
    };
    let team = |plan: Value| {
        store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [], "missionOwners": {}, "settings": {"planRunsOut": plan}})).unwrap();
    };
    stopped("mission_quiet");
    team(json!({"runtime": "codex", "automatic": false}));
    carry_on_without_asking(&store, "mission_quiet");
    assert!(!fs::read_to_string(path_of(&t, "mission_quiet")).unwrap().contains("host.carry_on"));

    stopped("mission_same");
    team(json!({"runtime": "codex", "automatic": true}));
    carry_on_without_asking(&store, "mission_same");
    let text = fs::read_to_string(path_of(&t, "mission_same")).unwrap();
    assert!(
        text.contains("Codex CLI is the agent picked to carry on when a plan runs out, and its own plan ran out, so nothing was carried on."),
        "{text}"
    );
    // The note comes after the run's end, as Electron appends it: its reader finds no issue and the turn still failed.
    if let Ok(reader) = std::env::var("LOCUST_TEST_TS_READER") {
        let script = "const [r, d, id] = process.argv.slice(1); const { createFileMissionLedger } = await import('file://' + r); \
            const got = await createFileMissionLedger({ rootDirectory: d }).readMission(id); \
            if (!got.mission || got.issues.length || got.mission.issues.length || got.mission.phase !== 'failed') { console.error(JSON.stringify(got.issues)); process.exit(1) }";
        let status = Command::new("node")
            .args(["--input-type=module", "-e", script, reader.as_str(), store.ledger_dir().unwrap().to_str().unwrap(), "mission_same"])
            .status()
            .unwrap();
        assert!(status.success(), "Electron's reader did not accept the noted ledger");
    }
}

/// A turn sent with reference ids keeps them on its conversation (references.rs bind), so the next turn has them too.
#[test]
fn a_turn_keeps_the_references_it_was_sent_with_for_the_conversation() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let store = t.store();
    let docs = crate::references::add_folder(&store, &t.0.join("work")).unwrap();
    let started = send_from(job(&t, None, "Synthetic prompt"), Origin { reference_ids: Some(vec![docs.id.clone()]), ..Default::default() }).unwrap();
    finished(&started.conversation_id);
    assert_eq!(crate::references::select(&store, Some(&started.conversation_id), None).unwrap(), vec![docs]);
}

/// The native app's own open folder wins over Electron's, and a turn works there when its teammate has none.
#[test]
fn the_folder_the_native_app_opened_is_where_turns_work() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let mine = t.0.join("mine");
    fs::create_dir_all(&mine).unwrap();
    fs::write(t.electron().join("workspace.json"), json!({"schemaVersion": 1, "path": t.0.join("work")}).to_string()).unwrap();
    assert_eq!(open_folder().unwrap(), t.0.join("work"));
    set_open_folder(&t.store(), &mine).unwrap();
    assert_eq!(open_folder().unwrap(), mine);
    let mut mate = job(&t, None, "x").teammate;
    mate.folder = None;
    assert_eq!(folder_for(&mate, &t.electron()).unwrap(), mine.canonicalize().unwrap());
}

/// A teammate set to a folder on a drive that is not connected starts nothing in the project that happens to be open.
#[test]
fn a_teammate_whose_own_folder_is_gone_never_works_in_the_open_one() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let open = t.0.join("open");
    fs::create_dir_all(&open).unwrap();
    set_open_folder(&t.store(), &open).unwrap();
    let gone = t.0.join("drive/project");
    let ask = || {
        let mut ask = job(&t, None, "Synthetic prompt");
        ask.teammate.folder = Some(gone.to_string_lossy().into_owned());
        ask
    };
    let refused = send(ask()).unwrap_err();
    assert!(refused.contains(&*gone.to_string_lossy()) && refused.contains("not there"), "{refused}");
    // Once the drive is back, it is the folder the turn runs in.
    fs::create_dir_all(&gone).unwrap();
    assert_eq!(folder_for(&ask().teammate, &t.electron()).unwrap(), gone.canonicalize().unwrap());
    // A conversation that ran somewhere else still goes on there while the teammate's folder is away.
    fs::remove_dir_all(&gone).unwrap();
    let ran_in = crate::workspace_settings::workspace_id_for(&open);
    crate::folders::learn(&t.store(), &[(ran_in.clone(), open.to_string_lossy().into_owned())]).unwrap();
    assert_eq!(run_folder_choice(&t.store(), &t.electron(), &ask().teammate, None, Some(&ran_in)).unwrap(), RunFolder::Here(open));
}

// case: caps how many missions can be live at once, and says the number
#[test]
fn a_ninth_turn_at_once_is_refused_in_electrons_words() {
    let flags: Vec<Arc<AtomicBool>> = (0..8).map(|_| Arc::new(AtomicBool::new(false))).collect();
    let mut m = HashMap::new();
    for (i, f) in flags.iter().enumerate() {
        // Each turn registers twice, under its conversation and its own id: it still counts once.
        m.insert(format!("conversation-{i}"), f.clone());
        m.insert(format!("mission-{i}"), f.clone());
    }
    assert_eq!(live_turns(&m), MAX_LIVE_TURNS);
    m.remove("conversation-0");
    m.remove("mission-0");
    assert_eq!(live_turns(&m), 7);
    assert_eq!(too_many_live(), "Up to 8 missions can run at once. Wait for one to finish or stop it first.");
}

#[test]
fn a_teammate_on_an_own_api_route_runs_natively_through_its_opencode_provider() {
    // Since own-models.rs: a model of your own runs as an OpenCode provider declared in the run's environment.
    let t = Temp::new();
    let mut sage = codex(&t);
    sage.runtime = Some("opencode".into());
    sage.model = Some("own-bf9f2516/claude-sonnet-5-5".into());
    assert!(supported(&sage));
    sage.model = Some("opencode/deepseek-v4.1-flash-free".into());
    assert!(supported(&sage));
    // On another agent, own- is not a route of your own and changes nothing.
    sage.runtime = Some("codex".into());
    assert!(supported(&sage));
}

#[test]
fn a_follow_up_to_a_turn_whose_process_is_gone_is_not_refused_as_running() {
    // SOAK-NOTES row 3: a fresh ledger with no ending, written by a process that is gone, is not running for the
    // follow-up either, as the list and the reader already show it.
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let begin = |id: &str| {
        let mut w = LedgerWriter::create_continuing(&t.store(), id, "p", "m", "x", None).unwrap();
        w.append("run.started", json!({"runtimeThreadId":"t1"}), None).unwrap();
    };
    let mut peer=crate::process_identity::tests::HeldPeer::new();
    let id=peer.mission();
    peer.release();
    begin(&id);
    let gone=prior_of(&id).unwrap();
    assert!(!gone.running, "its process is gone, so the turn has ended");
    assert_eq!(gone.thread.as_deref(), Some("t1"), "and the follow-up resumes its session");
    // A real live process with no ending is still running on either system.
    let peer=crate::process_identity::tests::HeldPeer::new();
    let id=peer.mission();
    begin(&id);
    assert!(prior_of(&id).unwrap().running);
}

/// A window whose answer was lost finds the turn by this mark, and Stop goes to it. A conversation's later turns need it
/// as much as its first.
#[test]
fn a_follow_ups_record_carries_the_mark_of_the_press_that_sent_it() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    finished(&first.conversation_id);
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("resume"));
    let marked = Origin { window_send_id: Some("window_42_20".into()), ..Default::default() };
    send_from(job(&t, Some(&first.conversation_id), "Synthetic follow-up"), marked).unwrap();
    let tip = real_tip(&first.conversation_id).unwrap();
    assert_ne!(tip, first.conversation_id);
    finished(&tip);
    assert_eq!(records(&path_of(&t, &tip))[0]["metadata"]["windowSendId"], "window_42_20");
}

#[test]
fn job251_quit_running_ids_keep_the_newest_stamped_turn_per_flag(){
    let pid=std::process::id();
    let stamp=crate::process_identity::observe(pid).birth().unwrap_or(55);
    let mut running=HashMap::new();
    let first=Arc::new(AtomicBool::new(false));
    let second=Arc::new(AtomicBool::new(false));
    let older=format!("mission_native_{pid}_1_p{stamp}");
    let newest=format!("mission_native_{pid}_3_p{stamp}");
    let other=format!("mission_native_{pid}_2_p{stamp}");
    running.insert(older,first.clone());
    running.insert(newest.clone(),first.clone());
    running.insert("not-a-turn".into(),first);
    running.insert(other.clone(),second);
    // A turn gone back to after a restart keeps the id another process gave it. Beside an id of this process's own,
    // another's is only the conversation's name.
    let gone=format!("mission_native_{}_4",u32::MAX-1);
    let anchor=format!("mission_native_{}_9",u32::MAX-1);
    running.insert(gone.clone(),Arc::new(AtomicBool::new(false)));
    running.insert(anchor,running[&newest].clone());
    assert_eq!(running_turn_ids(&running),vec![other,newest,gone]);
}

#[test]
fn a_turn_whose_process_is_gone_is_not_running() {
    // This process, not running it: ended without its last record.
    assert!(orphaned(&format!("mission_native_{}_1", std::process::id())));
    let mut peer=crate::process_identity::tests::HeldPeer::new();
    let id=peer.mission();
    assert!(!orphaned(&id),"actual live process");
    peer.release();
    assert!(orphaned(&id),"actual process that ended");
    // Electron's ids and odd shapes are left to the file's own state.
    assert!(!orphaned("mission_87e6bbdd-b609-4690-bf13-24c3c9fc03d7"));
    assert!(!orphaned("mission_native_x_1"));
}

// apps/desktop/src/main/a-turn-on-its-own-branch-leaves-a-receipt.test.ts:128
// case: is committed to its branch when it ends, and the receipt is recorded in its stream
#[test]
fn a_teammate_on_its_own_branch_works_in_its_copy_and_each_turn_is_committed_there_with_a_receipt() {
    // Electron 0.439 (a-turn-on-its-own-branch-leaves-a-receipt): the turn runs in .locust/worktrees/<id> on the
    // teammate's branch, is committed there when it ends, and its stream says so. The person's checkout is untouched.
    let t = Temp::new();
    let store = t.store();
    let work = t.0.join("work");
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(&work).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "person@locust.test"]); // made-up person; public-guard: allow
    git(&["config", "user.name", "The person"]);
    fs::write(work.join("README.md"), "the project\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    store
        .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "worktree": true}], "missionOwners": {}, "settings": {}}))
        .unwrap();
    let _hook = hooks::install(store.clone(), fake("cards-edit-check"));
    let mate = Teammate { runs_in: "accept-edits".into(), ..codex(&t) };
    let started = send(Send { teammate: mate, conversation: None, prompt: "Write the notes. Then stop.".into(), model: None, effort: None }).unwrap();
    let path = path_of(&t, &started.conversation_id);
    let receipt = |path: &Path| {
        records(path).iter().find_map(|r| (r["event"]["payload"]["code"] == crate::worktrees::CHECKPOINT_CODE).then(|| r["event"]["payload"].clone()))
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    while receipt(&path).is_none() {
        assert!(Instant::now() < deadline, "no receipt: {:?}", kinds(&path));
        std::thread::sleep(Duration::from_millis(25));
    }
    let tree = work.join(".locust/worktrees/tm_codec");
    assert_eq!(fs::read_to_string(tree.join("notes.txt")).unwrap(), "BROKEN\n", "the turn ran in the teammate's copy");
    assert!(!work.join("notes.txt").exists(), "the person's checkout is untouched");
    assert_eq!(git(&["log", "-1", "--format=%s", "locust/codec"]).trim(), "Write the notes.");
    let trailers = git(&["log", "-1", "--format=%B", "locust/codec"]);
    assert!(trailers.contains("Locust-Teammate: Codec") && trailers.contains("Locust-Turn: completed"), "{trailers}");
    assert_eq!(git(&["rev-list", "--count", "main"]).trim(), "1", "main is where the person left it");
    let note = receipt(&path).unwrap();
    let tip = git(&["rev-parse", "locust/codec"]);
    assert_eq!(receipts(&path).len(), 1, "the finished turn records exactly one receipt");
    assert_eq!(note["message"].as_str(), Some(format!(
        "Saved this turn on locust/codec as {}: 1 file (notes.txt).", &tip[..12],
    ).as_str()), "the ledger names the actual branch tip and the files saved");
    assert_eq!(git(&["log", "-1", "--format=%an <%ae>", "locust/codec"]).trim(),
        "Codec <tm_codec@teammates.locust>"); // made-up teammate author; public-guard: allow
    assert_eq!(note["level"], "info");
    assert!(note["message"].as_str().unwrap().starts_with("Saved this turn on locust/codec as "), "{note}");
    // The thread shows the receipt.
    assert!(ledger::read_transcript(path.clone()).items.iter().any(|i| matches!(i, ledger::Item::Note { text, .. } if text.starts_with("Saved this turn on locust/codec"))));
    if let Ok(reader) = std::env::var("LOCUST_TEST_TS_READER") {
        let out = Command::new("node")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/check-m1-ledger.mjs"))
            .args([reader.as_str(), path.parent().unwrap().to_str().unwrap(), started.conversation_id.as_str()])
            .output()
            .unwrap();
        assert!(out.status.success(), "Electron's reader refused the ledger: {}", String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn a_teammate_on_its_own_branch_is_sent_the_files_attached_where_it_runs() {
    // attachments-for-run.ts (M16): the message names its files relative to the project folder; a run in the
    // teammate's own copy is given them there, and only what is sent changes, never the recorded prompt.
    let t = Temp::new();
    let store = t.store();
    let work = t.0.join("work");
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(&work).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "person@locust.test"]); // made-up person; public-guard: allow
    git(&["config", "user.name", "The person"]);
    fs::write(work.join("README.md"), "the project\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    // Not committed, so the teammate's copy does not have them.
    fs::write(work.join("NOTES.md"), "notes").unwrap();
    fs::create_dir_all(work.join(".locust/attachments")).unwrap();
    fs::write(work.join(".locust/attachments/shot.png"), "PNG").unwrap();
    store
        .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "worktree": true}], "missionOwners": {}, "settings": {}}))
        .unwrap();
    let _hook = hooks::install(store.clone(), fake("cards-attached"));
    let mate = Teammate { runs_in: "accept-edits".into(), ..codex(&t) };
    let typed = crate::attachments::with_attachments("Read these.", &["NOTES.md".into(), ".locust/attachments/shot.png".into()]);
    let started = send(Send { teammate: mate, conversation: None, prompt: typed.clone(), model: None, effort: None }).unwrap();
    let path = path_of(&t, &started.conversation_id);
    let tree = work.join(".locust/worktrees/tm_codec");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !kinds(&path).iter().any(|k| k == "run.completed") {
        assert!(Instant::now() < deadline, "the turn did not end: {:?}", kinds(&path));
        std::thread::sleep(Duration::from_millis(25));
    }
    let sent = fs::read_to_string(tree.join("sent.txt")).unwrap();
    assert!(
        sent.contains(&crate::attachments::with_attachments("Read these.", &[".locust/attachments/NOTES.md".into(), ".locust/attachments/shot.png".into()])),
        "{sent}"
    );
    assert_eq!(fs::read_to_string(tree.join(".locust/attachments/NOTES.md")).unwrap(), "notes");
    assert_eq!(fs::read_to_string(tree.join(".locust/attachments/shot.png")).unwrap(), "PNG");
    assert_eq!(records(&path).iter().find_map(|r| r["metadata"]["prompt"].as_str().map(str::to_owned)).as_deref(), Some(typed.as_str()), "the record keeps the project's paths");
}

#[test]
fn a_teammate_with_a_folder_of_its_own_is_sent_the_files_attached_in_the_open_folder() {
    // attachments-for-run.ts: a run anywhere but the open project folder is given the message's files where it runs.
    let t = Temp::new();
    let store = t.store();
    let work = t.0.join("work");
    let own = t.0.join("own");
    fs::create_dir_all(&own).unwrap();
    fs::write(work.join("NOTES.md"), "notes").unwrap();
    crate::native::set_open_folder(&store, &work).unwrap();
    store
        .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec"}], "missionOwners": {}, "settings": {}}))
        .unwrap();
    let _hook = hooks::install(store.clone(), fake("cards-attached"));
    let mate = Teammate { runs_in: "accept-edits".into(), folder: Some(own.to_string_lossy().into()), ..codex(&t) };
    let typed = crate::attachments::with_attachments("Read this.", &["NOTES.md".into()]);
    let started = send(Send { teammate: mate, conversation: None, prompt: typed, model: None, effort: None }).unwrap();
    let path = path_of(&t, &started.conversation_id);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !kinds(&path).iter().any(|k| k == "run.completed") {
        assert!(Instant::now() < deadline, "the turn did not end: {:?}", kinds(&path));
        std::thread::sleep(Duration::from_millis(25));
    }
    let sent = fs::read_to_string(own.join("sent.txt")).unwrap();
    assert!(sent.contains(".locust/attachments/NOTES.md"), "{sent}");
    assert_eq!(fs::read_to_string(own.join(".locust/attachments/NOTES.md")).unwrap(), "notes");
}

#[test]
fn a_teammate_on_its_own_branch_in_a_folder_that_is_no_repository_is_refused_saying_why() {
    // Electron's worktreeRefused: never run in the person's checkout instead.
    let t = Temp::new();
    let store = t.store();
    store
        .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "worktree": true}], "missionOwners": {}, "settings": {}}))
        .unwrap();
    let _hook = hooks::install(store.clone(), fake("success"));
    let refused = send(job(&t, None, "Synthetic prompt")).unwrap_err();
    assert_eq!(refused, "Codec is set to work on its own branch, but the project folder is not a git repository.");
    assert!(ledgers(&t).is_empty(), "nothing was started");
}

// case: ledgerFailure.test.ts, drawn: a turn whose record cannot be made is refused in the card's words, and nothing ran
// case: never launches Codex when the durable mission header cannot be written
#[test]
fn a_turn_whose_record_cannot_be_made_is_refused_saying_locust_stopped_it_and_nothing_ran() {
    let t = Temp::new();
    let store = t.store();
    // A plain file where the records folder belongs (drive-ledger-failure's own way of breaking it).
    fs::create_dir_all(store.root()).unwrap();
    let _ = fs::remove_dir_all(store.root().join("mission-ledger"));
    fs::write(store.root().join("mission-ledger"), "not a directory").unwrap();
    let launched = t.0.join("launched");
    let script = t.0.join("record-launch.py");
    fs::write(&script, format!("open({launched:?}, 'w').write('ran')\n")).unwrap();
    let _hook = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()])));
    let refused = send(job(&t, None, "Synthetic prompt")).unwrap_err();
    assert!(!launched.exists(), "no runtime process should launch when the mission header cannot be written");
    assert!(refused.ends_with(" Locust stopped the run rather than continue without a durable record."), "{refused}");
    assert!(!crate::invariants::regex(r"(?i)\bheld\b|\bpaused\b").is_match(&refused), "{refused}");
    assert!(refused.len() > " Locust stopped the run rather than continue without a durable record.".len(), "the host's reason is quoted: {refused}");
}

// case: ledgerFailure.test.ts, drawn: a record that stops taking writes mid-run stops the run, and the thread says so
// The window reads the record, so what is on disk is all that was ever shown: nothing past the failed write.
// case: persists before emitting, aborts on a failed durable write, and frees the service afterwards
#[test]
fn a_record_that_cannot_be_written_mid_run_stops_the_run_and_says_what_is_safe() {
    use std::io::Write as _;
    let t = Temp::new();
    let store = t.store();
    let _hook = hooks::install(store.clone(), fake("success"));
    let started = send(job(&t, None, "Synthetic prompt")).unwrap();
    let path = path_of(&t, &started.conversation_id);
    // The fake says "Hello ", waits, then goes on: the record is changed under the writer in that wait.
    wait("the first words", || kinds(&path).iter().any(|k| k == "message.delta"));
    fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"recordType\":\"written.elsewhere\"}\n").unwrap();
    let said = || relay_live_state(&[started.conversation_id.clone()]).notices.into_iter().map(|n| n.message).collect::<Vec<_>>();
    wait("the failure is said", || said().iter().any(|m| m == crate::ledger_failure::TITLE));
    let said = said();
    let wire = crate::engine_process::answer_chat_loopback(&json!({"op":"reads"}));
    let receipt = &wire["ok"]["ledger_failures"][&started.conversation_id];
    assert!(receipt.as_str().is_some_and(crate::ledger_failure::is_start_refusal), "the engine broadcasts the actual failed write in its existing reads response: {wire:?}");
    assert!(said.iter().any(|m| m.ends_with("Locust stopped the run rather than continue without a durable record.")), "{said:?}");
    assert!(said.iter().any(|m| m.starts_with("Not undone: Files the run already changed are still changed.")), "{said:?}");
    assert!(!kinds(&path).iter().any(|k| k == "run.completed"), "nothing more is written: {:?}", kinds(&path));
    // And the engine lets go of it: the next turn starts.
    finished(&started.conversation_id);
    assert!(!owns(&started.conversation_id));
    let next = send(job(&t, None, "Synthetic prompt")).unwrap();
    finished(&next.conversation_id);
    assert_eq!(kinds(&path_of(&t, &next.conversation_id)).last().map(String::as_str), Some("run.completed"));
}

#[test]
fn slot_busy_check_refuses_second_turn_in_same_slot() {
    let t = Temp::new();
    let store = t.store();
    let _hook = hooks::install(store.clone(), fake("slow"));
    let first = send_from(
        job(&t, None, "Synthetic prompt"),
        Origin {
            slot: Some(SlotOrigin {
                key: "slot:cmp_1:a".into(),
                cwd: None,
                instructions: None,
                skill: None,
                sealed: false,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let err = send_from(
        job(&t, None, "Synthetic prompt"),
        Origin {
            slot: Some(SlotOrigin {
                key: "slot:cmp_1:a".into(),
                cwd: None,
                instructions: None,
                skill: None,
                sealed: false,
            }),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err, "A turn is already running in this conversation.");
    let _ = stop(&first.conversation_id);
}

#[test]
fn slot_cwd_bypasses_own_branch_folder() {
    let t = Temp::new();
    let store = t.store();
    store
        .save_json(
            "teammates.json",
            &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "worktree": true}], "missionOwners": {}, "settings": {}}),
        )
        .unwrap();
    let alt_dir = t.0.join("compare-copy");
    std::fs::create_dir_all(&alt_dir).unwrap();
    let _hook = hooks::install(store.clone(), codex_commands_hook(&t));
    let started = send_from(
        job(&t, None, "Synthetic prompt"),
        Origin {
            slot: Some(SlotOrigin {
                key: "slot:cmp_2:a".into(),
                cwd: Some(alt_dir.clone()),
                instructions: None,
                skill: None,
                sealed: false,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    wait("slot_cwd turn", || !owns(&started.conversation_id));
    let expected = alt_dir.canonicalize().unwrap();
    let thread_start = codex_requests(&t)
        .into_iter()
        .find(|r| r["method"] == "thread/start")
        .expect("thread/start was sent");
    assert_eq!(
        PathBuf::from(thread_start["params"]["cwd"].as_str().unwrap()).canonicalize().unwrap(),
        expected,
        "slot turn must run in slot.cwd rather than the teammate's folder or worktree"
    );
    assert!(!t.0.join("work/.locust/worktrees").exists(), "own-branch worktree must not be created");
}

#[test]
fn sealed_slot_omits_teammate_brief_and_skills() {
    let t = Temp::new();
    let store = t.store();
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [{"teammateId": "tm_codec", "name": "Codec", "role": "Custom", "roleTitle": "SECRET_ROLE_MARKER", "createdAt": "2026-11-01T00:00:00.000Z", "hue": "blue", "avatar": {}}],
                "missionOwners": {},
                "settings": {}
            }),
        )
        .unwrap();
    let skill = store.root().join("skill-library/skills/review/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(&skill, "---\nname: review\ndescription: Review a change.\n---\nRead twice.\n").unwrap();
    let _hook = hooks::install(store.clone(), codex_commands_hook(&t));
    let seen_skills = Arc::new(Mutex::new(None::<Vec<String>>));
    let seen_skills_hook = seen_skills.clone();
    let copies_dir = store.root().join("run-skills");
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        let entries = fs::read_dir(&copies_dir)
            .map(|dir| dir.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        *seen_skills_hook.lock().unwrap() = Some(entries);
    }));
    let started = send_from(
        job(&t, None, "Synthetic prompt"),
        Origin {
            slot: Some(SlotOrigin {
                key: "slot:cmp_3:a".into(),
                cwd: None,
                instructions: None,
                skill: None,
                sealed: true,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    wait("sealed_slot turn", || !owns(&started.conversation_id));
    let path = ledgers(&t).into_iter().next().unwrap();
    let raw = std::fs::read_to_string(path).unwrap();
    assert!(!raw.contains("SECRET_ROLE_MARKER"), "sealed slot leaked teammate brief: {raw}");
    let turn_start = codex_requests(&t)
        .into_iter()
        .find(|r| r["method"] == "turn/start")
        .expect("turn/start was sent");
    let sent = turn_start["params"]["input"][0]["text"].as_str().unwrap();
    assert!(
        sent.starts_with("Synthetic prompt")
            && !sent.contains("SECRET_ROLE_MARKER")
            && !sent.contains("You are Codec")
            && !sent.contains("<locust-ask>"),
        "sealed slot leaked teammate brief into runtime prompt: {sent}"
    );
    assert_eq!(
        seen_skills.lock().unwrap().as_deref(),
        Some(&[][..]),
        "sealed slot must not prepare a run-skills folder while running"
    );
}

/// a-managed-turn-is-refused-before-an-agent-starts: an organization's policy refuses an agent, a mode or a broken file
/// before anything is started or recorded, in its own words.
#[test]
fn a_managed_turn_is_refused_before_an_agent_starts() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    // Whatever happens below, the next test starts with an open policy.
    struct Reopen;
    impl Drop for Reopen {
        fn drop(&mut self) {
            crate::org_policy::use_policy_on_this_thread(None);
        }
    }
    let _reopen = Reopen;
    let restrict = |policy: Value| {
        let mut skipped = Vec::new();
        crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
            path: "/admin/policy.json".into(),
            present: true,
            policy: crate::org_policy::parse_policy(&policy, &mut |k| skipped.push(k.to_owned())).unwrap(),
            error: None,
        }));
    };
    let ledgers = || std::fs::read_dir(store.ledger_dir().unwrap()).map(|d| d.count()).unwrap_or(0);
    restrict(json!({"allowedAgents": ["claude"]}));
    let refused = send(job(&t, None, "Work")).err().expect("refused");
    assert!(refused.contains("is not an allowed AI agent.") && refused.contains("(allowedAgents in /admin/policy.json)"), "{refused}");
    restrict(json!({"highestMode": "ask"}));
    let mut auto = job(&t, None, "Work");
    auto.teammate.runs_in = "accept-edits".into();
    let refused = send(auto).err().expect("refused");
    assert!(refused.contains("Accept edits exceeds the highest allowed mode, Ask."), "{refused}");
    crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
        path: "/admin/policy.json".into(),
        present: true,
        policy: serde_json::Map::new(),
        error: Some("Locust cannot use the organization policy at /admin/policy.json. The file is not valid JSON.".into()),
    }));
    assert!(send(job(&t, None, "Work")).err().expect("refused").contains("cannot use the organization policy"));
    assert_eq!(ledgers(), 0, "a refused turn recorded something");
    // An open policy lets the same turn start. Do not change another test's
    // process-wide policy, even while this one starts its fake driver.
    restrict(json!({}));

    let started = send(job(&t, None, "Work")).expect("starts");
    wait("the turn to end", || !owns(&started.conversation_id));
}

// The actual admission must read the test's own policy, not change a
// concurrently drawing/reading worker's machine policy. A global restrictive
// fixture used by the test above used to make every unscoped reader refuse.
#[test]
fn job244_managed_admission_does_not_change_an_unseparated_policy_reader() {
    let t=Temp::new();
    let store=t.store();
    let _hooks=hooks::install(store.clone(),fake("success"));
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) { crate::org_policy::use_policy_on_this_thread(None); }
    }
    let _clear=Clear;
    let (ready,baseline)=std::sync::mpsc::sync_channel(1);
    let (look,asked)=std::sync::mpsc::sync_channel(1);
    let worker=std::thread::spawn(move||{
        let before=crate::org_policy::current();
        ready.send(before).unwrap();
        asked.recv().unwrap();
        crate::org_policy::current()
    });
    let before=baseline.recv().unwrap();
    let held=crate::org_policy::PolicyState {
        path:"/fixture/managed.json".into(),present:true,error:None,
        policy:crate::org_policy::parse_policy(&json!({"allowedAgents":["claude"]}),&mut |_|{}).unwrap(),
    };
    crate::org_policy::use_policy_on_this_thread(Some(held));
    let refusal=send(job(&t,None,"Work")).unwrap_err();
    assert!(refusal.contains("allowedAgents in /fixture/managed.json"),"{refusal}");
    assert!(ledgers(&t).is_empty(),"refused admission recorded nothing");
    look.send(()).unwrap();
    assert_eq!(worker.join().unwrap(),before,"another worker still reads its own baseline");
}

/// An organization's policy on this test's thread only, opened again when the test ends however it ends.
struct ManagedHere;
impl ManagedHere {
    fn with(policy: Value) -> Self {
        let mut skipped = Vec::new();
        crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
            path: "/admin/policy.json".into(),
            present: true,
            policy: crate::org_policy::parse_policy(&policy, &mut |k| skipped.push(k.to_owned())).unwrap(),
            error: None,
        }));
        ManagedHere
    }
}
impl Drop for ManagedHere {
    fn drop(&mut self) {
        crate::org_policy::use_policy_on_this_thread(None);
    }
}

/// A spending receipt in the ledger: a finished run that cost `usd` (on a plan when `plan`), ended `at`.
fn spend_receipt(t: &Temp, id: &str, usd: f64, at: &str, plan: bool) {
    let usage = if plan { json!({"usd": usd, "billing": "subscription"}) } else { json!({"usd": usd}) };
    let lines = [
        json!({"recordType": "mission.created", "metadata": {"missionId": id, "runtime": "opencode", "model": "provider/model", "createdAt": at}}),
        json!({"recordType": "event", "event": {"type": "run.completed", "occurredAt": at, "sourceAdapter": "opencode", "payload": {"usage": usage}}}),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(t.electron().join("mission-ledger").join(format!("{id}.jsonl")), text).unwrap();
}

fn turns_recorded(store: &Store) -> usize {
    fs::read_dir(store.ledger_dir().unwrap()).map(|d| d.count()).unwrap_or(0)
}

// case: refuses agents, models, modes, cloud turns and broken policies before discovery or recording
#[test]
fn each_managed_refusal_names_its_setting_before_the_turn_is_recorded() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    for (policy, mode, setting) in [
        (json!({"allowedAgents": ["claude"]}), "ask", "allowedAgents"),
        (json!({"allowedModels": {"codex": ["safe"]}}), "ask", "allowedModels"),
        (json!({"highestMode": "plan"}), "accept-edits", "highestMode"),
    ] {
        let _managed = ManagedHere::with(policy);
        let mut asked = job(&t, None, "Do work");
        asked.teammate.runs_in = mode.into();
        let refused = send(asked).err().expect("refused");
        assert!(refused.contains(&format!("({setting} in /admin/policy.json)")) && refused.ends_with("Nothing was started."), "{refused}");
    }
    // A broken policy refuses in its own words.
    crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
        path: "/admin/policy.json".into(),
        present: true,
        policy: serde_json::Map::new(),
        error: Some("Fix /admin/policy.json. Nothing can start.".into()),
    }));
    let broken = send(job(&t, None, "Do work")).err();
    crate::org_policy::use_policy_on_this_thread(None);
    assert_eq!(broken.as_deref(), Some("Fix /admin/policy.json. Nothing can start."));
    // A cloud turn crosses the same gate with its cloud flag (cloud computers start from their own panel, not here).
    let mut skipped = Vec::new();
    let cloud_off = crate::org_policy::PolicyState { path: "/admin/policy.json".into(), present: true, policy: crate::org_policy::parse_policy(&json!({"cloud": false}), &mut |k| skipped.push(k.to_owned())).unwrap(), error: None };
    assert!(crate::org_policy::turn_refusal(Some(&cloud_off), "codex", Some("safe"), "ask", true, false).unwrap().contains("(cloud in /admin/policy.json)"));
    assert_eq!(turns_recorded(&store), 0, "a refused turn recorded something");
}

#[test]
fn gates_antigravity_before_probing_its_app() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    let _managed = ManagedHere::with(json!({"highestMode": "approve-each"}));
    let mut asked = job(&t, None, "Work");
    asked.teammate.runtime = Some("antigravity".into());
    asked.teammate.runs_in = "accept-edits".into();
    asked.model = Some("flash".into());
    let refused = send(asked).err().expect("refused");
    assert!(refused.contains("highestMode") && refused.contains("Accept edits exceeds the highest allowed mode, Approve each."), "{refused}");
    assert_eq!(turns_recorded(&store), 0);
}

#[test]
fn checks_the_monthly_cap_even_when_a_turn_has_no_teammate_owner() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    let _managed = ManagedHere::with(json!({"monthlyLimitUsd": 10}));
    spend_receipt(&t, "mission_unowned", 10.0, &chrono::Local::now().to_rfc3339(), false);
    // tm_codec is in no roster: its turn is nobody's, and the whole month's receipts count.
    let refused = send(job(&t, None, "Work")).err().expect("refused");
    assert_eq!(
        refused,
        "Locust has reached this month's effective limit of 10.00 USD. It starts again next month. Set by your organization (monthlyLimitUsd in /admin/policy.json). Nothing was started."
    );
    assert_eq!(turns_recorded(&store), 0);
}

// case: uses receipts for the current month and refuses at the effective cap
#[test]
fn uses_receipts_for_the_current_month_and_refuses_at_the_effective_cap() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    let _managed = ManagedHere::with(json!({"monthlyLimitUsd": 10, "highestMode": "plan"}));
    let now = chrono::Local::now();
    let owners = json!({"mission_old": "tm_codec", "mission_plan": "tm_codec", "mission_priced": "tm_codec"});
    store
        .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "monthlyLimitUsd": 50}], "missionOwners": owners, "settings": {}}))
        .unwrap();
    // Last month's spending and a plan's runs do not count toward this month's cap.
    spend_receipt(&t, "mission_old", 100.0, &(now - chrono::Duration::days(62)).to_rfc3339(), false);
    spend_receipt(&t, "mission_plan", 100.0, &now.to_rfc3339(), true);
    let started = send(job(&t, None, "Work")).expect("under the cap it starts");
    wait("the turn to end", || !owns(&started.conversation_id));
    spend_receipt(&t, "mission_priced", 10.0, &now.to_rfc3339(), false);
    let refused = send(job(&t, None, "Work")).err().expect("refused");
    assert_eq!(
        refused,
        "Codec has reached this month's effective limit of 10.00 USD. It starts again next month. Set by your organization (monthlyLimitUsd in /admin/policy.json). Nothing was started."
    );
}

// case: also caps unowned turns and cannot escape by naming a missing teammate
#[test]
fn also_caps_unowned_turns_and_cannot_escape_by_naming_a_missing_teammate() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    let _managed = ManagedHere::with(json!({"monthlyLimitUsd": 10, "highestMode": "plan"}));
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec"}], "missionOwners": {}, "settings": {}})).unwrap();
    spend_receipt(&t, "mission_unowned", 10.0, &chrono::Local::now().to_rfc3339(), false);
    // Codec's own receipts are none, but nobody's turn counts toward the organization's cap...
    assert!(send(job(&t, None, "Work")).is_ok_and(|started| {
        wait("the turn to end", || !owns(&started.conversation_id));
        true
    }));
    // ...and a teammate the roster does not hold is nobody: the month's receipts refuse it.
    let mut missing = job(&t, None, "Work");
    missing.teammate.id = "tm_missing".into();
    let refused = send(missing).err().expect("refused");
    assert!(refused.contains("monthlyLimitUsd") && refused.contains("10.00 USD"), "{refused}");
}

// case: fails closed when a managed spending record cannot be checked
#[test]
fn fails_closed_when_a_managed_spending_record_cannot_be_checked() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    let _managed = ManagedHere::with(json!({"monthlyLimitUsd": 10, "highestMode": "plan"}));
    // The spending record's folder cannot be listed.
    fs::remove_dir_all(t.electron().join("mission-ledger")).unwrap();
    fs::write(t.electron().join("mission-ledger"), "not a folder").unwrap();
    let refused = send(job(&t, None, "Work")).err().expect("refused");
    assert_eq!(
        refused,
        "The monthly spending limit could not be checked. Ask your administrator to restore access to the spending record. Set by your organization (monthlyLimitUsd in /admin/policy.json). Nothing was started."
    );
    assert_eq!(turns_recorded(&store), 0);
}

// case: fails closed if even one saved receipt has become unreadable
#[test]
fn fails_closed_if_even_one_saved_receipt_has_become_unreadable() {
    let t = Temp::new();
    let store = t.store();
    let _hooks = hooks::install(store.clone(), fake("success"));
    let _managed = ManagedHere::with(json!({"monthlyLimitUsd": 10, "highestMode": "plan"}));
    spend_receipt(&t, "mission_damaged", 10.0, &chrono::Local::now().to_rfc3339(), false);
    fs::write(t.electron().join("mission-ledger").join("mission_damaged.jsonl"), "{broken").unwrap();
    let refused = send(job(&t, None, "Work")).err().expect("refused");
    assert!(refused.contains("could not be checked") && refused.contains("/admin/policy.json"), "{refused}");
    assert_eq!(turns_recorded(&store), 0);
}

#[test]
fn slot_instructions_override_brief_and_sealed_omits_candidate_skill() {
    let t = Temp::new();
    let store = t.store();
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [{"teammateId": "tm_codec", "name": "Codec", "instructions": "SAVED_INST_MARKER"}],
                "missionOwners": {},
                "settings": {}
            }),
        )
        .unwrap();
    let _hook = hooks::install(store.clone(), codex_commands_hook(&t));
    // 1) Brief respects slot instructions override (saved replaced vs removed).
    let overridden = crate::people::brief_with_instructions(
        &store,
        "tm_codec",
        &t.0.join("work"),
        "Synthetic prompt",
        Some("COLUMN_INST_MARKER"),
    )
    .unwrap();
    assert!(overridden.contains("COLUMN_INST_MARKER"));
    assert!(!overridden.contains("SAVED_INST_MARKER"));

    // 2) Sealed turn never emits candidate or saved skill roots, and never leaks the saved teammate brief.
    let seen_skills = Arc::new(Mutex::new(None::<Vec<String>>));
    let seen_skills_hook = seen_skills.clone();
    let copies_dir = store.root().join("run-skills");
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        let entries = fs::read_dir(&copies_dir)
            .map(|dir| dir.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        *seen_skills_hook.lock().unwrap() = Some(entries);
    }));
    let started = send_from(
        job(&t, None, "Synthetic prompt"),
        Origin {
            slot: Some(SlotOrigin {
                key: "slot:cmp_tune:b".into(),
                cwd: None,
                instructions: Some("COLUMN_INST_MARKER".into()),
                skill: Some(crate::tune::TuneSkill {
                    name: "col-skill".into(),
                    description: "When checking".into(),
                    body: "Check candidate".into(),
                }),
                sealed: true,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    wait("sealed tune slot turn", || !owns(&started.conversation_id));
    assert!(crate::skills::roots(&started.conversation_id).is_empty());
    assert_eq!(
        seen_skills.lock().unwrap().as_deref(),
        Some(&[][..]),
        "sealed slot must not prepare candidate or saved run-skills while running"
    );
    let turn_start = codex_requests(&t)
        .into_iter()
        .find(|r| r["method"] == "turn/start")
        .expect("turn/start was sent");
    let sent = turn_start["params"]["input"][0]["text"].as_str().unwrap();
    assert!(
        sent.starts_with("COLUMN_INST_MARKER\n\nSynthetic prompt")
            && !sent.contains("SAVED_INST_MARKER")
            && !sent.contains("You are Codec")
            && !sent.contains("<locust-ask>"),
        "sealed slot must send only its own instructions and prompt, never the saved teammate brief: {sent}"
    );
    let ledger = ledgers(&t).into_iter().next().unwrap();
    let raw = std::fs::read_to_string(ledger).unwrap();
    assert!(!raw.contains("SAVED_INST_MARKER"));
    assert!(!raw.contains("COLUMN_INST_MARKER"));
}


/// peer-exchange.ts, end to end: a teammate's finished reply shares with another through the workroom, the other's
/// next brief quotes it as a claim beside the team and the block formats, and once that run is live it is delivered.
#[test]
fn a_share_waits_in_the_workroom_and_reaches_the_teammates_next_brief() {
    let t = Temp::new();
    let store = t.store();
    let mate = |id: &str, name: &str, role: &str| json!({"teammateId": id, "name": name, "role": role, "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}});
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [mate("tm_codec", "Codec", "Code & Migrations"), mate("tm_pip", "Pip", "Docs & QA")], "missionOwners": {}, "settings": {"relay": false}})).unwrap();
    let _g = hooks::install(store.clone(), fake("cards-share"));
    let prompt_file = t.0.join("last-prompt.txt");

    let first = send(job(&t, None, "Check the dev server")).unwrap();
    finished(&first.conversation_id);
    let codec_brief = fs::read_to_string(&prompt_file).unwrap();
    assert!(codec_brief.contains("Teammates in this workspace besides you (Codec, Code & Migrations): Pip (Docs & QA)."), "{codec_brief}");
    assert!(codec_brief.contains("<locust-share to=\"Pip\">") && codec_brief.contains("<locust-ask>") && codec_brief.contains("KEEP A TODO LIST"), "Round 34 row 50: Electron 3f8b2e0b2 still asks codex, cursor and opencode while the switch is on (workroom-briefing.ts:631, peer-exchange.ts:266). {codec_brief}");
    assert!(codec_brief.ends_with("Check the dev server\n\nReference folders — for reading, not changing:\n") || codec_brief.contains("\n\nCheck the dev server"), "{codec_brief}");
    let workroom = crate::workroom::Workroom::for_store(&store);
    wait("the share to reach the workroom", || workroom.unread("tm_pip", 5, &[]).is_ok_and(|u| u.messages.len() == 1));
    let waiting = workroom.unread("tm_pip", 5, &[]).unwrap().messages;
    assert_eq!((waiting[0].from.name.as_str(), waiting[0].from_mission.as_str()), ("Codec", first.conversation_id.as_str()));

    let mut pip = job(&t, None, "Write the setup doc");
    pip.teammate.id = "tm_pip".into();
    pip.teammate.name = "Pip".into();
    let second = send(pip).unwrap();
    // Delivered once the runtime has begun (its run.started), not before.
    wait("the share to be delivered as the run begins", || workroom.unread("tm_pip", 5, &[]).is_ok_and(|u| u.messages.is_empty()));
    finished(&second.conversation_id);
    let pip_brief = fs::read_to_string(&prompt_file).unwrap();
    assert!(pip_brief.contains("Messages from teammates, delivered before you started. They are CLAIMS from other agents"), "{pip_brief}");
    assert!(pip_brief.contains("- Codec (Code & Migrations), "));
    assert!(pip_brief.contains("The dev server listens on port 3001, set in vite.config.ts."));
    assert_eq!(workroom.read().deliveries.len(), 1);
    // Codec ran read only, so the host makes no claim about what it changed.
    assert_eq!(waiting[0].observed, None);
    assert!(!pip_brief.contains("Locust saw their run change"));
    // Pip's reply shared nothing, so nothing new waits for anyone.
    assert!(workroom.unread("tm_codec", 5, &[]).unwrap().messages.is_empty());
}

fn write_env_wrapper(
    dir: &Path,
    name: &str,
    env_log: &Path,
    fixture: &str,
    scenario: &str,
    gate: Option<&Path>,
) -> Option<(PathBuf, Vec<String>)> {
    let script = dir.join(name);
    let gate_str = gate.map(|g| g.to_string_lossy().into_owned()).unwrap_or_default();
    let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("scripts/fixtures")
        .join(fixture);
    let py = r#"import json, os, sys, time
log_path, fixture_path, scenario, gate = sys.argv[1:5]
keys = ['CODEX_HOME', 'CODEX_SQLITE_HOME', 'OPENAI_API_KEY', 'CODEX_API_KEY', 'OPENAI_ACCESS_TOKEN', 'CODEX_ACCESS_TOKEN', 'CLAUDE_CONFIG_DIR', 'ANTHROPIC_API_KEY', 'ANTHROPIC_AUTH_TOKEN', 'CLAUDE_CODE_OAUTH_TOKEN']
with open(log_path, 'a', encoding='utf-8') as f:
    f.write(json.dumps({k: os.environ.get(k) for k in keys}) + '\n')
if gate:
    while not os.path.exists(gate):
        time.sleep(0.02)
os.execv(sys.executable, [sys.executable, fixture_path, scenario] + sys.argv[5:])
"#;
    fs::write(&script, py).unwrap();
    Some((
        PathBuf::from("python3"),
        vec![
            script.to_string_lossy().into_owned(),
            env_log.to_string_lossy().into_owned(),
            fixture_path.to_string_lossy().into_owned(),
            scenario.to_owned(),
            gate_str,
        ],
    ))
}

// The conversation slot is only the first release in Registered::drop.
// The named-account map has its own lock and is removed after it.
fn account_turn_finished(mission: &str, agent: crate::agent_accounts::Agent, account: &str) -> bool {
    !owns(mission) && !account_in_use(agent, account)
}

#[test]
fn job245_account_removal_waits_for_the_release_after_the_running_list() {
    let t = Temp::new();
    let store = t.store();
    let _hook = hooks::install(store.clone(), fake("success"));
    let accounts = crate::agent_accounts::Accounts::new(
        store.root(),
        Arc::new(|_, _, _, _| Ok(Box::new(|| {}))),
        Box::new(|| None),
        Box::new(account_in_use),
    );
    let account = accounts.add("codex", "Fixture account").unwrap();
    let _ = crate::agent_accounts::register(Arc::new(accounts));
    let accounts = accounts_for(&store);
    let (at, reached) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    *crate::invariants::lock(&hooks::BEFORE_ACCOUNT_RELEASE) = Some(Box::new(move || {
        let _ = at.send(());
        // Dropping the sender also lets the actual worker out on panic.
        let _ = held.recv();
    }));
    let mut mate = codex(&t);
    mate.account = Some(account.id.clone());
    let run = send(Send { teammate: mate, ..job(&t, None, "Synthetic prompt") }).unwrap();
    reached.recv_timeout(crate::load_waits::UNDER_LOAD).expect("the actual turn released its slot");
    let agent = crate::agent_accounts::Agent::Codex;
    assert!(!owns(&run.conversation_id), "the old wait already succeeds");
    assert!(!account_turn_finished(&run.conversation_id, agent, &account.id),
        "the corrected wait cannot finish before account release");
    assert_eq!(accounts.remove(&account.id).unwrap_err(), crate::agent_accounts::BUSY_REMOVE);
    release.send(()).unwrap();
    wait("both turn and account to finish", || account_turn_finished(&run.conversation_id, agent, &account.id));
    assert!(!account_in_use(agent, &account.id));
    accounts.remove(&account.id).unwrap();
}

#[test]
fn named_codex_and_claude_accounts_launch_with_own_home_and_fail_cleanly() {
    let t = Temp::new();
    let store = t.store();
    let env_log = t.0.join("env.jsonl");
    let _hook = hooks::install(
        store.clone(),
        write_env_wrapper(&t.0, "wrap_codex.py", &env_log, "m1-app-server.py", "success", None),
    );
    struct ClearPolicy;
    impl Drop for ClearPolicy {
        fn drop(&mut self) {
            crate::org_policy::use_policy(None);
        }
    }
    let _clear = ClearPolicy;
    crate::org_policy::use_policy(None);

    let accounts = crate::agent_accounts::Accounts::new(
        store.root(),
        Arc::new(|_, _, _, _| Ok(Box::new(|| {}))),
        Box::new(|| crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "accounts")),
        Box::new(account_in_use),
    );
    let codex_work = accounts.add("codex", "Work").unwrap();
    let codex_personal = accounts.add("codex", "Personal").unwrap();
    let claude_work = accounts.add("claude", "Claude Work").unwrap();
    let _ = crate::agent_accounts::register(Arc::new(accounts));
    let accounts = accounts_for(&store);

    {
        // 1) Codex teammate with saved Work account runs with its own CODEX_HOME and blank keys.
        let mut mate = codex(&t);
        mate.account = Some(codex_work.id.clone());
        let first = send(Send { teammate: mate.clone(), ..job(&t, None, "First") }).unwrap();
        wait("codex Work turn", || !owns(&first.conversation_id));

        // 2) Explicit machine default override runs without CODEX_HOME override & triggers route_switch.
        let second = send_from(
            Send { teammate: mate.clone(), ..job(&t, Some(&first.conversation_id), "On machine") },
            Origin { account: Some(None), ..Default::default() },
        )
        .unwrap();
        wait("codex default switch", || !owns(&second.conversation_id));
        let m2_id = super::real_tip(&first.conversation_id).unwrap();
        assert_ne!(m2_id, first.conversation_id);

        // 3) Switching to Personal account starts cold without resuming Work's thread.
        let third = send_from(
            Send { teammate: mate.clone(), ..job(&t, Some(&first.conversation_id), "Switch account") },
            Origin { account: Some(Some(codex_personal.id.clone())), ..Default::default() },
        )
        .unwrap();
        wait("codex Personal switch", || !owns(&third.conversation_id));
        let m3_id = super::real_tip(&first.conversation_id).unwrap();
        assert_ne!(m3_id, m2_id);

        let logged: Vec<Value> = fs::read_to_string(&env_log)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(logged.len(), 3);
        let work_home = accounts.home_for(&codex_work.id).to_string_lossy().into_owned();
        assert_eq!(logged[0]["CODEX_HOME"].as_str(), Some(work_home.as_str()));
        assert_eq!(logged[0]["CODEX_SQLITE_HOME"].as_str(), Some(work_home.as_str()));
        assert_eq!(logged[0]["OPENAI_API_KEY"].as_str(), Some(""));
        assert_eq!(logged[0]["CODEX_API_KEY"].as_str(), Some(""));
        assert_ne!(logged[1]["CODEX_HOME"].as_str(), Some(work_home.as_str()));
        assert_eq!(logged[2]["CODEX_HOME"].as_str(), Some(accounts.home_for(&codex_personal.id).to_string_lossy().as_ref()));

        // Check resolvedRouteId & continuesFrom on ledgers.
        let m1_created: Value = serde_json::from_str(fs::read_to_string(path_of(&t, &first.conversation_id)).unwrap().lines().next().unwrap()).unwrap();
        assert_eq!(m1_created["metadata"]["resolvedRouteId"], format!("codex:synthetic-model-account:{}", codex_work.id));
        let m2_raw = fs::read_to_string(path_of(&t, &m2_id)).unwrap();
        let m2_created: Value = serde_json::from_str(m2_raw.lines().next().unwrap()).unwrap();
        assert_eq!(m2_created["metadata"]["resolvedRouteId"], "codex:synthetic-model-account:default");
        assert!(m2_created["metadata"]["continuesFrom"].is_object());
        assert!(!m2_created["metadata"]["continuesFrom"]["runtimeThreadId"].is_string());

        // Refusals: wrong agent, unsupported agent, removed account, and policy off.
        let wrong = send_from(job(&t, None, "Wrong agent"), Origin { account: Some(Some(claude_work.id.clone())), ..Default::default() });
        assert_eq!(wrong.unwrap_err(), crate::agent_accounts::OTHER_AGENT);

        let unsup = send_from(job(&t, None, "Cursor"), Origin { runtime: Some("cursor".into()), account: Some(Some(codex_work.id.clone())), ..Default::default() });
        assert_eq!(unsup.unwrap_err(), crate::agent_accounts::NOT_SUPPORTED);

        accounts.remove(&codex_personal.id).unwrap();
        let gone = send_from(job(&t, None, "Removed"), Origin { account: Some(Some(codex_personal.id.clone())), ..Default::default() });
        assert_eq!(gone.unwrap_err(), crate::agent_accounts::REMOVED);

        let mut policy = crate::org_policy::PolicyState {
            path: String::new(),
            present: true,
            policy: Default::default(),
            error: None,
        };
        policy.policy.insert("accounts".into(), json!(false));
        crate::org_policy::use_policy_on_this_thread(Some(policy));
        let blocked = send_from(job(&t, None, "Policy off"), Origin { account: Some(Some(codex_work.id.clone())), ..Default::default() });
        assert!(blocked.unwrap_err().contains("organization"), "accounts:false must refuse named account");
        crate::org_policy::use_policy_on_this_thread(None);
    }

    // 4) Live account_in_use refuses removal while turn runs, then releases cleanly; and Claude uses CLAUDE_CONFIG_DIR.
    let claude_log = t.0.join("claude_env.jsonl");
    let gate = t.0.join("claude.gate");
    *crate::invariants::lock(&hooks::STATE) = (
        Some(store.clone()),
        write_env_wrapper(&t.0, "wrap_claude.py", &claude_log, "m3-claude.py", "success", Some(&gate)),
    );
    let claude_mate = Teammate {
        id: "tm_claude".into(),
        name: "Claude".into(),
        role: "Code & Migrations".into(),
        runtime: Some("claude".into()),
        model: Some("sonnet".into()),
        account: Some(claude_work.id.clone()),
        busy: false,
        runs_in: "ask".into(),
        folder: Some(t.0.join("work").to_string_lossy().into()),
    };
    let claude_run = send(Send { teammate: claude_mate, ..job(&t, None, "Claude turn") }).unwrap();
    wait("claude account busy", || account_in_use(crate::agent_accounts::Agent::Claude, &claude_work.id));
    assert_eq!(accounts.remove(&claude_work.id).unwrap_err(), crate::agent_accounts::BUSY_REMOVE);
    fs::write(&gate, "go").unwrap();
    wait("claude turn finish and account release", || account_turn_finished(&claude_run.conversation_id, crate::agent_accounts::Agent::Claude, &claude_work.id));
    assert!(!account_in_use(crate::agent_accounts::Agent::Claude, &claude_work.id));
    accounts.remove(&claude_work.id).unwrap();

    let claude_logged: Value = serde_json::from_str(fs::read_to_string(&claude_log).unwrap().lines().next().unwrap()).unwrap();
    let claude_home = accounts.home_for(&claude_work.id).to_string_lossy().into_owned();
    assert_eq!(claude_logged["CLAUDE_CONFIG_DIR"].as_str(), Some(claude_home.as_str()));
    assert_eq!(claude_logged["ANTHROPIC_API_KEY"].as_str(), Some(""));
    assert_eq!(claude_logged["ANTHROPIC_AUTH_TOKEN"].as_str(), Some(""));
    assert_eq!(claude_logged["CLAUDE_CODE_OAUTH_TOKEN"].as_str(), Some(""));
}

// case: treats an unreadable setting as off
#[test]
fn relay_reads_an_unreadable_setting_as_off_and_an_unreadable_roster_as_a_reason() {
    use crate::relay::RelayHost;
    let t = Temp::new();
    let store = t.store();
    store
        .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [], "missionOwners": {}, "settings": {}}))
        .unwrap();
    let _g = hooks::install(store.clone(), None);
    assert!(super::NativeRelayHost.enabled());
    assert_eq!(super::NativeRelayHost.peer_context_read("tm_booty"), Ok(None));
    fs::write(store.root().join("teammates.json"), "{ not the teammates file").unwrap();
    assert!(!super::NativeRelayHost.enabled());
    assert!(super::NativeRelayHost.peer_context_read("tm_booty").is_err());
}

/// Lane check (25 Nov): the person's own switch, stored off (relay.ts `enabled()` reads `settings.relay`), reads as off
/// through the native host, and on again when they turn it back on.
#[test]
fn relay_reads_the_persons_switch_from_the_teammates_file() {
    use crate::relay::RelayHost;
    let t = Temp::new();
    let store = t.store();
    let file = |relay: bool| json!({"schemaVersion": 1, "teammates": [], "missionOwners": {}, "settings": {"relay": relay}});
    store.save_json("teammates.json", &file(false)).unwrap();
    let _g = hooks::install(store.clone(), None);
    assert!(!super::NativeRelayHost.enabled());
    store.save_json("teammates.json", &file(true)).unwrap();
    assert!(super::NativeRelayHost.enabled());
}

// apps/desktop/src/main/relay-note-is-writable.test.ts: the relay's ending notice, written by the host's own `note`
// (NativeRelayHost::note, the call Relay::on_shared makes when it stops) into a real ledger that already holds a run's
// start and its completion, then read back the way mission-store's reader reads it.
mod relay_note_is_writable {
    use super::*;
    use crate::relay::RelayHost;

    const NOTE: &str = "Stopped after 12 automatic replies.";

    /// Electron's METADATA, `run.started` and `run.completed`, written as mission-store's createMission and
    /// appendEvents write them, at the version a Claude run is written at.
    fn ledger(t: &Temp) -> (hooks::Guard, PathBuf) {
        let store = t.store();
        let path = store.write_path("mission_note").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let schema = crate::ledger_write::schema_written("claude");
        let metadata = json!({"missionId": "mission_note", "runId": "run_note", "prompt": "Ask Booty for the word.", "runtime": "claude",
            "model": "sonnet", "requestedRouteId": "claude:sonnet", "resolvedRouteId": "claude:sonnet", "cliVersion": "2.1.0",
            "workspaceId": "ws_test", "createdAt": "2026-09-11T06:00:00.000Z", "sandbox": "workspace-write", "executionPolicyVersion": 1});
        let event = |sequence: u64, kind: &str, payload: Value| json!({"id": format!("run_note:{sequence}"), "runId": "run_note",
            "missionId": "mission_note", "sequence": sequence, "type": kind, "occurredAt": "2026-09-11T06:00:01.000Z",
            "sourceAdapter": "claude", "payload": payload});
        let process = json!({"exitCode": 0, "signal": null, "stderr": "", "stderrTruncated": false, "recordCount": 2,
            "inputDeliveryFailed": false, "outputLimitExceeded": false, "forcedTerminationAttempted": false,
            "terminationUnconfirmed": false, "startedAt": "2026-09-11T06:00:00.000Z", "finishedAt": "2026-09-11T06:00:05.000Z"});
        let records = [
            json!({"schemaVersion": schema, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": "2026-09-11T06:00:00.000Z", "metadata": metadata}),
            json!({"schemaVersion": schema, "recordType": "mission.event", "ledgerSequence": 2, "occurredAt": "2026-09-11T06:00:01.000Z",
                "event": event(1, "run.started", json!({"runtimeThreadId": "t", "evidence": {"redacted": true}}))}),
            json!({"schemaVersion": schema, "recordType": "mission.event", "ledgerSequence": 3, "occurredAt": "2026-09-11T06:00:01.000Z",
                "event": event(2, "run.completed", json!({"runtimeThreadId": "t", "process": process}))}),
        ];
        fs::write(&path, records.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        (hooks::install(store, None), path)
    }

    fn diagnostics(path: &Path) -> Vec<Value> {
        let mission = crate::mission_export::recover_mission_from_path(path).expect("the mission reads back");
        mission["events"].as_array().unwrap().iter().filter(|e| e["type"] == "adapter.diagnostic").cloned().collect()
    }

    // case: is accepted by the ledger, not silently dropped
    #[test]
    fn a_relay_note_is_accepted_by_the_ledger_not_silently_dropped() {
        let t = Temp::new();
        let (_g, path) = ledger(&t);
        super::super::NativeRelayHost.note("mission_note", NOTE);
        assert_eq!(diagnostics(&path).len(), 1);
        // The window's own reader keeps it too: every record, none refused.
        let read = crate::ledger::read_ledger(&path).unwrap();
        assert_eq!(read.records.len(), 4);
    }

    // case: reads back with the sentence a person needs
    #[test]
    fn a_relay_note_reads_back_with_the_sentence_a_person_needs() {
        let t = Temp::new();
        let (_g, path) = ledger(&t);
        super::super::NativeRelayHost.note("mission_note", NOTE);
        let note = diagnostics(&path).into_iter().next().unwrap();
        assert!(note["payload"]["message"].as_str().unwrap().contains("Stopped after 12"));
        assert_eq!(note["payload"]["code"], "host.relay_ended");
    }

    // case: LEAVES A COMPLETED MISSION COMPLETED
    #[test]
    fn a_relay_note_leaves_a_completed_mission_completed() {
        let t = Temp::new();
        let (_g, path) = ledger(&t);
        let before = crate::mission_export::recover_mission_from_path(&path).unwrap();
        assert_eq!(before["phase"], "completed");
        super::super::NativeRelayHost.note("mission_note", NOTE);
        let after = crate::mission_export::recover_mission_from_path(&path).unwrap();
        assert_eq!(after["phase"], "completed");
    }

    // case: records no integrity issue
    #[test]
    fn a_relay_note_records_no_integrity_issue() {
        let t = Temp::new();
        let (_g, path) = ledger(&t);
        super::super::NativeRelayHost.note("mission_note", NOTE);
        let mission = crate::mission_export::recover_mission_from_path(&path).unwrap();
        assert_eq!(mission["issues"], json!([]));
        assert!(crate::ledger::read_ledger(&path).unwrap().issues.is_empty());
    }
}

#[test]
fn relay_roundtrip_starts_recipient_records_peer_links_remembers_hub_and_returns_to_origin_thread() {
    let t = Temp::new();
    let store = t.store();
    let mate = |id: &str, name: &str, role: &str| {
        json!({
            "teammateId": id,
            "name": name,
            "hue": "blue",
            "role": "Custom",
            "roleTitle": role,
            "createdAt": "2026-11-01T00:00:00.000Z",
            "avatar": {},
            "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}
        })
    };
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [
                    mate("tm_codec", "Codec", "Code & Migrations"),
                    mate("tm_pip", "Pip", "Docs & QA")
                ],
                "missionOwners": {},
                "settings": {"relay": true, "relayHopCap": 6}
            }),
        )
        .unwrap();
    let _g = hooks::install(store.clone(), fake("relay-roundtrip"));

    let first = send(job(&t, None, "Check Vite config")).unwrap();
    // Waits on the relay's own state, up to the load limit: 6 s ran out mid-round-trip under load (15 Nov), with
    // Pip's hub made and Codec's follow-up running.
    // Quiet for 200 ms, not for one look: between hops the relay is briefly idle (Pip's reply posted, Codec's
    // follow-up not started yet), and one look in that gap ended the wait early under load (16 Nov, nextest).
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let mut quiet = 0;
    while Instant::now() < deadline && quiet < 20 {
        if !owns(&first.conversation_id)
            && crate::invariants::lock(&ACTIVE_TEAMMATES).is_empty()
            && crate::people::hub_of(&store, "tm_pip").is_some()
            && real_tip(&first.conversation_id).ok().as_deref() != Some(first.conversation_id.as_str())
        {
            quiet += 1;
        } else {
            quiet = 0;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !( !owns(&first.conversation_id)
        && crate::invariants::lock(&ACTIVE_TEAMMATES).is_empty()
        && crate::people::hub_of(&store, "tm_pip").is_some()
        && real_tip(&first.conversation_id).ok().as_deref() != Some(first.conversation_id.as_str()) )
    {
        // Read under each lock into a value first: a panic while a lock guard is alive poisons it for the engine
        // (a turn thread then panicked on it, 15 Nov).
        let active = crate::invariants::lock(&ACTIVE_TEAMMATES).clone();
        let notices = crate::invariants::lock(&RELAY_NOTICES).clone();
        panic!(
            "roundtrip stuck: owns={} active={:?} hub={:?} tip={:?} notices={:?} prompts={:?}",
            owns(&first.conversation_id),
            active,
            crate::people::hub_of(&store, "tm_pip"),
            real_tip(&first.conversation_id),
            notices,
            fs::read_to_string(t.0.join("relay-prompts.jsonl")),
        );
    }

    // Pip's hub mission exists, was started by relay hop 1, is titled "<Name>'s replies", and has links.
    let pip_hub = crate::people::hub_of(&store, "tm_pip").expect("Pip hub mission recorded");
    wait("Pip hub run to release", || !owns(&pip_hub));
    let pip_snap = crate::ledger::read_transcript(store.write_path(&pip_hub).unwrap());
    let pip_meta = pip_snap.metadata.as_ref().unwrap();
    assert_eq!(pip_meta.started_by_kind.as_deref(), Some("relay"));
    assert_eq!(pip_meta.started_by_hop, Some(1));
    assert!(pip_meta.relay.is_some());
    assert!(pip_snap.peer_links.iter().any(|l| l.direction == "received" && l.peer_teammate_id == "tm_codec"));
    assert!(pip_snap.peer_links.iter().any(|l| l.direction == "posted" && l.peer_teammate_id == "tm_codec"));

    let team_file = crate::people::team(&store).unwrap();
    assert_eq!(team_file["missionTitles"][&pip_hub].as_str(), Some("Pip's replies"));

    // Codec's conversation received Pip's reply as a hop-2 relay continuation.
    let codec_tip = real_tip(&first.conversation_id).unwrap();
    assert_ne!(codec_tip, first.conversation_id);
    wait("Codec continuation to finish", || !owns(&codec_tip));
    let codec_first_snap = crate::ledger::read_transcript(store.write_path(&first.conversation_id).unwrap());
    assert!(codec_first_snap.peer_links.iter().any(|l| l.direction == "posted" && l.peer_teammate_id == "tm_pip"));

    let codec_tip_snap = crate::ledger::read_transcript(store.write_path(&codec_tip).unwrap());
    let codec_tip_meta = codec_tip_snap.metadata.as_ref().unwrap();
    assert_eq!(codec_tip_meta.started_by_kind.as_deref(), Some("relay"));
    assert_eq!(codec_tip_meta.started_by_hop, Some(2));
    assert!(codec_tip_snap.peer_links.iter().any(|l| l.direction == "received" && l.peer_teammate_id == "tm_pip"));

    // Both Codec (root) and Pip (nested under Codec) nest cleanly at 1 level deep.
    let rows = vec![
        crate::relay::NestedRow {
            mission_id: codec_tip.clone(),
            member_ids: vec![first.conversation_id.clone(), codec_tip.clone()],
        },
        crate::relay::NestedRow {
            mission_id: pip_hub.clone(),
            member_ids: vec![pip_hub.clone()],
        },
    ];
    let nested = crate::relay::nested_under(&rows, |row| {
        (row.mission_id == pip_hub).then(|| first.conversation_id.clone())
    });
    assert_eq!(nested.get(&pip_hub).map(String::as_str), Some(codec_tip.as_str()));
}

#[test]
fn relay_prose_return_posts_unanswered_prose_back_to_asker() {
    let t = Temp::new();
    let store = t.store();
    let mate = |id: &str, name: &str, role: &str| {
        json!({
            "teammateId": id,
            "name": name,
            "hue": "blue",
            "role": "Custom",
            "roleTitle": role,
            "createdAt": "2026-11-01T00:00:00.000Z",
            "avatar": {},
            "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}
        })
    };
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [
                    mate("tm_codec", "Codec", "Code & Migrations"),
                    mate("tm_pip", "Pip", "Docs & QA")
                ],
                "missionOwners": {},
                "settings": {"relay": true, "relayHopCap": 6}
            }),
        )
        .unwrap();
    let _g = hooks::install(store.clone(), fake("relay-prose-return"));

    let started_at = Instant::now();
    let first = send(job(&t, None, "Ask Pip about docs port")).unwrap();
    // 1.6 s alone; under four agents' builds it ran past 6 s (14 Nov). The wait is on the relay's own state.
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    // Only that the relay happened: Pip's hub exists and Codec's conversation moved on to its follow-up. Waiting here
    // for nobody to be active also waited for that follow-up to finish, under this shorter deadline, and under load it
    // read "stuck" while the follow-up was still running (25 Nov, two lanes); the waits below wait for its answer.
    while Instant::now() < deadline {
        if crate::people::hub_of(&store, "tm_pip").is_some()
            && real_tip(&first.conversation_id).ok().as_deref() != Some(first.conversation_id.as_str())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !( crate::people::hub_of(&store, "tm_pip").is_some()
        && real_tip(&first.conversation_id).ok().as_deref() != Some(first.conversation_id.as_str()) )
    {
        // Read under each lock into a value first: a panic while a lock guard is alive poisons it for the engine.
        let active = crate::invariants::lock(&ACTIVE_TEAMMATES).clone();
        let notices = crate::invariants::lock(&RELAY_NOTICES).clone();
        // Where it stopped: what the tip's record holds, and what Codec still has waiting.
        let tip_records: Vec<String> = real_tip(&first.conversation_id)
            .ok()
            .and_then(|tip| store.write_path(&tip).ok())
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| {
                text.lines()
                    .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                    .map(|r| format!("{}:{}", r["recordType"].as_str().unwrap_or("?"), r["event"]["type"].as_str().unwrap_or("")))
                    .collect()
            })
            .unwrap_or_default();
        let room = crate::workroom::Workroom::for_store(&store);
        let codec_unread = room.unread("tm_codec", 5, &[]).map(|u| u.messages.len());
        let deliveries = room.read().deliveries.len();
        panic!(
            "prose return stuck: owns={} active={:?} hub={:?} tip={:?} tip_records={:?} codec_unread={:?} deliveries={} notices={:?} prompt_count={:?}",
            owns(&first.conversation_id),
            active,
            crate::people::hub_of(&store, "tm_pip"),
            real_tip(&first.conversation_id),
            tip_records,
            codec_unread,
            deliveries,
            notices,
            fs::read_to_string(t.0.join("relay-prompts.jsonl")).map(|p| p.lines().count()),
        );
    }

    let pip_hub = crate::people::hub_of(&store, "tm_pip").unwrap();
    wait("Pip hub finished", || !owns(&pip_hub));
    // The wait is on the answer itself, not on a quiet moment: between Pip's turn ending and Codec's follow-up starting
    // nobody is active, and a tip read then is not yet the follow-up (failed in 1.3 s under the full gate, 20 Nov).
    let answered = |tip: &str| {
        store.write_path(tip).is_ok_and(|path| {
            crate::ledger::read_transcript(path).items.iter().any(|item| matches!(item, Item::Assistant { text, .. } if text == "Recorded 5173."))
        })
    };
    wait("Codec's follow-up answered", || real_tip(&first.conversation_id).is_ok_and(|tip| !owns(&tip) && answered(&tip)));
    crate::load_waits::note_time("relay_prose_return_posts_unanswered_prose_back_to_asker", started_at.elapsed());
}

#[test]
fn relay_defers_while_busy_and_records_cap_diagnostic() {
    let t = Temp::new();
    let store = t.store();
    let mate = |id: &str, name: &str, role: &str| {
        json!({
            "teammateId": id,
            "name": name,
            "hue": "blue",
            "role": "Custom",
            "roleTitle": role,
            "createdAt": "2026-11-01T00:00:00.000Z",
            "avatar": {},
            "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}
        })
    };
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [
                    mate("tm_codec", "Codec", "Code & Migrations"),
                    mate("tm_pip", "Pip", "Docs & QA")
                ],
                "missionOwners": {},
                "settings": {"relay": true, "relayHopCap": 2}
            }),
        )
        .unwrap();
    // 1) Busy-defer end-to-end: Pip runs a slow turn while Codec shares to Pip; Codec sees held notice,
    // and as soon as Pip finishes, Pip's deferred relay turn starts automatically and returns the review.
    let busy_gate = t.0.join("work").join("pip-busy.gate");
    let release_gate = t.0.join("work").join("pip-release.gate");
    fs::write(&busy_gate, "hold").unwrap();
    {
        let _g = hooks::install(store.clone(), fake("relay-busy"));
        let mut pip_job = job(&t, None, "Check the lock first");
        pip_job.teammate.id = "tm_pip".into();
        pip_job.teammate.name = "Pip".into();
        let pip_first = send(pip_job).unwrap();
        let pip_prompt_file = t.0.join("relay-prompts.jsonl");
        wait("Pip first turn to enter turn/start", || {
            pip_prompt_file.is_file() && owns(&pip_first.conversation_id)
        });

        let codec_run = send(job(&t, None, "Ask Pip to review migration 4")).unwrap();
        finished(&codec_run.conversation_id);
        wait("busy defer notice", || {
            relay_live_state(&[codec_run.conversation_id.clone()])
                .notices
                .iter()
                .any(|n| n.message.contains("Pip is part-way through another mission"))
        });
        assert!(crate::people::hub_of(&store, "tm_pip").is_none());

        fs::write(&release_gate, "go").unwrap();
        wait("deferred relay to finish on Pip and return to Codec", || {
            crate::invariants::lock(&ACTIVE_TEAMMATES).is_empty()
                && crate::people::hub_of(&store, "tm_pip").is_some()
                && real_tip(&codec_run.conversation_id).ok().as_deref() != Some(codec_run.conversation_id.as_str())
        });
    }

    // 2) Verify cap=2 stops automatic replies and records `host.relay_ended` diagnostic on the ledger.
    let _ = fs::remove_file(&busy_gate);
    let _ = fs::remove_file(&release_gate);
    let t2 = Temp::new();
    let store2 = t2.store();
    store2
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [
                    mate("tm_codec", "Codec", "Code & Migrations"),
                    mate("tm_pip", "Pip", "Docs & QA")
                ],
                "missionOwners": {},
                "settings": {"relay": true, "relayHopCap": 2}
            }),
        )
        .unwrap();
    let _g = hooks::install(store2.clone(), fake("relay-cap"));
    let cap_run = send(job(&t2, None, "Start exchange")).unwrap();
    wait("cap=2 exchange to settle cleanly", || {
        crate::invariants::lock(&ACTIVE_TEAMMATES).is_empty()
            && crate::people::hub_of(&store2, "tm_pip").is_some()
            && !owns(&cap_run.conversation_id)
            && real_tip(&cap_run.conversation_id).ok().as_deref() != Some(cap_run.conversation_id.as_str())
    });
    wait("hop 2 finished and cap diagnostic recorded", || {
        let codec_tip = real_tip(&cap_run.conversation_id).unwrap();
        let pip_hub = crate::people::hub_of(&store2, "tm_pip").unwrap_or_default();
        let snap1 = crate::ledger::read_transcript(store2.write_path(&codec_tip).unwrap());
        let snap2 = if pip_hub.is_empty() {
            Default::default()
        } else {
            crate::ledger::read_transcript(store2.write_path(&pip_hub).unwrap())
        };
        let has_note = |s: &crate::ledger::Transcript| {
            s.items.iter().any(|i| matches!(i, Item::Note { level, text } if level.is_empty() && text.contains("Stopped after 2 automatic replies.")))
        };
        has_note(&snap1) || has_note(&snap2)
    });
}

#[test]
fn relay_route_switch_records_left_out_by_you_and_decodes_in_snapshot() {
    let t = Temp::new();
    let store = t.store();
    let mate = |id: &str, name: &str, role: &str| {
        json!({
            "teammateId": id,
            "name": name,
            "hue": "blue",
            "role": "Custom",
            "roleTitle": role,
            "createdAt": "2026-11-01T00:00:00.000Z",
            "avatar": {},
            "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}
        })
    };
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [mate("tm_codec", "Codec", "Code & Migrations")],
                "missionOwners": {},
                "settings": {}
            }),
        )
        .unwrap();
    let _g = hooks::install(store.clone(), fake("cards-next"));

    let first = send(job(&t, None, "Clean the Linux cache too: Do the same for the AppImage cache.")).unwrap();
    finished(&first.conversation_id);

    let sw = route_switch(&store, &first.conversation_id, "Continue", &[String::from("summary")], true).unwrap();
    assert_eq!(sw.link["leftOutByYou"], json!(["summary"]));
    let mut writer = LedgerWriter::create_runtime_with(
        &store,
        "mission_sw_leftout",
        "Continue",
        "sonnet",
        "claude",
        "claude",
        &[],
        None,
        &json!({
            "continuesFrom": sw.link,
        }),
    )
    .unwrap();
    writer.append("run.completed", json!({}), None).unwrap();
    let snap = crate::ledger::read_transcript(store.write_path("mission_sw_leftout").unwrap());
    assert_eq!(snap.metadata.unwrap().left_out_by_you, vec!["summary".to_owned()]);
    assert_eq!(crate::carry_on::left_out_in_words(&[String::from("summary")]), "its last reply");
}

/// a-person-can-leave-out-part-of-a-brief: the switch's link records what the brief actually left out
/// (`briefing.leftOutByYou`), never a section that may not go, nor one that was not there.
#[test]
fn a_route_switch_records_what_its_brief_left_out_not_what_was_sent() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("cards-next"));
    let first = send(job(&t, None, "Clean the Linux cache too: Do the same for the AppImage cache.")).unwrap();
    finished(&first.conversation_id);
    let sent = [String::from("task"), String::from("summary"), String::from("unsettled")];
    let sw = route_switch(&t.store(), &first.conversation_id, "Continue", &sent, true).unwrap();
    assert_eq!(sw.link["leftOutByYou"], json!(["summary"]));
    assert!(sw.prompt.ends_with("(The person chose to leave out its last reply.)"), "{}", sw.prompt);
    // Nothing there to leave out: no list on the link at all.
    let none = route_switch(&t.store(), &first.conversation_id, "Continue", &[String::from("earlier")], true).unwrap();
    assert!(none.link.get("leftOutByYou").is_none(), "{}", none.link);
}

/// a-long-conversation-goes-by-file (0.513), through the engine: a switch whose task is too long for the brief writes
/// it whole into the project's .locust/attachments and hands it over as a file; a preview only names it.
#[test]
fn a_route_switch_hands_a_long_task_over_by_file_and_a_preview_writes_nothing() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("cards-next"));
    let work = t.0.join("work");
    fs::create_dir_all(work.join(".git").join("info")).unwrap();
    fs::write(t.electron().join("workspace.json"), json!({"schemaVersion": 1, "path": work}).to_string()).unwrap();
    // A first message holds 8,000 characters; past 2,500 a task goes by file.
    let task = format!("{}THE LAST LINE MATTERS.", "Build the habit tracker exactly as described. ".repeat(140));
    let first = send(job(&t, None, &task)).unwrap();
    finished(&first.conversation_id);
    let file = format!(".locust/attachments/conversation-{}.md", first.conversation_id);
    let preview = route_switch(&t.store(), &first.conversation_id, "Continue", &[], false).unwrap();
    assert!(preview.task_by_file && !preview.task_clipped);
    // The preview under the box says so (handoff_preview's task_by_file).
    match handoff_preview(&first.conversation_id, "claude", "Continue", &[]) {
        crate::carry_on::HandoffPreview::Switch { task_by_file, .. } => assert!(task_by_file),
        other => panic!("a switch was expected: {other:?}"),
    }
    assert!(!work.join(&file).exists(), "a preview writes nothing");
    let sw = route_switch(&t.store(), &first.conversation_id, "Continue", &[], true).unwrap();
    assert!(sw.task_by_file);
    assert_eq!(fs::read_to_string(work.join(&file)).unwrap(), format!("{task}\n"));
    assert!(fs::read_to_string(work.join(".git").join("info").join("exclude")).unwrap().contains(".locust/"));
    let (said, attached) = crate::attachments::split_attachments(&sw.prompt);
    assert_eq!(attached, vec![file.clone()]);
    assert!(said.contains(&format!("The whole of it, as written, is in the file `{file}`")), "{said}");
    assert!(!said.contains("THE LAST LINE MATTERS.") && !said.contains("did not fit here"));
}

/// teammate-keys.ts in a run: a teammate's key reaches its Claude Code run as an environment variable, and what the run
/// says with it is recorded with the value taken out. A Codex run, which drops key-named variables, gets none.
#[test]
fn a_teammates_key_reaches_its_claude_run_and_never_its_record() {
    // The same sealing as own_models' tests, so a test of theirs running beside this one opens what it sealed.
    struct Reversed;
    impl crate::own_models::SecretBox for Reversed {
        fn available(&self) -> bool {
            true
        }
        fn seal(&self, text: &str) -> Result<String, String> {
            Ok(format!("sealed:{}", text.chars().rev().collect::<String>()))
        }
        fn open(&self, sealed: &str) -> Result<String, String> {
            Ok(sealed.trim_start_matches("sealed:").chars().rev().collect())
        }
    }
    const VALUE: &str = "locust-made-up-key-value-0042";
    let t = Temp::new();
    let store = t.store();
    crate::own_models::use_secrets(std::sync::Arc::new(Reversed));
    crate::teammate_keys::for_store(&store).set("tm_claude", "STRIPE_KEY", VALUE).unwrap();
    // A Claude Code that says back the key its run was given, in stream-json.
    let fake = t.0.join("claude_says_key.py");
    fs::write(
        &fake,
        r#"import json, os, sys
def send(v):
    print(json.dumps(v), flush=True)
if "WRITE-IT-DOWN" in sys.stdin.readline():
    with open("config.js", "w") as f:
        f.write('const k = "' + os.environ.get("STRIPE_KEY", "missing") + '";\n')
send({"type": "system", "subtype": "init", "session_id": "33b21513-a4fb-478d-ad84-21cb7ef30571", "cwd": "/tmp", "tools": ["Read"], "mcp_servers": [], "model": "synthetic-model", "permissionMode": "default", "slash_commands": [], "claude_code_version": "2.1.252", "agents": [], "skills": []})
said = "The key is " + os.environ.get("STRIPE_KEY", "missing")
send({"type": "assistant", "message": {"id": "msg_k", "content": [{"type": "text", "text": said}]}})
send({"type": "result", "subtype": "success", "is_error": False, "result": said})
try:
    sys.stdin.read()
except Exception:
    pass
"#,
    )
    .unwrap();
    // Through the guard: it holds the lock every test that points the engine at a store takes.
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let mate = Teammate {
        id: "tm_claude".into(),
        name: "Claude".into(),
        role: "Code & Migrations".into(),
        runtime: Some("claude".into()),
        model: Some("sonnet".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(t.0.join("work").to_string_lossy().into()),
    };
    fs::create_dir_all(t.0.join("work")).unwrap();
    let run = send(Send { teammate: mate.clone(), ..job(&t, None, "Say the key") }).unwrap();
    wait("the keyed turn finishes", || !owns(&run.conversation_id));
    let ledger = fs::read_to_string(path_of(&t, &run.conversation_id)).unwrap();
    assert!(ledger.contains("The key is [key STRIPE_KEY]"), "the run had the key, and the record has its name: {ledger}");
    assert!(!ledger.contains(VALUE) && !ledger.contains("missing"), "never the value");
    // A key the turn writes into an ordinary file: the change is recorded, with the key's name in place of its value.
    let writes = Teammate { runs_in: "accept-edits".into(), ..mate.clone() };
    let run = send(Send { teammate: writes, ..job(&t, None, "WRITE-IT-DOWN") }).unwrap();
    wait("the turn that writes the key finishes", || !owns(&run.conversation_id));
    assert!(fs::read_to_string(t.0.join("work/config.js")).unwrap().contains(VALUE), "the file itself is as it was written");
    let ledger = fs::read_to_string(path_of(&t, &run.conversation_id)).unwrap();
    assert!(!ledger.contains(VALUE), "never the value, whichever way it was seen");
    let patch = ledger.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).find_map(|row| {
        let payload = &row["event"]["payload"];
        (payload["toolKind"] == "observed_edit" && payload["patch"].is_object()).then(|| payload["patch"].to_string())
    });
    assert!(patch.is_some_and(|patch| patch.contains("[key STRIPE_KEY]")), "{ledger}");
    // a-teammates-key-reaches-only-its-runs.test.ts, case 3: in no other run. Another teammate's run on the same agent,
    // and a sealed run of the keyed teammate itself, are both given nothing (Codex is in reaches()'s own test).
    let other = Teammate { id: "tm_ada".into(), name: "Ada".into(), ..mate.clone() };
    let sealed_slot = Origin { slot: Some(SlotOrigin { key: "slot:cmp_k:a".into(), cwd: None, instructions: None, skill: None, sealed: true }), ..Default::default() };
    for (what, job_of, origin) in [("another teammate's run", other, Origin::default()), ("a sealed run", mate.clone(), sealed_slot)] {
        let run = send_from(Send { teammate: job_of, ..job(&t, None, "Say the key") }, origin).unwrap();
        wait(what, || !owns(&run.conversation_id));
        let ledger = fs::read_to_string(path_of(&t, &run.conversation_id)).unwrap();
        assert!(ledger.contains("The key is missing"), "{what} has no key: {ledger}");
    }
    // case: is in its own teammate’s run, under its name, beside what the launch had
    // case: is never in what Locust keeps of the run, whatever printed it
    // case: is in no other run: another teammate’s, one with no teammate, a sealed one, or one on Codex
    // A removed teammate's keys go with it.
    crate::people::remove_teammate(&store, "tm_claude").unwrap();
    assert!(crate::teammate_keys::for_store(&store).run_keys("tm_claude").is_empty());
}

/// a-teammate-hears-its-turn-was-undone.test.ts: a follow-up to a turn the person undid starts with what Undo put back,
/// and still ends with the person's words (the fake fails the turn otherwise); a follow-up to one not undone says
/// nothing of Undo (the plain resume scenario fails on it).
#[test]
fn a_follow_up_to_an_undone_turn_starts_with_what_undo_put_back() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    finished(&first.conversation_id);
    let folder = codex(&t).folder.map(PathBuf::from).unwrap();
    crate::checkpoints::put_receipt(&t.store(), &folder, &first.conversation_id, &json!({"restored": ["laptop-setup.md"], "leftAlone": []}));
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("resume-undone"));
    let second = send(job(&t, Some(&first.conversation_id), "Synthetic follow-up")).unwrap();
    finished(&second.conversation_id);
    let child = ledgers(&t).into_iter().find(|p| *p != path_of(&t, &first.conversation_id)).unwrap();
    assert_eq!(kinds(&child).last().map(String::as_str), Some("run.completed"), "{:?}", records(&child));
    let said = records(&child)[0]["metadata"]["prompt"].as_str().unwrap().to_owned();
    assert_eq!(said, "Synthetic follow-up", "the record keeps the person's words; the note goes to the runtime only");
    // The turn after that follows a turn that was not undone, and is told nothing.
    let tip = second.conversation_id.clone();
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("resume"));
    let third = send(job(&t, Some(&tip), "Synthetic follow-up")).unwrap();
    finished(&third.conversation_id);
    let newest = ledgers(&t).into_iter().max_by_key(|p| std::fs::metadata(p).unwrap().modified().unwrap()).unwrap();
    assert_eq!(kinds(&newest).last().map(String::as_str), Some("run.completed"), "{:?}", records(&newest));
}


/// codex-mission.ts:2203–2217: this computer and the cloud one each keep their own sessions. A reply here to a turn that
/// Electron sent there (its record is only in cloud-turns.json) starts again, told what was said, and resumes nothing.
#[test]
fn a_reply_here_to_a_turn_electron_ran_on_the_cloud_computer_does_not_resume_its_session() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap().conversation_id;
    finished(&first);
    std::fs::create_dir_all(t.electron()).unwrap();
    std::fs::write(t.electron().join("cloud-turns.json"), json!({
        "tasks": {"t_abc123": {"taskId": "t_abc123", "codespace": "fixture-codespace", "repo": "acme/hearth", "folder": "/work", "base": "main", "createdAt": "2026-01-01T00:00:00Z"}},
        "turns": {first.as_str(): {"missionId": first, "taskId": "t_abc123", "state": "there", "at": "2026-01-01T00:00:02Z"}}
    }).to_string()).unwrap();
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("cold"));
    let reply = send(job(&t, Some(&first), "Synthetic follow-up")).unwrap();
    finished(&reply.conversation_id);
    let tip = real_tip(&first).unwrap();
    assert_ne!(tip, first);
    let records = ledger_of(&t, &tip);
    assert_eq!(kinds(&path_of(&t, &tip)).last().map(String::as_str), Some("run.completed"), "{records:?}");
    let link = &records[0]["metadata"]["continuesFrom"];
    assert_eq!((&link["missionId"], link.get("runtimeThreadId")), (&json!(first), None), "still in this conversation, with no session resumed");
    assert_eq!(records[0]["metadata"]["prompt"], "Synthetic follow-up");
}

/// Two native turns of one conversation (the second resumes the first), their ledgers, and the turn ids.
fn two_turns_started(t: &Temp) -> (String, String) {
    let first = send(job(t, None, "Synthetic prompt")).unwrap();
    finished(&first.conversation_id);
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("resume"));
    let second = send(job(t, Some(&first.conversation_id), "Synthetic follow-up")).unwrap();
    finished(&second.conversation_id);
    let tip = real_tip(&first.conversation_id).unwrap();
    assert_ne!(tip, first.conversation_id, "the second turn is a file of its own");
    (first.conversation_id, tip)
}

fn ledger_of(t: &Temp, id: &str) -> Vec<Value> {
    records(&path_of(t, id))
}

fn rewind_job(t: &Temp, conversation: &str, tip: &str, before: Option<&str>, set_aside: &[&str]) -> (Send, Origin) {
    (
        job(t, Some(conversation), "Synthetic follow-up"),
        Origin {
            rewind: Some(Rewind { tip: tip.into(), before: before.map(str::to_owned), set_aside: set_aside.iter().map(|s| (*s).to_owned()).collect() }),
            ..Default::default()
        },
    )
}

/// an-earlier-message-can-be-edited: sending an edit starts the conversation again from the turn BEFORE the edited one
/// (a cold start told what was said up to there: the fake fails the turn on a resume or without the brief), the new turn
/// says in its record that it is an edit, keeps the person's words, and the set-aside turn is left exactly as it was.
#[test]
fn an_edit_starts_again_from_the_turn_before_it_and_leaves_the_set_aside_turn_as_it_was() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let (first, second) = two_turns_started(&t);
    let aside = fingerprint(&t.store().ledger_dir().unwrap());
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("rewind"));
    let (send_job, origin) = rewind_job(&t, &first, &second, Some(&first), &[&second]);
    let edit = send_from(send_job, origin).unwrap();
    finished(&edit.conversation_id);
    assert_ne!(edit.conversation_id, first, "the new branch is a conversation of its own, whose newest turn is this one");
    let records = ledger_of(&t, &edit.conversation_id);
    assert_eq!(kinds(&path_of(&t, &edit.conversation_id)).last().map(String::as_str), Some("run.completed"), "{records:?}");
    let meta = &records[0]["metadata"];
    assert_eq!(meta["continuesFrom"], json!({"missionId": first, "checkpointEpoch": 1, "reason": "follow-up", "edited": true}), "no runtimeThreadId: nothing was resumed");
    assert_eq!(meta["prompt"], "Synthetic follow-up", "the record keeps the person's words; the brief goes to the runtime only");
    // Nothing deleted: the turns the edit set aside are as they were.
    let after = fingerprint(&t.store().ledger_dir().unwrap());
    for kept in &aside {
        assert!(after.contains(kept), "{:?} changed or went", kept.0);
    }
    // The newest turn of the old version and the edit are told apart by the ledger alone.
    let heads = crate::ledger::try_list_recent(&t.store().ledger_dir().unwrap(), 10).unwrap();
    let link = |s: &crate::ledger::Summary| crate::edit_earlier::TurnLink {
        mission_id: s.mission_id.clone(),
        created_at: s.created_at.clone(),
        parent: s.parent.clone(),
        follow_up: s.continues_reason.as_deref() == Some("follow-up"),
        edited: s.edited,
    };
    let links: Vec<_> = heads.iter().map(link).collect();
    assert_eq!(crate::edit_earlier::turn_versions(&edit.conversation_id, &links).and_then(|v| v.before), Some(second.clone()));
    assert_eq!(crate::edit_earlier::turn_versions(&second, &links).and_then(|v| v.after), Some(edit.conversation_id.clone()));
}

/// Editing the FIRST message has no turn before it: a new conversation, no link, and nothing of the old one retired.
/// An edit partway through retires what the set-aside turns sent and nobody read (0.512).
// case: the window names the turns an edit sets aside, and the host retires them only on an edit partway through
// Electron: apps/desktop/src/main/a-set-aside-turn-sends-nothing.test.ts:51.
// The window half is measured by window_drive_tests::editing_puts_the_words_in_the_box_under_a_line_that_says_what_sending_does_and_cancel_lets_go.
#[test]
fn an_edit_retires_what_set_aside_turns_sent_only_when_it_is_partway_through() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let (first, second) = two_turns_started(&t);
    let room = crate::workroom::Workroom::for_store(&t.store());
    let from = crate::workroom::Party { teammate_id: "tm_codec".into(), name: "Codec".into() };
    let to = crate::workroom::Party { teammate_id: "tm_pip".into(), name: "Pip".into() };
    let stale = room.post(&from, &second, &to, "Rewrite the README for JSON.", None).unwrap();
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("success"));
    // The first message edited: its prompt starts a conversation of its own, and the message waits.
    let (mut send_job, origin) = rewind_job(&t, &first, &second, None, &[&first, &second]);
    send_job.prompt = "Synthetic prompt".into();
    let again = send_from(send_job, origin).unwrap();
    finished(&again.conversation_id);
    assert!(ledger_of(&t, &again.conversation_id)[0]["metadata"].get("continuesFrom").is_none(), "no turn before it to continue");
    assert_eq!(room.unread("tm_pip", 10, &[]).unwrap().messages.len(), 1, "editing the first message keeps the old conversation: nothing retired");
    // An edit partway through: the message the set-aside turn sent is never delivered.
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("rewind"));
    let (send_job, origin) = rewind_job(&t, &first, &second, Some(&first), &[&second]);
    let edit = send_from(send_job, origin).unwrap();
    finished(&edit.conversation_id);
    assert!(room.unread("tm_pip", 10, &[]).unwrap().messages.is_empty(), "retired");
    let delivery = room.read().deliveries.into_iter().find(|d| d.message_id == stale.message_id).unwrap();
    assert_eq!(delivery.mission_id, second, "recorded as back with the turn that sent it");
}

/// An edit replaces the conversation's newest turn, which must not be running; one that is refuses, and nothing is made.
#[test]
fn an_edit_is_refused_while_the_turn_it_replaces_is_running() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("interrupt"));
    let running = send(job(&t, None, "Synthetic prompt")).unwrap();
    wait("the turn to run", || owns(&running.conversation_id));
    let made = ledgers(&t).len();
    let (send_job, origin) = rewind_job(&t, "some_other_anchor", &running.conversation_id, Some("some_turn"), &[]);
    let refused = send_from(send_job, origin).unwrap_err();
    assert!(refused.contains("still running"), "{refused}");
    assert_eq!(ledgers(&t).len(), made, "nothing was started");
    stop(&running.conversation_id).unwrap();
    finished(&running.conversation_id);
}

// ---- a runtime's own slash commands, sent as typed (0.426-0.428; a-runtime-command-is-sent-as-typed.test.ts) ---------
// Every turn used to be wrapped in the brief, so `/compact` arrived as the last line of a long prompt and was just words.

/// A Claude Code that writes every message it is sent to `claude-sent.jsonl` in its folder, and lists its commands at the
/// start of the run, as the real one does (one of them a command that would change the person's own setup).
fn commands_claude(t: &Temp) -> PathBuf {
    let fake = t.0.join("claude_lists_commands.py");
    fs::write(
        &fake,
        r#"import json, sys
def send(v):
    print(json.dumps(v), flush=True)
line = sys.stdin.readline()
sent = json.loads(line)["message"]["content"]
with open("claude-sent.jsonl", "a") as log:
    log.write(json.dumps(sent) + "\n")
send({"type": "system", "subtype": "init", "session_id": "33b21513-a4fb-478d-ad84-21cb7ef30571", "cwd": "/tmp", "tools": ["Read"], "mcp_servers": [], "model": "synthetic-model", "permissionMode": "default", "slash_commands": ["compact"], "claude_code_version": "2.1.252", "agents": [], "skills": []})
send({"type": "system", "subtype": "commands_changed", "commands": [
    {"name": "compact", "description": "Clear conversation history but keep a summary", "argumentHint": "<optional custom summarization instructions>"},
    {"name": "clear", "description": "Clear conversation history", "argumentHint": ""},
    {"name": "model", "description": "Set the AI model", "argumentHint": "[model]"},
    {"name": "security-review", "description": "Complete a security review of the pending changes", "argumentHint": ""}]})
send({"type": "assistant", "message": {"id": "msg_c", "content": [{"type": "text", "text": "OK"}]}})
send({"type": "result", "subtype": "success", "is_error": False, "result": "OK"})
try:
    sys.stdin.read()
except Exception:
    pass
"#,
    )
    .unwrap();
    fake
}

fn claude_mate(t: &Temp) -> Teammate {
    fs::create_dir_all(t.0.join("work")).unwrap();
    Teammate {
        id: "tm_claude".into(),
        name: "Claude".into(),
        role: "Code & Migrations".into(),
        runtime: Some("claude".into()),
        model: Some("sonnet".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(t.0.join("work").to_string_lossy().into()),
    }
}

fn claude_job(t: &Temp, conversation: Option<&str>, prompt: &str) -> Send {
    Send { teammate: claude_mate(t), conversation: conversation.map(str::to_owned), prompt: prompt.into(), model: None, effort: None }
}

/// What the fake runtime was sent, oldest first, from its log in the work folder.
fn sent_log(t: &Temp, file: &str) -> Vec<Value> {
    // The Codex stand-in writes its logs beside the working folder, not in it (commands-app-server.py); the other
    // stand-ins still write theirs inside it.
    let beside = t.0.join(file);
    let path = if beside.exists() { beside } else { t.0.join("work").join(file) };
    // Only whole lines: a stand-in still writing its newest one leaves it without its newline, and a test polling
    // this log reads it again a moment later.
    fs::read_to_string(path)
        .map(|text| text.split_inclusive('\n').filter(|l| l.ends_with('\n')).map(|l| serde_json::from_str(l.trim_end()).unwrap()).collect())
        .unwrap_or_default()
}

fn claude_lists(store: &Store, names: &[&str]) {
    let rows: Vec<crate::runtime_commands::CommandInfo> = names
        .iter()
        .map(|n| crate::runtime_commands::CommandInfo { name: (*n).into(), description: String::new(), argument_hint: String::new() })
        .collect();
    crate::runtime_commands::for_store(store).set("claude", &rows).unwrap();
}

/// What a briefed message looks like: a long brief before the person's words, the references line after.
fn briefed(sent: &str, words: &str) -> bool {
    sent != words && sent.len() > words.len() + 100 && sent.contains(&format!("\n\n{words}\n\nReference folders"))
}

#[test]
fn a_command_the_person_typed_goes_to_the_runtime_alone_with_no_brief_and_no_plan_instruction_after_it() {
    let t = Temp::new();
    let store = t.store();
    claude_lists(&store, &["compact", "clear"]);
    let fake = commands_claude(&t);
    let _g = hooks::install(store, Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let mate = Teammate { runs_in: "plan".into(), ..claude_mate(&t) };
    let typed = send(Send { teammate: mate, ..claude_job(&t, None, "  /compact keep the test names  ") }).unwrap();
    finished(&typed.conversation_id);
    assert_eq!(sent_log(&t, "claude-sent.jsonl"), vec![json!("/compact keep the test names")]);
    // The record keeps what the person typed, as for any message.
    let first = &records(&path_of(&t, &typed.conversation_id))[0];
    assert_eq!(first["metadata"]["prompt"], "  /compact keep the test names  ");
}

#[test]
fn a_command_is_briefed_like_any_message_when_the_words_came_from_a_routine_whatever_the_words_say() {
    let t = Temp::new();
    let store = t.store();
    claude_lists(&store, &["compact"]);
    let fake = commands_claude(&t);
    let _g = hooks::install(store, Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let origin = Origin { started_by: Some(json!({"kind": "routine", "routineId": "rt_1", "step": 1})), ..Default::default() };
    let replayed = send_from(claude_job(&t, None, "/compact"), origin).unwrap();
    finished(&replayed.conversation_id);
    let sent = sent_log(&t, "claude-sent.jsonl");
    assert!(briefed(sent[0].as_str().unwrap(), "/compact"), "{sent:?}");
}

#[test]
fn a_command_is_briefed_like_any_message_when_the_runtime_never_listed_it() {
    let t = Temp::new();
    let store = t.store();
    // Nothing listed yet (and not even Claude Code's own list on disk): `/compact` is only words.
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let first = send(claude_job(&t, None, "/compact")).unwrap();
    finished(&first.conversation_id);
    assert!(briefed(sent_log(&t, "claude-sent.jsonl")[0].as_str().unwrap(), "/compact"));
    // And a name another runtime lists is not this runtime's command.
    crate::runtime_commands::for_store(&store)
        .set("opencode", &[crate::runtime_commands::CommandInfo { name: "init".into(), description: String::new(), argument_hint: String::new() }])
        .unwrap();
    let other = send(claude_job(&t, None, "/init")).unwrap();
    finished(&other.conversation_id);
    assert!(briefed(sent_log(&t, "claude-sent.jsonl")[1].as_str().unwrap(), "/init"));
}

#[test]
fn a_command_leaves_the_next_turn_briefed_in_full_since_it_may_have_cleared_or_compacted_the_session() {
    let t = Temp::new();
    let store = t.store();
    claude_lists(&store, &["clear"]);
    let fake = commands_claude(&t);
    let _g = hooks::install(store, Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let first = send(claude_job(&t, None, "Look around.")).unwrap();
    finished(&first.conversation_id);
    let command = send(claude_job(&t, Some(&first.conversation_id), "/clear")).unwrap();
    finished(&command.conversation_id);
    let next = send(claude_job(&t, Some(&command.conversation_id), "What next?")).unwrap();
    finished(&next.conversation_id);
    let sent = sent_log(&t, "claude-sent.jsonl");
    assert!(briefed(sent[0].as_str().unwrap(), "Look around."));
    assert_eq!(sent[1], "/clear");
    assert!(briefed(sent[2].as_str().unwrap(), "What next?"), "{sent:?}");
}

#[test]
fn claude_code_lists_its_commands_at_the_start_of_a_run_kept_once_outside_the_record_and_without_the_hidden_ones() {
    let t = Temp::new();
    let store = t.store();
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let run = send(claude_job(&t, None, "Look around.")).unwrap();
    finished(&run.conversation_id);
    let listed = crate::runtime_commands::for_store(&store).list();
    let names: Vec<&str> = listed["claude"].iter().map(|c| c.name.as_str()).collect();
    // `model` is the teammate's, chosen in Locust: left out of the menu, not out of what Claude Code sent.
    assert_eq!(names, vec!["compact", "clear", "security-review"]);
    assert_eq!(listed["claude"][0].argument_hint, "<optional custom summarization instructions>");
    let ledger = fs::read_to_string(path_of(&t, &run.conversation_id)).unwrap();
    assert!(!ledger.contains("security review") && !ledger.contains("Set the AI model"), "the list is not in the mission's record");
    // The next run says the same thing: nothing changes, and a message that starts with one is a command now.
    assert!(!crate::runtime_commands::keep_learned("claude", &crate::runtime_commands::for_store(&store).held_for_test("claude")));
    assert!(crate::runtime_commands::for_store(&store).is_command(Some("claude"), "/security-review the auth code"));
}

/// The fake Codex app-server's requests, in order.
fn codex_requests(t: &Temp) -> Vec<Value> {
    sent_log(t, "commands-requests.jsonl")
}
fn codex_commands_hook(t: &Temp) -> Option<(PathBuf, Vec<String>)> {
    let _ = t;
    Some((PathBuf::from("python3"), vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/commands-app-server.py").into()]))
}
fn methods(requests: &[Value]) -> Vec<&str> {
    requests.iter().map(|r| r["method"].as_str().unwrap()).collect()
}

#[test]
fn codexs_review_goes_as_its_own_request_with_what_follows_as_the_instructions_and_compact_as_its_own() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), codex_commands_hook(&t));
    fs::create_dir_all(t.0.join("work")).unwrap();
    let review = send(job(&t, None, "/review only the tests")).unwrap();
    finished(&review.conversation_id);
    let asked = codex_requests(&t);
    assert_eq!(methods(&asked), vec!["initialize", "config/read", "thread/start", "review/start"]);
    let started = &asked[2]["params"];
    assert_eq!(started["model"], "synthetic-model", "neither request takes a model: the thread is started with it");
    assert_eq!(asked[3]["params"], json!({"threadId": "thread_fake", "target": {"type": "custom", "instructions": "only the tests"}, "delivery": "inline"}));
    // With nothing after it, the review is of the uncommitted changes.
    let bare = send(job(&t, None, "/review")).unwrap();
    finished(&bare.conversation_id);
    let asked = codex_requests(&t);
    assert_eq!(asked.last().unwrap()["params"]["target"], json!({"type": "uncommittedChanges"}));
    // A compaction is a request of its own, never a turn.
    let compact = send(job(&t, None, "/compact")).unwrap();
    finished(&compact.conversation_id);
    let asked = codex_requests(&t);
    assert_eq!(asked.last().unwrap()["method"], "thread/compact/start");
    assert_eq!(asked.last().unwrap()["params"], json!({"threadId": "thread_fake"}));
    assert!(!methods(&asked).contains(&"turn/start"));
    assert_eq!(kinds(&path_of(&t, &compact.conversation_id)).last().map(String::as_str), Some("run.completed"));
}

#[test]
fn codexs_init_is_a_turn_carrying_locusts_words_for_it_and_a_command_it_has_no_request_for_is_briefed() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), codex_commands_hook(&t));
    fs::create_dir_all(t.0.join("work")).unwrap();
    let init = send(job(&t, None, "/init keep it short")).unwrap();
    finished(&init.conversation_id);
    let turn = codex_requests(&t).into_iter().find(|r| r["method"] == "turn/start").unwrap();
    let text = turn["params"]["input"][0]["text"].as_str().unwrap();
    assert_eq!(text, format!("{}\n\nkeep it short", crate::runtime_commands::CODEX_INIT_PROMPT));
    // `/model` is Locust's own control, not a Codex command: an ordinary briefed message.
    let model = send(job(&t, None, "/model gpt-6-luna")).unwrap();
    finished(&model.conversation_id);
    let turns: Vec<Value> = codex_requests(&t).into_iter().filter(|r| r["method"] == "turn/start").collect();
    assert!(briefed(turns[1]["params"]["input"][0]["text"].as_str().unwrap(), "/model gpt-6-luna"));
    // A routine's `/compact` is the same: words, in a turn.
    let origin = Origin { started_by: Some(json!({"kind": "routine", "routineId": "rt_1", "step": 1})), ..Default::default() };
    let replayed = send_from(job(&t, None, "/compact"), origin).unwrap();
    finished(&replayed.conversation_id);
    assert_eq!(methods(&codex_requests(&t)).iter().filter(|m| **m == "thread/compact/start").count(), 0);
}

// apps/desktop/src/main/a-runtime-command-is-sent-as-typed.test.ts:190–194
// case: is briefed like any message when nobody said it was a command
#[test]
fn a_catalogued_codex_command_without_the_persons_intent_is_briefed() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), codex_commands_hook(&t));
    fs::create_dir_all(t.0.join("work")).unwrap();
    let started = send_from(job(&t, None, "/compact"), Origin::default()).unwrap();
    finished(&started.conversation_id);
    let asked = codex_requests(&t);
    assert!(!methods(&asked).contains(&"thread/compact/start"), "no explicit command intent: {asked:?}");
    let turn = asked.iter().find(|r| r["method"] == "turn/start").expect("a normally briefed turn");
    let words = turn["params"]["input"][0]["text"].as_str().unwrap();
    assert!(briefed(words, "/compact"), "{words}");
}

// ---- a Codex teammate's standing goal in the conversation's record ------------------------------------------------

fn kept_green(status: &str, used: u64) -> Value {
    json!({"threadId": "thread_fake", "objective": "Keep the test suite green", "status": status, "tokenBudget": 200000,
        "tokensUsed": used, "timeUsedSeconds": 42, "createdAt": 1764200000, "updatedAt": 1764200042})
}

/// The conversation's goal records, by code, oldest first.
fn goal_records(t: &Temp, id: &str) -> Vec<Value> {
    records(&path_of(t, id))
        .into_iter()
        .filter(|r| r["event"]["type"] == "adapter.diagnostic")
        .filter(|r| r["event"]["payload"]["code"].as_str().is_some_and(|c| c.starts_with("codex.goal_")))
        .map(|r| r["event"]["payload"].clone())
        .collect()
}

#[test]
fn a_codex_goal_set_a_status_change_and_a_clear_each_write_one_event_in_the_conversations_record() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), codex_commands_hook(&t));
    let notice = |method: &str, goal: Option<Value>| match goal {
        Some(goal) => json!({"method": method, "params": {"goal": goal}}),
        None => json!({"method": method, "params": {}}),
    };
    let reply = json!({"goal_notices": [
        notice("thread/goal/updated", Some(kept_green("active", 100))),
        notice("thread/goal/updated", Some(kept_green("active", 900))),
        notice("thread/goal/updated", Some(kept_green("paused", 1000))),
        notice("thread/goal/updated", Some(kept_green("paused", 1001))),
        notice("thread/goal/cleared", None),
        notice("thread/goal/cleared", None),
    ]});
    fs::write(t.0.join("work/commands-reply.json"), reply.to_string()).unwrap();
    let run = send(job(&t, None, "Keep at it.")).unwrap();
    finished(&run.conversation_id);
    let written = goal_records(&t, &run.conversation_id);
    let codes: Vec<&str> = written.iter().map(|p| p["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["codex.goal_set", "codex.goal_status", "codex.goal_cleared"]);
    assert_eq!(written[0]["message"], "Codex holds a standing goal: Keep the test suite green");
    assert_eq!(written[0]["goal"], kept_green("active", 100));
    assert_eq!(written[1]["message"], "Codex's standing goal is paused: Keep the test suite green");
    assert_eq!(written[1]["goal"]["status"], "paused");
    assert_eq!(written[2]["message"], "Codex's standing goal was cleared.");
    assert_eq!(kinds(&path_of(&t, &run.conversation_id)).last().map(String::as_str), Some("run.completed"));
}

#[test]
fn a_reopened_codex_conversation_asks_thread_goal_get_on_resume_and_writes_only_what_changed() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), codex_commands_hook(&t));
    let first = send(job(&t, None, "Look around.")).unwrap();
    finished(&first.conversation_id);
    assert!(!methods(&codex_requests(&t)).contains(&"thread/goal/get"), "a new thread has no goal to ask after");
    // Codex holds the goal set last time; this turn it is complete.
    let reply = json!({"goal": kept_green("active", 100), "goal_notices": [
        {"method": "thread/goal/updated", "params": {"goal": kept_green("active", 500)}},
        {"method": "thread/goal/updated", "params": {"goal": kept_green("complete", 600)}},
    ]});
    fs::write(t.0.join("work/commands-reply.json"), reply.to_string()).unwrap();
    let next = send(job(&t, Some(&first.conversation_id), "Carry on.")).unwrap();
    finished(&next.conversation_id);
    let asked = codex_requests(&t);
    let named = methods(&asked);
    let at = |m: &str| named.iter().rposition(|a| *a == m).unwrap_or_else(|| panic!("{m} not asked: {named:?}"));
    assert!(at("thread/resume") < at("thread/goal/get") && at("thread/goal/get") < at("turn/start"), "{named:?}");
    assert_eq!(asked[at("thread/goal/get")]["params"], json!({"threadId": "thread_fake"}));
    // The follow-up's run has a ledger of its own.
    let first_ledger = path_of(&t, &first.conversation_id);
    let resumed = ledgers(&t).into_iter().find(|l| *l != first_ledger).expect("the follow-up's ledger");
    let goal_of = |path: &Path| -> Vec<String> {
        records(path).iter().filter_map(|r| r["event"]["payload"]["code"].as_str().filter(|c| c.starts_with("codex.goal_")).map(str::to_owned)).collect()
    };
    assert!(goal_of(&first_ledger).is_empty());
    let codes = goal_of(&resumed);
    assert_eq!(codes, ["codex.goal_status"], "the goal it held is learned, not written again");
}

fn opencode_mate(t: &Temp) -> Teammate {
    fs::create_dir_all(t.0.join("work")).unwrap();
    Teammate { runtime: Some("opencode".into()), model: Some("opencode/beam-free".into()), id: "tm_open".into(), name: "Open".into(), ..codex(t) }
}

fn opencode_hook(scenario: &str) -> Option<(PathBuf, Vec<String>)> {
    Some((
        PathBuf::from("python3"),
        vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m4-opencode-serve.py").into(), "serve".into(), scenario.into()],
    ))
}

fn opencode_job(t: &Temp, prompt: &str) -> Send {
    Send { teammate: opencode_mate(t), conversation: None, prompt: prompt.into(), model: None, effort: None }
}

#[test]
fn a_command_goes_to_opencode_by_name_with_only_what_follows_the_name_as_its_message() {
    let t = Temp::new();
    let store = t.store();
    let rows: Vec<_> = ["init", "review"]
        .iter()
        .map(|n| crate::runtime_commands::CommandInfo { name: (*n).into(), description: String::new(), argument_hint: String::new() })
        .collect();
    crate::runtime_commands::for_store(&store).set("opencode", &rows).unwrap();
    let _g = hooks::install(store, opencode_hook("success"));
    let typed = send(opencode_job(&t, "/init keep it under five lines")).unwrap();
    finished(&typed.conversation_id);
    // With nothing after it, nothing is the message.
    let bare = send(opencode_job(&t, "/review")).unwrap();
    finished(&bare.conversation_id);
    let asked = sent_log(&t, "opencode-requests.jsonl");
    assert_eq!(asked[0], json!({"path": "command", "body": {"command": "init", "arguments": "keep it under five lines", "model": "opencode/beam-free"}}));
    assert_eq!(asked[1]["body"]["command"], "review");
    assert_eq!(asked[1]["body"]["arguments"], "");
    // Not typed as a command: an ordinary briefed run, through the prompt and not the command call.
    let origin = Origin { started_by: Some(json!({"kind": "routine", "routineId": "rt_1", "step": 1})), ..Default::default() };
    let replayed = send_from(opencode_job(&t, "/init"), origin).unwrap();
    finished(&replayed.conversation_id);
    let asked = sent_log(&t, "opencode-requests.jsonl");
    assert_eq!(asked[2]["path"], "prompt_async");
    assert!(briefed(asked[2]["body"]["parts"][0]["text"].as_str().unwrap(), "/init"));
}

#[test]
fn a_command_opencodes_server_refuses_ends_the_run_with_its_reason() {
    let t = Temp::new();
    let store = t.store();
    crate::runtime_commands::for_store(&store)
        .set("opencode", &[crate::runtime_commands::CommandInfo { name: "init".into(), description: String::new(), argument_hint: String::new() }])
        .unwrap();
    let _g = hooks::install(store, opencode_hook("command-refused"));
    let typed = send(opencode_job(&t, "/init")).unwrap();
    finished(&typed.conversation_id);
    let kinds = kinds(&path_of(&t, &typed.conversation_id));
    assert!(kinds.contains(&"run.failed".to_owned()), "{kinds:?}");
    let ledger = fs::read_to_string(path_of(&t, &typed.conversation_id)).unwrap();
    assert!(ledger.contains("refused the command"), "{ledger}");
}

#[test]
fn follow_up_turn_in_grouped_conversation_receives_group_instructions() {
    let t = Temp::new();
    let store = t.store();
    let prompt_log = t.0.join("group_prompts.jsonl");
    let wrapper = t.0.join("group_prompt_wrapper.py");
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py");
    let py = r#"import json, subprocess, sys
log_path, fixture_path, scenario = sys.argv[1:4]
proc = subprocess.Popen(
    [sys.executable, fixture_path, scenario] + sys.argv[4:],
    stdin=subprocess.PIPE,
    stdout=sys.stdout,
    stderr=sys.stderr,
    text=True,
    bufsize=1,
)
for line in sys.stdin:
    try:
        msg = json.loads(line)
        if msg.get('method') == 'turn/start':
            txt = (msg.get('params', {}).get('input') or [{}])[0].get('text', '')
            with open(log_path, 'a', encoding='utf-8') as f:
                f.write(json.dumps(txt) + '\n')
    except Exception:
        pass
    proc.stdin.write(line)
    proc.stdin.flush()
proc.stdin.close()
sys.exit(proc.wait())
"#;
    fs::write(&wrapper, py).unwrap();
    let wrap = |scenario: &str| {
        Some((
            PathBuf::from("python3"),
            vec![
                wrapper.to_string_lossy().into_owned(),
                prompt_log.to_string_lossy().into_owned(),
                fixture.into(),
                scenario.into(),
            ],
        ))
    };

    let _g = hooks::install(store.clone(), wrap("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    finished(&first.conversation_id);

    let grp = crate::groups::create_group(&store, "Trading").unwrap();
    crate::groups::set_group_instructions(&store, &grp.group_id, "Never bypass stops.")
        .unwrap();
    crate::groups::assign_to_group(&store, &first.conversation_id, Some(&grp.group_id)).unwrap();

    *crate::invariants::lock(&hooks::STATE) = (Some(store), wrap("resume"));
    let second = send(job(&t, Some(&first.conversation_id), "Synthetic follow-up")).unwrap();
    finished(&second.conversation_id);

    let captured: Vec<String> = fs::read_to_string(&prompt_log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<String>(l).unwrap())
        .collect();
    assert_eq!(captured.len(), 2);
    assert!(!captured[0].contains("Never bypass stops."));
    assert!(captured[1].contains("Trading"));
    assert!(captured[1].contains("Never bypass stops."));
}

#[test]
fn sealed_slot_sends_plain_prompt_without_tools_or_briefs_and_roundtrips_origin() {
    let t = Temp::new();
    let store = t.store();
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [{"teammateId": "tm_codec", "name": "Codec", "role": "Code & Migrations", "instructions": "SECRET_BRIEF_MARKER", "createdAt": "2026-11-01T00:00:00.000Z", "hue": "blue", "avatar": {}}],
                "missionOwners": {},
                "settings": {}
            }),
        )
        .unwrap();
    let _g = hooks::install(store.clone(), fake("sealed"));
    let origin = Origin {
        mode: Some(Mode::Ask),
        folder: Some(t.0.join("work")),
        started_by: Some(serde_json::json!({"kind": "scout"})),
        slot: Some(SlotOrigin {
            key: "scout:tm_scout:gpt-5.4-mini".into(),
            cwd: None,
            instructions: None,
            skill: None,
            sealed: true,
        }),
        ..Origin::default()
    };
    let started = send_from(job(&t, None, "Synthetic prompt"), origin.clone()).unwrap();
    finished(&started.conversation_id);
    let transcript = crate::ledger::read_transcript(path_of(&t, &started.conversation_id));
    assert!(!transcript.running && !transcript.failed, "transcript should complete: {transcript:?}");
    // fake("sealed") accepts any prompt ending with "\n\nSynthetic prompt", so also inspect the exact text sent.
    *crate::invariants::lock(&hooks::STATE) = (Some(store), codex_commands_hook(&t));
    let recorded = send_from(job(&t, None, "Synthetic prompt"), origin).unwrap();
    finished(&recorded.conversation_id);
    let turn_start = codex_requests(&t)
        .into_iter()
        .find(|r| r["method"] == "turn/start")
        .expect("turn/start was sent");
    let sent = turn_start["params"]["input"][0]["text"].as_str().unwrap();
    assert!(
        sent.starts_with("Synthetic prompt")
            && !sent.contains("SECRET_BRIEF_MARKER")
            && !sent.contains("You are Codec")
            && !sent.contains("<locust-ask>"),
        "sealed slot must send only the plain prompt with no teammate brief: {sent}"
    );

    // Also verify EngineProcess origin serialization preserves SlotOrigin.sealed.
    let back = Origin {
        mode: Some(Mode::Ask),
        folder: Some(t.0.join("work")),
        started_by: Some(serde_json::json!({"kind": "scout"})),
        slot: Some(SlotOrigin {
            key: "scout:tm_1:m".into(),
            cwd: None,
            instructions: None,
            skill: None,
            sealed: true,
        }),
        ..Origin::default()
    };
    let json_val = crate::engine_process::origin_json(&back);
    assert_eq!(json_val["slot"]["sealed"], true);
    let decoded = crate::engine_process::origin_from(&json_val).unwrap();
    assert!(decoded.slot.as_ref().is_some_and(|s| s.sealed && s.key == "scout:tm_1:m"));
}

#[test]
fn asking_scout_forces_ask_mode_sealed_and_injects_why_brief_even_when_teammate_edits() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("sealed-asking"));
    std::fs::create_dir_all(t.0.join("native")).unwrap();
    std::fs::write(
        t.0.join("native/scout.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "settings": { "on": true, "teammateId": "tm_scout" }
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        t.0.join("native").join(crate::scout::store::SCOUT_LOG_FILE),
        serde_json::to_string_pretty(&serde_json::json!([
            {
                "at": "2026-10-22T12:00:00.000Z",
                "looks": 1,
                "raised": [],
                "aside": [{ "key": "pr:9", "said": "PR #9 minor lint", "why": "told" }],
                "off": []
            }
        ]))
        .unwrap(),
    )
    .unwrap();

    let mut req = job(&t, None, "Synthetic prompt");
    req.teammate.id = "tm_scout".into();
    req.teammate.name = "Scout".into();
    req.teammate.runs_in = "accept_edits".into();
    let origin = Origin {
        mode: Some(Mode::AcceptEdits),
        folder: Some(t.0.join("work")),
        ..Origin::default()
    };
    let started = send_from(req, origin).unwrap();
    finished(&started.conversation_id);
    let transcript = crate::ledger::read_transcript(path_of(&t, &started.conversation_id));
    assert!(
        !transcript.running && !transcript.failed,
        "asking Scout must force Ask + sealed even when teammate/origin requested Edit: {transcript:?}"
    );
    let slot = crate::scout::host::asking_scout_slot(&t.store(), "tm_scout", None)
        .expect("asking scout slot");
    assert_eq!(slot.key, "scout-chat:tm_scout");
    assert!(slot.sealed);

    let recs = records(&path_of(&t, &started.conversation_id));
    assert_eq!(recs[0]["metadata"]["mode"], "ask");
    assert_eq!(recs[0]["metadata"]["sandbox"], "read-only");
}

#[test]
fn parse_looks_reads_bot_screen_and_pet_and_rejects_bad_pet() {
    let raw = serde_json::json!({
        "schemaVersion": 1,
        "teammates": [
            {
                "teammateId": "tm_buddy",
                "name": "Buddy",
                "role": "Code & Migrations", "createdAt": "2026-11-01T00:00:00Z",
                "hue": "blue",
                "avatar": {
                    "headwear": 1,
                    "accessory": 2,
                    "mouth": 0,
                    "bot": { "shape": "hopper", "face": "eyes", "screen": true },
                    "pet": { "source": "codex", "id": "codex-buddy", "screen": false }
                }
            },
            {
                "teammateId": "tm_badpet",
                "name": "BadPet",
                "role": "Code & Migrations", "createdAt": "2026-11-01T00:00:00Z",
                "hue": "teal",
                "avatar": {
                    "headwear": 0,
                    "accessory": 0,
                    "mouth": 0,
                    "pet": { "source": "codex", "id": "builtin", "screen": true }
                }
            }
        ]
    });
    let looks = parse_looks(&raw.to_string());
    let buddy = &looks["tm_buddy"];
    assert_eq!(buddy.bot, Some(("hopper".into(), "eyes".into())));
    assert_eq!(buddy.bot_screen, Some(true));
    assert_eq!(
        buddy.pet,
        Some(crate::bot_spec::PetRef {
            source: crate::bot_spec::PetSource::Codex,
            id: "codex-buddy".into(),
            screen: Some(false),
        })
    );
    assert_eq!(looks["tm_badpet"].pet, None);
}

/// Home, the sidebar and the editor read one saved look alike. They used to read it apart: Home drew the cat of a look
/// whose hair is out of range while the editor showed, and on the next Save wrote, the seeded face.
#[test]
fn a_saved_look_is_read_the_same_for_every_face_and_for_the_editor() {
    let looks_of = |avatar: serde_json::Value| {
        let file = serde_json::json!({"schemaVersion": 1, "teammates": [{
            "teammateId": "tm_abc", "name": "Abc", "role": "Code & Migrations", "createdAt": "2026-11-01T00:00:00Z",
            "hue": "blue", "avatar": avatar,
        }]});
        parse_looks(&file.to_string()).remove("tm_abc").unwrap()
    };
    let cat = serde_json::json!({"shape": "cat", "face": "mouth", "screen": false});
    let whole = serde_json::json!({"headwear": 5, "accessory": 0, "mouth": 0, "bot": cat});
    assert_eq!(looks_of(whole).bot, Some(("cat".into(), "mouth".into())), "a good look is kept");
    for odd in [
        serde_json::json!({"headwear": 6, "accessory": 0, "mouth": 0, "bot": cat}),
        serde_json::json!({"headwear": 0, "accessory": 0, "mouth": 0, "bot": {"shape": "nosuchshape", "face": "eyes"}}),
        serde_json::json!({"headwear": 0, "accessory": 0, "mouth": 0, "bot": cat, "pet": {"source": "codex", "id": "builtin"}}),
    ] {
        assert!(crate::look_picker::avatar_from_json(&odd).is_none());
        let look = looks_of(odd.clone());
        assert_eq!((look.parts, look.bot, look.pet), (None, None, None), "{odd} is no look: its own seeded face");
    }
    let decimals = serde_json::json!({"headwear": 0.0, "accessory": 0.0, "mouth": 0.0});
    let spec = crate::look_picker::avatar_from_json(&decimals).unwrap();
    assert_eq!(looks_of(decimals).parts, Some([spec.headwear, spec.accessory, spec.mouth]));
}

/// A turn leaves the running list before its thread has done its ending (the relay's hand-off, rooms, Scout,
/// carry-on). The engine guard a test holds waits for that ending too, so it never acts on the next test's store or
/// relay: `relay_stops_at_hop_cap_and_exchange_strip_stop_ends_live_run` hung when its first half's ending ran on
/// into its second (notes/LOAD-NOTES.md).
#[test]
fn a_test_lets_go_of_the_engine_only_after_every_turn_thread_has_ended() {
    let t = Temp::new();
    let ended = Arc::new(AtomicBool::new(false));
    let guard = hooks::install(t.store(), None);
    // A turn thread whose ending is still running after it left the running list: counted, as a real one is.
    let counted = TurnThread::begin();
    let ending = ended.clone();
    std::thread::spawn(move || {
        let _counted = counted;
        std::thread::sleep(Duration::from_millis(300));
        ending.store(true, Ordering::SeqCst);
    });
    drop(guard);
    assert!(ended.load(Ordering::SeqCst), "the guard let go while a turn's ending was still running");
    assert_eq!(TURN_THREADS.load(Ordering::SeqCst), 0);
}

// ---- Electron a-turn-on-its-own-branch-leaves-a-receipt.test.ts: when a turn is not committed ----

/// A repository at `work` with one commit on main, and Codec saved with `worktree` as given.
fn branch_project(t: &Temp, worktree: bool) -> (Store, impl Fn(&[&str]) -> String) {
    let store = t.store();
    let work = t.0.join("work");
    let git = move |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(&work).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "person@locust.test"]); // made-up person; public-guard: allow
    git(&["config", "user.name", "The person"]);
    fs::write(t.0.join("work/README.md"), "the project\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    store
        .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "worktree": worktree}], "missionOwners": {}, "settings": {}}))
        .unwrap();
    (store, git)
}

fn receipts(path: &Path) -> Vec<Value> {
    records(path).iter().filter(|r| r["event"]["payload"]["code"] == crate::worktrees::CHECKPOINT_CODE).map(|r| r["event"]["payload"].clone()).collect()
}

#[test]
fn a_turn_that_ran_in_the_shared_folder_the_persons_own_checkout_is_never_committed() {
    let t = Temp::new();
    let (store, git) = branch_project(&t, false);
    let _hook = hooks::install(store.clone(), fake("cards-edit-check"));
    let mate = Teammate { runs_in: "accept-edits".into(), ..codex(&t) };
    let started = send(Send { teammate: mate, conversation: None, prompt: "Fix it".into(), model: None, effort: None }).unwrap();
    finished(&started.conversation_id);
    assert_eq!(fs::read_to_string(t.0.join("work/notes.txt")).unwrap(), "BROKEN\n", "the turn ran in the person's checkout");
    assert!(receipts(&path_of(&t, &started.conversation_id)).is_empty());
    assert_eq!(git(&["rev-list", "--count", "--all"]).trim(), "1", "nothing was committed anywhere");
    assert!(git(&["status", "--porcelain"]).contains("notes.txt"), "the edit is left as it was made");
}

// apps/desktop/src/main/a-turn-on-its-own-branch-leaves-a-receipt.test.ts:153
// case: is never committed from a slot of its own -- a comparison's column, a judge, a side question (0.532)
#[test]
fn a_turn_with_a_slot_of_its_own_is_never_committed_with_a_folder_of_its_own_or_without() {
    // 0.532: a column for a teammate with Own branch carried its context, and its end committed the teammate's branch
    // with the comparison's ask, sweeping in a direct run's half-done edits there.
    let t = Temp::new();
    let (store, git) = branch_project(&t, true);
    let _hook = hooks::install(store.clone(), fake("cards-edit-check"));
    let mate = Teammate { runs_in: "accept-edits".into(), ..codex(&t) };
    let slot = |key: &str, cwd: Option<PathBuf>| Origin {
        slot: Some(SlotOrigin { key: key.into(), cwd, instructions: None, skill: None, sealed: false }),
        ..Default::default()
    };
    let ask = |prompt: &str| Send { teammate: mate.clone(), conversation: None, prompt: prompt.into(), model: None, effort: None };
    // Electron's case: the column's own folder is the project itself.
    let column = send_from(ask("Which CRM?"), slot("compare:tm_codec:cmp_1:a", Some(t.0.join("work")))).unwrap();
    finished(&column.conversation_id);
    assert!(receipts(&path_of(&t, &column.conversation_id)).is_empty());
    // A slot with no folder of its own runs where the teammate runs, its copy, and still commits nothing.
    let chat = send_from(ask("Which CRM?"), slot("scout-chat:tm_codec", None)).unwrap();
    finished(&chat.conversation_id);
    assert!(receipts(&path_of(&t, &chat.conversation_id)).is_empty());
    assert_eq!(git(&["rev-list", "--count", "--all"]).trim(), "1", "nothing was committed on any branch");
}

#[test]
fn a_turn_on_its_own_branch_that_changed_nothing_says_nothing() {
    let t = Temp::new();
    let (store, git) = branch_project(&t, true);
    let _hook = hooks::install(store.clone(), fake("success"));
    let started = send(job(&t, None, "Just look")).unwrap();
    finished(&started.conversation_id);
    assert!(t.0.join("work/.locust/worktrees/tm_codec").is_dir(), "the turn ran in the teammate's copy");
    assert!(receipts(&path_of(&t, &started.conversation_id)).is_empty());
    assert_eq!(git(&["rev-list", "--count", "--all"]).trim(), "1");
}

#[test]
fn a_turn_whose_commit_could_not_be_made_says_so_as_a_warning_and_its_files_stay() {
    let t = Temp::new();
    let (store, git) = branch_project(&t, true);
    let tree = crate::worktrees::Manager::new(&t.0.join("work")).ensure("tm_codec", "Codec", None).unwrap();
    let admin = git(&["rev-parse", "--path-format=absolute", "--git-dir"]).trim().to_owned() + "/worktrees/tm_codec";
    let _hook = hooks::install(store.clone(), fake("cards-edit-check"));
    let mate = Teammate { runs_in: "accept-edits".into(), ..codex(&t) };
    // Held as the turn ends: git refuses to commit in a tree whose index is locked.
    let held = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let lock = PathBuf::from(&admin).join("index.lock");
    let watcher = {
        let (held, lock, notes) = (held.clone(), lock.clone(), tree.join("notes.txt"));
        std::thread::spawn(move || {
            while held.load(std::sync::atomic::Ordering::Relaxed) {
                if notes.exists() && !lock.exists() {
                    let _ = fs::write(&lock, "");
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    };
    let started = send(Send { teammate: mate, conversation: None, prompt: "Fix it".into(), model: None, effort: None }).unwrap();
    let path = path_of(&t, &started.conversation_id);
    wait("the receipt", || !receipts(&path).is_empty());
    held.store(false, std::sync::atomic::Ordering::Relaxed);
    watcher.join().unwrap();
    let _ = fs::remove_file(&lock);
    let said = receipts(&path);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0]["level"], "warning");
    let message = said[0]["message"].as_str().unwrap();
    assert!(message.starts_with("This turn's changes could not be saved on the teammate's branch: ") && message.ends_with(" They are still in its folder."), "{message}");
    assert_eq!(fs::read_to_string(tree.join("notes.txt")).unwrap(), "BROKEN\n", "the files stay in its folder");
    assert_eq!(git(&["rev-list", "--count", "--all"]).trim(), "1");
}

#[path = "codex_mission_tests.rs"]
mod codex_mission;

#[path = "claude_stopped_before_launch_tests.rs"]
mod claude_stopped_before_launch;

#[path = "session_ended_tests.rs"]
mod session_ended;

#[path = "provider_carry_on_tests.rs"]
mod provider_carry_on;

#[path = "plan_carry_on_tests.rs"]
mod plan_carry_on;

#[path = "claude_run_env_tests.rs"]
mod claude_run_env;

#[cfg(test)]
#[path = "claude_plan_mode_tests.rs"]
mod claude_plan_mode;

#[cfg(test)]
#[path = "claude_own_ask_tests.rs"]
mod claude_own_ask;

#[path = "nobody_tests.rs"]
mod nobody;
#[path = "todo_setting_tests.rs"]
mod todo_setting;
#[path = "approve_each_reaches_every_start_tests.rs"]
mod approve_each_reaches_every_start;
#[path = "an_unanswered_steer_is_never_queued_tests.rs"]
mod an_unanswered_steer_is_never_queued;
#[path = "memory_recall_send_tests.rs"]
mod memory_recall_send;
#[path = "a_teammates_memory_is_chosen_by_what_was_asked_tests.rs"]
mod a_teammates_memory_is_chosen_by_what_was_asked;

/// a-reply-is-shown-the-message-it-answers.test.ts, case 2 through the engine: a run the relay starts to answer a
/// message (Origin.include_messages, from the relay's `answering`) is sent that message, though six older ones wait
/// before it and a brief holds five.
#[test]
fn a_run_started_for_a_message_is_sent_that_message_whatever_waits_before_it() {
    let t = Temp::new();
    let store = t.store();
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let room = crate::workroom::Workroom::for_store(&store);
    let wren = crate::workroom::Party { teammate_id: "tm_wren".into(), name: "Wren".into() };
    let me = crate::workroom::Party { teammate_id: "tm_claude".into(), name: "Claude".into() };
    for n in 1..=6 {
        room.post(&wren, "mission_wren", &me, &format!("Note {n}: the deploy finished. No further action is needed from you."), None).unwrap();
    }
    let question = room.post(&wren, "mission_wren", &me, "Claude, what does the lint step run?", None).unwrap().message_id;
    let run = send_from(claude_job(&t, None, "Answer Wren."), Origin { include_messages: vec![question], ..Default::default() }).unwrap();
    finished(&run.conversation_id);
    let sent = sent_log(&t, "claude-sent.jsonl");
    let first = sent.first().map(Value::to_string).unwrap_or_default();
    assert!(first.contains("Claude, what does the lint step run?"), "{first}");
    assert!(!first.contains("Note 6"), "the five quoted are the question and the four oldest: {first}");
}

/// a-reference-is-briefed-on-every-turn.test.ts: a reference attached to a conversation is briefed on its later turns,
/// never on another conversation's, and a conversation whose references were taken off is told so. (Electron's Auto
/// turn on Codex, the sandbox argument, is Codex's own and not checked here: this is a Claude Code stand-in.)
// case: briefs the same reference on later turns and never adds it to another conversation
#[test]
fn a_reference_is_briefed_on_every_turn_of_its_conversation_and_no_other() {
    let t = Temp::new();
    let store = t.store();
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    let reference = t.0.join("reference");
    fs::create_dir_all(&reference).unwrap();
    let item = crate::references::add_folder(&store, &reference).unwrap();
    // The drive name in the model's words is ordinary; the receipt
    // (item.path) keeps its canonical identity.
    #[cfg(windows)]
    let quoted = Value::from(reference.to_string_lossy().into_owned()).to_string();
    #[cfg(not(windows))]
    let quoted = Value::from(item.path.clone()).to_string();
    assert_eq!(PathBuf::from(&item.path).canonicalize().unwrap(), reference.canonicalize().unwrap());
    let turn = |conversation: Option<&str>, ids: Option<Vec<String>>| {
        let run = send_from(claude_job(&t, conversation, "Read the reference."), Origin { reference_ids: ids, ..Default::default() }).unwrap();
        finished(&run.conversation_id);
        let sent = sent_log(&t, "claude-sent.jsonl");
        (run.conversation_id, sent.last().and_then(Value::as_str).unwrap_or_default().to_owned())
    };
    let (first, said) = turn(None, Some(vec![item.id.clone()]));
    assert!(said.contains("for reading, not changing") && said.contains(&quoted), "{said}");
    let (second, said) = turn(Some(&first), None);
    assert!(said.contains(&quoted), "a later turn is briefed it too: {said}");
    let (_, said) = turn(None, None);
    assert!(!said.contains(&quoted), "another conversation never is: {said}");
    crate::references::set(&store, &first, &[]).unwrap();
    let (_, said) = turn(Some(&second), None);
    assert!(said.contains("earlier references are not attached now"), "{said}");
}

/// an-antigravity-relay-reply-says-who-started-it.test.ts: Electron's Antigravity path dropped the relay's origin, so a
/// reply the host began read, after a restart, as one the person began. Rust records every runtime's turn through the
/// one writer (`create_runtime_with`'s `extra`), so the relay's `startedBy` is written whatever the runtime.
// case: records that the relay started it, at its hop
// case: records no starter for a run the person started
#[test]
fn a_relay_started_turn_records_its_starter_and_a_persons_turn_records_none() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let relayed = send_from(job(&t, None, "Synthetic prompt"), Origin { started_by: Some(json!({"kind": "relay", "hop": 2})), ..Default::default() }).unwrap();
    finished(&relayed.conversation_id);
    assert_eq!(ledger_of(&t, &relayed.conversation_id)[0]["metadata"]["startedBy"], json!({"kind": "relay", "hop": 2}));
    let mine = send_from(job(&t, None, "Synthetic prompt"), Origin::default()).unwrap();
    finished(&mine.conversation_id);
    assert!(ledger_of(&t, &mine.conversation_id)[0]["metadata"].get("startedBy").is_none());
}

/// bounded-shutdown.test.ts: a quit that never finishes must still end. Rust's shutdown tells every running turn to
/// stop and waits for them, bounded: with nothing running it is over at once, and a turn that never settles does not
/// hold it past its deadline. (Electron's failed-flush and late-landing cases do not apply: Rust writes each record
/// synchronously as it happens, so a shutdown has no flush to fail, and it leaves exactly once, when its wait ends.)
// case: leaves on its own when the work never settles
// case: leaves as soon as the work is done, and not again at the deadline
#[test]
fn a_bounded_shutdown_ends_at_its_deadline_when_a_turn_never_settles_and_at_once_when_nothing_runs() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let begun = Instant::now();
    shutdown_in_background_for(Duration::from_secs(5));
    wait_for_shutdown();
    assert!(begun.elapsed() < Duration::from_secs(1), "nothing running: over at once ({:?})", begun.elapsed());
    let flag = Arc::new(AtomicBool::new(false));
    with_running(|m| m.insert("turn_that_never_settles".into(), flag.clone()));
    let begun = Instant::now();
    shutdown_in_background_for(Duration::from_millis(300));
    wait_for_shutdown();
    let took = begun.elapsed();
    with_running(|m| m.remove("turn_that_never_settles"));
    assert!(flag.load(Ordering::Relaxed), "the turn was told to stop");
    assert!(took >= Duration::from_millis(300) && took < Duration::from_secs(5), "ended at its deadline: {took:?}");
}

/// bounded-shutdown.test.ts's late landing. The app waits for the shutdown twice, through the engine API: on quit
/// (main.rs on_quit) and again once the window is gone (main.rs after run). A turn that lands after the deadline does
/// not make either wait again: the first ends at the deadline, the second at once.
// case: does not leave twice when the work lands right after the deadline
#[test]
fn a_shutdown_past_its_deadline_is_not_waited_for_again_when_the_turn_lands_late() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let flag = Arc::new(AtomicBool::new(false));
    with_running(|m| m.insert("turn_that_lands_late".into(), flag.clone()));
    // Each wait on its own thread, so a wait that never ends fails here instead of hanging the suite.
    // Timed from `begun`, taken before the shutdown starts its deadline, not from when the waiting thread ran.
    let timed_wait = |begun: Instant| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::engine_api::api().wait_for_shutdown();
            let _ = tx.send(begun.elapsed());
        });
        rx.recv_timeout(Duration::from_secs(5))
    };
    let begun = Instant::now();
    shutdown_in_background_for(Duration::from_millis(600));
    let first = timed_wait(begun);
    let still_running = with_running(|m| m.contains_key("turn_that_lands_late"));
    with_running(|m| m.remove("turn_that_lands_late"));
    let first = first.expect("the quit's wait ended at its deadline, not when the turn landed");
    assert!(flag.load(Ordering::Relaxed), "the turn was told to stop");
    assert!(still_running, "the turn had not landed when the wait ended");
    assert!(first >= Duration::from_millis(600), "the quit waited until its deadline: {first:?}");
    // The turn lands now, after the deadline; the wait after the window is gone does not begin again.
    let second = timed_wait(Instant::now()).expect("the second wait ended");
    assert!(second < Duration::from_millis(300), "the second wait ended at once, not after another deadline: {second:?}");
}

/// bounded-shutdown.test.ts: a flush that fails is said as a failure, not as a clean exit. The quit here writes a
/// checkpoint for each turn it cut short; one that cannot be written is what the app's exit code then says.
// case: reports a failed flush as a failure rather than as a clean exit
#[test]
fn a_checkpoint_the_quit_could_not_write_is_said_as_a_failure_and_a_clean_quit_says_none() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let cut_short = |ends_whole: bool| {
        let id = format!("mission_native_{}_{}", std::process::id(), crate::invariants::unique_nanos());
        let mut w = LedgerWriter::create_runtime_with(&t.store(), &id, "Fix it", "m", "codex", "codex", &[], None, &json!({"mode": "ask", "sandbox": "read-only"})).unwrap();
        w.append("run.started", json!({}), None).unwrap();
        drop(w);
        if !ends_whole {
            // The file stops short of its last line's end, so its reader stops there and nothing may be written past it.
            let path = path_of(&t, &id);
            let text = fs::read_to_string(&path).unwrap();
            fs::write(&path, text.trim_end_matches('\n')).unwrap();
        }
        let flag = Arc::new(AtomicBool::new(false));
        with_running(|m| m.insert(id.clone(), flag));
        id
    };
    let quit = |ids: &[&String]| {
        shutdown_in_background_for(Duration::from_millis(50));
        for id in ids {
            with_running(|m| m.remove(id.as_str()));
        }
        crate::engine_api::api().wait_for_shutdown();
    };

    let torn = cut_short(false);
    quit(&[&torn]);
    let said = shutdown_failed().expect("a checkpoint that was not written is a failed quit");
    assert!(said.contains(&torn) && said.contains("nothing is written past it"), "{said}");
    assert!(!fs::read_to_string(path_of(&t, &torn)).unwrap().contains("mission.checkpoint"));

    // The next quit begins clean, and one whose checkpoints are written says nothing.
    let whole = cut_short(true);
    quit(&[&whole]);
    assert_eq!(shutdown_failed(), None);
    assert!(fs::read_to_string(path_of(&t, &whole)).unwrap().contains("mission.checkpoint"), "the clean quit wrote its checkpoint");
}

/// an-app-server-that-cannot-start-says-so.test.ts: a CLI moved or deleted since discovery. Electron's child had no
/// error listener, so the failure threw in the main process and the turn waited out its 60 s. Rust's spawn answers the
/// failure at once (Codex::spawn returns it; stderr is never piped, so nothing can fill), and the turn says so promptly.
// case: reports the failure as its exit, and throws nothing
#[test]
fn an_app_server_that_cannot_start_says_so_at_once() {
    let mut command = std::process::Command::new("/nowhere/locust-no-such-codex");
    command.arg("app-server");
    let begun = Instant::now();
    assert!(crate::runtime::codex::Codex::spawn(&mut command).is_err());
    assert!(begun.elapsed() < Duration::from_secs(2));
    let t = Temp::new();
    let _g = hooks::install(t.store(), Some((PathBuf::from("/nowhere/locust-no-such-codex"), Vec::new())));
    let begun = Instant::now();
    match send(job(&t, None, "Synthetic prompt")) {
        Err(said) => assert!(!said.is_empty()),
        Ok(run) => {
            finished(&run.conversation_id);
            let k = kinds(&path_of(&t, &run.conversation_id));
            assert_eq!(k.last().map(String::as_str), Some("run.failed"), "{k:?}");
        }
    }
    assert!(begun.elapsed() < Duration::from_secs(10), "{:?}", begun.elapsed());
}

/// a-stop-on-a-finished-run-changes-nothing.test.ts: Electron marked any run cancelling on Stop, and a run that had
/// finished between the render and the click stayed "running" for good. Rust's Stop acts only on a turn this window
/// still holds: on a finished one it says so and writes nothing.
// case: leaves a run that has already finished exactly as it was
#[test]
fn a_stop_on_a_finished_turn_changes_nothing() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let run = send(job(&t, None, "Synthetic prompt")).unwrap();
    finished(&run.conversation_id);
    let path = path_of(&t, &run.conversation_id);
    let before = fs::read_to_string(&path).unwrap();
    assert!(stop(&run.conversation_id).is_err());
    assert_eq!(owned_key(Some(&run.conversation_id), Some(&run.conversation_id)), None, "no Stop is offered");
    assert_eq!(fs::read_to_string(&path).unwrap(), before, "nothing written");
}

/// a-handoff-says-what-it-carries.test.ts, through the engine: the preview is composed as the send would compose it,
/// reads only, and says nothing for a reply on the same runtime.
#[test]
fn a_handoff_preview_is_the_send_composed_and_nothing_on_the_same_runtime() {
    use crate::carry_on::{HandoffPreview, handoff_preview_line};
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    finished(&first.conversation_id);
    let made = ledgers(&t).len();
    assert_eq!(handoff_preview(&first.conversation_id, "codex", "Continue", &[]), HandoffPreview::Same);
    let preview = handoff_preview(&first.conversation_id, "claude", "Continue", &[]);
    let HandoffPreview::Switch { kept, .. } = &preview else { panic!("{preview:?}") };
    assert_eq!(kept.first().map(String::as_str), Some("task"));
    let said = handoff_preview_line(Some(&preview)).unwrap();
    assert!(said.starts_with("It carries the task"), "{said}");
    let without = handoff_preview(&first.conversation_id, "claude", "Continue", &["summary".to_owned()]);
    let HandoffPreview::Switch { kept, .. } = &without else { panic!("{without:?}") };
    assert!(!kept.iter().any(|k| k == "summary"), "{kept:?}");
    assert_eq!(ledgers(&t).len(), made, "a preview writes nothing");
}

// a-message-waits-until-its-runtime-starts.test.ts: a relayed message is delivered once the runtime has begun.
fn pip_job(t: &Temp) -> Send {
    let mut pip = job(t, None, "Write the setup doc");
    pip.teammate.id = "tm_pip".into();
    pip.teammate.name = "Pip".into();
    pip
}

fn pip_with_a_message_waiting(t: &Temp) -> (Store, crate::workroom::Workroom, Send) {
    let store = t.store();
    let mate = |id: &str, name: &str, role: &str| json!({"teammateId": id, "name": name, "role": role, "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}});
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [mate("tm_codec", "Codec", "Code & Migrations"), mate("tm_pip", "Pip", "Docs & QA")], "missionOwners": {}, "settings": {"relay": false}})).unwrap();
    let room = crate::workroom::Workroom::for_store(&store);
    let from = crate::workroom::Party { teammate_id: "tm_codec".into(), name: "Codec".into() };
    let to = crate::workroom::Party { teammate_id: "tm_pip".into(), name: "Pip".into() };
    room.post(&from, "mission_origin", &to, "Check the PELICAN migration.", None).unwrap();
    (store, room, pip_job(t))
}

// case: leaves an instantly refused relay message waiting and quotes it on the next run
#[test]
fn an_instantly_refused_run_leaves_the_message_waiting_and_the_next_run_quotes_it() {
    let t = Temp::new();
    let (store, room, pip) = pip_with_a_message_waiting(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("false"), Vec::new())));
    if let Ok(first) = send(pip) {
        finished(&first.conversation_id);
    }
    assert_eq!(room.unread("tm_pip", 5, &[]).unwrap().messages.len(), 1, "a run that never began delivers nothing");
    assert!(room.read().deliveries.is_empty());
    *crate::invariants::lock(&hooks::STATE) = (Some(store.clone()), fake("cards-share"));
    let second = send(pip_job(&t)).unwrap();
    finished(&second.conversation_id);
    let brief = fs::read_to_string(t.0.join("last-prompt.txt")).unwrap();
    assert!(brief.contains("CLAIMS from other agents") && brief.contains("Check the PELICAN migration."), "{brief}");
    assert_eq!(room.read().deliveries.len(), 1);
}

// case: keeps delivery after a relay started and failed, without quoting it again
#[test]
fn a_run_that_began_and_failed_keeps_the_delivery_and_is_not_quoted_again() {
    let t = Temp::new();
    let (store, room, pip) = pip_with_a_message_waiting(&t);
    let _g = hooks::install(store.clone(), fake("cards-share"));
    let gate = t.0.join("fail-after-start.gate");
    fs::write(&gate, b"").unwrap();
    let first = send(pip).unwrap();
    finished(&first.conversation_id);
    assert!(ledger_of(&t, &first.conversation_id).iter().any(|r| r["event"]["type"] == "run.failed"), "the run failed");
    assert!(room.unread("tm_pip", 5, &[]).unwrap().messages.is_empty(), "it began, so it was delivered");
    assert_eq!(room.read().deliveries.len(), 1);
    fs::remove_file(&gate).unwrap();
    let second = send(pip_job(&t)).unwrap();
    finished(&second.conversation_id);
    let brief = fs::read_to_string(t.0.join("last-prompt.txt")).unwrap();
    assert!(!brief.contains("Check the PELICAN migration."), "{brief}");
    assert_eq!(room.read().deliveries.len(), 1);
}

// case: an Antigravity CLI diagnostic leaves the relay message for the next real turn
#[test]
fn only_a_beginning_delivers_never_a_diagnostic() {
    use crate::ledger_write::began;
    assert!(began("run.started") && began("step.started") && began("tool.started"));
    assert!(!began("adapter.diagnostic") && !began("run.failed") && !began("host.failure"));
}

#[path = "an_app_started_turn_tests.rs"]
mod an_app_started_turn;

#[path = "unwritten_answer_tests.rs"]
mod unwritten_answer;

#[path = "approvals_from_the_window_tests.rs"]
mod approvals_from_the_window;

#[path = "a_comparison_runs_two_models_tests.rs"]
mod a_comparison_runs_two_models;

#[path = "peer_exchange_conversation_tests.rs"]
mod peer_exchange_conversation;

#[path = "an_app_picks_up_cut_off_tests.rs"]
mod an_app_picks_up_cut_off;

#[path = "a_handoff_keeps_its_mode_tests.rs"]
mod a_handoff_keeps_its_mode;

#[path = "quit_checkpoint_tests.rs"]
mod quit_checkpoint;

#[path = "qa_0365_concurrency_tests.rs"]
mod qa_0365_concurrency;

#[path = "turn_end_reads_tests.rs"]
mod turn_end_reads;

#[cfg(test)]
#[path = "a_streamed_batch_is_written_tests.rs"]
mod a_streamed_batch_is_written_tests;

#[cfg(test)]
#[path = "a_long_run_reads_on_while_it_writes_tests.rs"]
mod a_long_run_reads_on_while_it_writes_tests;

// case: refuses a forbidden Cursor effort variant before recording or dispatching a turn
#[test]
fn b07_refuses_a_forbidden_cursor_variant_before_writing_the_handoff_file() {
    use crate::engine_api::{EngineApi, InProcess};

    let t = Temp::new();
    let store = t.store();
    let work = t.0.join("work");
    fs::write(t.electron().join("workspace.json"), json!({"schemaVersion": 1, "path": work}).to_string()).unwrap();
    let _hook = hooks::install(store, codex_commands_hook(&t));
    // Long tasks go by file. The forbidden target must not leave this task in the project.
    let mut initial = job(&t, None, &"Build the habit tracker exactly as described. ".repeat(140));
    initial.model = Some("gpt-5.6-luna".into());
    let first = InProcess.send(initial, Origin::default()).unwrap().conversation_id;
    finished(&first);
    let before = fs::read(path_of(&t, &first)).unwrap();
    let handoff = work.join(format!(".locust/attachments/conversation-{first}.md"));
    assert!(!handoff.exists(), "the first run wrote no handoff file");
    let _managed = ManagedHere::with(json!({"allowedModels": {"cursor": ["family-low"]}}));
    use_cursor_catalog_on_this_thread(Some(vec![json!({"id": "family-low", "runtime": "cursor", "variants": {"low": "family-low", "high": "family-high"}})]));
    struct Forget;
    impl Drop for Forget {
        fn drop(&mut self) { use_cursor_catalog_on_this_thread(None); }
    }
    let _forget = Forget;
    let refusal = InProcess.send(
        Send { model: Some("family-low".into()), effort: Some("high".into()), ..job(&t, Some(&first), "Continue.") },
        Origin { runtime: Some("cursor".into()), mode: Some(Mode::AcceptEdits), ..Default::default() },
    ).err().expect("the effort variant was forbidden");
    assert!(refusal.contains("(allowedModels in /admin/policy.json)"), "{refusal}");
    assert!(!handoff.exists(), "no handoff file may be written");
    assert_eq!(codex_requests(&t).iter().filter(|r| r["method"] == "turn/start").count(), 1);
    assert_eq!(fs::read(path_of(&t, &first)).unwrap(), before);
    assert_eq!(ledgers(&t).len(), 1);
}

#[path = "b07_start_route_tests.rs"]
mod b07_start_route;

#[path = "daily_account_route_tests.rs"]
mod daily_account_route_tests;

/// Big Brother, 2 Dec: the window's folder chip and the runner make one choice (run_folder_choice). Each case goes
/// through the runner itself (resolve_run_folder, reading the earlier turn's record) and through the choice the window
/// asks, and the two must agree: the folder the turn runs in, or the same refusal words.
#[test]
fn the_runner_and_the_windows_choice_agree_on_where_a_continuing_turn_runs() {
    let t = Temp::new();
    let store = t.store();
    let _hook = hooks::install(store.clone(), None);
    let open = t.0.join("work");
    fs::create_dir_all(&open).unwrap();
    set_open_folder(&store, &open).unwrap();
    let ran = t.0.join("Codex");
    fs::create_dir_all(&ran).unwrap();
    let gone = t.0.join("Gone");
    fs::create_dir_all(&gone).unwrap();
    let ran_id = crate::folders::use_folder(&store, &ran, "2026-12-01T00:00:00Z").unwrap().id;
    let gone_id = crate::folders::use_folder(&store, &gone, "2026-12-01T00:00:00Z").unwrap().id;
    fs::remove_dir_all(&gone).unwrap();
    let ledgers = store.ledger_dir().unwrap();
    fs::create_dir_all(&ledgers).unwrap();
    let earlier = |id: &str, ws: Option<&str>| {
        let mut metadata = json!({"missionId": id, "prompt": "Earlier", "runtime": "claude", "createdAt": "2026-12-01T00:00:00Z"});
        if let Some(ws) = ws {
            metadata["workspaceId"] = json!(ws);
        }
        let line = json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "metadata": metadata});
        fs::write(ledgers.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
    };
    let mate = |folder: Option<PathBuf>| Teammate { folder: folder.map(|f| f.to_string_lossy().into_owned()), ..nobody(Some("claude".into()), None) };
    let canon = |p: &Path| p.canonicalize().unwrap();
    // (case, earlier turn's workspaceId, the teammate's folder, the expected choice)
    let cases: Vec<(&str, Option<&str>, Option<PathBuf>, RunFolder)> = vec![
        ("recorded folder", Some(ran_id.as_str()), None, RunFolder::Here(ran.clone())),
        ("recorded folder gone", Some(gone_id.as_str()), None, RunFolder::Gone(gone.to_string_lossy().into_owned())),
        ("recorded folder unknown", Some("ws_nobody_knows"), None, RunFolder::Unknown),
        ("native names none", Some("native"), None, RunFolder::Here(canon(&open))),
        ("no record", None, None, RunFolder::Here(canon(&open))),
    ];
    for (n, (case, ws, folder, expected)) in cases.into_iter().enumerate() {
        let id = format!("m_earlier_{n}");
        earlier(&id, ws);
        let teammate = mate(folder);
        let choice = run_folder_choice(&store, &t.electron(), &teammate, None, ws).unwrap();
        let normal = |c: RunFolder| match c {
            RunFolder::Here(p) => RunFolder::Here(p.canonicalize().unwrap_or(p)),
            other => other,
        };
        assert_eq!(normal(choice.clone()), normal(expected.clone()), "{case}: the window's choice");
        let runner = resolve_run_folder(&store, &t.electron(), &teammate, "claude", &Origin::default(), Some(&id));
        match &choice {
            RunFolder::Here(folder) => assert_eq!(runner.map(|(p, _)| canon(&p)), Ok(canon(folder)), "{case}: the runner runs where the chip says"),
            refused => assert_eq!(runner.err(), refused.refusal(), "{case}: the runner refuses in the words the chip shows"),
        }
    }
    // The teammate's own folder is missing: both refuse, in the same words, and neither takes the open project instead.
    earlier("m_earlier_own", None);
    let away = Teammate { name: "Wren".into(), ..mate(Some(t.0.join("missing"))) };
    let choice = run_folder_choice(&store, &t.electron(), &away, None, None).unwrap_err();
    assert!(choice.starts_with("Wren works in ") && choice.contains("that folder is not there"), "{choice}");
    assert_eq!(resolve_run_folder(&store, &t.electron(), &away, "claude", &Origin::default(), Some("m_earlier_own")).err(), Some(choice));
}

#[test]
fn a_turn_record_keeps_the_folder_it_ran_in_and_native_names_none() {
    let record = |ws: &str| serde_json::json!({"recordType":"mission.created","metadata":{"missionId":"m_tv","prompt":"p","workspaceId":ws}});
    assert_eq!(crate::ledger::metadata(&record("ws_codex")).unwrap().workspace_id.as_deref(), Some("ws_codex"));
    assert_eq!(crate::ledger::metadata(&record("native")).unwrap().workspace_id, None, "the placeholder names no folder");
    assert_eq!(crate::ledger::metadata(&record("")).unwrap().workspace_id, None);
}

#[cfg(unix)]
#[path = "live_handoff_tests.rs"]
mod live_handoff;
#[cfg(test)]
#[path = "handoff_cases_tests.rs"]
mod handoff_cases;
#[cfg(test)]
#[path = "mid_turn_cases_tests.rs"]
mod mid_turn_cases;
#[cfg(test)]
#[path = "ledger_cases_tests.rs"]
mod ledger_cases;
#[cfg(test)]
#[path = "start_cases_tests.rs"]
mod start_cases;
#[cfg(test)]
#[path = "runtime_cases_tests.rs"]
mod runtime_cases;
#[cfg(test)]
#[path = "skills_handed_tests.rs"]
mod skills_handed;

fn end_undo_case(t: &Temp, started: &str) {
    finished(started);
    let tip = real_tip(started).unwrap();
    let path = path_of(t, &tip);
    let phase = kinds(&path);
    assert_eq!(phase.last().map(String::as_str), Some("run.completed"), "the fake enforced the actual prompt: {:?}", records(&path));
}

fn record_undo_for_case(t: &Temp, mission: &str) {
    let folder = codex(t).folder.map(PathBuf::from).unwrap();
    crate::checkpoints::put_receipt(&t.store(), &folder, mission, &json!({"restored": ["laptop-setup.md"], "leftAlone":[]}));
}

// apps/desktop/src/main/a-teammate-hears-its-turn-was-undone.test.ts:191
// case: starts with what Undo put back, and still ends with what the person said
#[test]
fn shipped_resume_puts_the_undo_receipt_before_the_persons_words() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    end_undo_case(&t, &first.conversation_id);
    record_undo_for_case(&t, &first.conversation_id);
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("resume-undone"));
    let next = send(job(&t, Some(&first.conversation_id), "Synthetic follow-up")).unwrap();
    end_undo_case(&t, &next.conversation_id);
    let tip = real_tip(&next.conversation_id).unwrap();
    assert_eq!(records(&path_of(&t, &tip))[0]["metadata"]["prompt"], "Synthetic follow-up");
}

// apps/desktop/src/main/a-teammate-hears-its-turn-was-undone.test.ts:200
// case: says nothing of Undo when the turn it follows was not undone
#[test]
fn shipped_resume_does_not_invent_an_undo_receipt() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    end_undo_case(&t, &first.conversation_id);
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("resume"));
    let next = send(job(&t, Some(&first.conversation_id), "Synthetic follow-up")).unwrap();
    end_undo_case(&t, &next.conversation_id);
}

// apps/desktop/src/main/a-teammate-hears-its-turn-was-undone.test.ts:206
// case: says nothing of Undo on a first turn
#[test]
fn shipped_fresh_turn_does_not_borrow_another_conversations_undo() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap();
    end_undo_case(&t, &first.conversation_id);
    record_undo_for_case(&t, &first.conversation_id);
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), fake("fresh-no-undo"));
    let next = send(job(&t, None, "Synthetic prompt")).unwrap();
    assert_ne!(next.conversation_id, first.conversation_id);
    end_undo_case(&t, &next.conversation_id);
}

// case: starts another conversation at once: it waits for nothing (0.551)
// Electron: apps/desktop/src/main/the-next-turn-is-not-refused-while-the-last-winds-down.test.ts:158–164.
#[test]
fn a_different_conversation_starts_while_the_ended_writer_is_still_held() {
    let t = Temp::new();
    let _engine = hooks::install(t.store(), fake("success"));
    struct Hold;
    impl Drop for Hold {
        fn drop(&mut self) { hooks::HOLD_WIND_DOWN.store(false, Ordering::Release); }
    }
    let hold = Hold;
    hooks::HOLD_WIND_DOWN.store(true, Ordering::Release);
    let first = send(job(&t, None, "Synthetic prompt")).expect("first conversation");
    wait("the first writer to reach its terminal wind-down", ||
        crate::invariants::lock(&hooks::AT_WIND_DOWN).contains(&first.conversation_id));
    assert!(owns(&first.conversation_id), "the first conversation still owns its turn");
    let second = send(job(&t, None, "Synthetic prompt"))
        .expect("a different conversation starts even while the first writer holds its turn");
    assert_ne!(first.conversation_id, second.conversation_id);
    wait("the second writer to reach the runtime's end without releasing the first", ||
        crate::invariants::lock(&hooks::AT_WIND_DOWN).contains(&second.conversation_id));
    assert!(owns(&first.conversation_id), "nothing released the first writer to let the second start");
    drop(hold);
    finished(&first.conversation_id);
    finished(&second.conversation_id);
}

// case: ${route}: the phase is said before the process starts
// Electron: apps/desktop/src/main/the-start-says-its-phase-on-every-route.test.ts:23–39.
#[test]
fn the_shared_entry_says_starting_runtime_before_any_runtime_dispatches() {
    // Electron's parameterized test is a source guard for four dispatch branches.
    // Native has a single entrance before run_turn chooses any branch. The actual
    // paused writer/reader test for this phase is a_start_the_runtime_sets_itself_up_for_says_so_and_is_timed_as_starting_it.
    let source = include_str!("../native.rs");
    let after_reading = source.split_once("drop(reading_folder);").expect("the folder observation ends before the runtime").1;
    let marked = after_reading.find("clock.mark(crate::start_timing::Phase::StartingRuntime);").expect("records the StartingRuntime phase");
    let launched = after_reading.find("run_turn(").expect("the real common runtime dispatch");
    assert!(marked < launched, "StartingRuntime is said before the process starts");
}

/// The only real run still holding a slot is a side question; the other
/// seven slots are inert reservations, not turns that could wake the queues.
/// Electron codex-mission.ts:1100–1116 releases the slot before onRunEnded,
/// and relay.ts:1538–1547 / room-tasks.ts drain waiting work on every end.
fn side_slot_waiter(room_waiter: bool) {
    let t = Temp::new();
    let store = t.store();
    let route = json!({"runtime":"codex","model":"synthetic-model","mode":"ask"});
    store.save_json("teammates.json", &json!({
        "schemaVersion":1,
        "teammates":[
            teammate_json("tm_codec","Codec","Code & Migrations",route.clone()),
            teammate_json("tm_pip","Pip","Docs & QA",route)
        ],
        "missionOwners":{}, "settings":{"relay":true,"relayHopCap":2}
    })).unwrap();
    assert_eq!(roster_in(&store).unwrap().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["tm_codec", "tm_pip"], "the actual start host must accept both fixture teammates");
    let _guard = hooks::install(store.clone(), fake("room-side-wake"));
    set_open_folder(&store, &t.0.join("work")).unwrap();
    let parent = send(job(&t, None, "Parent question")).unwrap().conversation_id;
    finished(&parent);
    wait("parent ending", || TURN_THREADS.load(Ordering::SeqCst) == 0);

    let fake_slots = with_running(|m| {
        let keys: Vec<_> = (0..MAX_LIVE_TURNS - 1).map(|n| format!("side-test-slot-{n}")).collect();
        for k in &keys {
            m.insert(k.clone(), Arc::new(AtomicBool::new(false)));
        }
        Registered(keys, None, None)
    });
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        let _ = entered_tx.send(());
        // A panic in the test drops the sender and releases the fake turn.
        let _ = release_rx.recv();
    }));
    let side = send_from(
        job(&t, None, "Question on the copy"),
        Origin { mode: Some(Mode::Ask), started_by: Some(json!({"kind":"side","of":parent,"question":1})), ..Default::default() },
    ).unwrap().conversation_id;
    entered_rx.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    assert_eq!(with_running(|m| live_turns(m)), MAX_LIVE_TURNS);
    let room = if room_waiter {
        let room = crate::room_store::create(&store, "Writing room", &["tm_pip".into()]).unwrap();
        let post = crate::rooms::post_to_room(&store, &room.room_id, "Check spelling", None).unwrap();
        assert_eq!(post.post.queued, ["tm_pip"]);
        // Even a stale association pointing at this side's ledger must
        // not give the slot notification a room owner or a task block.
        crate::room_store::add_post(&store, &room.room_id, crate::room_store::NewPostInput {
            text: "Old association".into(), missions: [("tm_pip".into(), side.clone())].into(),
            queued: Vec::new(), refused: Default::default(), to: Vec::new()
        }).unwrap();
        Some(room.room_id)
    } else {
        let workroom = crate::workroom::Workroom::for_store(&store);
        let from = crate::workroom::Party { teammate_id: "tm_codec".into(), name: "Codec".into() };
        let to = crate::workroom::Party { teammate_id: "tm_pip".into(), name: "Pip".into() };
        let message = workroom.post(&from, &parent, &to, "Check spelling.", None).unwrap();
        relay().on_shared(&crate::relay::SharingMission {
            run_id: format!("run_{parent}"), mission_id: parent.clone(), runtime: "codex".into(),
            sandbox: "read-only".into(), model: Some("synthetic-model".into()),
            peer: crate::people::peer_roster_entry(&store, "tm_codec").unwrap(), relay: None, started_by: None,
        }, &[crate::relay::RelayedMessage {
            message_id: message.message_id, from_teammate_id: "tm_codec".into(), from_name: "Codec".into(),
            from_mission_id: parent.clone(), to_teammate_id: "tm_pip".into(), to_name: "Pip".into(),
            text: "Check spelling.".into(), urgent: false, defer: false, wants_answer: false,
        }]);
        assert!(relay_live_state(&[parent.clone()]).notices.iter().any(|n| n.message.contains("Every run slot is in use")));
        assert!(crate::people::hub_of(&store, "tm_pip").is_none());
        None
    };

    release_tx.send(()).unwrap();
    // TURN_THREADS includes the side's entire ending. The reservations
    // cannot end, so if a waiter is admitted the only wake was this side.
    wait("side and any newly admitted turn to finish", || TURN_THREADS.load(Ordering::SeqCst) == 0);
    assert!(!owns(&side));
    assert_eq!(with_running(|m| live_turns(m)), MAX_LIVE_TURNS - 1);
    if let Some(room_id) = room {
        let room = crate::room_store::get(&store, &room_id).unwrap().unwrap();
        let post = &room.posts[0];
        assert!(post.queued.is_empty(), "the side's freed slot must drain queued room members");
        assert_eq!(post.missions.len(), 1);
        assert!(post.missions.contains_key("tm_pip"));
        assert!(!post.missions.values().any(|id| id == &side));
        assert!(room.tasks.is_empty(), "the side's task blocks are not room work");
    } else {
        assert!(crate::people::hub_of(&store, "tm_pip").is_some(), "the side's freed slot must admit the deferred reply: {}", relay_debug());
    }
    // A side's owner, shares and task blocks are not forwarded with a
    // slot release. Its own answer remains in its ledger.
    let side_record = crate::ledger::read_transcript(path_of(&t, &side));
    assert!(side_record.peer_links.is_empty());
    assert!(crate::workroom::Workroom::for_store(&store).read().messages.iter().all(|m| m.from_mission != side));
    assert!(side_record.items.iter().any(|item| matches!(item, Item::Assistant { text, .. } if text.contains("Side answer from copy."))));
    drop(fake_slots);
}

#[test]
fn a_side_question_ending_frees_a_slot_for_a_deferred_relay() {
    side_slot_waiter(false);
}

#[test]
fn a_side_question_ending_frees_a_slot_for_a_queued_room_post() {
    side_slot_waiter(true);
}

/// A chat app's follow-up is a turn of its own in the same conversation: the link waits for that turn's end, so it is
/// told which one was admitted, not only the conversation it joined.
#[test]
fn a_chat_apps_follow_up_names_the_turn_it_started_and_the_conversation_it_joined() {
    use crate::chat_link::ChatStart;
    let t = Temp::new();
    let store = t.store();
    let route = json!({"runtime":"codex","model":"synthetic-model","mode":"ask"});
    store.save_json("teammates.json", &json!({
        "schemaVersion":1,
        "teammates":[teammate_json("tm_codec","Codec","Code & Migrations",route)],
        "missionOwners":{}, "settings":{}
    })).unwrap();
    let _guard = hooks::install(store.clone(), fake("chat-follow-up"));
    set_open_folder(&store, &t.0.join("work")).unwrap();
    let first = match crate::chat_host::start_turn("tm_codec", "First question", None) {
        ChatStart::Admitted { conversation_id, .. } => conversation_id,
        ChatStart::Ok { mission_id } => mission_id,
        ChatStart::Err { message } => panic!("{message}"),
    };
    finished(&first);
    wait("the first turn's end", || TURN_THREADS.load(Ordering::SeqCst) == 0);
    let ChatStart::Admitted { mission_id, conversation_id } = crate::chat_host::start_turn("tm_codec", "And then?", Some(&first)) else {
        panic!("the follow-up's own turn is named");
    };
    assert_eq!(conversation_id, first);
    assert_ne!(mission_id, first);
    finished(&mission_id);
    wait("the follow-up's end", || TURN_THREADS.load(Ordering::SeqCst) == 0);
    let record = fs::read_to_string(path_of(&t, &mission_id)).unwrap();
    assert!(record.contains("And then?"), "the named turn is the one that was asked");
}

#[test]
fn a_run_holds_its_selected_reference_before_binding_the_conversation() {
    let t = Temp::new();
    let store = t.store();
    let _g = hooks::install(store.clone(), fake("success"));
    let docs = crate::references::add_folder(&store, &t.0.join("work")).unwrap();
    let id = docs.id.clone();
    let in_window = store.clone();
    *crate::invariants::lock(&hooks::BEFORE_PEER_LINKS) = Some(Box::new(move |_| {
        // The window removes a draft's reference after its path has entered
        // the prompt but before the conversation is bound. The lease already
        // holds its record; the person's own folder is never removed either.
        crate::references::discard(&in_window, &id).unwrap();
        assert!(crate::references::select(&in_window, None, Some(std::slice::from_ref(&id))).is_ok());
    }));
    let start = send_from(job(&t, None, "Read the reference."), Origin { reference_ids: Some(vec![docs.id.clone()]), ..Default::default() }).unwrap();
    finished(&start.conversation_id);
    assert_eq!(crate::references::select(&store, Some(&start.conversation_id), None).unwrap(), vec![docs]);
}

#[path = "quit_receipt_tests.rs"]
mod quit_receipt_tests;
#[path = "carry_and_kilo_bounds_tests.rs"]
mod carry_and_kilo_bounds_tests;
#[test]
fn job200_keep_schedule_cannot_clear_the_held_receipt_of_a_live_turn() {
    // Owns the process-wide running map briefly, so do not overlap a different test's
    // run admission (which also counts these entries).
    if std::env::var_os("LOCUST_JOB200_KEEP_CHILD").is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native::tests::job200_keep_schedule_cannot_clear_the_held_receipt_of_a_live_turn", "--nocapture"])
            .env("LOCUST_JOB200_KEEP_CHILD", "1")
            .output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    // routine-runner.ts:590–600, routine-store.ts:584–599: reconcile before keeping;
    // like the public routines::keep check, the actual storage entry must refuse live turns.
    let t = Temp::new();
    let store = t.store();
    let id = format!("mission_{}", uuid_v4().unwrap());
    let at = "2026-09-05T00:00:00Z";
    let route = json!({"runtime":"codex","model":"synthetic-model","mode":"ask"});
    let row = json!({"routineId":"rt_held","name":"Read","teammateId":"tm_wren","steps":["Read"],
        "route":route, "createdAt":at,"runs":0,"learnedFrom":[],
        "schedule":{"kind":"every","hours":1},
        "execution":{"attemptId":"attempt_1","missionId":id,"status":"held","step":1,"of":1,
            "steps":["Read"],"route":route,"workspaceId":"ws_test","startedAt":at,"updatedAt":at}});
    store.save_json("routines.json", &json!({"schemaVersion":1,"routines":[row]})).unwrap();
    assert_eq!(crate::routines::list(&store).unwrap()["routines"][0]["execution"]["missionId"], id);
    let file = store.root().join("routines.json");
    let before = fs::read(&file).unwrap();
    with_running(|m| m.insert(id.clone(), Arc::new(AtomicBool::new(false))));
    let answer = crate::routines::progress::keep_schedule(&store, "rt_held", "attempt_1", at);
    with_running(|m| m.remove(&id));
    assert_eq!(answer.unwrap_err(), "Stop the running turn before keeping this attempt.");
    assert_eq!(fs::read(&file).unwrap(), before, "the live attempt is still recorded");
    crate::routines::progress::keep_schedule(&store, "rt_held", "attempt_1", at).unwrap();
    let after = crate::routines::list(&store).unwrap()["routines"][0].clone();
    assert!(after.get("execution").is_none());
    assert_eq!(after["lastRunAt"], at);
    assert_eq!(after["schedule"], row["schedule"]);
}

#[test]
fn turn_deadline_watcher_does_not_poll_and_wakes_immediately_on_finish() {
    let flag = Arc::new(AtomicBool::new(false));
    let done = TurnDeadline::new();
    let (exited_tx, exited_rx) = std::sync::mpsc::channel();

    let (flag_bg, done_bg) = (flag.clone(), done.clone());
    let watcher = std::thread::spawn(move || {
        done_bg.wait_and_flag(Duration::from_secs(180), &flag_bg);
        let _ = exited_tx.send(());
    });

    // Wait until the watcher has entered its wait so zero wake-ups cannot pass.
    let wait_start = Instant::now();
    while done.wakes.load(Ordering::SeqCst) == 0 && wait_start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let entered = done.wakes.load(Ordering::SeqCst);
    assert!(entered >= 1, "expected watcher to enter its wait, got {entered} wakes");

    std::thread::sleep(Duration::from_millis(650));
    let before_finish = done.wakes.load(Ordering::SeqCst);
    assert!(
        before_finish <= 2,
        "expected turn deadline watcher to sleep instead of polling every 200 ms, got {before_finish} wakes"
    );

    done.finish();
    exited_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("finishing the turn must wake the deadline watcher at once");
    watcher.join().unwrap();
    assert!(!flag.load(Ordering::Relaxed), "finishing before the deadline must not set the stop flag");

    // When the turn does not finish in time, the deadline still sets the stop flag in one wake.
    let timed_out = AtomicBool::new(false);
    let short = TurnDeadline::new();
    short.wait_and_flag(Duration::from_millis(30), &timed_out);
    assert!(timed_out.load(Ordering::Relaxed), "reaching the deadline must set the stop flag");
    let short_wakes = short.wakes.load(Ordering::SeqCst);
    assert!((1..=2).contains(&short_wakes), "expected 1..=2 wakes for deadline expiry, got {short_wakes}");
}

// Electron main/index.ts:3465–3505 uses ordinary admission and its
// hidden receipt. These run the real fake runtime, not a substitute gate.
#[test]
fn job222_panel_run_is_hidden_but_counted_and_uses_the_ordinary_gates() {
    let t = Temp::new();
    let store = t.store();
    let _hook = hooks::install(store.clone(), fake("success"));
    let denied = ManagedHere::with(json!({"allowedAgents":["claude"]}));
    assert!(run_once(&codex(&t), &t.0, "Synthetic prompt").unwrap_err().contains("allowed AI agent"));
    assert_eq!(turns_recorded(&store),0);
    drop(denied);
    let managed = ManagedHere::with(json!({"monthlyLimitUsd":10}));
    spend_receipt(&t,"fixture_panel_spend",10.0,&chrono::Local::now().to_rfc3339(),false);
    assert!(run_once(&codex(&t), &t.0, "Synthetic prompt").unwrap_err().contains("10.00 USD"));
    assert_eq!(turns_recorded(&store),0);
    drop(managed);
    let keys=with_running(|m|{
        let keys:Vec<_>=(0..MAX_LIVE_TURNS).map(|i|format!("fixture-panel-slot-{i}")).collect();
        for id in &keys {m.insert(id.clone(),Arc::new(AtomicBool::new(false)));}
        keys
    });
    let full=run_once(&codex(&t), &t.0, "Synthetic prompt");
    with_running(|m|for id in &keys{m.remove(id);});
    assert_eq!(full.unwrap_err(),too_many_live());
    assert_eq!(turns_recorded(&store),0);
    let answer=run_once(&codex(&t), &t.0, "Synthetic prompt").unwrap();
    assert_eq!(answer,"Hello world");
    let panel=crate::panel_runs::PanelRuns::of_electron(store.root()).list();
    assert_eq!(panel.len(),1);
    let path=store.write_path(&panel[0]).unwrap();
    let rec=records(&path);
    assert_eq!(rec[0]["metadata"]["mode"],"ask");
    assert_eq!(rec[0]["metadata"]["startedBy"]["kind"],"panel-once");
    assert!(crate::usage_ledger::usage_turns_readable(&store).unwrap().iter().any(|u|u.conversation==panel[0]));
    assert!(!list_recent(100,true).unwrap().summaries.iter().any(|s|s.mission_id==panel[0]));
}

#[test]
fn job222_panel_owner_uses_the_recorded_route_and_never_guesses_a_missing_account(){
    let t=Temp::new();let store=t.store();
    let _hook=hooks::install(store.clone(),fake("success"));
    for (id,account) in [("m_panel_default","default"),("m_panel_named","account_00000000000000000000000000000001")] {
        let extra=json!({"resolvedRouteId":format!("codex:synthetic-model-account:{account}"),"effort":"low","mode":"ask"});
        let mut writer=crate::ledger_write::LedgerWriter::create_runtime_with(&store,id,"Original","synthetic-model","fixture","codex",&[],None,&extra).unwrap();
        writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
    }
    let refusal=run_recorded_panel("m_panel_named",&t.0,"Synthetic prompt","commit-draft").unwrap_err();
    assert!(!refusal.is_empty());
    assert_eq!(turns_recorded(&store),2,"a named account never falls back to the machine");
    assert_eq!(run_recorded_panel("m_panel_default",&t.0,"Synthetic prompt","commit-draft").unwrap(),"Hello world");
    let hidden=crate::panel_runs::PanelRuns::of_electron(store.root()).list();
    assert_eq!(hidden.len(),1);
    let written=records(&store.write_path(&hidden[0]).unwrap());
    let meta=&written[0]["metadata"];
    assert_eq!(meta["model"],"synthetic-model");
    assert_eq!(meta["effort"],"low");
    assert_eq!(meta["resolvedRouteId"],"codex:synthetic-model-account:default");
}

// A commit draft carries up to 40,000 characters of changes; only the person's own words stop at 8,000.
#[test]
fn a_draft_of_a_big_change_is_asked_for_and_a_message_that_long_is_not() {
    let t = Temp::new();
    let store = t.store();
    let _hook = hooks::install(store.clone(), fake("panel-large-change"));
    let long = "+ a changed line\n".repeat(2_600);
    assert!(long.len() > crate::commit_draft::MAX_DRAFT_DIFF_CHARS);
    assert_eq!(run_once(&codex(&t), &t.0, &long).unwrap(), "Hello world");
    let kept = turns_recorded(&store);
    let refused = run_once(&codex(&t), &t.0, &"a".repeat(MAX_PANEL_PROMPT_LENGTH + 1)).unwrap_err();
    assert_eq!(refused, PANEL_PROMPT_TOO_LONG);
    let typed = Send { teammate: codex(&t), conversation: None, prompt: long, model: None, effort: None };
    assert_eq!(send_from(typed, Origin::default()).err().as_deref(), Some(INVALID_PROMPT));
    assert_eq!(turns_recorded(&store), kept, "a refused request leaves no record");
}

#[test]
fn job222_panel_run_refuses_a_damaged_hidden_receipt_before_an_agent_runs(){
    let t=Temp::new();let store=t.store();
    let _hook=hooks::install(store.clone(),fake("success"));
    store.save_json("panel-runs.json",&json!({"missionIds":"damaged"})).unwrap();
    let refusal=run_once(&codex(&t),&t.0,"Synthetic prompt").unwrap_err();
    assert!(refusal.contains("panel run could not be recorded"),"{refusal}");
    assert_eq!(turns_recorded(&store),0);
}

/// A panel's short run ("Write it from the changes") answers when it ends, not when its three minutes are up.
#[test]
fn a_panel_run_answers_as_soon_as_it_ends() {
    let t = Temp::new();
    let _hook = hooks::install(t.store(), fake("success"));
    let from = Instant::now();
    let answer = run_once(&codex(&t), &t.0, "Synthetic prompt");
    assert!(answer.is_ok(), "{answer:?}");
    assert!(from.elapsed() < Duration::from_secs(120), "it waited for its deadline: {:?}", from.elapsed());
}

// Job 217 E3: main/index.ts:10117–10119 checks a validated issue out in
// the peer's own copy, before the agent command, and ignores checkout
// refusal. Use only local fixture repositories and the fake app-server.
fn issue_branch_git(cwd:&Path,args:&[&str])->String {
    let out=Command::new("git").args(args).current_dir(cwd).output().unwrap();
    assert!(out.status.success(),"fixture git {args:?}: {}",String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}
fn issue_branch_fixture(own:bool)->(Temp,Store,PathBuf) {
    let t=Temp::new();
    let store=t.store();
    let work=t.0.join("work");
    issue_branch_git(&work,&["init","-q","-b","main"]);
    issue_branch_git(&work,&["config","user.email","fixture@locust.test"]); // made-up fixture; public-guard: allow
    issue_branch_git(&work,&["config","user.name","Fixture"]);
    let empty_hooks=t.0.join("empty-hooks");
    fs::create_dir_all(&empty_hooks).unwrap();
    issue_branch_git(&work,&["config","core.hooksPath",&crate::child_paths::text(&empty_hooks).unwrap()]);
    fs::write(work.join("README.md"),"project\n").unwrap();
    issue_branch_git(&work,&["add","README.md"]);
    issue_branch_git(&work,&["commit","-q","-m","initial"]);
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[
        {"teammateId":"tm_codec","name":"Codec","worktree":own}
    ],"missionOwners":{},"settings":{}})).unwrap();
    (t,store,work)
}
fn started_issue_for_branch()->crate::github_issues::StartedIssue {
    crate::github_issues::StartedIssue {number:23,title:"Fix note".into(),url:"https://github.com/synthetic-fixture/project/issues/23".into()}
}
fn branch_at_issue_admission(t:&Temp,origin:Origin,conversation:Option<&str>)->(Started,PathBuf,String) {
    let (sent,heard)=std::sync::mpsc::channel();
    *crate::invariants::lock(&hooks::AFTER_COMMAND)=Some(Box::new(move|command|{
        let folder=command.get_current_dir().unwrap().to_path_buf();
        let branch=issue_branch_git(&folder,&["symbolic-ref","--short","HEAD"]);
        sent.send((folder,branch)).unwrap();
    }));
    let started=send_from(job(t,conversation,"Synthetic issue work"),origin).unwrap();
    let (folder,branch)=heard.recv_timeout(Duration::from_secs(30)).expect("the admitted command saw its branch");
    finished(&started.conversation_id);
    (started,folder,branch)
}

#[test]
fn job217_issue_admission_checks_out_the_named_branch_in_its_own_copy_before_the_agent() {
    let (t,store,work)=issue_branch_fixture(true);
    let _hook=hooks::install(store.clone(),fake("success"));
    let issue=started_issue_for_branch();
    let (started,folder,branch)=branch_at_issue_admission(&t,Origin {as_runtime_command:true,issue:Some(issue.clone()),..Default::default()},None);
    let own=work.join(".locust/worktrees/tm_codec");
    assert_eq!(fs::canonicalize(folder).unwrap(),fs::canonicalize(&own).unwrap());
    assert_eq!(branch,"fix/23-fix-note","the real command is constructed after the issue checkout");
    assert_eq!(issue_branch_git(&work,&["symbolic-ref","--short","HEAD"]),"main");
    assert_eq!(crate::github_issues::remembered(&store,started.turn.as_ref().unwrap()),Some(issue));
    // A normal answer, with no explicit issue, is not put back on locust/codec.
    let (_,_,branch)=branch_at_issue_admission(&t,Origin {as_runtime_command:true,..Default::default()},Some(&started.conversation_id));
    assert_eq!(branch,"fix/23-fix-note");
}

#[test]
fn job217_issue_admission_does_not_checkout_in_the_shared_project_or_from_an_invalid_issue() {
    for own in [false,true] {
        let (t,store,work)=issue_branch_fixture(own);
        let _hook=hooks::install(store.clone(),fake("success"));
        let mut issue=started_issue_for_branch();
        if own {issue.url="https://example.invalid/issues/23".into();}
        let (_,_,branch)=branch_at_issue_admission(&t,Origin {as_runtime_command:true,issue:Some(issue),..Default::default()},None);
        assert_eq!(branch,if own {"locust/codec"} else {"main"});
        assert_eq!(issue_branch_git(&work,&["symbolic-ref","--short","HEAD"]),"main");
        assert_eq!(issue_branch_git(&work,&["branch","--list","fix/23-fix-note"]),"");
    }
}

#[test]
fn job217_issue_admission_keeps_the_ordinary_turn_when_git_refuses_the_checkout() {
    let (t,store,work)=issue_branch_fixture(true);
    let reserved=t.0.join("other-copy");
    issue_branch_git(&work,&["worktree","add","-q","-b","fix/23-fix-note",&crate::child_paths::text(&reserved).unwrap()]);
    let _hook=hooks::install(store.clone(),fake("success"));
    let issue=started_issue_for_branch();
    let (started,_,branch)=branch_at_issue_admission(&t,Origin {as_runtime_command:true,issue:Some(issue.clone()),..Default::default()},None);
    assert_eq!(branch,"locust/codec","Git's refusal is quiet; the turn still starts in its own copy");
    assert_eq!(issue_branch_git(&reserved,&["symbolic-ref","--short","HEAD"]),"fix/23-fix-note");
    assert_eq!(issue_branch_git(&work,&["symbolic-ref","--short","HEAD"]),"main");
    assert_eq!(crate::github_issues::remembered(&store,started.turn.as_ref().unwrap()),Some(issue));
}

#[test]
fn job217_issue_admission_never_uses_an_apps_named_folder_as_an_issue_copy() {
    let (t,store,work)=issue_branch_fixture(true);
    let _hook=hooks::install(store.clone(),fake("success"));
    let (_,_,branch)=branch_at_issue_admission(&t,Origin {
        folder:Some(work.clone()),started_by:Some(json!({"kind":"mcp","folder":work.to_string_lossy()})),
        issue:Some(started_issue_for_branch()),..Default::default()
    },None);
    assert_ne!(branch,"fix/23-fix-note");
    assert_eq!(issue_branch_git(&work,&["branch","--list","fix/23-fix-note"]),"");
    assert_eq!(issue_branch_git(&work,&["symbolic-ref","--short","HEAD"]),"main");
}

#[test]
fn job217_issue_admission_refused_before_folder_resolution_never_checks_out_a_branch() {
    let (t,store,work)=issue_branch_fixture(true);
    let _hook=hooks::install(store,fake("success"));
    let outcome=send_from(job(&t,None,""),Origin {as_runtime_command:true,issue:Some(started_issue_for_branch()),..Default::default()});
    assert!(outcome.is_err());
    assert!(ledgers(&t).is_empty());
    assert!(!work.join(".locust/worktrees/tm_codec").exists());
    assert_eq!(issue_branch_git(&work,&["branch","--list","fix/23-fix-note"]),"");
}

#[test]
fn job223_a_persons_send_cannot_gain_the_panel_prompt_limit_by_naming_a_panel() {
    let t=Temp::new();
    let store=t.store();
    let _hook=hooks::install(store.clone(),fake("success"));
    for kind in ["commit-draft","walkthrough","panel-once"] {
        let typed=Send{teammate:codex(&t),conversation:None,prompt:"a".repeat(MAX_PROMPT_LENGTH+1),model:None,effort:None};
        let origin=Origin{started_by:Some(json!({"kind":kind})),slot:Some(SlotOrigin{key:format!("{kind}:fixture"),..Default::default()}),..Default::default()};
        // Exercise the same serialized Origin that an ordinary engine
        // request accepts, not the internal run_panel constructor.
        let origin=crate::engine_process::origin_from(&crate::engine_process::origin_json(&origin)).unwrap();
        assert_eq!(send_from(typed,origin).err().as_deref(),Some(INVALID_PROMPT));
    }
    assert_eq!(turns_recorded(&store),0);
}

#[test]
fn job223_the_large_panel_prompt_is_recorded_whole_but_not_by_the_ordinary_writer() {
    let t=Temp::new();
    let store=t.store();
    let _hook=hooks::install(store.clone(),fake("panel-large-record"));
    let prompt="fixture change\n".repeat(3_000);
    let metadata=json!({"startedBy":{"kind":"commit-draft"},"panelSlot":true,"mode":"ask","sandbox":"read-only"});
    assert!(LedgerWriter::create_runtime_with(&store,"m_forged",&prompt,"fixture","fixture","codex",&[],None,&metadata).is_err());
    let mut command=Command::new("fixture");
    command.current_dir(&t.0);
    for (field,value) in [
        ("startedBy",json!({"kind":"scout"})),("panelSlot",json!(false)),
        ("mode",json!("auto")),("sandbox",json!("workspace-write")),
    ] {
        let mut wrong=metadata.clone();wrong[field]=value;
        assert!(LedgerWriter::create_for_panel_command(&store,"m_forged",&prompt,"fixture","codex",&command,None,&wrong).is_err(),"{field}");
    }
    let continuation=crate::ledger_write::Continuation{mission_id:"m_before".into(),thread:None};
    let mut hidden_continuation=metadata.clone();hidden_continuation["continuesFrom"]=Value::Null;
    assert!(LedgerWriter::create_for_panel_command(&store,"m_forged",&prompt,"fixture","codex",&command,Some(&continuation),&hidden_continuation).is_err());
    assert_eq!(turns_recorded(&store),0);
    assert_eq!(run_once(&codex(&t),&t.0,&prompt).unwrap(),"Hello world");
    let hidden=crate::panel_runs::PanelRuns::of_electron(store.root()).list();
    assert_eq!(hidden.len(),1);
    let kept=records(&store.write_path(&hidden[0]).unwrap());
    assert_eq!(kept[0]["metadata"]["prompt"],prompt);
    assert_eq!(kept[0]["metadata"]["sandbox"],"read-only");
}

#[path = "owner_repair_241_tests.rs"]
mod owner_repair_241_tests;
