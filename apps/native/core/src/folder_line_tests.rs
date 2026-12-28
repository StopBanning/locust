//! COLIN-ASKS row 74: a pasted brief's first line names the folder its conversation runs in.
use super::*;

// These are syntax fixtures, not a probe of the actual person's home.
fn absolute(tail:&str)->String {
    if cfg!(windows) { format!("C:{tail}") } else { tail.to_owned() }
}
fn home() -> PathBuf {
    PathBuf::from(absolute("/Users/someone"))
}

#[test]
fn the_first_line_names_an_absolute_folder() {
    let path=absolute("/Users/someone/work/locust-wt/file-icons");
    let brief = format!("Folder: {path}\n\nFile icons lane: ...");
    assert_eq!(named_folder(&brief, Some(&home())), Some(PathBuf::from(path)));
}

#[test]
fn any_case_backticks_quotes_and_blank_lines_before_it_are_read() {
    let path=absolute("/tmp/a b");
    for brief in [
        format!("folder: `{path}`\nrest"),
        format!("FOLDER: \"{path}\""),
        format!("\n\n  Folder:   '{path}'  \nrest"),
    ] {
        assert_eq!(named_folder(&brief, None), Some(PathBuf::from(&path)), "{brief:?}");
    }
}

#[test]
fn a_home_relative_path_is_read_under_home_and_needs_one() {
    assert_eq!(named_folder("Folder: ~/work/x", Some(&home())), Some(home().join("work/x")));
    assert_eq!(named_folder("Folder: ~/work/x", None), None);
}

#[test]
fn a_relative_path_an_empty_one_or_another_first_line_names_nothing() {
    let path=absolute("/tmp/x");
    for brief in [
        "Folder: work/x".into(),
        "Folder:".into(),
        "Folder:   ".into(),
        format!("Lane: do things\nFolder: {path}"),
        format!("Folders: {path}"),
        format!("Fold: {path}"),
        "".into(),
        format!("the folder: {path}"),
    ] {
        assert_eq!(named_folder(&brief, Some(&home())), None, "{brief:?}");
    }
}

#[test]
fn a_path_with_characters_a_person_cannot_see_names_nothing() {
    for tail in ["/tmp/\u{200b}x", "/tmp/\u{202e}x", "/tmp/\u{e0041}x", "/tmp/\u{7}x"] {
        let brief=format!("Folder: {}",absolute(tail));
        assert_eq!(named_folder(&brief, None), None, "{brief:?}");
    }
}
