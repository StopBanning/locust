//! The window's own functions (`send`, `poll`, `can_stop`, `stop`) on the native engine, against the fake
//! app-server and a temporary data folder. No window, no Codex, no Electron.
use super::*;
use crate::{ledger::Item, ledger_write::LedgerWriter, store::Store};
use serde_json::json;
use std::path::PathBuf;

static TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setup() -> (Dirs, Store, State) {
    let root = std::env::temp_dir().join(format!(
        "locust-m2-window-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    apply_team(
        &mut s,
        vec![
            Teammate {
                id: "tm_codec".into(),
                name: "Codec".into(),
                role: "Code & Migrations".into(),
                runtime: Some("codex".into()),
                model: Some("synthetic-model".into()),
                account: None,
                busy: false,
                runs_in: "ask".into(),
                folder: Some(root.join("work").to_string_lossy().into()),
            },
            Teammate {
                id: "tm_argon".into(),
                name: "Argon".into(),
                role: "Code & Migrations".into(),
                runtime: Some("antigravity".into()),
                model: Some("m".into()),
                account: None,
                busy: false,
                runs_in: native::IN_LOCUST.into(),
                folder: None,
            },
        ],
    );
    (Dirs(root), store, s)
}

fn fake(scenario: &str) -> Option<(PathBuf, Vec<String>)> {
    Some((
        PathBuf::from("python3"),
        vec![
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/scripts/fixtures/m1-app-server.py"
            )
            .into(),
            scenario.into(),
        ],
    ))
}

/// Pump `poll` the way the window does until `done`, or fail.
fn pump(s: &mut State, what: &str, mut done: impl FnMut(&State) -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut now = 0.0;
    let mut tx = Tx::default();
    while !done(s) {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}: status {:?}, note {:?}, flight {:?}, conversation {:?}, waiting for a folder {}, running {:?}",
            s.status, s.composer_note, s.flight.as_ref().map(|f| (&f.teammate_id, &f.conversation_id)),
            s.ledger.as_ref().map(|pane| (&pane.conversation.conversation_id, pane.snapshot.running, pane.loading, pane.snapshot.items.len())),
            s.folder_question.is_some(), s.seen_live
        );
        poll(s, now, &mut tx);
        now += 0.3;
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn answers(s: &State) -> usize {
    s.ledger.as_ref().map_or(0, |p| {
        p.items
            .iter()
            .filter(|i| matches!(i, Item::Assistant { text, .. } if text == "Hello world"))
            .count()
    })
}
fn idle(s: &State) -> bool {
    s.flight.is_none()
        && s.ledger
            .as_ref()
            .is_some_and(|p| !p.loading && !p.snapshot.running && p.after_tip.is_none())
}

#[test]
fn stopped_queue_waits_for_explicit_send_and_is_removed_before_dispatch() {
    let (_dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    let _g = native::hooks::install(store.clone(), fake("success"));
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut Tx::default());
    pump(&mut s, "first answer", idle);
    *crate::invariants::lock(&native::hooks::STATE) = (Some(store.clone()), fake("resume"));
    assert!(enqueue_follow_up(
        &mut s,
        "Synthetic follow-up".into(),
        vec![]
    ));
    s.queue_rows[0].restored = true;
    drain_queue_after_turn(&mut s, &mut Tx::default());
    assert!(s.sending.is_pending() == false);
    assert_eq!(s.queue_rows.len(), 1);
    s.draft.replace_text("Unrelated draft");
    s.queue_send_now = queue_front(&s).map(|row|(row.key,row.id));
    drain_queue_after_turn(&mut s, &mut Tx::default());
    assert_eq!(s.draft.text, "Unrelated draft");
    assert!(s.queue_rows.is_empty());
    assert!(composer::read_queue(&store).unwrap().is_empty());
    assert!(s.sending.is_pending());
    // Polling again while acceptance is unknown cannot submit this row a second time.
    drain_queue_after_turn(&mut s, &mut Tx::default());
    pump(&mut s, "queued answer", |s| idle(s) && answers(s) >= 2);
    assert!(s.queue_rows.is_empty());
}

