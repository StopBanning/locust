//! Two Electron files about a conversation that moves to another runtime, through the window: the divider drawn in the
//! thread (`view`), the parts under the message box (`composer_omissions`, pressed), what a send takes with it
//! (`crosses_runtimes`, which the send asks), and Save conversation as routine from the header
//! (`routines_panel::save_conversation`). a-runtime-switch-shows-where-it-happened.test.tsx and
//! a-brief-part-can-be-left-out.test.tsx; expected words are Electron's, written out.
use super::*;
use rune::{Env, Runtime};

fn meta(mission_id: &str, runtime: &str) -> ledger::Metadata {
    ledger::Metadata { mission_id: mission_id.into(), prompt: "Ask".into(), runtime: runtime.into(), model: "account-default".into(), ..Default::default() }
}

fn switched(from: &str, to: &str, tweak: impl FnOnce(&mut ledger::Metadata)) -> (ledger::Metadata, ledger::Metadata) {
    let mut after = meta("m2", to);
    after.continues_reason = Some("route-switch".into());
    tweak(&mut after);
    (meta("m1", from), after)
}

/// The divider drawn: its element (role and label) and every word on it.
fn divider(from: ledger::Metadata, to: ledger::Metadata) -> (rune::ElementInfo, Vec<String>) {
    let mut rt = Runtime::new((from, to), |(from, to), _| view(Some(from), to, &Palette::new(true)).unwrap(), (700.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    let seam = all.iter().find(|e| e.role == "separator").cloned().expect("the divider is a separator");
    (seam, all.into_iter().filter_map(|e| e.text).collect())
}

/// A conversation whose last turn ran on Codex, its teammate now on `next`, with `left_out` already chosen.
fn composer(next: &str, left_out: &[&str]) -> State {
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: String::new(), runtime: Some(next.into()), model: None,
            account: None, busy: false, runs_in: "ask".into(), folder: None },
        conversation: Conversation { conversation_id: Some("m1".into()), turns: vec![] },
        items: vec![], dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot { tip: "m1".into(), turn_metas: vec![meta("m1", "codex")], ..Default::default() },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    s.left_out_by_you = left_out.iter().map(|x| (*x).to_owned()).collect();
    // The reply goes to `next` because it was picked for this conversation: with no pick a follow-up stays on the
    // conversation's own route (core send_from; Electron shared/route-at-start.ts:87-99, pick before the conversation's
    // route before the teammate's), so the teammate's own runtime alone no longer means a crossing.
    s.picks.insert("tm_wren".into(), TurnPick { model: "account-default".into(), effort: None, runtime: Some(next.into()), account: None });
    s
}

fn drawn(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(
        s,
        |s, _| {
            let teammate = s.ledger.as_ref().unwrap().header.clone();
            col().w(900.0).child(composer_omissions(s, &teammate, &Palette::new(true)).unwrap_or_else(|| col().key("no-omissions")))
        },
        (900.0, 300.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn controls(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.role == "button").filter_map(|e| e.label).collect()
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

// ---- a-runtime-switch-shows-where-it-happened.test.tsx

// case: names every runtime by its name
#[test]
fn names_every_runtime_by_its_name() {
    let (from, to) = switched("codex", "opencode", |_| {});
    let (seam, words) = divider(from, to);
    assert_eq!(seam.label.as_deref(), Some("Handed off from Codex to OpenCode"));
    assert!(!words.iter().any(|w| w.contains("opencode")), "{words:?}");
    let (from, to) = switched("cursor", "claude", |_| {});
    assert_eq!(divider(from, to).0.label.as_deref(), Some("Handed off from Cursor Agent to Claude Code"));
}

fn handed_turn(id: &str) -> Option<(ledger::Metadata, String)> {
    let mut first = meta("r1", "codex");
    first.prompt = "Remember the word marigold.".into();
    let mut second = meta("r2", "opencode");
    second.prompt = "You are continuing a conversation another agent (Codex) started.\n\nWhat was done: ...\n\nThe person now asks:\n\nWhat was the word?".into();
    second.parent = Some("r1".into());
    second.continues_reason = Some("route-switch".into());
    second.checkpoint_epoch = Some(2);
    match id {
        "r1" => Some((first, "completed".into())),
        "r2" => Some((second, "completed".into())),
        _ => None,
    }
}

// case: takes the words typed on each side of the switch, never the host’s briefing
#[test]
fn takes_the_words_typed_on_each_side_of_the_switch_never_the_hosts_briefing() {
    let mut s = composer("opencode", &[]);
    s.routines.read_saved = |tip| locust_core::routine_draft::saved_from(tip, handed_turn);
    let before = crate::page_shown(&s);
    crate::routines_panel::save_conversation(&mut s, "r2");
    // App.tsx:6852–6885 and :11688–11742 open the editor without leaving this conversation.
    assert_eq!(crate::page_shown(&s), before);
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    for _ in 0..6 { rt.frame(0.05); }
    assert!(rt.find("dialog-scrim-routines").is_some(), "Save conversation as routine opened the app's dialog");
    assert!(rt.find("routine-editor").is_some());
    let s = rt.state;
    let steps: Vec<String> = s.routines.steps.iter().map(|f| f.text.clone()).collect();
    assert_eq!(steps, ["Remember the word marigold.", "What was the word?"]);
}

// ---- a-brief-part-can-be-left-out.test.tsx

// case: marks the earlier messages, the finished steps and the last reply as droppable, and nothing else
#[test]
fn marks_the_earlier_messages_the_finished_steps_and_the_last_reply_as_droppable_and_nothing_else() {
    let rt = drawn(composer("claude", &[]));
    assert_eq!(controls(&rt), ["Leave out the earlier messages", "Leave out the steps it finished", "Leave out its last reply"]);
    // Composer.tsx:2005: each omitted part explains what the press does.
    for (id, words) in [("earlier", "the earlier messages"), ("settled", "the steps it finished"), ("summary", "its last reply")] {
        let entry = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(format!("handoff-omit-{id}").as_str())).unwrap();
        assert_eq!(entry.help, Some(format!("Leave out {words}: it is not sent with this message")));
    }
    assert!(!controls(&rt).iter().any(|c| c.contains("task") || c.contains("never reported back")), "{:?}", controls(&rt));
}

// case: says what the person left out, in their words
#[test]
fn says_what_the_person_left_out_in_their_words() {
    // Electron's composer says it as the parts and their × (Composer.tsx): "It carries the task and the earlier
    // messages." and then "You are leaving out its last reply."
    let mut rt = drawn(composer("claude", &[]));
    press(&mut rt, "handoff-omit-settled");
    press(&mut rt, "handoff-omit-summary");
    let said = texts(&rt);
    assert!(said.iter().any(|t| t == "It carries the task and the earlier messages."), "{said:?}");
    assert!(said.iter().any(|t| t == "You are leaving out the steps it finished and its last reply."), "{said:?}");
}

// case: reads the same from an older host that sends no choice
#[test]
fn reads_the_same_from_an_older_host_that_sends_no_choice() {
    // The engine's own composition, cached for what is on screen (refresh_preview), with no choice in it: the line under
    // the box is the task alone, and nothing says the person left anything out.
    let mut s = composer("claude", &[]);
    let key = preview_key(&s).expect("a reply on another runtime has a preview");
    let preview = locust_core::carry_on::HandoffPreview::Switch { kept: vec!["task".into()], omitted: vec![], unsettled_count: 0, task_by_file: false, task_clipped: false };
    s.handoff_preview = Some((key, locust_core::carry_on::handoff_preview_line(Some(&preview))));
    let said = texts(&drawn(s));
    assert!(said.iter().any(|t| t == "It carries the task."), "{said:?}");
    assert!(!said.iter().any(|t| t.contains("leaving out") || t.contains("left out")), "{said:?}");
}

// case: joins the parts as a sentence does
#[test]
fn joins_the_parts_as_a_sentence_does() {
    let line = |left: &[&str]| texts(&drawn(composer("claude", left))).into_iter().find(|t| t.starts_with("It carries")).unwrap();
    assert_eq!(line(&[]), "It carries the task, the earlier messages, the steps it finished and its last reply.");
    assert_eq!(line(&["earlier"]), "It carries the task, the steps it finished and its last reply.");
    assert_eq!(line(&["earlier", "settled"]), "It carries the task and its last reply.");
    assert_eq!(line(&["earlier", "settled", "summary"]), "It carries the task.");
}

// case: puts a control on each part that may go, and a way to put them back
#[test]
fn puts_a_control_on_each_part_that_may_go_and_a_way_to_put_them_back() {
    let mut rt = drawn(composer("claude", &[]));
    assert!(!controls(&rt).iter().any(|c| c == "Put back"), "nothing to put back yet");
    press(&mut rt, "handoff-omit-earlier");
    assert_eq!(rt.state.left_out_by_you, ["earlier"]);
    assert!(controls(&rt).iter().any(|c| c == "Put back"), "{:?}", controls(&rt));
    assert!(!controls(&rt).iter().any(|c| c == "Leave out the earlier messages"), "{:?}", controls(&rt));
    press(&mut rt, "handoff-put-back");
    assert!(rt.state.left_out_by_you.is_empty());
    assert_eq!(controls(&rt), ["Leave out the earlier messages", "Leave out the steps it finished", "Leave out its last reply"]);
}

// case: sends the choice with the message only when it crosses runtimes
#[test]
fn sends_the_choice_with_the_message_only_when_it_crosses_runtimes() {
    // The send takes the choice only when this answers yes (main.rs, beside take_turn_pick).
    let across = composer("claude", &["summary"]);
    assert!(crosses_runtimes(&across));
    // The same runtime again: the box offers no parts, and the choice made earlier is not sent.
    let same = composer("codex", &["summary"]);
    assert!(!crosses_runtimes(&same));
    assert!(drawn(same).find("no-omissions").is_some(), "no parts under the box on the same runtime");
    // A pick of another runtime for this reply crosses even when the teammate's own runtime is the same.
    let mut picked = composer("codex", &["summary"]);
    picked.picks.insert("tm_wren".into(), TurnPick { model: "account-default".into(), effort: None, runtime: Some("claude".into()), account: None });
    assert!(crosses_runtimes(&picked));
}

// case: says what the person left out, plainly, beside what did not fit
#[test]
fn says_what_the_person_left_out_plainly_beside_what_did_not_fit() {
    let (from, to) = switched("codex", "claude", |m| {
        m.omitted_briefing = vec!["earlier".into()];
        m.left_out_by_you = vec!["summary".into(), "settled".into()];
    });
    let words = divider(from, to).1;
    assert!(words.iter().any(|w| w == "Left out of the summary to fit: the earlier messages."), "{words:?}");
    assert!(words.iter().any(|w| w == "You left out its last reply and the steps it finished."), "{words:?}");
}

// case: says nothing more when nothing was left out
#[test]
fn says_nothing_more_when_nothing_was_left_out() {
    let (from, to) = switched("codex", "claude", |_| {});
    let words = divider(from, to).1;
    assert!(!words.iter().any(|w| w.contains("You left out")), "{words:?}");
}

// Composer.tsx:657–678 — first request after 350ms, edit replaces the timer,
// and dropping/putting back a part requests a new composition immediately.
#[test]
fn job209_handoff_preview_waits_for_typing_but_not_for_a_clicked_part() {
    let _isolate = native::hooks::no_saved_rules();
    let (called, calls) = std::sync::mpsc::channel::<(String, Vec<String>)>();
    let mut s = composer("claude", &[]);
    s.teammates.push(s.ledger.as_ref().unwrap().header.clone());
    s.handoff_preview_reader = Some(std::sync::Arc::new(move |_, _, reply, left_out| {
        called.send((reply.to_owned(), left_out.to_vec())).unwrap();
        Some(format!("Preview of {reply}: {left_out:?}"))
    }));
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    let (woke, answers) = std::sync::mpsc::channel();
    rt.state.handoff_preview_clock.set_waker(std::sync::Arc::new(move || { let _ = woke.send(()); }));
    rt.poll = Some(refresh_preview);
    rt.frame(0.0);
    assert!(calls.try_recv().is_err(), "initial preview waits as the Electron effect does");
    rt.frame(0.1);
    press(&mut rt, "composer");
    rt.paste("first");
    rt.frame(0.0);
    rt.frame(0.0); // the next data frame observes the input (the poll runs before it)
    rt.frame(0.349);
    assert!(calls.try_recv().is_err(), "typing supersedes the previous 350ms deadline");
    rt.frame(0.002);
    assert_eq!(calls.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), ("first".into(), vec![]));
    answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(texts(&rt).contains(&"Preview of first: []".to_owned()));
    // A one-character edit inside the old 2,000-byte bucket must restart the clock.
    rt.paste("x");
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(texts(&rt).contains(&"Preview of first: []".to_owned()), "the last painted preview stays while we type");
    rt.frame(0.349);
    assert!(calls.try_recv().is_err());
    rt.frame(0.002);
    assert_eq!(calls.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), ("firstx".into(), vec![]));
    answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(texts(&rt).contains(&"Preview of firstx: []".to_owned()));
    press(&mut rt, "handoff-omit-earlier");
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), ("firstx".into(), vec!["earlier".into()]));
    answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(texts(&rt).contains(&"Preview of firstx: [\"earlier\"]".to_owned()));
    // This is a newly mounted row in a growing composer. Land its geometry
    // without advancing the clock, then give its real button the keyboard.
    rt.settle_all();
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus_key("handoff-put-back"));
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("handoff-put-back") && e.focused));
    // Rune's macOS button contract: Space presses a focused button;
    // Return is reserved for the default button (runtime/input/focus.rs).
    rt.key(rune::Key::Text(" ".into()).into());
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.state.left_out_by_you.is_empty(), "the real Put back action ran");
    assert_eq!(calls.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), ("firstx".into(), vec![]));
    answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(texts(&rt).contains(&"Preview of firstx: []".to_owned()));
}

