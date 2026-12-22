use super::*;

const SILENT: &str = "Booty finished without writing back. Anything they said is in their own conversation.";

fn booty() -> PeerRosterEntry {
    peer("tm_booty", "Booty", "Custom", Some(route("claude", Some("claude-sonnet-4-6"), "ask")))
}

fn wren() -> SharingMission {
    sharing_wren("mission_wren1", None)
}

fn offer(relay: &Relay<MockHost>, mission: &SharingMission, words: &str, wants: bool) {
    relay.on_shared(mission, &[msg(
        "msg_1", ("tm_wren", "Wren", "mission_wren1"), ("tm_booty", "Booty"), words, false, false, wants,
    )]);
}

fn fixture(reply: &str) -> Relay<MockHost> {
    let host = MockHost::new();
    {
        let mut st = host.st.lock().unwrap();
        st.peers.insert("tm_booty".into(), booty());
        st.final_replies.insert("m_1".into(), reply.to_owned());
    }
    Relay::new(host)
}

fn finish_booty(relay: &Relay<MockHost>, origin: Option<RelayOrigin>) {
    relay.on_run_ended(&EndedMission { mission_id: "m_1".into(), peer: Some(booty()), relay: origin });
}

fn ask(relay: &Relay<MockHost>) {
    offer(relay, &wren(), "What is the build command?", true);
}

#[test]
fn a_message_wants_an_answer_by_its_question_or_flag() {
    // apps/desktop/src/main/an-answer-not-written-back-is-brought-back.test.ts:77–82
    // case: ending in a question, or saying wants="answer", wants one; an FYI does not
    let blocks = crate::peer_share::parse_share_blocks(
        r#"<locust-share to="Booty">What is the build command?</locust-share>
<locust-share to="Booty" wants="answer">Tell me the build command.</locust-share>
<locust-share to="Booty">The build is green.</locust-share>"#
    );
    assert_eq!(blocks.iter().map(|b| b.wants_answer).collect::<Vec<_>>(), [true, true, false], "question, explicit flag, and FYI");
}

#[test]
fn the_answer_is_brought_back_as_theirs_and_the_asker_starts() {
    // apps/desktop/src/main/an-answer-not-written-back-is-brought-back.test.ts:86–106
    // case: the answer is brought back: posted as theirs, labelled, and the asker started to take it
    let relay = fixture("The build command is pnpm build.\n<locust-memory>\nremember :: Build with pnpm build.\n</locust-memory>");
    ask(&relay);
    let origin = {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 1);
        assert_eq!(st.starts[0].peer.name, "Booty");
        st.starts[0].relay.clone()
    };
    finish_booty(&relay, Some(origin));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.posted_returns, [(
        "tm_booty".to_owned(), "Booty".to_owned(), "m_1".to_owned(), "tm_wren".to_owned(), "Wren".to_owned(),
        "(Returned by Locust: this is how they answered in their own conversation; they did not write back.) The build command is pnpm build.".to_owned(),
    )], "the brought-back post keeps its author and label without protocol blocks");
    assert_eq!(st.starts.iter().map(|r| r.peer.name.as_str()).collect::<Vec<_>>(), ["Booty", "Wren"]);
    assert_eq!(st.starts[1].prompt, returned_answer_prompt("Booty", true), "the first asker is told the person is reading");
    assert_eq!(st.starts[1].relay.hop, 2);
    assert_eq!(notices(&st).last().map(String::as_str),
        Some("Booty answered in their own conversation without writing back, so the answer was brought back to Wren."));
    assert!(!notices(&st).iter().any(|n| n == SILENT));
}

#[test]
fn a_second_end_never_returns_an_answer_twice() {
    // apps/desktop/src/main/an-answer-not-written-back-is-brought-back.test.ts:108–115
    // case: once: the same run ending again brings nothing more
    let relay = fixture("pnpm build.");
    ask(&relay);
    finish_booty(&relay, None);
    finish_booty(&relay, None);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.posted_returns.len(), 1);
    assert_eq!(st.starts.len(), 2);
}

