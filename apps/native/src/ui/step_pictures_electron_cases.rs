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
        let (mut s, folder) = state_in_folder();
        open(&mut s, "picture");
        let (w, h) = source;
        rune::render::write_png(&folder.0.join("big.png"), w, h, &vec![255; (w * h * 4) as usize]).unwrap();
        let rt = step(s, vec![tool("picture", "Read", "big.png")], width);
        let elements = rt.elements();
        let image = elements.iter().find(|e| e.key.as_deref() == Some("picture-image:big.png")).expect("the large local picture");
        let column = elements.iter().find(|e| e.key.as_deref() == Some("activity-picture:big.png")).expect("the thread picture row");
        // shell.css:23423–23425: remove the 14px icon and the three space-5 margins.
        let cw = column.target[2] - (space(5) * 3.0 + 14.0);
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

const THREAD_IMAGE_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const THREAD_IMAGE_TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn image_rule(rule: &str) -> &'static str {
    THREAD_IMAGE_CSS.split_once(rule).unwrap().1.split_once('}').unwrap().0
}

fn css_prop<'a>(css: &'a str, property: &str) -> &'a str {
    css.split(';').filter_map(|declaration| declaration.trim().split_once(':'))
        .find_map(|(name, value)| (name.trim() == property).then(|| value.trim()))
        .unwrap_or_else(|| panic!("no {property} in {css}"))
}

fn px(value: &str) -> f32 {
    value.strip_suffix("px").unwrap().parse().unwrap()
}

fn space(level: usize) -> f32 {
    let token = format!("--lc-space-{level}: ");
    px(THREAD_IMAGE_TOKENS.split_once(&token).unwrap().1.split_once(';').unwrap().0)
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.8, "{actual} vs {expected}");
}

fn node<T: 'static>(rt: &rune::Runtime<T>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

// Electron ActivityCard.tsx:550–555,1016–1018. Closing the group removes all its pictures.
#[test]
fn threadimage_activity_shows_only_while_the_enclosing_disclosure_is_open() {
    let (s, _folder) = state_in_folder();
    let mut rt = step(s, vec![tool("read", "Read", "chart.png")], 700.0);
    assert!(!picture(&rt, "chart.png"), "folded steps draw only the summary");
    let (x, y) = rt.find("fold/conv/group/read").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
    assert!(picture(&rt, "chart.png"), "the expanded file row has its thumbnail");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
    assert!(!picture(&rt, "chart.png"), "refolding removes the thumbnail");
}

// ActivityCard.tsx:1016–1024: one per shown entry, including two reads of one path.
// shell.css:23423–23425: each picture sits under the row's name, not two per summary strip.
#[test]
fn threadimage_activity_puts_each_read_in_order_without_a_second_picture_cap() {
    let (mut s, _folder) = state_in_folder();
    open(&mut s, "first");
    let rt = step(s, (0..8).map(|n| {
        tool(if n == 0 { "first" } else { ["r1", "r2", "r3", "r4", "r5", "r6", "r7"][n - 1] },
            "Read", if n == 5 { "after.png" } else { "chart.png" })
    }).collect(), 700.0);
    let pics: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "image").collect();
    assert_eq!(pics.iter().map(|e| e.label.as_deref().unwrap()).collect::<Vec<_>>(),
        ["chart.png", "chart.png", "chart.png", "chart.png", "chart.png", "after.png", "chart.png", "chart.png"]);
    assert!(pics.windows(2).all(|pair| pair[1].target[1] > pair[0].target[1] + pair[0].target[3]),
        "the pictures belong to successive rows");
    let elements = rt.elements();
    let strip = &elements[elements[pics[0].parent.unwrap()].parent.unwrap()];
    near(pics[0].target[0] - strip.target[0], space(5) * 2.0 + 14.0); // shell.css:23424 uses the 14px icon
    near(pics[0].target[1] - strip.target[1], space(1));
    near(strip.target[3] - pics[0].target[3], space(1) + space(4));
    assert_eq!(css_prop(image_rule(":is(.lc-filerow, .lc-filerow__line) + .lc-threadimage {"), "margin"),
        "2px var(--lc-space-5) var(--lc-space-4) calc(var(--lc-space-5) * 2 + 14px)");
}

