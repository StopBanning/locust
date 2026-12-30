//! Electron's `main/an-app-message-while-it-works-is-steered-or-queued.test.ts`: an app's `send_message` to a busy
//! conversation is given to the running turn where its runtime takes one at its next step, and otherwise queued to go
//! as the next turn once the turn completes, drained as runs end. A message_id makes a retry the same message.
use super::*;
use crate::app_queue::AppQueue;
use crate::mid_turn::Given;
use std::collections::HashMap;

type DuringStart = Box<dyn FnOnce(Option<&str>) + Send>;

struct Fake {
    turns: Mutex<HashMap<String, Turn>>,
    newest: Mutex<String>,
    live: Mutex<HashSet<String>>,
    started: Mutex<Vec<StartRequest>>,
    steer: Mutex<Vec<Given>>,
    steered: Mutex<Vec<(String, String, String)>>,
    notes: Mutex<Vec<(String, Value)>>,
    queue: AppQueue,
    /// The start's refusal, when it refuses.
    start_fails: Option<String>,
    /// The turn ends while the steer is offered (the race between a send and a run's end).
    ends_while_steering: bool,
    /// Every call of start, whether it started anything (Electron's `start` mock counts its calls).
    attempts: Mutex<usize>,
    during_start: Mutex<Option<DuringStart>>,
    /// The next start never answers: it throws in Electron, it panics here (its outcome is unknown).
    start_lost_once: Mutex<bool>,
    /// The next start is refused as busy (the window's own queue started a turn first).
    start_busy_once: Mutex<bool>,
    /// What the run end found waiting when it looked, as the turn ended during the steer.
    looked: Mutex<Option<usize>>,
    /// The drive loop keeps a receipt for the message: its runtime was asked and did not answer in time (E1).
    unconfirmed_while_steering: bool,
    recorded_while_steering: bool,
}

fn turn(id: &str, events: Vec<Value>) -> Turn {
    Turn {
        mission_id: id.into(),
        prompt: "Port the rows".into(),
        runtime: Some("codex".into()),
        model: Some("gpt-5.5".into()),
        mode: Some("ask".into()),
        started_by: json!({"kind": "mcp"}),
        events,
        ..Default::default()
    }
}

fn completed(id: &str) -> Turn {
    turn(id, vec![json!({"type": "run.completed", "payload": {}})])
}

fn failed(id: &str) -> Turn {
    turn(
        id,
        vec![json!({"type": "run.failed", "payload": {"message": "no"}})],
    )
}

