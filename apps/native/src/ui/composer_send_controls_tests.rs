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
const QUEUE_HOVER: &str = ".lc-send.is-queue:not(:disabled):hover";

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
    let (x,y) = rt.find("send").unwrap();
    rt.pointer_move(x,y);
    settle(&mut rt);
    assert!(paints_disc(&rt, color(QUEUE_HOVER,"background"), color(QUEUE_HOVER,"border-color")),
        "Queue takes its own tint and edge under the pointer");
}

// CSS-only: ready is the only state that takes the solid foreground.
#[test]
fn only_an_enabled_send_gets_the_solid_foreground() {
    let mut ready = state("Send now");
    ready.demo = false;
    ready.selected_ready = true;
    ready.route_can_run = true;
    ready.nothing_installed = false;
    let rt = window(ready);
    let b = element(&rt,"send");
    assert_eq!(b.label.as_deref(), Some("Send"));
    assert!(b.focusable, "a prepared route takes the message");
    assert_eq!(b.fill, color(SOLID,"background"));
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

// The layered disabled circle is set in MetalSend.tsx:272,291–299 and shell.css:8862–8865,26182–26189,
// with the ground from metal-fx 2.0.10's index.es.js:2392–2405. No Electron interaction case tests that layer.
#[test]
fn empty_metal_send_has_a_transparent_button_over_the_theme_circle() {
    composer_appearances(|size, dark, smoothing| {
        let mut idle = state("");
        idle.demo = false;
        idle.settings_panel.settings.metal = "silver".into();
        let rt = drawn_send(idle, size, dark, smoothing);
        let send = element(&rt, "send");
        let list = rt.elements();
        let parent = &list[send.parent.expect("idle Send has a MetalFx circle underneath its button")];
        let ground = if dark { "#272727ff" } else { "#ffffffff" };
        assert_eq!(parent.fill.hex(), ground, "the idle MetalFx circle");
        assert_eq!(send.rect, parent.rect, "the transparent button covers the same circle");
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
    composer_appearances(|size, dark, smoothing| {
        let mut ready = state("Send now");
        ready.demo = false;
        ready.selected_ready = true;
        ready.route_can_run = true;
        ready.nothing_installed = false;
        let rt = drawn_send(ready, size, dark, smoothing);
        let send = element(&rt, "send");
        assert_eq!(send.fill, theme_color(dark, SOLID, "background"), "typed Send is solid");
        assert!(send.focusable);
        assert_eq!(element(&rt, "send-arrow").text_color, Some(theme_color(dark, SOLID, "color")));

        let rt = drawn_send(running(""), size, dark, smoothing);
        let send = element(&rt, "send");
        assert_eq!(send.fill, theme_color(dark, DISC, "background"), "Stop keeps its own disc");
        assert_eq!(send.label.as_deref(), Some(accessible_after("className=\"send-button lc-send is-stop\"")));
        assert_eq!(element(&rt, "stop-square").fill,
            theme_color(dark, ".lc-composer__controls .lc-send.is-stop", "color"));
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