// ActivityCard.tsx:651–660,1016 and shell.css:23401,23423–23425: an open file diff comes first,
// and the adjacent-file-row inset applies only while the diff isn't between the filename and picture.
#[test]
fn threadimage_open_file_preview_precedes_its_picture_without_the_filename_inset() {
    let (mut s, folder) = state_in_folder();
    std::fs::copy(folder.0.join("chart.png"), folder.0.join("edited.png")).unwrap();
    let mut item = tool("patch", "Write", "edited.png");
    if let ledger::Item::Tool { detail, .. } = &mut item {
        detail.patch = Some(locust_core::activity_entries::Patch {
            text: "diff --git a/edited.png b/edited.png
--- a/edited.png
+++ b/edited.png
@@ -1 +1 @@
-old
+new
".into(),
            added: 1, removed: 1, truncated: false,
        });
    }
    open(&mut s, "patch");
    s.activity_open.insert("conv/patch/file/0".into(), false);
    let mut rt = step(s, vec![item], 700.0);
    let row = node(&rt, "activity-picture:edited.png");
    let image = node(&rt, "picture-image:edited.png");
    near(image.target[0] - row.target[0], space(5) * 2.0 + 14.0);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("diff-view")));
    let (x, y) = rt.find("fold/conv/patch/file/0").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    let diff = node(&rt, "diff-view");
    let row = node(&rt, "activity-picture:edited.png");
    let image = node(&rt, "picture-image:edited.png");
    assert!(image.target[1] > diff.target[1] + diff.target[3], "the picture follows the open file preview");
    near(image.target[0], row.target[0]);
    near(image.target[1] - row.target[1], space(4));
}

// ThreadItems.tsx:279–289 and shell.css:23401–23405: one wide picture may use the whole reply width.
#[test]
fn threadimage_reply_uses_the_real_column_and_the_css_height_limit() {
    let (s, folder) = state_in_folder();
    ::image::RgbaImage::from_pixel(960, 300, ::image::Rgba([200, 35, 60, 255])).save(folder.0.join("wide.png")).unwrap();
    let rt = reply(s, "![Wide render](wide.png)");
    let image = node(&rt, "picture-image:wide.png");
    let button = node(&rt, "picture:wide.png");
    assert_eq!(image.target, button.target);
    assert!(image.target[2] >= 680.0 && image.target[2] <= 700.0, "a 700-point thread can use its full measured column: {:?}", image.target);
    near(image.target[3], image.target[2] * 300.0 / 960.0);
    let caption = node(&rt, "picture-caption");
    near(caption.target[1] - (image.target[1] + image.target[3]),
        px(css_prop(image_rule(".lc-threadimage__caption {"), "margin-top")));
}