#[test]
fn a_native_window_starts_continues_and_stops_a_codex_conversation_without_electron() {
    let (_dirs, store, mut s) = setup();
    let _g = native::hooks::install(store, fake("success"));
    let mut tx = Tx::default();

    // Start. The status line names the engine; Argon (not Codex) is marked as running in Locust for now.
    assert_eq!(s.engine.unwrap().label(), "Engine: native");
    assert_eq!(
        agent_line(&s, &s.teammates[1]),
        "Antigravity · m · runs in Locust for now"
    );
    assert_eq!(agent_line(&s, &s.teammates[0]), "Codex · synthetic-model");
    s.draft.replace_text("Synthetic prompt");
    assert!(can_send(&s));
    send(&mut s, &mut tx);
    pump(&mut s, "the first answer", |s| answers(s) == 1 && idle(s));
    let first = s
        .ledger
        .as_ref()
        .unwrap()
        .conversation
        .conversation_id
        .clone()
        .unwrap();
    assert!(first.starts_with("mission_native_"));
    assert!(!can_stop(&s), "a finished turn has no Stop");

    // Continue: the same conversation, a second prompt, thread/resume under the fake's checks.
    *crate::invariants::lock(&native::hooks::STATE) = (native::store(), fake("resume"));
    s.draft.replace_text("Synthetic follow-up");
    send(&mut s, &mut tx);
    pump(&mut s, "the continued answer", |s| {
        answers(s) == 2 && idle(s)
    });
    let pane = s.ledger.as_ref().unwrap();
    assert_eq!(
        pane.conversation.conversation_id.as_deref(),
        Some(first.as_str())
    );
    assert_ne!(
        pane.snapshot.tip, first,
        "a continuation is a new ledger file chained to the first"
    );
    let users: Vec<_> = pane
        .items
        .iter()
        .filter_map(|i| {
            if let Item::User(u) = i {
                Some(u.clone())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(users, ["Synthetic prompt", "Synthetic follow-up"]);

    // Stop: only for the turn this window started.
    *crate::invariants::lock(&native::hooks::STATE) = (native::store(), fake("resume-interrupt"));
    s.draft.replace_text("Synthetic follow-up");
    send(&mut s, &mut tx);
    pump(&mut s, "Stop to appear", can_stop);
    assert!(s.own_turn.is_some());
    stop(&mut s);
    pump(&mut s, "the stopped turn", |s| {
        s.stopping.is_pending() == false
            && s.ledger.as_ref().is_some_and(|p| !p.snapshot.running)
            && s.ledger.as_ref().is_some_and(|p| {
                p.items
                    .iter()
                    .any(|i| matches!(i, ledger::Item::Note { text, .. } if text == "Stopped"))
            })
    });
    assert!(s.own_turn.is_none() && !can_stop(&s));
    assert!(
        !s.ledger.as_ref().unwrap().snapshot.failed,
        "stopped is cancelled, not failed"
    );

    // Recent shows the native conversation, marked.
    s.recents.request((), move |()| {
        let listed = native::list_recent(12, true).ok_or_else(|| "none".to_string())?;
        Ok(RecentBatch {
            rows: listed
                .summaries
                .iter()
                .map(|m| ConversationRow {
                    id: m.mission_id.clone(),
                    teammate: "Codex".into(),
                    title: m.title.clone(),
                    started_by: if listed.native.contains(&m.mission_id) {
                        "native"
                    } else {
                        "ledger"
                    }
                    .into(),
                    state: "completed".into(),
                    updated: m.updated.clone(),
                })
                .collect(),
            summaries: HashMap::new(),
            workroom_messages: HashMap::new(),
            mission_owners: HashMap::new(),
            relay_hop_cap: locust_core::relay::MAX_RELAY_HOPS as u32,
            local: true,
            total: None,
            damage: listed.damage.clone(),
        })
    });
    pump(&mut s, "recents", |s| !s.recent.is_empty());
    assert!(s.recent.iter().all(|r| r.started_by == "native"));
    assert!(
        s.recent.len() >= 3,
        "every native turn is a row: {}",
        s.recent.len()
    );
}

#[test]
fn stop_is_never_offered_for_a_turn_another_process_started() {
    let (_dirs, store, mut s) = setup();
    let _g = native::hooks::install(store.clone(), None);
    // A running ledger this process did not start (no registry entry).
    let mut w = LedgerWriter::create(&store, "someone_elses", "Prompt", "m", "x").unwrap();
    w.append("run.started", json!({"runtimeThreadId":"t"}), Some("t"))
        .unwrap();
    let header = s.teammates[0].clone();
    begin_ledger(
        &mut s,
        "someone_elses".into(),
        String::new(),
        header,
        None,
        &mut Tx::default(),
    );
    pump(&mut s, "the live view", |s| {
        s.ledger.as_ref().is_some_and(|p| p.snapshot.running)
    });
    assert!(!can_stop(&s));
    // Even a forged ownership record is not enough on the native engine: the process must hold the turn.
    s.own_turn = Some(OwnTurn {
        conversation: "someone_elses".into(),
        tip: Some("someone_elses".into()),
        before: None,
    });
    assert!(
        !can_stop(&s),
        "native ownership is the registry, not a flag in the window"
    );
    assert!(locust_core::engine_api::api().stop("someone_elses").is_err());
}

#[test]
fn stop_survives_reopening_an_owned_native_turn_from_recent() {
    let (_dirs, store, mut s) = setup();
    let _g = native::hooks::install(store, fake("resume-interrupt"));
    // An earlier native conversation to continue.
    let mut tx = Tx::default();
    *crate::invariants::lock(&native::hooks::STATE) = (native::store(), fake("success"));
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut tx);
    pump(&mut s, "the first answer", |s| answers(s) == 1 && idle(s));
    let anchor = s
        .ledger
        .as_ref()
        .unwrap()
        .conversation
        .conversation_id
        .clone()
        .unwrap();
    // Start a long turn and wait for Stop.
    *crate::invariants::lock(&native::hooks::STATE) = (native::store(), fake("resume-interrupt"));
    s.draft.replace_text("Synthetic follow-up");
    send(&mut s, &mut tx);
    pump(&mut s, "Stop to appear", can_stop);
    // Leave the view (another teammate), then reopen the running turn from Recent.
    select_teammate(&mut s, "tm_argon", &mut tx);
    assert!(s.ledger.is_none() && !can_stop(&s));
    let listed = native::list_recent(12, true).unwrap();
    let running = listed
        .summaries
        .iter()
        .find(|m| m.running)
        .expect("a running native turn")
        .clone();
    s.ledger_summaries
        .insert(running.mission_id.clone(), running.clone());
    open_recent(
        &mut s,
        ConversationRow {
            id: running.mission_id.clone(),
            teammate: "Codex".into(),
            title: running.title.clone(),
            started_by: "native".into(),
            state: "running".into(),
            updated: running.updated.clone(),
        },
        &mut tx,
    );
    assert!(
        s.own_turn.is_none(),
        "the window's own flag was cleared by leaving the view"
    );
    pump(&mut s, "the reopened turn to stream", |s| {
        s.ledger.as_ref().is_some_and(|p| p.snapshot.running) && s.flight.is_some()
    });
    assert!(
        can_stop(&s),
        "ownership is the process registry: Stop stays for an owned turn after reopening"
    );
    stop(&mut s);
    pump(&mut s, "the stopped turn", |s| {
        s.ledger.as_ref().is_some_and(|p| !p.snapshot.running)
            && s.ledger.as_ref().is_some_and(|p| {
                p.items
                    .iter()
                    .any(|i| matches!(i, ledger::Item::Note { text, .. } if text == "Stopped"))
            })
    });
    assert!(!can_stop(&s));
    let _ = anchor;
}

#[test]
fn a_stale_completed_pane_cannot_send_beside_a_turn_started_elsewhere() {
    let (dirs, store, mut s) = setup();
    let _g = native::hooks::install(store.clone(), fake("resume"));
    // Electron's completed conversation, shown in the pane.
    let ledger = dirs.0.join("electron/mission-ledger");
    let mk = |id: &str, parent: Option<&str>, thread: &str, done: bool| {
        let mut meta = json!({"missionId":id,"prompt":format!("prompt {id}"),"runtime":"codex","model":"synthetic-model","createdAt":"2026-11-01T00:00:00.000Z"});
        if let Some(p) = parent {
            meta["continuesFrom"] = json!({"missionId":p,"checkpointEpoch":1,"reason":"follow-up"});
        }
        let mut lines = vec![
            json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"metadata":meta}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-11-01T00:00:01.000Z","type":"run.started","payload":{"runtimeThreadId":thread}}}),
        ];
        if done {
            lines.push(json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-11-01T00:00:02.000Z","type":"run.completed","payload":{"runtimeThreadId":thread}}}));
        }
        std::fs::write(
            ledger.join(format!("{id}.jsonl")),
            lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
        )
        .unwrap();
    };
    mk("win_a", None, "thread_old", true);
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(ledger.join("win_a.jsonl"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let header = s.teammates[0].clone();
    let mut tx = Tx::default();
    begin_ledger(&mut s, "win_a".into(), String::new(), header, None, &mut tx);
    pump(&mut s, "the completed view", |s| {
        s.ledger.as_ref().is_some_and(|p| !p.loading)
    });
    assert_eq!(s.ledger.as_ref().unwrap().snapshot.tip, "win_a");
    // Electron starts child B while the idle pane has stopped polling.
    mk("win_b", Some("win_a"), "thread_fake", false);
    s.draft.replace_text("Synthetic follow-up");
    assert!(
        can_send(&s),
        "the pane still looks idle: the window cannot know"
    );
    send(&mut s, &mut tx);
    pump(&mut s, "the refusal", |s| {
        s.sending.is_pending() == false && s.draft_return_note.as_deref().is_some_and(|why| why.contains("still running"))
    });
    assert_eq!(
        s.draft.text, "Synthetic follow-up",
        "the unsent message is put back"
    );
    let why = s.draft_return_note.clone().unwrap();
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1240.0, 860.0), rune::Env::new(true, 1.0)));
    for _ in 0..5 { rt.frame(0.05); }
    let said: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).filter(|words| words.contains(&why)).collect();
    assert_eq!(said, [why], "a refusal is shown, not swallowed, and shown once: beside the box (App.tsx:5946)");
    let fill = |rt: &rune::Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("composer-refusal")).unwrap().fill;
    let refused = fill(&rt);
    rt.state.draft_return_note = Some("A plain note.".into());
    rt.invalidate();
    for _ in 0..5 { rt.frame(0.05); }
    assert_ne!(fill(&rt), refused, "a refusal looks like a failure, not like a note");
    assert!(
        !dirs.0.join("native/mission-ledger").exists()
            || std::fs::read_dir(dirs.0.join("native/mission-ledger"))
                .unwrap()
                .count()
                == 0
    );
}

