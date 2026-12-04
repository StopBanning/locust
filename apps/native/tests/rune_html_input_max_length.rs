//! The real TryARule input in Electron 44.7 / Chromium 152 (SavedApprovalRules.tsx:164–172)
//! was driven at its limit, both at the caret and after Shift+Left selected two positions.
use rune::TextEdit;

#[test]
fn html_max_length_applies_the_original_budget_before_replacing_a_selection() {
    let mut edit = TextEdit::new("abcd").html_input_max_length(4);
    edit.anchor = 2;
    edit.paste("🦀Z");
    assert_eq!((&edit.text[..], edit.anchor, edit.focus), ("ab", 2, 2));
    edit.paste("🦀Z");
    assert_eq!((&edit.text[..], edit.text.encode_utf16().count()), ("ab🦀", 4));
}

#[test]
fn existing_retained_text_limits_still_reuse_the_selection_room_without_dropping_it() {
    let mut edit = TextEdit::new("abcd").max_utf16(4);
    edit.anchor = 3;
    edit.paste("🦀");
    assert_eq!((&edit.text[..], edit.selected()), ("abcd", "d"));
    edit.anchor = 2;
    edit.paste("🦀Z");
    assert_eq!(&edit.text, "ab🦀");
}
