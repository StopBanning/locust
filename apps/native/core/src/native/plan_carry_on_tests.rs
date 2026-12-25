//! Electron `main/a-plan-that-runs-out-is-carried-on.test.ts`, the carry: one press, never twice, never onto the agent
//! that ran out, a start that fails pressed again, and Without asking only with an agent picked. Each stopped turn is a
//! Codex ledger whose plan ran out, as a real run writes it.
use super::provider_carry_on::{carried_from, stopped, stopped_in, team};
use super::*;
use crate::plan_carry_on_tests::{completed, quota};

/// A roster whose one teammate names no model: native refuses to start it ("runs in Locust for now"), the way a start
/// that fails does.
fn team_that_cannot_start(t: &Temp, plan: Value) {
    team(t, plan);
    let mut roster: Value = serde_json::from_str(&fs::read_to_string(t.store().root().join("teammates.json")).unwrap()).unwrap();
    roster["teammates"][0]["route"].as_object_mut().unwrap().remove("model");
    t.store().save_json("teammates.json", &roster).unwrap();
}

// case: one press starts the turn on the agent offered, as a reply to the turn that ran out, in its mode
#[test]
fn one_press_starts_the_turn_on_the_agent_offered_as_a_reply_to_the_turn_that_ran_out_in_its_mode() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, Value::Null);
    stopped(&t, "mission_plan_press", "codex", &[quota()]);
    let (id, _, mode) = carry("mission_plan_press", "claude", None).unwrap();
    finished(&id);
    assert_eq!(mode, "accept-edits");
    let started = carried_from(&t, "mission_plan_press");
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["runtime"], "claude");
    assert_eq!(started[0]["mode"], "accept-edits");
    assert_eq!(started[0]["startedBy"], json!({"kind": "carry-on", "from": "codex", "for": "plan"}));
    let prompt = started[0]["prompt"].as_str().unwrap_or_default();
    assert!(prompt.contains(&crate::carry_on::carry_on_prompt("codex", crate::carry_on::Reason::Plan)), "{prompt}");
    // Carried: a second press is refused.
    assert_eq!(carry("mission_plan_press", "claude", None).unwrap_err(), "This turn was already carried on.");
}

// case: never twice, never onto the agent that ran out, never a turn that did not run out
#[test]
fn never_twice_never_onto_the_agent_that_ran_out_never_a_turn_that_did_not_run_out() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, Value::Null);
    stopped(&t, "mission_plan_twice", "codex", &[quota()]);
    let (id, _, _) = carry("mission_plan_twice", "claude", None).unwrap();
    finished(&id);
    assert_eq!(carry("mission_plan_twice", "claude", None).unwrap_err(), "This turn was already carried on.");
    assert_eq!(carried_from(&t, "mission_plan_twice").len(), 1);
    stopped(&t, "mission_plan_same", "codex", &[quota()]);
    assert_eq!(carry("mission_plan_same", "codex", None).unwrap_err(), "Codex CLI is the agent whose plan ran out.");
    stopped(&t, "mission_plan_finished", "codex", &[completed()]);
    assert!(carry("mission_plan_finished", "claude", None).is_err());
    assert!(carried_from(&t, "mission_plan_same").is_empty() && carried_from(&t, "mission_plan_finished").is_empty());
}

// case: a turn that asked before each action is never carried to an agent that cannot ask
#[test]
fn a_turn_that_asked_before_each_action_is_never_carried_to_an_agent_that_cannot_ask() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, Value::Null);
    stopped_in(&t, "mission_plan_each", "codex", "approve-each", &[quota()]);
    assert_eq!(
        carry("mission_plan_each", "claude", None).unwrap_err(),
        "Claude Code cannot ask before each action, so this turn was not carried on there."
    );
    let (id, _, mode) = carry("mission_plan_each", "opencode", None).unwrap();
    finished(&id);
    assert_eq!(mode, "approve-each");
    assert_eq!(carried_from(&t, "mission_plan_each")[0]["mode"], "approve-each", "the new turn runs in the stopped turn's mode");
}

