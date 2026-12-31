use super::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn peer(id: &str, name: &str, role: &str, route: Option<TurnRoute>) -> PeerRosterEntry {
    PeerRosterEntry {
        teammate_id: id.to_owned(),
        name: name.to_owned(),
        role: role.to_owned(),
        route,
    }
}

fn route(runtime: &str, model: Option<&str>, mode: &str) -> TurnRoute {
    TurnRoute {
        runtime: runtime.to_owned(),
        model: model.map(str::to_owned),
        effort: None,
        account: None,
        mode: mode.to_owned(),
    }
}

fn msg(
    id: &str,
    from: (&str, &str, &str),
    to: (&str, &str),
    text: &str,
    urgent: bool,
    defer: bool,
    wants_answer: bool,
) -> RelayedMessage {
    RelayedMessage {
        message_id: id.to_owned(),
        from_teammate_id: from.0.to_owned(),
        from_name: from.1.to_owned(),
        from_mission_id: from.2.to_owned(),
        to_teammate_id: to.0.to_owned(),
        to_name: to.1.to_owned(),
        text: text.to_owned(),
        urgent,
        defer,
        wants_answer,
    }
}

struct MockState {
    enabled: bool,
    hop_cap: usize,
    peers: HashMap<String, PeerRosterEntry>,
    exchange_map: HashMap<String, String>,
    final_replies: HashMap<String, String>,
    how_ended_map: HashMap<String, String>,
    cursor_holds_read_only: bool,
    routes: HashMap<String, TurnRoute>,
    /// Each turn whose route the relay asked for, in order.
    routes_asked: Vec<String>,
    out_of_plan_map: HashMap<String, String>,
    hubs: HashMap<String, String>,
    remembered_hubs: Vec<(String, String, bool)>,
    owners: Vec<(String, String)>,
    still_waiting_map: HashMap<String, bool>,
    may_interrupt: bool,
    stop_returns: HashMap<String, bool>,
    stopped_calls: Vec<String>,
    steer_returns: HashMap<String, bool>,
    steered_calls: Vec<(String, String)>,
    starts: Vec<StartRequest>,
    next_start_results: VecDeque<Result<StartResult, String>>,
    posted_returns: Vec<(String, String, String, String, String, String)>,
    updates: Vec<RelayUpdate>,
    notes: Vec<(String, String)>,
    seq: usize,
    /// Run once while the given numbered start (1 = the first) is under way, with nothing held: something that
    /// happens on another thread between the relay asking to start a run and hearing back.
    during_start: Option<(usize, Box<dyn FnOnce() + Send>)>,
    during_waiting: Option<Box<dyn FnOnce() + Send>>,
}

impl Default for MockState {
    fn default() -> Self {
        Self {
            enabled: true,
            hop_cap: MAX_RELAY_HOPS,
            peers: HashMap::new(),
            exchange_map: HashMap::new(),
            final_replies: HashMap::new(),
            how_ended_map: HashMap::new(),
            cursor_holds_read_only: true,
            routes: HashMap::new(),
            routes_asked: Vec::new(),
            out_of_plan_map: HashMap::new(),
            hubs: HashMap::new(),
            remembered_hubs: Vec::new(),
            owners: Vec::new(),
            still_waiting_map: HashMap::new(),
            may_interrupt: false,
            stop_returns: HashMap::new(),
            stopped_calls: Vec::new(),
            steer_returns: HashMap::new(),
            steered_calls: Vec::new(),
            starts: Vec::new(),
            next_start_results: VecDeque::new(),
            posted_returns: Vec::new(),
            updates: Vec::new(),
            notes: Vec::new(),
            seq: 0,
            during_start: None,
            during_waiting: None,
        }
    }
}

struct MockHost {
    st: Arc<Mutex<MockState>>,
}

impl MockHost {
    fn new() -> Self {
        let mut st = MockState::default();
        st.peers.insert(
            "tm_wren".into(),
            peer(
                "tm_wren",
                "Wren",
                "Backend",
                Some(route("codex", Some("gpt-5.4"), "accept-edits")),
            ),
        );
        st.peers.insert(
            "tm_juno".into(),
            peer(
                "tm_juno",
                "Juno",
                "Frontend",
                Some(route("claude", Some("claude-sonnet-4-6"), "ask")),
            ),
        );
        st.peers.insert(
            "tm_pip".into(),
            peer(
                "tm_pip",
                "Pip",
                "Reviewer",
                Some(route("codex", Some("gpt-5.4"), "ask")),
            ),
        );
        Self {
            st: Arc::new(Mutex::new(st)),
        }
    }
}

impl RelayHost for MockHost {
    fn enabled(&self) -> bool {
        self.st.lock().unwrap().enabled
    }

    fn hop_cap(&self) -> usize {
        self.st.lock().unwrap().hop_cap
    }

    fn exchange_of(&self, mission_id: &str) -> Option<String> {
        self.st.lock().unwrap().exchange_map.get(mission_id).cloned()
    }

    fn peer_context_for(&self, teammate_id: &str) -> Option<PeerRosterEntry> {
        self.st.lock().unwrap().peers.get(teammate_id).cloned()
    }

    fn final_reply_of(&self, mission_id: &str) -> Option<String> {
        self.st.lock().unwrap().final_replies.get(mission_id).cloned()
    }

    fn how_ended(&self, mission_id: &str) -> Option<String> {
        self.st.lock().unwrap().how_ended_map.get(mission_id).cloned()
    }

    fn post_returned_answer(
        &self,
        from_id: &str,
        from_name: &str,
        from_mission: &str,
        to_id: &str,
        to_name: &str,
        text: &str,
    ) -> Option<String> {
        let mut st = self.st.lock().unwrap();
        st.seq += 1;
        let id = format!("wm_ret_{}", st.seq);
        st.posted_returns.push((
            from_id.to_owned(),
            from_name.to_owned(),
            from_mission.to_owned(),
            to_id.to_owned(),
            to_name.to_owned(),
            text.to_owned(),
        ));
        Some(id)
    }

    fn cursor_holds_read_only(&self) -> bool {
        self.st.lock().unwrap().cursor_holds_read_only
    }

    fn route_of(&self, mission_id: &str) -> Option<TurnRoute> {
        let mut st = self.st.lock().unwrap();
        st.routes_asked.push(mission_id.to_owned());
        st.routes.get(mission_id).cloned()
    }

    fn out_of_plan(&self, runtime: &str, account: Option<&str>) -> Option<String> {
        let key = match account {
            Some(a) => format!("{runtime}:{a}"),
            None => runtime.to_owned(),
        };
        let st = self.st.lock().unwrap();
        st.out_of_plan_map
            .get(&key)
            .or_else(|| st.out_of_plan_map.get(runtime))
            .cloned()
    }

    fn start(&self, req: StartRequest) -> Result<StartResult, String> {
        let hook = {
            let mut st = self.st.lock().unwrap();
            st.starts.push(req);
            let n = st.starts.len();
            st.during_start.take_if(|(at, _)| *at == n).map(|(_, hook)| hook)
        };
        if let Some(hook) = hook {
            hook();
        }
        let mut st = self.st.lock().unwrap();
        if let Some(res) = st.next_start_results.pop_front() {
            return res;
        }
        st.seq += 1;
        let n = st.seq;
        Ok(StartResult::Started {
            run_id: format!("run_{n}"),
            mission_id: format!("m_{n}"),
        })
    }

    fn assign_owner(&self, teammate_id: &str, mission_id: &str) {
        self.st
            .lock()
            .unwrap()
            .owners
            .push((teammate_id.to_owned(), mission_id.to_owned()));
    }

    fn hub_of(&self, teammate_id: &str) -> Option<String> {
        self.st.lock().unwrap().hubs.get(teammate_id).cloned()
    }

    fn remember_hub(&self, teammate_id: &str, mission_id: &str, began: bool) {
        let mut st = self.st.lock().unwrap();
        st.hubs.insert(teammate_id.to_owned(), mission_id.to_owned());
        st.remembered_hubs
            .push((teammate_id.to_owned(), mission_id.to_owned(), began));
    }

    fn still_waiting(&self, teammate_id: &str) -> Option<bool> {
        let (waiting, hook) = {
            let mut st = self.st.lock().unwrap();
            (st.still_waiting_map.get(teammate_id).copied(), st.during_waiting.take())
        };
        if let Some(hook) = hook {
            hook();
        }
        waiting
    }

    fn may_interrupt(&self) -> bool {
        self.st.lock().unwrap().may_interrupt
    }

    fn stop_work_of(&self, teammate_id: &str) -> bool {
        let mut st = self.st.lock().unwrap();
        st.stopped_calls.push(teammate_id.to_owned());
        st.stop_returns.get(teammate_id).copied().unwrap_or(true)
    }

    fn steer_work_of(&self, teammate_id: &str, text: &str) -> bool {
        let mut st = self.st.lock().unwrap();
        st.steered_calls
            .push((teammate_id.to_owned(), text.to_owned()));
        st.steer_returns.get(teammate_id).copied().unwrap_or(false)
    }

    fn notify(&self, update: RelayUpdate) {
        self.st.lock().unwrap().updates.push(update);
    }

    fn note(&self, mission_id: &str, message: &str) {
        self.st
            .lock()
            .unwrap()
            .notes
            .push((mission_id.to_owned(), message.to_owned()));
    }
}

