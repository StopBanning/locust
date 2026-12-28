//! The interrupted-run card (Electron `ResumeCard.tsx`). A turn Locust's quit cut short, whose checkpoint the record can
//! vouch for, offers Electron's control: "Resume from checkpoint", or "Resume anyway" beside the caution when an action
//! never reported back. The press asks the engine to reconcile a fresh checkpoint and start the next turn from its
//! brief. The card shows the engine's refusal inline if the press could not start a turn.
use super::*;
use crate::look::{controls::Look, icons};
use crate::recovery::Offer;
use std::sync::OnceLock;

pub(super) struct Attempt {
    mission: String,
    refusal: Arc<OnceLock<String>>,
}

fn resume(s: &mut State, mission: String, _recorded_runtime: String) {
    if s.flight.is_some() || s.sending.is_pending() || locust_core::invariants::lock(&s.turn_undo.resume_unknown).contains(&mission) {
        return;
    }
    let Some(pane) = s.ledger.as_ref().filter(|pane| {
        pane.snapshot.tip == mission && matches!(pane.snapshot.recovery, Some(Offer::Resume { .. }))
    }) else {
        return;
    };
    let Some(request) = crate::thread_view::resume_route(s, mission.clone()) else { return };
    let header = pane.header.clone();
    let conversation_id = pane.conversation.conversation_id.clone();
    let refusal = Arc::new(OnceLock::new());
    s.turn_undo.resume_attempt = Some(Attempt { mission: mission.clone(), refusal: refusal.clone() });

    // Use the window's normal send completion and ledger tracking. Keep the raw refusal with this card's mission.
    s.own_turn = None;
    s.turn_undo.resume_pick = s.picks.remove(&header.id).map(|pick| (header.id.clone(), pick));
    s.picks.remove(LEDGER_TARGET);
    s.ledger_job.cancel();
    s.model_menu = None;
    set_status(s, &header.id, "Sending…", StatusTone::Muted);
    s.flight = Some(Flight {
        teammate_id: header.id.clone(),
        conversation_id: conversation_id.clone(),
        header: Some(header),
        after_tip: Some(mission.clone()),
        message: None,
    });
    let unknown = s.turn_undo.resume_unknown.clone();
    s.sending.request((request, conversation_id), move |(request, anchor)| {
        let mission=request.mission.clone();
        let result=locust_core::engine_api::api().resume_window(request).and_then(|answer| {
            if answer["ok"] == false {
                return Err(answer["error"]["message"].as_str().unwrap_or("The mission could not be resumed.").to_owned());
            }
            let receipt=&answer["data"];
            let successor=receipt["missionId"].as_str().filter(|id| locust_core::ledger::safe_id(id) && *id!=mission);
            let mode=receipt["mode"].as_str();
            match (successor,mode) {
                (Some(turn),Some(mode)) if answer["ok"]==true && receipt["continuesFrom"]["missionId"]==mission => Ok(engine::Started {
                    conversation_id: anchor.unwrap_or_else(||mission.clone()), mode:mode.to_owned(), turn:Some(turn.to_owned()),
                }),
                _=>Err(native::RESUME_UNKNOWN.into()),
            }
        });
        result.map_err(|why| {
            let why=if native::resume_answer_unknown(&why) {
                locust_core::invariants::lock(&unknown).insert(mission);
                native::RESUME_UNKNOWN.to_owned()
            } else {why};
            let _=refusal.set(why.clone());
            why
        })
    });
}

// The card is a snapshot, not authority. A pane can change between its last paint and the next press.
fn resume_current(s: &mut State, mission: &str, conversation: Option<&str>, runtime: &str, painted: &Offer) {
    if s.engine != Some(Kind::Native) || crate::pages::is(s, crate::pages::Page::Home) || crate::pages::is(s, crate::pages::Page::Board) || crate::pages::is(s, crate::pages::Page::Boot) {
        return;
    }
    let Some(pane) = &s.ledger else { return };
    let current = pane.snapshot.recovery.as_ref();
    if pane.snapshot.tip != mission || pane.conversation.conversation_id.as_deref() != conversation
        || current != Some(painted) || pane.snapshot.running
    {
        return;
    }
    if !pane.snapshot.turn_metas.iter().find(|m| m.mission_id == mission).is_some_and(|m| m.runtime == runtime) {
        return;
    }
    resume(s, mission.to_owned(), runtime.to_owned());
}

