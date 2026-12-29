use super::*;
use super::composer_box_layout_tests::{css, element, settle, state, value, window};

const COMPOSER: &str = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");

fn accessible_after(anchor: &str) -> &str {
    let start = COMPOSER.find(anchor).unwrap_or_else(|| panic!("no {anchor}"));
    COMPOSER[start..].split("aria-label=\"").nth(1).unwrap().split('"').next().unwrap()
}

fn color(selector: &str, declared: &str) -> rune::Color {
    let raw = value(css(selector), declared);
    let token = raw.split("var(--lc-").nth(1).unwrap().split(')').next().unwrap();
    crate::look::tokens(true).color(token)
}

const DISC: &str = ".lc-composer__controls .lc-send";
const SOLID: &str = ".lc-send:not(:disabled):not(.is-stop):not(.is-queue)";
// The later .lc-composer__controls rule has the same specificity as the queue hover rule.
const QUEUE_HOVER: &str = ".lc-composer__controls .lc-send:not(:disabled):hover";

fn running(draft: &str) -> State {
    let mut s = state(draft);
    ledger_live_scene(&mut s);
    s.demo = false;
    s.browser.initialized = true;
    s.draft.text = draft.into();
    s.own_turn = Some(OwnTurn {
        conversation: "synthetic-ledger".into(),
        tip: Some("synthetic-ledger".into()),
        before: None,
    });
    s
}

fn paints_disc(rt: &rune::Runtime<State>, fill: rune::Color, edge: rune::Color) -> bool {
    let [lx,ly,lw,lh] = element(rt,"send").rect;
    let (x,y) = (lx.round(),ly.round());
    let (w,h) = ((lx+lw).round()-x,(ly+lh).round()-y);
    let same = |a: [f32;4], b: [f32;4]| a.into_iter().zip(b).all(|(a,b)| (a-b).abs() < 0.001);
    rt.instances.iter().any(|i| same(i.rect, [x,y,w,h]) &&
        same(i.fill, fill.premul(1.)) && same(i.border, edge.premul(1.)))
}

// CSS-only: the visible disc and hover, plus the button name Composer.tsx gives deferral.
#[test]
fn queue_stays_a_dark_disc_and_says_when_it_will_send() {
    let mut rt = window(running("Later, please"));
    let bottle = element(&rt,"send");
    assert_eq!(bottle.label.as_deref(), Some(accessible_after("className=\"send-button lc-send is-queue\"")));
    assert!(paints_disc(&rt, color(DISC,"background"), color(DISC,"border")), "Queue starts dark");
    // Its arrow in the disc's own ink at rest (`color: var(--lc-circle-fg)`), not the solid Send's.
    assert_eq!(element(&rt, "send-arrow").text_color, Some(color(DISC, "color")), "Queue's arrow is the disc's ink");
    assert!(bottle.focusable);
    assert_eq!(&bottle.rect[2..], &[40.0, 40.0], "shell.css:22137–22145");
    assert_eq!(bottle.radius, 20.0);
    let arrow = element(&rt, "send-arrow");
    assert_eq!(&arrow.rect[2..], &[16.0, 16.0]);
    assert_eq!((arrow.rect[0] - bottle.rect[0], arrow.rect[1] - bottle.rect[1]), (12.0, 12.0));
    let (x,y) = rt.find("send").unwrap();
    rt.pointer_move(x,y);
    settle(&mut rt);
    assert!(paints_disc(&rt, color(QUEUE_HOVER,"background"), color(QUEUE_HOVER,"border-color")),
        "Queue keeps its disc and edge: shell.css:22147–22151 wins over :8852–8855");
    assert_eq!(element(&rt, "send-arrow").text_color, Some(color(QUEUE_HOVER, "color")));
}