// Composer.tsx:664–677 — a timer belongs to the current continuation. Leaving
// the page cancels the timer and an already running read cannot show old words.
#[test]
fn job209_handoff_drops_a_held_answer_and_cancels_the_timer_on_leave() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let _isolate = native::hooks::no_saved_rules();
    let mut s = composer("claude", &[]);
    s.teammates.push(s.ledger.as_ref().unwrap().header.clone());
    s.draft.replace_text("old");
    let (called, calls) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    s.handoff_preview_reader = Some(Arc::new(move |_, _, reply, _| {
        called.send(reply.to_owned()).unwrap();
        if reply == "old" {
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }
        Some(format!("Preview for {reply}"))
    }));
    let (woke, answers) = mpsc::channel();
    s.handoff_preview_clock.set_waker(Arc::new(move || { let _ = woke.send(()); }));
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    rt.poll = Some(refresh_preview);
    rt.frame(0.0);
    rt.frame(0.351);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "old");
    // This read is held while the actual field is edited and remains usable.
    press(&mut rt, "composer");
    rt.paste("new");
    rt.frame(0.0);
    rt.frame(0.0);
    let latest = rt.state.draft.text.clone();
    assert!(latest.contains("new") && latest != "old");
    release.send(()).unwrap();
    rt.frame(0.349);
    assert!(calls.try_recv().is_err(), "the replacement has its own clock");
    assert!(!texts(&rt).contains(&"Preview for old".to_owned()));
    rt.frame(0.002);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), latest);
    answers.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(texts(&rt).contains(&format!("Preview for {latest}")));
    assert!(!texts(&rt).contains(&"Preview for old".to_owned()));

    rt.paste("later");
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(texts(&rt).contains(&format!("Preview for {latest}")), "same continuation retains the last answer");
    // Switching to another conversation before the timer answers must not show
    // the retained preview from the previous conversation.
    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m2".into());
    });
    rt.frame(0.0);
    assert!(!texts(&rt).contains(&format!("Preview for {latest}")), "a new continuation has no prior answer");
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    rt.frame(0.0);
    rt.frame(0.351);
    assert!(calls.try_recv().is_err(), "leaving did not dispatch the queued read");
    assert!(rt.find("handoff-omissions").is_none());
}