#[test]
fn an_fyi_gives_the_old_silent_notice_without_a_returned_turn() {
    // apps/desktop/src/main/an-answer-not-written-back-is-brought-back.test.ts:117–124
    // case: an FYI ends as it did: said where the reply is, nothing started
    let relay = fixture("Thanks, noted.");
    offer(&relay, &wren(), "The build is green.", false);
    finish_booty(&relay, None);
    let st = relay.host().st.lock().unwrap();
    assert!(st.posted_returns.is_empty());
    assert_eq!(st.starts.len(), 1);
    assert_eq!(notices(&st).last().map(String::as_str), Some(SILENT));
}

#[test]
fn returning_an_answer_closes_the_exchange_past_the_hop_budget() {
    // apps/desktop/src/main/an-answer-not-written-back-is-brought-back.test.ts:126–133
    // case: it closes the exchange, so the hop budget does not refuse it
    let relay = fixture("pnpm build.");
    relay.host().st.lock().unwrap().hop_cap = 2;
    let mut mission = wren();
    mission.relay = Some(RelayOrigin { hop: 1, root_mission_id: Some("mission_root".into()), ..RelayOrigin::default() });
    offer(&relay, &mission, "What is the build command?", true);
    assert_eq!(relay.host().st.lock().unwrap().starts.len(), 1);
    finish_booty(&relay, None);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.iter().map(|r| (r.peer.name.as_str(), r.relay.hop)).collect::<Vec<_>>(),
        [("Booty", 2), ("Wren", 3)], "the closing hop still starts the asker");
}

#[test]
fn a_still_working_asker_takes_the_answer_once_their_run_ends() {
    // apps/desktop/src/main/an-answer-not-written-back-is-brought-back.test.ts:135–147
    // case: an asker still working is held, and started once their run ends
    let relay = fixture("pnpm build.");
    ask(&relay);
    {
        let mut st = relay.host().st.lock().unwrap();
        for _ in 0..2 {
            st.next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
        }
    }
    finish_booty(&relay, None);
    let waiting = {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.posted_returns.len(), 1, "the answer is recorded while Wren works");
        assert_eq!(st.starts.len(), 3, "the first delivery and immediate retry both find Wren busy");
        assert!(st.starts[1..].iter().all(|start| start.peer.name == "Wren"));
        st.starts.len()
    };
    relay.on_run_ended(&EndedMission { mission_id: "mission_wren_busy".into(), peer: Some(wren().peer), relay: None });
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), waiting + 1, "the held answer starts the asker only when available");
    let resumed = st.starts.last().unwrap();
    assert_eq!(resumed.peer.name, "Wren");
    assert_eq!(resumed.prompt, returned_answer_prompt("Booty", true));
    assert_eq!(st.posted_returns.len(), 1);
}

#[test]
fn no_prose_after_stripping_protocol_blocks_is_the_old_silent_notice() {
    // apps/desktop/src/main/an-answer-not-written-back-is-brought-back.test.ts:149–155
    // case: nothing to bring back -- an empty reply -- is said as before
    let relay = fixture("<locust-memory>\nremember :: x.\n</locust-memory>");
    ask(&relay);
    finish_booty(&relay, None);
    let st = relay.host().st.lock().unwrap();
    assert!(st.posted_returns.is_empty(), "protocol-only output is not a returned answer");
    assert_eq!(st.starts.len(), 1);
    assert_eq!(notices(&st).last().map(String::as_str), Some(SILENT));
}

// A turn can end before the relay has heard back from starting it (a fast answer, or an agent that fails at once).
// Electron records who is waiting after the start as well, on one thread; here the run's end is on its own thread, and
// `native::tests::relay_prose_return_posts_unanswered_prose_back_to_asker` lost the answer 7 times in 9 on a busy Mac.

