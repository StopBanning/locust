//! A one-line field holds its line in the middle of its box, as a browser's `<input>` does.
use rune::{El, Env, Runtime, TextEdit, TextStyle, col, text_input};

struct S {
    draft: TextEdit,
    build: fn(&S) -> El,
}

const LINE: f32 = 20.0;

fn field(s: &S, name: &str) -> El {
    text_input(&s.draft, TextStyle::new(14.0, 400.0).lh(LINE)).key(name).w(200.0).on_edit(|s: &mut S| &mut s.draft)
}

/// The caret of a focused field, from its box's top to the caret's middle.
fn caret_middle(build: fn(&S) -> El) -> f32 {
    let mut draft = TextEdit::new("words");
    draft.focused = true;
    let mut rt = Runtime::new(S { draft, build }, |s: &S, _: &mut rune::Cx<S>| col().padding(10.0).child((s.build)(s)),
        (300.0, 200.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let el = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("field")).unwrap();
    let caret = el.caret.expect("a focused field has a caret");
    caret[1] + caret[3] * 0.5 - el.rect[1]
}

fn close(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() <= 1.0, "{what}: {a} against {b}");
}

#[test]
fn a_one_line_field_taller_than_its_line_centres_it() {
    close(caret_middle(|s| field(s, "field").single_line().h(60.0)), 30.0, "in the middle of 60");
    close(caret_middle(|s| field(s, "field").single_line().h(60.0).py(20.0)), 30.0, "already centred by its padding");
    close(caret_middle(|s| field(s, "field").single_line().h(60.0).pt(30.0)), 45.0, "in the middle of what its padding leaves");
    close(caret_middle(|s| field(s, "field").single_line()), LINE * 0.5, "as tall as its line");
}

#[test]
fn a_field_of_many_lines_starts_at_its_top() {
    close(caret_middle(|s| field(s, "field").h(60.0)), LINE * 0.5, "the first line at the top");
}

#[test]
fn a_press_on_the_centred_words_puts_the_caret_there() {
    let mut rt = Runtime::new(S { draft: TextEdit::new("words"), build: |s| field(s, "field").single_line().h(60.0) },
        |s: &S, _: &mut rune::Cx<S>| col().padding(10.0).child((s.build)(s)),
        (300.0, 200.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt.pointer_down(11.0, 40.0);
    rt.pointer_up(11.0, 40.0);
    rt.frame(0.1);
    let caret = |rt: &Runtime<S>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("field")).unwrap().caret.unwrap();
    let start = caret(&rt);
    close(start[1] + start[3] * 0.5, 40.0, "drawn where it was pressed");
    rt.pointer_down(150.0, 40.0);
    rt.pointer_up(150.0, 40.0);
    rt.frame(0.2);
    assert!(caret(&rt)[0] > start[0] + 10.0, "past the last word");
}
