//! `a-refusal-offers-the-mode-that-works.test.ts`, drawn: a run its mode refused is not offered Run it again (Sol's
//! beta finding 3: pressing it would refuse again, identically, for ever, beside a sentence admitting it repeats
//! nothing); it is offered the mode that works, Run again with edits allowed. A run that failed for anything else
//! still is offered Run it again. The reading's own cases are in core/src/mode_refusal_tests.rs.
use super::*;
use serde_json::{json, Value};

/// A failed OpenCode run that never started, read by the ledger's own reader, drawn under the person's words.
fn drawn(message: &str, tweak: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    let failed: Value = json!({ "type": "run.failed", "payload": { "message": message } });
    let record = json!({ "event": { "id": "evt_1", "runId": "run_1", "missionId": "mission_1", "sequence": 1,
        "occurredAt": "2026-09-21T12:00:00.000Z", "sourceAdapter": "opencode", "type": "run.failed", "payload": failed["payload"] } });
    let mut transcript = ledger::Transcript::default();
    transcript.apply(vec![record]);
    let items: Vec<ledger::Item> = std::iter::once(ledger::Item::User("Create notes.txt".into())).chain(transcript.items).collect();
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_codec".into(), name: "Codec".into(), role: "Engineer".into(), runtime: Some("opencode".into()), model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("mission_1".into()), turns: Vec::new() },
        items, dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot {
            failed: transcript.failed,
            never_started: locust_core::thread_view::runtime_never_started([&failed]),
            tip: "mission_1".into(),
            turn_metas: vec![ledger::Metadata { mission_id: "mission_1".into(), prompt: "Create notes.txt".into(),
                runtime: "opencode".into(), sandbox: "read-only".into(), mode: Some("ask".into()), ..Default::default() }],
            ..Default::default()
        },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    tweak(&mut s);
    let mut rt = rune::Runtime::new(
        s,
        |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s),
        (800.0, 1200.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn texts(rt: &rune::Runtime<State>) -> String {
    rt.elements().iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n")
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}: {}", texts(rt)));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// A turn that finished well, in `mode`, with `reply`.
fn finished(mode: &str, reply: &str, tweak: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    drawn(REFUSED, |s| {
        let pane = s.ledger.as_mut().unwrap();
        pane.items = vec![
            ledger::Item::User("Create notes.txt".into()),
            ledger::Item::Assistant { item_id: "a".into(), text: reply.into(), r#final: true },
        ];
        pane.snapshot.failed = false;
        pane.snapshot.never_started = false;
        let meta = &mut pane.snapshot.turn_metas[0];
        meta.mode = Some(mode.into());
        meta.sandbox = if matches!(mode, "ask" | "plan") { "read-only" } else { "workspace-write" }.into();
        tweak(s);
    })
}

fn offers(rt: &rune::Runtime<State>) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref() == Some("run-with-edits")).count()
}

const CODE: &str = "Here it is:\n\n```ts\nconst a = 1\n```\n";

/// Thread.tsx:2061-2077 and App.tsx `onRunWithEdits`: the plan is one decision and carrying it out is the next.
#[test]
fn a_finished_plan_ends_with_build_this_plan_which_sends_the_same_words_with_edits_allowed() {
    // A plan that shows code is still a plan, in its own words, once.
    for reply in ["1. Write notes.txt", CODE] {
        let rt = finished("plan", reply, |_| {});
        let t = texts(&rt);
        assert!(t.contains("This is the plan, not the work: nothing in the workspace has changed."), "{t}");
        assert!(t.contains("Build this plan") && !t.contains("Run again with edits allowed"), "{t}");
        assert_eq!(offers(&rt), 1);
        assert!(!t.contains("What the runtime said"), "{t}");
    }
    let mut rt = finished("plan", "1. Write notes.txt", |s| s.draft.replace_text("half a thought"));
    press(&mut rt, "run-with-edits-button");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("accept-edits"));
    let flight = rt.state.flight.as_ref().expect("Build this plan sent nothing");
    assert_eq!((flight.teammate_id.as_str(), flight.message.as_deref()), ("tm_codec", Some("Create notes.txt")));
    assert_eq!(rt.state.draft.text, "half a thought");
    assert_eq!(offers(&rt), 0, "not while the work is running");
}