fn notices(st: &MockState) -> Vec<String> {
    st.updates
        .iter()
        .filter_map(|u| match u {
            RelayUpdate::Notice { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

fn sharing_wren(mission_id: &str, relay: Option<RelayOrigin>) -> SharingMission {
    SharingMission {
        run_id: format!("r_{mission_id}"),
        mission_id: mission_id.to_owned(),
        runtime: "codex".into(),
        sandbox: "workspace-write".into(),
        model: Some("gpt-5.4".into()),
        peer: peer(
            "tm_wren",
            "Wren",
            "Backend",
            Some(route("codex", Some("gpt-5.4"), "accept-edits")),
        ),
        relay,
        started_by: None,
    }
}

// The same reader that posts the note to the workroom, followed by the relay
// boundary called by native.rs on run end. The recorder stands in for the paid runtime.
fn fyi_post_and_relay(
    room: &crate::workroom::Workroom,
    relay: &Relay<MockHost>,
    mission: &SharingMission,
    reply: &str,
) {
    use crate::briefing::PeerEntry;
    let me = PeerEntry { teammate_id: "tm_wren".into(), name: "Wren".into(), role: "Code".into() };
    let others = [
        PeerEntry { teammate_id: "tm_juno".into(), name: "Juno".into(), role: "Frontend".into() },
        PeerEntry { teammate_id: "tm_pip".into(), name: "Pip".into(), role: "Review".into() },
    ];
    let (posted, relayed, said) = crate::peer_exchange::share_reply_for_relay(room, &me, &others, &mission.mission_id, reply, None);
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(posted.len(), 1, "the note was posted before relay");
    assert_eq!(relayed.len(), 1, "the posted note reached the relay");
    assert_eq!(posted[0].message_id, relayed[0].message_id);
    relay.on_shared(mission, &relayed);
}

struct FyiRoom(std::path::PathBuf);
impl FyiRoom {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("locust-fyi-{}-{id}", std::process::id()));
        std::fs::create_dir(&path).expect("isolated FYI fixture");
        Self(path)
    }

    fn open(&self) -> crate::workroom::Workroom {
        let ids = std::sync::atomic::AtomicUsize::new(0);
        crate::workroom::Workroom::with(
            &self.0,
            Box::new(|| "2026-09-15T00:00:00.000Z".into()),
            Box::new(move || format!("wm_fyi_{}", ids.fetch_add(1, std::sync::atomic::Ordering::Relaxed))),
        )
    }
}

impl Drop for FyiRoom {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// case: apps/desktop/src/main/an-fyi-need-not-page-a-model.test.ts:61

// case: does not start a run for a deferred message
#[test]
fn fyi_later_stays_unread_instead_of_starting_a_run() {
    let temp = FyiRoom::new();
    let room = temp.open();
    let relay = Relay::new(MockHost::new());
    fyi_post_and_relay(&room, &relay, &sharing_wren("m_fyi", None), r#"<locust-share to="Juno" when="later">Version notes</locust-share>"#);
    assert!(relay.host().st.lock().unwrap().starts.is_empty(), "an FYI must not page");
    drop(room);
    let unread = temp.open().unread("tm_juno", 5, &[]).unwrap();
    assert_eq!(unread.messages.len(), 1);
    assert_eq!(unread.messages[0].text, "Version notes", "waiting for the next brief");
    assert_eq!(relay.state.lock().unwrap().spend_of(Some("m_fyi"), 0), 0, "an FYI spends no slot");
}

// case: apps/desktop/src/main/an-fyi-need-not-page-a-model.test.ts:66

// case: says it was sent rather than that something was stopped
#[test]
fn fyi_later_has_the_sent_receipt_not_the_stopped_receipt() {
    let temp = FyiRoom::new();
    let room = temp.open();
    let relay = Relay::new(MockHost::new());
    fyi_post_and_relay(&room, &relay, &sharing_wren("m_fyi", None), r#"<locust-share to="Juno" when="later">Version notes</locust-share>"#);
    let host = relay.host().st.lock().unwrap();
    let expected = "Sent to Juno to read on their next run, rather than starting one.";
    assert_eq!(host.notes, vec![("m_fyi".into(), expected.into())], "FYI durable receipt");
    assert_eq!(notices(&host), vec![expected.to_owned()], "FYI visible receipt");
}

// case: apps/desktop/src/main/an-fyi-need-not-page-a-model.test.ts:75

// case: spends no budget deciding not to page
#[test]
fn fyi_at_cap_still_waits_for_the_next_run_without_spending() {
    let temp = FyiRoom::new();
    let room = temp.open();
    let relay = Relay::new(MockHost::new());
    relay.host().st.lock().unwrap().hop_cap = 1;
    let mission = sharing_wren("m_fyi", None);
    fyi_post_and_relay(&room, &relay, &mission, r#"<locust-share to="Pip">Can you check this?</locust-share>"#);
    assert_eq!(relay.state.lock().unwrap().spend_of(Some("m_fyi"), 0), 1);
    fyi_post_and_relay(&room, &relay, &mission, r#"<locust-share to="Juno" when="later">Version notes</locust-share>"#);
    let host = relay.host().st.lock().unwrap();
    assert_eq!(host.starts.len(), 1);
    assert_eq!(host.starts[0].peer.teammate_id, "tm_pip");
    assert_eq!(host.notes.last().map(|(_, text)| text.as_str()), Some("Sent to Juno to read on their next run, rather than starting one."), "FYI at the spent cap");
    drop(host);
    assert_eq!(relay.state.lock().unwrap().spend_of(Some("m_fyi"), 0), 1, "an FYI never consumes the exchange budget");
}

// case: apps/desktop/src/main/an-fyi-need-not-page-a-model.test.ts:86

// case: leaves an ordinary message paging as before
#[test]
fn fyi_an_ordinary_message_still_pages_the_named_recipient() {
    let temp = FyiRoom::new();
    let room = temp.open();
    let relay = Relay::new(MockHost::new());
    fyi_post_and_relay(&room, &relay, &sharing_wren("m_fyi", None), r#"<locust-share to="Juno">Please take this over</locust-share>"#);
    let host = relay.host().st.lock().unwrap();
    assert_eq!(host.starts.len(), 1, "ordinary share starts exactly one run");
    assert_eq!(host.starts[0].peer.teammate_id, "tm_juno");
    assert_eq!(host.starts[0].relay.hop, 1);
    let unread = room.unread("tm_juno", 5, &host.starts[0].relay.answering).unwrap();
    assert_eq!(unread.messages.len(), 1, "the run's brief receives its referred note");
    assert_eq!(unread.messages[0].text, "Please take this over");
    assert_eq!(host.starts[0].relay.answering, vec![unread.messages[0].message_id.clone()]);
}

#[test]
fn decide_relay_respects_defer_closes_disabled_and_cap() {
    assert_eq!(
        decide_relay(DecideRelayInput {
            enabled: true,
            defer: true,
            closes: true,
            hop: 0,
            recipient_name: "Juno",
            cap: Some(4),
            spent: Some(10),
        }),
        RelayDecision::Skip {
            reason: "Sent to Juno to read on their next run, rather than starting one.".into()
        }
    );
    assert_eq!(
        decide_relay(DecideRelayInput {
            enabled: false,
            defer: false,
            closes: true,
            hop: 0,
            recipient_name: "Juno",
            cap: Some(4),
            spent: None,
        }),
        RelayDecision::Skip {
            reason: "Sent to Juno to read on their next run: the message says nothing more is needed from them.".into()
        }
    );
    assert_eq!(
        decide_relay(DecideRelayInput {
            enabled: false,
            defer: false,
            closes: false,
            hop: 0,
            recipient_name: "Juno",
            cap: Some(4),
            spent: None,
        }),
        RelayDecision::Skip {
            reason: "Teammate replies are switched off in Settings; the message waits for their next run.".into()
        }
    );
    assert_eq!(
        decide_relay(DecideRelayInput {
            enabled: true,
            defer: false,
            closes: false,
            hop: 0,
            recipient_name: "Juno",
            cap: Some(1),
            spent: Some(1),
        }),
        RelayDecision::Skip {
            reason: "Stopped after 1 automatic reply. Juno will see this on their next run.".into()
        }
    );
    assert_eq!(
        decide_relay(DecideRelayInput {
            enabled: true,
            defer: false,
            closes: false,
            hop: 2,
            recipient_name: "Juno",
            cap: Some(5),
            spent: Some(5),
        }),
        RelayDecision::Skip {
            reason: "Stopped after 5 automatic replies. Juno will see this on their next run.".into()
        }
    );
    assert_eq!(
        decide_relay(DecideRelayInput {
            enabled: true,
            defer: false,
            closes: false,
            hop: 11,
            recipient_name: "Juno",
            cap: None,
            spent: None,
        }),
        RelayDecision::Start { hop: 12 }
    );
    assert_eq!(
        decide_relay(DecideRelayInput {
            enabled: true,
            defer: false,
            closes: false,
            hop: 12,
            recipient_name: "Juno",
            cap: None,
            spent: None,
        }),
        RelayDecision::Skip {
            reason: "Stopped after 12 automatic replies. Juno will see this on their next run.".into()
        }
    );
}

#[test]
fn says_nothing_is_needed_catches_closings_but_keeps_requests() {
    assert!(says_nothing_is_needed("Confirmed, got it. No further action is needed from you."));
    assert!(says_nothing_is_needed("Thanks! Nothing further is required on your part."));
    assert!(says_nothing_is_needed("You do not need to take any action."));
    assert!(says_nothing_is_needed("No need for you to act on this."));

    assert!(!says_nothing_is_needed("Nothing further is needed from me."));
    assert!(!says_nothing_is_needed("No further action is needed from you, right?"));
    assert!(!says_nothing_is_needed("No further action is needed from you, please double check."));
    assert!(!says_nothing_is_needed("You don't need to act on this, can you archive it?"));
}

#[test]
fn prompt_helpers_and_budget_sentences_match_electron() {
    assert_eq!(
        budget_sentence(12, None),
        "This is the LAST automatic reply in this exchange: anything you send back now waits for a person rather than reaching them, so finish what you can say here."
    );
    assert_eq!(
        budget_sentence(3, Some(4)),
        "This is automatic reply 3 of 4. One more would be the last, so do not write back unless it genuinely needs saying."
    );
    assert_eq!(budget_sentence(2, Some(5)), "This is automatic reply 2 of 5.");

    let wren = peer("tm_wren", "Wren", "Backend", None);
    let juno = peer("tm_juno", "Juno", "Frontend", None);

    let first = relay_prompt(&RelayPromptInput {
        sender: &wren,
        recipient: &juno,
        hop: 1,
        cap: Some(4),
        read_by_person: false,
        reply_number: Some(1),
        briefed_before: false,
    });
    assert!(first.starts_with("Wren (Backend) sent you a message; it is quoted below with anything else waiting for you."));
    assert!(first.contains("<locust-share to=\"Wren\">"));
    assert!(first.contains("The person is not in this exchange: Wren is a teammate"));
    assert!(first.contains("This is automatic reply 1 of 4."));

    let reply_to_person = relay_prompt(&RelayPromptInput {
        sender: &juno,
        recipient: &wren,
        hop: 2,
        cap: Some(4),
        read_by_person: true,
        reply_number: Some(2),
        briefed_before: false,
    });
    assert!(reply_to_person.contains("the person who started this conversation reads it"));
    assert!(reply_to_person.contains("a <locust-ask> block reaches them here"));
    assert!(!reply_to_person.contains("The person is not in this exchange"));

    let briefed = relay_prompt(&RelayPromptInput {
        sender: &juno,
        recipient: &wren,
        hop: 3,
        cap: Some(4),
        read_by_person: true,
        reply_number: Some(3),
        briefed_before: true,
    });
    assert!(briefed.contains("The rules for replies from your earlier turn in this exchange still hold"));
    assert!(briefed.contains("The person who started this conversation reads it: say in a line or two what Juno's reply means"));
    assert!(briefed.contains("This is automatic reply 3 of 4. One more would be the last"));

    let mp = meeting_prompt(&["Juno".into(), "Pip".into()], &["Sam".into()], true);
    assert!(mp.starts_with("Juno and Pip replied to your message"));
    assert!(mp.contains("Sam finished without replying."));
    assert!(mp.contains("The person who started this conversation reads it and is waiting on this"));

    let rap = returned_answer_prompt("Juno", true);
    assert!(rap.starts_with("Juno answered your message in their own conversation"));
    assert!(rap.contains("The person who started this conversation reads it and is waiting on this"));
}

#[test]
fn without_protocol_blocks_strips_every_tag_and_defangs_strays() {
    let input = "Answer here.\n<locust-share to=\"Wren\">dup</locust-share>\n<locust-memory>note</locust-memory>\n<locust-task>t</locust-task>\n<locust-file>a.md :: note</locust-file>\n<locust-next>n :: d</locust-next>\nAnd `<locust-share>` in code stays, plus <locust-share dangling";
    let cleaned = without_protocol_blocks(input);
    assert!(cleaned.contains("Answer here."));
    assert!(!cleaned.contains("dup"));
    assert!(!cleaned.contains("a.md"));
    assert!(!cleaned.contains("note</locust-memory>"));
    assert!(cleaned.contains("`‹locust-share>`"));
    assert!(cleaned.contains("‹locust-share dangling"));
}

#[test]
fn relay_skips_mcp_and_deduplicates_recipients_and_tracks_hub() {
    let relay = Relay::new(MockHost::new());
    let mut mcp_mission = sharing_wren("m_mcp", None);
    mcp_mission.started_by = Some(MissionStarter::Mcp);
    relay.on_shared(
        &mcp_mission,
        &[msg("wm_1", ("tm_wren", "Wren", "m_mcp"), ("tm_juno", "Juno"), "hi", false, false, true)],
    );
    {
        let st = relay.host().st.lock().unwrap();
        assert!(st.starts.is_empty());
        assert_eq!(st.notes.len(), 1);
        assert!(st.notes[0].1.contains("Shares from another app are visible in Locust"));
    }

    let wren1 = sharing_wren("m_1", None);
    relay.on_shared(
        &wren1,
        &[
            msg("wm_2", ("tm_wren", "Wren", "m_1"), ("tm_juno", "Juno"), "one?", false, false, true),
            msg("wm_3", ("tm_wren", "Wren", "m_1"), ("tm_juno", "Juno"), "two?", false, false, true),
        ],
    );
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 1);
        assert_eq!(st.starts[0].relay.answering, vec!["wm_2", "wm_3"]);
        assert_eq!(st.starts[0].follow_up_of, None);
        assert_eq!(st.remembered_hubs, vec![("tm_juno".into(), "m_1".into(), true)]);
    }

    // Outside exchange -> continues Juno's hub
    let wren2 = sharing_wren("m_outside", None);
    relay.on_shared(
        &wren2,
        &[msg("wm_4", ("tm_wren", "Wren", "m_outside"), ("tm_juno", "Juno"), "next job?", false, false, true)],
    );
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts[1].follow_up_of.as_deref(), Some("m_1"));
    assert_eq!(st.remembered_hubs[1], ("tm_juno".into(), "m_2".into(), false));
}

#[test]
fn conversation_model_is_kept_when_replied_to_and_borrows_when_none() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        // Recipient without route borrows sender's (workspace-write -> accept-edits, no effort/account)
        st.peers.insert("tm_blank".into(), peer("tm_blank", "Blank", "Helper", None));
        // Inside exchange, m_juno_custom picked a different model and None (account-default)
        st.routes.insert(
            "m_juno_custom".into(),
            route("codex", None, "accept-edits"),
        );
    }

    relay.on_shared(
        &sharing_wren("m_root", None),
        &[msg("wm_1", ("tm_wren", "Wren", "m_root"), ("tm_blank", "Blank"), "go?", false, false, true)],
    );
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts[0].runtime, "codex");
        assert_eq!(st.starts[0].mode, "accept-edits");
        assert_eq!(st.starts[0].model.as_deref(), Some("gpt-5.4"));
        assert!(notices(&st).iter().any(|n| {
            n.contains("Blank has no model of their own yet, so this reply uses Wren's (")
                && n.contains(") and may edit this folder.")
        }));
    }

    // Now Juno replies inside an exchange where lastMissionOf has Juno -> m_juno_custom
    let reply_origin = RelayOrigin {
        hop: 1,
        root_mission_id: Some("m_root".into()),
        last_mission_of: vec![
            ("tm_juno".into(), "m_juno_custom".into()),
            ("tm_wren".into(), "m_wren_mid".into()),
        ],
        relayed_to: vec![],
        answering: vec![],
    };
    relay.on_shared(
        &sharing_wren("m_wren_mid", Some(reply_origin)),
        &[msg("wm_2", ("tm_wren", "Wren", "m_wren_mid"), ("tm_juno", "Juno"), "here is the answer", false, false, false)],
    );
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts[1].runtime, "codex");
    assert_eq!(st.starts[1].model, None);
    assert_eq!(st.starts[1].follow_up_of.as_deref(), Some("m_juno_custom"));
}