fn origin_of(relay: &Relay<MockHost>, start: usize) -> RelayOrigin {
    relay.host().st.lock().unwrap().starts[start - 1].relay.clone()
}

/// Runs `then` while start number `at` is under way, as another thread would.
fn during(relay: &Arc<Relay<MockHost>>, at: usize, then: impl FnOnce(&Relay<MockHost>) + Send + 'static) {
    let held = relay.clone();
    relay.host().st.lock().unwrap().during_start = Some((at, Box::new(move || then(&held))));
}

#[test]
fn an_answer_that_ends_before_its_start_is_recorded_is_still_brought_back() {
    let relay = Arc::new(fixture("pnpm build."));
    during(&relay, 1, |r| {
        finish_booty(r, Some(origin_of(r, 1)));
        assert!(r.host().st.lock().unwrap().posted_returns.is_empty(), "held until the relay knows who asked");
    });
    ask(&relay);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.posted_returns.len(), 1, "the answer went back once");
    assert_eq!(st.starts.iter().map(|r| r.peer.name.as_str()).collect::<Vec<_>>(), ["Booty", "Wren"]);
}

#[test]
fn a_reply_written_back_that_fast_comes_before_its_runs_end() {
    let relay = Arc::new(fixture("Done."));
    during(&relay, 1, |r| {
        let origin = origin_of(r, 1);
        let from = SharingMission { mission_id: "m_1".into(), peer: booty(), relay: Some(origin.clone()), ..wren() };
        r.on_shared(&from, &[msg("msg_2", ("tm_booty", "Booty", "m_1"), ("tm_wren", "Wren"), "It is pnpm build.", false, false, false)]);
        finish_booty(r, Some(origin));
    });
    ask(&relay);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.iter().map(|r| r.peer.name.as_str()).collect::<Vec<_>>(), ["Booty", "Wren"], "Wren is started by the reply, once");
    assert!(st.posted_returns.is_empty(), "written back, so nothing is brought back");
    assert!(!notices(&st).iter().any(|n| n == SILENT), "{:?}", notices(&st));
}

#[test]
fn a_group_never_waits_for_someone_who_ended_before_the_wait_was_recorded() {
    let relay = Arc::new(fixture("pnpm build."));
    during(&relay, 2, |r| finish_booty(r, Some(origin_of(r, 1))));
    let to = |id: &str, name: &str| msg(id, ("tm_wren", "Wren", "mission_wren1"), (id, name), "Ready?", false, false, true);
    relay.on_shared(&wren(), &[to("tm_booty", "Booty"), to("tm_juno", "Juno")]);
    let st = relay.host().st.lock().unwrap();
    let said = notices(&st);
    let waiting = said.iter().position(|n| n == "Waiting on Booty, Juno to reply before your next turn.");
    let ended = said.iter().position(|n| n == "Booty finished without replying. Still waiting on Juno.");
    assert!(waiting.is_some() && ended > waiting, "{said:?}");
}

#[test]
fn a_question_that_waited_its_turn_is_answered_that_fast_too() {
    let relay = Arc::new(fixture("pnpm build."));
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    ask(&relay);
    during(&relay, 2, |r| finish_booty(r, Some(origin_of(r, 2))));
    relay.on_run_ended(&EndedMission { mission_id: "m_other".into(), peer: Some(booty()), relay: None });
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.posted_returns.len(), 1, "the answer went back once");
    assert_eq!(st.starts.iter().map(|r| r.peer.name.as_str()).collect::<Vec<_>>(), ["Booty", "Booty", "Wren"]);
}

