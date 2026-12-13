//! ThreadItems.tsx:282–290: an inline code span can receive context clicks without becoming a link.
use rune::{El, Env, Runtime};
use rune_kit::markdown::{Markdown, MarkdownStyle};

fn view(_: &Vec<String>, _: &mut rune::Cx<Vec<String>>) -> El {
    Markdown::new("`tool`\n\n`src/lib.rs`\n\nsrc/lib.rs")
        .selectable(true)
        .on_inline_code_secondary(|code| code.contains('/').then(|| code.to_owned()),
            |state: &mut Vec<String>, path, _point, _| state.push(path.into()))
        .render(&MarkdownStyle::neutral(false))
}

#[test]
fn only_opted_in_inline_code_glyphs_get_secondary_presses_without_a_link() {
    let mut rt = Runtime::new(Vec::new(), view, (400.0, 260.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let tree = rt.elements();
    assert!(tree.iter().all(|e| e.role != "link"), "a context-only span is not a tab stop or link");
    let points: Vec<_> = tree.iter().filter_map(|e| {
        matches!(e.text.as_deref().map(str::trim), Some("tool" | "src/lib.rs")).then_some((e.rect[0] + 20.0, e.rect[1] + e.rect[3] / 2.0))
    }).collect();
    assert_eq!(points.len(), 3);
    let (x, y) = points[1];
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.is_empty(), "primary input stays text input");
    for index in [0, 2, 1] {
        let (x, y) = points[index];
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.016);
        if index != 1 { assert!(rt.state.is_empty(), "plain prose and unmapped code stay ordinary text"); }
    }
    assert_eq!(rt.state, ["src/lib.rs"], "only the opted-in span receives its exact text");
}
