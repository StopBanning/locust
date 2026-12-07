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
