//! Component tests without an OS keychain or the protected main.rs mount.
use rune::{Color, Cx, El, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &'static str {
    SHELL
        .split_once(&format!("\n{selector} {{"))
        .expect("the Electron rule")
        .1
        .split_once('}')
        .unwrap()
        .0
}

fn window((asking, dark): &(bool, bool), _: &mut Cx<(bool, bool)>) -> El {
    rune::col().w_full().h_full().children(super::view(*asking, *dark))
}

fn render(asking: bool, dark: bool) -> Runtime<(bool, bool)> {
    let mut rt = Runtime::new((asking, dark), window, (760.0, 100.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn find(rt: &Runtime<(bool, bool)>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).expect(key)
}

#[test]
fn the_replacement_note_is_an_alert_only_while_macos_may_be_asking() {
    // The two Electron cases remain on the existing main-view tests. Repeat their view-side gate on the replacement
    // component, before it can take over that mount.
    let mut rt = render(false, true);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("keychain-note")));
    rt.update(|state, _| state.0 = true);
    rt.frame(0.0);
    let note = find(&rt, "keychain-note");
    let message = find(&rt, "keychain-note-message");
    assert_eq!(note.role, "alert");
    assert!(!note.focusable);
    assert_eq!(note.label, message.text);
    let message = message.text.unwrap();
    assert!(message.contains("“@teammate/desktop Safe Storage”"));
    assert!(message.contains("choose Always Allow"));
    assert!(message.contains("behind this window"));
    rt.update(|state, _| state.0 = false);
    rt.frame(0.0);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("keychain-note") || e.exiting));
}

#[test]
fn the_diagnostic_has_no_fill_and_has_a_rule_and_inset_at_its_left() {
    let css = rule(".lc-diagnostic");
    assert!(!css.contains("background"));
    assert!(css.contains("padding-left: var(--lc-space-4);"));
    let border = css.split_once("border-left: ").unwrap().1.split_once("px solid var(--lc-border-card);").unwrap().0;
    let width: f32 = border.parse().unwrap();
    for dark in [true, false] {
        let rt = render(true, dark);
        let note = find(&rt, "keychain-note");
        let shield = find(&rt, "keychain-note-shield");
        let t = crate::look::tokens(dark);
        assert_eq!(note.fill, Color::TRANSPARENT);
        assert_eq!(note.border_width, width);
        assert_eq!(note.border, t.color("border-card"));
        assert_eq!(shield.rect[0] - note.rect[0], width + t.px("space-4"));
    }
}

#[test]
fn a_twelve_point_shield_sits_before_and_level_with_the_words() {
    // KeychainNote.tsx:17 sets the SVG size; CSS sets its gap and alignment.
    let css = rule(".lc-diagnostic");
    assert!(css.contains("align-items: flex-start;"));
    assert!(css.contains("gap: var(--lc-space-4);"));
    let rt = render(true, true);
    let shield = find(&rt, "keychain-note-shield");
    let message = find(&rt, "keychain-note-message");
    assert_eq!([shield.rect[2], shield.rect[3]], [12.0, 12.0]);
    assert_eq!(message.rect[1], shield.rect[1]);
    assert_eq!(message.rect[0] - (shield.rect[0] + shield.rect[2]), crate::look::tokens(true).px("space-4"));
}

#[test]
fn the_note_uses_description_type_and_amber_text_in_both_themes() {
    assert!(rule(".lc-diagnostic").contains("font-size: var(--lc-text-description);"));
    assert!(rule(".lc-tone-amber.lc-tone-amber").contains("color: var(--lc-amber-text);"));
    for dark in [true, false] {
        let rt = render(true, dark);
        let t = crate::look::tokens(dark);
        let message = find(&rt, "keychain-note-message");
        let shield = find(&rt, "keychain-note-shield");
        assert_eq!(message.text_color, Some(t.color("amber-text")));
        assert_eq!(shield.text_color, message.text_color);
        // The fixture has room for at most two lines. Each must use the inherited prose leading.
        let leading: f32 = t.raw("leading-prose").parse().unwrap();
        let line = t.px("text-description") * leading;
        let lines = (message.rect[3] / line).round();
        assert!((1.0..=2.0).contains(&lines));
        assert!((message.rect[3] - lines * line).abs() < 0.1, "{:?}", message.rect);
    }
}