// Composer.tsx:664–677 — a quiet window needs one deadline (not a stream of
// polls) to request the preview. Use just the real preview strip for this
// clock test so no neighbouring face/field animation supplies another wake.
#[test]
fn job209_handoff_preview_has_one_deadline_and_no_idle_wakes() {
    let mut s = composer("claude", &[]);
    let (called, calls) = std::sync::mpsc::channel();
    s.handoff_preview_reader = Some(std::sync::Arc::new(move |_, _, _, _| {
        called.send(()).unwrap();
        Some("Preview answer".into())
    }));
    let (woke, answers) = std::sync::mpsc::channel();
    s.handoff_preview_clock.set_waker(std::sync::Arc::new(move || { let _ = woke.send(()); }));
    let mut rt = Runtime::new(
        s,
        |s, _| composer_omissions(s, &s.ledger.as_ref().unwrap().header, &Palette::new(true)).unwrap(),
        (900.0, 300.0),
        Env::new(true, 1.0),
    );
    rt.poll = Some(refresh_preview);
    rt.frame(0.0);
    let deadline = rt.wake_deadline().expect("the idle frame asks for the debounce wake");
    assert!((deadline - 0.35).abs() < 0.001, "deadline {deadline}");
    rt.frame(0.15);
    assert_eq!(rt.wake_deadline(), Some(deadline), "no extra wake while waiting");
    rt.frame(0.201);
    calls.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(texts(&rt).contains(&"Preview answer".to_owned()));
    assert!(rt.wake_deadline().is_none(), "one answer leaves the idle screen asleep");
}