#[test]
fn a_teammate_native_cannot_run_sends_nothing() {
    let (dirs, store, mut s) = setup();
    let _g = native::hooks::install(store, fake("success"));
    select_teammate(&mut s, "tm_argon", &mut Tx::default());
    s.draft.replace_text("Synthetic prompt");
    assert!(native_blocked(&s));
    assert!(
        !can_send(&s),
        "Send is off for a teammate that runs in Locust for now"
    );
    // Even if a send were forced, the engine refuses and creates no ledger.
    let refused = locust_core::engine_api::api().send(
        native::Send {
            teammate: s.teammates[1].clone(),
            conversation: None,
            prompt: "x".into(),
            model: None,
            effort: None,
        },
        native::Origin::default(),
    );
    assert!(refused.unwrap_err().contains("runs in Locust for now"));
    assert!(!dirs.0.join("native/mission-ledger").exists());
}

#[test]
fn door_engine_still_goes_through_the_door_path() {
    let (_dirs, _store, mut s) = setup();
    s.engine = Some(Kind::Door);
    select_teammate(&mut s, "tm_argon", &mut Tx::default());
    s.draft.replace_text("hello");
    assert!(
        !native_blocked(&s),
        "on the door every teammate sends as before"
    );
    assert!(can_send(&s));
    assert_eq!(agent_line(&s, &s.teammates[1]), "Antigravity · m");
    assert!(!can_stop(&s));
}