// CSS-only: ready is the only state whose arrow takes the full ink; the disc stays the plain one.
#[test]
fn only_an_enabled_send_gets_the_full_ink_arrow() {
    let mut ready = state("Send now");
    ready.demo = false;
    ready.selected_ready = true;
    ready.route_can_run = true;
    ready.nothing_installed = false;
    ready.settings_panel.settings.metal = "off".to_owned();
    let rt = window(ready);
    let b = element(&rt,"send");
    assert_eq!(b.label.as_deref(), Some("Send"));
    assert!(b.focusable, "a prepared route takes the message");
    assert_eq!(b.fill, color(DISC,"background"), "the dark disc stays");
    assert_eq!((b.border_width, b.border), (1.0, color(DISC, "border")), "and its ring");
    assert_eq!(b.opacity, 1.0, "not dimmed");
    assert_eq!(element(&rt, "send-arrow").text_color, Some(color(SOLID, "color")));
    let mut idle = state("");
    idle.demo = false;
    // The MetalSend.tsx:272 plain path retains the CSS disc on the control itself.
    idle.settings_panel.settings.metal = "off".to_owned();
    let rt = window(idle);
    assert_eq!(element(&rt,"send").fill, color(DISC,"background"));
    assert!(!element(&rt,"send").focusable);
}

#[test]
fn stop_uses_the_spoken_action_from_the_composer() {
    let rt = window(running(""));
    assert_eq!(element(&rt,"send").label.as_deref(), Some(accessible_after("className=\"send-button lc-send is-stop\"")));
    assert_eq!(element(&rt,"send").fill, color(DISC,"background"));
    let _square = element(&rt,"stop-square");
}


fn drawn_send(
    mut s: State,
    size: (f32, f32),
    dark: bool,
    smoothing: rune::FontSmoothing,
) -> rune::Runtime<State> {
    s.appearance = Some(dark);
    // Constructing a TextSystem also notes fonts for layout helpers. Keep that
    // registry on this test thread so another window cannot borrow its fonts.
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    let mut rt = rune::Runtime::with_text(s, crate::view, size, rune::Env::new(dark, 1.0), fonts);
    settle(&mut rt);
    rt
}

fn composer_appearances(mut check: impl FnMut((f32, f32), bool, rune::FontSmoothing)) {
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                check(size, dark, smoothing);
            }
        }
    }
}

fn theme_color(dark: bool, selector: &str, declared: &str) -> rune::Color {
    let raw = value(css(selector), declared);
    let token = raw.split("var(--lc-").nth(1).unwrap().split(')').next().unwrap();
    crate::look::tokens(dark).color(token)
}

// The layered disabled circle is set in MetalSend.tsx:272,291–299 and shell.css:8862–8865,26182–26189. The ground is
// metal-fx's own disc inside its baked frame (look/send_metal.rs), under a clear button.
#[test]
fn empty_metal_send_has_a_transparent_button_over_the_theme_circle() {
    composer_appearances(|size, dark, smoothing| {
        let mut idle = state("");
        idle.demo = false;
        idle.settings_panel.settings.metal = "silver".into();
        let rt = drawn_send(idle, size, dark, smoothing);
        let send = element(&rt, "send");
        let list = rt.elements();
        let parent = &list[send.parent.expect("idle Send sits on its metal")];
        assert_eq!(parent.key.as_deref(), Some("send-metal-host"));
        assert_eq!(send.rect, parent.rect, "the transparent button covers the same circle");
        // metal-fx 2.0.10 dist/index.es.js:2392-2405: the circle's own ground, #272727 dark and white light.
        let ground = if dark { rune::color::hex("#272727").unwrap() } else { rune::Color::WHITE };
        assert_eq!(parent.fill, ground, "metal-fx's circle ground under the clear button");
        assert!(list.iter().any(|e| e.key.as_deref() == Some("send-metal")), "metal-fx's frame under it");
        assert_eq!(send.fill, rune::Color::TRANSPARENT, "idle metal button itself has no fill");
        assert_eq!(send.label.as_deref(), Some(accessible_after("className=\"send-button lc-send\"")));
        assert!(!send.focusable, "the empty composer does not offer Send");
        let opacity: f32 = value(css(".lc-send:disabled"), "opacity").parse().unwrap();
        assert_eq!(send.opacity, opacity, "only the disabled button is dimmed");
    });
}

