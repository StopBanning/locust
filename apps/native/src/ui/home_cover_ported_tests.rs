//! HomeCover's machine, glass and sleeper ported from Electron (main 3f8b2e0b2): the bezel's gradient and shadow, the
//! glass's tube and its inner ring, the sleeper's three z's on their own rises, and the rest that holds them. Drawn
//! headless through Home's real build and the window's own poll (`crate::poll` -> `poll_cover`), and read off the
//! frame. Every value is read from `shell.css` and `tokens.css` here (each rule read below is the same at 3f8b2e0b2;
//! the line each comment names is main's), and the cover's grid from HomeCover.tsx.
use super::*;
use crate::look::controls::Look;
use rune::{Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COVER_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/HomeCover.tsx");

/// The declarations of the first rule that opens with `selector {` at the start of a line.
fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.find(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find("\n}").unwrap()]
}

/// One declaration's value, which may run over several lines, in that rule.
fn decl(selector: &str, prop: &str) -> String {
    let body = rule(selector);
    let at = body.find(&format!("\n  {prop}:")).unwrap_or_else(|| panic!("{selector} has no {prop}"));
    let rest = &body[at + prop.len() + 4..];
    rest[..rest.find(';').unwrap()].split_whitespace().collect::<Vec<_>>().join(" ")
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

/// `NNpx`, `NN%` or `calc(NNpx * var(--lc-cover-k))` as a number (the px, the share, or the px before k).
fn number(v: &str) -> f32 {
    let v = v.trim().trim_start_matches("calc(");
    v.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next().unwrap().parse().unwrap_or_else(|_| panic!("{v}"))
}

/// A box-shadow list as (inset, x, y, blur, spread, token).
fn shadows(v: &str) -> Vec<(bool, f32, f32, f32, f32, String)> {
    v.split("), ")
        .map(|one| {
            let one = if one.ends_with(')') { one.to_owned() } else { format!("{one})") };
            let inset = one.starts_with("inset ");
            let parts: Vec<&str> = one.trim_start_matches("inset ").split_whitespace().collect();
            let lengths: Vec<f32> = parts[..parts.len() - 1].iter().map(|p| number(p)).collect();
            let at = |i: usize| lengths.get(i).copied().unwrap_or(0.0);
            (inset, at(0), at(1), at(2), at(3), token(parts[parts.len() - 1]).to_owned())
        })
        .collect()
}

/// The cover's machine in its own units, from HomeCover.tsx's `COVER_MACHINE`.
fn machine_width() -> f32 {
    let at = COVER_TSX.find("COVER_MACHINE = { x: 200, y: 86, width: ").expect("COVER_MACHINE in HomeCover.tsx");
    number(&COVER_TSX[at + "COVER_MACHINE = { x: 200, y: 86, width: ".len()..])
}

/// A drawn colour's sRGB channels, 0 to 255 (rune keeps colours linear; CSS writes them in sRGB).
fn srgb(c: rune::Color) -> [f32; 3] {
    let h = c.hex();
    [1, 3, 5].map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f32)
}

fn same(a: [f32; 4], b: rune::Color) -> bool {
    (a[0] - b.r).abs() < 2e-3 && (a[1] - b.g).abs() < 2e-3 && (a[2] - b.b).abs() < 2e-3 && (a[3] - b.a).abs() < 2e-3
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

/// Home with its cover on and the tube off (no lighting in the way), in front or not, through the window's poll.
fn home(focused: bool, reduced: bool) -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s.settings_panel.agents = Some(Vec::new());
    s.settings_panel.settings.tube = "off".into();
    s.reduced_motion.set(reduced);
    s.window_focused = focused;
    s.appearance = Some(true);
    let mut rt = Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), (1215.0, 1600.0), Env::new(true, 1.0));
    rt.poll = Some(crate::poll);
    settle(&mut rt);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"))
}

/// The cover's drawn scale, `--lc-cover-k`, read from the machine as drawn.
fn k(rt: &Runtime<State>) -> f32 {
    info(rt, "home-cover-machine").rect[2] / machine_width()
}

