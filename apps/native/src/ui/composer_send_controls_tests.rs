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
