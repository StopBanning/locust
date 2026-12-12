//! The eight cases of apps/desktop/src/renderer/src/a-thread-shows-local-pictures.test.tsx (af9822642).
//! The real activity/reply renderers ask the actual workspace image reader, instead of mocking AttachedImage.

use super::tests::{state_in_folder, tool};
use super::*;

thread_local! {
    static STEP_ITEMS: std::cell::RefCell<Vec<ledger::Item>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn step(s: State, items: Vec<ledger::Item>, width: f32) -> rune::Runtime<State> {
    STEP_ITEMS.with(|fixtures| *fixtures.borrow_mut() = items);
    let mut rt = rune::Runtime::new(
        s,
        |s, _| STEP_ITEMS.with(|items| crate::activity_drawers::activity_group_for_thread(
            &items.borrow(), &Palette::new(true), s, "conv", locust_core::steps_fold::GroupPosition::Ordinary, None,
        )),
        (width, 700.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn open(s: &mut State, id: &str) {
    s.activity_open.insert(format!("conv/group/{id}"), true);
}

fn picture<S: 'static>(rt: &rune::Runtime<S>, file: &str) -> bool {
    rt.elements().iter().any(|e| {
        e.key.as_deref() == Some(&format!("picture-image:{file}")) && e.role == "image"
    })
}

fn words<S: 'static>(rt: &rune::Runtime<S>) -> String {
    rt.elements().iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n")
}

#[test]
fn draws_an_image_under_each_runtime_read_row_while_keeping_its_name() {
    // case: draws an image under each runtime Read row while keeping its name
    // a-thread-shows-local-pictures.test.tsx:27–36; ActivityCard.tsx:1018.
    for read in ["Read", "read_file", "view_file", "readFile", "ReadToolCall"] {
        let (mut s, _folder) = state_in_folder();
        open(&mut s, "read");
        let rt = step(s, vec![tool("read", read, "chart.png")], 700.0);
        assert!(picture(&rt, "chart.png"), "the real step shows {read}'s picture");
        assert!(words(&rt).contains("chart.png · Read ·"), "{read}: {}", words(&rt));
    }
    for (tool_name, path) in [("Read", "notes.md"), ("Grep", "chart.png"), ("read_url", "chart.png")] {
        let (s, _folder) = state_in_folder();
        let rt = step(s, vec![tool("not-image-read", tool_name, path)], 700.0);
        assert!(!picture(&rt, path), "{tool_name} {path} cannot make a picture");
    }
}

#[test]
fn leaves_a_refused_read_row_exactly_as_it_was() {
    // case: leaves a refused read row exactly as it was
    // a-thread-shows-local-pictures.test.tsx:37–43.
    let (mut s, _folder) = state_in_folder();
    open(&mut s, "read");
    let rt = step(s, vec![tool("read", "Read", "refused.png")], 700.0);
    assert!(words(&rt).contains("refused.png · Read ·"), "a refused read still names its file and verb");
    assert!(!picture(&rt, "refused.png"));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("conv/pictures")), "no empty strip");
}

#[test]
fn draws_a_thumbnail_below_a_changed_image_file_including_a_disk_observation() {
    // case: draws a thumbnail below a changed image file, including a disk observation
    // a-thread-shows-local-pictures.test.tsx:44–50.
    for observed in [false, true] {
        let (mut s, folder) = state_in_folder();
        std::fs::copy(folder.0.join("chart.png"), folder.0.join("red.png")).unwrap();
        open(&mut s, "write");
        let mut item = tool("write", if observed { "observed_edit" } else { "Write" }, "red.png");
        if let ledger::Item::Tool { detail, .. } = &mut item {
            detail.observed_edit = observed;
            if observed {
                detail.runtime_status = "changed on disk".into();
            }
        }
        let mut rt = step(s, vec![item], 700.0);
        assert!(picture(&rt, "red.png"), "both a write and an observed edit show the thumbnail");
        if observed {
            assert!(words(&rt).contains("changed · seen on disk"));
            let (x, y) = rt.find("conv/seen/red.png/view").expect("the observed file has its own Open button");
            assert!(rt.elements().iter().any(|e| e.role == "button" && e.label.as_deref() == Some("Open red.png")));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.1);
            assert_eq!(rt.state.file_view.as_ref().unwrap().0.path, "red.png");
        }
    }
}

fn reply(s: State, body: &str) -> rune::Runtime<(State, String)> {
    let mut rt = rune::Runtime::new(
        (s, body.to_owned()),
        |(s, body), _| crate::reply_actions::reply_in_thread(s, body, false, false, &Palette::new(true)),
        (700.0, 500.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

#[test]
fn draws_a_local_markdown_image_and_uses_its_alt_text_as_the_caption() {
    // case: draws a local Markdown image and uses its alt text as the caption
    // a-thread-shows-local-pictures.test.tsx:51–57; ThreadItems.tsx AgentText.
    let (s, _folder) = state_in_folder();
    let rt = reply(s, "The result: ![Revenue chart](chart.png)");
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.key.as_deref() == Some("picture-image:chart.png")
        && e.role == "image" && e.label.as_deref() == Some("Revenue chart")), "Markdown routes the authorized image and its alt text");
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("Revenue chart")), "the Markdown picture carries its visible caption");
    assert!(!words(&rt).contains("!["));
    assert!(words(&rt).contains("The result:"));
}

