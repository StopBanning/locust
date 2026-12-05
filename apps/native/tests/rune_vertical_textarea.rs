//! ReviewChanges.tsx:373–379 / shell.css:21000–21012. Actual Electron canvas drive:
//! 87px base, grows to 142px on dy=55, collapses to the padding+border floor at 18px.
use rune::{Env, Runtime, TextEdit, TextStyle, VerticalTextarea, col, resize_textarea_vertical, text_input};

struct TestField {
    draft: TextEdit,
}

fn runtime() -> Runtime<TestField> {
    let mut draft = TextEdit::new("Tidy the folder.");
    draft.begin_textarea_resize();
    let mut rt = Runtime::new(TestField { draft }, |s, _| col().child(resize_textarea_vertical(
        text_input(&s.draft, TextStyle::new(11.5, 400.0).mono().lh(17.25))
            .key("field").w_full().on_edit(|s: &mut TestField| &mut s.draft),
        &s.draft,
        VerticalTextarea { initial_height: 87.0, min_height: 18.0, handle_key: "grip".into() },
        |s: &mut TestField| Some(&mut s.draft),
    )), (600.0, 450.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn bounds(rt: &Runtime<TestField>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect
}

fn drag(rt: &mut Runtime<TestField>, dx: f32, dy: f32) {
    let (x, y) = rt.find("grip").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.0);
    rt.pointer_move(x + dx, y + dy);
    rt.frame(0.0);
    rt.pointer_up(x + dx, y + dy);
    rt.frame(0.0);
}

#[test]
fn the_grip_resizes_height_only_keeps_focus_and_obeys_the_box_floor() {
    let mut rt = runtime();
    let (x, y) = rt.find("field").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.draft.focused);
    let w = bounds(&rt, "field")[2];
    assert_eq!(bounds(&rt, "grip")[2..], [16.0, 16.0]);
    drag(&mut rt, 96.0, 55.0);
    assert_eq!(bounds(&rt, "field")[2..], [w, 142.0]);
    drag(&mut rt, -80.0, -190.0);
    assert_eq!(bounds(&rt, "field")[2..], [w, 18.0]);
    assert!(rt.state.draft.focused);
    assert_eq!(rt.state.draft.text, "Tidy the folder.");
}

#[test]
fn an_old_grab_cannot_resize_a_remounted_field_at_the_same_key() {
    let mut rt = runtime();
    let (x, y) = rt.find("grip").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.0);
    rt.update(|s, _| s.draft.begin_textarea_resize());
    rt.pointer_move(x, y + 55.0);
    rt.frame(0.0);
    rt.pointer_up(x, y + 55.0);
    rt.frame(0.0);
    assert_eq!(bounds(&rt, "field")[3], 87.0);
}