#[test]
fn a_run_no_start_under_way_began_is_handled_at_once() {
    let relay = Arc::new(fixture("pnpm build."));
    ask(&relay);
    let origin = origin_of(&relay, 1);
    during(&relay, 2, move |r| {
        finish_booty(r, Some(origin));
        assert_eq!(r.host().st.lock().unwrap().posted_returns.len(), 1, "not held for someone else's start");
    });
    let juno = SharingMission { mission_id: "mission_juno".into(), peer: peer("tm_juno", "Juno", "Frontend", None), ..wren() };
    relay.on_shared(&juno, &[msg("msg_3", ("tm_juno", "Juno", "mission_juno"), ("tm_pip", "Pip"), "Ready?", false, false, true)]);
    assert_eq!(relay.host().st.lock().unwrap().posted_returns.len(), 1);
}

#[test]
fn a_runs_later_news_stays_behind_its_earlier_news() {
    let ended = |id: &str| Early::Ended(EndedMission { mission_id: id.into(), peer: Some(booty()), relay: None });
    let mut st = RelayState::default();
    st.early.push(ended("m_1"));
    assert!(st.hold(ended("m_1")).is_none(), "its earlier news is still held");
    assert!(st.hold(ended("m_2")).is_some(), "another run's is not");
    st.early.clear();
    st.replaying.push("m_1".into());
    assert!(st.hold(ended("m_1")).is_none(), "its earlier news is being handled");
    assert!(st.next_early().is_none(), "and this waits until that is done");
    st.replaying.clear();
    assert_eq!(st.next_early().map(|e| e.mission_id().to_owned()).as_deref(), Some("m_1"));
}

fn finish_busy(relay: &Relay<MockHost>, id: &str, peer: Option<PeerRosterEntry>) {
    relay.on_run_ended(&EndedMission { mission_id: id.into(), peer, relay: None });
}

fn busy_then_ends(
    relay: &Arc<Relay<MockHost>>, at: usize, pool: bool, peer: Option<PeerRosterEntry>,
) {
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool }));
    during(relay, at, move |r| finish_busy(r, "m_busy_ends_during_start", peer));
}

#[test]
fn busy_share_picks_up_the_end_that_preceded_its_queue_entry() {
    let relay = Arc::new(fixture("Done."));
    // If the raced start is retried immediately, do not steer/stop that new run for an urgent share.
    relay.host().st.lock().unwrap().may_interrupt = true;
    busy_then_ends(&relay, 1, false, Some(booty()));
    relay.on_shared(&wren(), &[msg(
        "msg_raced", ("tm_wren", "Wren", "mission_wren1"), ("tm_booty", "Booty"),
        "Ready?", true, false, false,
    )]);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 2, "the already-ended run is enough to wake the held share once");
    assert_eq!(st.owners.len(), 1, "only a successful start is assigned");
    assert!(st.steered_calls.is_empty() && st.stopped_calls.is_empty(), "never interrupt the fresh reply");
    assert!(!notices(&st).last().is_some_and(|n| n.contains("reply starts when")));
    drop(st);
    assert_eq!(relay.state.lock().unwrap().spend_of(Some("mission_wren1"), 0), 1);
}

#[test]
fn busy_returned_answer_picks_up_the_end_that_preceded_its_queue_entry() {
    let relay = Arc::new(fixture("Done."));
    ask(&relay);
    let open = relay.state.lock().unwrap().exchanges.remove("m_1").unwrap();
    busy_then_ends(&relay, 2, false, Some(wren().peer));
    // Exercise the returned-answer path before the finishing peer's outer end can sweep the queue.
    assert!(relay.return_answer(&open, &EndedMission { mission_id: "m_1".into(), peer: Some(booty()), relay: None }));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.iter().map(|r| r.peer.name.as_str()).collect::<Vec<_>>(), ["Booty", "Wren", "Wren"]);
    assert_eq!(st.posted_returns.len(), 1);
    assert_eq!(st.owners.len(), 2);
}

