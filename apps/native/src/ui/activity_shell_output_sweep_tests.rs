//! Command output through the live activity drawer, not a separate test formatter.
use super::*;

fn drawing(output: String) -> Vec<String> {
    let item = ledger::Item::Tool {
        name: "shell".into(),
        status: ledger::Status::Done,
        summary: "npm test".into(),
        detail: Box::new(ledger::ToolDetail {
            id: "test-command".into(), arguments: "npm test".into(), output,
            finished: true, ..Default::default()
        }),
    };
    let mut s = State::default();
    s.activity_open.insert(activity_drawer_key("sweep", &item), true);
    let mut rt = rune::Runtime::new(
        (s, item),
        |(s, item), _| activity_item(item, &Palette::new(true), s, "sweep"),
        (900.0, 800.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn lines(first: usize, last: usize) -> String {
    (first..=last).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n")
}

// case: keeps a short output whole, and asks for no elision control
#[test]
fn a_short_command_output_is_drawn_without_a_more_control() {
    let full = lines(1, 3);
    let words = drawing(full.clone());
    assert!(words.contains(&full), "{words:?}");
    assert!(words.iter().all(|word| !word.contains("more lines")), "{words:?}");
}

// case: keeps BOTH ends of a long one, as two halves the caller can put a control between
#[test]
fn the_drawer_shows_both_ends_of_a_long_command_output() {
    let words = drawing(lines(1, 1200));
    let head = words.iter().position(|w| w == &lines(1, 8)).expect("output head");
    let tail = words.iter().position(|w| w == &lines(1193, 1200)).expect("output tail");
    let more = words.iter().position(|w| w == "1184 more lines").expect("output disclosure");
    assert!(head < more && more < tail, "{words:?}");
}

// case: bounds by LINES rather than pixels, so nothing needs an inner scroller
#[test]
fn the_drawer_elides_at_seventeen_lines_not_sixteen() {
    let sixteen = lines(1, 16);
    let words = drawing(sixteen.clone());
    assert!(words.contains(&sixteen));
    assert!(words.iter().all(|w| !w.contains("more lines")));
    let words = drawing(lines(1, 17));
    assert!(words.iter().any(|w| w == "1 more lines"), "{words:?}");
}

// case: does not end on the blank line almost every command leaves behind
#[test]
fn the_drawer_discards_the_final_newline_before_bounding_the_tail() {
    let words = drawing(format!("{}\n", lines(1, 400)));
    assert!(words.contains(&lines(393, 400)), "{words:?}");
}

// case: says how much it left out rather than trailing off
#[test]
fn the_drawer_names_exactly_how_many_lines_it_omitted() {
    let words = drawing(lines(1, 500));
    assert!(words.iter().any(|w| w == "484 more lines"), "{words:?}");
}

// case: previews its words closed, and not open, where the words are underneath
#[test]
fn the_drawn_lone_thought_previews_its_words_only_while_closed() {
    let thought = "I will check the Roth IRA and related news. The account is read-only.";
    let item = ledger::Item::Thought {
        id: "thought-preview".into(), text: thought.into(), duration_ms: Some(3_000),
    };
    let key = "sweep/group/thought-preview";
    let button_key = format!("fold/{key}");
    let mut rt = rune::Runtime::new(
        (State::default(), item),
        |(s, item), _| activity_group(std::slice::from_ref(item), &Palette::new(true), s, "sweep"),
        (900.0, 800.0), rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let heading = |els: &[rune::ElementInfo]| {
        let button = els.iter().find(|el| !el.exiting && el.key.as_deref() == Some(button_key.as_str())).unwrap();
        (button.label.clone().unwrap(), button.expanded)
    };
    let (closed, expanded) = heading(&rt.elements());
    assert_eq!(expanded, Some(false));
    assert!(closed.starts_with("Thought for 3s: I will check the Roth IRA and related news."), "{closed}");
    assert!(closed.len() < 100, "{closed}");
    rt.update(|(s, _), _| { s.activity_open.insert(key.into(), true); });
    rt.frame(0.0);
    let els = rt.elements();
    assert_eq!(heading(&els), ("Thought for 3s".into(), Some(true)));
    assert!(els.iter().any(|el| !el.exiting && el.text.as_deref().is_some_and(|text| text.contains(thought))), "{els:?}");
}

fn job209_copy_window() -> rune::Runtime<State> {
    let mut s = crate::messages::tests_live_state();
    s.demo = true;
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.ledger.as_mut().unwrap().items = vec![ledger::Item::Tool {
        name: "shell".into(), status: ledger::Status::Done, summary: "npm test".into(),
        detail: Box::new(ledger::ToolDetail {
            id: "test-command".into(), arguments: "npm test".into(),
            output: format!("{}\n   ", lines(1, 30)), finished: true, ..Default::default()
        }),
    }];
    let mut rt = rune::Runtime::new(
        s, |s, _| activity_item(&s.ledger.as_ref().unwrap().items[0], &Palette::new(true), s, "sweep"),
        (900.0, 800.0), rune::Env::new(true, 1.0));
    rt.poll = Some(crate::poll);
    rt.frame(0.0);
    for _ in 0..24 { rt.frame(1.0 / 60.0); }
    rt
}

fn job209_press(rt: &mut rune::Runtime<State>, key: &str) {
    // Runtime::find accepts suffixes; the opens-inside wrapper ends in the
    // shell heading key as well. Use the actual keyed button, not its parent.
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key) && e.role == "button")
        .unwrap_or_else(|| panic!("mounted output control {key}; drawn: {:?}", rt.elements().iter().filter_map(|e| e.key.clone()).collect::<Vec<_>>()));
    let [a,b,w,h] = button.visible;
    assert!(w > 0.0 && h > 0.0, "the actual output button is visible: {button:?}");
    let (x, y) = (a + w / 2.0, b + h / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
}

fn job209_copy_label(rt: &rune::Runtime<State>) -> String {
    rt.elements().iter().find(|e| e.key.as_deref() == Some("shell-output-copy/sweep/test-command") && !e.exiting)
        .expect("real ShellOutputFoot copy button").label.clone().unwrap()
}

// ActivityCard.tsx:148–190; missionView.ts:6024–6042.
#[test]
fn job209_shell_output_copy_takes_all_lines_and_expires_on_the_clock() {
    let mut rt = job209_copy_window();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    assert!(rt.find("shell-output-copy/sweep/test-command").is_none(), "closed output has no footer");
    job209_press(&mut rt, "sweep/test-command");
    for _ in 0..24 { rt.frame(1.0 / 60.0); }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("sweep/test-command") && e.expanded == Some(true)), "the actual shell heading opened");
    assert_eq!(job209_copy_label(&rt), "Copy all 30 lines");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("14 more lines")), "output remains bounded");
    job209_press(&mut rt, "shell-output-copy/sweep/test-command");
    rt.frame(0.05);
    assert_eq!(board.text().as_deref().map(String::as_str), Some(lines(1, 30).as_str()), "the omitted middle was copied too");
    assert_eq!(job209_copy_label(&rt), "Copied");
    rt.frame(1.4);
    assert_eq!(job209_copy_label(&rt), "Copied", "not expired before 1.6s");
    rt.frame(0.30);
    assert_eq!(job209_copy_label(&rt), "Copy all 30 lines");
}

