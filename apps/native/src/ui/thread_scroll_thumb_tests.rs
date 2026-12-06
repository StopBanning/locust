//! Electron shell.css:18185-18211 at 3f8b2e0b2 ("The scroller, everywhere"): the thread's own
//! scroller wears the same 4px `--lc-scroll-thumb` / `--lc-scroll-thumb-hover` thumb as the sidebar.
use super::*;
use rune::{Color, Env, Runtime};

fn inside(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] >= b[0] - 0.5 && a[1] >= b[1] - 0.5 && a[0] + a[2] <= b[0] + b[2] + 0.5 && a[1] + a[3] <= b[1] + b[3] + 0.5
}

fn near(a: [f32; 4], b: Color, what: &str) {
    let b = b.premul(1.0);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 4e-3), "{what}: {a:?} against {b:?}");
}

fn painted(rt: &Runtime<State>, rect: [f32; 4]) -> Option<[f32; 4]> {
    rt.instances.iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.params[1] != rune::render::KIND_GLYPH)
        .map(|i| i.fill)
}

#[test]
fn the_thread_scroller_shows_electrons_four_pixel_thumb() {
    let mut s = State::default();
    crate::scenes::thread_steps_scene(&mut s);
    if let Some(pane) = s.ledger.as_mut() {
        for i in 0..24 {
            pane.items.push(ledger::Item::Assistant {
                item_id: format!("scroll-{i}"),
                text: format!("Line {i} of a long synthetic conversation so the thread scroller overflows its pane."),
                r#final: true,
            });
        }
        pane.snapshot.items = pane.items.clone();
    }
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0), fonts);
    rt.set_system_scroll_bars(rune::ScrollBars::Always);
    for _ in 0..10 { rt.frame(0.05); }
    let messages = rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("messages"))
        .expect("messages scroller")
        .rect;
    rt.wheel(messages[0] + 60.0, messages[1] + 60.0, 200.0);
    for _ in 0..10 { rt.frame(0.05); }
    let l = crate::look::controls::Look::new(true);
    let find_thumb = |rt: &Runtime<State>| {
        rt.elements().into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("thumb") && e.rect[2] > 0.0 && e.rect[3] > 0.0 && e.opacity > 0.0 && inside(e.rect, messages))
            .expect("a thumb on the overflowing thread")
            .rect
    };
    let at = find_thumb(&rt);
    assert!((at[2] - 4.0).abs() < 0.5, "thread thumb width: {}", at[2]);
    near(painted(&rt, at).expect("thread thumb paints"), l.c("scroll-thumb"), "thread thumb at rest");
    rt.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    for _ in 0..40 { rt.frame(1.0 / 60.0); }
    let hovered = find_thumb(&rt);
    near(painted(&rt, hovered).expect("hovered thread thumb paints"), l.c("scroll-thumb-hover"), "thread thumb hovered");
}
