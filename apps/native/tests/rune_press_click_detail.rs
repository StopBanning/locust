//! DOM click detail for a control's pointer activation, without timing the wall clock.
use rune::{Env, Key, KeyEvent, Runtime, el};

#[test]
fn a_press_hears_the_click_number_and_a_keyboard_press_hears_zero() {
    let mut rt = Runtime::new(Vec::<u32>::new(), |_, _| {
        el().key("control").size(80.0, 26.0).focusable(true)
            .on_press_tx(|seen: &mut Vec<u32>, tx| seen.push(tx.press_clicks()))
    }, (260.0, 90.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("control").unwrap();
    for t in [0.0, 0.0, 1.5] {
        rt.frame(t);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Default::default() });
    rt.frame(0.0);
    assert_eq!(rt.state, [1, 2, 1, 0]);
}