#[test]
fn an_answer_that_carries_code_is_offered_the_mode_that_can_write_it() {
    for reply in [CODE, "<tool_call><function=edit>a</tool_call>"] {
        let t = texts(&finished("ask", reply, |_| {}));
        assert!(t.contains("Ask mode answers in the conversation, so this stayed in the reply. Nothing in the workspace has changed."), "{t}");
        assert!(t.contains("Run again with edits allowed"), "{t}");
    }
    // Only words, or a name set as code: there is nothing to write. And only the newest answer counts.
    for reply in ["It is in `notes.txt`.", "Done."] {
        assert_eq!(offers(&finished("ask", reply, |_| {})), 0, "{reply}");
    }
    let rt = finished("ask", CODE, |s| s.ledger.as_mut().unwrap().items.extend([
        ledger::Item::User("Thanks".into()),
        ledger::Item::Assistant { item_id: "b".into(), text: "Any time.".into(), r#final: true },
    ]));
    assert_eq!(offers(&rt), 0);
}

#[test]
fn the_offer_is_only_for_a_turn_that_could_not_write_on_an_agent_that_can() {
    let meta = |s: &mut State, change: fn(&mut ledger::Metadata)| change(&mut s.ledger.as_mut().unwrap().snapshot.turn_metas[0]);
    for mode in ["plan", "ask"] {
        assert_eq!(offers(&finished(mode, CODE, |_| {})), 1, "{mode}");
        assert_eq!(offers(&finished(mode, CODE, |s| s.ledger.as_mut().unwrap().snapshot.running = true)), 0, "{mode} running");
        assert_eq!(offers(&finished(mode, CODE, |s| meta(s, |m| m.prompt = "  ".into()))), 0, "{mode} without words");
        // Apple's model only talks.
        assert_eq!(offers(&finished(mode, CODE, |s| meta(s, |m| m.runtime = "apple".into()))), 0, "{mode} on Apple");
        assert_eq!(offers(&finished(mode, CODE, |s| meta(s, |m| m.sandbox = "workspace-write".into()))), 0, "{mode} that could write");
    }
    assert_eq!(offers(&finished("accept-edits", CODE, |_| {})), 0);
}

/// codex-mission.test.ts "records that a plan was a plan": what a later start of the app reads from the disk still
/// says plan, so the offer is there again.
#[test]
fn a_plan_opened_after_a_restart_still_offers_to_build_it() {
    let root = std::env::temp_dir().join(format!("locust-plan-again-{}", locust_core::invariants::unique_nanos()));
    let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
    for (mode, offered) in [("plan", 1), ("ask", 0)] {
        let id = format!("mission_{mode}");
        let mut writer = locust_core::ledger_write::LedgerWriter::create_runtime_with(&store, &id, "Create notes.txt", "a-model",
            "fixture", "codex", &[], None, &json!({ "mode": mode, "sandbox": "read-only" })).unwrap();
        let evidence = json!({ "runtimeEventType": "fixture", "redacted": true });
        writer.append("message.delta", json!({ "itemId": "a", "operation": "append", "text": "1. Write notes.txt", "final": true,
            "evidence": evidence }), None).unwrap();
        writer.append("run.completed", json!({ "process": { "exitCode": 0 }, "evidence": evidence }), None).unwrap();
        drop(writer);
        let snapshot = ledger::Session::new(store.ledger_dir().unwrap(), id).poll().unwrap();
        assert!(!snapshot.running && snapshot.items.iter().any(|i| matches!(i, ledger::Item::Assistant { .. })));
        let rt = finished("auto", "", |s| {
            let pane = s.ledger.as_mut().unwrap();
            pane.items = snapshot.items.clone();
            pane.snapshot = snapshot;
        });
        let t = texts(&rt);
        assert_eq!((offers(&rt), t.contains("Build this plan")), (offered, offered == 1), "{mode}: {t}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

const REFUSED: &str = "The mode this run is in does not allow write, so OpenCode stopped when it tried to use it. Nothing was changed.";

// case: reads a mode refusal as a refusal
#[test]
fn a_run_its_mode_refused_is_offered_the_mode_that_works_not_run_it_again() {
    let rt = drawn(REFUSED, |_| {});
    let t = texts(&rt);
    assert!(!t.contains("Run it again"), "{t}");
    assert!(!t.contains("cannot repeat anything"), "{t}");
    assert!(t.contains(locust_core::thread_view::MODE_REFUSED_SENTENCE), "{t}");
    assert!(t.contains("Run again with edits allowed"), "{t}");
    // What the runtime said is folded under the offer, never a red line beside it (Thread.tsx:1972, 2079-2084).
    assert!(!t.contains(REFUSED), "{t}");
    let mut rt = drawn(REFUSED, |_| {});
    for shown in [true, false] {
        press(&mut rt, "run-with-edits-said");
        assert_eq!(texts(&rt).contains(REFUSED), shown);
    }
    // Open in this conversation, and closed in the next one that was refused.
    press(&mut rt, "run-with-edits-said");
    rt.update(|s, _| s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m_other".into()));
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert!(!texts(&rt).contains(REFUSED));
    // The press: the mode switched on the message box, and the same words sent in it; what is in the box stays.
    let mut rt = drawn(REFUSED, |s| s.draft.replace_text("half a thought"));
    press(&mut rt, "run-with-edits-button");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("accept-edits"));
    let flight = rt.state.flight.as_ref().expect("Run again with edits allowed sent nothing");
    assert_eq!((flight.teammate_id.as_str(), flight.message.as_deref()), ("tm_codec", Some("Create notes.txt")));
    assert_eq!(rt.state.draft.text, "half a thought");
}

// case: reads everything else as something that actually went wrong
#[test]
fn a_run_that_failed_for_anything_else_is_still_offered_run_it_again() {
    for said in ["OpenCode exited with code 1.", "OpenCode asked for C:/other, which is outside the folder this run may use, and stopped."] {
        let t = texts(&drawn(said, |_| {}));
        assert!(t.contains("Run it again"), "{said}: {t}");
        assert!(!t.contains("Run again with edits allowed"), "{said}: {t}");
    }
}

#[test]
fn job232_rerun_with_edits_note_stays_inside_reply_width() {
    let rt = finished("ask", CODE, |_| {});
    let all = rt.elements();
    let note = all.iter().find(|e| e.key.as_deref() == Some("run-with-edits")).unwrap();
    let button = all.iter().find(|e| e.key.as_deref() == Some("run-with-edits-button")).unwrap();
    let edge = |r: [f32; 4]| r[0] + r[2];
    assert!(edge(note.rect) <= 800.0 + 0.5, "note passes frame: {:?}", note.rect);
    assert!(edge(button.rect) <= edge(note.rect) + 0.5, "button passes note: {:?}", button.rect);
    // This fixture mounts message_column directly, whereas the whole
    // workspace supplies the outer "messages" key. Follow the drawn
    // ancestor path to the mounted column rather than inventing that key.
    let mut column = note.parent.expect("the note belongs to the column");
    while let Some(parent) = all[column].parent {
        column = parent;
    }
    let messages = &all[column];
    assert!(messages.rect[2] > 0.0 && (messages.rect[2] - 800.0).abs() < 0.5,
        "the fixture mounted its reading column: {:?}", messages.rect);
    assert!(edge(note.rect) <= edge(messages.rect) - 24.0 + 0.5,
        "note passes the reply column: {:?}, {:?}", note.rect, messages.rect);
    // The real refusal can reveal its long receipt and the thread narrows
    // with a pane beside it. Check the natural note, not a clipped viewport.
    // Thread.tsx:2083–2098, shell.css:16494–16553: the 36px indent consumes
    // the available reply width and the press ends at its right edge.
    let long = format!("{REFUSED} {}", "detail/".repeat(180));
    let mut refused = Box::new(drawn(&long, |_| {}));
    assert!(refused.find("run-with-edits-said").is_some());
    press(&mut refused,"run-with-edits-said");
    for width in [800.0,560.0,470.0] {
        refused.set_viewport((width,1200.0),1.0);
        refused.settle_all();refused.frame(0.05);refused.settle_all();refused.frame(0.05);
        let nodes=refused.elements();
        let r=|key:&str|nodes.iter().find(|e|!e.exiting && e.key.as_deref()==Some(key)).expect(key).rect;
        let note=r("run-with-edits");
        let press=r("run-with-edits-button");
        let detail=r("run-with-edits-words");
        assert!((note[0]-(24.0+36.0)).abs()<0.5,"width {width}, note {note:?}");
        assert!((edge(note)-(width-24.0)).abs()<0.5,"width {width}, note {note:?}");
        assert!((edge(press)-edge(note)).abs()<0.5,"width {width}, press {press:?}");
        assert!(detail[0]>=note[0]+12.0-0.5 && edge(detail)<=edge(note)+0.5,
            "width {width}, expanded words {detail:?} stay inside {note:?}");
    }

}
