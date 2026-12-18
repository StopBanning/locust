//! Argon's stopped turn as Electron draws it (Colin's ask 29, 6 Dec), over scenes.rs `thread_limit_edits_turn`: an
//! Antigravity run that made two `edit_file` calls naming no file and sending no diff, then stopped at its quota.
//! Electron at 3f8b2e0b2 is the spec: Thread.tsx (`limit`, `TurnFoot`), ActivityCard.tsx (files variant) and shell.css.
use super::*;
use rune::{ElementInfo, FontSmoothing, Runtime};

fn draw(s: State) -> Runtime<State> {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(FontSmoothing::Off);
    let mut rt = Runtime::with_text(s,
        |s, _| crate::messages::message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s),
        (740.0, 1500.0), rune::Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.frame(0.02);
    rt
}

fn scene() -> State {
    let mut s = State::default();
    crate::scenes::thread_limit_edits_turn(&mut s, false);
    s
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

// Invisible to the suite: run alone with LOCUST_LIMIT_EDITS_DUMP=1 to print what the column draws, top to bottom.
#[test]
fn dump_limit_edits_for_review() {
    if std::env::var_os("LOCUST_LIMIT_EDITS_DUMP").is_none() { return }
    let rt = draw(scene());
    for e in shown(&rt) {
        if e.text.is_some() || e.role == "button" || e.key.as_deref().is_some_and(|k| k.contains("turn-foot") || k.contains("limit")) {
            println!("{:?} {:?} {:?} {:?} {:?}", e.rect, e.role, e.key, e.label, e.text);
        }
    }
}

// Invisible to the suite: run alone with LOCUST_LIMIT_EDITS_REVIEW=<folder> to write the scenes' pictures, dark and light.
#[test]
fn render_limit_edits_for_review() {
    let Some(path) = std::env::var_os("LOCUST_LIMIT_EDITS_REVIEW") else { return };
    let dir = std::path::PathBuf::from(path);
    const SCENES: &[(&str, fn(&mut State))] = &[
        ("thread-limit-edits", crate::scenes::thread_limit_edits_scene),
        ("thread-limit-edits-light", crate::scenes::thread_limit_edits_light_scene),
    ];
    let name = std::env::var("LOCUST_LIMIT_EDITS_SCENE").unwrap_or_else(|_| "thread-limit-edits".into());
    crate::picture_render(SCENES, vec!["--scene".into(), name.clone(),
        "--snap".into(), dir.join(format!("{name}.png")).to_string_lossy().into_owned(), "--at".into(), "2".into(), "--scale".into(), "1".into()]);
}

fn head(rt: &Runtime<State>) -> ElementInfo {
    shown(rt).into_iter().find(|e| e.role == "button" && e.key.as_deref().is_some_and(|k| k.ends_with("/files") && k.starts_with("fold/")))
        .expect("the files card's head")
}

// Thread.tsx:668-680 mounts ActivityCard's files variant; ActivityCard.tsx:492 boxes it in `.lc-card` and :520 draws its
// head as `button.lc-activity`, which shell.css:1958-1972 gives a box of its own inside the card: `border: 1px solid
// var(--lc-border-card); border-radius: var(--lc-radius-card)`.
#[test]
fn the_files_cards_head_is_its_own_box_inside_the_card() {
    let rt = draw(scene());
    let l = crate::look::controls::Look::new(true);
    let head = head(&rt);
    assert_eq!(head.border_width, 1.0, "{head:?}");
    assert_eq!(head.border, l.c("border-card"), "{head:?}");
    assert_eq!(head.radius, l.t.px("radius-card"), "{head:?}");
}

// shell.css:1964-1965: the head's words sit inside its 1px border and then its `padding: var(--lc-space-4)
// var(--lc-space-5)` (8px and 12px, tokens.css): 9px from its top and bottom edges.
#[test]
fn the_files_cards_head_keeps_its_words_inside_its_border_and_padding() {
    let rt = draw(scene());
    let head = head(&rt);
    let words = shown(&rt).into_iter().find(|e| e.text.as_deref() == Some("Edited 1 file")).expect("the heading");
    assert_eq!(words.rect[1] - head.rect[1], 9.0, "{head:?} {words:?}");
    assert_eq!(head.rect[1] + head.rect[3] - (words.rect[1] + words.rect[3]), 9.0, "{head:?} {words:?}");
}

fn reported_by(s: &mut State, runtime: &str) {
    for item in &mut s.ledger.as_mut().unwrap().items {
        if let ledger::Item::Tool { detail, .. } = item { detail.reported_by = runtime.into(); }
    }
}

fn row_words(rt: &Runtime<State>) -> Vec<String> {
    shown(rt).into_iter().filter_map(|e| e.text).filter(|t| t.ends_with("did not report the change")).collect()
}

// Thread.tsx:675 names the runtime on the turn's files card from the turn itself, `runtimeDisplayName(item.reportedBy)`,
// and missionView.ts:4167 takes `reportedBy` from the turn's first tool event's sourceAdapter. The teammate has moved to
// Codex since; the turn Antigravity ran still says Antigravity (ActivityCard.tsx:1012).
#[test]
fn the_unreported_row_names_the_runtime_that_ran_the_turn_not_the_teammates_runtime_now() {
    let mut s = scene();
    s.teammates[0].runtime = Some("codex".into());
    s.ledger.as_mut().unwrap().header.runtime = Some("codex".into());
    let rt = draw(s);
    assert_eq!(row_words(&rt), ["Antigravity did not report the change"]);
}

// runtimes.ts DISPLAY_NAMES (`codex: 'Codex CLI'`) is what runtimeDisplayName gives Thread.tsx:675.
#[test]
fn the_unreported_row_names_the_runtime_in_its_display_words() {
    let mut s = scene();
    reported_by(&mut s, "codex");
    let rt = draw(s);
    assert_eq!(row_words(&rt), ["Codex CLI did not report the change"]);
}

// Thread.tsx:675: no sourceAdapter on the turn's first tool event leaves runtimeName undefined, and ActivityCard.tsx:1012
// says `${runtimeName ?? 'the runtime'} did not report the change`.
#[test]
fn a_turn_no_runtime_reported_says_the_runtime_did_not_report_the_change() {
    let mut s = scene();
    reported_by(&mut s, "");
    let rt = draw(s);
    assert_eq!(row_words(&rt), ["the runtime did not report the change"]);
}

const ELECTRON_REFS: &str = include_str!("../../scripts/electron-refs.mjs");

/// electron-refs.mjs TURNS['limit-edits'], from its key to the close of its entry.
fn refs_turn() -> &'static str {
    let start = ELECTRON_REFS.find("  'limit-edits': {").expect("electron-refs.mjs TURNS carries 'limit-edits'");
    let len = ELECTRON_REFS[start..].find("\n  },").expect("the entry closes");
    &ELECTRON_REFS[start..start + len]
}

