//! A row chooses its first fitting plain text before paint, not by scheduling another frame.
use rune::{El, Env, Runtime, row, text};

const FULL: &str = "A long opening sentence with four fairly detailed phrases";
const MIDDLE: &str = "A shorter whole sentence";
const SHORT: &str = "In brief";

fn label(rt: &Runtime<()>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap()
}

fn view(_: &(), _: &mut rune::Cx<()>) -> El {
    row().key("fit-row").gap(6.0)
        .child(text(FULL).key("summary").first_line_that_fits(
            vec![MIDDLE.into(), SHORT.into()], Some(FULL.into())))
        .child(text("reserved").key("tail").shrink_weight(0.0))
}

#[test]
fn the_first_form_fits_after_fixed_siblings_and_the_whole_text_returns_on_widening() {
    for scale in [1.0, 2.0] {
        let mut rt = Runtime::new((), view, (720.0, 100.0), Env::new(true, scale));
        rt.frame(0.0);
        let full = label(&rt, "summary");
        let tail = label(&rt, "tail");
        assert_eq!(full.text.as_deref(), Some(FULL));
        assert_eq!(full.help, None, "already says the whole sentence");
        let reserved = tail.rect[2] + 6.0;
        let middle_room = (full.rect[2] * 0.7).max(170.0);
        assert!(middle_room < full.rect[2] - 2.0);
        rt.set_viewport((middle_room + reserved, 100.0), scale);
        rt.frame(0.0);
        let middle = label(&rt, "summary");
        assert_eq!(middle.text.as_deref(), Some(MIDDLE), "choose the first fitting form, not the shortest");
        assert_eq!(middle.help.as_deref(), Some(FULL), "the tooltip keeps the whole authored title");
        assert!(middle.rect[2] < middle_room - 2.0, "fit the box to the selected words");
        let trailing = label(&rt, "tail");
        assert!((trailing.rect[0] - middle.rect[0] - middle.rect[2] - 6.0).abs() < 0.7, "a fixed sibling follows the chosen form");
        assert_eq!(trailing.rect[2], tail.rect[2], "fitting never shrinks the fixed sibling");
        assert!(!rt.frame(0.0), "fitting schedules no extra frame");

        rt.set_viewport((95.0 + reserved, 100.0), scale);
        rt.frame(0.0);
        let short = label(&rt, "summary");
        assert_eq!(short.text.as_deref(), Some(SHORT));
        assert_eq!(short.help.as_deref(), Some(FULL));
        assert!(short.rect[2] < middle.rect[2] - 2.0);

        rt.set_viewport((720.0, 100.0), scale);
        rt.frame(0.0);
        let restored = label(&rt, "summary");
        assert_eq!(restored.text.as_deref(), Some(FULL), "widening starts from the authored text");
        assert_eq!(restored.help, None, "widening drops the now-unneeded tooltip");
        assert_eq!(restored.rect, full.rect);
    }
}

#[test]
fn when_none_fits_the_last_form_uses_normal_truncation_and_plain_labels_are_unchanged() {
    let mut rt = Runtime::new((), |_, _| {
        rune::col()
            .child(row().child(text(FULL).key("summary").first_line_that_fits(vec![MIDDLE.into(), SHORT.into()], Some(FULL.into()))))
            .child(row().child(text(SHORT).key("comparison").truncate()))
            .child(row().child(text(FULL).key("ordinary").truncate()))
    }, (21.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let fitted = label(&rt, "summary");
    assert_eq!(fitted.text.as_deref(), Some(SHORT), "use the last form when all are too wide");
    assert_eq!(fitted.help.as_deref(), Some(FULL));
    assert_eq!(fitted.rect[2..], label(&rt, "comparison").rect[2..], "same truncation box and one-line height");
    assert_eq!(label(&rt, "ordinary").text.as_deref(), Some(FULL));
    assert_eq!(label(&rt, "ordinary").help, None);
}