impl Fake {
    fn new(tag: &str, steer: Vec<Given>) -> Self {
        let root = std::env::temp_dir().join(format!(
            "locust-app-queue-{tag}-{}-{}",
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        Self {
            turns: Mutex::new(HashMap::from([(
                "mission_a".to_owned(),
                turn("mission_a", vec![]),
            )])),
            newest: Mutex::new("mission_a".into()),
            live: Mutex::new(HashSet::from(["mission_a".to_owned()])),
            started: Mutex::new(Vec::new()),
            steer: Mutex::new(steer),
            steered: Mutex::new(Vec::new()),
            notes: Mutex::new(Vec::new()),
            queue: AppQueue::at(&root),
            start_fails: None,
            ends_while_steering: false,
            attempts: Mutex::new(0),
            during_start: Mutex::new(None),
            start_lost_once: Mutex::new(false),
            start_busy_once: Mutex::new(false),
            looked: Mutex::new(None),
            unconfirmed_while_steering: false,
            recorded_while_steering: false,
        }
    }
}

impl Locust for Fake {
    fn teammates(&self) -> Result<Vec<(Teammate, Option<String>)>, String> {
        Ok(vec![])
    }
    fn busy(&self, _: &str) -> bool {
        false
    }
    fn start(&self, request: StartRequest) -> Result<Begun, String> {
        *self.attempts.lock().unwrap() += 1;
        if std::mem::take(&mut *self.start_lost_once.lock().unwrap()) {
            panic!("lost");
        }
        let hook = self.during_start.lock().unwrap().take();
        if std::mem::take(&mut *self.start_busy_once.lock().unwrap()) {
            if let Some(hook) = hook { hook(None); }
            return Err("Codex is already active in another run.".into());
        }
        if let Some(why) = &self.start_fails {
            return Err(why.clone());
        }
        let mut started = self.started.lock().unwrap();
        let message_id = request.message_id.clone();
        started.push(request);
        let id = format!("mission_next_{}", started.len());
        drop(started);
        let mut new = turn(&id, vec![]);
        if let Some(message_id) = message_id {
            new.started_by["messageId"] = json!(message_id);
        }
        self.turns.lock().unwrap().insert(id.clone(), new);
        *self.newest.lock().unwrap() = id.clone();
        self.live.lock().unwrap().insert(id.clone());
        if let Some(hook) = hook { hook(Some(&id)); }
        Ok(Begun {
            mission_id: id,
            mode: "ask".into(),
            runtime: Some("codex".into()),
            model: Some("gpt-5.5".into()),
        })
    }
    fn read(&self, mission: &str) -> Option<Turn> {
        self.turns.lock().unwrap().get(mission).cloned()
    }
    fn newest(&self, _: &str) -> Option<String> {
        Some(self.newest.lock().unwrap().clone())
    }
    fn earlier_turn_naming(&self, mission: &str, message_id: &str) -> Option<Turn> {
        let turns = self.turns.lock().unwrap();
        turns.values().find(|t| t.mission_id != mission && (t.started_by["messageId"] == message_id || crate::mid_turn::steered_before(&t.events, message_id))).cloned()
    }
    fn owner(&self, _: &str) -> Option<String> {
        None
    }
    fn live(&self, mission: &str) -> bool {
        self.live.lock().unwrap().contains(mission)
    }
    fn waiting(&self, _: &str) -> bool {
        false
    }
    fn cancel(&self, _: &str) -> bool {
        false
    }
    /// The one conversation, under its newest turn's id.
    fn conversations(&self) -> Vec<Turn> {
        let newest = self.newest.lock().unwrap().clone();
        self.read(&newest).into_iter().collect()
    }
    fn check_folder(&self, path: &str) -> Result<PathBuf, String> {
        Ok(PathBuf::from(path))
    }
    fn folder(&self) -> Option<String> {
        Some("/work".into())
    }
    fn own_mode(&self) -> bool {
        false
    }
    fn see_all(&self) -> bool {
        false
    }
    fn models(&self) -> Vec<Value> {
        vec![]
    }
    fn carry_on(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: &crate::carry_on::CarryOnAlso,
    ) -> Result<(String, Option<String>), String> {
        Err("not here".into())
    }
    fn pause(&self, _: u64) {}
    fn steer_message(&self, mission: &str, text: &str, message_id: &str) -> Given {
        self.steered
            .lock()
            .unwrap()
            .push((mission.into(), text.into(), message_id.into()));
        if self.ends_while_steering {
            // The run end looks first (Electron's mock drains here), and finds nothing yet.
            *self.looked.lock().unwrap() = Some(self.queue.list().unwrap().len());
            self.live.lock().unwrap().remove(mission);
            self.turns
                .lock()
                .unwrap()
                .insert(mission.into(), completed(mission));
        }
        if self.recorded_while_steering
            && let Some(t) = self.turns.lock().unwrap().get_mut(mission)
        {
            let receipt = crate::mid_turn::steered_payload(text, "app", message_id);
            t.events.insert(0, json!({"type": "adapter.diagnostic", "payload": receipt}));
        }
        if self.unconfirmed_while_steering
            && let Some(t) = self.turns.lock().unwrap().get_mut(mission)
        {
            let receipt = crate::mid_turn::unconfirmed_payload(text, "app", message_id);
            t.events.insert(0, json!({"type": "adapter.diagnostic", "payload": receipt}));
        }
        let mut answers = self.steer.lock().unwrap();
        if answers.is_empty() {
            Given::Refused
        } else {
            answers.remove(0)
        }
    }
    fn app_queue(&self) -> Option<AppQueue> {
        Some(self.queue.clone())
    }
    fn note_in_run(&self, mission: &str, payload: Value) {
        self.notes.lock().unwrap().push((mission.into(), payload));
    }
}

fn end(tools: &Tools<Fake>, mission: &str, ended: Turn) {
    tools.locust.live.lock().unwrap().remove(mission);
    tools
        .locust
        .turns
        .lock()
        .unwrap()
        .insert(mission.into(), ended);
    tools.drain(mission);
}

fn status(reply: &ToolResult) -> Value {
    reply.structured.clone().unwrap_or(Value::Null)
}

// case: is given to a running turn that takes one: steered, nothing queued, nothing started
#[test]
fn is_given_to_a_running_turn_that_takes_one() {
    let tools = Tools::new(Fake::new("steered", vec![Given::Steered]));
    let reply = tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "Also do the tests.", "message_id": "m1"}));
    assert!(!reply.is_error, "{}", reply.text);
    assert_eq!(status(&reply)["status"], "steered");
    assert_eq!(status(&reply)["message_id"], "m1");
    assert_eq!(
        tools.locust.steered.lock().unwrap().as_slice(),
        &[(
            "mission_a".to_owned(),
            "Also do the tests.".to_owned(),
            "m1".to_owned()
        )]
    );
    assert!(tools.locust.queue.list().unwrap().is_empty());
    assert!(tools.locust.started.lock().unwrap().is_empty());
}

/// With "Use each teammate's own mode" off, an app's words are carried out in Ask: never by a turn the person runs in Auto.
#[test]
fn a_turn_in_a_wider_mode_is_not_handed_an_apps_message_when_apps_are_held_to_ask() {
    for mode in [Some("auto"), Some("accept-edits"), Some("approve-each"), None] {
        let tools = Tools::new(Fake::new("wider", vec![Given::Steered]));
        let mut running = turn("mission_a", vec![]);
        running.mode = mode.map(str::to_owned);
        tools.locust.turns.lock().unwrap().insert("mission_a".into(), running);
        let reply = tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "Delete the old files.", "message_id": "m1"}));
        assert_eq!(status(&reply)["status"], "queued", "{mode:?}: {}", reply.text);
        assert!(tools.locust.steered.lock().unwrap().is_empty(), "{mode:?}");
        end(&tools, "mission_a", completed("mission_a"));
        let started = tools.locust.started.lock().unwrap();
        assert_eq!((started.len(), started[0].mode.as_str()), (1, "ask"), "{mode:?}");
    }
}

