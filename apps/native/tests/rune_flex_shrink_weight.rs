//! CSS flex-shrink's scaled factors; Electron uses 1000 on .lc-handedfile__note (shell.css:1311).
use rune::{Env, Runtime, col, el, row};

#[test]
fn negative_room_is_split_by_shrink_factor_times_the_original_basis() {
    let mut rt = Runtime::new((), |_, _| col().child(row().w(250.0)
        .child(el().key("path").w(160.0).h(12.0).shrink())
        .child(el().key("note").w(140.0).h(12.0).shrink_weight(1000.0))),
        (400.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let width = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect[2];
    let want_path = 160.0 - 50.0 * (160.0 / (160.0 + 140.0 * 1000.0));
    let want_note = 250.0 - want_path;
    assert!((width("path") - want_path).abs() <= 0.1, "path: {}", width("path"));
    assert!((width("note") - want_note).abs() <= 0.1, "note: {}", width("note"));
}
