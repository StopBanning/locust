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
