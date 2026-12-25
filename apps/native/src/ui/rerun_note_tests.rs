use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// The declarations of the last rule headed exactly `head {`, the one the cascade keeps.
fn rule(head: &str) -> &'static str {
    SHELL_CSS.split(&format!("\n{head} {{")).skip(1).map(|rest| rest.split('}').next().unwrap())
        .filter(|body| !body.trim().starts_with("flex-wrap")).last().unwrap_or_else(|| panic!("no rule {head}"))
}

fn drawn() -> Runtime<State> {
    let mut rt = Runtime::new(State::default(), |_: &State, _| {
        let l = Look::new(true);
        let press = press(&l, Some(&crate::look::icons::PLAY), "Run it again", false).key("press");
        let note = view(&l, Some("Nothing had started, so running this again cannot repeat anything.".into()), press).key("note");
        col().w(808.0).items_center().child(in_column(note, 760.0).key("column"))
    }, (808.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.1);
    rt
}

// shell.css:16494-16524: 36 in, a 2 green rule, 10 to the words, 6 above and below, 13 muted, a lime press 28 high.
#[test]
fn an_offer_under_a_turn_is_electrons_ruled_note() {
    let (note, words, button) = (rule(".lc-rerun"), rule(".lc-rerun span"), rule(".lc-rerun .lc-button"));
    for want in ["margin-left: 36px;", "padding: var(--lc-space-3) 0 var(--lc-space-3) 10px;", "gap: var(--lc-space-5);",
        "border-left: 2px solid var(--lc-green-border);", "font-size: var(--lc-text-description);"] {
        assert!(note.contains(want), "Electron's note, as read: {want}");
    }
    assert!(words.contains("flex: 1;") && button.contains("height: 28px;") && button.contains("background: var(--lc-lime-tint);"));
    let rt = drawn();
    let l = Look::new(true);
    let of = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let said = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Nothing had"))).unwrap();
    let (column, note, press) = (of("column").rect, of("note").rect, of("press"));
    assert_eq!(note[0] - column[0], 24.0 + 36.0);
    assert_eq!(said.rect[0] - note[0], 2.0 + 10.0);
    assert_eq!((said.text_style.unwrap().size, said.text_color), (13.0, Some(l.c("text-muted"))));
    assert_eq!((press.rect[3], press.fill, press.border), (28.0, l.c("lime-tint"), l.c("lime-border")));
    assert_eq!(note[3], 28.0 + 12.0, "6 above and below the press");
    assert!((press.rect[0] + press.rect[2] - (column[0] + column[2] - 24.0)).abs() < 0.6, "the press ends on the column's edge");
}

// Thread.tsx:1940-2170: every offer is a `.lc-rerun`, so none of ours draws a row of its own.
#[test]
fn every_offer_under_a_turn_is_drawn_by_the_shared_note() {
    for (file, source, uses) in [
        ("messages.rs", include_str!("messages.rs"), 4), ("free_offer.rs", include_str!("free_offer.rs"), 2),
        ("busy_continue.rs", include_str!("busy_continue.rs"), 1), ("failure_offers.rs", include_str!("failure_offers.rs"), 2),
    ] {
        assert_eq!(source.matches("rerun_note::view(").count() + source.matches("rerun_note::ruled(").count(), uses, "{file}");
    }
}
