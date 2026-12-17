use super::*;
use rune::{ElementInfo, Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn window(know_skill_mode: bool) -> Runtime<State> {
    let mut card = sample_card("claude");
    card.know_skill_mode = know_skill_mode;
    let s = State { tune_card: Some(card), ..State::default() };
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, |s, _| {
        col().w_full().h_full().children(view(s, &Palette::new(true)))
    }, (1280.0, 900.0), Env::new(true, 1.0), fonts);
    for _ in 0..12 { rt.frame(FRAME); }
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn paste(rt: &mut Runtime<State>, key: &str, words: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is not drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
    assert!(item(rt, key).focused, "the actual {key} field took focus");
    rt.paste(words);
    rt.frame(FRAME);
}

// case: TuneTeammate.tsx:31–32,86–87: the skill name normalizes as it is typed.
#[test]
fn the_live_skill_name_field_lowercases_dashes_and_drops_punctuation() {
    let mut rt = window(true);
    paste(&mut rt, "tune-skill-name", "My__New Skill!/42");
    assert_eq!(rt.state.tune_card.as_ref().unwrap().skill_name.text, "my-new-skill42");
}

// case: TuneTeammate.tsx:89–92: a pasted newline in When to use it is flattened to a space.
#[test]
fn pasting_a_multiline_skill_description_preserves_the_sentence_not_the_break() {
    let mut rt = window(true);
    paste(&mut rt, "tune-skill-desc", "When reviewing\r\n\npatches.");
    assert_eq!(rt.state.tune_card.as_ref().unwrap().skill_desc.text, "When reviewing patches.");
}

// case: TuneTeammate.tsx:107–120: the visible instruction alternative with a skill toggle has a named group.
#[test]
fn instructions_with_a_skill_toggle_are_in_the_what_it_knows_group() {
    let rt = window(false);
    assert!(rt.find("tune-skill-toggle").is_some());
    let field_group = item(&rt, "tune-know-box");
    assert_eq!(field_group.role, "group");
    assert_eq!(field_group.label.as_deref(), Some("What it knows"));
}

// case: TuneTeammate.tsx:94–103: an incomplete skill reports why before the footer count and toggle.
#[test]
fn an_incomplete_skill_status_precedes_the_count_and_toggle() {
    let rt = window(true);
    let note = item(&rt, "tune-skill-incomplete");
    let foot = item(&rt, "tune-know-foot");
    assert_eq!(note.role, "status");
    assert_eq!(note.text.as_deref(), Some(TUNE_SKILL_HINT));
    assert!(note.rect[1] + note.rect[3] <= foot.rect[1], "hint belongs before the footer");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("tune-skill-toggle")
        && e.label.as_deref() == Some("Use instructions instead")));
}

// case: TuneTeammate.tsx:94–97, 114–116 and shell.css:25137, 25148: instruction and skill body textareas resize vertically.
#[test]
fn the_tune_textareas_resize_vertically_without_editing_or_animating_at_rest() {
    for (skill, input, grip) in [
        (false, "tune-current-input", "tune-current-resize"),
        (false, "tune-work-input", "tune-work-resize"),
        (false, "tune-know-input", "tune-know-resize"),
        (true, "tune-skill-body", "tune-skill-resize"),
    ] {
        let mut rt = window(skill);
        // The skill variant's body can scroll. Bring its grip into view as a
        // reader does, rather than pointing at an unconditionally laid-out
        // but clipped corner behind the dialog footer.
        rt.update(|_, tx| tx.scroll_into_view_in("tune-body", grip));
        for _ in 0..24 { rt.frame(FRAME); }
        let [x, _, width, height] = item(&rt, input).rect;
        let contents = rt.state.tune_card.as_ref().unwrap().run_words().map(|word| word.map(str::to_owned));
        let [left, top, w, h] = item(&rt, grip).visible;
        assert!(w > 0.0 && h > 0.0, "{input}'s vertical grip must be in the body viewport");
        let (gx, gy) = (left + w / 2.0, top + h / 2.0);
        rt.pointer_down(gx, gy);
        rt.frame(FRAME);
        for dy in [18.0, 29.0] {
            rt.pointer_move(gx, gy + dy);
            // Runtime::frame returns whether an animation needs another frame,
            // not whether this frame drew. The grip follows the hand instantly.
            rt.frame(FRAME);
            let drawn = item(&rt, input);
            assert!((drawn.rect[3] - (height + dy)).abs() < 1.0, "height follows the hand for {input}, {:?}", drawn.rect);
            assert_eq!([drawn.rect[0], drawn.rect[2]], [x, width]);
        }
        rt.pointer_up(gx, gy + 29.0);
        rt.frame(FRAME);
        assert_eq!(rt.state.tune_card.as_ref().unwrap().run_words(), contents.each_ref().map(|word| word.as_deref()));
        assert!(!item(&rt, input).moving);
        for _ in 0..24 { rt.frame(FRAME); }
        assert!(!rt.frame(FRAME), "{input}'s resize leaves the quiet window at rest");
    }
}

// case: TuneTeammate.tsx:114–116 and shell.css:25137: instruction textareas cannot shrink below 180px.
#[test]
fn dragging_each_instruction_grip_up_stops_at_electrons_180_point_minimum() {
    const CSS_MIN_HEIGHT: f32 = 180.0; // Electron shell.css:25137, not the Native resize option.
    for (input, grip) in [
        ("tune-current-input", "tune-current-resize"),
        ("tune-work-input", "tune-work-resize"),
        ("tune-know-input", "tune-know-resize"),
    ] {
        let mut rt = window(false);
        rt.update(|_, tx| tx.scroll_into_view_in("tune-body", grip));
        for _ in 0..24 { rt.frame(FRAME); }
        let initial = item(&rt, input).rect;
        assert!(initial[3] > CSS_MIN_HEIGHT, "{input} must start above the minimum to exercise the clamp");
        let [left, top, width, height] = item(&rt, grip).visible;
        assert!(width > 0.0 && height > 0.0, "{grip} must be reachable");
        let (x, y) = (left + width / 2.0, top + height / 2.0);
        rt.pointer_down(x, y);
        rt.frame(FRAME);
        for dy in [-40.0, -80.0] {
            assert!(initial[3] + dy < CSS_MIN_HEIGHT, "the drag must actually exceed the clamp");
            rt.pointer_move(x, y + dy);
            rt.frame(FRAME);
            let drawn = item(&rt, input).rect;
            assert!((drawn[3] - CSS_MIN_HEIGHT).abs() < 0.1,
                "{input} stops at Electron's {CSS_MIN_HEIGHT}px minimum, got {}", drawn[3]);
            assert_eq!(drawn[2], initial[2], "vertical resizing keeps the width");
        }
        rt.pointer_up(x, y - 80.0);
        rt.frame(FRAME);
        assert!((item(&rt, input).rect[3] - CSS_MIN_HEIGHT).abs() < 0.1);
        for _ in 0..24 { rt.frame(FRAME); }
        assert!(!rt.frame(FRAME), "{input} must rest at the min after release");
    }
}