fn diff_icon(l: &Look, ink: &str) -> El {
    rune::icon(&icons::DIFF, 13.0).color(l.c(ink)).a11y_hidden()
}

// ResumeCard.tsx:73–75, shell.css:686–713. The shared button only accepts text;
// this local form uses the same control recipe and leads with the diff icon.
fn resume_button(l: &Look, label: &str, disabled: bool) -> El {
    let e = row().h(30.0).px(l.t.px("space-5") + 1.0).gap(7.0).center_y()
        .radius(l.t.px("radius-control")).fill(l.c("bg-control")).border(1.0, l.c("border-control"))
        .child(diff_icon(l, "text-secondary").key("resume-action-icon"))
        .child(text(label.to_owned()).font(type_::BODY).color(l.c("text-secondary")).key("resume-action-label"))
        .focusable(!disabled).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button").label(label.to_owned()).disabled(disabled);
    if disabled {
        e.opacity(0.5)
    } else {
        let ease = rune::Curve::tween(crate::look::motion::RECOVERY_CONTROL_HOVER_SECONDS, rune::Easing::EASE);
        e.cursor(rune::Cursor::Pointer).hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(ease, ease).press_scale(0.98)
    }
}

pub(super) fn card(s: &State, p: &Palette) -> Option<El> {
    let pane = s.ledger.as_ref()?;
    let tip = &pane.snapshot.tip;
    let runtime = pane.snapshot.turn_metas.iter().find(|m| &m.mission_id == tip)
        .map(|m| m.runtime.clone()).filter(|r| !r.is_empty());
    // ResumeCard.tsx:31–46. An offer we cannot act on is a standing receipt,
    // not an actionable card with its control missing.
    let unsupported = match pane.snapshot.recovery.as_ref() {
        Some(Offer::Resume { note, .. }) if s.engine != Some(Kind::Native) || runtime.is_none() || tip.is_empty() =>
            Some(Offer::Refused(note.clone())),
        _ => None,
    };
    let offer = unsupported.as_ref().or(pane.snapshot.recovery.as_ref());
    let unknown = locust_core::invariants::lock(&s.turn_undo.resume_unknown).contains(tip);
    let refusal = s.turn_undo.resume_attempt.as_ref()
        .filter(|attempt| &attempt.mission == tip)
        .and_then(|attempt| attempt.refusal.get());
    let refusal = refusal.map(String::as_str).or(unknown.then_some(native::RESUME_UNKNOWN));
    if offer.is_none() && refusal.is_none() {
        return None;
    }
    let l = Look::of(p);
    let gap = l.t.px("space-4");
    let inset = l.t.px("space-5");
    let (mut card, standing) = match offer {
        Some(Offer::Refused(note)) => {
            // ResumeCard.tsx:36–45, shell.css:1898–1911,18229–18243. The standing
            // rule adds its own inset outside the head and body's existing padding.
            (col().w_full().pl(2.0 + gap)
                .role("group").label("This cannot be resumed").key("resume-standing")
                .child(row().w(2.0).pin(Some(0.0), Some(0.0), None, Some(0.0))
                    .fill(l.c("border-card")).key("resume-standing-rule"))
                .child(row().w_full().px(inset).py(gap)
                    .child(text("Cannot be resumed from here").font(type_::SIDEBAR_HEAD.lh(type_::SIDEBAR_HEAD.size * type_::LEADING))
                        .color(l.c("text-secondary")).wrap_anywhere().key("resume-standing-title")))
                .child(text(note.clone()).font(type_::BODY).color(l.c("text-secondary"))
                    .px(inset).pb(inset).wrap_anywhere().key("resume-standing-note")), true)
        }
        Some(_) | None => {
            // shell.css:1610–1617. CSS padding starts inside the border.
            (col().w_full().gap(gap).padding(inset + 1.0)
                .radius(l.t.px("radius-card")).border(1.0, l.c("border-card"))
                .key("resume-card").role("group").label("Resume where it stopped"), false)
        }
    };
    if let Some(offer @ Offer::Resume { epoch, note, unverified }) = offer {
        // ResumeCard.tsx:51–57, shell.css:1619–1639,9461–9465.
        let checkpoint_time = pane.snapshot.recovery_checkpoint_label.as_deref().unwrap_or("time not recorded");
        card = card
            .child(row().w_full().gap(gap).flex_wrap().justify_between().center_y().key("resume-head")
                .child(row().gap(l.t.px("space-3")).center_y().key("resume-title")
                    .child(diff_icon(&l, "text-primary").key("resume-title-icon"))
                    .child(text("Interrupted — the last checkpoint was kept").font(type_::REPLY_HEADING_3.lh(type_::BODY_INHERITED.size * type_::LEADING))
                        .color(l.c("text-primary")).wrap_anywhere()))
                .child(text(format!("{checkpoint_time} · checkpoint {epoch}"))
                    .font(type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING))
                    .color(l.c("text-muted")).key("resume-checkpoint")))
            .child(text(note.clone()).font(type_::BODY).color(l.c("text-secondary"))
                .wrap_anywhere().key("resume-note"));
        if !unverified.is_empty() {
            // ResumeCard.tsx:64–70, shell.css:1642–1648. The marks hang in the
            // 16pt gutter; wrapped action names remain aligned.
            let mut list = col().w_full();
            for (index, name) in unverified.iter().enumerate() {
                list = list.child(row().w_full().items_start()
                    .child(text("•").font(type_::BODY).color(l.c("text-muted")).pl(l.t.px("space-3"))
                        .w(l.t.px("space-6")).a11y_hidden().key(format!("resume-bullet-{index}")))
                    .child(text(name.clone()).font(type_::TERMINAL_SCREEN.lh(type_::BODY.line_height))
                        .color(l.c("text-muted")).shrink().wrap_anywhere().key(format!("resume-unverified-name-{index}"))));
            }
            card = card.child(list);
        }
        // The current composer chooses the route, not the old turn. The original runtime
        // remains a stale-paint guard, and the engine determines the seam.
        if let (Some(runtime), Some(label)) = (runtime, locust_core::recovery::resume_control(offer)) {
            let tip = tip.clone();
            let painted = offer.clone();
            let conversation = pane.conversation.conversation_id.clone();
            let mut actions = row().w_full().gap(gap).flex_wrap().center_y().child(
                resume_button(&l, label, s.flight.is_some() || s.sending.is_pending() || pane.snapshot.running || unknown)
                    .key("resume-from-checkpoint")
                    .on_press(move |s: &mut State| resume_current(s, &tip, conversation.as_deref(), &runtime, &painted)),
            );
            if !unverified.is_empty() {
                actions = actions.child(
                    text(locust_core::recovery::RESUME_CAUTION).font(type_::BODY)
                        .color(l.c("text-muted")).wrap_anywhere().grow(1.0).key("resume-caution"),
                );
            }
            card = card.child(actions);
        }
    }
    if let Some(why) = refusal {
        let alert = text(format!("Not resumed: {why}")).key("resume-refusal").role("alert")
            .font(type_::BODY).color(l.c("red-text")).wrap_anywhere();
        card = card.child(if standing { alert.px(inset).pb(inset) } else { alert });
    }
    Some(card)
}