#[test]
fn job209_shell_output_copy_refusal_and_replaced_output_have_no_false_receipt() {
    let mut rt = job209_copy_window();
    let board = rune::clipboard::memory();
    board.set_text(&lines(1, 30)); // A refused write must not infer success from the old identical contents.
    board.fail_writes(Some("refused"));
    rt.use_clipboard(&board);
    job209_press(&mut rt, "sweep/test-command");
    for _ in 0..24 { rt.frame(1.0 / 60.0); }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("sweep/test-command") && e.expanded == Some(true)), "the actual shell heading opened");
    job209_press(&mut rt, "shell-output-copy/sweep/test-command");
    rt.frame(0.05);
    assert_eq!(job209_copy_label(&rt), "Copy all 30 lines");
    board.fail_writes(None);
    job209_press(&mut rt, "shell-output-copy/sweep/test-command");
    rt.frame(0.05);
    assert_eq!(job209_copy_label(&rt), "Copied");
    rt.update(|s, _| {
        let ledger::Item::Tool { detail, .. } = &mut s.ledger.as_mut().unwrap().items[0] else { unreachable!() };
        detail.output = "a replacement".into();
    });
    rt.frame(0.0);
    assert_eq!(job209_copy_label(&rt), "Copy all 1 line");
}


// The foot's receipt is local to the displayed output, even when two
// conversations use the same provider tool id (ActivityCard.tsx:148–190).
#[test]
fn job209_shell_output_copy_does_not_follow_a_conversation_switch() {
    let mut rt = job209_copy_window();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    job209_press(&mut rt, "sweep/test-command");
    for _ in 0..24 { rt.frame(1.0 / 60.0); }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("sweep/test-command") && e.expanded == Some(true)), "the actual shell heading opened");
    job209_press(&mut rt, "shell-output-copy/sweep/test-command");
    rt.frame(0.05);
    assert_eq!(job209_copy_label(&rt), "Copied");
    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("other-run".into());
    });
    rt.frame(0.05);
    assert_eq!(job209_copy_label(&rt), "Copy all 30 lines");
    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m_1".into());
    });
    rt.frame(0.05);
    assert_eq!(job209_copy_label(&rt), "Copy all 30 lines", "returning does not remount an obsolete receipt");
}

