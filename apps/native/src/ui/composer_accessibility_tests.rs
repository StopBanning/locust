//! The real 1215×800 composer at Rune's AccessKit action boundary; no native AX client on Linux.
use super::composer_box_layout_tests::{element, settle, state};
use super::*;
use rune::accesskit::{Action, ActionData, Node, Role, TextPosition, TextSelection, TreeUpdate};

fn window(draft: &str) -> rune::Runtime<State> {
    let mut s = state(draft);
    s.demo = false;
    s.selected_ready = true;
    s.route_can_run = true;
    s.nothing_installed = false;
    // Install content before mounting the window, just as a restored draft does.
    s.draft.set_selection(0, 0);
    let mut rt = rune::Runtime::new(s, crate::view, (1215., 800.), rune::Env::new(true, 1.));
    settle(&mut rt);
    rt
}

fn field(tree: &TreeUpdate) -> &Node {
    tree.nodes.iter().find_map(|(_, node)| (node.author_id() == Some("composer")).then_some(node)).unwrap()
}

fn pos(tree: &TreeUpdate, mut index: usize) -> TextPosition {
    let runs = field(tree).children();
    for (i, id) in runs.iter().enumerate() {
        let run = &tree.nodes.iter().find(|(key, _)| key == id).unwrap().1;
        assert_eq!(run.role(), Role::TextRun);
        let n = run.character_lengths().len();
        if index < n || index == n && i + 1 == runs.len() {
            return TextPosition { node: *id, character_index: index };
        }
        index -= n;
    }
    panic!("selection position missing");
}

fn select(rt: &mut rune::Runtime<State>, a: usize, b: usize) {
    let tree = rt.accessibility_tree();
    let selection = TextSelection { anchor: pos(&tree, a), focus: pos(&tree, b) };
    assert!(rt.accessibility_action("composer", Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))));
    settle(rt);
}

fn write(rt: &mut rune::Runtime<State>, action: Action, text: &str) {
    assert!(rt.accessibility_action("composer", action, Some(ActionData::Value(text.into()))));
    settle(rt);
}

fn read(rt: &rune::Runtime<State>, value: &str, anchor: usize, focus: usize) {
    let tree = rt.accessibility_tree();
    let node = field(&tree);
    assert_eq!(node.role(), Role::MultilineTextInput);
    assert_eq!(node.value(), Some(value));
    let selection = node.text_selection().expect("the caret or selection is published");
    assert_eq!(selection.anchor, pos(&tree, anchor));
    assert_eq!(selection.focus, pos(&tree, focus));
}

#[test]
fn accessibility_inserts_at_the_chosen_caret_and_reports_its_new_position() {
    let mut rt = window("A🙂B");
    select(&mut rt, 2, 2);
    read(&rt, "A🙂B", 2, 2);
    write(&mut rt, Action::ReplaceSelectedText, "x");
    assert_eq!(rt.state.draft.text, "A🙂xB");
    assert_eq!(rt.state.draft.focus, "A🙂x".len());
    read(&rt, "A🙂xB", 3, 3);
}

#[test]
fn accessibility_replaces_the_selection_and_collapses_it_after_the_insert() {
    let mut rt = window("one two");
    select(&mut rt, 4, 7);
    read(&rt, "one two", 4, 7);
    write(&mut rt, Action::ReplaceSelectedText, "six");
    assert_eq!(rt.state.draft.text, "one six");
    read(&rt, "one six", 7, 7);
}

#[test]
fn accessibility_value_replaces_everything_and_an_empty_value_clears_it() {
    let mut rt = window("old text");
    select(&mut rt, 1, 3);
    write(&mut rt, Action::SetValue, "new");
    assert_eq!(rt.state.draft.text, "new");
    read(&rt, "new", 3, 3);
    write(&mut rt, Action::SetValue, "");
    assert_eq!(rt.state.draft.text, "");
    read(&rt, "", 0, 0);
}