/// Electron `ResumeCard.tsx` and `App.tsx` `resumeMission`, in the window with no screen: a turn the quit cut short
/// offers "Resume from checkpoint"; the press picks it up on its own agent from the reconciled checkpoint, told what was
/// done rather than sent its prompt again; a doubt says "Resume anyway" beside the caution; a refusal has no button.
#[cfg(test)]
mod tests {
    use crate::*;
    use rune::{Env, Key, Runtime};
    use std::path::PathBuf;
    use std::time::Duration;

    struct Dirs(PathBuf);
    impl Drop for Dirs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..40 {
            rt.frame(0.05);
        }
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        settle(rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn pump(rt: &mut Runtime<State>, what: &str, mut done: impl FnMut(&State) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let mut now = 0.0;
        while !done(&rt.state) {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}: status {:?}", rt.state.status);
            rt.update(move |s, tx| {
                poll(s, now, tx);
            });
            rt.frame(0.3);
            now += 0.3;
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn texts(rt: &Runtime<State>) -> Vec<String> {
        rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    fn fake(scenario: &str) -> Option<(PathBuf, Vec<String>)> {
        Some((
            PathBuf::from("python3"),
            vec![format!("{}/scripts/fixtures/m1-app-server.py", env!("CARGO_MANIFEST_DIR")), scenario.into()],
        ))
    }

    fn first_record(store: &locust_core::store::Store, id: &str) -> serde_json::Value {
        let path = store.write_path(id).unwrap();
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        serde_json::from_str(text.lines().next().unwrap()).unwrap()
    }

    fn interrupted() -> (Dirs, locust_core::store::Store, Runtime<State>, String, native::hooks::Guard) {
        let root = std::env::temp_dir().join(format!("locust-resume-card-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let _dirs = Dirs(root.clone());
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store
            .save_json(
                "teammates.json",
                &serde_json::json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "role": "Code & Migrations", "hue": "lime",
                    "createdAt": "2026-11-26T00:00:00.000Z", "folder": root.join("work").to_string_lossy(), "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}}],
                    "missionOwners": {}, "settings": {}}),
            )
            .unwrap();
        let hook = native::hooks::install(store.clone(), fake("interrupt"));
        let mut s = State::default();
        s.engine = Some(Kind::Native);
        s.data = Some(store.clone());
        apply_team(
            &mut s,
            vec![Teammate {
                id: "tm_codec".into(),
                name: "Codec".into(),
                role: "Code & Migrations".into(),
                runtime: Some("codex".into()),
                model: Some("synthetic-model".into()),
                account: None,
                busy: false,
                runs_in: "ask".into(),
                folder: Some(root.join("work").to_string_lossy().into()),
            }],
        );
        let mut rt = Runtime::new(s, view, (1100.0, 780.0), Env::new(true, 1.0));
        rt.frame(0.0);
        click(&mut rt, "composer");
        rt.paste("Synthetic prompt");
        rt.frame(0.016);
        rt.key(Key::Enter.into());
        rt.frame(0.016);
        pump(&mut rt, "the turn to run", |s| s.ledger.as_ref().is_some_and(|p| p.snapshot.running && !p.snapshot.tip.is_empty()));
        let cut_short = rt.state.ledger.as_ref().map(|p| p.snapshot.tip.clone()).unwrap();
        assert!(rt.find("resume-from-checkpoint").is_none(), "nothing to resume while it runs");

        // Locust quits under the turn, as the window closes it (through the engine); the card reads the checkpoint the quit kept.
        locust_core::engine_api::api().shut_down();
        locust_core::engine_api::api().wait_for_shutdown();
        drop(hook);
        let hook = native::hooks::install(store.clone(), fake("cards-share"));
        pump(&mut rt, "the card", |s| s.flight.is_none() && s.ledger.as_ref().is_some_and(|p| !p.snapshot.running && p.snapshot.recovery.is_some()));
        settle(&mut rt);
        let shown = texts(&rt);
        assert!(shown.iter().any(|t| t == "Interrupted — the last checkpoint was kept"), "{shown:?}");
        assert!(shown.iter().any(|t| t == "Resume from checkpoint"), "{shown:?}");
        assert!(!shown.iter().any(|t| t == "Cannot be resumed from here"), "{shown:?}");
        (_dirs, store, rt, cut_short, hook)
    }

    // case: continues the conversation from the checkpoint the quit kept, on the same agent, with Electron's control
    #[test]
    fn resume_from_checkpoint_picks_up_a_turn_the_quit_cut_short_on_its_own_agent() {
        let (dirs, store, mut rt, cut_short, _hook) = interrupted();
        click(&mut rt, "resume-from-checkpoint");
        assert!(rt.state.flight.is_some(), "the press starts the resume");
        pump(&mut rt, "the resumed turn", |s| {
            s.flight.is_none() && s.ledger.as_ref().is_some_and(|p| !p.snapshot.running && !p.snapshot.tip.is_empty() && p.snapshot.tip != cut_short)
        });
        settle(&mut rt);
        let next = rt.state.ledger.as_ref().map(|p| p.snapshot.tip.clone()).unwrap();
        let metadata = first_record(&store, &next)["metadata"].clone();
        assert_eq!(metadata["continuesFrom"]["missionId"], serde_json::json!(cut_short));
        assert_eq!(metadata["continuesFrom"]["reason"], "follow-up", "on the same agent");
        assert_eq!(metadata["runtime"], "codex");
        assert_eq!(metadata["startedBy"], serde_json::json!({"kind": "resume", "epoch": 2}));
        let told = std::fs::read_to_string(dirs.0.join("last-prompt.txt")).unwrap();
        assert!(told.contains("Synthetic prompt") && told.trim() != "Synthetic prompt", "told from the checkpoint: {told}");
        assert!(rt.find("resume-from-checkpoint").is_none(), "the resumed turn finished: nothing left to resume");

        // A doubt: "Resume anyway", the caution beside it. A refusal: words, no button.
        rt.update(|s, _| {
            if let Some(pane) = s.ledger.as_mut() {
                pane.snapshot.recovery = Some(locust_core::recovery::Offer::Resume { epoch: 3, note: "One action started and never reported an outcome, so whether it took effect is unknown.".into(), unverified: vec!["npm publish".into()] });
            }
        });
        settle(&mut rt);
        let shown = texts(&rt);
        assert!(shown.iter().any(|t| t == "Resume anyway"), "{shown:?}");
        assert!(shown.iter().any(|t| t == "Check those first — the next run is told to verify them before building on them."), "{shown:?}");
        rt.update(|s, _| {
            if let Some(pane) = s.ledger.as_mut() {
                pane.snapshot.recovery = Some(locust_core::recovery::Offer::Refused("The mission ledger stopped short of its end during recovery.".into()));
            }
        });
        settle(&mut rt);
        assert!(rt.find("resume-from-checkpoint").is_none(), "a refusal has no button");
        assert!(texts(&rt).iter().any(|t| t == "Cannot be resumed from here"));
    }

    // case: H6, App.tsx:6187–6202 / codex-mission.ts:3740–3799 — Resume reads the chosen route and records a seam on another agent.
    #[test]
    fn job229_resume_press_on_another_agent_starts_its_real_driver_and_records_the_switch() {
        let (dirs, store, mut rt, cut_short, hook) = interrupted();
        drop(hook);
        let script=dirs.0.join("resume-claude.py");
        std::fs::write(&script, r#"import json,sys
message=json.loads(sys.stdin.readline())
assert 'Synthetic prompt' in message['message']['content'], message
print(json.dumps({'type':'system','subtype':'init','session_id':'33b21513-a4fb-478d-ad84-21cb7ef30571','model':'fixture-claude'}),flush=True)
print(json.dumps({'type':'assistant','message':{'id':'resume_new','content':[{'type':'text','text':'Continued by the chosen agent.'}]}}),flush=True)
print(json.dumps({'type':'result','subtype':'success','is_error':False,'result':'Continued by the chosen agent.'}),flush=True)
sys.stdin.read()
"#).unwrap();
        let _hook=native::hooks::install(store.clone(),Some((PathBuf::from("python3"),vec![script.to_string_lossy().into_owned()])));
        let id=rt.state.ledger.as_ref().unwrap().header.id.clone();
        rt.update(move |s,_| {
            pick_composer_model(s,&id,TurnPick{runtime:Some("claude".into()),model:"fixture-claude".into(),effort:Some("high".into()),account:Some(None)});
            pick_composer_mode(s,"ask".into());
        });
        settle(&mut rt);
        click(&mut rt,"resume-from-checkpoint");
        pump(&mut rt,"the chosen agent's turn",|s| {
            if let Some(reason)=s.turn_undo.resume_attempt.as_ref().and_then(|a|a.refusal.get()) {
                panic!("the chosen route was refused: {reason}");
            }
            s.flight.is_none() && s.ledger.as_ref().is_some_and(|p|!p.snapshot.running && !p.snapshot.tip.is_empty() && p.snapshot.tip!=cut_short)
        });
        let next=rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
        let metadata=first_record(&store,&next)["metadata"].clone();
        assert_eq!(metadata["runtime"],"claude");
        assert_eq!(metadata["model"],"fixture-claude");
        assert_eq!(metadata["effort"],"high");
        assert_eq!(metadata["mode"],"ask");
        assert_eq!(metadata["continuesFrom"]["missionId"],cut_short);
        assert_eq!(metadata["continuesFrom"]["reason"],"route-switch");
        assert_eq!(metadata["startedBy"]["kind"],"resume");
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|t|t.contains("Continued by the chosen agent.")),"chosen driver's answer is drawn");
        assert!(rt.find("resume-from-checkpoint").is_none());
    }

    // The same selected-route road with a stand-in that needs no Unix
    // permission socket. The Claude witness remains unchanged for Mac.
    #[test]
    fn job229_resume_press_on_muse_uses_its_real_driver_and_records_the_switch() {
        let (_dirs, store, mut rt, cut_short, hook) = interrupted();
        drop(hook);
        let _hook=native::hooks::install(store.clone(),Some((PathBuf::from("python3"),vec![
            format!("{}/scripts/fixtures/m4-muse.py",env!("CARGO_MANIFEST_DIR")),
            "echo-provider-run".into(),
        ])));
        let id=rt.state.ledger.as_ref().unwrap().header.id.clone();
        rt.update(move |s,_| {
            pick_composer_model(s,&id,TurnPick{runtime:Some("muse".into()),model:"fixture-muse".into(),effort:Some("high".into()),account:Some(None)});
            pick_composer_mode(s,"ask".into());
        });
        settle(&mut rt);
        click(&mut rt,"resume-from-checkpoint");
        pump(&mut rt,"the chosen Muse turn",|s| {
            if let Some(reason)=s.turn_undo.resume_attempt.as_ref().and_then(|a|a.refusal.get()) {
                panic!("the chosen route was refused: {reason}");
            }
            s.flight.is_none() && s.ledger.as_ref().is_some_and(|p|!p.snapshot.running && !p.snapshot.tip.is_empty() && p.snapshot.tip!=cut_short)
        });
        let next=rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
        let metadata=first_record(&store,&next)["metadata"].clone();
        assert_eq!(metadata["runtime"],"muse");
        assert_eq!(metadata["model"],"fixture-muse");
        assert_eq!(metadata["effort"],"high");
        assert_eq!(metadata["mode"],"ask");
        assert_eq!(metadata["continuesFrom"]["missionId"],cut_short);
        assert_eq!(metadata["continuesFrom"]["reason"],"route-switch");
        assert_eq!(metadata["startedBy"]["kind"],"resume");
        assert!(metadata["prompt"].as_str().is_some_and(|p|p.contains("Synthetic prompt")));
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|t|t.contains("echo: Reply with exactly PING")),"chosen driver's answer is drawn");
        assert!(rt.find("resume-from-checkpoint").is_none());
    }