#[test]
fn metal_off_keeps_the_plain_idle_circle_without_a_backplate() {
    composer_appearances(|size, dark, smoothing| {
        let mut idle = state("");
        idle.demo = false;
        idle.settings_panel.settings.metal = "off".into();
        let rt = drawn_send(idle, size, dark, smoothing);
        let send = element(&rt, "send");
        assert_eq!(send.fill, theme_color(dark, DISC, "background"), "Off uses the plain CSS disc");
        assert!(!send.focusable);
    });
}

#[test]
fn typing_or_running_replaces_the_idle_metal_look_without_changing_the_action() {
    // One window per helper: a State is large, and a test's thread is small.
    #[inline(never)]
    fn typed(size: (f32, f32), dark: bool, smoothing: rune::FontSmoothing) {
        let mut ready = Box::new(state("Send now"));
        ready.demo = false;
        ready.selected_ready = true;
        ready.route_can_run = true;
        ready.nothing_installed = false;
        let rt = drawn_send(*ready, size, dark, smoothing);
        let send = element(&rt, "send");
        let dimmed: f32 = value(css(".lc-send:disabled"), "opacity").parse().unwrap();
        assert_ne!(send.opacity, dimmed, "typed Send is not dimmed");
        assert!(send.focusable);
        assert_eq!(element(&rt, "send-arrow").text_color, Some(theme_color(dark, SOLID, "color")));
    }
    #[inline(never)]
    fn stopping(size: (f32, f32), dark: bool, smoothing: rune::FontSmoothing) {
        let rt = drawn_send(running(""), size, dark, smoothing);
        let send = element(&rt, "send");
        assert_eq!(send.fill, theme_color(dark, DISC, "background"), "Stop keeps its own disc");
        assert_eq!(send.label.as_deref(), Some(accessible_after("className=\"send-button lc-send is-stop\"")));
        assert_eq!(element(&rt, "stop-square").fill,
            theme_color(dark, ".lc-composer__controls .lc-send.is-stop", "color"));
    }
    composer_appearances(|size, dark, smoothing| {
        typed(size, dark, smoothing);
        stopping(size, dark, smoothing);
    });
}

// Composer.tsx:2315–2345: the running turn uses the plain disc, never the idle metal layer.
#[test]
fn watching_a_running_turn_does_not_draw_an_idle_metal_disc() {
    composer_appearances(|size, dark, smoothing| {
        let mut watching = State::default();
        crate::scenes::thread_quiet_scene(&mut watching);
        watching.browser.initialized = true;
        let rt = drawn_send(watching, size, dark, smoothing);
        let send = element(&rt, "send");
        assert_eq!(send.fill, theme_color(dark, DISC, "background"), "running disc stays plain");
        assert!(!send.focusable, "watching never invents a Stop action");
    });
}


fn metal_frame(rt: &rune::Runtime<State>) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("send-metal"))
}

fn ready() -> State {
    let mut s = state("Send now");
    s.selected_ready = true;
    s.route_can_run = true;
    s.nothing_installed = false;
    s
}

fn metal(mut s: State, metal: &str, strength: &str, motion: &str) -> Box<rune::Runtime<State>> {
    s.demo = false;
    s.settings_panel.settings.metal = metal.into();
    s.settings_panel.settings.metal_strength = strength.into();
    s.settings_panel.settings.metal_motion = motion.into();
    let mut rt = window(s);
    settle(&mut rt);
    rt
}

