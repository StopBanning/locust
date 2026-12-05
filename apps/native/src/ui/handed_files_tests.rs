//! The handed file's pill in the narrow reply beside the browser
//! (`main/the-thread-beside-the-browser-keeps-its-parts-whole.test.ts`, 0.867: Colin's 1205px window, the reply column
//! ~418px, "Blocker eviden" cut mid-word because the pill was wider than the column). Drawn headless at that width.
use super::*;

const COLUMN: f32 = 418.0;

fn files() -> Vec<HandedFile> {
    vec![
        HandedFile { path: "notes/handoff-0501-polish-blocker-evidence.md".into(), note: Some("Blocker evidence for the 0501 polish pass, with the screenshots it cites".into()) },
        HandedFile { path: "report.md".into(), note: None },
    ]
}

/// The pills drawn in a reply `width` wide: each keyed element's rect, by key.
fn drawn(width: f32) -> Vec<(String, [f32; 4])> {
    fn reply(s: &State, width: f32) -> El {
        row().child(col().w(width).child(view(s, &files(), &[], "r1", &Palette::new(true)).unwrap()))
    }
    let draw: fn(&State, &mut rune::Cx<State>) -> El = match width {
        COLUMN => |s, _| reply(s, COLUMN),
        520.0 => |s, _| reply(s, 520.0),
        521.0 => |s, _| reply(s, 521.0),
        _ => |s, _| reply(s, 1100.0),
    };
    let mut rt = rune::Runtime::new(State::default(), draw, (1200.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt.frame(0.032);
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| Some((e.key.or(e.text.map(|t| format!("text:{t}")))?, e.rect))).filter(|(k, _)| k.starts_with("handed-") || k.starts_with("text:")).collect()
}

fn rect(all: &[(String, [f32; 4])], key: &str) -> [f32; 4] {
    all.iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("no {key}: {all:?}")).1
}

// case: fits a handed file's pill to the reply, the note giving way before the path
#[test]
fn fits_a_handed_files_pill_to_the_reply_the_note_giving_way_before_the_path() {
    let narrow = drawn(COLUMN);
    let wide = drawn(1100.0);
    // Nothing of a file runs past the reply.
    for (key, [x, _, w, _]) in &narrow {
        assert!(x + w <= COLUMN + 0.5, "{key} ends at {} in a {COLUMN}px reply: {narrow:?}", x + w);
    }
    // The control: in a wide reply the long pill is wider than this column, so it did have to give way.
    let [_, _, whole, _] = rect(&wide, "handed-file-r1-0");
    assert!(whole > COLUMN, "the long pill is {whole}px when nothing presses on it");
    // Copy and Save a copy stay whole: as wide and as tall as when there is room.
    for key in ["handed-file-copy-r1-0", "handed-file-save-r1-0"] {
        let ([_, _, nw, nh], [_, _, ww, wh]) = (rect(&narrow, key), rect(&wide, key));
        assert!((nw - ww).abs() < 0.5 && (nh - wh).abs() < 0.5, "{key}: {nw}x{nh} narrow, {ww}x{wh} wide");
    }
    // Electron's exact case at :42–53 also holds the 520px container rule. The note stays
    // in the tooltip, not in the line, while the previous fixture's path still keeps its space.
    let path = "text:notes/handoff-0501-polish-blocker-evidence.md";
    let note = "text:Blocker evidence for the 0501 polish pass, with the screenshots it cites";
    assert!(!narrow.iter().any(|(key, _)| key == note), "no inline note at 418px");
    let path_narrow = rect(&narrow, path)[2];
    assert!(path_narrow >= 95.5, "this fixture's path still keeps {path_narrow}px");

    // Above the breakpoint the note is present and gives up more space than the path.
    let visible_narrow = drawn(521.0);
    let path_wide = rect(&wide, path)[2];
    let note_wide = rect(&wide, note)[2];
    let path_tight = rect(&visible_narrow, path)[2];
    let note_tight = rect(&visible_narrow, note)[2];
    assert!(note_wide - note_tight > path_wide - path_tight,
        "note {note_wide}->{note_tight}, path {path_wide}->{path_tight}");
    // The second file wraps to a line of its own rather than squeezing the first.
    let ([_, first_y, _, first_h], [_, second_y, _, _]) = (rect(&narrow, "handed-group-r1-0"), rect(&narrow, "handed-group-r1-1"));
    assert!(second_y >= first_y + first_h - 0.5, "the second file sits under the first");
}

// CSS-only: shell.css:1198–1202 hides at the boundary, not above it.
#[test]
fn handed_file_note_hides_at_520_and_returns_at_521() {
    let note = "text:Blocker evidence for the 0501 polish pass, with the screenshots it cites";
    assert!(!drawn(520.0).iter().any(|(key, _)| key == note));
    assert!(drawn(521.0).iter().any(|(key, _)| key == note));
}