// ThreadImage.tsx:10–14, shell.css:23403–23405: a transparent button with a rounded image.
// The only authored pointer state is cursor:pointer; hover/press don't restyle it.
#[test]
fn threadimage_open_button_has_no_card_chrome_and_uses_the_same_shell_on_hover_and_press() {
    for dark in [true, false] {
        let (s, _folder) = state_in_folder();
        let mut rt = rune::Runtime::new(
            s, |s, cx| crate::reply_actions::reply_in_thread(s, "![Chart](chart.png)", false, false, &Palette::new(cx.system_dark())),
            (700.0, 400.0), rune::Env::new(dark, 1.0),
        );
        let css = image_rule(".lc-threadimage__open {");
        assert_eq!(css_prop(css, "border"), "0");
        assert_eq!(css_prop(css, "background"), "none");
        assert_eq!(css_prop(css, "cursor"), "pointer");
        rt.frame(0.0);
        let image = node(&rt, "picture-image:chart.png");
        near(image.radius, px(css_prop(image_rule(".lc-threadimage__picture {"), "border-radius")));
        let (x, y) = rt.find("picture:chart.png").unwrap();
        let button = |rt: &rune::Runtime<State>| {
            let button = node(rt, "picture:chart.png");
            near(button.border_width, 0.0);
            assert_eq!(button.fill.a, 0.0);
            assert_eq!(rt.painted_fill("picture:chart.png"), Some(Color::TRANSPARENT),
                "shell.css:23403 does not paint a background, including the composited hover and press");
            assert!(button.focusable);
            assert_eq!(button.label.as_deref(), Some("Open chart.png"));
            assert_eq!(button.help.as_deref(), Some("chart.png"));
        };
        button(&rt);
        rt.pointer_move(x, y);
        rt.frame(0.1);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
        button(&rt);
        rt.pointer_down(x, y);
        // Hold long enough to see paint even if a press colour is introduced with its easing.
        for _ in 0..4 { rt.frame(0.05); }
        button(&rt);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        assert_eq!(rt.state.file_view.as_ref().unwrap().0.path, "chart.png");
    }
}

// tokens.css:1006–1023: the picture button gets the shared keyboard ring, not after a pointer press.
#[test]
fn threadimage_keyboard_focus_draws_the_shared_two_point_ring_and_pointer_focus_does_not() {
    for dark in [true, false] {
        let (s, _folder) = state_in_folder();
        let mut rt = rune::Runtime::new(
            s, |s, cx| {
                cx.focus_on_activation_keys();
                crate::reply_actions::reply_in_thread(s, "![Chart](chart.png)", false, false, &Palette::new(cx.system_dark()))
            },
            (700.0, 400.0), rune::Env::new(dark, 1.0),
        );
        rt.set_tab_visits_controls(true);
        rt.frame(0.0);
        let focus_rule = THREAD_IMAGE_TOKENS.split_once(".lc-focusable:focus-visible,").unwrap().1
            .split_once('{').unwrap().1.split_once('}').unwrap().0;
        let outline = css_prop(focus_rule, "outline");
        let width = px(outline.split_ascii_whitespace().next().unwrap());
        let offset = px(css_prop(focus_rule, "outline-offset"));
        assert!(outline.ends_with("var(--lc-focus-ring)"));
        let ink = crate::look::controls::Look::new(dark).c("focus-ring").premul(1.0);
        let ring = |rt: &rune::Runtime<State>| rt.instances.iter().find(|i| i.border == ink && i.params[0] == width).map(|i| i.rect);
        assert!(ring(&rt).is_none());
        rt.key(rune::Key::Tab.into());
        rt.frame(0.1);
        let button = node(&rt, "picture:chart.png");
        assert!(button.focus_visible);
        let r = ring(&rt).expect("the keyboard-focus button paints the Electron ring");
        near(r[0], button.rect[0].round() - width - offset);
        near(r[1], button.rect[1].round() - width - offset);
        near(r[2], button.rect[2].round() + 2.0 * (width + offset));
        let (x, y) = rt.find("picture:chart.png").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        assert!(ring(&rt).is_none(), "pointer activation leaves no ring");
    }
}

