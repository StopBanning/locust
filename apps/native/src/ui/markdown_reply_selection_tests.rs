//! Pointer and clipboard coverage through the drawn conversation, not a detached Markdown widget.

use super::*;

const PROSE: &str = "The total now keeps the original price.";
const CODE: &str = "const total = items.reduce((sum, item) => sum + item.price, 0);";

fn reply_text(rt: &rune::Runtime<State>, starts: &str) -> rune::ElementInfo {
    rt.elements().into_iter()
        .find(|e| !e.exiting && e.path.contains("/messages/")
            && e.text.as_deref().is_some_and(|t| t.starts_with(starts)))
        .unwrap_or_else(|| panic!("no thread reply starting with {starts:?}"))
}

fn frame(rt: &mut rune::Runtime<State>) {
    rt.frame(1.0 / 60.0);
}

fn drag_held(rt: &mut rune::Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_down(from.0, from.1);
    frame(rt);
    rt.pointer_move(to.0, to.1);
    frame(rt);
}

fn release(rt: &mut rune::Runtime<State>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    frame(rt);
}

// case: Job 84 reply-code drag; Thread.tsx:335–337 renders reply prose and code as text;
// SelectionAsk.tsx:29–42,62–65 reads the browser's selection within one reply after release.
#[test]
fn a_markdown_reply_can_be_selected_and_copied_including_its_code() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let mut s = State::default();
            crate::scenes::reply_code_scene(&mut s);
            s.appearance = Some(dark);
            s.browser.initialized = true;
            let _families = rune::text::with_families("Figtree", "Geist Mono");
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
            fonts.set_font_smoothing(smoothing);
            let mut rt = rune::Runtime::with_text(
                s, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0), fonts,
            );
            let board = rune::clipboard::memory();
            rt.use_clipboard(&board);
            for _ in 0..20 { frame(&mut rt); }

            let [px, py, pw, ph] = reply_text(&rt, PROSE).rect;
            let prose_start = (px + 1.0, py + ph / 2.0);
            let prose_end = (px + pw - 1.0, py + ph / 2.0);
            drag_held(&mut rt, prose_start, prose_end);
            assert_eq!(reply_text(&rt, PROSE).selected.as_deref(), Some(PROSE), "prose is highlighted while dragging");
            assert!(rt.find("selection-ask").is_none(), "the selection is not final while dragging");
            release(&mut rt, prose_end);
            assert!(rt.find("selection-ask").is_some(), "the selection is a part of one reply");

            let [cx, cy, cw, ch] = reply_text(&rt, CODE).rect;
            let first_line_y = cy + ch / 4.0;
            let code_end = (cx + cw - 1.0, first_line_y);
            drag_held(&mut rt, (cx + 1.0, first_line_y), code_end);
            assert_eq!(reply_text(&rt, CODE).selected.as_deref(), Some(CODE), "only the dragged code line is highlighted");
            release(&mut rt, code_end);
            rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods: rune::Mods { cmd: true, logo: true, ..Default::default() } });
            frame(&mut rt);
            assert_eq!(board.text().map(|t| t.to_string()).as_deref(), Some(CODE), "Cmd+C copies the selected code, without its fence");

            // Browser selection spans rendered blocks within the same reply.
            drag_held(&mut rt, prose_start, code_end);
            release(&mut rt, code_end);
            assert_eq!(reply_text(&rt, PROSE).selected.as_deref(), Some(PROSE));
            assert_eq!(reply_text(&rt, CODE).selected.as_deref(), Some(CODE));
            rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods: rune::Mods { cmd: true, logo: true, ..Default::default() } });
            frame(&mut rt);
            let copied = board.text().expect("the selected blocks were copied");
            assert_eq!(copied.lines().filter(|line| !line.is_empty()).collect::<Vec<_>>(), [PROSE, CODE]);
            for _ in 0..60 { frame(&mut rt); }
            assert!(!rt.frame(1.0 / 60.0), "a released selection doesn't request another animation frame");
        }
    }
}