// case: a start that fails can be pressed again
#[test]
fn a_start_that_fails_can_be_pressed_again() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team_that_cannot_start(&t, Value::Null);
    stopped(&t, "mission_plan_again", "codex", &[quota()]);
    assert_eq!(carry("mission_plan_again", "claude", None).unwrap_err(), "Carry runs in Locust for now.");
    assert!(carried_from(&t, "mission_plan_again").is_empty());
    // The roster is put right (and the turn's owner, kept in the same file, recorded again).
    team(&t, Value::Null);
    crate::people::record_owner(&t.store(), "mission_plan_again", "tm_carry").unwrap();
    let (id, _, _) = carry("mission_plan_again", "claude", None).unwrap();
    finished(&id);
    assert_eq!(carried_from(&t, "mission_plan_again").len(), 1);
}

#[test]
fn without_a_press_only_with_an_agent_picked_and_without_asking_on() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, json!({"runtime": "claude", "automatic": false}));
    stopped(&t, "mission_plan_off", "codex", &[quota()]);
    carry_on_without_asking(&t.store(), "mission_plan_off");
    team(&t, Value::Null);
    stopped(&t, "mission_plan_none", "codex", &[quota()]);
    carry_on_without_asking(&t.store(), "mission_plan_none");
    assert!(carried_from(&t, "mission_plan_off").is_empty() && carried_from(&t, "mission_plan_none").is_empty());

    team(&t, json!({"runtime": "claude", "model": "sonnet", "automatic": true}));
    stopped(&t, "mission_plan_on", "codex", &[quota()]);
    carry_on_without_asking(&t.store(), "mission_plan_on");
    let started = carried_from(&t, "mission_plan_on");
    assert_eq!(started.iter().map(|m| (m["runtime"].clone(), m["model"].clone())).collect::<Vec<_>>(), [(json!("claude"), json!("sonnet"))]);
    for m in &started {
        if let Some(id) = m["missionId"].as_str() {
            finished(id);
        }
    }
    assert!(!fs::read_to_string(path_of(&t, "mission_plan_on")).unwrap().contains("host.carry_on"), "no note when it carried on");
}

// case: and says why when it could not
#[test]
fn and_without_asking_says_why_when_it_could_not() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, json!({"runtime": "codex", "automatic": true}));
    stopped(&t, "mission_plan_itself", "codex", &[quota()]);
    carry_on_without_asking(&t.store(), "mission_plan_itself");
    assert!(carried_from(&t, "mission_plan_itself").is_empty());
    let text = fs::read_to_string(path_of(&t, "mission_plan_itself")).unwrap();
    assert!(text.contains("Codex CLI is the agent picked to carry on when a plan runs out, and its own plan ran out, so nothing was carried on."), "{text}");

    team_that_cannot_start(&t, json!({"runtime": "claude", "automatic": true}));
    stopped(&t, "mission_plan_refused", "codex", &[quota()]);
    carry_on_without_asking(&t.store(), "mission_plan_refused");
    let text = fs::read_to_string(path_of(&t, "mission_plan_refused")).unwrap();
    assert!(text.contains("Locust could not carry this on with Claude Code: Carry runs in Locust for now."), "{text}");
}