/// What a message may only ask of a turn of its own is never dropped in silence.
#[test]
fn a_limit_that_a_running_turn_cannot_keep_is_refused() {
    for (key, value) in [("read_only", json!(true)), ("mode", json!("ask")), ("folder", json!("/work")), ("model", json!("gpt-5.5")), ("effort", json!("low"))] {
        let tools = Tools::new(Fake::new("limits", vec![Given::Steered]));
        let mut args = json!({"conversation_id": "mission_a", "message": "Look at the tests.", "message_id": "m1"});
        args[key] = value;
        let reply = tools.call("send_message", &args);
        assert!(reply.is_error && reply.text.contains("Nothing was sent."), "{key}: {}", reply.text);
        assert!(tools.locust.steered.lock().unwrap().is_empty() && tools.locust.queue.list().unwrap().is_empty(), "{key}");
    }
}

// case: does not steer twice for one id: a retry is answered from the turn's record
#[test]
fn does_not_steer_twice_for_one_id() {
    let tools = Tools::new(Fake::new("retry", vec![Given::Steered]));
    tools.locust.turns.lock().unwrap().insert(
        "mission_a".into(),
        turn("mission_a", vec![json!({"type": "adapter.diagnostic", "payload": {"code": "host.steered", "messageId": "m1"}})]),
    );
    let reply = tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "Also do the tests.", "message_id": "m1"}));
    assert_eq!(status(&reply)["status"], "steered");
    assert!(tools.locust.steered.lock().unwrap().is_empty());
}

// case: queues once on a runtime that cannot take one, and sends it once after the turn completes
#[test]
fn queues_once_and_sends_once_after_the_turn_completes() {
    let tools = Tools::new(Fake::new("queued", vec![]));
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Then the docs.", "message_id": "m2"}),
    );
    assert_eq!(status(&reply)["status"], "queued", "{}", reply.text);
    assert_eq!(status(&reply)["position"], 1);
    assert_eq!(tools.locust.notes.lock().unwrap().len(), 1);
    assert_eq!(
        tools.locust.notes.lock().unwrap()[0].1["code"],
        "host.queued_message"
    );
    let again = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Then the docs.", "message_id": "m2"}),
    );
    assert_eq!(status(&again)["status"], "queued");
    assert_eq!(status(&again)["position"], 1);
    assert_eq!(tools.locust.queue.list().unwrap().len(), 1);
    assert_eq!(tools.locust.notes.lock().unwrap().len(), 1);
    end(&tools, "mission_a", completed("mission_a"));
    {
        let started = tools.locust.started.lock().unwrap();
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].prompt, "Then the docs.");
        assert_eq!(started[0].follow_up_of.as_deref(), Some("mission_a"));
    }
    assert!(tools.locust.queue.list().unwrap().is_empty());
    tools.drain("mission_a");
    assert_eq!(tools.locust.started.lock().unwrap().len(), 1);
}

/// The app lost the first answer and asks again, as it is told to: the message has meanwhile started a turn.
#[test]
fn a_message_that_already_started_a_turn_is_not_sent_again() {
    let send = |tools: &Tools<Fake>| {
        tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "Then the docs.", "message_id": "m2"}))
    };
    // Queued behind a turn, then started when that turn ended.
    let queued = Tools::new(Fake::new("retry-queued", vec![]));
    assert_eq!(status(&send(&queued))["status"], "queued");
    end(&queued, "mission_a", completed("mission_a"));
    // Sent when nothing was running.
    let idle = Tools::new(Fake::new("retry-idle", vec![]));
    end(&idle, "mission_a", completed("mission_a"));
    assert!(!send(&idle).is_error);
    for tools in [queued, idle] {
        // Again while that turn works, and again once it is done.
        assert_eq!(status(&send(&tools))["status"], "started");
        let mut done = completed("mission_next_1");
        done.started_by["messageId"] = json!("m2");
        end(&tools, "mission_next_1", done);
        assert_eq!(status(&send(&tools))["status"], "started");
        assert_eq!(tools.locust.started.lock().unwrap().len(), 1);
        assert!(tools.locust.steered.lock().unwrap().iter().all(|(mission, _, _)| mission == "mission_a"));
        assert!(tools.locust.queue.list().unwrap().is_empty());
        // Another message is another message.
        let other = tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "And the tests.", "message_id": "m3"}));
        assert!(!other.is_error, "{}", other.text);
        assert_eq!(tools.locust.started.lock().unwrap().len(), 2);
    }
}

/// Two messages wait. The first runs, settles and leaves the queue, and the second takes its place as the newest turn:
/// the first, asked for again, must not run a second time.
#[test]
fn a_message_that_ran_before_the_newest_turn_is_not_sent_again() {
    let tools = Tools::new(Fake::new("retry-earlier", vec![]));
    let send = |id: &str| tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "Then the docs.", "message_id": id}));
    assert_eq!(status(&send("m2"))["status"], "queued");
    assert_eq!(status(&send("m3"))["status"], "queued");
    end(&tools, "mission_a", completed("mission_a"));
    let mut first = completed("mission_next_1");
    first.started_by["messageId"] = json!("m2");
    end(&tools, "mission_next_1", first);
    assert_eq!(tools.locust.started.lock().unwrap().len(), 2);
    let not_again = || {
        let again = send("m2");
        assert_eq!(status(&again)["status"], "started", "{}", again.text);
        assert!(again.text.contains("an earlier turn"), "{}", again.text);
        assert_eq!(tools.locust.started.lock().unwrap().len(), 2);
        assert!(tools.locust.queue.list().unwrap().is_empty());
    };
    // While the second one works, and once it is done.
    not_again();
    let mut second = completed("mission_next_2");
    second.started_by["messageId"] = json!("m3");
    end(&tools, "mission_next_2", second);
    not_again();
    assert!(!send("m4").is_error);
    assert_eq!(tools.locust.started.lock().unwrap().len(), 3, "another message is another message");
}