#[test]
fn busy_closed_group_picks_up_the_end_that_preceded_its_queue_entry() {
    let relay = Arc::new(fixture("Done."));
    let to = |id: &str, name: &str| msg(id, ("tm_wren", "Wren", "mission_wren1"), (id, name), "Ready?", false, false, true);
    relay.on_shared(&wren(), &[to("tm_booty", "Booty"), to("tm_juno", "Juno")]);
    let answer = |start, id: &str, peer: PeerRosterEntry| {
        let from = SharingMission { mission_id: id.into(), peer, relay: Some(origin_of(&relay, start)), ..wren() };
        let message = msg(id, (&from.peer.teammate_id, &from.peer.name, id), ("tm_wren", "Wren"), "Yes.", false, false, false);
        relay.on_shared(&from, &[message]);
    };
    answer(1, "m_1", booty());
    busy_then_ends(&relay, 3, false, Some(wren().peer));
    answer(2, "m_2", peer("tm_juno", "Juno", "Frontend", None));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.iter().map(|r| r.peer.name.as_str()).collect::<Vec<_>>(), ["Booty", "Juno", "Wren", "Wren"]);
    assert!(st.starts[3].prompt.contains("Booty and Juno"), "the first reply is included");
    assert_eq!(st.owners.len(), 3);
}

#[test]
fn busy_retry_remembers_the_end_even_while_the_reply_is_out_of_the_queue() {
    let relay = Arc::new(fixture("Done."));
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    ask(&relay);
    busy_then_ends(&relay, 2, true, None);
    finish_busy(&relay, "m_first_end", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 3, "a peerless pool-slot end wakes even the removed entry");
    assert_eq!(st.owners.len(), 1);
    assert!(!notices(&st).last().is_some_and(|n| n.contains("reply starts when")));
}

#[test]
fn a_raced_pool_refusal_still_waits_if_its_retry_is_busy() {
    let relay = Arc::new(fixture("Done."));
    busy_then_ends(&relay, 1, true, Some(wren().peer));
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    ask(&relay);
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 2, "one retry for the observed end, never a spin");
        assert!(st.owners.is_empty());
        assert!(notices(&st).last().is_some_and(|n| n.contains("reply starts when")));
    }
    assert_eq!(relay.state.lock().unwrap().spend_of(Some("mission_wren1"), 0), 0);
    finish_busy(&relay, "m_next_end", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 3);
    assert_eq!(st.owners.len(), 1);
    assert!(!notices(&st).last().is_some_and(|n| n.contains("reply starts when")));
}

fn late_question(relay: &Relay<MockHost>, id: &str, urgent: bool) {
    let from = SharingMission {
        mission_id: id.into(),
        peer: peer("tm_juno", "Juno", "Frontend", None),
        ..wren()
    };
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    relay.on_shared(&from, &[msg(
        id, ("tm_juno", "Juno", id), ("tm_booty", "Booty"),
        "What changed?", urgent, false, true,
    )]);
}

fn deferred_fyi() -> Arc<Relay<MockHost>> {
    let relay = Arc::new(fixture("First run's words."));
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    offer(&relay, &wren(), "Earlier work.", false);
    relay
}

#[test]
fn questions_after_the_first_brief_get_their_own_turns_in_order() {
    let relay = deferred_fyi();
    during(&relay, 2, |r| {
        late_question(r, "msg_late_one", true);
        late_question(r, "msg_late_two", false);
    });
    finish_busy(&relay, "m_prior", Some(booty()));
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 4, "nothing starts the new questions while the older run is live");
        assert!(st.steered_calls.is_empty() && st.stopped_calls.is_empty(), "the new run is not interrupted");
    }
    finish_booty(&relay, Some(origin_of(&relay, 2)));
    {
        let st = relay.host().st.lock().unwrap();
        assert!(st.posted_returns.is_empty(), "the first words cannot answer either late question");
        assert!(st.updates.iter().any(|u| matches!(u, RelayUpdate::Notice { mission_id, message, .. }
            if mission_id == "msg_late_one" && message.contains("reply starts when"))), "the late asker is told");
        assert_eq!(st.starts.len(), 5);
        assert_eq!(st.starts[4].relay.answering, ["msg_late_one"]);
    }
    finish_busy(&relay, "m_2", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 6);
    assert_eq!(st.starts[5].relay.answering, ["msg_late_two"]);
}

