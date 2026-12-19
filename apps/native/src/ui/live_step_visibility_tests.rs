//! The real thread-rich view. Electron's ThreadItems.tsx:933–949 observes the newest whole plan,
//! and :977–979 keeps the live count plain while the card is on screen.
use super::*;
use rune::{Env, FontSmoothing, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

pub(super) struct Clock(Option<i64>);
impl Clock {
    pub(super) fn fixed() -> Self {
        Self(TEST_NOW_MS.replace(Some(1_795_910_400_000)))
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        TEST_NOW_MS.set(self.0);
    }
}

pub(super) fn seed(s: &mut State) {
    crate::scenes::thread_rich_scene(s);
}

fn window(light: bool, long: bool, smoothing: FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    seed(&mut s);
    s.appearance = Some(!light);
    if long {
        let pane = s.ledger.as_mut().unwrap();
        pane.items.push(ledger::Item::Assistant {
            item_id: "long-since-the-plan".into(),
            r#final: true,
            text: "One more paragraph as work continues.\n\n".repeat(36),
        });
        pane.snapshot.items = pane.items.clone();
    }
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(!light, 1.0));
    rt.set_font_smoothing(smoothing);
    draw_pending_layout(&mut rt);
    rt
}

fn draw_pending_layout(rt: &mut Runtime<State>) {
    // Rune applies the scroll, reports the watched layout, then draws the changed control.
    for _ in 0..4 {
        rt.frame(0.016);
    }
}

fn keyed(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn between(left: &rune::ElementInfo, right: &rune::ElementInfo) -> f32 {
    right.rect[0] - (left.rect[0] + left.rect[2])
}

fn token_px(name: &str) -> f32 {
    TOKENS.split_once(&format!("--lc-{name}:")).unwrap().1.split_once("px;").unwrap().0.trim().parse().unwrap()
}

#[test]
fn a_visible_whole_plan_leaves_a_plain_muted_caption_in_both_smoothings() {
    let _clock = Clock::fixed();
    let css = SHELL.split_once("\n.lc-rail__meta {").unwrap().1.split_once('}').unwrap().0;
    assert!(css.contains("font-family: var(--lc-font-mono)"));
    assert!(css.contains("font-size: var(--lc-text-mono-caption)"));
    assert!(css.contains("color: var(--lc-text-muted)"));
    let gap = token_px("space-4");
    for light in [false, true] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let mut rt = window(light, false, smoothing);
            // Measure the settled caption, not the keyed pill-to-caption layout transition.
            rt.settle_all();
            rt.frame(0.0);
            let plan = keyed(&rt, "plan/plan-head-word");
            assert!(plan.visible[3] > 0.0);
            let control = keyed(&rt, "live-step-peek");
            let words = &control;
            let clock = keyed(&rt, "live-step-time");
            assert_eq!(words.text.as_deref(), Some("step 2 of 3"));
            assert_eq!(words.text_color, clock.text_color);
            assert_eq!(words.text_color, Some(crate::look::controls::Look::new(!light).c("text-muted")));
            assert_eq!(words.rect[3], clock.rect[3]);
            assert!((words.rect[3] - token_px("text-mono-caption") * 1.55).abs() < 0.6);
            assert!((between(&clock, &words) - gap).abs() < 0.6);
            assert_ne!(control.role, "button");
            assert!(!control.focusable);
            assert_eq!(control.border_width, 0.0);
            assert!(rt.find("live-step-peek-chevron").is_none());
            let (x, y) = rt.find("live-step-peek").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
            assert!(rt.find("live-plan-card").is_none());
        }
    }
}

#[test]
fn scrolling_the_whole_plan_away_offers_the_button_and_returning_hides_it() {
    let _clock = Clock::fixed();
    let mut rt = window(false, true, FontSmoothing::Off);
    rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, 0.0));
    draw_pending_layout(&mut rt);
    assert!(keyed(&rt, "plan/plan-head-word").visible[3] > 0.0);
    assert_ne!(keyed(&rt, "live-step-peek").role, "button");

    rt.update(|_, tx| tx.scroll_to_bottom_instant("messages"));
    draw_pending_layout(&mut rt);
    assert_eq!(keyed(&rt, "plan/plan-head-word").visible[3], 0.0);
    let control = keyed(&rt, "live-step-peek");
    assert_eq!(control.role, "button");
    assert_eq!(control.label.as_deref(), Some("Show the plan, step 2 of 3"));
    let (x, y) = rt.find("live-step-peek").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.find("live-plan-card").is_some());

    rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, 0.0));
    draw_pending_layout(&mut rt);
    assert_ne!(keyed(&rt, "live-step-peek").role, "button");
    assert!(rt.find("live-plan-card").is_none());
}

