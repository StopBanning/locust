//! Electron `a-tables-status-is-a-chip.test.tsx`, case 4: where the thread has a box, a status is a chip you can
//! change, naming its row (StatusChip.tsx, 0.733).
use super::*;
use rune::{Env, Runtime};

const TABLE: &str = "| Task | Status |\n| --- | --- |\n| **Billing** rename | Blocked |\n";

fn in_thread(s: &State, _: &mut Cx<State>) -> El {
    reply_in_thread(s, TABLE, false, false, &Palette::new(true))
}
fn in_preview(s: &State, _: &mut Cx<State>) -> El {
    reply_with_copy(s, TABLE, false, false, &Palette::new(true))
}
fn drawn(s: State, can_draft: bool) -> Runtime<State> {
    let mut rt = Runtime::new(s, if can_draft { in_thread } else { in_preview }, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// The chip's address, as the reply's Markdown carries it.
fn chip_link() -> String {
    let prepared = crate::markdown_prep::prepare_reply(TABLE, true).markdown;
    let at = prepared.find(crate::markdown_prep::STATUS_MARK).expect("a status chip");
    prepared[at..].split(')').next().unwrap().to_owned()
}

#[test]
fn is_a_chip_you_can_change_where_the_thread_has_a_box_naming_its_row_0_733() {
    // The chip names its row by its first other cell, as Electron's plainCell reads it.
    let link = chip_link();
    assert_eq!(crate::markdown_prep::status_of_link(&link), Some(("red".to_owned(), "Billing rename".to_owned())));
    // A press where the thread has the box opens the other statuses, named for the row.
    let mut s = State::default();
    status_pressed(&mut s, &link, true, body_key(TABLE));
    let mut rt = drawn(s, true);
    let said: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(said.iter().any(|t| t == "Change the status of Billing rename"), "{said:?}");
    for other in ["Not started", "In progress", "Waiting", "Done"] {
        assert!(said.iter().any(|t| t == other), "{other}: {said:?}");
    }
    assert!(rt.find("status-change-red").is_none(), "its own status is not offered");
    // Picking one writes Electron's words into the box, for the person to send.
    let (x, y) = rt.find("status-change-green").expect("Done");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text, "Mark \"Billing rename\" as Done in the tracker, and say what that changes.");
    assert_eq!(crate::markdown_prep::status_ask("Billing rename", "Done"), "Mark \"Billing rename\" as Done in the tracker, and say what that changes.");
    assert!(rt.state.status_change.is_none(), "the strip closes once one is picked");
}

#[test]
fn a_status_picked_while_writing_goes_below_the_words_already_there() {
    let mut s = State::default();
    s.draft.replace_text("half a message");
    status_pressed(&mut s, &chip_link(), true, body_key(TABLE));
    let mut rt = drawn(s, true);
    let (x, y) = rt.find("status-change-green").expect("Done");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text,
        "half a message\n\nMark \"Billing rename\" as Done in the tracker, and say what that changes.");
}

#[test]
fn where_there_is_no_box_the_chip_is_the_plain_chip_it_was() {
    let mut s = State::default();
    status_pressed(&mut s, &chip_link(), false, body_key(TABLE));
    assert!(s.status_change.is_none());
    s.status_change = Some(StatusChange { reply: body_key(TABLE), tone: "red".into(), item: "Billing rename".into() });
    let rt = drawn(s, false);
    assert!(rt.find("status-change").is_none());
}

#[test]
fn a_second_press_on_the_chip_closes_what_the_first_opened() {
    let mut s = State::default();
    status_pressed(&mut s, &chip_link(), true, body_key(TABLE));
    status_pressed(&mut s, &chip_link(), true, body_key(TABLE));
    assert!(s.status_change.is_none());
}

