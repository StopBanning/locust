//! The way down's look against Electron at main 3f8b2e0b2: shell.css `.lc-jumpdown` (:19140-19165 at 3f8b2e0b2) and
//! `.lc-dots` / `@keyframes lcDots` (:10439-10471); the rules are the same text in this tree's shell.css, which the
//! tests read. Electron's three cases for the way down are in jump_way_down_tests.rs; these measure what its stylesheet
//! decides, through the button as the window draws it.
use super::*;
use rune::Color;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration of the last rule written for `selector` that sets `prop`, comments taken out.
fn css(selector: &str, prop: &str) -> String {
    let head = format!("\n{selector} {{");
    let mut before = SHELL.len();
    while let Some(at) = SHELL[..before].rfind(&head) {
        let rest = &SHELL[at + head.len()..];
        let mut body = rest[..rest.find('}').unwrap()].to_owned();
        while let Some(open) = body.find("/*") {
            let close = body[open..].find("*/").map_or(body.len(), |c| open + c + 2);
            body.replace_range(open..close, "");
        }
        if let Some(value) = body.split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
            return value.trim().to_owned();
        }
        before = at;
    }
    panic!("no {prop} in {selector}")
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-")?.strip_suffix(')')
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&crate::look::tokens(true).raw(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

fn seconds(value: &str) -> f32 {
    value.strip_suffix('s').unwrap_or_else(|| panic!("{value}")).parse().unwrap()
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

/// `@keyframes lcDots`: each line's percentages and the opacity it sets, in order of time.
fn dots_keyframes() -> Vec<(f32, f32)> {
    let at = SHELL.find("@keyframes lcDots {").expect("lcDots");
    let block = &SHELL[at..at + SHELL[at..].find("\n}").unwrap()];
    let mut stops = Vec::new();
    for line in block.lines().skip(1) {
        let Some((when, rule)) = line.split_once('{') else { continue };
        let opacity: f32 = rule.split(';').find_map(|d| d.trim().strip_prefix("opacity:")).unwrap().trim().parse().unwrap();
        for percent in when.split(',') {
            stops.push((percent.trim().strip_suffix('%').unwrap().parse::<f32>().unwrap() / 100.0, opacity));
        }
    }
    stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    stops
}

type Rt = rune::Runtime<(State, bool)>;

/// The way down over the end of a conversation 400 by 300, as thread_view.rs places it: pinned in the transcript's box.
fn drawn(working: bool, reduced: bool) -> Rt {
    let mut rt = rune::Runtime::new(
        (State::default(), working),
        |(_, working), _| col().w_full().h_full().children(view(true, *working, false, &Palette::new(true))),
        (400.0, 300.0),
        rune::Env::new(true, 1.0),
    );
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    rt
}

fn info(rt: &Rt, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

// `.lc-jumpdown` (shell.css:19142, 19160): `bottom: var(--lc-space-4)` and `box-shadow: 0 0 0 4px var(--lc-bg-window),
// var(--lc-shadow-window)`: 8 above the end of the conversation, a 4 halo of the window's own ground, then the window's
// shadow, so it reads as lifted off the messages.
#[test]
fn the_way_down_sits_8_above_the_end_ringed_by_a_4_halo_of_the_window_and_its_shadow() {
    let rt = drawn(false, false);
    let button = info(&rt, "jump-to-bottom");
    let bottom = length(&css(".lc-jumpdown", "bottom"));
    assert!((300.0 - (button.rect[1] + button.rect[3]) - bottom).abs() < 0.01, "{bottom} above the end: {:?}", button.rect);
    let shadow = css(".lc-jumpdown", "box-shadow");
    let (halo, rest) = shadow.split_once(", ").expect("two shadows");
    let parts: Vec<&str> = halo.split_whitespace().collect();
    let want_halo = rune::Shadow {
        x: length(parts[0]),
        y: length(parts[1]),
        blur: length(parts[2]),
        spread: length(parts[3]),
        color: colour(parts[4]),
        inset: false,
    };
    let mut want = vec![want_halo];
    want.extend(crate::look::tokens(true).shadows(var(rest).expect("a shadow token")));
    let pose = rt.presented_pose("jump-to-bottom").expect("the way down's pose");
    assert_eq!(pose.shadows(), want.as_slice(), "the halo, then the window's shadow");
    assert!(pose.shadows()[0].spread > 0.0 && pose.shadows()[0].blur == 0.0, "a hard ring, not a blur");
}

// `.lc-dots span { animation: lcDots 1.2s ease-in-out infinite }`, the second and third 0.2 s and 0.4 s later
// (shell.css:10450-10459), `@keyframes lcDots` 0.35 at 0, 80 and 100%, whole at 40% (:10461-10464): each dot's
// opacity over the cycle, read where it paints.
#[test]
fn the_working_dots_brighten_and_fade_on_lcdots_cycle_each_a_fifth_of_a_second_behind() {
    let animation = css(".lc-dots span", "animation");
    let words: Vec<&str> = animation.split_whitespace().collect();
    assert_eq!(words[0], "lcDots");
    let period = seconds(words[1]);
    let delays = [0.0, seconds(&css(".lc-dots span:nth-child(2)", "animation-delay")), seconds(&css(".lc-dots span:nth-child(3)", "animation-delay"))];
    let stops = dots_keyframes();
    // CSS animations do not apply any keyframe during a positive delay unless fill-mode includes backwards.
    // Unlike the old linear sampler, the stylesheet explicitly asks for ease-in-out on *each* keyframe interval.
    assert_eq!(words[2], "ease-in-out");
    let electron = |t: f32| {
        if t < -1e-4 { return 1.0; }
        let t = t.max(0.0);
        let t = t.rem_euclid(period) / period;
        let after = stops.iter().position(|s| s.0 >= t).unwrap();
        if after == 0 {
            return stops[0].1;
        }
        let (a, b) = (stops[after - 1], stops[after]);
        a.1 + (b.1 - a.1) * rune::Easing::EASE_IN_OUT.eval((t - a.0) / (b.0 - a.0))
    };
    let mut rt = drawn(true, false);
    let muted = crate::look::tokens(true).color("text-muted");
    let mut clock = 0.0_f32;
    // The keyframes' turning points and points between, per dot: the stylesheet's ease-in-out between stops.
    for at in [0.0_f32, 0.12, 0.24, 0.48, 0.6, 0.96, 1.1] {
        while clock + 1e-4 < at {
            let step = (at - clock).min(1.0 / 60.0);
            rt.frame(f64::from(step));
            clock += step;
        }
        let mut by_x: Vec<(f32, f32)> = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_RECT && (i.rect[2] - 4.0).abs() < 0.01 && (i.rect[3] - 4.0).abs() < 0.01)
            .map(|i| (i.rect[0], i.fill[3]))
            .collect();
        by_x.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        assert_eq!(by_x.len(), 3, "three 4-point dots at {at}");
        for (k, (_, alpha)) in by_x.iter().enumerate() {
            let want = electron(at - delays[k]) * muted.a;
            assert!((alpha - want).abs() < 0.06, "dot {k} at {at}s: {alpha} against Electron's {want}");
        }
    }
}

// `@media (prefers-reduced-motion: reduce) { .lc-dots span { animation: none; opacity: 0.7 } }` (shell.css:10466-10471).
#[test]
fn under_less_motion_the_dots_stand_still_at_seven_tenths() {
    let at = SHELL.find("@media (prefers-reduced-motion: reduce) {\n  .lc-dots span {").expect("the reduced-motion rule");
    let block = &SHELL[at..at + SHELL[at..].find("}\n}").unwrap()];
    let still: f32 = block.split(';').find_map(|d| d.trim().strip_prefix("opacity:")).unwrap().trim().parse().unwrap();
    let muted = crate::look::tokens(true).color("text-muted");
    let mut rt = drawn(true, true);
    for at in 0..4 {
        rt.frame(0.3);
        let alphas: Vec<f32> = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_RECT && (i.rect[2] - 4.0).abs() < 0.01 && (i.rect[3] - 4.0).abs() < 0.01)
            .map(|i| i.fill[3])
            .collect();
        assert_eq!(alphas.len(), 3);
        for a in alphas {
            assert!((a - still * muted.a).abs() < 0.02, "still at {still} at frame {at}: {a}");
        }
    }
}

// JumpToBottom.tsx:36 `onClick={onClick}` (Thread.tsx's scroll to the newest message): a press leaves the person at
// the bottom, so the way down goes, and its hover goes with it.
#[test]
fn a_press_on_the_way_down_goes_to_the_newest_message_and_the_way_down_goes() {
    let mut s = State::default();
    s.thread_away = true;
    s.jump_hover = true;
    let mut rt = rune::Runtime::new(
        s,
        |s, _| col().w_full().h_full().children(view(s.thread_away, false, s.jump_hover, &Palette::new(true))),
        (400.0, 300.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("jump-to-bottom")).expect("the way down").rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.thread_away, "back at the newest message");
    assert!(!rt.state.jump_hover, "no hover left behind");
    rt.frame(1.0 / 60.0);
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("jump-to-bottom")), "the way down is gone");
}

