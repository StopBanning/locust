use super::*;

#[test]
fn one_per_line_prose_stays_one_per_line_inside_a_reply() {
    let css = last_rule(".lc-para", "white-space");
    assert_eq!(value(css, "white-space"), "pre-line");
    let rt = window("README.md\nstatus.ts\n\nThen write a summary.");
    let names = words(&rt, "README.md\nstatus.ts");
    near(names.rect[3], 2.0 * crate::look::reading_size::line("standard"), "two lines of file names");
    assert!(words(&rt, "Then write a summary.").rect[1] > names.rect[1] + names.rect[3]);
}

// case: leaves a reply with no fences as a single block of prose
#[test]
fn an_answer_without_a_fence_is_prose_not_a_code_card() {
    let rt = window("Just an answer.");
    assert!(words(&rt, "Just an answer.").rect[3] > 0.0);
    assert!(!rt.elements().iter().any(|e| e.role == "code"));
}