#[test]
fn an_urgent_question_is_shown_once_if_the_older_retry_is_still_busy() {
    let relay = deferred_fyi();
    relay.host().st.lock().unwrap().steer_returns.insert("tm_booty".into(), true);
    during(&relay, 2, |r| {
        late_question(r, "msg_urgent", true);
        r.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    });
    finish_busy(&relay, "m_prior", Some(booty()));
    {
        let st = relay.host().st.lock().unwrap();
        assert_eq!(st.starts.len(), 3, "the old reply keeps its place; there was no extra run end");
        assert_eq!(st.steered_calls.len(), 1, "the late urgent question reaches the busy teammate exactly once");
        assert!(st.steered_calls[0].1.contains("What changed?"));
        assert!(st.updates.iter().any(|u| matches!(u, RelayUpdate::Notice { mission_id, message, .. }
            if mission_id == "msg_urgent" && message.contains("was shown this part-way through"))), "the late asker is not left in silence");
    }
    finish_busy(&relay, "m_later", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 4);
    assert_eq!(st.starts[3].relay.answering, ["msg_1"], "the first question retains the older brief");
    assert_eq!(st.steered_calls.len(), 1);
}

#[test]
fn a_refused_older_retry_does_not_discard_the_late_question() {
    let relay = deferred_fyi();
    during(&relay, 2, |r| {
        late_question(r, "msg_after_refusal", false);
        r.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Refused { message: "Unavailable.".into() }));
    });
    finish_busy(&relay, "m_prior", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 4, "the next question gets its own admission attempt");
    assert_eq!(st.starts[3].relay.answering, ["msg_after_refusal"]);
    assert_eq!(st.owners.len(), 1);
}