// CSS-only: shell.css:1285–1292 and :1306–1317 cap the path and note separately.
#[test]
fn handed_file_text_is_bounded_by_the_separate_electron_caps() {
    let wide = drawn(1100.0);
    let path = "text:notes/handoff-0501-polish-blocker-evidence.md";
    let note = "text:Blocker evidence for the 0501 polish pass, with the screenshots it cites";
    assert!(rect(&wide, path)[2] <= 320.0);
    assert!((rect(&wide, note)[2] - 260.0).abs() <= 0.1);
}

// CSS-only: at 521px (the note is still visible), its scaled 1000 weight leaves the long path near
// its wide intrinsic width. The equal-weight fallback cannot preserve this path.
#[test]
fn handed_file_path_keeps_all_but_a_point_while_the_note_can_give_way() {
    let path = "text:notes/handoff-0501-polish-blocker-evidence.md";
    let note = "text:Blocker evidence for the 0501 polish pass, with the screenshots it cites";
    let wide = drawn(1100.0);
    let narrow = drawn(521.0);
    let p = rect(&wide, path)[2] - rect(&narrow, path)[2];
    let n = rect(&wide, note)[2] - rect(&narrow, note)[2];
    assert!((0.0..=1.0).contains(&p) && n > 10.0, "path gave up {p}px; note gave up {n}px");
}

#[test]
#[ignore = "optional review render; run this test alone with LOCUST_HANDED_REVIEW"]
fn render_handed_files_for_the_side_by_side() {
    let Ok(path) = std::env::var("LOCUST_HANDED_REVIEW") else { return };
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Handed files", (1215.0, 800.0), State::default, |s, _| {
            let p = Palette::new(true);
            let mut content = col().w_full().h_full().gap(44.0).pt(20.0).fill(crate::look::tokens(true).color("bg-app"));
            for width in [418.0, 520.0, 521.0, 1100.0] {
                content = content.child(col().w(width).child(view(s, &files(), &[], &width.to_string(), &p).unwrap()));
            }
            content
        })
    };
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let tree = std::path::Path::new(&path).with_extension("json");
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap", &path, "--tree", &tree.to_string_lossy(), "--at", "1", "--scale", "1"].map(str::to_owned).into(),
    ));
}

// No Electron case compares the measured width of the resting icon buttons. Browser dump from
// Thread.tsx:176–206 and CopyButton.tsx:48 (12px glyph), shell.css:1267–1277 (8+8px padding,
// 1px border-left). They keep the same width even when the note gives way or disappears.
#[test]
fn the_copy_and_save_icons_take_29_points_each_without_squeezing() {
    for width in [418.0, 521.0, 1100.0] {
        let layout = drawn(width);
        for key in ["handed-file-copy-r1-0", "handed-file-save-r1-0"] {
            assert!((rect(&layout, key)[2] - 29.0).abs() <= 0.1, "{key} at {width}: {:?}", rect(&layout, key));
        }
    }
}

// The Electron note does not vanish from the tooltip when its inline box is omitted.
#[test]
fn the_hidden_inline_note_is_still_the_hovertips_full_note() {
    let note = files()[0].note.clone().unwrap();
    let mut s = State::default();
    s.hover.set("handed-tip-r1-0", true);
    let mut rt = rune::Runtime::new(s, |s, _| row().child(col().w(COLUMN).child(view(s, &files(), &[], "r1", &Palette::new(true)).unwrap())),
        (1215.0, 600.0), rune::Env::new(true, 1.0));
    for _ in 0..5 { rt.frame(0.016); }
    let elements = rt.elements();
    assert!(!elements.iter().any(|e| !e.exiting && e.text.as_deref() == Some(note.as_str())));
    let full = format!("{note}\n\nShow notes/handoff-0501-polish-blocker-evidence.md in the file manager");
    assert!(elements.iter().any(|e| e.text.as_deref() == Some(full.as_str())));
}


// shell.css:29,1248–1249 and tokens.css:565,570. Electron's own 11.5px face at 1.55
// leading computes a 17.8125px line box, then 3px padding and 1px border on each side.
#[test]
fn the_handed_pill_keeps_electrons_mono_line_box_and_edges() {
    let wide = drawn(1100.0);
    let path = "text:notes/handoff-0501-polish-blocker-evidence.md";
    assert!((rect(&wide, path)[3] - 17.8125).abs() <= 0.1);
    assert!((rect(&wide, "handed-group-r1-0")[3] - 25.8125).abs() <= 0.1);
}