// ActivityCard.tsx:93–148, shell.css:13558–13641. The actual failed
// command drawer has a separate output recess; expanded output has no emphasis.
#[test]
fn job232_failed_shell_output_brings_the_tail_forward_until_more_is_pressed(){
    let mut s=crate::messages::tests_live_state();
    s.demo=true;
    let item=ledger::Item::Tool{
        name:"shell".into(),summary:"npm test".into(),status:ledger::Status::Failed,
        detail:Box::new(ledger::ToolDetail{id:"failure".into(),arguments:"npm test".into(),output:lines(1,30),
            exit_code:Some(1),finished:true,..Default::default()})
    };
    let key=activity_drawer_key("sweep",&item);
    s.activity_open.insert(key.clone(),true);
    s.ledger.as_mut().unwrap().items=vec![item];
    let mut rt=Box::new(rune::Runtime::new(s,|s,_|activity_item(&s.ledger.as_ref().unwrap().items[0],&Palette::new(true),s,"sweep"),(900.,800.),rune::Env::new(true,1.)));
    rt.frame(0.);
    let l=crate::look::controls::Look::new(true);
    let all=rt.elements();
    let box_=all.iter().find(|e|e.key.as_deref()==Some(format!("shell-output/{key}").as_str())).unwrap();
    let head=all.iter().find(|e|e.text.as_deref()==Some(lines(1,8).as_str())).unwrap();
    let tail=all.iter().find(|e|e.text.as_deref()==Some(lines(23,30).as_str())).unwrap();
    assert_eq!(box_.fill,l.c("bg-raised-2"));
    assert_eq!(head.text_color,Some(l.c("text-secondary")));
    assert_eq!(tail.text_color,Some(l.c("text-primary")));
    assert_eq!(tail.text_style.unwrap().size,11.5);
    let more=all.iter().find(|e|e.key.as_deref()==Some(format!("fold/{key}/output").as_str())).unwrap();
    assert!((more.rect[2]+16.+2.-box_.rect[2]).abs()<2.,"elision fills the output recess");
    assert!(head.rect[1]<more.rect[1]&&more.rect[1]<tail.rect[1]);
    job209_press(&mut rt,&format!("fold/{key}/output"));
    let full=rt.elements().into_iter().find(|e|e.text.as_deref()==Some(lines(1,30).as_str())).unwrap();
    assert_eq!(full.text_color,Some(l.c("text-secondary")));
    assert!(rt.find(&format!("fold/{key}/output")).is_none());
}
