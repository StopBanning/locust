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
