//! Row 11 (`thread-end`): a finished turn that changed files and remembered a thing, rendered in the full window
//! beside Electron's `thread-end` scene (ActivityCard.tsx + MemoryCard.tsx).
use super::*;
use rune::{Env, Runtime};

const ELECTRON_REFS: &str = include_str!("../../scripts/electron-refs.mjs");
const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn render_thread_end() -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    thread_end_scene(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn find_text<'a>(els: &'a [rune::ElementInfo], words: &str) -> &'a rune::ElementInfo {
    els.iter()
        .find(|e| e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("expected text {words:?} on screen"))
}

#[test]
fn thread_end_scene_draws_files_card_memory_row_and_never_false_no_files_changed() {
    // Electron ActivityCard.tsx + MemoryCard.tsx + shell.css `.lc-filerow__name`: one files card, duration,
    // runtime note, and turn-owned memory row on the same finished turn, with no false "no files changed".
    assert!(SHELL_CSS.contains(".lc-filerow__name {\n  font-family: var(--lc-font-ui);"));
    let els = render_thread_end();

    let files_head = find_text(&els, "Edited 7 files");
    let receipt = find_text(&els, "receipt.ts");
    let added = find_text(&els, "added.txt");
    let deleted = find_text(&els, "deleted.txt");
    let unknown = find_text(&els, "fixtures/counts-unknown.txt");
    let duration = find_text(&els, "7m 41s");
    let note = find_text(&els, "Claude Code kept its setup note with this turn.");
    let memory = find_text(&els, "Codec remembered 1 thing");
    let details = find_text(&els, "Details");

    assert!(files_head.rect[1] < receipt.rect[1], "files list sits below card head");
    assert!(receipt.rect[1] < added.rect[1] && added.rect[1] < deleted.rect[1] && deleted.rect[1] < unknown.rect[1]);
    assert!(unknown.rect[1] < duration.rect[1], "duration sits below the files card");
    assert!(duration.rect[1] < note.rect[1], "runtime note sits below duration");
    assert!(note.rect[1] < memory.rect[1], "memory row sits below runtime note");
    assert!(memory.rect[1] < details.rect[1], "Details sits below the memory row");

    assert!(
        !els.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("no files changed"))),
        "must never draw a false 'no files changed' when files changed"
    );

    let mut s = State::default();
    thread_end_scene(&mut s);
    assert!(s.ledger_restored, "reopened finished turn sets ledger_restored for Details");
    assert_eq!(
        s.ledger.as_ref().and_then(|p| p.snapshot.started_label.as_deref()),
        Some("Nov 29, 7:00 AM"),
        "thread_end_scene pins the started_label matching Electron's fixed fixture timestamp"
    );
}

#[test]
fn main_scene_table_registers_thread_end_matching_electron_refs() {
    let (_, build) = crate::SCENES
        .iter()
        .find(|(name, _)| *name == "thread-end")
        .expect("main.rs SCENES must register thread-end");
    let mut s = State::default();
    build(&mut s);
    assert_eq!(
        s.ledger.as_ref().and_then(|p| p.snapshot.turn_metas.first()).map(|m| m.mission_id.as_str()),
        Some("synthetic-ledger")
    );
    assert!(
        ELECTRON_REFS.contains("'thread-end': { theme: 'dark', turn: 'end', go: ['open-end'] }"),
        "scripts/electron-refs.mjs SCENES must carry thread-end"
    );
}


// App.tsx:7197,10367–10437 (3f8b2e0b2); electron-refs.mjs:633–649.
// The matched thread-end workspace offers Changes between Terminal and
// Browser. A negative repository answer for that workspace removes only it.
#[test]
fn thread_end_header_uses_the_reference_workspace_for_changes() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = State::default();
    thread_end_scene(&mut s);
    let mut rt = Runtime::with_text(
        s, crate::view, (1215.0, 800.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    let layout = |rt: &Runtime<State>| {
        let mut buttons = rt.elements().into_iter().filter(|e|
            !e.exiting && e.role == "button" && e.path.contains("/thread-header/") && e.label.is_some()
        ).collect::<Vec<_>>();
        buttons.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
        buttons.into_iter().map(|e| (e.label.unwrap(), e.rect)).collect::<Vec<_>>()
    };
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
    }
    let opened = layout(&rt);
    let labels = |buttons: &[(String, [f32; 4])]| buttons.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
    println!("thread-end header: {opened:?}");
    assert_eq!(labels(&opened), [
        "Activity", "Terminal", "Changes", "Browser",
        "Open locust-thread-end-fixture in the file manager", "More actions",
    ]);
    rt.update(|s, _| {
        let workspace = s.home.folder_path.as_deref().unwrap();
        s.changes_repo = Some((workspace.into(), false));
    });
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
    }
    let without_changes = layout(&rt);
    assert_eq!(labels(&without_changes), [
        "Activity", "Terminal", "Browser",
        "Open locust-thread-end-fixture in the file manager", "More actions",
    ]);
    assert_eq!(opened[3..], without_changes[2..], "remaining right-side tools stay anchored");
}

#[test]
fn thread_end_details_finishes_one_thread_padding_above_the_composer() {
    // Thread.tsx:1918–1926,2186–2193; shell.css:721–734,741–747 and tokens.css:579.
    // Empty approvals.map contributes no item and therefore no flex gap after the receipt.
    let css = SHELL_CSS.split_once(".lc-thread {").unwrap().1.split_once('}').unwrap().0;
    let prop = css.split_once("padding: var(").unwrap().1.split_once(')').unwrap().0;
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let inset = tokens.split_once(&format!("{prop}: ")).unwrap().1.split_once("px").unwrap().0.parse::<f32>().unwrap();
    let mut s = State::default();
    thread_end_scene(&mut s);
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    for _ in 0..8 { rt.frame(0.05); }
    let els = rt.elements();
    let detail = els.iter().find(|e| e.key.as_deref() == Some("receipt-details")).unwrap();
    let scroll = els.iter().find(|e| e.key.as_deref() == Some("messages")).unwrap();
    let gap = scroll.rect[1] + scroll.rect[3] - detail.rect[1] - detail.rect[3];
    assert!((gap - inset).abs() < 0.6, "the quiet receipt leaves only the CSS thread padding ({inset}), not a gap for an empty card ({gap})");
}

#[test]
fn thread_end_waiting_approval_is_a_real_child_after_the_words() {
    // Thread.tsx:1918–1926 keeps an actual request after the thread, beside the reply it stops.
    let mut s = State::default();
    crate::scenes::approval_scene(&mut s, false);
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    for _ in 0..8 { rt.frame(0.05); }
    let els = rt.elements();
    let request = els.iter().find(|e| e.key.as_deref() == Some("approval-actions") && !e.exiting
        && e.path.contains("/messages-scroll-area/")).expect("a real waiting request stays in the thread");
    let bubble = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-person-bubble"))).expect("the person's words");
    assert!(request.rect[1] > bubble.rect[1], "the active approval follows the user's turn");
}
