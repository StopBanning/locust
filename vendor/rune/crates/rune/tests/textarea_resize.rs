use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{
    Color, Cx, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, TextEdit, TextStyle,
    VerticalTextarea, col, el, resize_textarea_vertical, text_input,
};

const WIDTH: u32 = 240;
const HEIGHT: u32 = 440;
const BOX_HEIGHT: f32 = 74.0;
const INK: Color = Color::WHITE;
const FILL: Color = Color { r: 0.16, g: 0.19, b: 0.24, a: 1.0 };
const EDGE: Color = Color { r: 0.42, g: 0.45, b: 0.51, a: 1.0 };
const GLOW: Color = Color { r: 0.3, g: 0.55, b: 0.9, a: 1.0 };
const LONG: &str = "First\nSecond\nThird\nFourth\nFifth\nSixth\nSeventh\nEighth\nNinth\nTenth\nLast";

struct Field {
    draft: TextEdit,
    reference: bool,
    layout_border: bool,
    presses: usize,
}

fn view(s: &Field, _: &mut Cx<Field>) -> El {
    let input = text_input(&s.draft, TextStyle::new(14.0, 400.0).lh(20.0))
        .w_full()
        .key("field")
        .label("Step")
        .placeholder("Write a step", INK.alpha(0.5))
        .px(11.0)
        .py(7.0)
        .color(INK)
        .fill(FILL)
        .border(1.0, EDGE)
        .radius(8.0)
        .focus_within_ring(1.0, -1.0, GLOW)
        .focus_within_glow(3.0, GLOW.alpha(0.5))
        .on_input_key(|s: &mut Field, event, _| {
            if event.key != Key::Enter {
                return false;
            }
            s.draft.insert("\n");
            true
        })
        .on_edit(|s: &mut Field| &mut s.draft);
    let input = if s.layout_border { input.border_layout() } else { input };
    let field = if s.reference {
        input.h(BOX_HEIGHT)
    } else {
        resize_textarea_vertical(
            input,
            &s.draft,
            VerticalTextarea {
                initial_height: BOX_HEIGHT,
                min_height: 16.0,
                handle_key: "grip".into(),
            },
            |s: &mut Field| Some(&mut s.draft),
        )
    };
    col()
        .w_full()
        .h_full()
        .scroll(ScrollSpec { stick_bottom: false })
        .child(
            col().w_full().padding(24.0).child(field).child(
                el().key("below").w_full().h(600.0)
                    .on_press(|s: &mut Field| s.presses += 1),
            ),
        )
}

fn runtime(words: &str, session: bool, reference: bool, layout_border: bool, scale: u32) -> Runtime<Field> {
    let mut draft = TextEdit::new(words);
    draft.set_selection(0, 0);
    if session {
        draft.begin_textarea_resize();
    }
    let mut rt = Runtime::new(
        Field { draft, reference, layout_border, presses: 0 },
        view,
        (WIDTH as f32, HEIGHT as f32),
        Env::new(true, scale as f32),
    );
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<Field>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap()
}

fn key(rt: &mut Runtime<Field>, key: Key) {
    rt.key(KeyEvent::from(key));
    rt.frame(0.0);
}

fn click(rt: &mut Runtime<Field>, x: f32, y: f32) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn wheel(rt: &mut Runtime<Field>, dy: f32) {
    let (x, y) = rt.find("field").unwrap();
    rt.wheel(x, y, dy);
    rt.frame(0.0);
}

fn drag_grip(rt: &mut Runtime<Field>, dy: f32) {
    let (x, y) = rt.find("grip").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.0);
    rt.pointer_move(x, y + dy);
    rt.frame(0.0);
    rt.pointer_up(x, y + dy);
    rt.frame(0.0);
}