    #[test]
    fn job229_resume_unknown_receipt_stays_on_its_card_and_second_press_starts_nothing() {
        let (_dirs, store, mut rt, cut_short, _hook) = interrupted();
        let path=store.write_path(&cut_short).unwrap();
        // The engine went away after claiming this resume but before its
        // answer. The source ledger is the only surviving evidence.
        locust_core::ledger_write::append_note_with_level(&path,"info","host.resume_admission","A resume of this run was asked for.").unwrap();
        let before=std::fs::read(&path).unwrap();
        click(&mut rt,"resume-from-checkpoint");
        pump(&mut rt,"the unknown answer",|s|s.flight.is_none());
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|t|t.contains(native::RESUME_UNKNOWN)));
        assert!(!rt.elements().iter().find(|e|e.key.as_deref()==Some("resume-from-checkpoint")).unwrap().focusable,"the unconfirmed Resume control is disabled");
        let (x,y)=rt.find("resume-from-checkpoint").expect("recoverable source remains drawn");
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);
        assert!(rt.state.flight.is_none() && !rt.state.sending.is_pending(), "unknown does not issue a second request");
        assert_eq!(std::fs::read(path).unwrap(),before);
    }

    #[test]
    fn resume_press_shows_the_refusal_on_the_pressed_card_only() {
        let (dirs, store, mut rt, cut_short, _hook) = interrupted();
        let path = store.write_path(&cut_short).unwrap();
        let before = std::fs::read(&path).unwrap();
        let last_prompt = dirs.0.join("last-prompt.txt");
        let prompt_before = std::fs::read(&last_prompt).ok();
        let original = std::fs::metadata(&path).unwrap().permissions();
        let mut read_only = original.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&path, read_only).unwrap();
        // No alert until the press. The ledger is still readable, but reconciling cannot append a checkpoint.
        assert!(rt.find("resume-refusal").is_none());
        click(&mut rt, "resume-from-checkpoint");
        assert!(rt.state.flight.is_some(), "the press asks the engine to resume");
        pump(&mut rt, "the refused resume", |s| s.flight.is_none());
        std::fs::set_permissions(&path, original).unwrap();
        settle(&mut rt);
        assert!(rt.find("resume-refusal").is_some());
        assert!(texts(&rt).iter().any(|t| t == "Not resumed: The mission could not be reconciled, so nothing was resumed."));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::read(last_prompt).ok(), prompt_before);
        assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.tip, cut_short);

        rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.tip = "another_mission".into());
        settle(&mut rt);
        assert!(rt.find("resume-refusal").is_none(), "the refusal belongs to the pressed mission");
    }
}
#[cfg(test)] #[path = "recovery_card_refusal_without_offer_tests.rs"] mod refusal_without_offer_tests;
#[cfg(test)] #[path = "recovery_card_busy_guard_tests.rs"] mod busy_guard_tests;
#[cfg(test)] #[path = "recovery_card_port_tests.rs"] mod port_tests;