#[test]
fn cursor_widens_only_when_machine_cannot_hold_read_only_and_appends_read_only_sentence() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.cursor_holds_read_only = false;
        st.peers.insert(
            "tm_cur".into(),
            peer("tm_cur", "Cur", "Review", Some(route("cursor", Some("auto"), "ask"))),
        );
        st.peers.insert(
            "tm_ask".into(),
            peer("tm_ask", "Asker", "Review", Some(route("codex", Some("gpt-5.4"), "ask"))),
        );
    }

    relay.on_shared(
        &sharing_wren("m_1", None),
        &[
            msg("wm_1", ("tm_wren", "Wren", "m_1"), ("tm_cur", "Cur"), "check?", false, false, true),
            msg("wm_2", ("tm_wren", "Wren", "m_1"), ("tm_ask", "Asker"), "check?", false, false, true),
        ],
    );
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts[0].mode, "accept-edits");
    assert!(notices(&st).iter().any(|n| n.contains("replies in Edit mode rather than read-only: Cursor Agent cannot be held read-only on this system.")));
    assert_eq!(st.starts[1].mode, "ask");
    assert!(st.starts[1].prompt.contains(read_only_reply_sentence()));
    drop(st);

    // Where Cursor can be held to reading, nothing is widened and nothing is said.
    let held = Relay::new(MockHost::new());
    {
        let mut st = held.host().st.lock().unwrap();
        st.cursor_holds_read_only = true;
        st.peers.insert("tm_cur".into(), peer("tm_cur", "Cur", "Review", Some(route("cursor", Some("auto"), "ask"))));
    }
    held.on_shared(&sharing_wren("m_2", None), &[msg("wm_3", ("tm_wren", "Wren", "m_2"), ("tm_cur", "Cur"), "check?", false, false, true)]);
    let st = held.host().st.lock().unwrap();
    assert_eq!(st.starts[0].mode, "ask");
    assert!(!notices(&st).iter().any(|n| n.contains("Edit mode rather than read-only")));
}

#[test]
fn budget_counts_across_branches_room_posts_and_held_replies() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.hop_cap = 2;
        // Room post unites m_branch_a and m_branch_b into one exchange root "room_1".
        st.exchange_map.insert("m_branch_a".into(), "room_1".into());
        st.exchange_map.insert("m_branch_b".into(), "room_1".into());
    }

    // Branch A starts hop 1 -> spend = 1
    relay.on_shared(
        &sharing_wren("m_branch_a", None),
        &[msg("wm_a", ("tm_wren", "Wren", "m_branch_a"), ("tm_juno", "Juno"), "a?", false, false, true)],
    );
    // Branch B starts hop 1 (but busy -> deferred! releases slot, then later cap check sees spend)
    // First test non-busy parallel spend: Branch B starts Pip -> spend = 2 (equals cap = 2)
    relay.on_shared(
        &sharing_wren("m_branch_b", None),
        &[msg("wm_b", ("tm_wren", "Wren", "m_branch_b"), ("tm_pip", "Pip"), "b?", false, false, true)],
    );
    // Third share under same room_1 at hop 0 is STILL stopped by spent = 2 >= cap = 2!
    relay.on_shared(
        &sharing_wren("m_branch_b", None),
        &[msg("wm_c", ("tm_wren", "Wren", "m_branch_b"), ("tm_juno", "Juno"), "c?", false, false, true)],
    );
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 2);
    assert!(notices(&st).iter().any(|n| n.contains("Stopped after 2 automatic replies.")));

    // Held reply recomputes budget when delivered after spend moved past cap!
    drop(st);
    let relay2 = Relay::new(MockHost::new());
    {
        let mut st = relay2.host().st.lock().unwrap();
        st.hop_cap = 1;
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }
    relay2.on_shared(
        &sharing_wren("m_parent", None),
        &[msg("wm_h", ("tm_wren", "Wren", "m_parent"), ("tm_juno", "Juno"), "hold me?", false, false, true)],
    );
    // While held, another message under m_parent spends the 1 slot (to Pip)
    relay2.on_shared(
        &sharing_wren("m_parent", None),
        &[msg("wm_p", ("tm_wren", "Wren", "m_parent"), ("tm_pip", "Pip"), "take slot?", false, false, true)],
    );
    // Now Juno's running mission ends -> held reply sees spent = 1 >= cap = 1 and does NOT overshoot!
    relay2.on_run_ended(&EndedMission {
        mission_id: "m_juno_prev".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    let st2 = relay2.host().st.lock().unwrap();
    // 1 attempted start to Juno (Busy), 1 start to Pip, 0 delivered for held Juno
    assert_eq!(st2.starts.len(), 2);
    assert!(notices(&st2).iter().any(|n| n.contains("Stopped after 1 automatic reply.")));
}

#[test]
fn busy_teammate_defers_steers_or_interrupts_and_tells_every_held_thread_on_refusal() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.steer_returns.insert("tm_juno".into(), true);
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }

    // Urgent message when runtime steers -> shows notice, does NOT stop
    relay.on_shared(
        &sharing_wren("m_a", None),
        &[msg("wm_1", ("tm_wren", "Wren", "m_a"), ("tm_juno", "Juno"), "stop!<locust-task>x</locust-task>", true, false, true)],
    );
    // Second thread also shares to busy Juno -> goes to held_also
    let mut pip_sender = sharing_wren("m_b", None);
    pip_sender.peer = peer("tm_pip", "Pip", "Reviewer", None);
    relay.on_shared(
        &pip_sender,
        &[msg("wm_2", ("tm_pip", "Pip", "m_b"), ("tm_juno", "Juno"), "also waiting?", false, false, true)],
    );
    {
        let mut st = relay.host().st.lock().unwrap();
        assert_eq!(st.steered_calls.len(), 1);
        assert!(!st.steered_calls[0].1.contains("<locust-task>"));
        assert!(st.stopped_calls.is_empty());
        assert!(notices(&st).iter().any(|n| n.contains("was shown this part-way through their run, without stopping it")));
        // When Juno finishes, start is refused -> BOTH m_a and m_b hear!
        st.next_start_results.push_back(Ok(StartResult::Refused {
            message: "quota empty".into(),
        }));
    }

    relay.on_run_ended(&EndedMission {
        mission_id: "m_juno_running".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    let st = relay.host().st.lock().unwrap();
    assert!(notices(&st).iter().any(|n| n.contains("could not reply on their own: quota empty")));
    assert!(st.notes.iter().any(|(m, msg)| m == "m_b" && msg.contains("could not reply on their own")));
}

#[test]
fn urgent_interrupt_falls_back_to_stop_only_when_allowed() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.may_interrupt = false;
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }
    relay.on_shared(
        &sharing_wren("m_1", None),
        &[msg("wm_1", ("tm_wren", "Wren", "m_1"), ("tm_juno", "Juno"), "now!", true, false, true)],
    );
    {
        let mut st = relay.host().st.lock().unwrap();
        assert!(st.stopped_calls.is_empty());
        assert!(notices(&st).iter().any(|n| n.contains("Teammates interrupting each other is switched off in Settings")));
        st.may_interrupt = true;
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }
    relay.on_shared(
        &sharing_wren("m_3", None),
        &[msg("wm_3", ("tm_wren", "Wren", "m_3"), ("tm_pip", "Pip"), "urgent!", true, false, true)],
    );
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.stopped_calls, vec!["tm_pip"]);
    assert!(notices(&st).iter().any(|n| n.contains("Pip was stopped part-way so they can take this next.")));
}