// Composer.tsx:2383 wraps Send in `<MetalSend>` empty or typed; MetalSend.tsx draws `<MetalFx variant="circle">`
// around the button. The 4 Dec side-by-side: Electron's chrome ring, the Rust window's flat grey circle. The frame is
// metal-fx's own 96-point picture with the 40-point button in its middle.
fn wears_the_metal(name: &str, s: State) {
    let rt = metal(s, "silver", "standard", "hover");
    let frame = metal_frame(&rt).unwrap_or_else(|| panic!("{name}: no metal"));
    let [x, y, w, h] = element(&rt, "send").rect;
    let reach = crate::look::send_metal::REACH_PT;
    assert_eq!(frame.rect, [x - reach, y - reach, w + 2.0 * reach, h + 2.0 * reach], "{name}: the button sits in its middle");
    let (key, _) = crate::look::send_metal::shown().expect("a set on screen");
    assert!(key.ends_with("/silver-standard"), "{name}: {key}");
}

#[test]
fn empty_send_wears_the_metal() {
    wears_the_metal("empty", state(""));
}

#[test]
fn typed_send_wears_the_metal() {
    wears_the_metal("typed", ready());
}

// shell.css `.lc-send:not(:disabled):not(.is-stop):not(.is-queue)` sets only the arrow's colour (Colin, 10 Dec 2026:
// the sheen came off a white blob): metal-fx's clear button keeps the metal's own dark disc, and the arrow turns the
// full ink at full strength.
#[test]
fn a_ready_send_keeps_the_metal_disc_and_lights_its_arrow() {
    let rt = metal(ready(), "silver", "standard", "hover");
    let send = element(&rt, "send");
    assert_eq!(send.fill, rune::Color::TRANSPARENT, "the metal's own disc shows");
    assert_eq!(send.rect, element(&rt, "send-metal-host").rect, "over the whole disc");
    assert!(metal_frame(&rt).is_some(), "the metal under it, for the sheen");
    assert_eq!(send.opacity, 1.0);
    assert_eq!(element(&rt, "send-arrow").text_color, Some(color(SOLID, "color")));
    let empty = metal(state(""), "silver", "standard", "hover");
    assert_eq!(element(&empty, "send").fill, rune::Color::TRANSPARENT, "an empty Send shows the metal's own disc");
    let dimmed: f32 = value(css(".lc-send:disabled"), "opacity").parse().unwrap();
    assert_eq!(element(&empty, "send").opacity, dimmed, "and only the empty one is dimmed");
}

#[test]
fn the_metal_is_the_chosen_set() {
    let rt = metal(state(""), "gold", "strong", "hover");
    assert!(metal_frame(&rt).is_some());
    let (key, _) = crate::look::send_metal::shown().expect("a set on screen");
    assert!(key.ends_with("/gold-strong"), "{key}");
}

// MetalSend.tsx:272 (off: the plain button) and Composer.tsx's comment: "The stop and queue variants above stay plain".
#[test]
fn off_and_stop_wear_no_metal() {
    let off = metal(ready(), "off", "standard", "hover");
    assert!(metal_frame(&off).is_none(), "off");
    assert!(crate::look::send_metal::shown().is_none(), "nothing left turning");
    let stop = metal(running(""), "silver", "standard", "hover");
    assert!(metal_frame(&stop).is_none(), "stop");
    assert!(crate::look::send_metal::shown().is_none(), "nothing left turning");
}

fn hover_send(rt: &mut rune::Runtime<State>, inside: bool) {
    let [x, y, w, h] = element(rt, "send").rect;
    if inside { rt.pointer_move(x + w / 2.0, y + h / 2.0) } else { rt.pointer_move(x - 200.0, y - 200.0) }
    settle(rt);
}

/// Steps the metal's clock frame by frame from `from` until it stops asking; how many frames that took.
fn frames_until_still(rt: &rune::Runtime<State>, from: f64) -> usize {
    use crate::look::send_metal::{FPS, tick};
    (0..20).take_while(|n| tick(&rt.state, from + *n as f64 / FPS).is_some()).count()
}