/// The gradient segments an element paints: (t0, colour at t0, t1, colour at t1, uv).
fn segments(rt: &Runtime<State>, key: &str) -> Vec<(f32, [f32; 4], f32, [f32; 4], [f32; 4])> {
    let r = info(rt, key).rect;
    rt.instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_RADIAL)
        // The element's own box, snapped to whole pixels as painted (a child's gradient inside it is not its own).
        .filter(|i| (0..4).all(|n| (i.rect[n] - r[n]).abs() < 1.0))
        .map(|i| (i.params[0] % 2.0, i.fill, i.params[3] % 2.0, i.border, i.uv))
        .collect()
}

#[test]
fn the_glass_is_a_radial_tube_hot_at_its_middle_cold_at_its_edge() {
    let rt = home(false, false);
    let l = Look::new(true);
    // shell.css:5112 `.lc-cover__glass`: `radial-gradient(130% 100% at 50% 40%, hot 0%, mid 58%, cold 100%)`.
    let bg = decl(".lc-cover__glass", "background");
    let inner = bg.trim_start_matches("radial-gradient(").trim_end_matches(')').trim();
    let parts: Vec<&str> = inner.split(", ").collect();
    let shape: Vec<f32> = parts[0].split_whitespace().filter(|p| p.ends_with('%')).map(number).collect();
    assert_eq!(shape.len(), 4, "{}", parts[0]);
    let glass = info(&rt, "home-cover-glass").rect;
    let segs = segments(&rt, "home-cover-glass");
    assert!(!segs.is_empty(), "the glass paints a gradient: {glass:?} {:?}", rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_RADIAL).map(|i| (i.rect, i.uv)).collect::<Vec<_>>());
    // The ellipse's percentages are of the padding box (`background-origin: padding-box`), inside the 1px border.
    let border = number(&decl(".lc-cover__glass", "border"));
    let (pw, ph) = (glass[2] - 2.0 * border, glass[3] - 2.0 * border);
    let whole = segs.iter().find(|s| s.4[2] > 0.0 && near(s.4[2], shape[0] / 100.0 * pw)).unwrap_or_else(|| panic!("a segment over the whole glass: {segs:?} on {glass:?}"));
    assert!(near(whole.4[3], shape[1] / 100.0 * ph), "the ellipse is 100% of the glass tall: {:?}", whole.4);
    let stops: Vec<(f32, rune::Color)> = parts[1..]
        .iter()
        .map(|p| {
            let (colour, at) = p.rsplit_once(' ').unwrap();
            (number(at) / 100.0, l.c(token(colour)))
        })
        .collect();
    assert_eq!(stops.len(), 3);
    for (at, colour) in stops {
        let drawn = segs.iter().find_map(|s| if (s.0 - at).abs() < 1e-3 { Some(s.1) } else if (s.2 - at).abs() < 1e-3 { Some(s.3) } else { None });
        let drawn = drawn.unwrap_or_else(|| panic!("no stop at {at}: {segs:?}"));
        assert!(same(drawn, colour), "stop {at}: {drawn:?} against {colour:?}");
    }
    // The centre: 50% across, 40% down (rect-local, on the segment that covers the glass).
    let full = segs.iter().find(|s| (s.2 - 1.0).abs() < 1e-3).expect("the last segment");
    assert!(near(full.4[0], border + shape[2] / 100.0 * pw) && near(full.4[1], border + shape[3] / 100.0 * ph), "centred at 50% 40%: {:?}", full.4);
}

#[test]
fn the_glass_has_its_inner_glow_ring_and_cold_shadow() {
    let rt = home(false, false);
    let l = Look::new(true);
    // shell.css:5112: `box-shadow: inset 0 0 0 1px var(--lc-boot-glow-soft), inset 0 2px 14px var(--lc-boot-screen-cold)`.
    let want = shadows(&decl(".lc-cover__glass", "box-shadow"));
    assert_eq!(want.len(), 2);
    let pose = rt.presented_pose("home-cover-glass").expect("the glass");
    let drawn = pose.shadows();
    assert_eq!(drawn.len(), want.len(), "{drawn:?}");
    for (s, (inset, x, y, blur, spread, colour)) in drawn.iter().zip(&want) {
        assert_eq!(s.inset, *inset);
        assert_eq!((s.x, s.y, s.blur, s.spread), (*x, *y, *blur, *spread));
        let c = l.c(colour);
        assert!(same([s.color.r, s.color.g, s.color.b, s.color.a], c), "{colour}: {:?}", s.color);
    }
}

