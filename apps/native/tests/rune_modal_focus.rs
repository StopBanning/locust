//! The real Rune modal chooses its own control ahead of a later panel with early Tab order.
use rune::{Cx, El, Env, Key, KeyEvent, Runtime, col, el};

fn view(open: &bool, _: &mut Cx<bool>) -> El {
    let mut window = col().w_full().h_full();
    if *open {
        window = window.child(col().key("inline-modal").child(
            el().key("inside").size(100.0, 30.0).role("button").focusable(true),
        ).modal(true, |open: &mut bool| *open = false));
    }
    window.child(el().key("outside").size(100.0, 30.0).role("button").focusable(true).tab_index(1))
}

// case: M8's earlier composer Tab stop must not overtake a modal's own control.
#[test]
fn a_positive_tab_order_in_another_pane_never_takes_the_modals_initial_focus() {
    let mut rt = Runtime::new(false, view, (200.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Tab, mods: Default::default() });
    rt.frame(0.01);
    let focused = |rt: &Runtime<bool>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused(&rt).as_deref(), Some("outside"));
    rt.update(|open, _| *open = true);
    rt.frame(0.04);
    assert_eq!(focused(&rt).as_deref(), Some("inside"));
    rt.key(KeyEvent { key: Key::Escape, mods: Default::default() });
    rt.frame(0.01);
    assert!(!rt.state);
    assert!(rt.find("inline-modal").is_none());
}
