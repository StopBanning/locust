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