#[test]
fn the_bezel_is_lit_from_the_top_and_stands_on_the_window_shadow() {
    let rt = home(false, false);
    let l = Look::new(true);
    // shell.css:5102 `.lc-cover__machine`: `linear-gradient(170deg, var(--lc-boot-bezel-hi) 8%, var(--lc-boot-bezel-lo) 100%)`.
    let bg = decl(".lc-cover__machine", "background");
    let inner = bg.trim_start_matches("linear-gradient(").trim_end_matches(')');
    let parts: Vec<&str> = inner.split(", ").collect();
    let angle = number(parts[0]).to_radians();
    let segs = segments(&rt, "home-cover-machine");
    assert!(!segs.is_empty(), "the bezel paints a gradient");
    for s in &segs {
        assert_eq!(s.4[2], 0.0, "a linear gradient");
        let drawn = s.4[0].atan2(-s.4[1]);
        assert!((drawn - angle).abs() < 1e-3, "{}deg against {}deg", drawn.to_degrees(), angle.to_degrees());
    }
    for p in &parts[1..] {
        let (colour, at) = p.rsplit_once(' ').unwrap();
        let (at, colour) = (number(at) / 100.0, l.c(token(colour)));
        let drawn = segs.iter().find_map(|s| if (s.0 - at).abs() < 1e-3 { Some(s.1) } else if (s.2 - at).abs() < 1e-3 { Some(s.3) } else { None });
        let drawn = drawn.unwrap_or_else(|| panic!("no stop at {at}: {segs:?}"));
        assert!(same(drawn, colour), "stop {at}: {drawn:?}");
    }
    // `box-shadow: var(--lc-shadow-window)` (tokens.css).
    assert_eq!(token(&decl(".lc-cover__machine", "box-shadow")), "shadow-window");
    let pose = rt.presented_pose("home-cover-machine").expect("the machine");
    let want = l.t.shadows("shadow-window");
    assert!(!want.is_empty());
    assert_eq!(pose.shadows().len(), want.len());
    for (s, w) in pose.shadows().iter().zip(&want) {
        assert_eq!((s.inset, s.x, s.y, s.blur, s.spread), (w.inset, w.x, w.y, w.blur, w.spread));
        assert!(same([s.color.r, s.color.g, s.color.b, s.color.a], w.color));
    }
}

/// `lcCoverZzz` read from shell.css: its keyframes as (share, opacity, Some((x, y)) where a transform is given).
fn zzz_keyframes() -> Vec<(f32, Option<f32>, Option<(f32, f32)>)> {
    let at = SHELL.find("@keyframes lcCoverZzz {").expect("lcCoverZzz");
    let body = &SHELL[at..at + SHELL[at..].find("\n}").unwrap()];
    let mut out = Vec::new();
    for block in body.split('}').filter(|b| b.contains('%')) {
        let (head, decls) = block.rsplit_once('{').unwrap();
        let share = number(head.trim().rsplit('\n').next().unwrap().trim()) / 100.0;
        let opacity = decls.split("opacity:").nth(1).map(|v| number(v.trim()));
        let moved = decls.split("translate(").nth(1).map(|v| {
            let (x, y) = v.split_once("), ").map_or((v, "0"), |(a, b)| (a, b));
            if v.starts_with("0, 0") { (0.0, 0.0) } else { (number(x), number(y)) }
        });
        out.push((share, opacity, moved));
    }
    out
}