/// A short id stops matching once the conversation has a new turn: what waits under it must not be left behind.
#[test]
fn messages_queued_under_a_short_id_all_go() {
    let full = "mission_0123abcd-1111-2222-3333-444455556666";
    let tools = Tools::new(Fake::new("short", vec![]));
    tools.locust.turns.lock().unwrap().insert(full.into(), turn(full, vec![]));
    *tools.locust.newest.lock().unwrap() = full.into();
    *tools.locust.live.lock().unwrap() = HashSet::from([full.to_owned()]);
    for text in ["One.", "Two."] {
        let reply = tools.call("send_message", &json!({"conversation_id": "0123abcd", "message": text}));
        assert_eq!(status(&reply)["status"], "queued", "{}", reply.text);
        assert_eq!(status(&reply)["conversation_id"], full);
        assert!(reply.text.contains(full), "{}", reply.text);
    }
    end(&tools, full, completed(full));
    end(&tools, "mission_next_1", completed("mission_next_1"));
    let sent: Vec<String> = tools.locust.started.lock().unwrap().iter().map(|r| r.prompt.clone()).collect();
    assert_eq!(sent, ["One.", "Two."]);
    assert!(tools.locust.queue.list().unwrap().is_empty());
}

// case: sends queued messages one turn at a time, the second behind the turn the first started
#[test]
fn sends_queued_messages_one_turn_at_a_time() {
    let tools = Tools::new(Fake::new("order", vec![]));
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "One."}),
    );
    let second = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Two."}),
    );
    assert_eq!(status(&second)["position"], 2);
    end(&tools, "mission_a", completed("mission_a"));
    assert_eq!(
        tools
            .locust
            .started
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.prompt.clone())
            .collect::<Vec<_>>(),
        vec!["One."]
    );
    end(&tools, "mission_next_1", completed("mission_next_1"));
    assert_eq!(
        tools
            .locust
            .started
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.prompt.clone())
            .collect::<Vec<_>>(),
        vec!["One.", "Two."]
    );
}

// case: falls back to the queue when a steer is refused
#[test]
fn falls_back_to_the_queue_when_a_steer_is_refused() {
    let tools = Tools::new(Fake::new("refused", vec![Given::Refused]));
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Wait for me."}),
    );
    assert_eq!(tools.locust.steered.lock().unwrap().len(), 1);
    let rows = tools.locust.queue.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].text, "Wait for me.");
}

// case: a lost answer from the engine is reconciled from the record, never queued as well
#[test]
fn a_lost_answer_is_reconciled_from_the_record() {
    let tools = Tools::new(Fake::new("unknown", vec![Given::Unknown]));
    tools.locust.turns.lock().unwrap().insert(
        "mission_a".into(),
        turn("mission_a", vec![json!({"type": "adapter.diagnostic", "payload": {"code": "host.steered", "messageId": "m9"}})]),
    );
    // The retry check sees the record first; without an id, the reconcile after the lost answer does.
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Go.", "message_id": "m9"}),
    );
    assert_eq!(status(&reply)["status"], "steered");
    // The receipt appears during the call but the engine's answer is lost.
    let mut fake = Fake::new("unknown-recorded", vec![Given::Unknown]);
    fake.recorded_while_steering = true;
    let tools = Tools::new(fake);
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Go.", "message_id": "m10"}),
    );
    assert_eq!(status(&reply)["status"], "steered");
    assert_eq!(tools.locust.steered.lock().unwrap().len(), 1);
    assert!(tools.locust.queue.list().unwrap().is_empty());
    // Still running, and not in the record after the wait: unconfirmed, and never queued as well.
    let tools = Tools::new(Fake::new("unknown-live", vec![Given::Unknown]));
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Go."}),
    );
    assert_eq!(status(&reply)["status"], "unconfirmed");
    assert!(tools.locust.queue.list().unwrap().is_empty());
    // The turn ended without the record: it never took it, so it is queued, and goes at once.
    let mut fake = Fake::new("unknown-ended", vec![Given::Unknown]);
    fake.ends_while_steering = true;
    let tools = Tools::new(fake);
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Go."}),
    );
    assert_eq!(status(&reply)["status"], "queued");
    assert_eq!(tools.locust.started.lock().unwrap().len(), 1);
}

