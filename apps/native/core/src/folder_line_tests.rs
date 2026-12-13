//! COLIN-ASKS row 74: a pasted brief's first line names the folder its conversation runs in.
use super::*;

fn home() -> PathBuf {
    PathBuf::from("/Users/someone")
}

#[test]
fn the_first_line_names_an_absolute_folder() {
    let brief = "Folder: /Users/someone/work/locust-wt/file-icons\n\nFile icons lane: ...";
    assert_eq!(named_folder(brief, Some(&home())), Some(PathBuf::from("/Users/someone/work/locust-wt/file-icons")));
}

#[test]
fn any_case_backticks_quotes_and_blank_lines_before_it_are_read() {
    for brief in [
        "folder: `/tmp/a b`\nrest",
        "FOLDER: \"/tmp/a b\"",
        "\n\n  Folder:   '/tmp/a b'  \nrest",
    ] {
        assert_eq!(named_folder(brief, None), Some(PathBuf::from("/tmp/a b")), "{brief:?}");
    }
}

#[test]
fn a_home_relative_path_is_read_under_home_and_needs_one() {
    assert_eq!(named_folder("Folder: ~/work/x", Some(&home())), Some(PathBuf::from("/Users/someone/work/x")));
    assert_eq!(named_folder("Folder: ~/work/x", None), None);
}

#[test]
fn a_relative_path_an_empty_one_or_another_first_line_names_nothing() {
    for brief in [
        "Folder: work/x",
        "Folder:",
        "Folder:   ",
        "Lane: do things\nFolder: /tmp/x",
        "Folders: /tmp/x",
        "Fold: /tmp/x",
        "",
        "the folder: /tmp/x",
    ] {
        assert_eq!(named_folder(brief, Some(&home())), None, "{brief:?}");
    }
}

#[test]
fn a_path_with_characters_a_person_cannot_see_names_nothing() {
    for brief in ["Folder: /tmp/\u{200b}x", "Folder: /tmp/\u{202e}x", "Folder: /tmp/\u{e0041}x", "Folder: /tmp/\u{7}x"] {
        assert_eq!(named_folder(brief, None), None, "{brief:?}");
    }
}