/// Where Electron has a z `t` seconds into its loop (`steps(36)` within each keyframe interval), from the CSS alone.
fn electron_z(frames: &[(f32, Option<f32>, Option<(f32, f32)>)], period: f32, steps: f32, t: f32) -> (f32, f32, f32) {
    let p = (t / period).rem_euclid(1.0);
    let step = |u: f32| ((u * steps).floor() / steps).clamp(0.0, 1.0);
    let track = |pick: &dyn Fn(&(f32, Option<f32>, Option<(f32, f32)>)) -> Option<f32>| {
        let pts: Vec<(f32, f32)> = frames.iter().filter_map(|f| pick(f).map(|v| (f.0, v))).collect();
        let k = pts.windows(2).position(|w| p < w[1].0).unwrap_or(pts.len() - 2);
        let ((a, va), (b, vb)) = (pts[k], pts[k + 1]);
        va + (vb - va) * step((p - a) / (b - a))
    };
    (track(&|f| f.1), track(&|f| f.2.map(|m| m.0)), track(&|f| f.2.map(|m| m.1)))
}

/// Puts the cover's clock at `seconds`, held, and lets the window's poll place the z's.
fn clock_at(rt: &mut Runtime<State>, seconds: f64) {
    super::COVER_CLOCK.with(|clock| clock.set(Some(1000.0)));
    rt.update(move |s, _| s.home.cover_clock = locust_core::cover_script::CoverClock::at(seconds));
    rt.frame(0.0);
    rt.frame(0.0);
}

#[test]
fn the_sleeper_says_zzz_in_three_mono_zs_each_rising_on_its_own_path() {
    let mut rt = home(false, false);
    clock_at(&mut rt, 0.0);
    let k = k(&rt);
    let face = info(&rt, "home-cover-face-sable").rect;
    let zzz = info(&rt, "home-cover-zzz").rect;
    // shell.css:5183 `.lc-cover__zzz`: `right: -4%; top: 6%; width: 34%; height: 40%` of the face.
    let (right, top, width, height) =
        (number(&decl(".lc-cover__zzz", "right")), number(&decl(".lc-cover__zzz", "top")), number(&decl(".lc-cover__zzz", "width")), number(&decl(".lc-cover__zzz", "height")));
    assert!(near(zzz[2], width / 100.0 * face[2]) && near(zzz[3], height / 100.0 * face[3]), "{zzz:?} on {face:?}");
    assert!(near(zzz[0] + zzz[2], face[0] + face[2] - right / 100.0 * face[2]), "right: -4%");
    assert!(near(zzz[1], face[1] + top / 100.0 * face[3]), "top: 6%");
    // `.lc-cover__zzz i`: 12px * k; :nth-child(2) 15px, :nth-child(3) 18px; each stands on the box's bottom-left.
    let sizes = [
        number(&decl(".lc-cover__zzz i", "font-size")),
        number(&decl(".lc-cover__zzz i:nth-child(2)", "font-size")),
        number(&decl(".lc-cover__zzz i:nth-child(3)", "font-size")),
    ];
    let ink = locust_core::bot_spec::parse_css_rgba(&decl(".lc-cover__zzz", "color")).unwrap();
    for (i, px) in sizes.iter().enumerate() {
        let z = info(&rt, &format!("home-cover-z-{i}"));
        assert_eq!(z.text.as_deref(), Some("z"));
        assert!((z.rect[3] - px * k).abs() < 0.05, "z {i} is {px} * k tall (line-height: 1): {:?}", z.rect);
        assert!(near(z.rect[0], zzz[0]) && near(z.rect[1] + z.rect[3], zzz[1] + zzz[3]), "z {i} at the box's bottom-left");
        let c = z.text_color.unwrap();
        for (drawn, want) in srgb(c).iter().zip(ink) {
            assert!((drawn - want as f32).abs() < 1.5, "z {i}: {c:?} against hsl(190, 100%, 80%) {ink:?}");
        }
    }
}

