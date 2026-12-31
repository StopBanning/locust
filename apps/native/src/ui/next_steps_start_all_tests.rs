//! NextSteps.tsx:30–40, App.tsx:10647–10657 and shell.css:4029–4037 at Electron 3f8b2e0b2.
use super::*;
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

fn window(dark: bool, smoothing: FontSmoothing, size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::thread_next_scene(&mut s);
    s.appearance = Some(dark);
    s.browser.initialized = true;
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(s, crate::view, size, Env::new(dark, 1.0), fonts);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

fn drawn(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("{words} is not drawn"))
}

fn press(rt: &mut Runtime<State>, rect: [f32; 4]) {
    let [x, y, w, h] = rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}

fn variants(mut test: impl FnMut(bool, Runtime<State>)) {
    for dark in [true, false] {
        for smooth in [FontSmoothing::Off, FontSmoothing::On] {
            for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
                test(dark, window(dark, smooth, size));
            }
        }
    }
}

// case: say how many, each title and brief, a cross, Do it here, Start, and Start all
#[test]
fn start_all_is_a_named_link_at_the_right_of_multiple_suggestions() {
    variants(|dark, mut rt| {
        let start_all = drawn(&rt, "Start all");
        let count = drawn(&rt, "2 suggested tasks");
        let card = rt.elements().into_iter().find(|e| !e.exiting
            && e.key.as_deref().is_some_and(|key| key.starts_with("next-steps-synthetic-ledger-"))).unwrap();
        assert_eq!(start_all.label.as_deref(), Some("Start all"));
        assert_eq!(start_all.role, "button");
        assert!(start_all.focusable, "keyboard-reachable button");
        assert_eq!(start_all.text_color, Some(crate::look::tokens(dark).color("lime")));
        assert!((start_all.rect[1] - count.rect[1]).abs() <= 0.5, "the count and link share a baseline");
        assert!((card.rect[0] + card.rect[2] - start_all.rect[0] - start_all.rect[2] - 15.0).abs() <= 0.5,
            "shell.css:6956,6967: 1px card border + 14px header inset");
        let away = rt.elements().into_iter().find(|e| !e.exiting
            && e.label.as_deref() == Some("Put away: Clean the Linux cache too")).unwrap();
        press(&mut rt, away.rect);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("1 suggested task")));
        assert!(!rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Start all")));
    });
}

