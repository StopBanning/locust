//! The Electron harness opens thread-next's saved mission (electron-refs.mjs:238,400–404).
//! App.tsx:691–692,10679 passes the restored record; Thread.tsx:2186–2192,745–751
//! draws the quiet Details button for it. This measures that scene, not a pinned picture.
use super::*;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &str {
    let from = SHELL.find(&format!("\n{selector} {{")).expect("the pinned shell rule");
    SHELL[from..].split('}').next().unwrap()
}

fn px(name: &str) -> f32 {
    TOKENS.lines().find_map(|s| s.trim().strip_prefix(&format!("--lc-{name}: ")))
        .and_then(|s| s.strip_suffix("px;")).unwrap().parse().unwrap()
}

fn for_each_window(restored: bool, mut check: impl FnMut(&mut rune::Runtime<State>)) {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
                let mut s = State::default();
                thread_next_scene(&mut s);
                if !restored {
                    s.ledger_restored = false;
                }
                s.appearance = Some(dark);
                s.browser.initialized = true;
                let _families = rune::text::with_families("Figtree", "Geist Mono");
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
                fonts.set_font_smoothing(smoothing);
                let mut rt = rune::Runtime::with_text(s, crate::view, size, rune::Env::new(dark, 1.0), fonts);
                for _ in 0..25 {
                    rt.frame(1.0 / 60.0);
                }
                check(&mut rt);
            }
        }
    }
}

fn keyed<'a>(elements: &'a [rune::ElementInfo], key: &str) -> Option<&'a rune::ElementInfo> {
    elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

#[test]
fn a_reopened_thread_next_turn_puts_details_below_the_tasks_at_the_replys_edge() {
    // The card and the receipt are siblings under the thread's 12px gap. The receipt's words
    // use the same 16px inset as the reply, not the suggestion card's own inner padding.
    assert!(rule(".lc-thread__column").contains("gap: var(--lc-space-5);"));
    assert!(rule(".lc-thread__column .lc-receipt__quiet").contains("padding-left: var(--lc-space-6);"));
    assert!(rule(".lc-receipt__details").contains("font-size: var(--lc-text-description);"));
    for_each_window(true, |rt| {
        let els = rt.elements();
        let details = keyed(&els, "receipt-details").expect("the saved answered turn bears Details");
        assert_eq!(
            keyed(&els, "mission-started-words").and_then(|e| e.text.as_deref()),
            Some("Started Nov 8, 4:24 PM"),
            "the record keeps the same synthetic start time on both renderers",
        );
        let tasks = keyed(&els, "next-steps-synthetic-ledger-1-reply-next").expect("the suggestions card");
        let words = |prefix: &str| els.iter().find(|e| {
            !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(prefix))
        }).unwrap_or_else(|| panic!("missing {prefix}"));
        let word = words("Details");
        let reply = words("Done: the update images");
        let gap = details.rect[1] - (tasks.rect[1] + tasks.rect[3]);
        assert!((gap - px("space-5")).abs() <= 0.6, "Details follows the card by {gap}px");
        assert!((word.rect[0] - reply.rect[0]).abs() <= 0.6, "Details starts at the reply's edge");
        assert_eq!(word.text_color, Some(crate::look::tokens(rt.state.appearance.unwrap()).color("text-muted")));
        assert_eq!(details.role, "button");
        assert!(keyed(&els, "durable-receipt").is_none(), "a quiet receipt is folded at rest");

        let (x, y) = rt.find("receipt-details").expect("the quiet receipt is pressable");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        let opened = rt.elements();
        assert!(keyed(&opened, "durable-receipt").is_some(), "one press opens the saved record");
        assert!(keyed(&opened, "receipt-details").is_none(), "the card replaces the quiet link");
    });
}

#[test]
fn the_tasks_have_a_row_of_their_own_under_a_reply_as_tall_as_its_face() {
    // Thread.tsx:436-450: the card is an `.lc-agentline` of its own, the column's gap under the reply's. A one-line reply
    // is shorter than the face beside it, so its row is the face's 24 (`.lc-agentline__gutter` is as wide).
    assert!(rule(".lc-nextsteps").contains("margin-top: 10px;"));
    let face: f32 = rule(".lc-agentline__gutter").split_once("width: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    for_each_window(true, |rt| {
        let els = rt.elements();
        let reply = els.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Done: the update images"))).expect("the reply");
        let tasks = keyed(&els, "next-steps-synthetic-ledger-1-reply-next").expect("the suggestions card");
        assert!(reply.rect[3] < face, "one line, shorter than the face: {}", reply.rect[3]);
        let down = tasks.rect[1] - reply.rect[1];
        assert!((down - (face + px("space-5") + 10.0)).abs() <= 0.6, "the card is {down}px under the reply's top");
    });
}

#[test]
fn the_same_suggestions_finished_live_still_do_not_show_a_receipt() {
    for_each_window(false, |rt| {
        let els = rt.elements();
        assert!(keyed(&els, "next-steps-synthetic-ledger-1-reply-next").is_some());
        assert!(keyed(&els, "receipt-details").is_none() && keyed(&els, "durable-receipt").is_none());
    });
}

#[test]
fn a_handed_file_has_a_row_of_its_own_at_the_replys_edge() {
    // Thread.tsx:436-440: the pills are an `.lc-agentline` too, so they start under the reply's words, not under its face.
    let mut s = State::default();
    thread_next_scene(&mut s);
    s.appearance = Some(true);
    s.browser.initialized = true;
    let items = vec![ledger::Item::Assistant { item_id: "reply-file".into(), r#final: true,
        text: "Here is the rollup.\n\n<locust-file>\ndocs/report.md :: the rollup\n</locust-file>".into() }];
    let pane = s.ledger.as_mut().unwrap();
    pane.items = items.clone();
    pane.snapshot.items = items;
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    for _ in 0..25 { rt.frame(1.0 / 60.0); }
    let els = rt.elements();
    let reply = els.iter().find(|e| !e.exiting && e.text.as_deref() == Some("Here is the rollup.")).expect("the reply");
    let pill = els.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("handed-group-"))).expect("the file");
    assert!((pill.rect[0] - reply.rect[0]).abs() <= 0.6, "the file starts at {}, the reply at {}", pill.rect[0], reply.rect[0]);
}

#[test]
fn a_suggested_task_starts_under_the_replys_words_not_under_its_face() {
    // Thread.tsx:441-467: the suggested tasks are an `.lc-agentline` of their own, like the files above them.
    let mut s = State::default();
    thread_next_scene(&mut s);
    s.appearance = Some(true);
    s.browser.initialized = true;
    let items = vec![ledger::Item::Assistant { item_id: "reply-next".into(), r#final: true,
        text: "The rollup is done.\n\n<locust-next>\nCheck the totals :: Add up the three months again.\n</locust-next>".into() }];
    let pane = s.ledger.as_mut().unwrap();
    pane.items = items.clone();
    pane.snapshot.items = items;
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    for _ in 0..25 { rt.frame(1.0 / 60.0); }
    let els = rt.elements();
    let reply = els.iter().find(|e| !e.exiting && e.text.as_deref() == Some("The rollup is done.")).expect("the reply");
    let card = els.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("next-steps-") && k != "next-steps-start-all")).expect("the suggested task");
    assert!((card.rect[0] - reply.rect[0]).abs() <= 0.6, "the task starts at {}, the reply at {}", card.rect[0], reply.rect[0]);
}