#[test]
fn each_z_wears_its_own_cyan_glow() {
    let mut rt = home(false, false);
    clock_at(&mut rt, 1.0);
    let k = k(&rt);
    // shell.css:5183: `text-shadow: 0 0 calc(6px * var(--lc-cover-k)) hsla(192, 100%, 58%, 0.75)`.
    let shadow = decl(".lc-cover__zzz", "text-shadow");
    let (lengths, colour) = shadow.split_once(" hsla(").unwrap();
    let blur = number(lengths.split_whitespace().nth(2).unwrap());
    let glow = locust_core::bot_spec::parse_css_rgba(&format!("hsla({colour}")).unwrap();
    for i in 0..3 {
        let z = info(&rt, &format!("home-cover-z-{i}"));
        let g = info(&rt, &format!("home-cover-z-{i}-glow"));
        assert_eq!(g.rect, z.rect, "the glow lies under its z");
        assert_eq!(g.opacity, z.opacity, "and fades with it");
        let c = g.text_color.unwrap();
        for (drawn, want) in srgb(c).iter().zip(glow) {
            assert!((drawn - want as f32).abs() < 1.5, "z {i}'s glow {c:?} against {glow:?}");
        }
        assert!((c.a - glow[3] as f32).abs() < 0.01, "at 0.75");
        assert!(g.blur > 0.0 && z.blur == 0.0, "only the glow is blurred");
        assert!((g.blur - 3.0 * blur / 2.0 * k).abs() < 0.05 || (g.blur - blur / 2.0 * k).abs() < 0.05, "a {blur}k blur radius: {}", g.blur);
    }
}

#[test]
fn the_zs_rise_and_fade_on_lc_cover_zzzs_steps_one_point_two_seconds_apart() {
    let mut rt = home(false, false);
    clock_at(&mut rt, 0.0);
    let k = k(&rt);
    let frames = zzz_keyframes();
    assert_eq!(frames.len(), 4, "{frames:?}");
    // `.lc-cover__zzz i`: `animation: lcCoverZzz 3.6s steps(36) infinite`; delays 1.2s and 2.4s on the second and third.
    let anim = decl(".lc-cover__zzz i", "animation");
    let mut words = anim.split_whitespace();
    assert_eq!(words.next(), Some("lcCoverZzz"));
    let period = number(words.next().unwrap());
    let steps = number(words.next().unwrap().trim_start_matches("steps("));
    let delays = [0.0, number(&decl(".lc-cover__zzz i:nth-child(2)", "animation-delay")), number(&decl(".lc-cover__zzz i:nth-child(3)", "animation-delay"))];
    let rest: Vec<[f32; 4]> = (0..3).map(|i| info(&rt, &format!("home-cover-z-{i}")).rect).collect();
    // Off the steps' own instants, where float error could read either side of a jump.
    for t in [0.057_f32, 0.307, 0.613, 1.007, 1.263, 1.907, 2.513, 3.007, 3.509, 4.411, 6.103] {
        clock_at(&mut rt, f64::from(t));
        for i in 0..3 {
            let z = info(&rt, &format!("home-cover-z-{i}"));
            let (opacity, dx, dy) = if t < delays[i] { (0.0, 0.0, 0.0) } else { electron_z(&frames, period, steps, t - delays[i]) };
            assert!((z.opacity - opacity).abs() < 0.01, "t {t}, z {i}: opacity {} against Electron's {opacity}", z.opacity);
            assert!(near(z.rect[0] - rest[i][0], dx * k) && near(z.rect[1] - rest[i][1], dy * k), "t {t}, z {i}: moved {:?} against ({}, {})", [z.rect[0] - rest[i][0], z.rect[1] - rest[i][1]], dx * k, dy * k);
        }
    }
}

#[test]
fn with_reduced_motion_the_zs_stand_still_along_their_path_at_0_7() {
    let mut rt = home(false, true);
    clock_at(&mut rt, 2.0);
    let k = k(&rt);
    let zzz = info(&rt, "home-cover-zzz").rect;
    // The `prefers-reduced-motion` rule after `.lc-cover__zzz.is-resting i`: no animation, opacity 0.7, the second at
    // translate(8k, -14k), the third at translate(16k, -30k).
    let at = SHELL.find("@media (prefers-reduced-motion: reduce) {\n  .lc-cover__zzz i {").unwrap();
    let reduced = &SHELL[at..at + SHELL[at..].find("\n}\n").unwrap()];
    let opacity = number(reduced.split("opacity:").nth(1).unwrap().trim());
    let moved: Vec<(f32, f32)> = reduced
        .split("translate(")
        .skip(1)
        .map(|v| {
            let (x, y) = v.split_once("), ").unwrap();
            (number(x), number(y))
        })
        .collect();
    assert_eq!(moved.len(), 2);
    let want = [(0.0, 0.0), moved[0], moved[1]];
    for (i, (dx, dy)) in want.iter().enumerate() {
        let z = info(&rt, &format!("home-cover-z-{i}"));
        assert!((z.opacity - opacity).abs() < 0.01, "z {i}: {}", z.opacity);
        assert!(near(z.rect[0] - zzz[0], dx * k) && near(z.rect[1] + z.rect[3] - (zzz[1] + zzz[3]), dy * k), "z {i}: {:?}", z.rect);
    }
}