// Big Brother's test (2) and MetalSend.tsx: with motion "hover" the still frame holds at rest; pointing at Send plays the
// loop; leaving fades the halo back to the still frame over FADE_FRAMES (Electron's ~240 ms), then nothing moves.
#[test]
fn pointing_at_send_plays_the_loop_and_leaving_fades_to_the_still_frame() {
    use crate::look::send_metal::{FADE_FRAMES, FPS, fading, shown, tick};
    let mut rt = metal(ready(), "silver", "standard", "hover");
    assert_eq!(tick(&rt.state, 1.0), None, "nothing moves at rest");
    assert_eq!(shown().unwrap().1, None, "the still frame");
    hover_send(&mut rt, true);
    assert!(rt.state.send_metal_awake);
    assert!(tick(&rt.state, 2.0).is_some(), "asks for the next frame");
    assert_eq!(shown().unwrap().1, Some((2.0 * FPS) as usize));
    tick(&rt.state, 2.0 + 1.0 / FPS);
    assert_eq!(shown().unwrap().1, Some((2.0 * FPS) as usize + 1), "one frame on");
    hover_send(&mut rt, false);
    let left = 3.0;
    assert!(tick(&rt.state, left).is_some(), "the fade asks for frames");
    assert_eq!(fading(left), Some(1));
    assert_eq!(frames_until_still(&rt, left + 1.0 / FPS) as i64, FADE_FRAMES - 2, "the rest of the fade");
    assert_eq!(fading(left + 1.0), None);
    assert_eq!(shown().unwrap().1, None, "the still frame again");
    assert_eq!(tick(&rt.state, left + 2.0), None, "and then nothing moves");
}

#[test]
fn always_on_plays_with_no_pointer_and_reduced_motion_never_plays() {
    use crate::look::send_metal::{shown, tick};
    let always = metal(ready(), "silver", "standard", "always");
    assert!(tick(&always.state, 1.0).is_some(), "Always on");
    assert!(shown().unwrap().1.is_some());
    let still = metal(ready(), "silver", "standard", "always");
    still.state.reduced_motion.set(true);
    assert_eq!(tick(&still.state, 1.0), None, "reduced motion");
    assert_eq!(shown().unwrap().1, None);
}

// The window's own clock steps the metal (main.rs `poll`, beside the orbs): with motion "always" one poll moves it off
// the still frame.
#[test]
fn the_windows_clock_steps_the_metal() {
    let mut s = ready();
    // Set up already, so the poll installs no browser tools for the whole test process (the dot's flag, 29 Nov).
    s.browser.initialized = true;
    let mut rt = metal(s, "silver", "standard", "always");
    assert_eq!(crate::look::send_metal::shown().unwrap().1, None, "still before the clock runs");
    rt.update(|s, tx| {
        crate::poll(s, 1.0, tx);
    });
    assert!(crate::look::send_metal::shown().unwrap().1.is_some(), "the poll stepped the metal");
}

// MetalSend.tsx: a disabled button never hears the pointer, so an empty Send stays still under it; one that disables
// under the pointer (the draft sent or cleared) falls back to the still frame.
#[test]
fn an_empty_send_stays_still_under_the_pointer_and_one_that_empties_falls_asleep() {
    use crate::look::send_metal::{FPS, shown, tick};
    let mut empty = metal(state(""), "silver", "standard", "hover");
    hover_send(&mut empty, true);
    assert_eq!(tick(&empty.state, 1.0), None, "a disabled Send does not wake");

    let mut rt = metal(ready(), "silver", "standard", "hover");
    hover_send(&mut rt, true);
    assert!(tick(&rt.state, 1.0).is_some());
    rt.state.selected_ready = false;
    rt.state.route_can_run = false;
    settle(&mut rt);
    assert!(!element(&rt, "send").focusable, "Send disabled under the pointer");
    let n = frames_until_still(&rt, 1.0 + 1.0 / FPS);
    assert!(n > 0 && n < 6, "fades, then stops: {n}");
    assert_eq!(shown().unwrap().1, None);
}

