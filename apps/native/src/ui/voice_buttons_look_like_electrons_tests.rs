//! The box's voice buttons as Electron's `.lc-control` draws them (shell.css :9095-9108, :23645-23657; VoiceButton.tsx,
//! VoiceCall.tsx): a 17 glyph with 4 by 6 of padding, quiet at rest, the hover surface and a ring while recording, a
//! lime tint and ring while a call is on, and a word beside the glyph while it opens or types (Big Brother's review of
//! 28 Nov, finding 5).
use super::*;

thread_local! {
    static CASE: std::cell::Cell<(VoiceLook, Option<&'static str>)> = const { std::cell::Cell::new((VoiceLook::Rest, None)) };
}

fn drawn(look: VoiceLook, busy: Option<&'static str>) -> Vec<rune::ElementInfo> {
    CASE.with(|case| case.set((look, busy)));
    let mut rt = rune::Runtime::new(
        State::default(),
        |_, _| {
            let (look, busy) = CASE.with(std::cell::Cell::get);
            let l = crate::look::controls::Look::new(true);
            // In a row, as the box holds it (a column would stretch it across).
            row().center_y().child(voice_control(&l, &crate::look::icons::MIC, busy, "Voice typing", "Type with your microphone", look).key("probe"))
        },
        (300.0, 120.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements()
}

fn probe(drawn: &[rune::ElementInfo]) -> &rune::ElementInfo {
    drawn.iter().find(|e| e.key.as_deref() == Some("probe")).expect("the voice button")
}

// case: a voice button is a 17 glyph with 4 by 6 of padding (`.lc-control`, VoiceButton.tsx `<Icon name="mic" size={17} />`)
#[test]
fn at_rest_it_is_a_quiet_29_by_25_control_named_for_a_screen_reader() {
    let d = drawn(VoiceLook::Rest, None);
    let b = probe(&d);
    assert!((b.rect[2] - 29.0).abs() < 1.0 && (b.rect[3] - 25.0).abs() < 1.0, "29 by 25: {:?}", b.rect);
    assert_eq!(b.role, "button");
    assert_eq!(b.label.as_deref(), Some("Voice typing"));
    let l = crate::look::controls::Look::new(true);
    assert_ne!(b.fill, l.c("hover-surface"), "no fill at rest");
    assert!(d.iter().all(|e| e.text.is_none()), "the glyph alone");
}

// case: recording, it stands on the hover surface (`.lc-voice__button.is-recording`)
#[test]
fn recording_it_stands_on_the_hover_surface() {
    let d = drawn(VoiceLook::Recording, None);
    assert_eq!(probe(&d).fill, crate::look::controls::Look::new(true).c("hover-surface"));
}

// case: on a call, it is lime on a lime tint (`.lc-call__button.is-on`)
#[test]
fn on_a_call_it_is_on_a_lime_tint() {
    let d = drawn(VoiceLook::OnCall, None);
    assert_eq!(probe(&d).fill, crate::look::controls::Look::new(true).c("lime-tint"));
}

// case: while it types, it says so beside the glyph (VoiceButton.tsx `'Typing…'`)
#[test]
fn while_it_types_it_says_so_beside_the_glyph() {
    let d = drawn(VoiceLook::Rest, Some("Typing…"));
    let word = d.iter().find(|e| e.text.as_deref() == Some("Typing…")).expect("the word");
    let b = probe(&d);
    assert!(word.rect[0] > b.rect[0] + 17.0, "after the glyph: {:?} in {:?}", word.rect, b.rect);
}
