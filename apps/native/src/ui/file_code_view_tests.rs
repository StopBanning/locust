//! The viewer's code view (file_code_view.rs): Electron's token colours, a dim number per line in its own gutter, long
//! lines wrapped under themselves with no number on the wrapped part, the language chip and Copy.
use super::*;
use crate::reply_actions::FileTarget;

fn viewer(path: &str, body: &str, dark: bool) -> rune::Runtime<State> {
    viewer_at(path, body, dark, 0, 0)
}

fn viewer_at(path: &str, body: &str, dark: bool, start: usize, end: usize) -> rune::Runtime<State> {
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: Some("/work".into()) });
    s.conversations.insert("tm".into(), Default::default());
    s.file_view = Some((FileTarget { path: path.into(), start, end }, Ok(body.into())));
    let view: fn(&State, &mut rune::Cx<State>) -> El = if dark {
        |s, _| crate::reply_actions::viewer_on(s, &Palette::new(true), "darwin", &[]).unwrap_or_else(col)
    } else {
        |s, _| crate::reply_actions::viewer_on(s, &Palette::new(false), "darwin", &[]).unwrap_or_else(col)
    };
    let mut rt = rune::Runtime::new(s, view, (900.0, 1200.0), rune::Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn el(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn has(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

const CART: &str = "// The cart's total.\nexport function total(items: Item[]): number {\n  return items.reduce((sum, item) => sum + item.price * 2, 0)\n}\n";

#[test]
fn each_line_has_its_number_in_a_dim_gutter_beside_its_own_words() {
    for dark in [true, false] {
        let rt = viewer("/work/cart.ts", CART, dark);
        let l = crate::look::controls::Look::new(dark);
        for n in 1..=4 {
            let number = el(&rt, &format!("file-reader/number-{n}"));
            let words = el(&rt, &format!("file-reader/text-{n}"));
            // The number is its own element in the diff's gutter ink, left of the line, never part of its words.
            let digit = rt.elements().into_iter()
                .find(|e| e.path.starts_with(&format!("{}/", number.path)) && e.text.as_deref() == Some(&*n.to_string()))
                .unwrap_or_else(|| panic!("line {n} has no number"));
            assert_eq!(digit.text_color, Some(l.c("diff-gutter")), "line {n}");
            assert!(number.rect[0] + number.rect[2] <= words.rect[0], "line {n}: the number sits left of the words");
            assert!(!words.text.as_deref().unwrap_or("").starts_with(&n.to_string()), "line {n}: {:?}", words.text);
        }
        // The file's closing line break makes no fifth line.
        assert!(!has(&rt, "file-reader/number-5"));
        // Lines are the code's own words, in the secondary ink and the reply code's mono face.
        assert_eq!(el(&rt, "file-reader/text-2").text.as_deref(), Some("export function total(items: Item[]): number {"));
        assert_eq!(el(&rt, "file-reader/text-2").text_color, Some(l.c("text-secondary")));
    }
}

#[test]
fn tokens_take_electrons_viewer_colours() {
    // shell.css:1545–1561: keyword violet, string green, function blue, comment muted. A constant is teal and not
    // Electron's amber (KNOWN-DIFFERENCES, 23 Dec).
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let code = "const name = \"cart\" // why\nlet n = 42\nfoo(n)\n";
        let lang = crate::reply_actions::language_of_path("a.ts");
        let highlights = crate::reply_actions::highlight_reply_code(false, lang.as_deref(), code);
        let ink = l.c("text-secondary");
        let colour_of = |line: &str, offset: usize, word: &str| {
            let at = line.find(word).unwrap();
            crate::file_code_view::line_spans(&l, line, offset, &highlights, ink).into_iter()
                .find(|s| s.start as usize <= at && at < s.end as usize).and_then(|s| s.color)
        };
        let first = "const name = \"cart\" // why";
        assert_eq!(colour_of(first, 0, "const"), Some(l.c("violet-text")));
        assert_eq!(colour_of(first, 0, "\"cart\""), Some(l.c("green-text")));
        assert_eq!(colour_of(first, 0, "// why"), Some(l.c("text-muted")));
        let second = "let n = 42";
        assert_eq!(colour_of(second, first.len() + 1, "42"), Some(color(if dark { "#74d3cf" } else { "#075f5d" })));
        let third = "foo(n)";
        assert_eq!(colour_of(third, first.len() + second.len() + 2, "foo"), Some(l.c("blue-text")));
    }
}

#[test]
fn spans_stay_inside_their_line() {
    let l = crate::look::controls::Look::new(true);
    let code = "let a = \"x\"\nlet b = \"y\"\n";
    let highlights = crate::reply_actions::highlight_reply_code(false, Some("ts"), code);
    let second = "let b = \"y\"";
    for span in crate::file_code_view::line_spans(&l, second, 12, &highlights, Color::WHITE) {
        assert!(span.start < span.end && span.end as usize <= second.len(), "{span:?}");
    }
}

#[test]
fn a_long_line_wraps_under_itself_and_its_wrapped_part_has_no_number() {
    let long = format!("const words = [{}]", (0..80).map(|i| format!("\"word{i}\"")).collect::<Vec<_>>().join(", "));
    let rt = viewer("/work/list.ts", &format!("{long}\nconst next = 1\n"), true);
    let words = el(&rt, "file-reader/text-1");
    let number = el(&rt, "file-reader/number-1");
    let next = el(&rt, "file-reader/number-2");
    let line_height = type_::REPLY_CODE.line_height;
    // Several lines tall, inside the pane, and the next number waits under all of it.
    assert!(words.rect[3] > 2.5 * line_height, "wrapped to {}", words.rect[3]);
    let pane = el(&rt, "file-reader");
    assert!(words.rect[0] + words.rect[2] <= pane.rect[0] + pane.rect[2], "the line stays inside the pane");
    assert!(next.rect[1] >= words.rect[1] + words.rect[3] - 0.5, "line 2 starts after line 1's wrapped part");
    // Only one number for the whole line.
    let numbers: Vec<_> = rt.elements().into_iter().filter(|e| e.path.starts_with(&format!("{}/", number.path)) && e.text.is_some()).collect();
    assert_eq!(numbers.len(), 1);
    assert!(numbers[0].rect[3] < 1.5 * line_height);
}

#[test]
fn the_language_chip_names_the_files_language_and_a_plain_file_has_none() {
    let rt = viewer("/work/cart.ts", CART, true);
    let chip = el(&rt, "file-reader/language");
    assert_eq!(chip.text.as_deref(), Some("TS"));
    let l = crate::look::controls::Look::new(true);
    assert_eq!(chip.text_color, Some(l.c("text-muted")));
    assert_eq!(chip.fill, l.c("bg-raised-2"));
    let plain = viewer("/work/notes.txt", "just words\n", true);
    assert!(!has(&plain, "file-reader/language"));
    assert!(has(&plain, "file-reader/copy"), "Copy is there for any file");
}

#[test]
fn copy_copies_the_whole_file_and_says_copied() {
    let mut rt = viewer("/work/cart.ts", CART, true);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let (x, y) = rt.find("file-reader/copy").expect("copy");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..4 { rt.frame(0.05); }
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(CART));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Copied")), "the receipt shows");
}

#[test]
fn the_lines_asked_for_are_marked_and_the_view_starts_three_lines_before_them() {
    let body = (1..=30).map(|n| format!("let v{n} = {n}")).collect::<Vec<_>>().join("\n");
    let rt = viewer_at("/work/v.ts", &body, true, 12, 14);
    assert!(!has(&rt, "file-reader/number-8"));
    assert!(has(&rt, "file-reader/number-9"));
    let p = Palette::new(true);
    for n in 12..=14 {
        assert_eq!(el(&rt, &format!("file-reader/line-{n}")).fill, p.selected, "line {n}");
    }
    assert_eq!(el(&rt, "file-reader/line-15").fill, Color::TRANSPARENT);
}

#[test]
fn job230_opened_cpp_and_dockerfile_words_use_the_real_viewers_ink() {
    // The file reader uses language_of_path -> highlight_reply_code ->
    // line_spans before handing its source to the mounted text. No invented
    // language from content; a plain file with the same words stays plain.
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for (path, source, keyword) in [("code.cpp", "constexpr int n = 2;", "constexpr"), ("Dockerfile", "FROM alpine:3", "FROM")] {
            let lang = crate::reply_actions::language_of_path(path);
            let spans = crate::reply_actions::highlight_reply_code(false, lang.as_deref(), source);
            let at = source.find(keyword).unwrap();
            let ink = l.c("text-secondary");
            let colors = crate::file_code_view::line_spans(&l, source, 0, &spans, ink);
            let actual = colors.iter().find(|s| s.start as usize <= at && at < s.end as usize).and_then(|s| s.color);
            assert_eq!(actual, Some(l.c("violet-text")), "{path}: keyword has the existing theme ink");
            let coloured = viewer(path, source, dark);
            let plain = viewer("notes.txt", source, dark);
            let a = el(&coloured, "file-reader/text-1");
            let b = el(&plain, "file-reader/text-1");
            assert_eq!(a.text.as_deref(), Some(source));
            assert_eq!(a.text, b.text);
            assert_eq!(a.rect[2..], b.rect[2..], "colour neither changes line width nor height");
            let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
            let mount_with_fonts = |file: &str| {
                let mut s = State::default();
                s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: Some("/work".into()) });
                s.conversations.insert("tm".into(), Default::default());
                s.file_view = Some((FileTarget { path: file.into(), start: 0, end: 0 }, Ok(source.into())));
                let view: fn(&State, &mut rune::Cx<State>) -> El = if dark {
                    |s, _| crate::reply_actions::viewer_on(s, &Palette::new(true), "darwin", &[]).unwrap_or_else(col)
                } else {
                    |s, _| crate::reply_actions::viewer_on(s, &Palette::new(false), "darwin", &[]).unwrap_or_else(col)
                };
                let mut rt = rune::Runtime::with_text(
                    s, view, (900.0, 1200.0), rune::Env::new(dark, 1.0),
                    rune::text::TextSystem::new(crate::look::BASE_FONTS, crate::look::FAMILIES),
                );
                rt.frame(0.0);
                rt
            };
            let violet = l.c("violet-text");
            let forms = [violet.premul(1.0), violet.premul_srgb(1.0)];
            let has_violet = |rt: &rune::Runtime<State>| {
                let r = el(rt, "file-reader/text-1").rect;
                rt.instances.iter().any(|g| {
                    let cx = g.rect[0] + g.rect[2] * 0.5;
                    let cy = g.rect[1] + g.rect[3] * 0.5;
                    g.params[1] == rune::render::KIND_GLYPH
                        && cx >= r[0] && cx <= r[0] + r[2]
                        && cy >= r[1] && cy <= r[1] + r[3]
                        && forms.iter().any(|want| g.fill.iter().zip(want).all(|(x, y)| (x - y).abs() < 2e-3))
                })
            };
            assert!(has_violet(&mount_with_fonts(path)), "{path}: mounted viewer paints {keyword} in violet-text");
            assert!(!has_violet(&mount_with_fonts("notes.txt")), "notes.txt: mounted viewer keeps plain text uncoloured");
        }
    }
}