fn caret_in_view(rt: &Runtime<Field>) -> [f32; 4] {
    let field = info(rt, "field");
    let caret = field.caret.expect("focused field");
    assert!(
        caret[1] >= field.rect[1] + 0.99
            && caret[1] + caret[3] <= field.rect[1] + field.rect[3] - 0.99,
        "caret {caret:?} crosses the inner edge of {:?}",
        field.rect
    );
    caret
}

fn pixels(gpu: &Gpu, rt: &mut Runtime<Field>, scale: u32) -> Vec<u8> {
    let size = (WIDTH * scale, HEIGHT * scale);
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, size.0, size.1);
    renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, size);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &target.view, [0.0; 4]);
    target.copy(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    target.read(&gpu.device)
}

#[test]
fn scrolling_moves_the_text_and_leaves_the_frame_and_next_row_in_place() {
    for session in [false, true] {
        let mut rt = runtime(LONG, session, false, true, 1);
        let field = info(&rt, "field");
        let [x, y, _, h] = field.rect;
        assert_eq!(h, BOX_HEIGHT);
        click(&mut rt, x + 11.0, y + 14.0);
        let caret_y = caret_in_view(&rt)[1];
        let below = info(&rt, "below").rect;
        assert_eq!(below[1], y + h);
        wheel(&mut rt, -22.0);
        let after = info(&rt, "field");
        assert_eq!(after.caret.unwrap()[1], caret_y - 22.0);
        assert_eq!(after.rect, field.rect);
        assert_eq!((after.fill, after.border, after.radius), (FILL, EDGE, 8.0));
        assert_eq!(info(&rt, "below").rect, below);
    }
}

#[test]
fn overflowing_text_neither_paints_nor_takes_presses_below_the_box() {
    let gpu = Gpu::headless();
    for session in [false, true] {
        let mut plain = runtime("Short text", session, false, true, 1);
        let mut rt = runtime(LONG, session, false, true, 1);
        let [x, y, _, h] = info(&rt, "field").rect;
        let rgba = pixels(&gpu, &mut rt, 1);
        let stride = WIDTH as usize * 4;
        let start = (y + h) as usize * stride;
        let plain = pixels(&gpu, &mut plain, 1);
        assert_eq!(&rgba[start - stride..start], &plain[start - stride..start]);
        assert!(rgba[start..start + stride * 100].iter().all(|&v| v == 0));
        let (x, y) = (x + 16.0, y + h + 30.0);
        assert_eq!(rt.element_at(x, y).unwrap().key(), Some("below"));
        click(&mut rt, x, y);
        assert_eq!(rt.state.presses, 1);
        assert!(!rt.state.draft.focused);
    }
}

#[test]
fn the_wheel_hands_off_to_the_page_at_both_text_edges() {
    for session in [false, true] {
        let mut rt = runtime(LONG, session, false, true, 1);
        let original = info(&rt, "field").rect;
        wheel(&mut rt, -24.0);
        wheel(&mut rt, -1000.0);
        assert_eq!(info(&rt, "field").rect, original);
        wheel(&mut rt, -20.0);
        assert_eq!(info(&rt, "field").rect[1], original[1] - 20.0);
        wheel(&mut rt, 1000.0);
        assert_eq!(info(&rt, "field").rect[1], original[1] - 20.0);
        wheel(&mut rt, 20.0);
        assert_eq!(info(&rt, "field").rect, original);
    }
}