// case: one class holds the cover and its descendants including pseudo-elements
#[test]
fn a_resting_cover_holds_the_float_and_the_zs_where_they_are() {
    // shell.css:5168 `.lc-cover.is-paused * { animation-play-state: paused !important }`, and :5505 the float held.
    assert!(SHELL.contains(".lc-cover.is-paused,\n.lc-cover.is-paused *,\n.lc-cover.is-paused *::before,\n.lc-cover.is-paused *::after {\n  animation-play-state: paused !important;"));
    assert!(SHELL.contains(".lc-bot.is-floating.is-resting,"));
    let ghost = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("home-cover-bot-wren-"))).expect("the ghost").rect;
    let z = |rt: &Runtime<State>| info(rt, "home-cover-z-0");
    // Behind other windows (not focused): the cover is on but rests.
    let mut rt = home(false, false);
    clock_at(&mut rt, 0.4);
    let (held_ghost, held_z) = (ghost(&rt), z(&rt));
    for _ in 0..20 {
        rt.frame(0.1);
    }
    super::COVER_CLOCK.with(|clock| clock.set(Some(1002.0)));
    rt.frame(0.0);
    rt.frame(0.0);
    // Held to a 64th of a pixel (layout's own rounding); the float travels 6% of the face, about 4px.
    let now = ghost(&rt);
    assert!((0..4).all(|i| (now[i] - held_ghost[i]).abs() < 0.02), "the float holds: {now:?} against {held_ghost:?}");
    let now = z(&rt);
    assert!((0..4).all(|i| (now.rect[i] - held_z.rect[i]).abs() < 0.02) && now.opacity == held_z.opacity, "and the z's hold: {:?} against {:?}", now.rect, held_z.rect);
    // In front, the same cover moves on.
    let mut rt = home(true, false);
    let start = ghost(&rt);
    let mut moved = false;
    for _ in 0..20 {
        rt.frame(0.1);
        moved |= ghost(&rt) != start;
    }
    assert!(moved, "in front, the ghost floats");
}

#[test]
fn the_ghost_floats_six_percent_of_its_height_and_no_further() {
    // case: shell.css:5387 lcBotFloat -- translateY to -6% of the bot's own height at the top of its 3.8 s bob.
    assert!(SHELL.contains("  50% {\n    transform: translateY(-6%);"));
    let ghost = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("home-cover-bot-wren-"))).expect("the ghost").rect;
    let mut rt = home(true, false);
    let start = ghost(&rt);
    let size = start[3];
    let (mut highest, mut lowest) = (start[1], start[1]);
    for _ in 0..80 {
        rt.frame(0.05);
        let y = ghost(&rt)[1];
        highest = highest.min(y);
        lowest = lowest.max(y);
    }
    let travel = lowest - highest;
    assert!((travel - 0.06 * size).abs() <= 0.01 * size, "the bob spans {travel} of a {size} face: lcBotFloat's 6% is {}", 0.06 * size);
}

