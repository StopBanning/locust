//! Electron's `prose-face-is-bundled.test.ts`: whichever face a teammate's reply is set in is real, in the app, licensed,
//! and what the reply wears. Electron reads one face out of `--lc-font-prose`; here a person chooses among five
//! (Settings, Appearance), so each promise is held for every one of them. "system" is macOS's own face, not ours to ship.
use super::ui_face_tests::{italic_bit, names};
use super::*;
use locust_core::workspace_settings::{REPLY_FONTS, WorkspaceSettings};
use rune::Family;

/// The files a reply in `face` is drawn from: what the window is started with, or what choosing the face adds.
fn files(face: &str) -> Vec<&'static [u8]> {
    match face {
        "figtree" => vec![BASE_FONTS[0], BASE_FONTS[1]],
        _ => extra_faces(face, "geist", false).iter().map(|f| f.bytes).collect(),
    }
}

fn bundled() -> impl Iterator<Item = &'static str> {
    REPLY_FONTS.iter().copied().filter(|&f| f != "system")
}

/// The name its maker gave it. Ours for Geist is an alias, which keeps it apart from the app's own Geist.
fn made_as(face: &str) -> &'static str {
    match face {
        "figtree" => "Figtree",
        "geist" => "Geist",
        "inter" => "Inter",
        "atkinson" => "Atkinson Hyperlegible Next",
        other => panic!("{other} is offered for replies and no file is listed for it"),
    }
}

#[test]
fn every_choice_names_a_face_of_its_own() {
    // case: is named by the token, so the rest of this file knows what to check
    let first: std::collections::BTreeSet<_> = REPLY_FONTS.iter().map(|f| reply_face(f).split(',').next().unwrap().trim()).collect();
    assert!(!first.contains(""));
    assert_eq!(first.len(), REPLY_FONTS.len(), "two choices wear the same face: {first:?}");
}

#[test]
fn every_reply_face_is_a_real_file_in_the_app() {
    // case: is a real woff2 on disk, not a name the stack falls through
    for face in bundled() {
        let files = files(face);
        assert!(!files.is_empty(), "nothing is in the app for {face}");
        for file in files {
            assert!(file.len() > 20_000, "{face}: {} bytes", file.len());
            assert_eq!(&file[..4], &[0, 1, 0, 0], "{face} is not TrueType");
            assert!(names(file, made_as(face)), "the file for {face} is another face's");
        }
    }
}

#[test]
fn every_reply_face_carries_its_licence() {
    // case: carries a licence beside it, which is the obligation bundling brings
    for face in bundled() {
        let (licence, authors) = match face {
            "figtree" => (include_str!("../../assets/fonts/FIGTREE-LICENSE.txt"), "The Figtree Project Authors"),
            "geist" => (include_str!("../../assets/fonts/GEIST-LICENSE.txt"), "Geist"),
            "inter" => (include_str!("../../assets/fonts/INTER-OFL.txt"), "The Inter Project Authors"),
            "atkinson" => (include_str!("../../assets/fonts/ATKINSON-NEXT-OFL.txt"), "Atkinson"),
            other => panic!("{other} is offered for replies and no licence is listed for it"),
        };
        assert!(licence.contains("SIL Open Font License") || licence.contains("SIL OPEN FONT LICENSE"), "{face}");
        assert!(licence.contains(authors), "the licence for {face} is another face's");
    }
}

fn width(family: Family) -> f32 {
    rune::text::measure("Reading a longer reply aloud", &[], rune::TextStyle { family, ..type_::prose("standard") }, None).0
}

/// Electron forbids `font-display: swap`, which draws a line in one face and then again in another. Here the first
/// measurement after the choice is already the chosen face's own.
#[test]
fn a_chosen_face_is_there_for_the_first_words_and_only_a_reply_wears_it() {
    // case: never uses `swap` on a local face, which can flash the wrong one
    // case: is what the reply wears, and is not the app talking
    let choose = |face: &str| configure_fonts(&WorkspaceSettings { reply_font: face.into(), ..Default::default() }, false);
    choose("figtree");
    let (app, figtree) = (width(Family::Sans), width(Family::Prose));
    // The default is the app's own face, by choice (docs: Font picker); any other is the reply's alone.
    assert_eq!(app, figtree);
    for face in ["geist", "inter", "atkinson"] {
        choose(face);
        let reply = width(Family::Prose);
        assert_eq!(reply, width(preview_reply_face(face)), "{face} was not there for the first words");
        assert!((reply - figtree).abs() > 0.5, "a reply in {face} is still set in Figtree");
        assert_eq!(width(Family::Sans), app, "{face} changed the app's own words");
    }
    choose("figtree");
}

/// Emphasis in a reply slants, which only holds while each reply face brings its own italic: without one the letters are
/// leaned by hand, which Electron's rule refuses.
#[test]
fn every_reply_face_brings_its_own_italic() {
    // case: never lets the browser invent a face the family does not ship
    for face in bundled() {
        assert_eq!(files(face).into_iter().map(italic_bit).collect::<Vec<_>>(), [false, true], "{face}");
    }
}