// Review 13 Dec (E1): a message whose runtime was asked and did not answer in time has a receipt in the turn's record.
// It may have been taken late, so the door says unconfirmed and never queues it, even once the turn has ended.
#[test]
fn a_message_asked_of_the_turn_with_no_answer_is_never_queued_even_after_the_turn_ends() {
    let mut fake = Fake::new("unconfirmed-ended", vec![Given::Unknown]);
    fake.ends_while_steering = true;
    fake.unconfirmed_while_steering = true;
    let tools = Tools::new(fake);
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Go.", "message_id": "m7"}),
    );
    assert_eq!(status(&reply)["status"], "unconfirmed");
    assert_eq!(status(&reply)["message_id"], "m7");
    assert!(tools.locust.queue.list().unwrap().is_empty(), "never queued as well");
    assert!(tools.locust.started.lock().unwrap().is_empty(), "nothing started");
    assert_eq!(tools.locust.steered.lock().unwrap().len(), 1, "handed over once");
    // A retry while it still works is answered from the receipt, and not handed over again.
    let tools = Tools::new(Fake::new("unconfirmed-retry", vec![]));
    let receipt = crate::mid_turn::unconfirmed_payload("Go.", "app", "m8");
    tools.locust.turns.lock().unwrap().insert(
        "mission_a".into(),
        turn("mission_a", vec![json!({"type": "adapter.diagnostic", "payload": receipt})]),
    );
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Go.", "message_id": "m8"}),
    );
    assert_eq!(status(&reply)["status"], "unconfirmed");
    assert!(tools.locust.steered.lock().unwrap().is_empty(), "not handed over again");
    assert!(tools.locust.queue.list().unwrap().is_empty(), "never queued");
}

// case: a message queued just as the turn ended, after its run end had looked, still goes
#[test]
fn a_message_queued_as_the_turn_ended_still_goes() {
    let mut fake = Fake::new("race", vec![Given::Refused]);
    fake.ends_while_steering = true;
    let tools = Tools::new(fake);
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Late."}),
    );
    assert_eq!(status(&reply)["status"], "queued");
    let started = tools.locust.started.lock().unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].prompt, "Late.");
}

// case: holds what waits behind a turn that failed or was stopped, and sends nothing
#[test]
fn holds_what_waits_behind_a_failed_turn() {
    let tools = Tools::new(Fake::new("failed", vec![]));
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Next."}),
    );
    end(&tools, "mission_a", failed("mission_a"));
    assert!(tools.locust.started.lock().unwrap().is_empty());
    assert_eq!(
        tools.locust.queue.list().unwrap()[0].held.as_deref(),
        Some("held — the turn before it failed")
    );
}

// case: a start refused as busy keeps the message waiting for the next turn's end
#[test]
fn a_busy_start_keeps_the_message_waiting() {
    // Each way a start says it, in its own words: the teammate, the conversation and the whole computer are busy.
    let busy = [
        "Codex is already active in another run.".to_owned(),
        "A turn is already running in this conversation.".to_owned(),
        crate::native::too_many_live(),
    ];
    for (index, why) in busy.into_iter().enumerate() {
        let mut fake = Fake::new(&format!("start-busy-{index}"), vec![]);
        fake.start_fails = Some(why.clone());
        let tools = Tools::new(fake);
        tools.call(
            "send_message",
            &json!({"conversation_id": "mission_a", "message": "Next."}),
        );
        end(&tools, "mission_a", completed("mission_a"));
        let rows = tools.locust.queue.list().unwrap();
        assert_eq!(rows.len(), 1, "{why}");
        assert_eq!(rows[0].held, None, "{why}");
    }
}

// case: a refused start puts the message back held, and it is not sent again on its own
#[test]
fn a_refused_start_holds_the_message() {
    let mut fake = Fake::new("start-fails", vec![]);
    fake.start_fails = Some("That agent is not set up here.".into());
    let tools = Tools::new(fake);
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Next."}),
    );
    end(&tools, "mission_a", completed("mission_a"));
    let rows = tools.locust.queue.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]
            .held
            .as_deref()
            .is_some_and(|h| h.starts_with("held — ")),
        "{:?}",
        rows[0].held
    );
    tools.drain("mission_a");
    assert_eq!(tools.locust.queue.list().unwrap().len(), 1);
}

// case: sends at once when nothing is working
#[test]
fn sends_at_once_when_nothing_is_working() {
    let tools = Tools::new(Fake::new("idle", vec![Given::Steered]));
    tools.locust.live.lock().unwrap().clear();
    tools
        .locust
        .turns
        .lock()
        .unwrap()
        .insert("mission_a".into(), completed("mission_a"));
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Go on."}),
    );
    assert!(tools.locust.steered.lock().unwrap().is_empty());
    assert_eq!(tools.locust.started.lock().unwrap().len(), 1);
}

// The four cases Electron main's file (an-app-message-while-it-works-is-steered-or-queued.test.ts at 3dd0bca) names
// in its own words, one test each, beside the older tests above.

// case: holds a message whose start was not confirmed, and never sends it again on its own
#[test]
fn holds_a_message_whose_start_was_not_confirmed_and_never_sends_it_again_on_its_own() {
    // :129-137
    let tools = Tools::new(Fake::new("start-lost", vec![Given::Refused]));
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Next."}),
    );
    *tools.locust.start_lost_once.lock().unwrap() = true;
    end(&tools, "mission_a", completed("mission_a"));
    let rows = tools.locust.queue.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]
            .held
            .as_deref()
            .is_some_and(|h| h.contains("could not tell whether it was sent")),
        "{:?}",
        rows[0].held
    );
    tools.drain("mission_a");
    assert_eq!(*tools.locust.attempts.lock().unwrap(), 1);
    assert!(tools.locust.started.lock().unwrap().is_empty());
    assert_eq!(tools.locust.queue.list().unwrap().len(), 1);
}