#[test]
fn the_early_end_of_a_successful_retry_also_wakes_its_late_question() {
    let relay = deferred_fyi();
    during(&relay, 2, |r| {
        late_question(r, "msg_before_early_end", false);
        finish_booty(r, Some(origin_of(r, 2)));
    });
    finish_busy(&relay, "m_prior", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert!(st.posted_returns.is_empty(), "the older run never saw the late question");
    assert_eq!(st.starts.len(), 4, "the already-ended older run is enough to wake the late question");
    assert_eq!(st.starts[3].relay.answering, ["msg_before_early_end"]);
}

#[test]
fn dropping_an_obsolete_wait_does_not_discard_a_late_question() {
    let relay = deferred_fyi();
    {
        let weak = Arc::downgrade(&relay);
        let mut st = relay.host().st.lock().unwrap();
        st.still_waiting_map.insert("tm_booty".into(), false);
        st.during_waiting = Some(Box::new(move || {
            let relay = weak.upgrade().unwrap();
            late_question(&relay, "msg_after_obsolete", false);
            relay.host().st.lock().unwrap().still_waiting_map.insert("tm_booty".into(), true);
        }));
    }
    finish_busy(&relay, "m_prior", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 3, "only the new entry still needs a run");
    assert_eq!(st.starts[2].relay.answering, ["msg_after_obsolete"]);
    assert_eq!(st.owners.len(), 1);
}

#[test]
fn an_end_inside_a_late_busy_start_can_wake_its_own_entry() {
    let relay = deferred_fyi();
    let weak = Arc::downgrade(&relay);
    during(&relay, 2, move |_| {
        let relay = weak.upgrade().unwrap();
        during(&relay, 3, |r| finish_busy(r, "m_peerless_end", None));
        late_question(&relay, "msg_with_missed_wake", false);
    });
    finish_busy(&relay, "m_prior", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 4, "the Busy observation belongs to the late entry, not the old attempt");
    assert_eq!(st.starts[3].relay.answering, ["msg_with_missed_wake"]);
}

/// Two questions wait behind a run that has just ended, each with its own turn to come.
fn two_late_questions(relay: &Arc<Relay<MockHost>>) {
    during(relay, 2, |r| {
        late_question(r, "msg_late_one", false);
        late_question(r, "msg_late_two", false);
    });
    finish_busy(relay, "m_prior", Some(booty()));
}

fn asked_for(relay: &Relay<MockHost>, start: usize) -> Vec<String> {
    relay.host().st.lock().unwrap().starts[start - 1].relay.answering.clone()
}

#[test]
fn a_question_whose_retry_is_busy_keeps_its_place_before_the_next_one() {
    let relay = deferred_fyi();
    two_late_questions(&relay);
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    finish_busy(&relay, "m_1", Some(booty()));
    assert_eq!(asked_for(&relay, 5), ["msg_late_one"], "its turn, but Booty is busy after all");
    finish_busy(&relay, "m_other", Some(booty()));
    assert_eq!(asked_for(&relay, 6), ["msg_late_one"], "still first");
}

#[test]
fn an_end_during_one_waiting_start_also_wakes_the_question_behind_it() {
    let relay = deferred_fyi();
    two_late_questions(&relay);
    during(&relay, 5, |r| finish_busy(r, "m_frees_a_slot", None));
    finish_busy(&relay, "m_1", Some(booty()));
    assert_eq!(relay.host().st.lock().unwrap().starts.len(), 6, "nothing else ends to wake the second one");
    assert_eq!(asked_for(&relay, 6), ["msg_late_two"]);
}

#[test]
fn a_question_that_joins_a_retry_found_busy_is_told_it_waits() {
    let relay = deferred_fyi();
    during(&relay, 2, |r| {
        late_question(r, "msg_joined", false);
        r.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: false }));
    });
    finish_busy(&relay, "m_prior", Some(booty()));
    let st = relay.host().st.lock().unwrap();
    let told = st.updates.iter().filter(|u| matches!(u, RelayUpdate::Notice { mission_id, message, .. }
        if mission_id == "msg_joined" && message.contains("reply starts when"))).count();
    assert_eq!(told, 1);
}

#[test]
fn a_side_releases_a_shared_slot_even_during_the_busy_start_that_needs_it() {
    // Electron relay.ts:1538–1547: wake everyone when any slot frees.
    // The slot notification has no mission identity and must enter the
    // same generation latch as a named ending.
    let relay = Arc::new(fixture("Done."));
    relay.host().st.lock().unwrap().next_start_results.push_back(Ok(StartResult::Busy { pool: true }));
    during(&relay, 1, |r| r.on_slot_released());
    ask(&relay);
    let st = relay.host().st.lock().unwrap();
    assert_eq!(st.starts.len(), 2, "the slot released inside the first host start wakes its deferred entry");
    assert_eq!(st.owners.len(), 1);
    assert!(st.posted_returns.is_empty());
    drop(st);
    let st = relay.state.lock().unwrap();
    assert_eq!(st.spend_of(Some("mission_wren1"), 0), 1);
    assert!(st.end_of_teammate.is_empty(), "a side does not end any teammate's work");
}

#[test]
fn a_slot_wake_does_not_take_an_existing_exchange_as_its_own() {
    let relay = fixture("Private answer.");
    ask(&relay);
    assert!(relay.state.lock().unwrap().exchanges.contains_key("m_1"));
    // A slot release has no author, mission or reply.
    relay.on_slot_released();
    let st = relay.host().st.lock().unwrap();
    assert!(st.posted_returns.is_empty());
    assert_eq!(st.starts.len(), 1);
    drop(st);
    assert!(relay.state.lock().unwrap().exchanges.contains_key("m_1"));
    finish_booty(&relay, None);
    assert_eq!(relay.host().st.lock().unwrap().posted_returns.len(), 1, "the real end still answers once");
}