// MetalSend.tsx `awake = hover || focused`: Tab onto Send wakes the metal as the pointer does; Tab away stills it.
#[test]
fn keyboard_focus_on_send_wakes_the_metal() {
    use crate::look::send_metal::tick;
    let mut rt = metal(ready(), "silver", "standard", "hover");
    for _ in 0..40 {
        if element(&rt, "send").focused { break; }
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: Default::default() });
        settle(&mut rt);
    }
    assert!(element(&rt, "send").focused, "Tab reaches Send");
    assert!(rt.state.send_metal_focused);
    assert!(tick(&rt.state, 1.0).is_some(), "focus wakes the metal");
    rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: Default::default() });
    settle(&mut rt);
    assert!(!element(&rt, "send").focused);
    assert!(!rt.state.send_metal_focused, "Tab away stills it");
}

/// Shadows drawn on the message box, by kind: `(inset, outer)`.
fn composer_shadows(liquid: bool, dark: bool) -> (usize, usize) {
    let mut s = state("");
    s.demo = false;
    s.mac_glass = true;
    s.appearance = Some(dark);
    s.settings_panel.look = locust_core::workspace_settings::LookChoice::Liquid;
    s.settings_panel.liquid_offered = liquid;
    let rt = window(s);
    let [x, y, w, h] = element(&rt, "composer-box").rect;
    let k = 1.0;
    let near = |i: &&rune::render::Instance| {
        let [ix, iy, iw, _] = i.rect.map(|v| v / k);
        ix < x + w && ix + iw > x && iy < y + h + 40.0 && iy > y - 40.0 && iw >= w * 0.9 && iw <= w + 80.0
    };
    let kind = |want: f32| rt.instances.iter().filter(|i| i.params[1] == want).filter(near).count();
    (kind(rune::render::KIND_INSET), kind(rune::render::KIND_SHADOW))
}

// shell.css `:root[data-look='liquid'] .lc-composer__box`: `inset 0 0 0 0.5px var(--lc-liquid-rim), inset 0 1px 0
// var(--lc-liquid-rim-top), 0 10px 30px rgba(0, 0, 0, 0.22)`. The 4 Dec side-by-side: Electron's box had its rim, the
// Rust window's had none.
#[test]
fn the_message_box_wears_its_liquid_rim_and_shadow_only_in_liquid() {
    let (liquid_inset, liquid_outer) = composer_shadows(true, true);
    let (plain_inset, plain_outer) = composer_shadows(false, true);
    assert_eq!(liquid_inset, plain_inset + 2, "the rim and the top shine");
    assert_eq!(liquid_outer, plain_outer + 1, "the shadow under the box");
    let rule = css(":root[data-look='liquid'] .lc-composer__box");
    assert!(rule.contains("inset 0 0 0 0.5px var(--lc-liquid-rim)") && rule.contains("0 10px 30px rgba(0, 0, 0, 0.22)"), "{rule}");
    assert_eq!(crate::window_glass::LIQUID_COMPOSER_RIM, 0.5);
}