// case: is recorded as Locust's turn (v24), comes back so after a restart, and an older reader refuses it
#[test]
fn a_carried_turn_is_recorded_as_locusts_own_at_schema_twenty_four_or_later() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, Value::Null);
    stopped(&t, "mission_plan_record", "codex", &[quota()]);
    let (id, _, _) = carry("mission_plan_record", "claude", None).unwrap();
    finished(&id);
    let path = ledgers(&t).into_iter().find(|p| records(p)[0]["metadata"]["continuesFrom"]["missionId"] == "mission_plan_record").unwrap();
    let header = &records(&path)[0];
    assert!(header["schemaVersion"].as_u64().unwrap_or(0) >= 24, "{header}");
    assert_eq!(header["metadata"]["startedBy"], json!({"kind": "carry-on", "from": "codex", "for": "plan"}));
    // Read again from disk, as after a restart: still Locust's carry-on.
    let read = crate::ledger::read_metadata(&path).expect("the carried turn reads back");
    assert_eq!(read.started_by_kind.as_deref(), Some("carry-on"));
    // A v23 writer never carried a turn on, so a v23 file that says so is not believed.
    let text = fs::read_to_string(&path).unwrap();
    let (first, rest) = text.split_once('\n').unwrap();
    let mut older: Value = serde_json::from_str(first).unwrap();
    older["schemaVersion"] = json!(23);
    fs::write(&path, format!("{older}\n{rest}")).unwrap();
    assert!(crate::ledger::read_metadata(&path).is_none(), "an older reader refuses it");
    // And a starter that names no agent is refused when it is written, leaving no file.
    for starter in [json!({"kind": "carry-on", "from": "nobody"}), json!({"kind": "carry-on"})] {
        let refused = crate::ledger_write::LedgerWriter::create_runtime_with(
            &t.store(), "mission_plan_nobody", "Carry on", "account-default", "claude", "claude", &[], None,
            &json!({"startedBy": starter}),
        );
        assert!(refused.is_err(), "{starter}");
    }
    assert!(!path_of(&t, "mission_plan_nobody").exists());
}

#[test]
// case: checks a handoff target before stopping the existing run and sends resumes through start
fn a_carry_on_target_the_organization_refuses_is_refused_before_anything_starts_and_can_be_pressed_again() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, Value::Null);
    stopped(&t, "mission_plan_policy", "codex", &[quota()]);
    let policy = crate::org_policy::parse_policy(&json!({"allowedAgents": ["codex", "opencode"]}), &mut |_| {}).unwrap();
    crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState { path: "/admin/policy.json".into(), present: true, policy, error: None }));
    let refused = carry("mission_plan_policy", "claude", None);
    crate::org_policy::use_policy_on_this_thread(None);
    let why = refused.unwrap_err();
    assert!(why.contains("allowedAgents") && why.contains("Nothing was started"), "{why}");
    assert!(carried_from(&t, "mission_plan_policy").is_empty(), "a refused target records no turn");
    // The stopped turn was left as it was: once the target is allowed, the same press carries it on.
    let (id, _, _) = carry("mission_plan_policy", "claude", None).unwrap();
    finished(&id);
    assert_eq!(carried_from(&t, "mission_plan_policy").len(), 1);
}

// case: does not make the handed-to route the teammate's own
#[test]
fn a_carry_on_leaves_the_teammates_own_route_as_it_was() {
    // App.tsx's handOffMission sets the picker's route only for a teammate that has none; native's start does the same
    // (people::remember_route_of_start), so a teammate with a route keeps it after its turn is carried to another agent.
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("success"));
    team(&t, Value::Null);
    stopped(&t, "mission_plan_route", "codex", &[quota()]);
    let before = crate::people::team(&t.store()).unwrap()["teammates"][0]["route"].clone();
    assert_eq!(before["runtime"], "claude");
    let (id, _, _) = carry("mission_plan_route", "opencode", None).unwrap();
    finished(&id);
    assert_eq!(carried_from(&t, "mission_plan_route")[0]["runtime"], "opencode", "the turn ran on the agent handed to");
    assert_eq!(crate::people::team(&t.store()).unwrap()["teammates"][0]["route"], before, "and the teammate's own route is unchanged");
}

