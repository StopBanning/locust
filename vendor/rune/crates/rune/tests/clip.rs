use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Color, Cx, El, Env, Runtime, ScrollSpec, TextEdit, TextStyle, col, el, text, text_input};

fn pixels<S: 'static>(gpu: &Gpu, rt: &mut Runtime<S>, size: (u32, u32)) -> Vec<u8> {
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, size.0, size.1);
    renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, size);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &target.view, [0.0; 4]);
    target.copy(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    target.read(&gpu.device)
}

fn alpha(px: &[u8], width: u32, x: u32, y: u32) -> u8 {
    px[((y * width + x) * 4 + 3) as usize]
}

#[derive(Default)]
struct S {
    pressed: bool,
    stick: bool,
    soft: bool,
}

/// A 100×100 viewport at y 40 whose 140 pt of content overflows it by 40 pt.
fn view(s: &S, _: &mut Cx<S>) -> El {
    let mut scroll = col().key("scroll").size(100.0, 100.0).scroll(ScrollSpec { stick_bottom: s.stick })
        .child(el().size(100.0, 60.0).fill(Color::WHITE))
        .child(el().key("under").size(100.0, 80.0).fill(Color::WHITE).on_press(|s: &mut S| s.pressed = true));
    if s.soft {
        scroll = scroll.clip_fade(0.0, 0.0, 0.0, 16.0);
    }
    col().size(100.0, 200.0).child(el().h(40.0)).child(scroll)
}

