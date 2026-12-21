use super::*;
use crate::look::bot_stage::PresenceDot;
use crate::look::faces::drawn_presence;

fn window(state: State) -> Box<rune::Runtime<State>> {
    let mut rt = Box::new(rune::Runtime::with_text(
        state, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    ));
    rt.frame(0.0);
    rt
}

// App.tsx:9335–9349,10166–10188 at 3f8b2e0b2: one status paints the
// shown owner; it isn't the aggregate status for every conversation.
#[test]
fn the_busy_thread_header_dots_the_shown_run_not_another_run() {
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    let _rt = window(s);
    assert_eq!(drawn_presence("thread-header-face"), Some(Some(PresenceDot::Working)));
    drop(_rt);

    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    s.teammates[0].busy = true;
    s.seen_live.push("the-other-codec-run".into());
    s.mission_owners.insert("the-other-codec-run".into(), "codec".into());
    let _rt = window(s);
    assert_eq!(drawn_presence("thread-header-face"), Some(None));
}

// App.tsx:9339 reads the recorded agent even when the roster defaults to a
// different agent. status.ts annotates the corresponding row as blocked.
#[test]
fn the_open_thread_face_uses_the_recorded_agent_and_active_card() {
    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    s.teammates[0].runtime = Some("antigravity".into());
    let codex = s.settings_panel.agents.as_mut().unwrap().iter_mut().find(|agent| agent.id == "codex").unwrap();
    codex.ready = false;
    codex.status = locust_core::agents::Probe::AuthRequired;
    let mut rt = window(s);
    assert_eq!(drawn_presence("thread-header-face"), Some(Some(PresenceDot::Blocked)));

    rt.update(|s, _| {
        let codex = s.settings_panel.agents.as_mut().unwrap().iter_mut().find(|agent| agent.id == "codex").unwrap();
        codex.ready = true;
        codex.status = locust_core::agents::Probe::Ready;
        s.pending_approvals = vec![crate::approval::Request {
            approval_id: "ask-audit".into(), mission_id: "mission_j164_4".into(), runtime: "codex".into(),
            kind: crate::approval::Kind::Command, summary: "Run a command".into(), detail: "Check the workspace".into(),
            cwd: None, requested_at: "2026-12-18T15:03:03.000Z".into(), always_covers: None, always_key: None,
            data_sent_says: None, reversible_says: None, patch: None, skippable: false, answer_in: None,
            claude_input: None, questions: Vec::new(),
        }];
    });
    rt.frame(0.016);
    assert_eq!(drawn_presence("thread-header-face"), Some(Some(PresenceDot::Waiting)));
}

// App.tsx:9335–9349 at 3f8b2e0b2: the header reads the shown run's status. A send the same teammate has in flight in
// another conversation is that conversation's run, so it neither dots nor poses this header.
#[test]
fn the_owner_sending_in_another_conversation_leaves_this_header_still() {
    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    let owner = s.teammates[s.selected].id.clone();
    s.flight = Some(Flight {
        teammate_id: owner, conversation_id: Some("another-conversation".into()),
        header: None, after_tip: None, message: Some("Elsewhere".into()),
    });
    let _rt = window(s);
    assert_eq!(drawn_presence("thread-header-face"), Some(None), "another conversation's send gives this header no dot");
}
