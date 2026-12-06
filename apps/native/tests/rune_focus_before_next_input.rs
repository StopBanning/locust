use rune::{row, text, Env, Runtime};

#[derive(Default)]
struct Consent {
    asked: bool,
    confirmed: usize,
}

#[test]
fn a_batched_press_after_blur_cannot_confirm_the_old_consent() {
    let mut rt = Runtime::new(Consent::default(), |_, _| {
        row().gap(12.0)
            .child(text("Delete").key("delete").size(100.0, 42.0).role("button").focusable(true)
                .on_focus_change_before_next_input(|s: &mut Consent, within, _| {
                    if !within { s.asked = false; }
                })
                .on_press(|s: &mut Consent| {
                    if s.asked { s.confirmed += 1; }
                    s.asked = true;
                }))
            .child(text("Another control").key("other").size(100.0, 42.0).role("button").focusable(true)
                .on_press(|_: &mut Consent| {}))
    }, (320.0, 150.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let click = |rt: &mut Runtime<Consent>, key| {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    };
    click(&mut rt, "delete");
    rt.frame(0.0);
    assert!(rt.state.asked);
    click(&mut rt, "other");
    click(&mut rt, "delete");
    rt.frame(0.0);
    assert_eq!(rt.state.confirmed, 0, "blur disarms before dispatch of the second press in the same frame");
    assert!(rt.state.asked, "that press can ask again, not confirm");
}