// Job236 rank50 measurement only. Composer.tsx:1981–2028 uses one
// inline sentence with its own removable phrase controls. Record what the
// real Native controls draw instead, without pinning that difference as
// desired parity. The press must continue to remove and restore the part.
#[test]
fn job236_d_measure_handoff_strip_rows_and_actual_type() {
    let mut rt = Box::new(drawn(composer("claude", &[])));
    let geometry = |rt: &Runtime<State>| {
        let all = rt.elements();
        for e in all.iter().filter(|e| !e.exiting && (
            e.key.as_deref() == Some("handoff-omissions")
            || e.key.as_deref().is_some_and(|k| k.starts_with("handoff-omit-") || k == "handoff-put-back")
            || e.text.as_deref().is_some_and(|t| t.starts_with("It carries") || t.starts_with("You are leaving out"))))
        {
            eprintln!("HANDOFF GEOMETRY key={:?} text={:?} rect={:?} type={:?} fill={:?} edge={:?} radius={} border={}",
                e.key, e.text, e.rect, e.text_style, e.fill, e.border, e.radius, e.border_width);
        }
    };
    geometry(&rt);
    press(&mut rt, "handoff-omit-earlier");
    rt.settle_all();
    rt.frame(0.0);
    geometry(&rt);
    assert!(texts(&rt).iter().any(|t| t == "You are leaving out the earlier messages."));
    press(&mut rt, "handoff-put-back");
    rt.settle_all();
    rt.frame(0.0);
    assert!(controls(&rt).iter().any(|t| t == "Leave out the earlier messages"));
}
