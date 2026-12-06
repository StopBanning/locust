use rune::{Env, Runtime, TextCase, TextStyle, row, text};

#[test]
fn a_sentence_case_receipt_sizes_its_drawn_words_and_keeps_its_authored_name() {
    let mut rt = Runtime::new((), |_, _| {
        let font = TextStyle::new(12.0, 500.0);
        row()
            .child(text("OWN COPIES").font(font).key("source").label("OWN COPIES").text_case(TextCase::Sentence))
            .child(text("Own copies").font(font).key("sentence"))
            .child(text("OWN COPIES").font(font).key("capitals"))
    }, (640.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let items = rt.elements();
    let by = |key: &str| items.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    assert_eq!(by("source").text.as_deref(), Some("OWN COPIES"));
    assert_eq!(by("source").label.as_deref(), Some("OWN COPIES"));
    assert!((by("source").rect[2] - by("sentence").rect[2]).abs() < 0.1);
    assert!((by("source").rect[2] - by("capitals").rect[2]).abs() > 1.0);
}