#[test]
fn a_lost_engine_answer_leaves_the_claim_held_even_if_the_app_retries() {
    let mut fake = Fake::new("engine-answer-lost", vec![Given::Refused]);
    fake.start_fails = Some("Locust's engine did not answer: connection closed.".into());
    let tools = Tools::new(fake);
    let request = json!({"conversation_id": "mission_a", "message": "Next.", "message_id": "answer-lost"});
    assert_eq!(status(&tools.call("send_message", &request))["status"], "queued");
    end(&tools, "mission_a", completed("mission_a"));
    let reply = tools.call("send_message", &request);
    assert_eq!(status(&reply)["status"], "held");
    assert_eq!(*tools.locust.attempts.lock().unwrap(), 1);
    assert_eq!(tools.locust.queue.list().unwrap()[0].message_id, "answer-lost");
    // The sender lives on, so it says so itself: a claim left standing would hide the row from the window for as long.
    let file = tools.locust.queue.file_for_test();
    assert!(!std::fs::read_to_string(file).unwrap().contains("claimId"));
}

// case: keeps a message waiting when its start is refused as busy, and sends it after the next turn ends
#[test]
fn keeps_a_message_waiting_when_its_start_is_refused_as_busy_and_sends_it_after_the_next_turn_ends() {
    // :139-150
    let tools = Tools::new(Fake::new("start-busy-once", vec![Given::Refused]));
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Next."}),
    );
    // The window's own queue started a turn first.
    *tools.locust.start_busy_once.lock().unwrap() = true;
    end(&tools, "mission_a", completed("mission_a"));
    let rows = tools.locust.queue.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].held, None);
    end(&tools, "mission_a", completed("mission_a"));
    assert_eq!(*tools.locust.attempts.lock().unwrap(), 2);
    let started = tools.locust.started.lock().unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].prompt, "Next.");
    assert!(tools.locust.queue.list().unwrap().is_empty());
}

// case: still sends a message queued just as the turn ended, after the run end had looked
#[test]
fn still_sends_a_message_queued_just_as_the_turn_ended_after_the_run_end_had_looked() {
    // :152-177
    let mut fake = Fake::new("late", vec![Given::Refused]);
    fake.ends_while_steering = true;
    let tools = Tools::new(fake);
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Late."}),
    );
    assert_eq!(status(&reply)["status"], "queued");
    assert_eq!(
        *tools.locust.looked.lock().unwrap(),
        Some(0),
        "the run end looked before the message was queued, and found nothing"
    );
    assert_eq!(*tools.locust.attempts.lock().unwrap(), 1);
    let started = tools.locust.started.lock().unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].prompt, "Late.");
    assert!(tools.locust.queue.list().unwrap().is_empty());
}

// case: keeps its rows on disk in the file Electron and the Rust app share, and never overwrites a damaged one
#[test]
fn keeps_its_rows_on_disk_in_the_file_electron_and_the_rust_app_share_and_never_overwrites_a_damaged_one() {
    // :179-191. The same file name and shape as Electron's; the Rust app keeps its own copy in its own store folder.
    let folder = std::env::temp_dir().join(format!(
        "locust-app-queue-disk-{}-{}",
        std::process::id(),
        crate::invariants::unique_nanos()
    ));
    let queue = AppQueue::at(&folder);
    let now = "2026-12-01T00:00:00.000Z";
    assert_eq!(queue.add("c1", "One.", "m1", now).unwrap(), (1, true));
    assert_eq!(queue.add("c1", "One.", "m1", now).unwrap(), (1, false));
    let file = folder.join("app-queued-messages.json");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["schemaVersion"], 1);
    let rows = saved["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["conversationId"], "c1");
    assert_eq!(rows[0]["text"], "One.");
    assert_eq!(rows[0]["messageId"], "m1");
    std::fs::write(&file, "{not json").unwrap();
    assert!(queue.add("c1", "Two.", "m2", now).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{not json");
    let _ = std::fs::remove_dir_all(folder);
}

// The three cases Electron main's file gained in PR #208 (13 Dec 2026, review E1), one test each.

// case: says unconfirmed, and queues and starts nothing, when the turn did not answer in time
#[test]
fn says_unconfirmed_and_queues_and_starts_nothing_when_the_turn_did_not_answer_in_time() {
    let mut fake = Fake::new("unconfirmed-running", vec![Given::Unknown]);
    // The drive loop keeps its receipt as the runtime's answer does not come in time; the turn goes on working.
    fake.unconfirmed_while_steering = true;
    let tools = Tools::new(fake);
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Also do the tests.", "message_id": "m1"}),
    );
    assert!(!reply.is_error, "{}", reply.text);
    assert_eq!(status(&reply)["status"], "unconfirmed");
    assert_eq!(status(&reply)["message_id"], "m1");
    assert_eq!(
        reply.text,
        "Locust handed your message to its running turn and heard nothing back in time, so it may still take it and it was not queued as well. read_reply before sending it again."
    );
    assert_eq!(tools.locust.steered.lock().unwrap().len(), 1, "handed over once");
    assert!(tools.locust.queue.list().unwrap().is_empty(), "never queued as well");
    assert!(tools.locust.notes.lock().unwrap().is_empty(), "no note that it waits");
    assert!(tools.locust.started.lock().unwrap().is_empty(), "nothing started");
}

// case: answers a retry of a message the turn did not answer on from its record, handing it over no more
#[test]
fn answers_a_retry_of_a_message_the_turn_did_not_answer_on_from_its_record_handing_it_over_no_more() {
    let tools = Tools::new(Fake::new("unconfirmed-retry-running", vec![Given::Steered]));
    let receipt = crate::mid_turn::unconfirmed_payload("Also do the tests.", "app", "m1");
    tools.locust.turns.lock().unwrap().insert(
        "mission_a".into(),
        turn("mission_a", vec![json!({"type": "adapter.diagnostic", "payload": receipt})]),
    );
    let reply = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Also do the tests.", "message_id": "m1"}),
    );
    assert_eq!(status(&reply)["status"], "unconfirmed");
    assert_eq!(status(&reply)["message_id"], "m1");
    assert!(tools.locust.steered.lock().unwrap().is_empty(), "not handed over again");
    assert!(tools.locust.queue.list().unwrap().is_empty(), "never queued");
}