#[test]
fn pool_busy_defers_and_drains_when_any_other_teammate_ends() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: true }));
    }
    relay.on_shared(
        &sharing_wren("m_1", None),
        &[msg("wm_1", ("tm_wren", "Wren", "m_1"), ("tm_juno", "Juno"), "help?", false, false, true)],
    );
    assert!(notices(&relay.host().st.lock().unwrap())
        .iter()
        .any(|n| n.contains("Every run slot is in use, so Juno's reply starts when one frees up.")));

    // Unrelated Pip ends -> Juno starts!
    relay.on_run_ended(&EndedMission {
        mission_id: "m_other".into(),
        peer: Some(peer("tm_pip", "Pip", "Reviewer", None)),
        relay: None,
    });
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 2);
    assert_eq!(st.starts[1].peer.teammate_id, "tm_juno");
}

#[test]
fn silent_question_brings_answer_back_unless_cut_off_or_fyi() {
    // Case 1: Question + completed with prose -> brought back
    let relay = Relay::new(MockHost::new());
    relay.on_shared(
        &sharing_wren("m_ask", None),
        &[msg("wm_q", ("tm_wren", "Wren", "m_ask"), ("tm_juno", "Juno"), "What port?", false, false, true)],
    );
    let started_mission = relay.host().st.lock().unwrap().starts[0].relay.clone();
    assert_eq!(started_mission.hop, 1);
    relay
        .host()
        .st
        .lock()
        .unwrap()
        .final_replies
        .insert("m_1".into(), "Port 8080.\n<locust-memory>x</locust-memory>".into());
    relay.on_run_ended(&EndedMission {
        mission_id: "m_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: Some(started_mission),
    });
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.posted_returns.len(), 1);
        assert!(st.posted_returns[0].5.starts_with(RETURNED_ANSWER));
        assert!(st.posted_returns[0].5.contains("Port 8080."));
        assert!(!st.posted_returns[0].5.contains("<locust-memory>"));
        assert_eq!(st.starts.len(), 2);
        assert_eq!(st.starts[1].peer.teammate_id, "tm_wren");
        assert!(st.starts[1].prompt.contains("Juno answered your message in their own conversation"));
    }

    // Case 2: Cut off (`how_ended` is Some) -> NOT brought back, says stopped before writing back
    let relay_cut = Relay::new(MockHost::new());
    relay_cut.on_shared(
        &sharing_wren("m_ask2", None),
        &[msg("wm_q2", ("tm_wren", "Wren", "m_ask2"), ("tm_juno", "Juno"), "What port?", false, false, true)],
    );
    {
        let mut st = relay_cut.host().st.lock().unwrap();
        st.final_replies.insert("m_1".into(), "Partial output".into());
        st.how_ended_map.insert("m_1".into(), "usage limit reached".into());
    }
    relay_cut.on_run_ended(&EndedMission {
        mission_id: "m_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    {
        let st = relay_cut.host().st.lock().unwrap();
        assert!(st.posted_returns.is_empty());
        assert_eq!(st.starts.len(), 1);
        assert!(notices(&st).iter().any(|n| n.contains("Juno stopped before writing back: usage limit reached.")));
    }

    // Case 3: FYI (`wants_answer = false`) -> NOT brought back even when prose exists
    let relay_fyi = Relay::new(MockHost::new());
    relay_fyi.on_shared(
        &sharing_wren("m_fyi", None),
        &[msg("wm_fyi", ("tm_wren", "Wren", "m_fyi"), ("tm_juno", "Juno"), "FYI deploy done.", false, false, false)],
    );
    relay_fyi
        .host()
        .st
        .lock()
        .unwrap()
        .final_replies
        .insert("m_1".into(), "Noted!".into());
    relay_fyi.on_run_ended(&EndedMission {
        mission_id: "m_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    let st_fyi = relay_fyi.host().st.lock().unwrap();
    assert!(st_fyi.posted_returns.is_empty());
    assert!(notices(&st_fyi).iter().any(|n| n.contains("Juno finished without writing back.")));
}

#[test]
fn meeting_waits_for_all_recipients_and_closes_once() {
    let relay = Relay::new(MockHost::new());
    relay.on_shared(
        &sharing_wren("m_wren", None),
        &[
            msg("wm_j", ("tm_wren", "Wren", "m_wren"), ("tm_juno", "Juno"), "thoughts?", false, false, true),
            msg("wm_p", ("tm_wren", "Wren", "m_wren"), ("tm_pip", "Pip"), "thoughts?", false, false, true),
        ],
    );
    assert!(notices(&relay.host().st.lock().unwrap())
        .iter()
        .any(|n| n == "Waiting on Juno, Pip to reply before your next turn."));

    // Juno shares back to Wren -> held, waiting on Pip
    let juno_mission = SharingMission {
        run_id: "run_1".into(),
        mission_id: "m_1".into(),
        runtime: "claude".into(),
        sandbox: "read-only".into(),
        model: Some("claude-sonnet-4-6".into()),
        peer: peer("tm_juno", "Juno", "Frontend", None),
        relay: Some(relay.host().st.lock().unwrap().starts[0].relay.clone()),
        started_by: None,
    };
    relay.on_shared(
        &juno_mission,
        &[msg("wm_back", ("tm_juno", "Juno", "m_1"), ("tm_wren", "Wren"), "LGTM", false, false, false)],
    );
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 2);
        assert!(notices(&st).iter().any(|n| n == "Juno replied. Still waiting on Pip."));
    }

    // Pip ends without replying -> meeting closes once for Wren mentioning Pip silent!
    relay.on_run_ended(&EndedMission {
        mission_id: "m_2".into(),
        peer: Some(peer("tm_pip", "Pip", "Reviewer", None)),
        relay: None,
    });
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 3);
    assert_eq!(st.starts[2].peer.teammate_id, "tm_wren");
    assert!(st.starts[2].prompt.contains("Juno replied to your message"));
    assert!(st.starts[2].prompt.contains("Pip finished without replying."));
    assert!(st.starts[2].prompt.contains("The person who started this conversation reads it and is waiting on this"));
}

#[test]
fn only_the_face_you_talk_to_hops_and_nested_under_sits_one_level_deep() {
    let rows = vec![
        NestedRow { mission_id: "person".into(), member_ids: vec!["person".into(), "person_followup".into()] },
        NestedRow { mission_id: "juno_reply".into(), member_ids: vec!["juno_reply".into()] },
        NestedRow { mission_id: "pip_reply".into(), member_ids: vec!["pip_reply".into()] },
        NestedRow { mission_id: "orphan".into(), member_ids: vec!["orphan".into()] },
        // Cycle A <-> B
        NestedRow { mission_id: "cyc_a".into(), member_ids: vec!["cyc_a".into()] },
        NestedRow { mission_id: "cyc_b".into(), member_ids: vec!["cyc_b".into()] },
    ];
    let map = nested_under(&rows, |row| match row.mission_id.as_str() {
        "juno_reply" => Some("person_followup".into()),
        "pip_reply" => Some("juno_reply".into()), // second level -> stays unnested
        "orphan" => Some("deleted_mission".into()),
        "cyc_a" => Some("cyc_b".into()),
        "cyc_b" => Some("cyc_a".into()),
        _ => None,
    });
    assert_eq!(map.get("juno_reply").map(String::as_str), Some("person"));
    assert_eq!(map.get("pip_reply"), None);
    assert_eq!(map.get("orphan"), None);
    assert_eq!(map.get("cyc_a"), None);
    assert_eq!(map.get("cyc_b"), None);
}

// ---- main/a-relayed-conversation-sits-under-its-origin.test.ts, one test per case, Electron's values ----

/// The test file's `row(missionId, memberIds?)`: no member ids is an empty list.
fn nest_row(mission_id: &str, member_ids: &[&str]) -> NestedRow {
    NestedRow { mission_id: mission_id.into(), member_ids: member_ids.iter().map(|m| m.to_string()).collect() }
}

fn nested_pairs(rows: &[NestedRow], from: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = nested_under(rows, |row| {
        from.iter().find(|(id, _)| *id == row.mission_id).map(|(_, origin)| origin.to_string())
    })
    .into_iter()
    .collect();
    pairs.sort();
    pairs
}

#[test]
fn a_relayed_conversation_sits_under_the_conversation_any_turn_of_which_sent_it() {
    let rows = [nest_row("m_ask", &["m_ask", "m_ask2"]), nest_row("m_reply", &[])];
    assert_eq!(nested_pairs(&rows, &[("m_reply", "m_ask2")]), [("m_reply".to_string(), "m_ask".to_string())]);
}

#[test]
fn a_relayed_conversation_stays_where_it_was_when_the_one_it_came_from_is_not_listed() {
    let rows = [nest_row("m_reply", &[])];
    assert_eq!(nested_pairs(&rows, &[("m_reply", "m_gone")]), []);
}