// case: HomeCover.tsx:387–400,533; coverScript.ts's Pleased beat. A click on the
// awake sleeper draws app-green carets, then returns to quiet cyan bars at expiry.
#[test]
fn a_press_on_the_awake_sleeper_draws_pleased_carets_until_the_beat_expires() {
    use locust_core::bot_spec::Phosphor;
    COVER_CLOCK.with(|clock| clock.set(Some(1000.0)));
    let mut s = State::default();
    s.demo = true;
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s.appearance = Some(true);
    s.settings_panel.agents = Some(Vec::new());
    s.settings_panel.settings.tube = "off".into();
    s.reduced_motion.set(true);
    s.home.cover_sleeper.awake = true;
    let mut rt = Runtime::new(s, |s, _| {
        let l = crate::look::controls::Look::new(true);
        col().w(760.0).child(cover(s, &l, None))
    }, (1215.0, 1600.0), Env::new(true, 1.0));
    rt.poll = Some(|s, _, tx| super::poll_cover(s, tx));
    settle(&mut rt);
    let sleeper = || DRAWN_COVER.with(|cast| cast.borrow().iter().find(|mate| mate.key == "sable").unwrap().clone());
    assert_eq!(sleeper().beat, "watching");
    let [x, y, w, h] = info(&rt, "home-cover-face-sable").rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    let pleased = sleeper();
    assert_eq!(pleased.beat, "pleased", "the actual sleeper press starts its pleased beat");
    assert_eq!(pleased.eyes, Some(["^".to_owned(), "^".to_owned()]));
    assert_eq!(pleased.tone, Phosphor::Green);
    assert!(rt.wake_deadline().is_some(), "the finite pleased beat schedules its last frame");
    COVER_CLOCK.with(|clock| clock.set(Some(1001.0)));
    rt.frame(1.0);
    assert_eq!(sleeper().beat, "pleased", "an intervening frame is still green");
    COVER_CLOCK.with(|clock| clock.set(Some(1002.0)));
    rt.frame(1.0);
    assert_eq!(sleeper().beat, "watching", "the last frame returns the sleeper to its resting eyes");
    assert_eq!(sleeper().tone, Phosphor::Cyan);
    assert_eq!(rt.wake_deadline(), None, "the held cover asks for no frame after the finite beat");
    COVER_CLOCK.with(|clock| clock.set(None));
}

// case: notifies canvas clocks on pause and resume and removes listeners on unmount
// Electron: apps/desktop/src/renderer/src/the-home-cover-rests-after-inactivity.test.ts:120.
// The window guard replaces the web hook's unmount; shell.css:5168 and :5505 own resting paint.
#[test]
fn the_home_poll_holds_resumes_and_releases_the_cover_clock() {
    super::COVER_CLOCK.with(|clock| clock.set(Some(1000.0)));
    let mut rt = Runtime::new(home(true, false).state, |s, _| {
        if crate::pages::is(s, crate::pages::Page::Home) { home_view(s, &Palette::new(true)) } else { col() }
    }, (1215.0, 1600.0), Env::new(true, 1.0));
    rt.poll = Some(crate::poll);
    rt.update(|s, _| {
        s.home.cover_clock = locust_core::cover_script::CoverClock::at(0.0);
        s.window_focused = true;
    });
    rt.frame(0.0);
    super::COVER_CLOCK.with(|clock| clock.set(Some(1001.0)));
    rt.update(|s, _| s.window_focused = false);
    rt.frame(0.0);
    assert_eq!(rt.state.home.cover_clock.elapsed(1003.0), 1.0, "an away cover banks its canvas time");
    super::COVER_CLOCK.with(|clock| clock.set(Some(1003.0)));
    rt.update(|s, _| s.window_focused = true);
    rt.frame(0.0);
    assert_eq!(rt.state.home.cover_clock.elapsed(1004.0), 2.0, "return resumes from the banked canvas time");
    super::COVER_CLOCK.with(|clock| clock.set(Some(1004.0)));
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Board));
    rt.frame(0.0);
    assert_eq!(rt.state.home.cover_clock.elapsed(1010.0), 2.0, "a hidden Home no longer ticks its canvas clock");
    super::COVER_CLOCK.with(|clock| clock.set(None));
}