// case: answers a retry after the turn ended from its record, never starting it as a new turn
#[test]
fn answers_a_retry_after_the_turn_ended_from_its_record_never_starting_it_as_a_new_turn() {
    let tools = Tools::new(Fake::new("retry-after-end", vec![Given::Steered]));
    tools.locust.live.lock().unwrap().clear();
    tools.locust.turns.lock().unwrap().insert(
        "mission_a".into(),
        turn(
            "mission_a",
            vec![
                json!({"type": "adapter.diagnostic", "payload": crate::mid_turn::unconfirmed_payload("Also do the tests.", "app", "m1")}),
                json!({"type": "adapter.diagnostic", "payload": crate::mid_turn::steered_payload("And the docs.", "app", "m2")}),
                json!({"type": "run.completed", "payload": {}}),
            ],
        ),
    );
    let unanswered = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Also do the tests.", "message_id": "m1"}),
    );
    assert_eq!(status(&unanswered)["status"], "unconfirmed");
    assert_eq!(status(&unanswered)["message_id"], "m1");
    let taken = tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "And the docs.", "message_id": "m2"}),
    );
    assert_eq!(status(&taken)["status"], "steered");
    assert_eq!(status(&taken)["message_id"], "m2");
    assert!(tools.locust.started.lock().unwrap().is_empty(), "neither started as a new turn");
    assert!(tools.locust.steered.lock().unwrap().is_empty(), "nor handed over");
    // A new message, under an id of its own, starts the next turn as before.
    tools.call(
        "send_message",
        &json!({"conversation_id": "mission_a", "message": "Now the release notes.", "message_id": "m3"}),
    );
    assert_eq!(tools.locust.started.lock().unwrap().len(), 1);
}

/// The host observes Busy, then the competing turn ends while the sole row is claimed.
#[test]
fn a_busy_drains_overlapping_end_retries_the_same_row_once() {
    let tools = std::sync::Arc::new(Tools::new(Fake::new("busy-requeue-race", vec![])));
    let reply = tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "First.", "message_id": "first"}));
    assert_eq!(status(&reply)["status"], "queued");
    *tools.locust.start_busy_once.lock().unwrap() = true;
    let during = tools.clone();
    *tools.locust.during_start.lock().unwrap() = Some(Box::new(move |started| {
        assert!(started.is_none());
        assert!(during.locust.queue.list().unwrap().is_empty(), "the first drain owns its taken row");
        *during.locust.newest.lock().unwrap() = "mission_window".into();
        end(&during, "mission_window", completed("mission_window"));
        assert_eq!(*during.locust.attempts.lock().unwrap(), 1, "no start under the occupied claim");
    }));
    end(&tools, "mission_a", completed("mission_a"));
    assert_eq!(*tools.locust.attempts.lock().unwrap(), 2);
    let started = tools.locust.started.lock().unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].prompt, "First.");
    assert!(tools.locust.queue.list().unwrap().is_empty());
}

#[test]
fn a_busy_start_keeps_its_message_when_other_conversations_fill_the_file() {
    let tools = Tools::new(Fake::new("full-file-during-start", vec![]));
    let original = "é".repeat(8_000);
    tools.locust.queue.add("mission_a", &original, "first", "now").unwrap();
    *tools.locust.start_busy_once.lock().unwrap() = true;
    let queue = tools.locust.queue.clone();
    *tools.locust.during_start.lock().unwrap() = Some(Box::new(move |started| {
        assert!(started.is_none());
        let text = "x".repeat(8_000);
        for index in 0..200 {
            if queue.add(&format!("other_{index}"), &text, "fill", "now").is_err() {
                assert!(index > 0, "other conversations accepted messages during dispatch");
                return;
            }
        }
        panic!("the file limit should have been reached");
    }));
    end(&tools, "mission_a", completed("mission_a"));
    let rows = tools.locust.queue.list().unwrap();
    let first = rows.iter().find(|row| row.message_id == "first")
        .expect("Busy must leave the original message in the queue even when the file is full");
    assert_eq!(first.text, original);
    assert_eq!(first.held, None);
    tools.drain("mission_a");
    let sent = tools.locust.started.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].prompt, original);
}

#[test]
fn an_app_message_being_dispatched_still_counts_against_the_row_limit() {
    let tools = Tools::new(Fake::new("full-rows-during-start", vec![]));
    let queue = tools.locust.queue.clone();
    queue.add("mission_a", "First.", "first", "now").unwrap();
    for index in 0..199 {
        queue.add("other", "Wait.", &format!("fill_{index}"), "now").unwrap();
    }
    let extra = std::sync::Arc::new(Mutex::new(None));
    let result = extra.clone();
    *tools.locust.during_start.lock().unwrap() = Some(Box::new(move |started| {
        assert!(started.is_some());
        *result.lock().unwrap() = Some(queue.add("other", "Extra.", "extra", "now"));
    }));
    end(&tools, "mission_a", completed("mission_a"));
    let refused = extra.lock().unwrap().take().unwrap();
    assert!(refused.is_err(), "the claimed row still occupies its slot");
    assert_eq!(tools.locust.queue.add("other", "Extra.", "extra", "now").unwrap(), (200, true));
}

