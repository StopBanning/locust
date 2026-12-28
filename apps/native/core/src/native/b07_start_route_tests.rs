use super::*;
use crate::engine_api::{EngineApi, InProcess};
use crate::relay::{EndedMission, PeerRosterEntry, Relay, RelayHost, RelayedMessage, RelayUpdate, SharingMission, StartRequest, StartResult, TurnRoute};

fn profile(t: &Temp, model: &str, effort: &str) {
    t.store()
        .save_json("teammates.json", &json!({
            "schemaVersion": 1,
            "teammates": [
                {"teammateId": "tm_codec", "name": "Codec", "role": "Custom", "roleTitle": "Code",
                 "hue": "blue", "createdAt": "2026-11-01T00:00:00.000Z", "avatar": {},
                 "folder": t.0.join("work"), "route": {"runtime": "codex", "model": model, "mode": "ask", "effort": effort}},
                {"teammateId": "tm_penny", "name": "Penny", "role": "Custom", "roleTitle": "Money",
                 "hue": "blue", "createdAt": "2026-11-01T00:00:00.000Z", "avatar": {},
                 "folder": t.0.join("work"), "route": {"runtime": "codex", "model": "gpt-5.5", "mode": "ask"}}
            ],
            "missionOwners": {},
            "settings": {"relay": true}
        }))
        .unwrap();
}

fn from_composer() -> Origin {
    Origin { reference_ids: Some(Vec::new()), ..Default::default() }
}

fn start_picked(t: &Temp, model: &str, effort: Option<&str>, account: Option<String>) -> String {
    let first = InProcess.send(
        Send { model: Some(model.into()), effort: effort.map(str::to_owned), ..job(t, None, "Do work.") },
        Origin { runtime: Some("codex".into()), account: Some(account), mode: Some(Mode::Ask), ..from_composer() },
    ).unwrap();
    finished(&first.conversation_id);
    first.conversation_id
}

fn last_start(t: &Temp) -> Value {
    codex_requests(t).into_iter().filter(|r| r["method"] == "turn/start").last().unwrap()["params"].clone()
}

// case: a conversation shows what it ran on, not the saved model of its teammate
#[test]
fn b07_manual_reply_keeps_the_picked_model_and_level_not_the_profile() {
    let t = Temp::new();
    profile(&t, "gpt-5.5", "high");
    let _hook = hooks::install(t.store(), codex_commands_hook(&t));
    let first = start_picked(&t, "gpt-5.6-luna", Some("low"), None);
    let reply = InProcess.send(
        Send { model: None, ..job(&t, Some(&first), "Continue.") },
        from_composer(),
    ).unwrap();
    finished(&reply.conversation_id);
    let tip = real_tip(&first).unwrap();
    assert_ne!(tip, first);
    let req = last_start(&t);
    assert_eq!(req["model"], "gpt-5.6-luna");
    assert_eq!(req["effort"], "low");
    assert_eq!(records(&path_of(&t, &tip))[0]["metadata"]["model"], "gpt-5.6-luna");
}

/// Penny's answer is supplied by the fixture, as in Electron. Codec's return goes through the native host,
/// all the way to a fake app-server and the real mission ledger.
struct ReturnedAnswer {
    starts: Mutex<Vec<String>>,
}
impl RelayHost for ReturnedAnswer {
    fn enabled(&self) -> bool { true }
    fn peer_context_for(&self, id: &str) -> Option<PeerRosterEntry> { NativeRelayHost.peer_context_for(id) }
    fn final_reply_of(&self, _: &str) -> Option<String> {
        Some("A high-yield savings account pays about 4.4% this month.".into())
    }
    fn post_returned_answer(&self, _: &str, _: &str, _: &str, _: &str, _: &str, _: &str) -> Option<String> {
        Some("wm_returned".into())
    }
    fn route_of(&self, id: &str) -> Option<TurnRoute> { NativeRelayHost.route_of(id) }
    fn start(&self, request: StartRequest) -> Result<StartResult, String> {
        if request.peer.teammate_id == "tm_penny" {
            return Ok(StartResult::Started { run_id: "run_penny".into(), mission_id: "mission_penny".into() });
        }
        let started = NativeRelayHost.start(request)?;
        match &started {
            StartResult::Started { mission_id, .. } => self.starts.lock().unwrap().push(mission_id.clone()),
            _ => panic!("the reply did not start: {started:?}"),
        }
        Ok(started)
    }
    fn assign_owner(&self, _: &str, _: &str) {}
    fn notify(&self, _: RelayUpdate) {}
}

