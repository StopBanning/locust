//! A diagram in a reply is one framed card (ReplyDiagram.tsx:54-84, shell.css:23131-23228): the two tabs in their track
//! and the kind at the right of one bar, then the drawing or its text. Seen 23 Dec in the light theme: the tabs were two
//! loose buttons, the kind sat higher than them, and the drawing was a card of its own below.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// `prop` in the rule written exactly `selector {`.
fn css(selector: &str, prop: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let rest = &SHELL_CSS[SHELL_CSS.find(&head).unwrap_or_else(|| panic!("no {selector}")) + head.len()..];
    rest[..rest.find('}').unwrap()].split(';').map(str::trim)
        .find_map(|d| d.strip_prefix(prop).and_then(|v| v.strip_prefix(':'))).map(str::trim)
        .unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn px(value: &str) -> Vec<f32> {
    value.split_whitespace().map(|v| v.trim_end_matches("px").parse().unwrap()).collect()
}

fn draw(dark: bool) -> Runtime<State> {
    let mut rt = Runtime::new(
        State { appearance: Some(dark), ..State::default() },
        |s, _| reply_markdown_for_tests(s, "Before.\n\n```mermaid\ngraph LR\n  A[Push] --> B[Tests]\n```\n\nAfter.", &Palette::new(s.appearance == Some(true))),
        (760.0, 900.0),
        Env::new(dark, 1.0),
    );
    rt.frame(0.0);
    rt.frame(1.0);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn close(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} is not {b}");
}

fn right(r: [f32; 4]) -> f32 { r[0] + r[2] }
fn middle(r: [f32; 4]) -> f32 { r[1] + r[3] / 2.0 }

#[test]
fn a_diagram_is_one_card_with_its_tabs_and_its_kind_in_one_bar() {
    for dark in [true, false] {
        let rt = draw(dark);
        let l = crate::look::controls::Look::of(&Palette::new(dark));
        let frame = info(&rt, "diagram-0");
        assert_eq!((frame.fill, frame.border, frame.border_width), (l.c("bg-raised"), l.c("border-card"), 1.0));
        assert_eq!(frame.radius, l.t.px("radius-card"));

        let [top, end, _, start] = px(css(".lc-replypage__bar", "padding"))[..] else { panic!() };
        let (track, bar, kind) = (info(&rt, "diagram-0/tabs"), info(&rt, "diagram-0/bar"), info(&rt, "diagram-0/kind"));
        close(track.rect[0], frame.rect[0] + 1.0 + start, "the track starts inside the bar's padding");
        close(track.rect[1], frame.rect[1] + 1.0 + top, "and below the frame's edge");
        assert_eq!((track.fill, track.radius), (l.c("bg-field"), px(css(".lc-replypage__tabs", "border-radius"))[0]));
        close(right(kind.rect), right(frame.rect) - 1.0 - end, "the kind is at the bar's right end (margin-left: auto)");
        close(middle(kind.rect), middle(track.rect), "on one line with the tabs (align-items: center)");
        assert_eq!((bar.border, bar.border_width), (l.c("border-card"), 1.0), "a hairline under the bar");

        let [down, across] = px(css(".lc-replypage__tab,\n.lc-replypage__action", "padding"))[..] else { panic!() };
        let (chosen, other) = (info(&rt, "diagram-0/tab-diagram"), info(&rt, "diagram-0/tab-code"));
        assert_eq!((chosen.fill, chosen.radius), (l.c("bg-control"), 6.0));
        assert_eq!(other.fill.a, 0.0, "the other tab is bare");
        close(other.rect[0] - right(chosen.rect), px(css(".lc-replypage__tabs", "gap"))[0], "the tabs' gap");
        let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Diagram")).unwrap();
        close(words.rect[0] - chosen.rect[0], across, "beside a tab's words");
        close(words.rect[1] - chosen.rect[1], down, "above a tab's words");
    }
}

#[test]
fn a_diagrams_text_stands_in_the_same_card_in_the_code_blocks_type() {
    let mut rt = draw(false);
    let before = info(&rt, "diagram-0").rect;
    let (x, y) = rt.find("diagram-0/tab-code").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(1.0);
    let l = crate::look::controls::Look::of(&Palette::new(false));
    let (frame, code) = (info(&rt, "diagram-0"), info(&rt, "diagram-0/code"));
    close(frame.rect[2], before[2], "the card keeps its width");
    close(code.rect[0], frame.rect[0] + 1.0, "the text runs to the card's edge");
    close(right(code.rect), right(frame.rect) - 1.0, "on both sides");
    assert_eq!(code.fill, l.c("diff-surface"));
    let els = rt.elements();
    let source = els.iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains("A[Push] --> B[Tests]"))).expect("the text");
    // Two lines of `.lc-code`'s 11.5 at 1.6, unwrapped, 12 and 10 inside the card.
    close(source.rect[3], 2.0 * type_::REPLY_CODE.line_height, "two lines of a code block's type");
    close(source.rect[0], code.rect[0] + 12.0, "12 beside the text");
    close(source.rect[1], code.rect[1] + 10.0, "10 above it");
    assert!(els.iter().any(|e| e.text.as_deref() == Some("MERMAID")), "named in the corner");
}