#[test]
fn a_relayed_conversation_nests_one_level_only_so_a_reply_to_a_reply_sits_at_the_top() {
    let rows = [nest_row("m_person", &[]), nest_row("m_juno", &[]), nest_row("m_wren", &[])];
    let from = [("m_juno", "m_person"), ("m_wren", "m_juno")];
    assert_eq!(nested_pairs(&rows, &from), [("m_juno".to_string(), "m_person".to_string())]);
}

#[test]
fn two_conversations_that_name_each_other_hide_nothing() {
    let rows = [nest_row("m_a", &[]), nest_row("m_b", &[])];
    assert_eq!(nested_pairs(&rows, &[("m_a", "m_b"), ("m_b", "m_a")]), []);
}

#[test]
fn a_conversation_is_never_nested_under_itself() {
    let rows = [nest_row("m_a", &["m_a", "m_a2"])];
    assert_eq!(nested_pairs(&rows, &[("m_a", "m_a2")]), []);
}

#[test]
fn exchange_of_and_exchange_across_walk_component_and_sum_cost_and_hops() {
    let m1 = ExchangeMission {
        mission_id: "m1".into(),
        runtime: "codex".into(),
        model: "gpt-5.4".into(),
        cost: Some(RunCost { usd: Some(0.12), ..Default::default() }),
        peer_messages: vec![ExchangePeerMessage { message_id: "wm1".into() }],
        started_by_hop: None,
        teammate_id: Some("tm_wren".into()),
        teammate_name: Some("Wren".into()),
        live: false,
        run_id: Some("r1".into()),
    };
    let m2 = ExchangeMission {
        mission_id: "m2".into(),
        runtime: "claude".into(),
        model: "claude-sonnet-4-6".into(),
        cost: Some(RunCost { usd: Some(0.08), ..Default::default() }),
        peer_messages: vec![
            ExchangePeerMessage { message_id: "wm1".into() },
            ExchangePeerMessage { message_id: "wm2".into() },
        ],
        started_by_hop: Some(1),
        teammate_id: Some("tm_juno".into()),
        teammate_name: Some("Juno".into()),
        live: true,
        run_id: Some("r2".into()),
    };
    let m3_room_other = ExchangeMission {
        mission_id: "m3".into(),
        runtime: "codex".into(),
        model: "o3".into(),
        cost: None,
        peer_messages: vec![ExchangePeerMessage { message_id: "wm2".into() }],
        started_by_hop: Some(2),
        teammate_id: Some("tm_wren".into()),
        teammate_name: Some("Wren".into()),
        live: false,
        run_id: None,
    };
    let solo = ExchangeMission {
        mission_id: "solo".into(),
        runtime: "codex".into(),
        model: "gpt-5.4".into(),
        cost: None,
        peer_messages: vec![],
        started_by_hop: None,
        teammate_id: None,
        teammate_name: None,
        live: false,
        run_id: None,
    };
    let all = vec![m1, m2, m3_room_other, solo];
    assert_eq!(exchange_of("solo", &all), None);

    let ov = exchange_of("m1", &all).unwrap();
    assert_eq!(ov.hops, 2);
    assert_eq!(ov.live_run_ids, vec!["r2"]);
    assert_eq!(ov.participants.len(), 2);
    // Wren's latest turn in walk is m3 (o3) or updated along walk:
    let wren = ov.participants.iter().find(|p| p.teammate_id == "tm_wren").unwrap();
    assert_eq!(wren.mission_ids.len(), 2);
    assert!((ov.cost.unwrap().usd.unwrap() - 0.20).abs() < 1e-6);

    // Separate room roots joined via exchange_across
    let r_a = ExchangeMission {
        mission_id: "ra".into(),
        runtime: "codex".into(),
        model: "m1".into(),
        cost: None,
        peer_messages: vec![ExchangePeerMessage { message_id: "w_room".into() }],
        started_by_hop: Some(1),
        teammate_id: Some("tm_a".into()),
        teammate_name: Some("A".into()),
        live: false,
        run_id: None,
    };
    let r_b = ExchangeMission {
        mission_id: "rb".into(),
        runtime: "claude".into(),
        model: "m2".into(),
        cost: None,
        peer_messages: vec![],
        started_by_hop: None,
        teammate_id: Some("tm_b".into()),
        teammate_name: Some("B".into()),
        live: false,
        run_id: None,
    };
    let merged = exchange_across(&["ra", "rb"], &[r_a, r_b]).unwrap();
    assert_eq!(merged.participants.len(), 2);
}

#[test]
fn out_of_plan_refuses_notes_and_skips_start_while_missing_peer_releases_budget() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.hop_cap = 1;
        st.out_of_plan_map
            .insert("claude".into(), "Out until 20 Nov.".into());
    }
    // First share hits missing peer -> releases spend so next valid share can still use the budget
    relay.on_shared(
        &sharing_wren("m_1", None),
        &[
            msg("wm_missing", ("tm_wren", "Wren", "m_1"), ("tm_ghost", "Ghost"), "hi?", false, false, true),
            msg("wm_juno", ("tm_wren", "Wren", "m_1"), ("tm_juno", "Juno"), "go?", false, false, true),
        ],
    );
    let st = relay.host().st.lock().unwrap();
    assert!(st.starts.is_empty());
    assert!(notices(&st).iter().any(|n| n.contains("Ghost is no longer on the roster; nothing was started.")));
    assert!(notices(&st).iter().any(|n| n.contains("Juno did not reply on their own: Out until 20 Nov.")));
    assert!(st.notes.iter().any(|(m, txt)| m == "m_1" && txt.contains("Out until 20 Nov.")));
}

#[test]
fn still_waiting_false_skips_deferred_delivery_and_eviction_keeps_live_exchanges() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        st.still_waiting_map.insert("tm_juno".into(), false);
    }
    relay.on_shared(
        &sharing_wren("m_busy", None),
        &[msg("wm_1", ("tm_wren", "Wren", "m_busy"), ("tm_juno", "Juno"), "hold", false, false, true)],
    );
    relay.on_run_ended(&EndedMission {
        mission_id: "m_juno_done".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    assert_eq!(relay.host().st.lock().unwrap().starts.len(), 1);

    // Eviction test across > EXCHANGES_REMEMBERED exchanges: recent exchange retains accurate count
    let relay2 = Relay::new(MockHost::new());
    {
        let mut st = relay2.host().st.lock().unwrap();
        st.hop_cap = 2;
    }
    for i in 0..405 {
        relay2.on_shared(
            &sharing_wren(&format!("old_{i}"), None),
            &[msg(&format!("w_{i}"), ("tm_wren", "Wren", &format!("old_{i}")), ("tm_juno", "Juno"), "q?", false, false, true)],
        );
    }
    relay2.on_shared(
        &sharing_wren("live_root", None),
        &[
            msg("wl_1", ("tm_wren", "Wren", "live_root"), ("tm_juno", "Juno"), "q1?", false, false, true),
            msg("wl_2", ("tm_wren", "Wren", "live_root"), ("tm_pip", "Pip"), "q2?", false, false, true),
        ],
    );
    // Third under live_root MUST be stopped because spend=2 is retained!
    relay2.on_shared(
        &sharing_wren("live_root", None),
        &[msg("wl_3", ("tm_wren", "Wren", "live_root"), ("tm_juno", "Juno"), "q3?", false, false, true)],
    );
    assert!(notices(&relay2.host().st.lock().unwrap())
        .iter()
        .any(|n| n.contains("Stopped after 2 automatic replies.")));
    let remembered = relay2.state.lock().unwrap();
    assert_eq!(remembered.spent_by_exchange.len(), EXCHANGES_REMEMBERED);
    assert!(!remembered.spent_by_exchange.contains_key("old_0"), "the oldest one went");
}

#[test]
fn deliver_deferred_rereads_enabled_and_briefs_each_teammate_rules_once() {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }
    relay.on_shared(
        &sharing_wren("m_1", None),
        &[msg("wm_1", ("tm_wren", "Wren", "m_1"), ("tm_juno", "Juno"), "q?", false, false, true)],
    );
    // Person toggles replies OFF while Juno was busy
    relay.host().st.lock().unwrap().enabled = false;
    relay.on_run_ended(&EndedMission {
        mission_id: "m_juno_was_running".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 1);
        assert!(notices(&st).iter().any(|n| n.contains("Teammate replies are switched off in Settings")));
    }

    // Re-enable and verify briefedBefore + relayedTo chain
    relay.host().st.lock().unwrap().enabled = true;
    let hop1_origin = RelayOrigin {
        hop: 1,
        root_mission_id: Some("m_wren_0".into()),
        last_mission_of: vec![
            ("tm_wren".into(), "m_wren_0".into()),
            ("tm_juno".into(), "m_juno_1".into()),
        ],
        relayed_to: vec![],
        answering: vec![],
    };
    let juno_sender = SharingMission {
        run_id: "r_j".into(),
        mission_id: "m_juno_1".into(),
        runtime: "claude".into(),
        sandbox: "read-only".into(),
        model: None,
        peer: peer("tm_juno", "Juno", "Frontend", None),
        relay: Some(hop1_origin),
        started_by: None,
    };
    // Hop 2 -> Wren is added to relayed_to
    relay.on_shared(
        &juno_sender,
        &[msg("wm_h2", ("tm_juno", "Juno", "m_juno_1"), ("tm_wren", "Wren"), "question?", false, false, true)],
    );
    let hop2_origin = relay.host().st.lock().unwrap().starts.last().unwrap().relay.clone();
    assert!(hop2_origin.relayed_to.contains(&"tm_wren".to_owned()));
    // Hop 3 -> Wren replies, then hop 4 back to Wren sees briefed_before = true!
    relay.on_shared(
        &sharing_wren("m_wren_2", Some(hop2_origin)),
        &[msg("wm_h3", ("tm_wren", "Wren", "m_wren_2"), ("tm_juno", "Juno"), "next?", false, false, true)],
    );
    let hop3_origin = relay.host().st.lock().unwrap().starts.last().unwrap().relay.clone();
    assert!(hop3_origin.relayed_to.contains(&"tm_wren".to_owned()));
    assert!(hop3_origin.relayed_to.contains(&"tm_juno".to_owned()));
    let juno_sender2 = SharingMission {
        run_id: "r_j2".into(),
        mission_id: "m_juno_3".into(),
        runtime: "claude".into(),
        sandbox: "read-only".into(),
        model: None,
        peer: peer("tm_juno", "Juno", "Frontend", None),
        relay: Some(hop3_origin),
        started_by: None,
    };
    relay.on_shared(
        &juno_sender2,
        &[msg("wm_h4", ("tm_juno", "Juno", "m_juno_3"), ("tm_wren", "Wren"), "reply?", false, false, true)],
    );
    let st = relay.host().st.lock().unwrap();
    let final_prompt = &st.starts.last().unwrap().prompt;
    assert!(final_prompt.contains("The rules for replies from your earlier turn in this exchange still hold"));
}