#[test]
fn start_all_sends_each_remaining_brief_as_a_new_conversation_for_its_owner() {
    variants(|_, mut rt| {
        rt.state.demo = false;
        rt.state.engine = Some(Kind::Native);
        rt.state.draft.replace_text("A separate draft");
        rt.state.teammates[0].runs_in = "accept-edits".into();
        rt.state.teammates[0].account = Some("saved-account".into());
        rt.state.composer_mode = Some("ask".into());
        let source_only_pick = TurnPick {
            model: "only-in-this-conversation".into(),
            effort: Some("high".into()),
            runtime: None,
            account: Some(None),
        };
        rt.state.picks.insert("codec".into(), source_only_pick.clone());
        let start_all = drawn(&rt, "Start all");
        let (send, receive) = std::sync::mpsc::channel();
        START_ONE.with(|slot| *slot.borrow_mut() = Some(Box::new(move |job, origin| {
            send.send((job, origin)).unwrap();
            // An engine refusal must not eat any other task or the person's draft.
            Err("Not accepted by the engine".into())
        })));
        press(&mut rt, start_all.rect);
        assert!(START_ONE.with(|slot| slot.borrow_mut().take().is_none()), "the press reached the real dispatch entry");
        let [first, second] = [(); 2].map(|()| receive.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
        assert!(matches!(receive.recv_timeout(std::time::Duration::from_secs(5)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)), "exactly two jobs");
        for (job, origin) in [&first, &second] {
            assert_eq!(job.teammate.id, "codec");
            assert_eq!(job.conversation, None);
            assert_eq!(job.teammate.runs_in, "accept-edits");
            assert_eq!(job.teammate.account.as_deref(), Some("saved-account"));
            assert_eq!(job.model, None);
            assert_eq!(job.effort, None);
            assert_eq!(origin.runtime, None);
            assert_eq!(origin.account, None);
            assert_eq!(origin.reference_ids, None);
        }
        assert_eq!(first.0.prompt, "Clean the Linux cache too: Do the same for the AppImage cache, keeping the one waiting to install.");
        assert!(second.0.prompt.starts_with("Tell people in What's new: Add a line"));
        assert_eq!(rt.state.draft.text, "A separate draft");
        assert_eq!(rt.state.picks.get("codec"), Some(&source_only_pick));
        assert!(rt.state.next_steps_gone.is_empty());
    });
}

#[test]
fn start_all_from_an_old_card_does_not_start_tasks_after_a_reply_changes() {
    variants(|_, mut rt| {
        rt.state.demo = false;
        rt.state.engine = Some(Kind::Native);
        let start_all = drawn(&rt, "Start all");
        START_ONE.with(|slot| *slot.borrow_mut() = Some(Box::new(|_, _| panic!("a stale card never starts a turn"))));
        rt.update(|s, _| {
            let pane = s.ledger.as_mut().unwrap();
            let ledger::Item::Assistant { text, .. } = &mut pane.items[1] else { panic!("fixture reply") };
            *text = text.replace("Clean the Linux cache too", "A different task");
        });
        press(&mut rt, start_all.rect);
        assert!(START_ONE.with(|slot| slot.borrow_mut().take().is_some()), "the old control did not dispatch");
        assert!(!rt.state.next_steps_job.is_pending());
        assert!(rt.state.next_steps_gone.is_empty());
    });
}

// App.tsx:10649–10653 has no owner to start as. Start all leaves the last offered brief in the new box.
#[test]
fn an_unowned_turn_fills_the_new_box_and_starts_no_task() {
    variants(|_, mut rt| {
        let start_all = drawn(&rt, "Start all");
        rt.update(|s, _| {
            s.demo = false;
            s.engine = Some(Kind::Native);
            s.ledger.as_mut().unwrap().header.id = LEDGER_TARGET.into();
        });
        START_ONE.with(|slot| *slot.borrow_mut() = Some(Box::new(|_, _| panic!("no owner to send as"))));
        press(&mut rt, start_all.rect);
        assert!(START_ONE.with(|slot| slot.borrow_mut().take().is_some()));
        assert!(rt.state.ledger.is_none(), "the source conversation is not continued");
        assert!(rt.state.draft.text.starts_with("Tell people in What's new: Add a line"));
        assert!(!rt.state.next_steps_starting);
        assert_eq!(rt.state.next_steps_gone.len(), 1, "only the one in the box leaves its card");
        assert!(rt.state.flight.is_none());
    });
}

// This port starts on the native engine. It adds no dependency on the old Electron door,
// even when the engine choice changes under a button drawn in the last frame.
#[test]
fn start_all_is_not_offered_or_dispatched_on_the_legacy_door() {
    variants(|_, mut rt| {
        let start_all = drawn(&rt, "Start all");
        rt.update(|s, _| {
            s.demo = false;
            s.engine = Some(Kind::Door);
        });
        START_ONE.with(|slot| *slot.borrow_mut() = Some(Box::new(|_, _| panic!("batch never uses the door"))));
        press(&mut rt, start_all.rect);
        assert!(START_ONE.with(|slot| slot.borrow_mut().take().is_some()),
            "the press did not reach a start boundary on the legacy door");
        assert!(rt.elements().iter().all(|e| e.exiting || e.text.as_deref() != Some("Start all")));
        assert!(rt.state.next_steps_gone.is_empty(), "no suggestion was used");
    });
}

/// Press Start all with every start refused, then run the window's own poll (main.rs `poll`, which calls
/// next_steps::poll) until the batch has answered.
fn press_refused_and_poll(rt: &mut Runtime<State>, before_poll: impl FnOnce(&mut State)) {
    rt.state.demo = false;
    rt.state.engine = Some(Kind::Native);
    let start_all = drawn(rt, "Start all");
    START_ONE.with(|slot| *slot.borrow_mut() = Some(Box::new(|_, _| Err("Not accepted by the engine".into()))));
    press(rt, start_all.rect);
    assert!(START_ONE.with(|slot| slot.borrow_mut().take().is_none()), "the press dispatched the batch");
    rt.update(|s, _| before_poll(s));
    for _ in 0..500 {
        rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
        if !rt.state.next_steps_starting {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the window's poll never took the batch's answer");
}

// App.tsx:10647–10657 surfaces a refused start where the person is. The live window must take the batch's answer
// through its own poll (main.rs), and say the refusal under the box.
#[test]
fn the_window_takes_a_refused_batch_and_says_why_under_the_box() {
    let mut rt = window(true, FontSmoothing::On, (1215.0, 800.0));
    press_refused_and_poll(&mut rt, |_| {});
    assert!(!rt.state.next_steps_starting, "the batch is over");
    assert_eq!(rt.state.composer_note.as_deref(), Some("Not accepted by the engine"));
    assert!(rt.state.next_steps_gone.is_empty(), "a refused brief stays on its card");
}

// The answer belongs to the conversation that asked: once the person has moved to another teammate, it says
// nothing there and opens nothing.
#[test]
fn a_batch_answer_says_nothing_once_another_teammate_is_open() {
    let mut rt = window(false, FontSmoothing::Off, (1900.0, 1000.0));
    let other = rt.state.teammates.iter().find(|t| t.id != "codec").expect("the scene has more than one teammate").clone();
    press_refused_and_poll(&mut rt, move |s| {
        s.ledger.as_mut().unwrap().header = other;
    });
    assert_eq!(rt.state.composer_note, None, "the refusal is not said in another teammate's conversation");
    assert_ne!(rt.state.ledger.as_ref().unwrap().header.id, "codec");
}

// A folder that still needs its first-send answer (folder_confirmation.rs) is never started around in a batch:
// the individual Start asks the question.
#[test]
fn start_all_starts_nothing_while_the_folder_needs_its_first_answer() {
    variants(|_, mut rt| {
        rt.state.demo = false;
        rt.state.engine = Some(Kind::Native);
        rt.state.home.folder_path = Some(format!("{}/.claude", std::env::var("HOME").unwrap()));
        rt.state.teammates.iter_mut().for_each(|t| t.folder = None);
        if let Some(pane) = rt.state.ledger.as_mut() {
            pane.header.folder = None;
        }
        assert!(crate::folder_confirmation::needs_fresh_answer(&rt.state, None), "the fixture folder needs an answer");
        let start_all = drawn(&rt, "Start all");
        START_ONE.with(|slot| *slot.borrow_mut() = Some(Box::new(|_, _| panic!("no batch around the folder question"))));
        press(&mut rt, start_all.rect);
        assert!(START_ONE.with(|slot| slot.borrow_mut().take().is_some()), "nothing was started");
        assert!(!rt.state.next_steps_starting);
        assert!(rt.state.next_steps_gone.is_empty());
        assert_eq!(rt.state.composer_note.as_deref(), Some("Send one message in this folder first, then start them all."));
    });
}

// App.tsx:10646–10655: no owner -> fill a fresh draft, do not start it.
#[test]
fn job253_individual_start_on_an_unowned_reply_only_fills_a_draft() {
    let mut rt = window(true, FontSmoothing::Off, (1215.0, 800.0));
    rt.update(|s, _| {
        s.demo = false;
        s.engine = Some(Kind::Native);
        s.ledger.as_mut().unwrap().header.id = LEDGER_TARGET.into();
        s.test_send = Some(std::sync::Arc::new(|_, _| Err("unexpected stand-in send".into())));
    });
    settle(&mut rt);
    assert!(may_start(&rt.state));
    let start = rt.elements().into_iter().find(|e| !e.exiting &&
        e.key.as_deref().is_some_and(|key| key.starts_with("next-step-start-") && key.ends_with("-0")))
        .expect("the first suggested task's individual Start");
    press(&mut rt, start.rect);
    assert!(rt.state.ledger.is_none(), "the unowned source was left");
    assert!(rt.state.flight.is_none(), "no send to the previously selected teammate");
    assert!(rt.state.draft.text.starts_with("Clean the Linux cache too:"),
        "the brief belongs to the person's new draft");
}

// The conversations a batch started are read into the list as soon as the batch answers, even when the person has
// moved to another teammate meanwhile.
#[test]
fn the_conversations_a_batch_started_are_read_into_the_list_when_it_answers() {
    let mut rt = window(true, FontSmoothing::On, (1215.0, 800.0));
    rt.state.demo = false;
    rt.state.engine = Some(Kind::Native);
    let start_all = drawn(&rt, "Start all");
    let mut n = 0;
    START_ONE.with(|slot| *slot.borrow_mut() = Some(Box::new(move |_, _| {
        n += 1;
        Ok(engine::Started { conversation_id: format!("m_batch_{n}"), mode: "ask".into(), turn: None })
    })));
    press(&mut rt, start_all.rect);
    assert!(START_ONE.with(|slot| slot.borrow_mut().take().is_none()), "the press dispatched the batch");
    let other = rt.state.teammates.iter().find(|t| t.id != "codec").expect("a second teammate").clone();
    let from = std::time::Instant::now();
    while rt.state.next_steps_job.is_pending() {
        assert!(from.elapsed() < std::time::Duration::from_secs(10), "the batch never answered");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rt.update(|s, tx| {
        s.ledger.as_mut().unwrap().header = other;
        s.recents.cancel();
        assert!(super::poll(s, tx), "the batch's answer is taken");
    });
    assert!(rt.state.recents.is_pending() || rt.state.recents.take_answer().is_some(),
        "the list is read again, so the started conversations are listed");
}