// case: apps/desktop/src/renderer/src/components/MetalSend.tsx:272
// shell.css:8862–8865,22137–22144: the plain, disabled button dims the entire
// disc, including the faint inset. MetalFx instead normalizes away the button shadow.
#[test]
fn disabled_plain_send_paints_electrons_inset_and_keeps_its_dim_arrow() {
    let shadow = value(css(DISC), "box-shadow");
    let blur = shadow.split_whitespace().nth(3).unwrap()
        .strip_suffix("px").unwrap().parse::<f32>().unwrap();
    let dimmed = value(css(".lc-send:disabled"), "opacity").parse::<f32>().unwrap();
    for dark in [true, false] {
        let mut idle = state("");
        idle.demo = false;
        idle.settings_panel.settings.metal = "off".into();
        let rt = drawn_send(idle, (1215., 800.), dark, rune::FontSmoothing::On);
        let send = element(&rt, "send");
        let [x,y,w,h] = send.rect;
        let edge = value(css(DISC), "border").split_whitespace().next().unwrap()
            .strip_suffix("px").unwrap().parse::<f32>().unwrap();
        let bounds = [x.round()+edge, y.round()+edge,
            (x+w).round()-x.round()-2.0*edge, (y+h).round()-y.round()-2.0*edge];
        let layers = rt.instances.iter().enumerate()
            .filter(|(_, i)| i.params[1] == rune::render::KIND_INSET && i.rect == bounds).collect::<Vec<_>>();
        assert_eq!(layers.len(), 1, "plain disabled Send has one inset shadow");
        let (at, inset) = layers[0];
        assert_eq!(inset.params[2] * 2.0, blur, "painted blur diameter follows the CSS");
        let expected = theme_color(dark, DISC, "box-shadow").premul(1.0);
        assert!(inset.fill.into_iter().zip(expected).all(|(a,b)| (a-b).abs() < 0.0001),
            "plain Send uses Electron's inset ink: {:?} vs {expected:?}", inset.fill);
        // Like CSS, Rune draws the unattenuated fill/shadow inside the button's
        // group and applies opacity once, when the layer is composited.
        let mut scopes = Vec::new();
        for draw in &rt.instances[..at] {
            if draw.params[1] == rune::render::KIND_LAYER { scopes.push(draw.fill[3]); }
            if draw.params[1] == rune::render::KIND_LAYER_END { scopes.pop(); }
        }
        assert!((scopes.into_iter().product::<f32>() - dimmed).abs() < 0.0001,
            "plain Send's inset must dim along with the button");
        assert_eq!(send.opacity, dimmed);
        assert_eq!(element(&rt, "send-arrow").text_color, Some(theme_color(dark, DISC, "color")));
        assert!(!send.focusable);
    }
}

fn send_reference_scene() -> State {
    let mode = std::env::var("LOCUST_JOB159_SEND_MODE").unwrap_or_else(|_| "empty".into());
    let mut s = if mode == "stop" { running("") }
        else { super::composer_footer_chip_tests::terminal_collision_scene() };
    s.appearance = None;
    s.draft.text = if mode == "enabled" { "Send now".into() } else { String::new() };
    if mode == "enabled" {
        s.demo = false;
        s.selected_ready = true;
        s.route_can_run = true;
        s.nothing_installed = false;
    }
    s.settings_panel.settings.metal = std::env::var("LOCUST_JOB159_SEND_METAL").unwrap_or_else(|_| "silver".into());
    s
}

#[test]
#[ignore = "opt-in Job 159 real composer capture"]
fn draw_job159_send_states() {
    let Ok(path) = std::env::var("LOCUST_JOB159_SEND_PNG") else { return };
    let theme = std::env::var("LOCUST_JOB159_THEME").unwrap_or_else(|_| "dark".to_owned());
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Send in the real composer", (1215.0, 800.0), send_reference_scene, crate::view)
    };
    let tree = std::path::Path::new(&path).with_extension("json");
    let args = ["--snap", &path, "--tree", tree.to_str().unwrap(), "--scale", "1", "--theme", &theme, "--at", "0.8"];
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// MetalSend.tsx:238–260: the window's blur, with the pointer still exactly
// over Send, puts the metal back to its still image after the halo fade.
// Exercise Rune's native focus event, not the hover flag in State.
#[test]
fn the_send_metal_stills_on_window_blur_without_a_pointer_move() {
    use crate::look::send_metal::{FADE_FRAMES, FPS, fading, shown, tick};
    let mut rt = metal(ready(), "silver", "standard", "hover");
    rt.window_focus(true);
    settle(&mut rt);
    hover_send(&mut rt, true);
    assert!(metal_frame(&rt).is_some(), "the actual metal frame is drawn");
    tick(&rt.state, 2.0);
    assert!(shown().unwrap().1.is_some(), "the drawn metal frame is moving before blur");
    // Do not move the pointer or call a hover handler directly.
    rt.window_focus(false);
    settle(&mut rt);
    let left = 3.0;
    assert!(tick(&rt.state, left).is_some(), "the real blur begins the fade");
    assert_eq!(fading(left), Some(1));
    assert_eq!(frames_until_still(&rt, left + 1.0 / FPS) as i64, FADE_FRAMES - 2);
    assert_eq!(shown().unwrap().1, None, "the baked image is now the still frame");
    assert!(metal_frame(&rt).is_some(), "Send keeps its metal surface");
    assert_eq!(tick(&rt.state, left + 2.0), None, "a blurred hover-only surface needs no more frames");
}

