//! A finished background run's answer comes back (main/index.ts `backgroundSessionOf` and `bringIn`), through the real
//! host: a run that began a conversation, one on an added account, one Claude Code gave a session of its own, and one
//! the window's own look at the terminal brought in first.
use super::*;
use crate::store::Store;

const OWN: &str = "7c1b2a3d-1111-4c6a-9e2f-1b3c4d5e6f70";
const FIRST: &str = "5f0c2a1e-8d4b-4c6a-9e2f-1b3c4d5e6f70";
const ACCOUNT: &str = "account_0123456789abcdef0123456789abcdef";

struct Desk {
    root: PathBuf,
    store: Store,
    runs: BackgroundRuns<crate::native::NativeBackgroundHost>,
    _hook: crate::native::hooks::Guard,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Desk {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-comes-back-{}", crate::native::uuid_v4().unwrap()));
        fs::create_dir_all(root.join("work")).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let hook = crate::native::hooks::install(store.clone(), None);
        fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
        store
            .save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_wren", "name": "Wren"}], "missionOwners": {}, "settings": {}}))
            .unwrap();
        let home = root.join("claude").to_string_lossy().into_owned();
        let runs = crate::native::background_runs_for_with_program(&store, "no-program-is-run", vec![], vec![("CLAUDE_CONFIG_DIR".into(), home)]);
        Self { root, store, runs, _hook: hook }
    }
    fn home(&self) -> PathBuf {
        self.root.join("claude")
    }
    fn account_home(&self) -> PathBuf {
        crate::native::accounts_for(&self.store).home_for(ACCOUNT)
    }
    fn run(&self) -> BackgroundRun {
        BackgroundRun {
            account: None,
            id: "ad39859a".into(),
            session_id: Some(OWN.into()),
            folder: self.root.join("work").to_string_lossy().into_owned(),
            prompt: "Check the build.".into(),
            started_at: "2026-10-07T10:00:00.000Z".into(),
            conversation: None,
            teammate_id: Some("tm_wren".into()),
            model: None,
            state: BackgroundState::Done,
            waiting_for: None,
            name: None,
            brought_in: None,
            not_brought_in: None,
        }
    }
    fn back(&self, run: &BackgroundRun) -> String {
        match self.runs.host.bring_in(run) {
            BringInOutcome::BroughtIn(mission) => mission,
            BringInOutcome::Refused(why) => panic!("not brought back: {why}"),
        }
    }
    fn meta(&self, mission: &str) -> Value {
        crate::runtime_terminal::mission(mission).unwrap().0
    }
    /// A turn Locust ran on `FIRST`, an hour before the background run.
    fn earlier_turn(&self, route: &str) {
        let (started, finished) = ("2026-10-07T09:00:00.000Z", "2026-10-07T09:01:00.000Z");
        let event = |seq: usize, at: &str, kind: &str, payload: Value| {
            json!({"schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": seq + 1, "occurredAt": at, "event": {
                "id": format!("run_first:{seq}"), "runId": "run_first", "missionId": "mission_first", "sequence": seq, "occurredAt": at,
                "sourceAdapter": "claude", "runtimeThreadId": FIRST, "type": kind, "payload": payload}})
        };
        let rows = [
            json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": started, "metadata": {
                "missionId": "mission_first", "runId": "run_first", "prompt": "Hello.", "runtime": "claude", "model": "opus",
                "requestedRouteId": "claude:opus", "resolvedRouteId": route, "cliVersion": "2.1.283", "workspaceId": "ws_1",
                "sandbox": "workspace-write", "executionPolicyVersion": 1, "createdAt": started, "mode": "ask"}}),
            event(1, started, "run.started", json!({"runtimeThreadId": FIRST, "evidence": {"redacted": true}})),
            event(2, finished, "run.completed", json!({"runtimeThreadId": FIRST, "process": {"exitCode": 0, "signal": null, "stderr": "",
                "stderrTruncated": false, "recordCount": 2, "inputDeliveryFailed": false, "outputLimitExceeded": false,
                "oversizedRecordsDropped": 0, "forcedTerminationAttempted": false, "terminationUnconfirmed": false,
                "startedAt": started, "finishedAt": finished}})),
        ];
        let body: String = rows.iter().map(|row| format!("{row}\n")).collect();
        fs::write(self.store.ledger_dir().unwrap().join("mission_first.jsonl"), body).unwrap();
    }
}

