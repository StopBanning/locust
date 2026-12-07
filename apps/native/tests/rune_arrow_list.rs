//! Opt-in arrow navigation without roving Tab, through Rune's real input queue.
use rune::{Cx, El, Env, Key, KeyEvent, Runtime, col, el};

fn button(key: &str) -> El { el().key(key).role("button").focusable(true).size(60.0, 30.0) }

fn view(_: &(), _: &mut Cx<()>) -> El {
    col()
        .child(col().arrow_list()
            .child(button("first").arrow_list_item())
            .child(button("extra"))
            .child(col().child(button("second").arrow_list_item())))
        .child(col().arrow_list().child(button("other-list").arrow_list_item()))
}

fn focused(rt: &Runtime<()>) -> Option<String> {
    rt.elements().into_iter().find_map(|e| if e.focused { e.key } else { None })
}

fn key(rt: &mut Runtime<()>, k: Key, expected: &str) {
    rt.key(KeyEvent { key: k, mods: Default::default() });
    rt.frame(0.05);
    assert_eq!(focused(rt).as_deref(), Some(expected));
}

// case: M8: vertical moves stay in their list, while Tab keeps the ordinary element order.
#[test]
fn arrows_only_move_to_marked_items_in_their_list_and_tab_does_not_roam() {
    let mut rt = Runtime::new((), view, (240.0, 180.0), Env::new(true, 1.0));
    rt.set_full_keyboard_access(true);
    rt.frame(0.0);
    key(&mut rt, Key::Tab, "first");
    key(&mut rt, Key::Down, "second");
    key(&mut rt, Key::Down, "second");
    key(&mut rt, Key::Up, "first");
    key(&mut rt, Key::Up, "first");
    key(&mut rt, Key::Tab, "extra");
    key(&mut rt, Key::Tab, "second");
    key(&mut rt, Key::Tab, "other-list");
    assert!(!rt.frame(0.2), "focus navigation asks for no frames at rest");
}