// case: shell.css:10439–10471 — three staggered dots bob up 2px, then rest when the run ends.
#[test]
fn the_working_dots_bob_on_real_frames_and_the_finished_button_asks_for_no_more() {
    let at = SHELL.find("@keyframes lcDots {").unwrap();
    let block = &SHELL[at..at + SHELL[at..].find("\n}").unwrap()];
    let lift = length(block.split_once("40% {").unwrap().1.split_once("translateY(").unwrap().1.split_once(')').unwrap().0);
    for dark in [false, true] {
        let mut rt = rune::Runtime::new(
            (State::default(), true, dark),
            |(_, working, dark), _| col().w_full().h_full().children(view(true, *working, false, &Palette::new(*dark))),
            (400.0, 300.0),
            rune::Env::new(dark, 1.0),
        );
        rt.frame(0.0);
        let dots = |rt: &rune::Runtime<(State, bool, bool)>| {
            let mut dots: Vec<[f32; 4]> = rt.instances.iter()
                .filter(|i| i.params[1] == rune::render::KIND_RECT && i.rect[2] == 4.0 && i.rect[3] == 4.0)
                .map(|i| i.rect).collect();
            dots.sort_by(|a, b| a[0].total_cmp(&b[0]));
            dots
        };
        let y = dots(&rt)[0][1];
        let period = seconds(css(".lc-dots span", "animation").split_whitespace().nth(1).unwrap());
        let delay2 = seconds(&css(".lc-dots span:nth-child(2)", "animation-delay"));
        let delay3 = seconds(&css(".lc-dots span:nth-child(3)", "animation-delay"));
        let mut elapsed = 0.0_f64;
        for (i, delay) in [0.0, delay2, delay3].into_iter().enumerate() {
            let peak = f64::from(period * 0.4 + delay);
            while elapsed < peak - 1e-6 {
                let step = (peak - elapsed).min(1.0 / 120.0);
                rt.frame(step);
                elapsed += step;
            }
            assert_eq!(dots(&rt)[i][1], y + lift, "dot {i} at its peak");
            assert!(rt.wake_deadline().is_some());
        }
        rt.state.1 = false;
        rt.invalidate();
        for _ in 0..30 { rt.frame(1.0 / 60.0); }
        assert!(dots(&rt).is_empty());
        assert!(rt.wake_deadline().is_none());
        assert!(!rt.frame(1.0));
    }
}