/// Claude Code's record of one background turn, under `session`.
fn transcript(home: &Path, session: &str) {
    let folder = home.join("projects/-work");
    fs::create_dir_all(&folder).unwrap();
    let rows = [
        json!({"type": "user", "entrypoint": "cli", "isSidechain": false, "sessionId": session, "timestamp": "2026-10-07T10:00:01.000Z", "uuid": "u-1",
            "message": {"role": "user", "content": "Check the build."}}),
        json!({"type": "assistant", "isSidechain": false, "sessionId": session, "timestamp": "2026-10-07T10:05:00.000Z", "uuid": "a-1",
            "message": {"role": "assistant", "model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{"type": "text", "text": "It builds."}]}}),
    ];
    let body: String = rows.iter().map(|row| format!("{row}\n")).collect();
    fs::write(folder.join(format!("{session}.jsonl")), body).unwrap();
}

fn answered(mission: &str) -> bool {
    let rows = crate::runtime_terminal::mission(mission).unwrap().1;
    rows.iter().any(|row| row["event"]["type"] == "message.delta" && row["event"]["payload"]["text"] == "It builds.")
}

#[test]
fn a_run_from_a_new_chat_comes_back_as_its_teammates_conversation() {
    let desk = Desk::new();
    transcript(&desk.home(), OWN);
    let mission = desk.back(&desk.run());
    assert!(answered(&mission));
    assert_eq!(crate::people::owner_of(&desk.store, &mission).as_deref(), Some("tm_wren"));
    assert_eq!(desk.meta(&mission)["resolvedRouteId"], "claude-account:default");
    // Asked again, as after a restart before the list was saved: never a second copy of it.
    let BringInOutcome::Refused(why) = desk.runs.host.bring_in(&desk.run()) else { panic!("it came back twice") };
    assert!(why.contains("already in Locust"), "{why}");
}

#[test]
fn a_run_on_an_added_account_is_read_from_that_accounts_home_and_goes_on_there() {
    let desk = Desk::new();
    let run = BackgroundRun { account: Some(ACCOUNT.into()), ..desk.run() };
    let BringInOutcome::Refused(why) = desk.runs.host.bring_in(&run) else { panic!("there is no such account") };
    assert!(why.contains("was removed"), "{why}");
    transcript(&desk.account_home(), OWN);
    let mission = desk.back(&run);
    assert!(answered(&mission));
    assert_eq!(desk.meta(&mission)["resolvedRouteId"], format!("claude-account:{ACCOUNT}"));
}

#[test]
fn a_run_that_goes_on_from_a_conversation_comes_back_from_its_own_session_on_its_own_account() {
    let desk = Desk::new();
    desk.earlier_turn("claude-account:default");
    transcript(&desk.account_home(), OWN);
    let run = BackgroundRun { account: Some(ACCOUNT.into()), conversation: Some("mission_first".into()), ..desk.run() };
    let mission = desk.back(&run);
    assert!(answered(&mission));
    let meta = desk.meta(&mission);
    assert_eq!(meta["continuesFrom"]["missionId"], "mission_first");
    assert_eq!(meta["resolvedRouteId"], format!("claude-account:{ACCOUNT}"));
    // The window can look at the terminal between this one's two looks: a turn that is already there has come back.
    assert_eq!(desk.back(&run), mission);
}

#[test]
fn a_session_is_gone_on_from_only_on_the_account_it_was_made_on() {
    let desk = Desk::new();
    desk.earlier_turn("claude-account:default");
    assert_eq!(desk.runs.host.session_of("mission_first", None).as_deref(), Some(FIRST));
    assert_eq!(desk.runs.host.session_of("mission_first", Some(ACCOUNT)), None);
    desk.earlier_turn(&format!("claude-account:{ACCOUNT}"));
    assert_eq!(desk.runs.host.session_of("mission_first", Some(ACCOUNT)).as_deref(), Some(FIRST));
    assert_eq!(desk.runs.host.session_of("mission_first", None), None);
}

#[test]
fn a_turn_that_is_not_in_the_record_is_said_not_to_be() {
    let desk = Desk::new();
    desk.earlier_turn("claude-account:default");
    let run = BackgroundRun { conversation: Some("mission_first".into()), ..desk.run() };
    let BringInOutcome::Refused(why) = desk.runs.host.bring_in(&run) else { panic!("nothing was written") };
    assert_eq!(why, "Its turn was not found in Claude Code's record of the conversation.");
}

/// Two requests in the same words within a minute: the first one's answer once came back for both, and the second one's
/// own was never looked for.
#[test]
fn the_same_words_asked_twice_are_not_both_answered_by_the_first_answer() {
    let desk = Desk::new();
    desk.earlier_turn("claude-account:default");
    transcript(&desk.home(), FIRST);
    let first = BackgroundRun { session_id: Some(FIRST.into()), conversation: Some("mission_first".into()), ..desk.run() };
    let mission = desk.back(&first);
    let second = BackgroundRun { id: "be40960b".into(), started_at: "2026-10-07T10:00:30.000Z".into(), ..first.clone() };
    let unsaved = desk.runs.host.bring_in(&second);
    assert!(matches!(unsaved, BringInOutcome::Refused(_)), "the list of runs could not be saved, and it was given the first one's answer");
    // The next start knows it from the list.
    desk.runs.host.forget_given();
    let saved = BackgroundRun { brought_in: Some(mission.clone()), ..first.clone() };
    fs::write(crate::native::background_runs_path(&desk.store), json!([saved.to_json()]).to_string()).unwrap();
    let BringInOutcome::Refused(why) = desk.runs.host.bring_in(&second) else { panic!("it was given the first one's answer") };
    assert_eq!(why, "Its turn was not found in Claude Code's record of the conversation.");
    assert_eq!(desk.back(&first), mission, "the first one still finds its own");
}