// The scene's pair (round 35 Track A piece 3): Electron opens the same conversation, dark and light, by a press on its
// sidebar title (the prompt, as electron-refs.mjs's other `open-*` steps), with Codec on Antigravity as the Rust scene.
#[test]
fn electron_refs_pairs_the_stopped_turn_scene_dark_and_light() {
    for line in [
        "'thread-limit-edits': { theme: 'dark', turn: 'limit-edits', go: ['open-limit-edits'] }",
        "'thread-limit-edits-light': { theme: 'light', turn: 'limit-edits', go: ['open-limit-edits'] }",
        "'open-limit-edits': ['Tidy the receipt rows.']",
        "scene.turn === 'limit-edits' && t.teammateId === 'codec' ? { route: { runtime: 'antigravity'",
    ] {
        assert!(ELECTRON_REFS.contains(line), "electron-refs.mjs: {line}");
    }
    for field in ["prompt: 'Tidy the receipt rows.'", "sourceAdapter: 'antigravity'", "phase: 'failed'"] {
        assert!(refs_turn().contains(field), "{field} in {}", refs_turn());
    }
    let s = scene();
    assert!(matches!(s.ledger.as_ref().unwrap().items.first(), Some(ledger::Item::User(words)) if words == "Tidy the receipt rows."));
}

