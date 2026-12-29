use super::*;
use locust_core::runtime::events::Normalizer;
use serde_json::json;

type Window = rune::Runtime<State>;

thread_local! {
    static ITEMS: std::cell::RefCell<Vec<ledger::Item>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn turn(summaries: &[&[&str]]) -> Window {
    turn_thinking(&summaries.iter().map(|s| (*s, &[][..])).collect::<Vec<_>>())
}

/// Each thought as Codex sends it: its summary, and the thinking itself when Codex gives that.
fn turn_thinking(thoughts: &[(&[&str], &[&str])]) -> Window {
    let mut codex = Normalizer::default();
    let mut records = Vec::new();
    let mut accept = |at: &str, method: &str, params: serde_json::Value| {
        for event in codex.accept(method, &params) {
            records.push(json!({"recordType":"mission.event","event":{
                "type":event.kind,"sequence":records.len()+1,"occurredAt":at,
                "sourceAdapter":"codex","payload":event.payload
            }}));
        }
    };
    accept("2026-12-10T10:00:00Z", "turn/started", json!({"threadId":"t","turn":{"id":"u"}}));
    for (i, (summary, content)) in thoughts.iter().enumerate() {
        let id = format!("reasoning-{i}");
        accept("2026-12-10T10:00:01Z", "item/started", json!({
            "threadId":"t","turnId":"u","item":{"id":id,"type":"reasoning","summary":[]}
        }));
        accept("2026-12-10T10:00:04Z", "item/completed", json!({
            "threadId":"t","turnId":"u","item":{"id":id,"type":"reasoning","summary":summary,"content":content}
        }));
    }
    let mut t = ledger::Transcript::default();
    t.apply(records);
    t.items.insert(0, ledger::Item::User("Use local fixtures.".into()));
    ITEMS.with(|items| *items.borrow_mut() = t.items);
    let mut window = rune::Runtime::new(
        State::default(),
        |s, _| ITEMS.with(|items| crate::messages::message_column(&items.borrow(), "Codec", &Palette::new(true), s)),
        (900.0, 850.0), rune::Env::new(true, 1.0),
    );
    window.frame(0.0);
    window
}

fn row(window: &Window, i: usize) -> rune::ElementInfo {
    let prefix = format!("fold/preview/group/reasoning-{i}:");
    window.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with(&prefix)))
        .unwrap_or_else(|| panic!("mounted reasoning row {i}"))
}

fn text_on_screen(window: &Window) -> String {
    window.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join(" ")
}

fn press(window: &mut Window, element: rune::ElementInfo) {
    let [x, y, w, h] = element.rect;
    window.pointer_down(x + w / 2.0, y + h / 2.0);
    window.pointer_up(x + w / 2.0, y + h / 2.0);
    window.frame(0.032);
    window.frame(0.4);
}

// apps/desktop/src/renderer/src/a-thought-line-opens-onto-its-words.test.tsx:16.
// case: opens straight onto its words, without saying the headline again
#[test]
fn codex_public_summary_row_opens_onto_its_words_and_closes_again() {
    let mut w = turn(&[&[], &["**Planning source-based row2 tests**", "Read the fixture first."],
        &["**Verifying baseline release match**", "Compare committed snapshots."]]);
    assert_eq!(row(&w, 0).expanded, None, "a duration alone must not promise a disclosure");
    assert!(text_on_screen(&w).contains("Thought for 3s"), "the wordless thought still reports its known duration");
    let heading = row(&w, 1);
    assert_eq!(heading.label.as_deref(), Some("Planning source-based row2 tests"));
    assert_eq!(heading.expanded, Some(false));
    assert_eq!(row(&w, 2).label.as_deref(), Some("Verifying baseline release match"));
    assert!(!text_on_screen(&w).contains("Read the fixture first."));
    press(&mut w, heading);
    assert_eq!(row(&w, 1).expanded, Some(true), "the mounted heading must toggle open");
    assert_eq!(row(&w, 2).expanded, Some(false), "the neighbouring thought stays closed");
    let said = text_on_screen(&w);
    assert!(said.contains("Read the fixture first."), "the opened row must draw the public prose: {said}");
    assert_eq!(said.matches("Planning source-based row2 tests").count(), 1, "do not repeat the heading: {said}");
    assert!(!said.contains("Compare committed snapshots."));
    let heading = row(&w, 1);
    press(&mut w, heading);
    assert_eq!(row(&w, 1).expanded, Some(false), "the mounted heading must toggle closed");
    assert!(!text_on_screen(&w).contains("Read the fixture first."));
}

// Not an Electron case (it drops these words): thinking Codex gives in the open is read in its row.
#[test]
fn thinking_codex_gives_in_the_open_is_read_in_its_row() {
    let mut w = turn_thinking(&[(&["**Reading the port**"], &["Two files read it.", "The second one wins."]), (&[], &["No headline came with this one."])]);
    assert_eq!(row(&w, 0).label.as_deref(), Some("Reading the port"));
    for (i, words) in ["The second one wins.", "No headline came with this one."].into_iter().enumerate() {
        let heading = row(&w, i);
        assert_eq!(heading.expanded, Some(false), "the row must open");
        press(&mut w, heading);
        assert!(text_on_screen(&w).contains(words), "{}", text_on_screen(&w));
    }
}

// Electron missionView.ts:2213–2216 and ActivityCard.tsx:482–503,1162–1164:
// an embedded asterisk is not in the thought-headline grammar, so the public
// text is drawer content even if this whole summary was fenced with bold marks.
#[test]
fn a_codex_public_summary_with_inline_emphasis_is_not_an_empty_headline() {
    let mut w = turn(&[&["**Planning *source-based* row2 tests**"]]);
    let heading = row(&w, 0);
    assert_eq!(heading.expanded, Some(false), "an emphasized public summary must not become a static line");
    press(&mut w, heading);
    assert_eq!(row(&w, 0).expanded, Some(true));
    assert!(text_on_screen(&w).contains("source-based"), "the emphasized public summary must open");
}

// Electron missionView.ts:2213–2216 uses UTF-16 units, not UTF-8 bytes.
#[test]
fn a_codex_headline_with_eighty_utf16_units_and_no_body_is_static() {
    let title = "é".repeat(80);
    let summary = format!("**{title}**");
    let w = turn(&[&[&summary]]);
    assert_eq!(row(&w, 0).expanded, None, "a valid headline by itself must remain a static line");
    // missionView.ts:2546 capitalizes the first character of the drawn line.
    let visible_title = format!("É{}", "é".repeat(79));
    assert!(w.elements().iter().any(|e| e.text.as_deref() == Some(visible_title.as_str())),
        "the complete capitalized title must be drawn: {}", text_on_screen(&w));
}