// ThreadImage.tsx:11–14: a render without onOpenFile has no button, and a defined empty caption is still mounted.
#[test]
fn threadimage_passive_picture_keeps_its_alt_without_inventing_an_open_button() {
    let (s, _folder) = state_in_folder();
    let mut rt = rune::Runtime::new(
        s, |s, _| crate::reply_actions::reply_with_copy(s, "![](chart.png)", false, false, &Palette::new(true)),
        (700.0, 400.0), rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let picture = node(&rt, "picture:chart.png");
    assert_ne!(picture.role, "button");
    assert!(!picture.focusable && picture.help.is_none());
    let image = node(&rt, "picture-image:chart.png");
    assert_eq!(image.label.as_deref(), Some(""));
    node(&rt, "picture-caption");
}

// Thread.tsx:331 supplies its own workspacePath; AttachedImage.tsx:37–52 keys the read by folder and path.
#[test]
fn threadimage_uses_the_active_workroom_folder_and_drops_its_previous_folder_answer() {
    let (mut s, folder) = state_in_folder();
    let first = folder.0.join("one");
    let second = folder.0.join("two");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    std::fs::copy(folder.0.join("chart.png"), first.join("chart.png")).unwrap();
    s.teammates[0].folder = None;
    s.home.folder_path = Some(first.to_string_lossy().into_owned());
    let mut rt = reply(s, "![A chart](chart.png)");
    assert!(picture(&rt, "chart.png"), "the workroom folder is used even without a teammate folder");
    rt.update(|(s, _), _| s.home.folder_path = Some(second.to_string_lossy().into_owned()));
    rt.frame(1.0);
    assert!(!picture(&rt, "chart.png"), "the previous folder's result cannot paint in the new folder");
    assert!(!rt.state.0.thread_pictures.borrow().contains_key(&(first.clone(), "chart.png".into())));
    rt.update(|(s, _), _| s.home.folder_path = Some(first.to_string_lossy().into_owned()));
    rt.frame(1.0);
    assert!(picture(&rt, "chart.png"));
}

// ActivityCard.tsx:1017–1018 and missionView.ts:557: the host doesn't ask for an image if this tool never ran.
#[test]
fn threadimage_failed_refused_and_declined_tool_rows_do_not_draw_existing_pictures() {
    for (name, status, runtime_status) in [
        ("Read", ledger::Status::Failed, ""),
        ("read_file", ledger::Status::Done, "declined"),
        ("write_file", ledger::Status::Done, "refused"),
    ] {
        let (mut s, _folder) = state_in_folder();
        open(&mut s, "read");
        let mut item = tool("read", name, "chart.png");
        if let ledger::Item::Tool { status: at, detail, .. } = &mut item {
            *at = status;
            detail.runtime_status = runtime_status.into();
        }
        let rt = step(s, vec![item], 700.0);
        assert!(!picture(&rt, "chart.png"), "the {name} {runtime_status:?} row cannot use an unrelated on-disk picture");
        assert!(words(&rt).contains("chart.png"), "the refusal keeps the existing row's own words");
    }
}

// Thread.tsx:331: the conversation supplies the folder even when the teammate is now working elsewhere.
#[test]
fn threadimage_uses_the_conversations_recorded_folder_not_its_teammates_new_folder() {
    let (mut s, folder) = state_in_folder();
    let other = folder.0.join("different");
    std::fs::create_dir_all(&other).unwrap();
    let store = crate::store::Store::new(folder.0.join("native"), folder.0.join("electron")).unwrap();
    let known = locust_core::folders::use_folder(&store, &folder.0, "2026-12-16T00:00:00Z").unwrap();
    s.teammates[0].folder = Some(other.to_string_lossy().into_owned());
    let header = s.teammates[0].clone();
    s.data = Some(store);
    s.ledger = Some(LedgerPane {
        cold_tip: None, header,
        conversation: Conversation { conversation_id: Some("m_job155_picture".into()), turns: Vec::new() },
        items: Vec::new(), dir: folder.0.clone(), worker: None, due: 0.0, loading: false,
        after_tip: None, after_tip_deadline: None, backoff: 0.0,
        snapshot: ledger::Snapshot {
            turn_metas: vec![ledger::Metadata { mission_id: "m_job155_picture".into(), workspace_id: Some(known.id), ..Default::default() }],
            ..Default::default()
        },
    });
    let rt = reply(s, "![A chart](chart.png)");
    assert!(picture(&rt, "chart.png"));
    assert!(rt.state.0.thread_pictures.borrow().get(&(folder.0.clone(), "chart.png".into())).is_some_and(Option::is_some));
    assert!(!rt.state.0.thread_pictures.borrow().contains_key(&(other, "chart.png".into())));
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Job 155 fixture capture; set LOCUST_JOB155_IMAGE_PNG and LOCUST_JOB155_IMAGE_FIXTURE"]
fn render_job155_threadimage() {
    let Ok(out) = std::env::var("LOCUST_JOB155_IMAGE_PNG") else { return };
    let fixture = std::path::PathBuf::from(std::env::var("LOCUST_JOB155_IMAGE_FIXTURE").unwrap());
    let mode = std::env::var("LOCUST_JOB155_IMAGE_MODE").unwrap_or_else(|_| "reply".into());
    let theme = std::env::var("LOCUST_JOB155_THEME").unwrap_or_else(|_| "dark".into());
    let app = rune::App::new(rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("ThreadImage", (800.0, 540.0), || {
            let (s, folder) = state_in_folder();
            (s, folder, String::new())
        }, |(s, _, mode), cx| {
            cx.focus_on_activation_keys();
            let p = Palette::new(cx.system_dark());
            let body = match mode.as_str() {
                "plain" => crate::step_pictures::activity_picture(s, "study.png", &p).unwrap_or_else(col),
                "activity-file-open" | "activity-file-closed" => {
                    let mut item = tool("patch", "Write", "study.png");
                    if let ledger::Item::Tool { detail, .. } = &mut item {
                        detail.patch = Some(locust_core::activity_entries::Patch {
                            text: "diff --git a/study.png b/study.png\n--- a/study.png\n+++ b/study.png\n@@ -1 +1 @@\n-old\n+new\n".into(),
                            added: 1, removed: 1, truncated: false,
                        });
                    }
                    crate::activity_drawers::activity_group_for_thread(
                        &[item], &p, s, "conv", locust_core::steps_fold::GroupPosition::Ordinary, None,
                    )
                }
                "activity-open" | "activity-closed" => crate::activity_drawers::activity_group_for_thread(
                    &[tool("read", "Read", "study.png")], &p, s, "conv",
                    locust_core::steps_fold::GroupPosition::Ordinary, None,
                ),
                "passive" => crate::reply_actions::reply_with_copy(s, "![Study](study.png)", false, false, &p),
                "refused" => crate::reply_actions::reply_in_thread(s, "![Study](missing.png)", false, false, &p),
                "empty" => crate::reply_actions::reply_in_thread(s, "![](study.png)", false, false, &p),
                _ => crate::reply_actions::reply_in_thread(s, "![Study](study.png)", false, false, &p),
            };
            // The actual main window draws the opaque theme bg-window behind its transparent non-glass pane.
            // Reuse that entry point rather than painting a gallery or bg-app background.
            crate::window_glass::window_ground(
                col().w_full().h_full().px(96.0).pt(68.0).child(col().w_full().fill(crate::window_glass::pane_ground(s, &p)).child(body)),
                s, &p,
            )
        })
    }).init(move || {
        let (mut s, folder) = state_in_folder();
        std::fs::copy(&fixture, folder.0.join("study.png")).unwrap();
        if mode == "activity-open" { open(&mut s, "read"); }
        if mode.starts_with("activity-file-") {
            open(&mut s, "patch");
            s.activity_open.insert("conv/patch/file/0".into(), mode == "activity-file-open");
        }
        (s, folder, mode.clone())
    }).tab_visits_controls(true).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let mut args = vec!["--snap", &out, "--at", "0.4", "--scale", "1", "--theme", &theme];
    let script = std::env::var("LOCUST_JOB155_IMAGE_SCRIPT").ok();
    if let Some(script) = &script { args.extend(["--script", script]); }
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
}