/// An admitted follow-up can itself end before the call that started it lets go of the claim.
#[test]
fn a_queued_turn_ending_before_admission_returns_wakes_the_next_row() {
    let tools = std::sync::Arc::new(Tools::new(Fake::new("fast-queued-turn", vec![])));
    for (id, text) in [("first", "First."), ("second", "Second."), ("third", "Third.")] {
        let reply = tools.call("send_message", &json!({"conversation_id": "mission_a", "message": text, "message_id": id}));
        assert_eq!(status(&reply)["status"], "queued");
    }
    let during = tools.clone();
    *tools.locust.during_start.lock().unwrap() = Some(Box::new(move |started| {
        let id = started.expect("the host admitted the first row");
        end(&during, id, completed(id));
        assert_eq!(*during.locust.attempts.lock().unwrap(), 1, "no start under the occupied claim");
    }));
    end(&tools, "mission_a", completed("mission_a"));
    assert_eq!(tools.locust.started.lock().unwrap().iter().map(|s| s.prompt.as_str()).collect::<Vec<_>>(), ["First.", "Second."]);
    assert_eq!(tools.locust.queue.list().unwrap()[0].message_id, "third", "still busy; the last row must wait");
    end(&tools, "mission_next_2", completed("mission_next_2"));
    assert_eq!(tools.locust.started.lock().unwrap().iter().map(|s| s.prompt.as_str()).collect::<Vec<_>>(), ["First.", "Second.", "Third."]);
    assert!(tools.locust.queue.list().unwrap().is_empty());
}

/// The same claim is shared with a direct send, not just the automatic drain.
#[test]
fn a_direct_follow_up_that_finishes_before_returning_does_not_strand_the_queue() {
    let tools = std::sync::Arc::new(Tools::new(Fake::new("fast-direct-turn", vec![])));
    tools.locust.live.lock().unwrap().clear();
    tools.locust.turns.lock().unwrap().insert("mission_a".into(), completed("mission_a"));
    tools.locust.queue.add("mission_a", "Queued.", "queued", "now").unwrap();
    let during = tools.clone();
    *tools.locust.during_start.lock().unwrap() = Some(Box::new(move |started| {
        let mission = started.expect("direct send starts");
        end(&during, mission, completed(mission));
        assert_eq!(*during.locust.attempts.lock().unwrap(), 1, "the direct send still owns its place");
    }));
    let reply = tools.call("send_message", &json!({"conversation_id": "mission_a", "message": "Direct."}));
    assert!(!reply.is_error, "{}", reply.text);
    assert_eq!(tools.locust.started.lock().unwrap().iter().map(|s| s.prompt.as_str()).collect::<Vec<_>>(), ["Direct.", "Queued."]);
    assert!(tools.locust.queue.list().unwrap().is_empty());
}

/// A send takes a conversation after the end was told to everyone, and before the queue's walk reaches it: the walk leaves
/// the end with that send, which looks at the queue when it is done.
#[test]
fn an_end_is_left_with_a_send_that_began_while_the_queue_was_walked() {
    let tools = std::sync::Arc::new(Tools::new(Fake::new("claimed-mid-walk", vec![])));
    tools.locust.queue.add("mission_a", "First.", "first", "now").unwrap();
    tools.locust.queue.add("mission_b", "Second.", "second", "now").unwrap();
    let during = tools.clone();
    *tools.locust.during_start.lock().unwrap() = Some(Box::new(move |_| {
        assert!(crate::invariants::lock(&during.starting).insert("mission_b".into()));
    }));
    end(&tools, "mission_a", completed("mission_a"));
    assert_eq!(tools.locust.started.lock().unwrap().len(), 1, "the other conversation is the send's for now");
    assert_eq!(crate::invariants::lock(&tools.starting).release("mission_b").as_deref(), Some("mission_a"));
}

/// An app that asks again about a message held for a person, while the conversation is working once more, is told it is
/// held, not that it waits to go next.
#[test]
fn a_held_message_asked_about_while_another_turn_works_is_said_to_be_held() {
    let mut fake = Fake::new("held-while-working", vec![Given::Refused]);
    fake.start_fails = Some("Locust's engine did not answer: connection closed.".into());
    let tools = Tools::new(fake);
    let request = json!({"conversation_id": "mission_a", "message": "Next.", "message_id": "held-again"});
    assert_eq!(status(&tools.call("send_message", &request))["status"], "queued");
    end(&tools, "mission_a", completed("mission_a"));
    assert!(tools.locust.queue.list().unwrap()[0].held.is_some());
    // The person starts another turn of the conversation before the app asks again.
    tools.locust.turns.lock().unwrap().insert("mission_a".into(), turn("mission_a", vec![]));
    tools.locust.live.lock().unwrap().insert("mission_a".into());
    let reply = tools.call("send_message", &request);
    assert_eq!(status(&reply)["status"], "held", "{}", reply.text);
    assert_eq!(*tools.locust.attempts.lock().unwrap(), 1);
    assert_eq!(tools.locust.queue.list().unwrap().len(), 1);
}