#[test]
fn the_home_glass_scan_uses_electrons_first_stripe_and_ink() {
    let rt = home(false, false);
    let rect = info(&rt, "home-cover-scan").rect;
    let glass = info(&rt, "home-cover-glass").rect;
    let edge = number(&decl(".lc-cover__glass", "border"));
    // shell.css:5131–5142: the absolute inset 0 starts inside the glass's cold border (:5120).
    assert!(near(rect[0], glass[0] + edge) && near(rect[1], glass[1] + edge)
        && near(rect[2], glass[2] - 2.0 * edge) && near(rect[3], glass[3] - 2.0 * edge),
        "scan {rect:?} belongs inside the {edge}px cold border of glass {glass:?}");
    // shell.css:5131–5142 and tokens.css:430 at 3f8b2e0b2: repeating 0..1px of boot-scan, 1..3px clear.
    let background = decl(".lc-cover__scan", "background");
    let parts: Vec<_> = background
        .trim_start_matches("repeating-linear-gradient(")
        .trim_end_matches(')')
        .split(", ")
        .collect();
    let (colour, start) = parts[1].rsplit_once(' ').unwrap();
    let start = number(start);
    let end = number(parts[2].rsplit_once(' ').unwrap().1);
    let pitch = number(parts[4].trim().rsplit_once(' ').unwrap().1);
    let ([w, h], drawn) = DRAWN_COVER_SCAN.with(|seen| seen.borrow().clone()).expect("the mounted scanner handed a shape to the canvas");
    assert!(near(rect[2], w) && near(rect[3], h), "scan shape {w}×{h} must span the mounted glass {rect:?}");
    let ink = Look::new(true).c(token(colour));
    let mut expected = rune::Shape::new().view_box(w, h);
    let mut at = start;
    while at < h {
        let lower = at + (end - start);
        expected = expected.fill(vec![[0.0, at], [w, at], [w, lower], [0.0, lower]], ink);
        at += pitch;
    }
    assert!(drawn == expected, "the mounted scanner must use CSS's {colour}, {start}..{end}px stripe and {pitch}px pitch");
}

#[test]
fn the_home_teammate_card_mounts_the_same_rig_whether_idle_or_working() {
    // HomeTeam.tsx:103–125 at 3f8b2e0b2 uses one 34px TeammateBot, with activity set from mate.working.
    let mut state = State::default();
    crate::scenes::home_cover_scene(&mut state);
    state.demo = true;
    let slot = "home-card-face-codec";
    let mut rt = Runtime::new(state, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let bot = info(&rt, "bot-home-card-face-codec");
    assert!(bot.path.contains("home-card-codec"), "{bot:?}");
    assert!(near(bot.rect[2], 34.0) && near(bot.rect[3], 34.0), "{bot:?}");
    let idle = rt.state.bot_stage.face_key(slot).expect("Home's plain teammate tile has a rig");
    let idle_pose = rt.state.bot_stage.drawn_pose(slot).expect("Home's plain teammate tile is drawn by the rig");
    assert!(!idle.contains("working"), "{idle}");
    rt.update(|s, _| s.teammates.iter_mut().find(|t| t.id == "codec").unwrap().busy = true);
    for frame in 1..=45 {
        rt.update(move |s, tx| { s.bot_stage.poll(f64::from(frame) / 30.0, false, true, tx); });
        rt.frame(1.0 / 30.0);
    }
    assert_ne!(rt.state.bot_stage.drawn_pose(slot), Some(idle_pose), "the working rig must move");
    assert!(rt.state.bot_stage.face_key(slot).is_some_and(|key| key.contains("working")), "the same card must hand its working state to the rig");
    assert!(info(&rt, "bot-home-card-face-codec").path.contains("home-card-codec"));
}

#[test]
fn home_cards_keep_the_same_live_slot_when_plush_is_selected() {
    // HomeTeam.tsx:123–125 mounts TeammateBot; Bot.tsx:2217–2219,2346 and 2517 draw the chosen material.
    let mut state = State::default();
    crate::scenes::home_cover_scene(&mut state);
    state.demo = true;
    let mut rt = Runtime::new(state, crate::view, (1219.0, 800.0), Env::new(false, 1.0));
    settle(&mut rt);
    let slot = "home-card-face-codec";
    let key = "bot-home-card-face-codec";
    let path = info(&rt, key).path;
    assert_eq!(rt.state.bot_stage.drawn_plush(slot), Some(false));
    rt.update(|s, _| s.settings_panel.settings.plush = true);
    settle(&mut rt);
    assert_eq!(rt.state.bot_stage.drawn_plush(slot), Some(true));
    assert_eq!(info(&rt, key).path, path, "the card stays in its own place while changing material");
}
