//! A real task's live line and Codex's own view of the same task (0.180.0), every word scrambled.
use super::*;

const STREAM: &str = include_str!("fixtures/codex-cloud-stream.jsonl");
const VIEW: &str = include_str!("fixtures/codex-cloud-view.txt");
const THREAD: &str = "6b000000-0000-83e9-b000-000000000001";

fn said_live() -> Vec<String> {
    STREAM.lines().filter_map(|line| match cloud_exec_event(line) {
        Some(CloudExecEvent::Said(words)) => Some(words),
        _ => None,
    }).collect()
}

/// The words the person sent, as the view draws them.
fn prompt() -> String {
    view::asked(VIEW).into_iter().next().expect("the view shows what was asked")
}

fn events(runtime: &mut CodexCloud) -> Vec<Event> {
    let end = Instant::now() + crate::load_waits::UNDER_LOAD;
    let mut out = Vec::new();
    loop {
        if let Some(event) = runtime.next_event().unwrap() {
            let done = matches!(event.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled");
            out.push(event);
            if done { return out; }
        }
        assert!(Instant::now() < end, "no ending: {:?}", out.iter().map(|e| &e.kind).collect::<Vec<_>>());
    }
}

fn texts(events: &[Event]) -> Vec<&str> {
    events.iter().filter(|e| e.kind == "message.delta").map(|e| e.payload["text"].as_str().unwrap()).collect()
}

fn back(drawn: Option<String>, said: Vec<String>) -> CodexCloud {
    CodexCloud::rejoin("codex".into(), Vec::new(), Arc::new(move |_| drawn.clone()), THREAD.into(), prompt(), said, true)
}

#[test]
fn the_view_says_what_the_live_line_said_and_that_the_task_is_done() {
    let live = said_live();
    assert_eq!(live.len(), 4);
    let seen = view::read(VIEW, &prompt()).expect("a conversation");
    assert_eq!(seen.messages.len(), 4, "{:?}", seen.messages.iter().map(|m| m.chars().take(40).collect::<String>()).collect::<Vec<_>>());
    assert_eq!(seen.standing, Standing::Done);
    assert_eq!(view::missing(&live, &seen.messages), Some(Vec::new()), "nothing is said twice");
    assert_eq!(view::missing(&live[..1], &seen.messages), Some(seen.messages[1..].to_vec()));
    assert_eq!(view::missing(&[], &seen.messages), Some(seen.messages.clone()));
    // Its last line is in the last message, and the box below it is not.
    let last = seen.messages.last().unwrap();
    assert!(last.lines().count() > 20 && !last.contains("Worked for") && !last.contains("Ask Codex"), "{last}");
    assert_eq!(view::missing(&["Words from somewhere else".into()], &seen.messages), None);
}

#[test]
fn a_view_with_no_conversation_says_nothing() {
    assert_eq!(view::read("", "Hello"), None);
    assert_eq!(view::read("\r\nDo you trust the contents of this directory?\r\n› 1. Yes, continue\r\n", "Hello there"), None);
    assert_eq!(view::read(VIEW, "Something nobody asked"), None);
}

#[test]
fn a_task_at_work_and_one_that_failed_are_told_apart() {
    let at = |rest: &str| view::read(&format!("\r\n› Look at it\r\n\r\n• First words\r\n\r\n{rest}"), "Look at it").unwrap();
    assert_eq!(at("\u{1b}]7501;state=working:app=codex\u{1b}\\").standing, Standing::Working);
    assert_eq!(at("\u{1b}]7501;state=idle:app=codex\u{1b}\\").standing, Standing::Quiet);
    assert_eq!(at("■ You've hit your usage limit. Upgrade\r\nor try again at 8:36 AM.\r\n").standing,
        Standing::Failed("You've hit your usage limit. Upgrade or try again at 8:36 AM.".into()));
    assert_eq!(at("› And then?\r\n\r\n• Later words\r\n"), Seen { messages: vec!["First words".into()], standing: Standing::Done });
    let steps = at("• Ran cargo test\r\n  └ ok\r\n\r\n• Second words\r\n");
    assert_eq!(steps.messages, ["First words", "Second words"], "a step is not something it said");
}

#[test]
fn back_at_a_task_what_was_missed_is_added_once_and_it_ends() {
    let live = said_live();
    let mut runtime = back(Some(VIEW.into()), live[..2].to_vec());
    let got = events(&mut runtime);
    assert_eq!(texts(&got).len(), 2);
    let ids: Vec<_> = got.iter().filter(|e| e.kind == "message.delta").map(|e| e.payload["itemId"].as_str().unwrap()).collect();
    assert_eq!(ids, ["cloud_2", "cloud_3"], "never an id the conversation has");
    assert_eq!(got.last().unwrap().kind, "run.completed");
    assert!(!got.iter().any(|e| e.payload["message"] == LINE_DROPPED), "said before Locust closed");
    let mut again = back(Some(VIEW.into()), live);
    assert_eq!(events(&mut again).iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["run.completed"]);
}

#[test]
fn stopping_says_the_task_may_go_on() {
    let mut runtime = back(None, Vec::new());
    runtime.stop().unwrap();
    let got = events(&mut runtime);
    assert_eq!(got[0].payload["message"], STOPPED_FOLLOWING);
    assert_eq!(got[1].kind, "run.cancelled");
}

/// The view says idle for a moment before it has drawn a conversation that is still going, so once proves nothing.
#[test]
fn a_task_that_looks_idle_once_is_not_called_over() {
    let quiet = || Some(Seen { messages: Vec::new(), standing: Standing::Quiet });
    let mut runtime = back(None, Vec::new());
    runtime.looked(quiet());
    assert!(!runtime.ended, "one look");
    runtime.looked(Some(Seen { messages: Vec::new(), standing: Standing::Working }));
    runtime.looked(quiet());
    assert!(!runtime.ended, "it worked in between");
    runtime.looked(quiet());
    assert!(runtime.ended);
    let got = events(&mut runtime);
    assert_eq!(got.last().unwrap().kind, "run.failed");
    assert_eq!(got.last().unwrap().payload["message"], ENDED_WITHOUT_WORD);
}

/// The same words sent twice: what is read is the answer to the newest.
#[test]
fn words_sent_before_get_the_newest_answer() {
    let drawn = "\r\n› Look at it\r\n\r\n• Old words\r\n\r\n  Worked for 1m 2s\r\n\r\n› Look at it\r\n\r\n• New words\r\n";
    assert_eq!(view::read(drawn, "Look at it"), Some(Seen { messages: vec!["New words".into()], standing: Standing::Working }));
}

/// What Codex had already told when Stop was pressed is kept.
#[cfg(unix)]
#[test]
fn stopping_keeps_what_had_arrived() {
    let mut runtime = back(None, Vec::new());
    runtime.next_look = None;
    let mut line = Process::spawn(Command::new("/bin/sh").args(["-c", "exec sleep 60"])).unwrap();
    let (tx, lines) = mpsc::channel();
    line.lines = lines;
    let said = json!({"type": "item.completed", "item": {"id": "item_0", "type": "agent_message", "text": "Just arrived"}});
    tx.send(said.to_string()).unwrap();
    runtime.line = Some(line);
    runtime.stop().unwrap();
    let got = events(&mut runtime);
    assert_eq!(texts(&got), ["Just arrived"]);
    // The interruption ended the command before it could stop anything: the task may go on, and that is said.
    assert_eq!(got[got.len() - 2].payload["message"], STOPPED_FOLLOWING);
    assert_eq!(got.last().unwrap().kind, "run.cancelled");
}

/// Codex, interrupted once, stops its task in the cloud and ends by itself. Then there is nothing to warn of.
#[cfg(unix)]
#[test]
fn stopping_stops_the_task_in_the_cloud_when_codex_does() {
    let stopped = |script: &str| {
        let mut runtime = back(None, Vec::new());
        runtime.next_look = None;
        let line = Process::spawn(Command::new("/bin/sh").args(["-c", script])).unwrap();
        // The program has set itself up to be interrupted once it says so.
        assert!(line.lines.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap().contains("ready"));
        runtime.line = Some(line);
        runtime.stop().unwrap();
        let until = runtime.stopping.expect("it waits for Codex");
        runtime.stop().unwrap();
        assert_eq!(runtime.stopping, Some(until), "pressed again: Codex is not interrupted twice, and the wait is no longer");
        let got = events(&mut runtime);
        assert_eq!(got.last().unwrap().kind, "run.cancelled", "{script}");
        got.iter().filter_map(|e| e.payload["text"].as_str().or(e.payload["message"].as_str()).map(str::to_owned)).collect::<Vec<_>>()
    };
    let last = r#"{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Last words"}}"#;
    let failed = r#"{"type":"turn.failed","error":{"message":"interrupted"}}"#;
    let waits = "echo ready; while :; do sleep 0.02; done";
    assert_eq!(stopped(&format!("bye() {{ echo '{last}'; echo '{failed}'; exit 1; }}; trap bye INT; {waits}")), ["Last words"]);
    assert_eq!(stopped(&format!("bye() {{ echo 'Error: could not interrupt' >&2; exit 1; }}; trap bye INT; {waits}")), [STOPPED_FOLLOWING]);
}

/// Stopped in Codex itself: that is a stop here too, not a fault.
#[test]
fn a_task_stopped_in_codex_is_stopped_here() {
    let drawn = "\r\n› Look at it\r\n\r\n• First words\r\n\r\n■ Conversation interrupted - use /feedback if something went wrong\r\n";
    let mut runtime = CodexCloud::rejoin("codex".into(), Vec::new(), Arc::new(move |_| Some(drawn.to_owned())), THREAD.into(),
        "Look at it".into(), Vec::new(), true);
    let got = events(&mut runtime);
    assert_eq!(texts(&got), ["First words"]);
    assert_eq!(got.last().unwrap().kind, "run.cancelled");
}

#[test]
fn the_words_are_never_read_as_an_option_or_a_file() {
    assert_eq!(exec_args(None, Some("account-default"), None, "-"), ["exec", "--cloud", "--json", "--", "-\n"]);
    assert_eq!(exec_args(None, Some("gpt-synthetic"), Some("high"), "--help"),
        ["exec", "--cloud", "--json", "--model", "gpt-synthetic", "--effort", "high", "--", "--help"]);
    // Codex 0.180.0 refuses a follow-up with either: "Cloud resume uses the thread's saved environment and model".
    assert_eq!(exec_args(Some(THREAD), Some("gpt-synthetic"), Some("high"), "--help"),
        ["exec", "resume", "--cloud", "--json", "--", THREAD, "--help"]);
}

/// A follow-up Codex could not vouch for, and that its task never shows, once went on "working" until someone pressed Stop.
#[test]
fn a_follow_up_nobody_can_find_ends_and_says_so() {
    for taken in [false, true] {
        let mut runtime = back(None, Vec::new());
        runtime.taken = taken;
        for _ in 0..3 { runtime.looked(Some(Seen { messages: Vec::new(), standing: Standing::NotThere })); }
        let failed = runtime.queued.iter().filter(|e| e.kind == "run.failed").map(|e| e.payload["message"].clone()).collect::<Vec<_>>();
        assert_eq!(failed, if taken { vec![] } else { vec![json!(FOLLOW_UP_UNCERTAIN)] }, "taken: {taken}");
    }
}

/// A follow-up is told where it goes once: a thread named later on the same line is not where the answer belongs.
#[test]
fn a_follow_up_takes_its_thread_once() {
    let mut runtime = back(None, Vec::new());
    runtime.follows = true;
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = told.clone();
    runtime.on_thread(Box::new(move |id| heard.lock().unwrap().push(id.to_owned())));
    let other = THREAD.replace("0001", "0002");
    for id in [THREAD, other.as_str()] {
        runtime.heard(&json!({"type": "thread.started", "thread_id": id}).to_string());
    }
    assert_eq!(*told.lock().unwrap(), [THREAD]);
    assert_eq!(runtime.thread.as_deref(), Some(THREAD));
    assert_eq!(runtime.queued.iter().filter(|event| event.kind == "run.started").count(), 1);
}

/// Codex says nothing of its thinking in the cloud today (0.180.0). The day it does, the thinking is shown and kept.
#[test]
fn what_codex_thought_in_the_cloud_is_kept_as_thinking() {
    let mut runtime = back(None, Vec::new());
    for item in [json!({"type": "reasoning", "text": "First thought"}), json!({"type": "reasoning", "summary": ["Second", " "], "content": ["thought"]}),
        json!({"type": "reasoning", "summary": []})] {
        runtime.heard(&json!({"type": "item.completed", "item": item}).to_string());
    }
    let got: Vec<_> = runtime.queued.iter().filter(|e| e.kind == "step.completed").map(|e| {
        assert_eq!(e.payload["itemType"], "reasoning");
        (e.payload["itemId"].as_str().unwrap().to_owned(), e.payload["message"].as_str().unwrap().to_owned())
    }).collect();
    assert_eq!(got, [("cloud_thought_0".into(), "First thought".into()), ("cloud_thought_1".into(), "Second\n\nthought".into())]);
}

const WORKING: &str = "\u{1b}]7501;state=working:app=codex\u{1b}\\";
const DONE: &str = "\u{1b}]7501;state=done:app=codex\u{1b}\\";

/// Drawn by a real view opened while its task worked: it began in the middle of a sentence, and when the task ended it
/// had the last message alone. Taken as the answer, everything in between was lost.
#[test]
fn a_view_opened_while_the_task_works_is_read_again_after_the_end() {
    let half = format!("{WORKING}\r\n› Look at it\r\n\r\n• of a sentence.\r\n");
    let seen = view::read(&half, "Look at it").unwrap();
    assert_eq!(seen.standing, Standing::Working);
    let ended = view::read(&format!("{half}\r\n› Look at it\r\n\r\n• All done.\r\n\r\n  Worked for 9s\r\n{DONE}"), "Look at it").unwrap();
    assert_eq!(ended.standing, Standing::JustEnded);

    for said in [Vec::new(), vec!["First words".to_owned()]] {
        let mut runtime = back(None, said.clone());
        runtime.looked(Some(seen.clone()));
        runtime.looked(Some(ended.clone()));
        assert!(runtime.queued.is_empty(), "nothing said and no warning: {:?}", runtime.queued.iter().map(|e| &e.kind).collect::<Vec<_>>());
        assert!(!runtime.ended);
        assert!(runtime.next_look.is_some_and(|at| at <= Instant::now() + FIRST_LOOK), "it is read again at once");
        runtime.looked(Some(Seen { messages: vec!["First words".into(), "Second words".into(), "All done.".into()], standing: Standing::Done }));
        let got = events(&mut runtime);
        assert_eq!(texts(&got), ["First words", "Second words", "All done."][said.len()..]);
        assert_eq!(got.last().unwrap().kind, "run.completed");
        assert!(!got.iter().any(|e| e.kind == "adapter.diagnostic"), "no warning");
    }
}

/// The end that is drawn may be of an earlier stretch: while Codex says that it works, the answer is not over.
#[test]
fn an_end_that_is_drawn_while_the_task_works_on_is_not_the_end() {
    let drawn = |state: &str| format!("\r\n› Look at it\r\n\r\n• First words\r\n\r\n  Worked for 9s\r\n{state}");
    assert_eq!(view::read(&drawn(WORKING), "Look at it").unwrap().standing, Standing::Working);
    assert_eq!(view::read(&drawn(DONE), "Look at it").unwrap().standing, Standing::Done);
}

/// When the task is over and the two still do not meet, the person is told.
#[test]
fn an_answer_that_fits_nowhere_is_said_once_the_task_is_over() {
    let mut runtime = back(None, vec!["Words from somewhere else".into()]);
    runtime.looked(Some(Seen { messages: vec!["First words".into()], standing: Standing::Done }));
    let got = events(&mut runtime);
    assert_eq!(got[0].payload["message"], NO_PLACE);
    assert_eq!(got.last().unwrap().kind, "run.completed");
}

/// Someone going on in Codex while an older answer is read: that answer is over, whatever the newer one does.
#[test]
fn an_older_answer_is_whole_while_a_newer_one_works() {
    let drawn = format!("{WORKING}\r\n› Look at it\r\n\r\n• First words\r\n\r\n› And then?\r\n");
    assert_eq!(view::read(&drawn, "Look at it"), Some(Seen { messages: vec!["First words".into()], standing: Standing::Done }));
}

#[test]
fn a_table_is_read_back_as_a_table() {
    let read = |drawn: &str| view::read(&format!("\r\n› Look at it\r\n\r\n• Here:\r\n{drawn}"), "Look at it").unwrap().messages.remove(0);
    let table = "   Stop          Found\r\n  ━━━━━━━━━━━━  ━━━━━━━━━\r\n   1. The team   a | b\r\n  ────────────  ─────────\r\n   2. The phone  c\r\n";
    assert_eq!(read(table), "Here:\n\n| Stop | Found |\n| --- | --- |\n| 1. The team | a \\| b |\n| 2. The phone | c |");
    assert!(read(&format!("{table}\r\n  After it.\r\n")).ends_with("| 2. The phone | c |\n\nAfter it."));
    // An empty cell cannot be told from the space between two: left as drawn, with nothing lost.
    let gap = read(&table.replace("  c\r\n", "\r\n"));
    assert!(gap.contains('━') && gap.contains("2. The phone"), "{gap}");
}

/// Back after a restart with no network yet, nothing can be read: that is no word on whether a message arrived.
#[test]
fn a_message_is_not_given_up_while_its_task_cannot_be_opened() {
    let ended = |runtime: &CodexCloud| runtime.queued.iter().any(|e| e.kind == "run.failed");
    let mut runtime = back(None, Vec::new());
    assert!(!runtime.taken, "nothing said to it is saved");
    for _ in 0..3 { runtime.looked(None); }
    assert!(!ended(&runtime));
    assert!(runtime.queued.iter().any(|e| e.payload["message"] == NOT_READ));
    for _ in 0..7 { runtime.looked(None); }
    assert!(ended(&runtime), "and not waited for without end");
    let mut sent = CodexCloud::new("codex".into(), Vec::new(), Arc::new(|_| None));
    for _ in 0..3 { sent.looked(None); }
    assert!(ended(&sent), "sent a moment ago, three looks are enough");
    assert!(back(None, vec!["First words".into()]).taken, "answered: it is there");
}

/// The view says idle before it has drawn all of a long answer. Half a message, once saved, kept the whole one out.
#[test]
fn words_drawn_in_part_are_not_saved() {
    let quiet = |messages: &[&str]| Some(Seen { messages: messages.iter().map(|m| (*m).to_owned()).collect(), standing: Standing::Quiet });
    let whole = "A long answer that goes on. ".repeat(8);
    let mut runtime = back(None, Vec::new());
    runtime.looked(quiet(&[&whole[..120]]));
    runtime.looked(quiet(&[&whole[..200]]));
    assert!(runtime.queued.is_empty() && !runtime.ended, "it still grows");
    runtime.looked(Some(Seen { messages: vec![whole.clone()], standing: Standing::Done }));
    assert_eq!(texts(&events(&mut runtime)), [whole.as_str()]);
    // At rest with the same words twice, those are what there is.
    let mut runtime = back(None, Vec::new());
    runtime.looked(quiet(&["All it said"]));
    runtime.looked(quiet(&["All it said"]));
    let got = events(&mut runtime);
    assert_eq!(texts(&got), ["All it said"]);
    assert_eq!(got.last().unwrap().payload["message"], ENDED_WITHOUT_WORD);
}

/// Codex says the same thing more than once in a long task. Every one is kept, and nothing between them is lost.
#[test]
fn words_said_twice_are_two_messages() {
    let of = |words: &[&str]| words.iter().map(|one| (*one).to_owned()).collect::<Vec<_>>();
    let seen = of(&["Running tests.", "Fixed it.", "Running tests.", "All green."]);
    for saved in 0..=4 {
        assert_eq!(view::missing(&seen[..saved], &seen), Some(seen[saved..].to_vec()), "{saved} saved");
    }
    let start = "The same long beginning of a message that Codex says at each step it takes in a task, ".repeat(2);
    let seen = of(&[&format!("{start}one"), &format!("{start}two")]);
    assert_eq!(view::missing(&seen[..1], &seen), Some(seen[1..].to_vec()));
    // A link in the first words: the live line has its whole address, the view the end of it.
    let live = of(&["[main.rs](/workspace/demo/src/main.rs:10) holds it."]);
    let drawn = of(&["main.rs (src/main.rs:10) holds it.", "Next."]);
    assert_eq!(view::missing(&live, &drawn), Some(of(&["Next."])));
    // Nothing but a sign.
    assert_eq!(view::missing(&of(&["✅"]), &of(&["✅", "Next."])), Some(of(&["Next."])));
    assert_eq!(view::missing(&of(&["✅"]), &of(&["❌", "Next."])), None);
}

/// "Continue" sent again, and nobody knows whether it arrived: the answer to the first one is not its answer.
#[test]
fn an_older_answer_is_not_taken_for_a_message_that_may_not_have_arrived() {
    let first = "\r\n› Continue\r\n\r\n• Step 1 done.\r\n\r\n  Worked for 10s\r\n";
    assert_eq!(view::look(first, "Continue", Before { answered: 1, maybe: 0 }, false), Some(Seen { messages: Vec::new(), standing: Standing::NotThere }));
    let both = format!("{first}\r\n› Continue\r\n\r\n• Step 2 done.\r\n\r\n  Worked for 4s\r\n");
    let second = Some(Seen { messages: vec!["Step 2 done.".into()], standing: Standing::Done });
    assert_eq!(view::look(&both, "Continue", Before { answered: 1, maybe: 0 }, false), second);
    // The first of the two was stopped before it said anything: whether it arrived, only the view can say.
    assert_eq!(view::look(&both, "Continue", Before { answered: 0, maybe: 1 }, false), second);
    assert_eq!(view::look(first, "Continue", Before { answered: 0, maybe: 1 }, true).unwrap().messages, ["Step 1 done."]);
    // Sent once more from Codex itself, before Locust looked.
    let thrice = format!("{both}\r\n› Continue\r\n\r\n• Step 3 done.\r\n\r\n  Worked for 5s\r\n");
    for taken in [false, true] {
        assert_eq!(view::look(&thrice, "Continue", Before { answered: 1, maybe: 0 }, taken), second, "known to be there: {taken}");
    }
    assert_eq!(view::look(first, "?", Before::default(), false).unwrap().standing, Standing::NotThere);
    assert_eq!(view::look("\r\n› ?\r\n\r\n• Yes.\r\n\r\n  Worked for 1s\r\n", "?", Before::default(), false).unwrap().messages, ["Yes."]);
    assert_eq!(view::look("\r\nDo you trust the contents of this directory?\r\n› 1. Yes, continue\r\n", "Continue", Before::default(), false), None);
    // The look itself is told, until the message is known to be there.
    for (taken, says) in [(false, Standing::NotThere), (true, Standing::Done)] {
        let mut runtime = CodexCloud::new("codex".into(), Vec::new(), Arc::new(move |_| Some(first.to_owned()))).asked_before(Before { answered: 1, maybe: 0 });
        (runtime.thread, runtime.prompt, runtime.taken) = (Some(THREAD.into()), "Continue".into(), taken);
        runtime.start_look();
        let seen = runtime.looking.take().unwrap().recv_timeout(crate::load_waits::UNDER_LOAD).unwrap().unwrap();
        assert_eq!(seen.standing, says, "known to be there: {taken}");
    }
}

/// Only Codex's own line ends an answer, not words that begin the same way.
#[test]
fn words_that_begin_like_an_ending_are_kept() {
    let seen = view::read("\r\n› Look at it\r\n\r\n• The person\r\n  Worked for 5 years at a lab\r\n  and left.\r\n\r\n  Worked for 1h 2m 3s • Dec 27 at 9:44 PM\r\n", "Look at it").unwrap();
    assert_eq!(seen, Seen { messages: vec!["The person\nWorked for 5 years at a lab\nand left.".into()], standing: Standing::Done });
}

/// Words that come with the end of the command once hid how it had ended, and a task Codex had stopped was said to go on.
#[cfg(unix)]
#[test]
fn last_words_do_not_hide_that_codex_stopped_the_task() {
    let mut runtime = back(None, Vec::new());
    runtime.next_look = None;
    let mut line = Process::spawn(Command::new("/bin/sh").args(["-c", "trap 'exit 0' INT; echo ready; while :; do sleep 0.02; done"])).unwrap();
    assert!(line.lines.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap().contains("ready"));
    let (tx, lines) = mpsc::channel();
    line.lines = lines;
    runtime.line = Some(line);
    runtime.stop().unwrap();
    let (over, ended) = mpsc::channel::<()>();
    let teller = std::thread::spawn(move || {
        let said = json!({"type": "item.completed", "item": {"id": "item_0", "type": "agent_message", "text": "Last words"}}).to_string();
        // One at a time, so that some come once the command is known to have ended.
        while matches!(ended.try_recv(), Err(TryRecvError::Empty)) && tx.send(said.clone()).is_ok() {
            std::thread::sleep(line_wait() + line_wait() / 2);
        }
    });
    let got = events(&mut runtime);
    drop(over);
    drop(runtime);
    teller.join().unwrap();
    assert_eq!(got.last().unwrap().kind, "run.cancelled");
    assert!(!got.iter().any(|e| e.payload["message"] == STOPPED_FOLLOWING));
}