// case: runs before the limit toast, which says nothing for a turn that was carried on
#[test]
fn says_whether_a_turn_was_carried_on_before_the_window_may_tell_of_its_limit_and_nothing_once_it_was() {
    // main/index.ts runs 'carry on' before 'attention', and attention says nothing for a turn carried on. Here the
    // window looks from outside: a turn that has left `running_ids` is told of only once `may_tell_of_end` says so.
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("failure"));
    let roster = |plan: Value| {
        json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "role": "Custom", "hue": "lime",
            "createdAt": "2026-11-12T00:00:00.000Z", "folder": t.0.join("work").to_string_lossy(),
            "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}}],
            "missionOwners": {}, "settings": {"planRunsOut": plan}})
    };
    fs::create_dir_all(t.0.join("work")).unwrap();
    t.store().save_json("teammates.json", &roster(json!({"runtime": "claude", "model": "sonnet", "automatic": true}))).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let saw = Arc::clone(&seen);
    *crate::invariants::lock(&hooks::BEFORE_CARRY_ON) = Some(Box::new(move |id: &str| {
        let looked = (running_ids().iter().any(|r| r == id), may_tell_of_end(id));
        crate::invariants::lock(&saw).push(looked);
    }));
    let (chat_saw, chat_end) = std::sync::mpsc::channel();
    *crate::invariants::lock(&crate::chat_host::TEST_END_OBSERVER) = Some((t.store().root().to_path_buf(), chat_saw));
    struct ForgetChatObserver;
    impl Drop for ForgetChatObserver {
        fn drop(&mut self) { crate::invariants::lock(&crate::chat_host::TEST_END_OBSERVER).take(); }
    }
    let _observer = ForgetChatObserver;
    let ran_out = send(job(&t, None, "Synthetic prompt")).unwrap().conversation_id;
    wait("the turn that ran out to be carried on", || !carried_from(&t, &ran_out).is_empty() && may_tell_of_end(&ran_out).is_some());
    // Out of the running turns and not yet told: the window waits for carry on, as attention waits in Electron.
    assert_eq!(*crate::invariants::lock(&seen), [(false, None)]);
    assert_eq!(carried_from(&t, &ran_out)[0]["startedBy"]["for"], "plan", "it was carried on because its plan ran out");
    assert_eq!(may_tell_of_end(&ran_out), Some(false), "a turn carried on raises no limit toast");
    // index.ts keeps the chat's carried flag from carryOn.carried, after
    // carry on. Inspect the real link option and actual native end callback.
    assert!(crate::chat_host::test_carried_in_link(&ran_out), "the linked chat uses the engine's settled carried fact");
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    loop {
        let (id, answer)=chat_end.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the chat received the turn's end");
        if id==ran_out {
            assert_eq!(answer,Some(false),"the chat may not answer before automatic carry-on is decided");
            break;
        }
    }
    for m in carried_from(&t, &ran_out) {
        finished(m["missionId"].as_str().unwrap());
    }

    // With no agent picked, the turn that ran out is told of once its ending has said it was not carried on.
    t.store().save_json("teammates.json", &roster(Value::Null)).unwrap();
    let stayed = send(job(&t, None, "Synthetic prompt")).unwrap().conversation_id;
    finished(&stayed);
    wait("the ending to say it was not carried on", || may_tell_of_end(&stayed).is_some());
    assert!(carried_from(&t, &stayed).is_empty());
    assert_eq!(may_tell_of_end(&stayed), Some(true));
    let text = fs::read_to_string(path_of(&t, &stayed)).unwrap();
    assert!(text.contains("quota-exhausted"), "the turn did run out of its plan: {text}");
}