#[test]
fn accessibility_in_an_empty_composer_enables_send_and_grows_the_box() {
    let mut rt = window("");
    let height = element(&rt, "composer-box").rect[3];
    assert!(!element(&rt, "send").focusable, "empty draft cannot send");
    read(&rt, "", 0, 0);
    select(&mut rt, 0, 0);
    write(&mut rt, Action::ReplaceSelectedText, "one\ntwo\nthree");
    assert_eq!(rt.state.draft.text, "one\ntwo\nthree");
    assert!(element(&rt, "send").focusable, "the written draft is ready to send");
    assert!(element(&rt, "composer-box").rect[3] > height, "extra lines grow the real box");
    read(&rt, "one\ntwo\nthree", 13, 13);
}

#[test]
fn read_only_and_disabled_text_refuse_accessibility_writes() {
    let mut rt = rune::Runtime::new(
        TextEdit::new("Kept"),
        |s, _| {
            col().child(text_input(s, type_::COMPOSER_INPUT).key("read-only").w(220.0))
                .child(text_input(s, type_::COMPOSER_INPUT).key("disabled").w(220.0)
                    .on_edit(|s: &mut TextEdit| s).disabled(true))
        },
        (1215., 800.),
        rune::Env::new(true, 1.),
    );
    rt.frame(0.);
    let tree = rt.accessibility_tree();
    for key in ["read-only", "disabled"] {
        let node = tree.nodes.iter().find_map(|(_, n)| (n.author_id() == Some(key)).then_some(n)).unwrap();
        let id = node.children()[0];
        let caret = TextPosition { node: id, character_index: 0 };
        for action in [Action::SetValue, Action::ReplaceSelectedText, Action::SetTextSelection] {
            assert!(!node.supports_action(action));
            let data = if action == Action::SetTextSelection {
                ActionData::SetTextSelection(TextSelection { anchor: caret, focus: caret })
            } else {
                ActionData::Value("Refused".into())
            };
            assert!(!rt.accessibility_action(key, action, Some(data)), "{key} refused {action:?}");
        }
    }
    rt.frame(0.);
    assert_eq!(rt.state.text, "Kept");
}

// The empty composer's caret is a line tall, so a reader or a dictation app can find where it is: the zero-length run
// job 70 publishes sits at the field's first line with the line's height (Chromium reports the empty textarea's caret
// bounds a line tall too).
#[test]
fn the_empty_composers_caret_run_is_a_line_tall() {
    let rt = window("");
    let tree = rt.accessibility_tree();
    let runs = field(&tree).children();
    assert_eq!(runs.len(), 1, "one zero-length run carries the empty field's caret");
    let run = &tree.nodes.iter().find(|(key, _)| *key == runs[0]).unwrap().1;
    let bounds = run.bounds().expect("the caret run has bounds");
    assert!(bounds.height() >= 12.0, "a line tall, not a point: {bounds:?}");
}

// Electron disables the textarea while a turn works and a message waits (Composer.tsx:2242,
// `disabled={workingNow && queued !== undefined}`): an accessibility write then changes nothing.
#[test]
fn a_waiting_message_during_a_turn_disables_the_composer_for_accessibility_too() {
    let mut rt = window("kept words");
    rt.update(|s, _| {
        let key = queue_key_now(s).unwrap();
        s.opening_teammate = Some("tm_a11y_box".into());
        s.queue_rows.push(composer::QueuedRow {
            id: "queued_a11y".into(), key, text: "Send after this".into(),
            origin: composer::Origin::Person, attachments: vec![], issue: None,
            restored: false, held: None, retry_at: None, wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
        });
    });
    settle(&mut rt);
    let tree = rt.accessibility_tree();
    assert!(!field(&tree).supports_action(Action::SetValue), "the waiting composer offers no write");
    assert!(!rt.accessibility_action("composer", Action::SetValue, Some(ActionData::Value("Refused".into()))));
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "kept words");
}