/// the-next-turn-is-not-refused-while-the-last-winds-down.test.ts: Electron's window sent a queued follow-up on seeing
/// the end, while the host still held the turn, and the host refused it. Rust's window reads a turn the engine still
/// holds as running, so a queued follow-up waits (the row is removed before dispatch, so a refusal would lose it), and
/// goes on the first tick after the engine lets go.
// case: takes the next turn of that conversation
#[test]
fn a_queued_follow_up_waits_while_the_last_turn_winds_down_then_goes() {
    let (_dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    let _g = native::hooks::install(store.clone(), fake("success"));
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            native::hooks::HOLD_WIND_DOWN.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let release = Release;
    native::hooks::HOLD_WIND_DOWN.store(true, std::sync::atomic::Ordering::Relaxed);
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the answer in the ledger", |s| answers(s) >= 1);
    let id = s.ledger.as_ref().and_then(|p| p.conversation.conversation_id.clone()).unwrap();
    // Seeing words only proves the stream reached the window. This test is
    // about the already-ended run which still owns its admission slot, so
    // wait for the exact worker to reach the existing wind-down gate.
    pump(&mut s, "the recorded end held before release", |_| {
        crate::invariants::lock(&native::hooks::AT_WIND_DOWN).contains(&id)
    });
    assert!(native::turn_records(&id).unwrap().events.iter().any(|e| e["type"] == "run.completed"),
        "the terminal receipt exists before testing the queued follow-up");
    assert!(locust_core::engine_api::api().owns(&id), "the engine still holds the turn");
    // The window reads a turn the engine still holds as running, so nothing goes yet.
    assert!(turn_running(&s));
    *crate::invariants::lock(&native::hooks::STATE) = (Some(store.clone()), fake("resume"));
    assert!(enqueue_follow_up(&mut s, "Synthetic follow-up".into(), vec![]));
    drain_queue_after_turn(&mut s, &mut Tx::default());
    assert_eq!(s.queue_rows.len(), 1, "it waits rather than being refused and lost");
    assert!(!s.sending.is_pending());
    drop(release);
    pump(&mut s, "the follow-up's answer", |s| {
        idle(s) && answers(s) >= 2
    });
    assert!(s.queue_rows.is_empty());
}

/// a-handoff-says-what-it-carries.test.ts in the window: with the next reply picked for another runtime, the line under
/// the box is the handoff as the send would compose it, read once for what is on screen.
#[test]
fn the_box_says_what_a_reply_on_another_runtime_carries() {
    let (_dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    let _g = native::hooks::install(store.clone(), fake("success"));
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the answer", |s| idle(s) && answers(s) >= 1);
    let teammate = s.ledger.as_ref().unwrap().header.id.clone();
    handoff_divider::refresh_preview(&mut s, 0.0, &mut Tx::default());
    assert!(s.handoff_preview.is_none(), "the same runtime has nothing to preview");
    s.picks.insert(teammate, TurnPick { model: "sonnet".into(), effort: None, runtime: Some("claude".into()), account: None });
    handoff_divider::refresh_preview(&mut s, 0.0, &mut Tx::default());
    let (wake, answer) = std::sync::mpsc::channel();
    s.handoff_preview_clock.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    handoff_divider::refresh_preview(&mut s, 0.351, &mut Tx::default());
    answer.recv_timeout(std::time::Duration::from_secs(30)).expect("the preview worker answers");
    handoff_divider::refresh_preview(&mut s, 0.351, &mut Tx::default());
    let line = s.handoff_preview.as_ref().and_then(|(_, line)| line.clone()).expect("a preview");
    assert!(line.starts_with("It carries the task"), "{line}");
    // The box draws that line, not a fixed list of every part.
    let mut rt = rune::Runtime::new(s, |s, _| handoff_divider::composer_omissions(s, &s.ledger.as_ref().unwrap().header, &Palette::new(true)).unwrap(), (600.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let drawn: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(drawn.iter().any(|t| *t == line), "{drawn:?}");
}

/// Electron draws Home only when no conversation is open (App.tsx: FirstLaunch under `liveRun === undefined`), so its
/// message box there has no reply to hand over. Colin, 4 Dec: the open conversation's "It carries the task..." strip and
/// its leave-out buttons stayed under Home.
#[test]
fn home_draws_no_handoff_strip_from_the_conversation_left_behind() {
    // case: a-handoff-says-what-it-carries.test.ts (Home has no reply to carry)
    let (_dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    let _g = native::hooks::install(store.clone(), fake("success"));
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the answer", |s| idle(s) && answers(s) >= 1);
    let teammate = s.ledger.as_ref().unwrap().header.id.clone();
    s.picks.insert(teammate, TurnPick { model: "sonnet".into(), effort: None, runtime: Some("claude".into()), account: None });
    handoff_divider::refresh_preview(&mut s, 0.0, &mut Tx::default());
    assert!(handoff_divider::composer_omissions(&s, &s.ledger.as_ref().unwrap().header, &Palette::new(true)).is_some(), "the conversation itself shows it");
    crate::pages::show(&mut s, crate::pages::Page::Home);
    handoff_divider::refresh_preview(&mut s, 0.0, &mut Tx::default());
    assert!(s.handoff_preview.is_none(), "Home composes no handoff");
    assert!(handoff_divider::composer_omissions(&s, &s.ledger.as_ref().unwrap().header, &Palette::new(true)).is_none(), "Home draws no strip");
}

// App.tsx:3880–3884,5743–5746: a saved newChatRoute applies on Home. This
// fake app-server requires Ask/read-only (m1-app-server.py:34,101–106),
// so these navigation tests use a saved Ask profile, not untouched Home.
fn save_home_fixture_route(s: &mut State, store: &Store) {
    locust_core::workspace_settings::write_settings(store, &json!({
        "newChatRoute": { "runtime": "codex", "model": "synthetic-model", "mode": "ask" }
    })).unwrap();
    take_team_connectors(s, locust_core::people::team(store).unwrap());
}

/// Electron's Home press closes the shown conversation (App.tsx onHome), so a message typed on Home starts a new
/// conversation. Colin, 4 Dec: one typed on Home went into an old lane's conversation that was still open behind it.
#[test]
fn a_message_typed_on_home_starts_a_new_conversation_not_a_follow_up() {
    // case: Home's composer starts a mission (App.tsx onHome + FirstLaunch under liveRun === undefined)
    let (dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    open_folder(&mut s, &dirs, &store);
    save_home_fixture_route(&mut s, &store);
    let _g = native::hooks::install(store.clone(), fake("success"));
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the answer", |s| idle(s) && answers(s) >= 1);
    let first = s.ledger.as_ref().and_then(|p| p.conversation.conversation_id.clone()).expect("a conversation");
    crate::home_panel::open_home(&mut s);
    assert!(s.ledger.is_none(), "Home closes the conversation it was opened from");
    s.draft.replace_text("Synthetic prompt") /* the fake app-server answers only this prompt */;
    send(&mut s, &mut Tx::default());
    let flight = s.flight.as_ref().expect("the message went");
    assert_ne!(flight.conversation_id.as_deref(), Some(first.as_str()), "not a follow-up to the conversation left behind");
    assert!(flight.conversation_id.is_none(), "a new conversation");
    assert!(!crate::pages::is(&s, crate::pages::Page::Home), "the new conversation is on screen, not hidden behind Home");
    // Let the run end here: engine_api's running list is process-wide, and a run left going holds up the next test's wait.
    pump(&mut s, "the Home message's answer", |s| idle(s) && answers(s) >= 1 && locust_core::engine_api::api().running().is_empty());
    assert_ne!(s.ledger.as_ref().and_then(|p| p.conversation.conversation_id.clone()).as_deref(), Some(first.as_str()));
}

/// However Home was reached, a message sent there is a new conversation: with no conversation open, the teammate's last
/// one is still on file (Big Brother, 4 Dec), and Home was set without the Home press.
#[test]
fn a_send_on_home_is_new_even_with_the_teammates_last_conversation_on_file() {
    // case: Home's composer starts a mission (App.tsx FirstLaunch under liveRun === undefined)
    let (dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    open_folder(&mut s, &dirs, &store);
    save_home_fixture_route(&mut s, &store);
    let _g = native::hooks::install(store.clone(), fake("success"));
    s.ledger = None;
    let teammate = s.teammates.get(s.selected).expect("a teammate").id.clone();
    s.conversations.insert(teammate, Conversation { conversation_id: Some("old".into()), turns: Vec::new() });
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s.draft.replace_text("Synthetic prompt") /* the fake app-server answers only this prompt */;
    send(&mut s, &mut Tx::default());
    let flight = s.flight.as_ref().expect("the message went");
    assert!(flight.conversation_id.is_none(), "{:?}", flight.conversation_id);
    // Let the run end here (engine_api's running list is process-wide).
    pump(&mut s, "the Home message's answer", |s| idle(s) && answers(s) >= 1 && locust_core::engine_api::api().running().is_empty());
}

fn assert_main_composer(s: &mut State, page: pages::Page, id: Option<&str>, chip: Option<&str>) {
    assert_eq!(page_shown(s), page);
    let target = composer_target(s).expect("composer target");
    // Home picks nobody, and what it started stays nobody's wherever it is opened from.
    assert_eq!(target.teammate.id, LEDGER_TARGET);
    assert_eq!(target.conversation_id(), id);
    let mut rt = rune::Runtime::new(std::mem::take(s), view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let label = rt.elements().into_iter().find(|el| el.key.as_deref() == Some("model-chip"))
        .and_then(|el| el.label);
    match chip {
        Some(expected) => assert!(label.as_deref().is_some_and(|label| label.contains(expected)), "{label:?}"),
        None => assert_eq!(label, None),
    }
    *s = rt.state;
}

// case: App.tsx onHome starts a fresh mission and followRouteOf follows the conversation opened from Recent
#[test]
fn the_main_composer_follows_home_recent_board_stop_and_follow_up() {
    let (dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    open_folder(&mut s, &dirs, &store);
    save_home_fixture_route(&mut s, &store);
    let _hooks = native::hooks::install(store.clone(), fake("success"));
    let mut tx = Tx::default();
    let model = Some("Synthetic Model");

    home_panel::open_home(&mut s);
    assert_main_composer(&mut s, pages::Page::Home, None, model);
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut tx);
    assert_main_composer(&mut s, pages::Page::Conversation, None, model);
    pump(&mut s, "first Home answer", |s| answers(s) == 1 && idle(s));
    let first = composer_target(&s).unwrap().conversation_id().unwrap().to_owned();
    let listed = native::list_recent(12, true).unwrap();
    let recent = listed.summaries.into_iter().find(|meta| meta.mission_id == first)
        .expect("first Home send is listed");
    s.ledger_summaries.insert(first.clone(), recent.clone());
    open_recent(&mut s, ConversationRow {
        id: first.clone(),
        teammate: "Codec".into(),
        title: recent.title,
        started_by: "native".into(),
        state: "completed".into(),
        updated: recent.updated,
    }, &mut tx);
    pump(&mut s, "sidebar conversation", |s| answers(s) == 1 && idle(s));
    assert_main_composer(&mut s, pages::Page::Conversation, Some(&first), model);

    home_panel::open_home(&mut s);
    assert_main_composer(&mut s, pages::Page::Home, None, model);
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut tx);
    assert_main_composer(&mut s, pages::Page::Conversation, None, model);
    pump(&mut s, "second Home answer", |s| answers(s) == 1 && idle(s));
    let second = composer_target(&s).unwrap().conversation_id().unwrap().to_owned();
    assert_ne!(first, second);

    home_panel::open_board(&mut s);
    assert_main_composer(&mut s, pages::Page::Board, None, None);
    pages::show(&mut s, pages::Page::Conversation);
    assert_main_composer(&mut s, pages::Page::Conversation, Some(&second), model);

    *crate::invariants::lock(&native::hooks::STATE) = (Some(store.clone()), fake("resume-interrupt"));
    s.draft.replace_text("Synthetic follow-up");
    send(&mut s, &mut tx);
    pump(&mut s, "Stop to appear", can_stop);
    stop(&mut s);
    pump(&mut s, "stopped answer", |s| !s.stopping.is_pending() && idle(s) && !can_stop(s));
    assert_main_composer(&mut s, pages::Page::Conversation, Some(&second), model);

    *crate::invariants::lock(&native::hooks::STATE) = (Some(store), fake("resume"));
    s.draft.replace_text("Synthetic follow-up");
    send(&mut s, &mut tx);
    assert_eq!(s.flight.as_ref().unwrap().conversation_id.as_deref(), Some(second.as_str()));
    pump(&mut s, "follow-up answer", |s| answers(s) == 2 && idle(s));
    assert_main_composer(&mut s, pages::Page::Conversation, Some(&second), model);
}

// case: App.tsx sends with the target the workroom would open, including after visiting another screen
#[test]
fn main_sends_from_board_team_and_missions_start_new_turns() {
    for page in [pages::Page::Board, pages::Page::Team, pages::Page::Missions] {
        let (_dirs, store, mut s) = setup();
        s.data = Some(store.clone());
        let _hooks = native::hooks::install(store, fake("success"));
        let mut tx = Tx::default();
        s.draft.replace_text("Synthetic prompt");
        send(&mut s, &mut tx);
        pump(&mut s, "first answer", |s| answers(s) == 1 && idle(s));
        let old = composer_target(&s).unwrap().conversation_id().unwrap().to_owned();
        pages::show(&mut s, page);
        s.draft.replace_text("Synthetic prompt");
        send(&mut s, &mut tx);
        let flight = s.flight.as_ref().expect("message sent");
        assert_eq!(flight.conversation_id, None, "{page:?}");
        assert_eq!(flight.after_tip, None, "{page:?}");
        assert_eq!(page_shown(&s), pages::Page::Conversation);
        pump(&mut s, "new answer", |s| answers(s) == 1 && idle(s));
        assert_ne!(composer_target(&s).unwrap().conversation_id(), Some(old.as_str()));
    }
}

// Electron main/codex-mission.ts:1699, shared/start-phase.ts:12–25,
// renderer/startPhase.ts:13–45 and ThreadItems.tsx:1100–1105: a held
// readiness check is a real "Looking for" headline, not a generic start.
#[test]
fn the_live_thread_says_looking_for_the_agent_while_readiness_is_held() {
    use std::sync::{Arc, Mutex, mpsc};
    let (dirs, store, mut s) = setup();
    s.data = Some(store.clone());
    // Same saved Home route as the real fake-app-server Home send tests.
    open_folder(&mut s, &dirs, &store);
    save_home_fixture_route(&mut s, &store);
    s.browser.initialized = true;
    s.selected_ready = true;
    s.route_can_run = true;
    seed_picture_agents(&mut s);
    pages::show(&mut s, pages::Page::Home);
    let _engine = native::hooks::install(store, fake("success"));
    let (arriving, arrived) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(Some(held));
    let found = locust_core::agents::Found {
        id: "codex".into(), display_name: "Codex".into(), installed: true, version: None,
        auth: locust_core::agents::Auth::Authenticated, ready: true,
        status: locust_core::agents::Probe::Ready, unsupported_note: None, through_cli: false, checking: false,
    };
    *locust_core::invariants::lock(&native::hooks::READINESS) = Some(Arc::new(locust_core::agents::StartReadiness::new(
        locust_core::agents::StartReadinessOptions {
            ttl_ms: 60_000, now: Box::new(|| 1),
            held: Box::new(move || {
                if let Some(hold) = held.lock().unwrap().take() {
                    arriving.send(()).unwrap();
                    let _ = hold.recv_timeout(Duration::from_secs(30));
                }
                Some(locust_core::agents::HeldAnswer { at: 0, value: vec![found.clone()] })
            }),
            store: Box::new(|_| {}), sweep: Box::new(Vec::new), ask_one: Box::new(|_| Ok(None)),
            sweep_only: Default::default(),
        }
    )));
    // The fake app-server's existing success witness accepts this prompt.
    s.draft.replace_text("Synthetic prompt");
    let mut rt = rune::Runtime::new(s, view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    for _ in 0..8 { rt.frame(0.05); }
    assert!(can_send(&rt.state), "the mounted Home composer can send");
    let (x, y) = rt.find("send").expect("the Home Send button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Rune dispatches pointer handlers on the next frame, not at pointer_up.
    rt.frame(0.05);
    assert!(rt.state.flight.is_some(), "the actual press created a flight: {}", rt.state.status);
    arrived.recv_timeout(Duration::from_secs(30)).expect("the actual send reached its readiness check");
    let woke = rt.update_if(|s, _| send_away::poll(s));
    rt.frame(0.05);
    let label = rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some("live-step-label"))
        .expect("the waiting thread has a live headline");
    assert!(label.text.as_deref() == Some("Looking for Codex…") || label.label.as_deref() == Some("Looking for Codex…"), "drawn label {:?}, text {:?}", label.label, label.text);
    assert!(woke, "a phase-only data wake invalidates the mounted line");
    release.send(()).unwrap();
    pump(&mut rt.state, "the fake turn ended", idle);
}

/// Codex alone is ready on this computer, and `store` has a folder open.
/// The open folder, which is where a message from Home works.
fn open_folder(s: &mut State, dirs: &Dirs, store: &Store) {
    let work = dirs.0.join("work").to_string_lossy().into_owned();
    store.save_json("workspace.json", &json!({"schemaVersion": 1, "path": work})).unwrap();
    s.home.folder_path = Some(work);
}

fn codex_ready(s: &mut State, dirs: &Dirs, store: &Store) {
    open_folder(s, dirs, store);
    s.data = Some(store.clone());
    s.settings_panel.agents = Some(vec![locust_core::agents::Found {
        id: "codex".into(), display_name: "Codex CLI".into(), installed: true, version: Some("1.0.0".into()),
        auth: locust_core::agents::Auth::Unknown, ready: true, status: locust_core::agents::Probe::Ready,
        unsupported_note: None, through_cli: false, checking: false,
    }]);
}

// Electron status.ts:98-116: a teammate nobody chose an agent for starts on the first one ready here. Every ready-made
// team is made of them. Read as the window reads them, not built by hand: the reader is what called them unable to run.
#[test]
fn a_teammate_with_no_agent_chosen_takes_its_first_message_on_the_one_that_is_ready() {
    let (dirs, store, mut s) = setup();
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [{
        "teammateId": "tm_iris", "name": "Iris", "role": "Custom", "hue": "blue", "createdAt": "2026-12-01T09:00:00.000Z"
    }]})).unwrap();
    let team = native::roster_in(&store).unwrap();
    assert_eq!((team.len(), team[0].runtime.as_deref()), (1, None));
    apply_team(&mut s, team);
    let _g = native::hooks::install(store.clone(), fake("no-model")); // no model chosen either: the account's own
    codex_ready(&mut s, &dirs, &store);
    select_teammate(&mut s, "tm_iris", &mut Tx::default());
    assert_eq!(composer_target(&s).unwrap().teammate.id, "tm_iris");
    pick_composer_mode(&mut s, "ask".into()); // the only mode the stand-in takes
    s.draft.replace_text("Synthetic prompt");
    assert!(can_send(&s));
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the first answer", |s| answers(s) == 1 && idle(s));
    let team = native::roster_in(&store).unwrap();
    assert_eq!(team[0].runtime.as_deref(), Some("codex"), "and is remembered on it (index.ts rememberRoute)");
}

// App.tsx:740, 10838: a message typed on Home is a plain conversation, whether there is a team or not.
#[test]
fn a_message_from_home_with_no_team_starts_a_conversation_nobody_owns_and_goes_on_in_it() {
    let (dirs, store, mut s) = setup();
    apply_team(&mut s, Vec::new());
    let _g = native::hooks::install(store.clone(), fake("success"));
    codex_ready(&mut s, &dirs, &store);
    save_home_fixture_route(&mut s, &store);
    pages::show(&mut s, pages::Page::Home);
    s.draft.replace_text("Synthetic prompt");
    assert!(can_send(&s));
    send(&mut s, &mut Tx::default());
    assert!(pages::is(&s, pages::Page::Conversation));
    assert_eq!(selected_conversation(&s).unwrap().0.name, "Codex", "on its way under its agent's name");
    pump(&mut s, "the first answer", |s| answers(s) == 1 && idle(s));
    let header = &s.ledger.as_ref().unwrap().header;
    assert_eq!((header.id.as_str(), header.name.as_str()), (LEDGER_TARGET, "Codex"));

    *crate::invariants::lock(&native::hooks::STATE) = (native::store(), fake("resume"));
    s.draft.replace_text("Synthetic follow-up");
    assert!(can_send(&s));
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the second answer", |s| answers(s) == 2 && idle(s));
    let owners = locust_core::people::team(&store).unwrap()["missionOwners"].clone();
    assert!(owners.as_object().is_none_or(|all| all.is_empty()), "neither turn is anybody's: {owners}");
}

#[test]
fn a_message_from_home_is_not_the_first_teammates() {
    let (dirs, store, mut s) = setup();
    let _g = native::hooks::install(store.clone(), fake("success"));
    codex_ready(&mut s, &dirs, &store);
    save_home_fixture_route(&mut s, &store);
    pages::show(&mut s, pages::Page::Home);
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the first answer", |s| answers(s) == 1 && idle(s));
    assert_eq!(s.ledger.as_ref().unwrap().header.id, LEDGER_TARGET);
    assert!(s.teammates.get(s.selected).is_none(), "nobody is picked");
    assert!(s.conversations["tm_codec"].turns.is_empty());
}

#[test]
fn a_message_from_home_that_is_refused_is_back_in_homes_box() {
    let (dirs, store, mut s) = setup();
    apply_team(&mut s, Vec::new());
    codex_ready(&mut s, &dirs, &store);
    s.test_send = Some(std::sync::Arc::new(|_, _| Err("Codex could not start.".into())));
    pages::show(&mut s, pages::Page::Home);
    composer_wiring::sync_draft_key(&mut s);
    s.draft.replace_text("Synthetic prompt");
    send(&mut s, &mut Tx::default());
    pump(&mut s, "the refusal", |s| s.flight.is_none());
    assert!(pages::is(&s, pages::Page::Home), "there is no conversation to stand in");
    assert_eq!(s.draft.text, "Synthetic prompt");
    assert!(can_send(&s));
}