// Electron draws the turn from the events the Antigravity normalizer reads from the fixture, in the same order, with the
// same calls and the same words for the quota and the failure (runtime/agy_events.rs, the parser, not the window).
#[test]
fn electron_refs_carries_the_events_the_normalizer_reads_from_the_fixture() {
    let mut agy = locust_core::runtime::agy_events::AgyNormalizer::default();
    let mut events = Vec::new();
    for line in include_str!("../../scripts/fixtures/agy/limit-after-two-edits.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        events.extend(agy.accept(&serde_json::from_str(line).unwrap()));
    }
    events.extend(agy.finish(false, Some(1)));
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    let refs: Vec<&str> = refs_turn().lines().filter_map(|l| l.trim().strip_prefix("['")?.split('\'').next()).collect();
    assert_eq!(refs, kinds);
    for e in &events {
        for field in ["itemId", "message"] {
            if let Some(said) = e.payload[field].as_str() {
                assert!(refs_turn().contains(&format!("{field}: {}", if said.contains('\'') { format!("\"{said}\"") } else { format!("'{said}'") })),
                    "{} {field} {said:?} in {}", e.kind, refs_turn());
            }
        }
    }
}

// missionView.ts `buildThread` pushes the limit item inside the turn's event loop (:3805-3836; 3f8b2e0b2 :3803-3836) and
// the steps lines only after it (:4084; 3f8b2e0b2 :4071); Thread.tsx:332 draws them in that order. So the stopped turn
// reads its limit card first, then "Edited edit_file", then the files card. The card stays Colin's amber one (166954d27).
#[test]
fn the_limit_card_is_drawn_above_the_turns_steps_line() {
    let rt = draw(scene());
    let shown = shown(&rt);
    let top = |words: &str| shown.iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
        .unwrap_or_else(|| panic!("nothing drawn says {words:?}")).rect[1];
    let limit = top("reached its usage limit");
    let steps = top("Edited edit_file");
    let files = top("Edited 1 file");
    assert!(limit < steps, "the limit card at {limit}, the steps line at {steps}");
    assert!(steps < files, "the steps line at {steps}, the files card at {files}");
}

// electron-refs.mjs and picture-lock.sh draw a scene through the binary's `--scene NAME` (main.rs SCENES), so the pair in
// electron-refs.mjs SCENES (`'thread-limit-edits'`, `'thread-limit-edits-light'`) needs the same two names there, each
// drawing this turn: dark, then light.
#[test]
fn the_binarys_scene_table_draws_the_stopped_turn_scenes_dark_and_light() {
    for (name, built, dark) in [
        ("thread-limit-edits", crate::scenes::thread_limit_edits_scene as fn(&mut State), true),
        ("thread-limit-edits-light", crate::scenes::thread_limit_edits_light_scene, false),
    ] {
        assert!(ELECTRON_REFS.contains(&format!("  '{name}': {{")), "electron-refs.mjs SCENES draws {name}");
        let (_, build) = crate::SCENES.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("main.rs SCENES has no {name}"));
        assert!(std::ptr::fn_addr_eq(*build, built), "--scene {name} draws another scene");
        let mut s = State::default();
        build(&mut s);
        let prompt = s.ledger.as_ref().and_then(|p| p.snapshot.turn_metas.first()).map(|m| m.prompt.clone());
        assert_eq!(prompt.as_deref(), Some("Tidy the receipt rows."), "{name}");
        assert_eq!(s.appearance, Some(dark), "{name}");
    }
}