// index.ts:2733–2747. Exercise the native ending boundary and the
// real linked chat's carried option without needing to start a fake
// agent process. The carry closure represents the receipt of an admitted
// successor, not an independent copy of the ending implementation.
#[test]
fn job218_chat_end_waits_for_carried_receipt_and_gate_without_starting_a_process() {
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let carried = format!("mission_fixture_carried_{}", crate::invariants::unique_nanos());
    let stayed = format!("mission_fixture_stayed_{}", crate::invariants::unique_nanos());
    let (send, read) = std::sync::mpsc::channel();
    *crate::invariants::lock(&crate::chat_host::TEST_END_OBSERVER) =
        Some((t.store().root().to_path_buf(), send));
    struct Cleanup(String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            crate::invariants::lock(&crate::chat_host::TEST_END_OBSERVER).take();
            crate::invariants::lock(&CARRIED).retain(|m| m != &self.0);
        }
    }
    let _cleanup = Cleanup(carried.clone());

    let unsaid = Unsaid::begin(&carried);
    assert_eq!(may_tell_of_end(&carried), None);
    settle_end_before_chat(unsaid, || {
        assert!(read.try_recv().is_err(), "a linked chat has not received this end while carry is deciding");
        remember_carried(&carried);
        assert_eq!(may_tell_of_end(&carried), None, "even an admitted successor waits for the ending gate");
        assert!(read.try_recv().is_err());
    });
    assert_eq!(read.try_recv().unwrap(), (carried.clone(), Some(false)));
    assert!(crate::chat_host::test_carried_in_link(&carried), "the actual chat option sees the recorded carried decision");

    // No carry is also an answer. A genuine stopped run must be told to
    // the linked chat, not hidden by an unrelated carried turn.
    let unsaid=Unsaid::begin(&stayed);
    settle_end_before_chat(unsaid, || {
        assert_eq!(may_tell_of_end(&stayed), None);
        assert!(read.try_recv().is_err());
    });
    assert_eq!(read.try_recv().unwrap(), (stayed.clone(), Some(true)));
    assert!(!crate::chat_host::test_carried_in_link(&stayed));
    assert!(read.try_recv().is_err(), "the two endings each reach their chat once");
}

// main/index.ts:2733–2747: the ending gate is not merely an answer to
// the window. A turn carried on must not buzz the phone about its limit.
#[test]
fn job219_a1_carried_on_end_never_raises_its_old_limit_alert() {
    use crate::engine_api::{EngineApi, InProcess};
    use crate::phone_alert_owner::Recipient;
    use crate::phone_alerts::AlertKind;
    const TEST: &str = "native::tests::plan_carry_on::job219_a1_carried_on_end_never_raises_its_old_limit_alert";
    const OWNER_ROOT: &str = "LOCUST_TEST_CHAT_OWNER_ROOT";

    // Only the exact child can install the stand-in chat owner. Do not
    // change a process-wide host or environment in the shared test runner.
    let Some(root) = std::env::var_os(OWNER_ROOT).map(PathBuf::from) else {
        let t = Temp::new();
        let root = t.store().root().to_path_buf();
        fs::create_dir_all(&root).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env(OWNER_ROOT, &root)
            .output().unwrap();
        assert!(child.status.success(), "{}\n{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
        return;
    };
    let t = Temp(root.parent().unwrap().to_path_buf());
    let _g = hooks::install(t.store(), None);
    team(&t, Value::Null);
    InProcess.chat_startup();
    InProcess.chat_away(true);
    let recipient = Recipient::acquire(&root).unwrap();
    assert!(InProcess.phone_alert_receipt(recipient.token(), false).unwrap().is_empty());

    let carried = "mission_fixture_carried_alert";
    stopped(&t, carried, "codex", &[quota()]);
    settle_end_before_chat(Unsaid::begin(carried), || remember_carried(carried));
    let got = InProcess.phone_alert_receipt(recipient.token(), false).unwrap();
    assert!(got.is_empty(), "an admitted carry-on must not buzz about its old limit: {got:?}");

    // Same fake host, same phone lease, same native ending road: the
    // stopped turn that DID NOT carry on proves delivery is really live.
    let stayed = "mission_fixture_stayed_alert";
    stopped(&t, stayed, "codex", &[quota()]);
    settle_end_before_chat(Unsaid::begin(stayed), || {});
    let got = InProcess.phone_alert_receipt(recipient.token(), false).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].kind, AlertKind::Limit);
    assert_eq!(got[0].body, "Pick where the work carries on.");
    InProcess.chat_shutdown();
}