#[test]
fn return_answer_and_close_meeting_preserve_relayed_to_release_budget_and_defer_when_busy() {
    // 1) return_answer preserves relayed_to and releases budget / defers when asker is Busy.
    let relay = Relay::new(MockHost::new());
    let origin = RelayOrigin {
        hop: 1,
        root_mission_id: Some("m_ask".into()),
        last_mission_of: vec![("tm_wren", "m_ask"), ("tm_juno", "m_1")]
            .into_iter()
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect(),
        relayed_to: vec!["tm_pip".into()],
        answering: vec![],
    };
    relay.on_shared(
        &sharing_wren("m_ask", Some(origin)),
        &[msg("wm_q", ("tm_wren", "Wren", "m_ask"), ("tm_juno", "Juno"), "Port?", false, false, true)],
    );
    {
        let mut st = relay.host().st.lock().unwrap();
        st.hop_cap = 3;
        st.final_replies.insert("m_1".into(), "Port 4000.".into());
        // Asker Wren is busy when Juno ends without writing back:
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }
    relay.on_run_ended(&EndedMission {
        mission_id: "m_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    // Wren's busy defer releases the slot (hop 1 spent only) and holds reply; when Wren ends, it starts with relayed_to=["tm_pip"]!
    relay.on_run_ended(&EndedMission {
        mission_id: "m_wren_busy".into(),
        peer: Some(peer("tm_wren", "Wren", "Code & Migrations", None)),
        relay: None,
    });
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 3);
        let ret_start = st.starts.last().unwrap();
        assert_eq!(ret_start.peer.teammate_id, "tm_wren");
        assert!(ret_start.relay.relayed_to.contains(&"tm_pip".to_owned()));
        assert!(notices(&st).iter().any(|n| n.contains("Wren is part-way through another mission")));
    }

    // 2) return_answer Refused says "to read on their next run" and releases budget.
    let relay_ref = Relay::new(MockHost::new());
    relay_ref.on_shared(
        &sharing_wren("m_ask", None),
        &[msg("wm_q2", ("tm_wren", "Wren", "m_ask"), ("tm_juno", "Juno"), "Port?", false, false, true)],
    );
    {
        let mut st = relay_ref.host().st.lock().unwrap();
        st.hop_cap = 2;
        st.final_replies.insert("m_1".into(), "Port 4001.".into());
        st.next_start_results.push_back(Ok(StartResult::Refused {
            message: "quota empty".into(),
        }));
    }
    relay_ref.on_run_ended(&EndedMission {
        mission_id: "m_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    {
        let st = relay_ref.host().st.lock().unwrap();
        assert!(notices(&st).iter().any(|n| n.contains("to read on their next run.")));
    }
    // Refused return_answer MUST have released its reserved hop back to 1 (< cap 2), so another share starts:
    relay_ref.on_shared(
        &sharing_wren("m_ask", None),
        &[msg("wm_q2_follow", ("tm_wren", "Wren", "m_ask"), ("tm_pip", "Pip"), "Follow-up?", false, false, false)],
    );
    assert_eq!(relay_ref.host().st.lock().unwrap().starts.len(), 3);

    // 3) close_meeting preserves relayed_to, releases budget & defers on Busy.
    let relay_meet = Relay::new(MockHost::new());
    let meet_origin = RelayOrigin {
        hop: 1,
        root_mission_id: Some("m_meet".into()),
        last_mission_of: vec![("tm_wren".into(), "m_meet".into())],
        relayed_to: vec!["tm_juno".into()],
        answering: vec![],
    };
    relay_meet.on_shared(
        &sharing_wren("m_meet", Some(meet_origin)),
        &[
            msg("wm_j", ("tm_wren", "Wren", "m_meet"), ("tm_juno", "Juno"), "q1?", false, false, true),
            msg("wm_p", ("tm_wren", "Wren", "m_meet"), ("tm_pip", "Pip"), "q2?", false, false, true),
        ],
    );
    let r_juno = relay_meet.host().st.lock().unwrap().starts[0].relay.clone();
    relay_meet.on_shared(
        &SharingMission {
            run_id: "run_1".into(),
            mission_id: "m_1".into(),
            runtime: "claude".into(),
            sandbox: "read-only".into(),
            model: None,
            peer: peer("tm_juno", "Juno", "Frontend", None),
            relay: Some(r_juno),
            started_by: None,
        },
        &[msg("wm_b1", ("tm_juno", "Juno", "m_1"), ("tm_wren", "Wren"), "a1", false, false, false)],
    );
    {
        let mut st = relay_meet.host().st.lock().unwrap();
        st.hop_cap = 3;
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }
    relay_meet.on_run_ended(&EndedMission {
        mission_id: "m_2".into(),
        peer: Some(peer("tm_pip", "Pip", "Reviewer", None)),
        relay: None,
    });
    // Wren was busy when meeting closed -> held, then started on Wren end with preserved relayed_to:
    relay_meet.on_run_ended(&EndedMission {
        mission_id: "m_wren_m".into(),
        peer: Some(peer("tm_wren", "Wren", "Code & Migrations", None)),
        relay: None,
    });
    let st_m = relay_meet.host().st.lock().unwrap();
    assert_eq!(st_m.starts.len(), 4);
    let meet_start = st_m.starts.last().unwrap();
    assert_eq!(meet_start.peer.teammate_id, "tm_wren");
    assert!(meet_start.relay.relayed_to.contains(&"tm_juno".to_owned()));
}

#[test]
fn deliver_deferred_requeues_restores_exchange_releases_budget_and_notifies_also_waiting() {
    // 1) deliver_deferred releases budget on non-Started (Refused) so a follow-up share can use cap=1.
    let r_rel = Relay::new(MockHost::new());
    {
        let mut st = r_rel.host().st.lock().unwrap();
        st.hop_cap = 1;
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        st.next_start_results.push_back(Ok(StartResult::Refused {
            message: "down".into(),
        }));
    }
    r_rel.on_shared(
        &sharing_wren("m_rel", None),
        &[msg("w_r1", ("tm_wren", "Wren", "m_rel"), ("tm_juno", "Juno"), "q1?", false, false, true)],
    );
    r_rel.on_run_ended(&EndedMission {
        mission_id: "m_j0".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    r_rel.on_shared(
        &sharing_wren("m_rel", None),
        &[msg("w_r2", ("tm_wren", "Wren", "m_rel"), ("tm_pip", "Pip"), "q2?", false, false, false)],
    );
    assert_eq!(r_rel.host().st.lock().unwrap().starts.len(), 3);

    // 2) deliver_deferred re-queues on Busy, restores exchanges & moves held_also to also_waiting on Started.
    let r_def = Relay::new(MockHost::new());
    {
        let mut st = r_def.host().st.lock().unwrap();
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    }
    r_def.on_shared(
        &sharing_wren("m_w", None),
        &[msg("w_d1", ("tm_wren", "Wren", "m_w"), ("tm_juno", "Juno"), "help?", false, false, true)],
    );
    let mut pip_m = sharing_wren("m_p", None);
    pip_m.peer = peer("tm_pip", "Pip", "Reviewer", None);
    r_def.on_shared(
        &pip_m,
        &[msg("w_d2", ("tm_pip", "Pip", "m_p"), ("tm_juno", "Juno"), "also?", false, false, true)],
    );
    // 1st end -> deliver_deferred gets Busy again -> MUST re-queue.
    r_def.on_run_ended(&EndedMission {
        mission_id: "m_busy_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    assert_eq!(r_def.host().st.lock().unwrap().starts.len(), 3);
    // 2nd end -> deliver_deferred now starts m_1 and restores exchange + also_waiting.
    r_def.on_run_ended(&EndedMission {
        mission_id: "m_busy_2".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    {
        let mut st = r_def.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 4);
        st.final_replies.insert("m_1".into(), "All fixed.".into());
    }
    r_def.on_run_ended(&EndedMission {
        mission_id: "m_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    let st = r_def.host().st.lock().unwrap();
    assert!(st.posted_returns.iter().any(|(_, _, _, to, _, txt)| to == "tm_wren" && txt.contains("All fixed.")));
    assert!(st.posted_returns.iter().any(|(_, _, _, to, _, txt)| to == "tm_pip" && txt.contains("All fixed.")));
}

// Review 13 Dec (E5): a reply waiting for a busy teammate was taken out of the queue to be tried again; a second
// teammate's question to the same one, arriving while that try was under way, found the queue empty and queued itself;
// the try came back busy and put the first one back over it. The second question was never answered.
#[test]
fn a_question_queued_while_a_waiting_reply_is_being_tried_is_not_overwritten() {
    let relay = Arc::new(Relay::new(MockHost::new()));
    {
        let weak = Arc::downgrade(&relay);
        let mut st = relay.host().st.lock().unwrap();
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        // Start 2 is the waiting reply being tried again; Pip asks Juno while it is under way.
        st.during_start = Some((
            2,
            Box::new(move || {
                let relay = weak.upgrade().unwrap();
                let mut pip_m = sharing_wren("m_p", None);
                pip_m.peer = peer("tm_pip", "Pip", "Reviewer", None);
                relay.on_shared(
                    &pip_m,
                    &[msg("w_e2", ("tm_pip", "Pip", "m_p"), ("tm_juno", "Juno"), "also?", false, false, true)],
                );
            }),
        ));
    }
    relay.on_shared(
        &sharing_wren("m_w", None),
        &[msg("w_e1", ("tm_wren", "Wren", "m_w"), ("tm_juno", "Juno"), "help?", false, false, true)],
    );
    relay.on_run_ended(&EndedMission {
        mission_id: "m_busy_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    assert_eq!(relay.host().st.lock().unwrap().starts.len(), 3, "the retry, and Pip's question meeting Juno busy");
    relay.on_run_ended(&EndedMission {
        mission_id: "m_busy_2".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    let started = {
        let mut st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 4);
        let id = format!("m_{}", st.seq);
        st.final_replies.insert(id.clone(), "All fixed.".into());
        id
    };
    relay.on_run_ended(&EndedMission {
        mission_id: started,
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    let st = relay.host().st.lock().unwrap();
    assert!(st.posted_returns.iter().any(|(_, _, _, to, _, txt)| to == "tm_wren" && txt.contains("All fixed.")), "Wren is answered");
    assert!(st.posted_returns.iter().any(|(_, _, _, to, _, txt)| to == "tm_pip" && txt.contains("All fixed.")), "Pip is answered too");
}

// ---- a-reply-outside-an-exchange-lands-in-the-hub.test.ts ----
// Colin, 2026-09-21: "its kind of messy that each time a teammate messages another that it spawns a new chat in
// ungrouped ... each teammate has their own isolated chat where the replies go to on the sidebar."
fn hub_started(st: &MockState) -> Option<Option<String>> {
    st.updates.iter().find_map(|u| match u {
        RelayUpdate::MissionStarted { hub_mission_id, .. } => Some(hub_mission_id.clone()),
        _ => None,
    })
}
fn ask_juno(text: &str, from_mission: &str) -> RelayedMessage {
    msg("wm_juno", ("tm_wren", "Wren", from_mission), ("tm_juno", "Juno"), text, false, false, true)
}

// case: continues the hub when the recipient has no turn in this exchange
#[test]
fn continues_the_hub_when_the_recipient_has_no_turn_in_this_exchange() {
    let relay = Relay::new(MockHost::new());
    relay.host().st.lock().unwrap().hubs.insert("tm_juno".into(), "m_hub_latest".into());
    relay.on_shared(&sharing_wren("m_wren1", None), &[ask_juno("What is the build command?", "m_wren1")]);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 1);
    assert_eq!(st.starts[0].follow_up_of.as_deref(), Some("m_hub_latest"));
    assert_eq!(st.starts[0].peer.teammate_id, "tm_juno");
    // The run is the hub's newest turn now, and the window is told which.
    assert_eq!(st.remembered_hubs, vec![("tm_juno".into(), "m_1".into(), false)]);
    assert_eq!(hub_started(&st), Some(Some("m_1".into())));
}

// case: begins a hub for a teammate who has none, and says it began
#[test]
fn begins_a_hub_for_a_teammate_who_has_none_and_says_it_began() {
    let relay = Relay::new(MockHost::new());
    relay.on_shared(&sharing_wren("m_wren1", None), &[ask_juno("What is the build command?", "m_wren1")]);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts[0].follow_up_of, None);
    assert_eq!(st.remembered_hubs, vec![("tm_juno".into(), "m_1".into(), true)]);
}

// case: a turn inside an exchange still continues the exchange, and leaves the hub alone
#[test]
fn a_turn_inside_an_exchange_still_continues_the_exchange_and_leaves_the_hub_alone() {
    // Juno already spoke in this exchange: the reply chains onto THAT turn. The hub is for replies with nowhere else to
    // go, not a magnet for every reply.
    let relay = Relay::new(MockHost::new());
    relay.host().st.lock().unwrap().hubs.insert("tm_juno".into(), "m_hub_latest".into());
    let origin = RelayOrigin {
        hop: 2,
        root_mission_id: Some("m_wren1".into()),
        last_mission_of: vec![("tm_wren".into(), "m_wren1".into()), ("tm_juno".into(), "m_juno".into())],
        relayed_to: Vec::new(),
        answering: Vec::new(),
    };
    relay.on_shared(&sharing_wren("m_wren2", Some(origin)), &[ask_juno("One more thing.", "m_wren2")]);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts[0].follow_up_of.as_deref(), Some("m_juno"));
    assert!(st.remembered_hubs.is_empty());
    assert_eq!(hub_started(&st), Some(None), "started, and not as the hub's");
}

/// A host with no hub reader: every hub method left as the trait has it.
struct NoHub(MockHost);
impl RelayHost for NoHub {
    fn enabled(&self) -> bool {
        self.0.enabled()
    }
    fn peer_context_for(&self, teammate_id: &str) -> Option<PeerRosterEntry> {
        self.0.peer_context_for(teammate_id)
    }
    fn start(&self, req: StartRequest) -> Result<StartResult, String> {
        self.0.start(req)
    }
    fn assign_owner(&self, teammate_id: &str, mission_id: &str) {
        self.0.assign_owner(teammate_id, mission_id)
    }
    fn notify(&self, update: RelayUpdate) {
        self.0.notify(update)
    }
}

// case: without a hub reader, behaves exactly as before: every such reply is a new root
#[test]
fn without_a_hub_reader_behaves_exactly_as_before_every_such_reply_is_a_new_root() {
    let relay = Relay::new(NoHub(MockHost::new()));
    relay.host().0.st.lock().unwrap().hubs.insert("tm_juno".into(), "m_hub_latest".into());
    relay.on_shared(&sharing_wren("m_wren1", None), &[ask_juno("What is the build command?", "m_wren1")]);
    relay.on_shared(&sharing_wren("m_wren9", None), &[ask_juno("And the test command?", "m_wren9")]);
    let st = relay.host().0.st.lock().unwrap();
    assert_eq!(st.starts.len(), 2);
    assert!(st.starts.iter().all(|s| s.follow_up_of.is_none()), "{:?}", st.starts.iter().map(|s| &s.follow_up_of).collect::<Vec<_>>());
    assert!(st.remembered_hubs.is_empty());
}

#[path = "automatic_reply_route_sweep_tests.rs"]
mod automatic_reply_route_sweep_tests;

#[path = "relay_returned_answer_tests.rs"]
mod returned_answer_tests;

/// Drive the shipped relay through delivery, a real terminal event interpretation, and end.
/// Only the provider start and host records are synthetic; no network or actual teammate runs.
fn finish_relay_recipient(
    ending: &str, payload: serde_json::Value, wants_answer: bool,
) -> Relay<MockHost> {
    let relay = Relay::new(MockHost::new());
    relay.on_shared(
        &sharing_wren("m_asker", None),
        &[msg("wm_ending", ("tm_wren", "Wren", "m_asker"), ("tm_juno", "Juno"), "Where is the stall?", false, false, wants_answer)],
    );
    {
        let mut st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 1, "the relay must first admit one recipient");
        assert_eq!(st.starts[0].peer.teammate_id, "tm_juno");
        st.final_replies.insert("m_1".into(), "The baseline points to layout.".into());
        let event = serde_json::json!({"type": ending, "payload": payload});
        if let Some(why) = crate::carry_on::how_turn_ended(&[event]) {
            st.how_ended_map.insert("m_1".into(), why.into());
        }
    }
    relay.on_run_ended(&EndedMission {
        mission_id: "m_1".into(),
        peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
        relay: None,
    });
    relay
}

const QUOTA_STOP_NOTICE: &str = "Juno stopped before writing back: its usage limit was reached. Anything they said is in their own conversation.";

// apps/desktop/src/main/a-teammate-cut-off-is-not-said-to-have-finished.test.ts:68
// case: is said to have stopped, and why, not to have finished
#[test]
fn a_cut_off_teammate_is_said_to_have_stopped_with_its_quota_reason() {
    let relay = finish_relay_recipient("run.failed", serde_json::json!({"kind": "quota-exhausted"}), false);
    let st = relay.host().st.lock().unwrap();
    let said = notices(&st);
    assert_eq!(said.last().map(String::as_str), Some(QUOTA_STOP_NOTICE));
    assert!(!said.iter().any(|s| s.contains("finished")));
    assert_eq!(st.notes.last(), Some(&("m_asker".into(), QUOTA_STOP_NOTICE.into())));
}

// apps/desktop/src/main/a-teammate-cut-off-is-not-said-to-have-finished.test.ts:76
// case: has no answer brought back, even when one was asked for
#[test]
fn a_cut_off_teammates_partial_reply_is_not_brought_back_to_a_question() {
    let relay = finish_relay_recipient("run.failed", serde_json::json!({"kind": "quota-exhausted"}), true);
    let st = relay.host().st.lock().unwrap();
    assert!(st.posted_returns.is_empty(), "partial progress is not the requested answer");
    assert_eq!(st.starts.iter().map(|start| start.peer.name.as_str()).collect::<Vec<_>>(), ["Juno"]);
    assert_eq!(notices(&st).last().map(String::as_str), Some(QUOTA_STOP_NOTICE));
}

// apps/desktop/src/main/a-teammate-cut-off-is-not-said-to-have-finished.test.ts:85
// case: stopped by the person is said so
#[test]
fn a_teammate_cancelled_by_the_person_has_the_persons_stop_reason() {
    let relay = finish_relay_recipient("run.cancelled", serde_json::json!({}), false);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(notices(&st).last().map(String::as_str), Some(
        "Juno stopped before writing back: the person stopped it. Anything they said is in their own conversation."
    ));
}

// apps/desktop/src/main/a-teammate-cut-off-is-not-said-to-have-finished.test.ts:94
// case: is still said to have finished without writing back
#[test]
fn a_completed_fyi_is_said_to_have_finished_without_writing_back() {
    let relay = finish_relay_recipient("run.completed", serde_json::json!({}), false);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(notices(&st).last().map(String::as_str), Some(
        "Juno finished without writing back. Anything they said is in their own conversation."
    ));
    assert!(st.posted_returns.is_empty());
}

// apps/desktop/src/main/a-teammate-cut-off-is-not-said-to-have-finished.test.ts:101
// case: still has its answer brought back
#[test]
fn a_completed_question_posts_one_exact_answer_back_to_its_asker() {
    let relay = finish_relay_recipient("run.completed", serde_json::json!({}), true);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.posted_returns.len(), 1);
    let (from, _, turn, to, _, text) = &st.posted_returns[0];
    assert_eq!((from.as_str(), turn.as_str(), to.as_str()), ("tm_juno", "m_1", "tm_wren"));
    assert_eq!(text, &format!("{RETURNED_ANSWER} The baseline points to layout."));
    assert_eq!(st.starts[1].peer.teammate_id, "tm_wren");
}

// case: the second thread is told too, when the start is %s
// Electron: apps/desktop/src/main/a-held-reply-that-cannot-start-tells-every-thread.test.ts:58–66.
#[test]
fn both_threads_hear_that_the_held_reply_could_not_start_on_refusal_or_error() {
    for result in [Ok(StartResult::Refused { message: "quota empty".into() }), Err("spawn failed".into())] {
        let relay = Relay::new(MockHost::new());
        {
            let mut st = relay.host().st.lock().unwrap();
            st.next_start_results.extend([
                Ok(StartResult::Busy { pool: false }),
                Ok(StartResult::Busy { pool: false }),
                result,
            ]);
        }
        let mut pip = sharing_wren("m_b", None);
        pip.peer = peer("tm_pip", "Pip", "Reviewer", None);
        relay.on_shared(&sharing_wren("m_a", None), &[
            msg("wm_1", ("tm_wren", "Wren", "m_a"), ("tm_juno", "Juno"), "What is the build command?", false, false, true),
        ]);
        relay.on_shared(&pip, &[
            msg("wm_2", ("tm_pip", "Pip", "m_b"), ("tm_juno", "Juno"), "Which sources?", false, false, true),
        ]);
        relay.on_run_ended(&EndedMission {
            mission_id: "m_juno_running".into(),
            peer: Some(peer("tm_juno", "Juno", "Frontend", None)),
            relay: None,
        });
        let st = relay.host().st.lock().unwrap();
        for mission in ["m_a", "m_b"] {
            assert!(st.updates.iter().any(|update| matches!(update, RelayUpdate::Notice { mission_id, message, .. }
                if mission_id == mission && message.contains("could not reply"))), "{mission} must hear that the held reply could not start");
        }
    }
}

// ---- an-automatic-reply-stays-on-the-model-picked-in-its-conversation.test.ts (Electron 0.854) ------------------------
// Sable's free model ran out, the person switched her turn to Nemotron, and Sable asked Penny. The answer Penny brought
// back has to start Sable on Nemotron, the route her turn in this exchange ran on, not the DeepSeek saved on her profile
// (relay.ts:883-899; this relay's `start_recipient`, which reads `RelayHost::route_of`).

const DEEPSEEK: &str = "opencode/deepseek-v4.1-flash-free";
const NEMOTRON: &str = "opencode/nemotron-3.5-lightning-free";

fn sable() -> PeerRosterEntry {
    let mut own = route("opencode", Some(DEEPSEEK), "accept-edits");
    own.effort = Some("high".into());
    peer("tm_sable", "Sable", "Research & Briefs", Some(own))
}
fn penny() -> PeerRosterEntry {
    peer("tm_penny", "Penny", "Money", Some(route("claude", Some("sonnet"), "ask")))
}
fn rook() -> PeerRosterEntry {
    peer("tm_rook", "Rook", "Chief of Staff", Some(route("codex", Some("gpt-5.5"), "ask")))
}

/// Sable's turn after the switch: on Nemotron, which her profile never saved.
fn switched() -> TurnRoute {
    route("opencode", Some(NEMOTRON), "accept-edits")
}

fn sable_turn() -> SharingMission {
    SharingMission {
        run_id: "run_sable2".into(),
        mission_id: "mission_sable2".into(),
        runtime: "opencode".into(),
        sandbox: "workspace-write".into(),
        model: Some(NEMOTRON.into()),
        peer: sable(),
        relay: None,
        started_by: None,
    }
}

fn to_penny() -> RelayedMessage {
    msg("msg_tm_sable", ("tm_sable", "Sable", "mission_sable2"), ("tm_penny", "Penny"), "What do the savings rates look like this month?", false, false, true)
}

/// The relay over a team of Sable, Penny and Rook, with the turns whose route the ledger knows.
fn exchange(routes: &[(&str, TurnRoute)]) -> Relay<MockHost> {
    let relay = Relay::new(MockHost::new());
    {
        let mut st = relay.host().st.lock().unwrap();
        for p in [sable(), penny(), rook()] {
            st.peers.insert(p.teammate_id.clone(), p);
        }
        for (mission, r) in routes {
            st.routes.insert((*mission).into(), r.clone());
        }
        // The mock's starts are m_1, m_2, ...: each answers the same.
        for m in ["m_1", "m_2"] {
            st.final_replies.insert(m.into(), "A high-yield savings account pays about 4.4% this month.".into());
        }
    }
    relay
}

/// Penny's run ends and her answer is brought back (relay.ts onRunEnded).
fn penny_answers(relay: &Relay<MockHost>) {
    let asked = relay.host().st.lock().unwrap().starts[0].relay.clone();
    relay.on_run_ended(&EndedMission { mission_id: "m_1".into(), peer: Some(penny()), relay: Some(asked) });
}

/// Electron's `routeOfStart`: the route a start was asked for.
fn route_of_start(start: &StartRequest) -> (String, Option<String>, String, Option<String>, Option<String>) {
    (start.runtime.clone(), start.model.clone(), start.mode.clone(), start.effort.clone(), start.account.clone())
}

fn started(relay: &Relay<MockHost>) -> Vec<String> {
    relay.host().st.lock().unwrap().starts.iter().map(|s| s.peer.name.clone()).collect()
}

// case: the answer brought back starts the asker on the model picked there, not the one on their profile
#[test]
fn the_answer_brought_back_starts_the_asker_on_the_model_picked_there() {
    let relay = exchange(&[("mission_sable2", switched())]);
    relay.on_shared(&sable_turn(), &[to_penny()]);
    penny_answers(&relay);
    assert_eq!(started(&relay), ["Penny", "Sable"]);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts[1].follow_up_of.as_deref(), Some("mission_sable2"));
    // DeepSeek's level stays with DeepSeek: Nemotron runs at its own.
    assert_eq!(route_of_start(&st.starts[1]), ("opencode".into(), Some(NEMOTRON.into()), "accept-edits".into(), None, None));
}

// case: so does a reply written back
#[test]
fn so_does_a_reply_written_back() {
    let relay = exchange(&[("mission_sable2", switched())]);
    relay.on_shared(&sable_turn(), &[to_penny()]);
    let asked = relay.host().st.lock().unwrap().starts[0].relay.clone();
    let penny_turn = SharingMission {
        run_id: "run_1".into(),
        mission_id: "m_1".into(),
        runtime: "claude".into(),
        sandbox: "read-only".into(),
        model: Some("sonnet".into()),
        peer: penny(),
        relay: Some(asked),
        started_by: None,
    };
    relay.on_shared(&penny_turn, &[msg("msg_tm_penny", ("tm_penny", "Penny", "m_1"), ("tm_sable", "Sable"), "About 4.4% in a high-yield savings account.", false, false, false)]);
    assert_eq!(started(&relay), ["Penny", "Sable"]);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts[1].follow_up_of.as_deref(), Some("mission_sable2"));
    assert_eq!(st.starts[1].model.as_deref(), Some(NEMOTRON));
}

// case: and so does the turn after a meeting, when several were asked at once
#[test]
fn and_so_does_the_turn_after_a_meeting_when_several_were_asked_at_once() {
    let relay = exchange(&[("mission_sable2", switched())]);
    let to_rook = msg("msg_to_rook", ("tm_sable", "Sable", "mission_sable2"), ("tm_rook", "Rook"), "What should the person ask their bank?", false, false, false);
    relay.on_shared(&sable_turn(), &[to_penny(), to_rook]);
    assert_eq!(started(&relay), ["Penny", "Rook"]);
    for (index, who) in [penny(), rook()].into_iter().enumerate() {
        let (mission, asked) = {
            let st = relay.host().st.lock().unwrap();
            (format!("m_{}", index + 1), st.starts[index].relay.clone())
        };
        let turn = SharingMission {
            run_id: format!("run_{}", index + 1),
            mission_id: mission.clone(),
            runtime: "claude".into(),
            sandbox: "read-only".into(),
            model: Some("sonnet".into()),
            peer: who.clone(),
            relay: Some(asked),
            started_by: None,
        };
        relay.on_shared(&turn, &[msg(&format!("msg_{}", who.teammate_id), (&who.teammate_id, &who.name, &mission), ("tm_sable", "Sable"), "Here is what I found.", false, false, false)]);
    }
    assert_eq!(started(&relay), ["Penny", "Rook", "Sable"]);
    let st = relay.host().st.lock().unwrap();
    assert!(st.starts[2].prompt.contains("Penny and Rook replied to your message"), "{}", st.starts[2].prompt);
    assert_eq!(st.starts[2].follow_up_of.as_deref(), Some("mission_sable2"));
    assert_eq!(st.starts[2].model.as_deref(), Some(NEMOTRON));
}

// case: its level and account go with it
#[test]
fn its_level_and_account_go_with_it() {
    let mut picked = route("claude", Some("opus"), "ask");
    picked.effort = Some("low".into());
    picked.account = Some("work".into());
    let relay = exchange(&[("mission_sable2", picked)]);
    relay.on_shared(&sable_turn(), &[to_penny()]);
    penny_answers(&relay);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(route_of_start(&st.starts[1]), ("claude".into(), Some("opus".into()), "ask".into(), Some("low".into()), Some("work".into())));
}

// case: a turn on the account default starts on the account default
#[test]
fn a_turn_on_the_account_default_starts_on_the_account_default() {
    let relay = exchange(&[("mission_sable2", route("codex", None, "accept-edits"))]);
    relay.on_shared(&sable_turn(), &[to_penny()]);
    penny_answers(&relay);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(route_of_start(&st.starts[1]), ("codex".into(), None, "accept-edits".into(), None, None));
}

// case: a teammate with no turn in the exchange answers on their own saved model
#[test]
fn a_teammate_with_no_turn_in_the_exchange_answers_on_their_own_saved_model() {
    // Every turn the ledger could be asked about ran on Nemotron: Penny, who has none in this exchange, is never asked.
    let relay = exchange(&[("mission_sable2", switched()), ("m_1", switched())]);
    relay.on_shared(&sable_turn(), &[to_penny()]);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(route_of_start(&st.starts[0]), ("claude".into(), Some("sonnet".into()), "ask".into(), None, None));
    assert!(st.routes_asked.is_empty(), "{:?}", st.routes_asked);
}

// case: a turn whose route is not known, or cannot be read, continues on the saved one
#[test]
fn a_turn_whose_route_is_not_known_or_cannot_be_read_continues_on_the_saved_one() {
    // Not known: the ledger has no route for Sable's turn. Cannot be read: the host answers nothing for a record it
    // could not read (native.rs `route_of`, `turn_records(..)?`), as Electron's relay reads a throw (relay.ts:893-897).
    let saved = ("opencode".into(), Some(DEEPSEEK.into()), "accept-edits".into(), Some("high".into()), None);
    let relay = exchange(&[]);
    relay.on_shared(&sable_turn(), &[to_penny()]);
    penny_answers(&relay);
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.routes_asked, ["mission_sable2"]);
        assert_eq!(route_of_start(&st.starts[1]), saved);
    }
    // And a host that has no way to read a turn's route at all (relay.ts: no `routeOf`): the trait's own answer.
    assert_eq!(NoRoutes.route_of("mission_sable2"), None);
}

/// A host that keeps no turn's route: every other answer is the trait's own.
struct NoRoutes;
impl RelayHost for NoRoutes {
    fn enabled(&self) -> bool {
        true
    }
    fn peer_context_for(&self, _teammate_id: &str) -> Option<PeerRosterEntry> {
        None
    }
    fn start(&self, _req: StartRequest) -> Result<StartResult, String> {
        Err("not started".into())
    }
    fn assign_owner(&self, _teammate_id: &str, _mission_id: &str) {}
    fn notify(&self, _update: RelayUpdate) {}
}