fn bring_the_answer_back(t: &Temp, first: &str) -> String {
    let relay = Relay::new(ReturnedAnswer { starts: Mutex::new(Vec::new()) });
    let host = relay.host();
    let peer = host.peer_context_for("tm_codec").expect("Codec on the roster");
    relay.on_shared(&SharingMission {
        run_id: format!("run_{first}"), mission_id: first.into(),
        runtime: "codex".into(), sandbox: "read-only".into(), model: None,
        peer, relay: None, started_by: None,
    }, &[RelayedMessage {
        message_id: "msg_codec".into(), from_teammate_id: "tm_codec".into(),
        from_name: "Codec".into(), from_mission_id: first.into(), to_teammate_id: "tm_penny".into(),
        to_name: "Penny".into(), text: "What do the savings rates look like this month?".into(),
        urgent: false, defer: false, wants_answer: true,
    }]);
    relay.on_run_ended(&EndedMission {
        mission_id: "mission_penny".into(), peer: host.peer_context_for("tm_penny"), relay: None,
    });
    let started = host.starts.lock().unwrap();
    assert_eq!(started.len(), 1, "the relay returned Penny's answer to Codec");
    let tip = started[0].clone();
    drop(started);
    finished(&tip);
    assert_eq!(records(&path_of(t, &tip))[0]["metadata"]["startedBy"]["kind"], "relay");
    tip
}

// case: its level and account go with it
#[test]
fn b07_automatic_reply_keeps_its_level_and_named_account() {
    let t = Temp::new();
    profile(&t, "gpt-5.5", "high");
    let store = t.store();
    let _hook = hooks::install(store.clone(), codex_commands_hook(&t));
    let work = accounts_for(&store).add("codex", "Work").unwrap().id;
    let first = start_picked(&t, "gpt-5.6-luna", Some("low"), Some(work.clone()));
    let back = bring_the_answer_back(&t, &first);
    let rows = records(&path_of(&t, &back));
    assert_eq!(rows[0]["metadata"]["account"], work);
    assert_eq!(rows[0]["metadata"]["mode"], "ask");
    let req = last_start(&t);
    assert_eq!(req["effort"], "low");
    assert_eq!(req["model"], "gpt-5.6-luna");
}

// case: a turn on the account default starts on the account default
#[test]
fn b07_automatic_reply_on_account_default_does_not_take_the_profiles_level() {
    let t = Temp::new();
    profile(&t, "gpt-5.5", "high");
    let _hook = hooks::install(t.store(), codex_commands_hook(&t));
    let first = start_picked(&t, "account-default", None, None);
    let initial = last_start(&t);
    let back = bring_the_answer_back(&t, &first);
    let rows = records(&path_of(&t, &back));
    assert_eq!(rows[0]["metadata"]["model"], "account-default");
    assert!(rows[0]["metadata"].get("account").is_none());
    assert!(initial.get("model").is_none() && initial.get("effort").is_none(), "{initial}");
    let req = last_start(&t);
    assert!(req.get("model").is_none() && req.get("effort").is_none(), "{req}");
}

#[test]
fn an_imported_electron_turn_with_its_account_only_in_the_route_id_keeps_that_account() {
    // Lane check of B07: Electron's older headers keep the account only inside `resolvedRouteId`
    // (`<runtime>-<model>-account:<id>`), so a reply to such a turn stays on that account, not the profile's.
    let id = "account_0123456789abcdef0123456789abcdef";
    let route = crate::native::recorded_turn_route(&json!({
        "runtime": "codex", "model": "gpt-5.5", "resolvedRouteId": format!("codex-gpt-5.5-account:{id}")
    }))
    .expect("a header naming its runtime has a route");
    assert_eq!(route.account.as_deref(), Some(id));
    let named = crate::native::recorded_turn_route(&json!({"runtime": "codex", "account": "account_ffffffffffffffffffffffffffffffff"})).unwrap();
    assert_eq!(named.account.as_deref(), Some("account_ffffffffffffffffffffffffffffffff"), "a named account wins");
}

/// The one who answers works in their own folder, never in the sender's: with none of their own, in the project the
/// exchange began in, not in the sender's private copy of it.
#[test]
fn a_teammate_asked_by_another_works_in_their_own_folder() {
    let t = Temp::new();
    profile(&t, "gpt-5.5", "high");
    let _hook = hooks::install(t.store(), codex_commands_hook(&t));
    let first = start_picked(&t, "gpt-5.5", None, None);
    let (senders, hers, open) = (t.0.join("work"), t.0.join("hers"), t.0.join("open"));
    for folder in [&hers, &open] {
        fs::create_dir_all(folder).unwrap();
    }
    set_open_folder(&t.store(), &open).unwrap();
    let ask_penny = |own: Option<&Path>| {
        let mut teammates = t.store().seeded_json("teammates.json", json!({})).unwrap();
        match own {
            Some(own) => teammates["teammates"][1]["folder"] = json!(own),
            None => drop(teammates["teammates"][1].as_object_mut().unwrap().remove("folder")),
        }
        t.store().save_json("teammates.json", &teammates).unwrap();
        let started = NativeRelayHost.start(StartRequest {
            prompt: "What do the rates look like?".into(), runtime: "codex".into(), mode: "ask".into(),
            model: None, effort: None, account: None, peer: NativeRelayHost.peer_context_for("tm_penny").unwrap(), follow_up_of: None,
            relay: crate::relay::RelayOrigin { hop: 1, last_mission_of: vec![("tm_codec".into(), first.clone())], ..Default::default() },
        });
        match started.unwrap() {
            StartResult::Started { mission_id, .. } => {
                finished(&mission_id);
                Ok(records(&path_of(&t, &mission_id))[0]["metadata"]["workspaceId"].clone())
            }
            StartResult::Refused { message } => Err(message),
            busy => panic!("{busy:?}"),
        }
    };
    let id = |folder: &Path| json!(crate::workspace_settings::workspace_id_for(&folder.canonicalize().unwrap()));
    assert_eq!(ask_penny(Some(&hers)).unwrap(), id(&hers));
    assert_eq!(ask_penny(None).unwrap(), id(&senders), "the exchange's project, not the one on screen");
    assert!(ask_penny(Some(&t.0.join("gone"))).unwrap_err().contains("not there"));
}