// Thread.tsx:1685,2194 mounts the jump inside the actual padded scroller.
// shell.css:721–734,19140–19164: bottom is the viewport padding plus
// the sticky inset, and the overlay keeps the halo of the real ground.
#[test]
fn the_thread_jump_is_anchored_inside_its_padded_scroller_in_both_themes() {
    let size_from_css = length(&css(".lc-jumpdown", "height"));
    let end_padding = css(".lc-thread", "padding");
    let padding_block = length(end_padding.split_whitespace().next().unwrap());
    let inset = padding_block + length(&css(".lc-jumpdown", "bottom"));
    let shadow = css(".lc-jumpdown", "box-shadow");
    let (halo, elevation) = shadow.split_once(", ").unwrap();
    let pieces = halo.split_whitespace().collect::<Vec<_>>();
    for (dark, size) in [(true, (1219.0, 800.0)), (false, (1118.0, 716.0))] {
        let mut s = State::default();
        if dark { crate::scenes::thread_busy_164_scene::dark(&mut s); }
        else { crate::scenes::thread_busy_164_scene::light(&mut s); }
        s.layout_pref = "wide".into();
        let mut rt = Box::new(rune::Runtime::with_text(s, crate::view, size, rune::Env::new(dark, 1.0),
            rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES)));
        for _ in 0..12 { rt.frame(1.0 / 60.0); }
        assert!(rt.find("jump-to-bottom").is_none(), "at the latest reply the overlay is absent");
        rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, 0.0));
        for _ in 0..12 { rt.frame(1.0 / 60.0); }
        let all = rt.elements();
        let rect = |key: &str| all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}")).rect;
        let button = rect("jump-to-bottom");
        let viewport = rect("messages-scroll-area");
        let nearby = |actual: f32, wanted: f32| (actual - wanted).abs() < 0.51;
        assert!(nearby(viewport[1] + viewport[3] - button[1] - button[3], inset),
            "the actual thread includes both bottom insets: {button:?} in {viewport:?}, want {inset}");
        assert!(nearby(button[0] + button[2] / 2.0, viewport[0] + viewport[2] / 2.0));
        assert!(nearby(button[2], size_from_css) && nearby(button[3], size_from_css));
        let tokens = crate::look::tokens(dark);
        let mut expected = vec![rune::Shadow {
            x: length(pieces[0]), y: length(pieces[1]), blur: length(pieces[2]),
            spread: length(pieces[3]), color: tokens.color(var(pieces[4]).unwrap()), inset: false,
        }];
        expected.extend(tokens.shadows(var(elevation).unwrap()));
        assert_eq!(rt.presented_pose("jump-to-bottom").unwrap().shadows(), expected);
        let x = button[0] + button[2] / 2.0;
        let y = button[1] + button[3] / 2.0;
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..20 { rt.frame(1.0 / 60.0); }
        assert!(rt.find("jump-to-bottom").is_none(), "the actual click restores following the latest reply");
    }
}


// JumpToBottom.tsx:40: the title is the same wording as the accessible name.
#[test]
fn job207_jump_hover_names_the_newest_message_and_live_state() {
    for (working, expected) in [(false, "Go to the newest message"), (true, "Still working. Go to the newest message")] {
        let rt = drawn(working, false);
        assert_eq!(info(&rt, "jump-to-bottom").help.as_deref(), Some(expected));
    }
}