// The viewer can be narrower than its requested 420-point pane at real
// 200%. Electron contains its code in its own horizontal overflow surface
// (FileViewer.tsx:369, shell.css:21484–21492); Native's existing intentional
// wrapped numbered lines must fit the actual row, not a pre-shrink width.
#[inline(never)]
fn job259_file_code_state()->State {
    let mut s=State::default();
    let (_,seed)=crate::SCENES.iter().find(|(name,_)|*name=="file-viewer").expect("real file viewer fixture");
    seed(&mut s);s.demo=true;s.browser.initialized=true;
    s.settings_panel.view_zoom.set(2.0f64.ln()/1.2f64.ln());
    s
}
#[test]
fn job259_zoomed_code_view_wraps_inside_its_actual_drawn_row(){
    let _engine=locust_core::native::hooks::no_saved_rules();
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=Box::new(rune::Runtime::with_text(job259_file_code_state(),crate::view,(1120.,720.),
        rune::Env::new(true,1.),rune::text::TextSystem::new(crate::look::BASE_FONTS,crate::look::FAMILIES)));
    rt.set_view_zoom(2.);
    rt.set_system_reduced_motion(true);
    for _ in 0..12{rt.frame(0.05);}
    assert_eq!(rt.window_viewport(),(1120.,720.));assert_eq!(rt.view_zoom(),2.);
    let els=rt.elements();
    let row=els.iter().find(|e|e.key.as_deref()==Some("file-reader/line-9")).expect("actual numbered code row");
    let words=els.iter().find(|e|e.key.as_deref()==Some("file-reader/text-9")).expect("actual code words");
    assert!(row.visible[2]>0.&&words.visible[2]>0.);
    assert!(words.text.as_deref().is_some_and(|s|s.contains("synthetic file reader fixture")));
    assert!(words.rect[0]+words.rect[2]<=row.rect[0]+row.rect[2]+0.5,
        "file text extends past its actual row: {:?} vs {:?}",words.rect,row.rect);
    let probe=rt.layout_audit().into_iter().find(|p|p.path==words.path).unwrap();
    let (line,space)=probe.text_width.expect("actual laid-out line");
    assert!(line<=space+1.0);
    assert!(words.rect[3]>words.text_style.unwrap().line_px()*1.5,
        "ordinary line at this large zoom must wrap, not clip");
}