#[test]
fn an_old_step_press_cannot_open_a_duplicate_after_the_card_becomes_visible() {
    let _clock = Clock::fixed();
    let mut rt = window(false, true, FontSmoothing::Off);
    let (x, y) = rt.find("live-step-peek").unwrap();
    assert_eq!(keyed(&rt, "live-step-peek").role, "button");
    rt.pointer_down(x, y);
    // Layout delivered an intersecting rectangle. The old button is still drawn until the next frame.
    rt.update(|s, _| {
        let (_, rect) = s.prompt_rail.live_plan_rect.as_mut().expect("a watched card");
        *rect = s.prompt_rail.viewport_rect;
    });
    rt.pointer_up(x, y);
    // Apply the old release before the next layout notification can reap a duplicate.
    rt.frame(0.016);
    assert!(!rt.state.activity_open.keys().any(|key| key.starts_with("live-plan/")));
    assert!(rt.find("live-plan-card").is_none());
}

#[test]
fn actual_scrolling_switches_at_sixty_percent_in_both_smoothings() {
    let _clock = Clock::fixed();
    for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
        let mut rt = window(false, true, smoothing);
        rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, 0.0));
        draw_pending_layout(&mut rt);
        // The retained tree has the actual card bounds even when the viewport clips the card.
        let card = keyed(&rt, "live-whole-plan");
        let viewport = keyed(&rt, "messages").rect;
        let overlap_cut = card.rect[1] - viewport[1];
        for (share, expect_pill) in [(0.61, false), (0.59, true), (0.61, false)] {
            let offset = overlap_cut + card.rect[3] * (1.0 - share);
            rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, offset));
            draw_pending_layout(&mut rt);
            let card = keyed(&rt, "live-whole-plan");
            let measured = card.visible[3] / card.rect[3];
            assert!((measured - share).abs() < 0.009, "{smoothing:?}: wanted {share}, drew {measured}");
            let control = keyed(&rt, "live-step-peek");
            assert_eq!(control.role == "button", expect_pill, "{smoothing:?}: {measured:.3} visible");
            assert_eq!(control.border_width > 0.0, expect_pill);
        }
    }
}

#[test]
fn a_plan_mounting_into_a_thread_that_already_has_its_size_is_plain_on_its_first_frame() {
    // ThreadItems.tsx:933–949: before the observer first reports, the count is the plain span (:977–979), so a whole
    // plan arriving in a thread that is already laid out never flashes the pill for a frame.
    let _clock = Clock::fixed();
    let mut s = State::default();
    seed(&mut s);
    s.prompt_rail.viewport_rect = [0.0, 0.0, 1215.0, 800.0];
    assert!(s.prompt_rail.live_plan_rect.is_none(), "the new card has not reported where it is");
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let control = keyed(&rt, "live-step-peek");
    assert_ne!(control.role, "button", "no pill on the first frame");
    assert_eq!(control.text.as_deref(), Some("step 2 of 3"));
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("live-step-peek-chevron")));
}

/// Electron ThreadItems.tsx:1136–1144,1172–1183 and shell.css:10043–10047:
/// after the whole plan, the action and the plain count share the padded live
/// line. This is a different "Check the result" from the one in the card.
#[test]
fn the_action_and_plain_plan_count_sit_in_the_padded_live_line() {
    let _clock = Clock::fixed();
    let rt = window(false, false, FontSmoothing::Off);
    let els = rt.elements();
    let caption = keyed(&rt, "live-step-peek");
    let action = keyed(&rt, "live-step-label");
    assert_eq!(action.text.as_deref(), Some("Check the result"));
    assert_eq!(caption.text.as_deref(), Some("step 2 of 3"));
    let line = els[caption.parent.expect("the step caption is in the live line")].rect;
    let thought = els.iter().find(|e| e.text.as_deref() == Some("Checking the fixture")
        && e.key.as_deref().is_some_and(|k| k.starts_with("fold-words/"))).expect("the preceding folded thought");
    let padding_rule = SHELL.split_once("\n.lc-livestep {").unwrap().1.split_once('}').unwrap().0;
    assert!(padding_rule.contains("padding: var(--lc-space-3) 0"));
    let pad = token_px("space-3");
    let face = els.iter().filter(|e| e.parent == caption.parent)
        .map(|e| e.rect[3]).fold(0.0, f32::max);
    let center = |r: [f32; 4]| r[1] + r[3] * 0.5;
    assert!((line[3] - (face + 2.0 * pad)).abs() < 0.08, "both vertical insets, live line {line:?}, face {face}");
    for words in [action, caption] {
        assert!((center(words.rect) - (line[1] + pad + face / 2.0)).abs() < 0.08,
            "center inside the authored padding: {words:?}");
        assert!(words.rect[1] > thought.rect[1] + thought.rect[3]);
    }
}