#[test]
fn draws_an_image_under_a_parsed_changed_file_row_but_never_a_deleted_file() {
    // case: draws an image under a parsed changed-file row but never a deleted file
    // a-thread-shows-local-pictures.test.tsx:58–63; ActivityCard.tsx:1016.
    for deleted in [false, true] {
        let (mut s, folder) = state_in_folder();
        // Intentionally present even in the deletion fixture: the patch, never a disk miss, must suppress it.
        std::fs::copy(folder.0.join("chart.png"), folder.0.join("red.png")).unwrap();
        open(&mut s, "patch");
        let (old, new, a, b, sign) = if deleted { ("a/red.png", "/dev/null", "1", "0,0", "-") }
            else { ("/dev/null", "b/red.png", "0,0", "1", "+") };
        let mut item = tool("patch", "Write", "red.png");
        if let ledger::Item::Tool { detail, .. } = &mut item {
            detail.patch = Some(locust_core::activity_entries::Patch {
                text: format!("diff --git a/red.png b/red.png\n--- {old}\n+++ {new}\n@@ -{a} +{b} @@\n{sign}image\n"),
                added: usize::from(!deleted), removed: usize::from(deleted), truncated: false,
            });
        }
        let rt = step(s, vec![item], 700.0);
        assert_eq!(picture(&rt, "red.png"), !deleted, "the parsed file status, not disk presence, decides the thumbnail (deleted={deleted})");
    }
}

#[test]
fn draws_no_outside_network_svg_or_refused_markdown_image() {
    // case: draws no outside, network, SVG or refused Markdown image
    // a-thread-shows-local-pictures.test.tsx:64–69.
    let (mut s, folder) = state_in_folder();
    let workspace = folder.0.join("work");
    std::fs::create_dir(&workspace).unwrap();
    s.teammates[0].folder = Some(workspace.to_string_lossy().into_owned());
    std::fs::copy(folder.0.join("chart.png"), folder.0.join("private.png")).unwrap();
    std::fs::copy(folder.0.join("chart.png"), workspace.join("chart.png")).unwrap();
    std::fs::copy(folder.0.join("chart.png"), workspace.join("x.svg")).unwrap();
    std::fs::write(workspace.join("refused.png"), b"this is not a decodable picture").unwrap();
    let rt = reply(s, concat!(
        "Before ![chart](../private.png) after.\n\n",
        "Before ![chart](https://example.com/graph.png) after.\n\n",
        "Before ![chart](x.svg) after.\n\n",
        "Before ![chart](refused.png) after.\n\n",
        "`![literal](chart.png)`"
    ));
    assert!(!rt.elements().iter().any(|e| e.role == "image"), "no image escaped the workspace/format/decode filter, even in a mixed reply");
    assert!(words(&rt).contains("![literal](chart.png)"), "a code span keeps its original words");
}

#[test]
fn keeps_image_reads_out_of_a_folded_run_of_plain_tool_names() {
    // case: keeps image reads out of a folded run of plain tool names
    // a-thread-shows-local-pictures.test.tsx:70–73.
    let (mut s, _folder) = state_in_folder();
    open(&mut s, "picture");
    let rt = step(s, vec![tool("picture", "Read", "chart.png"), tool("plain", "Read", "notes.md")], 700.0);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("conv/folded/"))),
        "an image read cannot merge with an adjacent ordinary read");
    assert!(picture(&rt, "chart.png"));
    assert!(words(&rt).contains("chart.png · Read ·"));
}

#[test]
fn bounds_the_picture_to_the_column_width_and_320_pixels_without_cropping() {
    // case: bounds the picture to the column width and 320 pixels without cropping
    // a-thread-shows-local-pictures.test.tsx:74–80; shell.css:23404.
    for (width, source, width_limited) in [(200.0, (440, 220), true), (700.0, (220, 440), false)] {
        let (s, folder) = state_in_folder();
        let (w, h) = source;
        rune::render::write_png(&folder.0.join("big.png"), w, h, &vec![255; (w * h * 4) as usize]).unwrap();
        let rt = step(s, vec![tool("picture", "Read", "big.png")], width);
        let elements = rt.elements();
        let image = elements.iter().find(|e| e.key.as_deref() == Some("picture-image:big.png")).expect("the large local picture");
        let column = elements.iter().find(|e| e.key.as_deref() == Some("conv/pictures")).expect("the thread picture column");
        let cw = column.target[2];
        let fitted = if width_limited {
            assert!(cw > 100.0 && cw < w as f32, "the measured column is narrower than its source image");
            (cw, cw / 2.0)
        } else {
            assert!(cw >= 160.0, "the portrait is constrained by height, not width");
            (160.0, 320.0)
        };
        assert_eq!((image.target[2], image.target[3]), fitted, "the drawn image fits the real column at its original ratio");
        let button = &elements[image.parent.expect("the image has its named button")];
        assert_eq!(image.target, button.target, "the whole picture and its press target fit the same bounds");
    }
}