/// The list of agents to install stands on Home. Anywhere else Send names Settings, on the button and after Enter.
#[test]
fn with_nothing_installed_send_points_to_the_list_only_where_the_list_is() {
    for (page, why) in [
        (crate::pages::Page::Conversation, "Nothing can run yet — install an AI agent in Settings."),
        (crate::pages::Page::Home, "Nothing can run yet — install an AI agent from the list above."),
    ] {
        let mut s = state("Send this");
        s.demo = false;
        s.nothing_installed = true;
        crate::pages::show_without_draft(&mut s, page);
        s.draft.replace_text("Send this");
        let mut rt = window(s);
        settle(&mut rt);
        let (x, y) = rt.find("send").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..20 { rt.frame(0.1); }
        assert_eq!(rt.help_tooltip().expect("a grey Send says why").0, why);
        rt.update(|s, tx| crate::composer_wiring::submit_composer(s, tx, false));
        assert_eq!(rt.state.composer_note.as_deref(), Some(why));
        assert_eq!(rt.state.draft.text, "Send this", "the words stay in the box");
        // Signed out is another matter, with a sentence of its own that already names Settings.
        rt.state.nothing_installed = false;
        rt.state.selected_ready = false;
        assert_eq!(crate::composer_wiring::send_blocked_now(&rt.state), Some("The model this is set to is not ready on this machine. Pick another above, or set it up in Settings."));
    }
}

/// Composer.tsx:2315–2345,2383: Stop and a page without a composer don't
/// mount MetalSend. Always motion must not leave a deadline behind.
fn metal_requests(rt: &mut rune::Runtime<State>, from: f64) -> usize {
    use crate::look::send_metal::{FPS, tick};
    let mut requests = 0;
    for i in 0..12 {
        requests += usize::from(tick(&rt.state, from + i as f64 / FPS).is_some());
        rt.frame(1.0 / FPS);
    }
    requests
}

#[test]
fn job256_stop_replaces_metal_and_requests_no_metal_frames() {
    let mut rt = metal(ready(), "silver", "standard", "always");
    assert!(metal_frame(&rt).is_some());
    assert_eq!(metal_requests(&mut rt, 1.0), 12, "mounted Always metal requests its own beat");
    rt.update(|s, _| {
        ledger_live_scene(s);
        s.demo = false;
        s.draft.text.clear();
        s.own_turn = Some(OwnTurn { conversation: "synthetic-ledger".into(), tip: Some("synthetic-ledger".into()), before: None });
    });
    settle(&mut rt);
    assert_eq!(element(&rt, "send").label.as_deref(), Some("Stop the running reply"));
    assert!(metal_frame(&rt).is_none(), "Stop replaced Send");
    assert_eq!(metal_requests(&mut rt, 2.0), 0, "the absent Send requests no frames");
}

#[test]
fn job256_settings_hides_metal_and_return_restarts_its_beat() {
    let mut rt = metal(ready(), "silver", "standard", "always");
    assert!(metal_frame(&rt).is_some());
    assert_eq!(metal_requests(&mut rt, 1.0), 12, "mounted Always metal requests its own beat");
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
    settle(&mut rt);
    assert!(metal_frame(&rt).is_none());
    assert_eq!(metal_requests(&mut rt, 2.0), 0, "Settings has no metal and no metal beat");
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
    settle(&mut rt);
    assert!(metal_frame(&rt).is_some());
    assert_eq!(metal_requests(&mut rt, 3.0), 12, "returning to Send restores its beat");
}