/// A long request handed to another agent goes by file into the conversation's own project, not the one on screen.
#[test]
fn a_conversations_long_request_is_kept_in_its_own_project() {
    let t = Temp::new();
    let _hook = hooks::install(t.store(), codex_commands_hook(&t));
    let (its_own, open) = (t.0.join("its-own"), t.0.join("open"));
    for folder in [&its_own, &open] {
        fs::create_dir_all(folder).unwrap();
    }
    let recorded = crate::folders::use_folder(&t.store(), &its_own, "2026-12-01T00:00:00Z").unwrap().id;
    set_open_folder(&t.store(), &open).unwrap();
    let real = |folder: Option<PathBuf>| folder.map(|f| f.canonicalize().unwrap());
    assert_eq!(real(project_it_worked_in(&t.store(), &json!({"workspaceId": recorded}))), real(Some(its_own.clone())));
    assert_eq!(real(project_it_worked_in(&t.store(), &json!({"workspaceId": "native"}))), real(Some(open.clone())));
    fs::remove_dir(&its_own).unwrap();
    assert_eq!(real(project_it_worked_in(&t.store(), &json!({"workspaceId": recorded}))), real(Some(open)));
}

/// The box shows the account the conversation is on. Changing only the level or the model there once sent the message
/// on the teammate's account, or on this computer's own.
#[test]
fn a_pick_that_names_no_account_stays_on_the_conversations() {
    let t = Temp::new();
    profile(&t, "gpt-5.5", "high");
    let store = t.store();
    let _hook = hooks::install(store.clone(), codex_commands_hook(&t));
    let work = accounts_for(&store).add("codex", "Work").unwrap().id;
    let first = start_picked(&t, "gpt-5.6-luna", Some("low"), Some(work.clone()));
    let reply = InProcess.send(
        Send { model: Some("gpt-5.6-luna".into()), effort: Some("high".into()), ..job(&t, Some(&first), "Continue.") },
        Origin { runtime: Some("codex".into()), ..from_composer() },
    ).unwrap();
    finished(&reply.conversation_id);
    let tip = real_tip(&first).unwrap();
    assert_ne!(tip, first);
    assert_eq!(records(&path_of(&t, &tip))[0]["metadata"]["account"], work);
    assert_eq!(last_start(&t)["effort"], "high");
    // Named, this computer's own sign-in is what it says.
    let own = InProcess.send(
        Send { model: Some("gpt-5.6-luna".into()), ..job(&t, Some(&first), "And now?") },
        Origin { runtime: Some("codex".into()), account: Some(None), ..from_composer() },
    ).unwrap();
    finished(&own.conversation_id);
    assert!(records(&path_of(&t, &real_tip(&first).unwrap()))[0]["metadata"].get("account").is_none());
}

/// App.tsx sends the route its box shows with an edited message too: the replaced turn's, not the teammate's saved one.
#[test]
fn an_edited_message_goes_on_the_route_of_the_turn_it_replaces() {
    let t = Temp::new();
    profile(&t, "gpt-5.5", "high");
    let store = t.store();
    let _hook = hooks::install(store.clone(), codex_commands_hook(&t));
    let work = accounts_for(&store).add("codex", "Work").unwrap().id;
    let first = start_picked(&t, "gpt-5.6-luna", Some("low"), Some(work.clone()));
    let edit = InProcess.send(
        Send { model: None, ..job(&t, Some(&first), "Do other work.") },
        Origin { rewind: Some(Rewind { tip: first.clone(), before: None, set_aside: vec![first.clone()] }), ..from_composer() },
    ).unwrap();
    finished(&edit.conversation_id);
    assert_ne!(edit.conversation_id, first);
    let metadata = records(&path_of(&t, &edit.conversation_id))[0]["metadata"].clone();
    assert_eq!((&metadata["model"], &metadata["account"]), (&json!("gpt-5.6-luna"), &json!(work)));
    assert_eq!(last_start(&t)["effort"], "low");
}
