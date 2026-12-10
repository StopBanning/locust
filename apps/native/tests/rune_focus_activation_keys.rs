use rune::{Env, Key, KeyEvent, Mods, Runtime, text};

#[test]
fn activation_keys_take_focus_modality_only_in_a_view_that_opts_in() {
    for web in [false, true] {
        let mut rt = Runtime::new(web, |web, cx| {
            if *web { cx.focus_on_activation_keys(); }
            text("A button").key("button").size(90.0, 40.0).role("button").focusable(true)
                .on_press(|_: &mut bool| {})
        }, (150.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let click = |rt: &mut Runtime<bool>| {
            let (x, y) = rt.find("button").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
        };
        let button = |rt: &Runtime<bool>| rt.elements().into_iter()
            .find(|e| e.key.as_deref() == Some("button")).unwrap();
        for key in [Key::Enter, Key::Text(" ".into()), Key::Escape] {
            click(&mut rt);
            assert!(button(&rt).focused && !button(&rt).focus_visible);
            rt.key(KeyEvent { key, mods: Mods::default() });
            rt.frame(0.0);
            assert_eq!(button(&rt).focus_visible, web);
        }
    }
}