#[test]
fn overflowing_scroll_content_stays_inside_the_box_as_it_scrolls() {
    let gpu = Gpu::headless();
    let size = (100, 200);
    let mut rt = Runtime::new(S::default(), view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let px = pixels(&gpu, &mut rt, size);
    assert_eq!(alpha(&px, 100, 50, 130), 255, "inside the box");
    assert_eq!(alpha(&px, 100, 50, 160), 0, "overflow below the box isn't drawn");
    assert!(rt.instances.iter().all(|i| i.fade[3] == 0), "clip-radius lane stays reserved");

    // Scrolled to the end, the content moves under a clip that stays put.
    rt.wheel(50.0, 90.0, -40.0);
    rt.frame(1.0 / 120.0);
    let px = pixels(&gpu, &mut rt, size);
    assert_eq!(alpha(&px, 100, 50, 45), 255, "top of the box");
    assert_eq!(alpha(&px, 100, 50, 135), 255, "bottom of the box");
    assert_eq!(alpha(&px, 100, 50, 20), 0, "content scrolled above the box isn't drawn");

    // Opened at the bottom, the top of the content is clipped too.
    let mut rt = Runtime::new(S { stick: true, ..S::default() }, view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let px = pixels(&gpu, &mut rt, size);
    assert_eq!(alpha(&px, 100, 50, 45), 255);
    assert_eq!(alpha(&px, 100, 50, 20), 0, "stick_bottom content above the box isn't drawn");
}

#[test]
fn a_press_outside_the_box_misses_clipped_content() {
    let mut rt = Runtime::new(S::default(), view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.pointer_down(50.0, 160.0);
    rt.pointer_up(50.0, 160.0);
    rt.frame(1.0 / 120.0);
    assert!(!rt.state.pressed, "the overflowing part of the child isn't hit");
    rt.pointer_down(50.0, 130.0);
    rt.pointer_up(50.0, 130.0);
    rt.frame(1.0 / 120.0);
    assert!(rt.state.pressed, "the visible part still is");
}

#[test]
fn an_explicit_soft_clip_still_wins() {
    let gpu = Gpu::headless();
    let mut rt = Runtime::new(S { soft: true, ..S::default() }, view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let px = pixels(&gpu, &mut rt, (100, 200));
    let edge = alpha(&px, 100, 50, 136);
    assert!(edge > 0 && edge < 128, "16 pt fade at the bottom edge: {edge}");
    assert_eq!(alpha(&px, 100, 50, 160), 0);
    assert!(rt.instances.iter().all(|i| i.fade[3] == 0));
}

#[test]
fn packed_fades_survive_group_layer_projection_without_double_application() {
    fn layered(state: &(f32, bool), _: &mut Cx<(f32, bool)>) -> El {
        let mut group = col().size(80.0, 64.0).opacity(state.0)
            .child(el().size(80.0, 32.0).fill(Color::WHITE))
            .child(el().size(80.0, 32.0).fill(Color::WHITE));
        if state.1 { group = group.clip_rounded(16.0); }
        el().size(128.0, 128.0).child(col().absolute(16.0, 16.0).size(80.0, 80.0)
            .clip_fade(0.0, 16.0, 0.0, 0.0)
            // Intersect before isolation: the composite must decode a nonzero origin offset.
            .child(col().absolute(0.0, 8.0).size(80.0, 64.0).clip_soft(0.0).child(group)))
    }
    let gpu = Gpu::headless();
    for (scale, rounded) in [(1.0, false), (2.0, false), (1.0, true), (2.0, true)] {
        let size = ((128.0 * scale) as u32, (128.0 * scale) as u32);
        let env = Env::new(true, scale);
        let mut plain = Runtime::new((1.0, rounded), layered, (128.0, 128.0), env);
        let mut isolated = Runtime::new((0.5, rounded), layered, (128.0, 128.0), env);
        plain.frame(0.0); isolated.frame(0.0);
        assert!(isolated.instances.iter().any(|i| i.params[1] == rune::render::KIND_LAYER));
        assert!(isolated.instances.iter().any(|i| i.fade[2] != 0), "exercise inherited origin offsets");
        assert_eq!(isolated.instances.iter().any(|i| i.fade[3] != 0), rounded);
        let a = pixels(&gpu, &mut plain, size);
        let b = pixels(&gpu, &mut isolated, size);
        assert!(a.chunks_exact(4).any(|p| p[3] > 0 && p[3] < 255));
        for (direct, group) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
            let expected = (f32::from(direct[3]) * 0.5).round() as u8;
            assert!(group[3].abs_diff(expected) <= 1, "layer changed fade coverage: {direct:?} / {group:?}");
        }
    }
}

#[test]
fn narrower_nested_edge_and_streaming_mask_survive_outer_fades() {
    use rune::render::unpack_fade;
    let gpu = Gpu::headless();
    for scale in [1.0, 2.0] {
        fn nested(outer: &bool, _: &mut Cx<bool>) -> El {
            col().size(80.0, 200.0).clip_fade(0.0, if *outer { 24.0 } else { 0.0 }, 0.0, 0.0)
                .child(el().h(40.0))
                .child(col().size(80.0, 80.0).clip_fade(0.0, 8.0, 0.0, 0.0)
                    .child(el().size(80.0, 80.0).fill(Color::WHITE)))
        }
        let size = ((80.0 * scale) as u32, (200.0 * scale) as u32);
        let env = Env::new(true, scale);
        let mut plain = Runtime::new(false, nested, (80.0, 200.0), env);
        let mut outer = Runtime::new(true, nested, (80.0, 200.0), env);
        plain.frame(0.0); outer.frame(0.0);
        let a = pixels(&gpu, &mut plain, size);
        let b = pixels(&gpu, &mut outer, size);
        assert_eq!(a, b, "8px inner edge remains inside the finished 24px ancestor ramp");
        assert!(b[(((40.0 * scale) as u32 * size.0 + 20) * 4 + 3) as usize] < 30);

        fn streaming(s: &(bool, f32), _: &mut Cx<(bool, f32)>) -> El {
            col().size(80.0, 200.0).clip_fade(0.0, 0.0, 0.0, if s.0 { 24.0 } else { 0.0 })
                .child(col().w_full().growth(rune::el::GrowthSpec { edge: rune::growth::edge::FAST_FEATHER, ..Default::default() })
                    .child(col().key("row").w_full().streaming(true)
                        .child(el().size(80.0, s.1).fill(Color::WHITE))))
        }
        let render = |faded| {
            let mut rt = Runtime::new((faded, 20.0), streaming, (80.0, 200.0), env);
            rt.frame(0.0);
            rt.update(|s, _| s.1 = 80.0);
            rt.frame(1.0 / 60.0);
            let instance = rt.instances.iter().find(|i| i.fill[3] == 1.0).unwrap();
            let (width, offset) = unpack_fade(instance.fade);
            assert!(width[3] > 0.0 && width[3] < 24.0 * scale);
            assert_eq!(offset[3], 0.0, "row_mask belongs to the growing row's bottom");
            pixels(&gpu, &mut rt, size)
        };
        assert_eq!(render(false), render(true), "streaming row mask survives a transcript's larger bottom fade");
    }
}

fn faded_rows(faded: &bool, _: &mut Cx<bool>) -> El {
    let row = || col().size(120.0, 20.0).clip_fade(0.0, 0.0, 8.0, 0.0)
        .child(text("MMMMMMMMMMMMMM").color(Color::WHITE));
    col().size(120.0, 100.0).clip_fade(0.0, if *faded { 16.0 } else { 0.0 }, 0.0, if *faded { 16.0 } else { 0.0 })
        .child(row()).child(el().h(20.0)).child(row()).child(el().h(20.0)).child(row())
}

#[test]
fn nested_row_text_keeps_full_alpha_in_the_middle_of_a_faded_list() {
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    for scale in [1.0, 2.0] {
        let (w, h) = ((120.0 * scale) as u32, (100.0 * scale) as u32);
        let target = Offscreen::new(&gpu.device, w, h);
        let mut render = |faded, old_bug| {
            let mut rt = Runtime::new(faded, faded_rows, (120.0, 100.0), Env::new(true, scale));
            rt.frame(0.0);
            if old_bug {
                for instance in &mut rt.instances { instance.fade[2] = 0; }
            }
            renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, (w, h));
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut encoder, &target.view, [0.0; 4]);
            target.copy(&mut encoder);
            gpu.queue.submit([encoder.finish()]);
            target.read(&gpu.device)
        };
        let plain = render(false, false);
        let faded = render(true, false);
        let broken = render(true, true);
        let middle = ((40.0 * scale) as usize * w as usize * 4)..((60.0 * scale) as usize * w as usize * 4);
        assert_eq!(plain[middle.clone()], faded[middle.clone()], "the row's own right fade must not restart top/bottom fades");
        let alpha = |pixels: &[u8]| pixels.chunks_exact(4).map(|p| u64::from(p[3])).sum::<u64>();
        assert!(alpha(&faded[middle.clone()]) > 0);
        assert!(alpha(&broken[middle.clone()]) < alpha(&faded[middle]) / 2, "fixture must catch the old washout");
        let top = 0..(20.0 * scale) as usize * w as usize * 4;
        assert!(alpha(&faded[top.clone()]) < alpha(&plain[top]), "the ancestor fade still acts at the list edge");
    }
}

#[test]
fn a_linear_fade_falls_in_proportion_to_distance_from_the_edge() {
    fn faded(linear: &bool, _: &mut Cx<bool>) -> El {
        let content = el().size(100.0, 100.0).fill(Color::WHITE);
        let clip = col().size(100.0, 100.0);
        if *linear { clip.clip_fade_linear(0.0, 0.0, 0.0, 40.0) } else { clip.clip_fade(0.0, 0.0, 0.0, 40.0) }.child(content)
    }
    let gpu = Gpu::headless();
    let mut linear = Runtime::new(true, faded, (100.0, 100.0), Env::new(true, 1.0));
    let mut smooth = Runtime::new(false, faded, (100.0, 100.0), Env::new(true, 1.0));
    linear.frame(0.0); smooth.frame(0.0);
    let bottom = |rt: &Runtime<bool>| rt.instances.iter().map(|i| rune::render::unpack_fade(i.fade).0[3]).find(|&w| w != 0.0);
    assert_eq!((bottom(&linear), bottom(&smooth)), (Some(-40.0), Some(40.0)), "a linear width packs negative");
    let (lin, eased) = (pixels(&gpu, &mut linear, (100, 100)), pixels(&gpu, &mut smooth, (100, 100)));
    // Row `y` has its centre 99.5 - y in from the bottom edge.
    for (y, x) in [(89, 0.2625), (79, 0.5125), (69, 0.7625)] {
        let a = alpha(&lin, 100, 50, y);
        assert!((f32::from(a) - x * 255.0).abs() <= 2.0, "row {y}: {a}, want {}", x * 255.0);
    }
    assert!(alpha(&eased, 100, 50, 89) < alpha(&lin, 100, 50, 89) - 20, "smoothstep stays lower near the edge");
    assert_eq!(alpha(&lin, 100, 50, 50), 255, "whole above the ramp");
}

/// CSS `overflow: hidden` cuts a box's content, never its own shadow (Locust's menus and dialogs drew none).
#[test]
fn a_rounded_clip_leaves_the_boxs_own_outer_shadow_whole() {
    use rune::render::{KIND_SHADOW, unpack_clip_radii};
    #[derive(Clone, Copy, PartialEq)]
    struct Case { clipped: bool, in_rounded: bool, opacity: f32 }
    fn view(c: &Case, _: &mut Cx<Case>) -> El {
        let mut card = el().key("card").size(80.0, 40.0).absolute(30.0, 20.0).radius(10.0).fill(Color::WHITE)
            .opacity(c.opacity)
            .box_shadow(rune::Shadow { y: 12.0, blur: 16.0, color: Color::BLACK, ..Default::default() });
        if c.clipped { card = card.clip_rounded(10.0); }
        // Wider than the card, so it shows whether the content is still cut.
        let card = card.child(el().key("inner").size(200.0, 40.0).fill(Color::WHITE));
        let page = el().size(140.0, 110.0).child(card);
        if c.in_rounded { page.radius(30.0).clip_rounded(30.0) } else { page }
    }
    let run = |c: Case| {
        let mut rt = Runtime::new(c, view, (140.0, 110.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0);
        rt
    };
    let shadow = |rt: &Runtime<Case>| *rt.instances.iter().find(|i| i.params[1] == KIND_SHADOW).expect("the card's shadow");
    let plain = Case { clipped: false, in_rounded: false, opacity: 1.0 };

    let (free, cut) = (run(plain), run(Case { clipped: true, ..plain }));
    let (a, b) = (shadow(&free), shadow(&cut));
    assert_eq!((a.rect, a.radii, a.fill, a.clip, a.fade), (b.rect, b.radii, b.fill, b.clip, b.fade), "the same shadow as an unclipped card's");
    let inner = cut.instances.iter().find(|i| i.rect[2] == 200.0).expect("the content");
    assert_eq!(inner.clip, [30.0, 20.0, 110.0, 60.0], "the content is still cut to the card");
    assert_eq!(unpack_clip_radii(inner.fade[3]), [10.0; 4]);

    // A rounded page around it still cuts the shadow, with the page's own corners.
    let paged = run(Case { clipped: true, in_rounded: true, ..plain });
    let s = shadow(&paged);
    assert_eq!((s.clip, unpack_clip_radii(s.fade[3])), ([0.0, 0.0, 140.0, 110.0], [30.0; 4]));

    // Half faded, the card is one layer; its shadow takes the opacity once and leaves the card's middle clear.
    let faded = run(Case { clipped: true, opacity: 0.5, ..plain });
    let s = shadow(&faded);
    assert!((s.fill[3] - a.fill[3] * 0.5).abs() < 0.01, "{} beside {}", s.fill[3], a.fill[3]);
    assert_ne!(s.uv, [0.0; 4], "a hole where the card is");

    // And on the screen: under the card's bottom edge there is ink.
    let gpu = Gpu::headless();
    let mut rt = cut;
    let px = pixels(&gpu, &mut rt, (140, 110));
    assert!(alpha(&px, 140, 70, 72) > 60, "no shadow is drawn below the card");
}

/// Two one-line fields 100 pt wide with 10 pt of room at each side: a hint that fits and one that doesn't.
fn hints(_: &(), _: &mut Cx<()>) -> El {
    let field = |key: &str, hint: &str| {
        text_input(&TextEdit::new(""), TextStyle::new(14.0, 400.0).lh(20.0)).key(key).w(100.0).px(10.0)
            .single_line().placeholder(hint, Color::WHITE)
    };
    col().size(300.0, 100.0)
        .child(field("short", "Why?"))
        .child(el().h(20.0))
        .child(field("long", "Say why, if you would like to: it goes to the agent"))
}

#[test]
fn a_one_line_fields_hint_stays_inside_the_field() {
    // 29 Dec: the hint of an empty field ran over its own edge and the buttons beside it.
    let gpu = Gpu::headless();
    let mut rt = Runtime::new((), hints, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let rects = ["short", "long"].map(|key| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect);
    let px = pixels(&gpu, &mut rt, (300, 100));
    let ink = |rect: [f32; 4], from: f32, to: f32| {
        (rect[1] as u32..(rect[1] + rect[3]) as u32).any(|y| (from as u32..to as u32).any(|x| alpha(&px, 300, x, y) > 0))
    };
    for (rect, reaches) in rects.into_iter().zip([false, true]) {
        assert_eq!([rect[0], rect[2]], [0.0, 100.0]);
        assert!(ink(rect, 10.0, 30.0), "the hint is drawn: {rect:?}");
        assert_eq!(ink(rect, 70.0, 90.0), reaches, "up to the field's inner edge: {rect:?}");
        assert!(!ink(rect, 90.0, 300.0), "and nothing past it: {rect:?}");
    }
}
