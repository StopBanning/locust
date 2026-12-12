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
