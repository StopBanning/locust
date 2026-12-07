//! A code block whose language is a file path (Colin's ask 41, 6 Dec). Electron at 3f8b2e0b2 draws every closed code
//! block the same way, whatever its language says (ThreadItems.tsx:447-451): the language as the block's label
//! (`.lc-code__lang`, shell.css:16284-16303: in the block's top right corner, upper case, muted), the code under it,
//! and nothing else. The Rust thread added a green control under the block naming the path.
use super::*;

const BLOCK: &str = "Here is the change:\n\n```src/receipt.ts\nexport const total = 1\n```\n";

fn drawn(text: &str) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    let body = text.to_owned();
    let mut rt = rune::Runtime::new(
        (s, body),
        |(s, body), _| reply_markdown_for_tests(s, body, &Palette::new(true)),
        (700.0, 1200.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

#[test]
fn a_path_named_code_block_carries_its_path_as_the_blocks_label_and_nothing_under_it() {
    let shown = drawn(BLOCK);
    let code = shown.iter().find(|e| e.role == "code").expect("the code block");
    let label = shown.iter().find(|e| e.text.as_deref() == Some("SRC/RECEIPT.TS")).expect("the language label");
    // In the block, at its top right (shell.css:16284-16290, `position: absolute; top; right`).
    assert!(label.rect[1] >= code.rect[1] && label.rect[1] + label.rect[3] <= code.rect[1] + code.rect[3] / 2.0 + 12.0);
    assert!(label.rect[0] > code.rect[0] + code.rect[2] / 2.0);
    // No second naming of the path anywhere, pressable or not.
    assert!(!shown.iter().any(|e| e.text.as_deref() == Some("src/receipt.ts")), "a path control beside the block");
}


// ThreadItems.tsx:462-466: one `<pre class="lc-code">` for every closed block, whatever its language says, so a block
// named by a path is drawn exactly as a block named `ts` is: the same parts, nothing added beside or under it.
#[test]
fn a_path_named_code_block_is_drawn_with_the_same_parts_as_any_named_code_block() {
    let path = drawn(BLOCK);
    let ts = drawn(&BLOCK.replace("```src/receipt.ts", "```ts"));
    let kinds = |shown: &[rune::ElementInfo]| -> Vec<(&'static str, bool)> {
        shown.iter().map(|e| (e.role, e.text.is_some())).collect()
    };
    assert_eq!(kinds(&path), kinds(&ts));
}

// A path with a line (`file_target` reads `path:line`) is still only the block's label (ThreadItems.tsx:463).
#[test]
fn a_path_and_line_named_code_block_carries_it_only_as_the_blocks_label() {
    let shown = drawn(&BLOCK.replace("```src/receipt.ts", "```src/receipt.ts:12"));
    assert!(shown.iter().any(|e| e.text.as_deref() == Some("SRC/RECEIPT.TS:12")), "the language label");
    assert!(!shown.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("receipt.ts"))), "nothing else names the file");
}

// Invisible to the suite: run alone with LOCUST_CODE_PATH_REVIEW=<folder> to write the scenes' pictures, dark and light.
#[test]
fn render_code_path_for_review() {
    let Some(path) = std::env::var_os("LOCUST_CODE_PATH_REVIEW") else { return };
    let dir = std::path::PathBuf::from(path);
    const SCENES: &[(&str, fn(&mut State))] = &[
        ("thread-code-path", crate::scenes::thread_code_path_scene),
        ("thread-code-path-light", crate::scenes::thread_code_path_light_scene),
    ];
    for (name, _) in SCENES {
        crate::picture_render(SCENES, vec!["--scene".into(), (*name).into(),
            "--snap".into(), dir.join(format!("{name}.png")).to_string_lossy().into_owned(), "--at".into(), "2".into(), "--scale".into(), "1".into()]);
    }
}