fn thread(s: &State, _: &mut Cx<State>) -> El {
    let items = [locust_core::ledger::Item::Assistant { item_id: "a".into(), text: TABLE.into(), r#final: true }];
    crate::messages::message_column(&items, "Locust", &Palette::new(true), s)
}

/// The conversation's thread is where the box is: its replies are the changeable kind.
#[test]
fn the_conversations_thread_is_where_a_status_can_be_changed() {
    let mut s = State::default();
    // The thread draws the reply's shown text (protocol blocks taken out), so that is what the chip's press names.
    let shown = locust_core::protocol_tags::shown_text(TABLE);
    s.status_change = Some(StatusChange { reply: body_key(&shown), tone: "red".into(), item: "Billing rename".into() });
    let mut rt = Runtime::new(s, thread, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("status-change").is_some());
}

fn rendered_status_point(rt: &Runtime<State>) -> (f32, f32) {
    // Rune's lookup returns the actual linked glyph run, not the surrounding table cell.
    rt.find(&chip_link()).expect("the tracker renders its Blocked status")
}

fn rest_on_status(rt: &mut Runtime<State>) {
    let (x, y) = rendered_status_point(rt);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

// case: is a chip you can change where the thread has a box, naming its row (0.733)
#[test]
fn the_live_tracker_status_has_electrons_row_specific_tooltip() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = Runtime::new(State::default(), thread, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rest_on_status(&mut rt);
    assert_eq!(rt.help_tooltip().map(|(words, _)| words), Some("Change the status of Billing rename"),
        "the status control itself identifies the tracker row in its help");
    assert!(rt.state.status_change.is_none(), "hover must not open the choices");
}

// case: StatusChip.tsx:14–17 keeps the chip plain when there is no box to write into
#[test]
fn a_tracker_status_in_a_preview_does_not_invite_a_change() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = drawn(State::default(), false);
    rest_on_status(&mut rt);
    assert!(rt.help_tooltip().is_none(), "the read-only chip has no change tooltip");
    let (x, y) = rendered_status_point(&rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.find("status-change").is_none(), "the read-only chip does not open choices");
}

// case: StatusChip.tsx:30–46 and shell.css:8288–8295 list only the alternative statuses in one column
#[test]
fn the_tracker_offers_one_other_status_per_line_in_electrons_order() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = Runtime::new(State::default(), thread, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rendered_status_point(&rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let items: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitem").collect();
    assert_eq!(items.iter().map(|e| e.label.as_deref().unwrap_or_default()).collect::<Vec<_>>(),
        ["Not started", "In progress", "Waiting", "Done"]);
    for pair in items.windows(2) {
        assert_eq!(pair[0].rect[0], pair[1].rect[0], "all choices begin in the same column");
        assert!(pair[0].rect[1] + pair[0].rect[3] <= pair[1].rect[1],
            "each choice must end above the next, not sit beside it");
    }
}

// case: StatusChip.tsx:31–44: each alternative is a keyboard-reachable action belonging to this menu.
#[test]
fn a_tracker_choice_cannot_draft_for_a_menu_that_has_since_changed() {
    let mut rt = Runtime::new(State::default(), thread, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rendered_status_point(&rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let old = rt.state.status_change.clone().unwrap();
    let new = StatusChange { item: "Rollout".into(), ..old };
    assert!(rt.elements().into_iter().any(|e| e.key.as_deref() == Some("status-change-green") && e.focusable));
    rt.state.status_change = Some(new.clone());
    assert!(rt.accessibility_action("status-change-green", rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    assert!(rt.state.draft.text.is_empty(), "an old choice cannot overwrite the draft");
    assert_eq!(rt.state.status_change.as_ref(), Some(&new), "the current menu stays open");

    assert!(rt.accessibility_action("status-change-green", rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text, "Mark \"Rollout\" as Done in the tracker, and say what that changes.");
    assert!(rt.state.status_change.is_none());
}

// StatusChip.tsx:19–45 and shell.css:8279–8304 keep the alternatives reachable from the thread.
#[test]
fn pressing_the_last_replys_status_reveals_the_whole_menu_above_the_composer() {
    let mut s = State::default();
    crate::scenes::thread_next_scene(&mut s);
    let pane = s.ledger.as_mut().unwrap();
    let items = vec![
        ledger::Item::User("Review the tracker.\n\n".repeat(24)),
        ledger::Item::Assistant { item_id: "tracker".into(), text: TABLE.into(), r#final: true },
    ];
    pane.items = items.clone();
    pane.snapshot.items = items;
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 600.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    for _ in 0..12 { rt.frame(0.033); }
    rt.update(|_, tx| tx.scroll_to_bottom_instant("messages"));
    rt.frame(0.033);
    let rect = |rt: &Runtime<State>, key| rt.elements().into_iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}")).rect;
    let composer_before = rect(&rt, "composer-box");
    let (x, y) = rendered_status_point(&rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..24 { rt.frame(0.033); }

    let [mx, my, mw, mh] = rect(&rt, "status-change");
    let [vx, vy, vw, vh] = rect(&rt, "messages");
    let composer = rect(&rt, "composer-box");
    assert_eq!(composer, composer_before, "the menu uses the scroller's content, leaving the composer in place");
    assert!(mx >= vx - 0.5 && mx + mw <= vx + vw + 0.5 && my >= vy - 0.5 && my + mh <= vy + vh + 0.5,
        "all of the menu is in the visible thread: menu {:?}, viewport {:?}", [mx, my, mw, mh], [vx, vy, vw, vh]);
    assert!(my + mh <= composer[1], "the menu stops above the composer");
    let (x, y) = rt.find("status-change-green").expect("the bottom choice is reachable");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.033);
    assert_eq!(rt.state.draft.text, "Mark \"Billing rename\" as Done in the tracker, and say what that changes.");
}