#[test]
fn the_caret_follows_typing_arrows_paste_undo_and_selection_drag() {
    for session in [false, true] {
        let mut rt = runtime("First", session, false, true, 1);
        let [x, y, _, h] = info(&rt, "field").rect;
        click(&mut rt, x + 13.0, y + 16.0);
        rt.paste(format!("{LONG}\n"));
        rt.frame(0.0);
        caret_in_view(&rt);
        key(&mut rt, Key::Text("\ntyped".into()));
        assert!(rt.state.draft.text.contains("typed"));
        caret_in_view(&rt);
        rt.key(KeyEvent { key: Key::Command('z'), mods: Mods { cmd: true, ..Mods::default() } });
        rt.frame(0.0);
        assert!(!rt.state.draft.text.contains("typed"));
        caret_in_view(&rt);
        let before_enter = rt.state.draft.text.len();
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.draft.text.len(), before_enter + 1);
        caret_in_view(&rt);
        let before_up = rt.state.draft.focus;
        for _ in 0..8 {
            key(&mut rt, Key::Up);
            caret_in_view(&rt);
        }
        let after_up = rt.state.draft.focus;
        assert!(after_up < before_up);
        for _ in 0..8 {
            key(&mut rt, Key::Down);
            caret_in_view(&rt);
        }
        assert!(rt.state.draft.focus > after_up);
        wheel(&mut rt, 1000.0);
        rt.pointer_down(x + 13.0, y + 16.0);
        rt.frame(0.0);
        rt.pointer_move(x + 26.0, y + h + 60.0);
        rt.frame(0.0);
        assert!(rt.state.draft.selected().lines().count() > 3);
        caret_in_view(&rt);
        rt.pointer_up(x + 26.0, y + h + 60.0);
        rt.frame(0.0);
    }
}

#[test]
fn the_grip_keeps_its_corner_and_focus_and_a_tall_field_hands_off_the_wheel() {
    for session in [false, true] {
        let mut rt = runtime("First", session, false, true, 1);
        let [x, y, w, h] = info(&rt, "field").rect;
        click(&mut rt, x + 13.0, y + 16.0);
        rt.paste(format!("{LONG}\n"));
        rt.frame(0.0);
        let selection = rt.state.draft.range();
        caret_in_view(&rt);
        if !session {
            assert!(rt.find("grip").is_none());
            assert_eq!(info(&rt, "field").rect, [x, y, w, h]);
            continue;
        }
        let grip = info(&rt, "grip").rect;
        assert_eq!(grip, [x + w - 16.0, y + h - 16.0, 16.0, 16.0]);
        drag_grip(&mut rt, 200.0);
        assert_eq!(info(&rt, "field").rect, [x, y, w, h + 200.0]);
        assert_eq!(info(&rt, "grip").rect, [grip[0], grip[1] + 200.0, 16.0, 16.0]);
        assert_eq!(rt.state.draft.range(), selection);
        assert!(rt.state.draft.focused);
        caret_in_view(&rt);
        wheel(&mut rt, -20.0);
        assert_eq!(info(&rt, "field").rect[1], y - 20.0);
        drag_grip(&mut rt, -200.0);
        assert_eq!(info(&rt, "field").rect[3], h);
        assert_eq!(rt.state.draft.range(), selection);
        caret_in_view(&rt);
    }
}

#[test]
fn fitting_text_and_placeholder_match_the_fixed_height_pixels() {
    let gpu = Gpu::headless();
    for (session, layout_border, scale) in [(false, true, 1), (true, false, 2)] {
        for words in ["", "Short text"] {
            let mut plain = runtime(words, false, true, layout_border, scale);
            let mut wrapped = runtime(words, session, false, layout_border, scale);
            let (x, y) = plain.find("field").unwrap();
            click(&mut plain, x, y);
            click(&mut wrapped, x, y);
            let before = pixels(&gpu, &mut plain, scale);
            let after = pixels(&gpu, &mut wrapped, scale);
            let grip = session.then(|| info(&wrapped, "grip").rect);
            for (i, (before, after)) in before.chunks_exact(4).zip(after.chunks_exact(4)).enumerate() {
                let stride = (WIDTH * scale) as usize;
                let (x, y) = ((i % stride) as f32 / scale as f32, (i / stride) as f32 / scale as f32);
                if grip.is_some_and(|[gx, gy, w, h]| x >= gx && x < gx + w && y >= gy && y < gy + h) {
                    continue;
                }
                assert_eq!(after, before, "pixel at ({x}, {y}), session={session}, words={words:?}");
            }
        }
    }
}
