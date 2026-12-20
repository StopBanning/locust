//! The `thread-rich` and `thread-rich-light` running-conversation scenes against Electron's `thread-rich` fixture
//! (`apps/native/scripts/electron-refs.mjs:107-121, 325-329`) and stylesheet (`shell.css` at `3f8b2e0b2`):
//! 1. Live step row (face, orb, "Check the result", "· 3s", "step 2 of 3" plain caption while the full card is in view)
//! 2. Composer Stop disc (40x40 radius 999, 14x14 stop-square radius 3, "Stop the running reply", harmless in demo)
//! 3. Plan card head (24x24 solving orb left, "PLAN" centred between orb and "1 of 3 done")
//! 4. Plan card running step (20x20 dotted wave spinner orb, no filled pulsing radio)
//! 5. Sidebar open conversation row (5 rows, "Inspect this synthetic fixture." first and highlighted, "2 running")
use super::*;
use rune::{Env, FontSmoothing, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

struct PinNow;
impl PinNow {
    fn at(ms: i64) -> Self {
        crate::messages::TEST_NOW_MS.set(Some(ms));
        Self
    }
}
impl Drop for PinNow {
    fn drop(&mut self) {
        crate::messages::TEST_NOW_MS.set(None);
    }
}

fn px(selector: &str, name: &str) -> f32 {
    let start = SHELL_CSS
        .rfind(&format!("\n{selector} {{"))
        .unwrap_or_else(|| panic!("no rule {selector}"));
    let rule = SHELL_CSS[start..].split('}').next().unwrap();
    rule.lines()
        .map(str::trim)
        .find_map(|l| l.strip_prefix(&format!("{name}:")))
        .unwrap_or_else(|| panic!("no {name} in {selector}"))
        .trim()
        .trim_end_matches(';')
        .trim_end_matches("px")
        .parse()
        .unwrap()
}

fn render_rich(light: bool, smoothing: FontSmoothing) -> (PinNow, Runtime<State>, Vec<rune::ElementInfo>) {
    let pin = PinNow::at(1_795_910_400_000);
    let mut s = State::default();
    if light {
        thread_rich_light_scene(&mut s);
    } else {
        thread_rich_scene(&mut s);
    }
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(!light, 1.0));
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt.frame(0.016);
    let els = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    (pin, rt, els)
}

fn keyed<'a>(els: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    els.iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

#[test]
fn thread_rich_matches_electrons_five_running_thread_elements_in_both_themes_and_smoothings() {
    let head_rule = {
        let at = SHELL_CSS.rfind("\n.lc-plancard__head {").expect("shell.css .lc-plancard__head");
        let rest = &SHELL_CSS[at..];
        &rest[..rest.find('}').unwrap()]
    };
    assert!(head_rule.contains("justify-content: space-between;"));
    let stop_w = px(".lc-composer__controls .lc-stopsquare", "width");
    let stop_h = px(".lc-composer__controls .lc-stopsquare", "height");
    let stop_r = px(".lc-composer__controls .lc-stopsquare", "border-radius");

    for (light, smoothing) in [
        (false, FontSmoothing::Off),
        (false, FontSmoothing::On),
        (true, FontSmoothing::Off),
        (true, FontSmoothing::On),
    ] {
        let (_pin, mut rt, els) = render_rich(light, smoothing);
        let dark = !light;
        let l = crate::look::controls::Look::new(dark);

        // 1. Live step row: teammate face (34), orb (26, composing), "Check the result", "· 3s", "step 2 of 3" caption.
        let face = els
            .iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("thread-face-live-")))
            .expect("live step teammate face");
        assert_eq!([face.rect[2], face.rect[3]], [34.0, 34.0]);
        let live_orb = keyed(&els, "live-step-orb");
        assert_eq!(live_orb.trace_namespace.map(|(_, s)| s), Some("composing"));
        assert_eq!([live_orb.rect[2], live_orb.rect[3]], [26.0, 26.0]);
        let live_label = keyed(&els, "live-step-label");
        assert_eq!(live_label.label.as_deref().or(live_label.text.as_deref()), Some("Check the result"));
        assert!(live_label.rect[2] > 0.0 && live_label.rect[3] > 0.0, "live label measured in {smoothing:?}");
        let live_time = keyed(&els, "live-step-time");
        assert_eq!(live_time.text.as_deref(), Some("3s"));
        assert_eq!((keyed(&els, "live-step-time-dot").role, keyed(&els, "live-step-time-dot").text.as_deref()), ("presentation", None));
        assert!(live_time.rect[2] > 0.0 && live_time.rect[3] > 0.0, "live time measured in {smoothing:?}");
        let peek = keyed(&els, "live-step-peek");
        // ThreadItems.tsx:977–979 draws a non-button span while the full plan is in sight.
        assert_ne!(peek.role, "button");
        assert_eq!(peek.label, None);
        assert!(!peek.focusable);
        assert_eq!(peek.border_width, 0.0);
        assert!(els.iter().all(|e| e.key.as_deref() != Some("live-step-peek-chevron")));
        let peek_words = peek;
        assert_eq!(peek_words.text.as_deref(), Some("step 2 of 3"));
        assert!(peek_words.rect[2] > 0.0 && peek_words.rect[3] > 0.0, "peek words measured in {smoothing:?}");

        // 2. Composer Stop disc: .is-stop 40x40 disc with 14x14 stop-square radius 3, no send-arrow; harmless press.
        let send = keyed(&els, "send");
        assert_eq!(send.label.as_deref(), Some("Stop the running reply"));
        assert_eq!([send.rect[2], send.rect[3]], [crate::look::controls::SEND_SIZE; 2]);
        assert_eq!(send.radius, 999.0);
        let sq = keyed(&els, "stop-square");
        assert_eq!([sq.rect[2], sq.rect[3]], [stop_w, stop_h]);
        assert_eq!(sq.radius, stop_r);
        assert!(els.iter().all(|e| e.key.as_deref() != Some("send-arrow")), "no faint send arrow");
        assert!(els.iter().any(|e| e.key.as_deref() == Some("stop-beam")), "stop beam wraps Stop disc");
        assert!(rt.state.demo, "locked scene stays a demo so setup/poll never read disk");
        assert!(!crate::can_stop(&rt.state), "demo never invokes real Stop");
        let (sx, sy) = rt.find("send").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        assert!(!rt.state.stopping.is_pending(), "clicking Stop in a demo does nothing");

        // 3. Plan card head: 24x24 solving orb left, "PLAN" centred between orb and "1 of 3 done".
        let plan_orb = keyed(&els, "plan/plan-head-orb");
        assert_eq!(plan_orb.trace_namespace.map(|(_, s)| s), Some("solving"));
        assert_eq!([plan_orb.rect[2], plan_orb.rect[3]], [24.0, 24.0]);
        let plan_word = keyed(&els, "plan/plan-head-word");
        assert_eq!(plan_word.text.as_deref(), Some("PLAN"));
        assert!(plan_word.rect[2] > 0.0 && plan_word.rect[3] > 0.0, "PLAN measured in {smoothing:?}");
        let plan_counts = keyed(&els, "plan/plan-head-counts");
        let left_gap = plan_word.rect[0] - (plan_orb.rect[0] + plan_orb.rect[2]);
        let right_gap = plan_counts.rect[0] - (plan_word.rect[0] + plan_word.rect[2]);
        assert!(
            (left_gap - right_gap).abs() < 1.0 && left_gap > 8.0,
            "PLAN centred between orb and count: left={left_gap} right={right_gap}"
        );

        // 4. Plan card running step: 20x20 dotted wave spinner orb, no filled pulsing radio.
        let step_orb = keyed(&els, "plan/plan-orb/listening");
        assert_eq!(step_orb.trace_namespace.map(|(_, s)| s), Some("listening"));
        assert_eq!([step_orb.rect[2], step_orb.rect[3]], [20.0, 20.0]);
        assert!(
            els.iter().all(|e| !e.key.as_deref().is_some_and(|k| k.contains("is-pulsing"))),
            "running step wears the dotted spinner orb instead of the pulsing radio"
        );

        // 5. Sidebar lists all 5 rows with "Inspect this synthetic fixture." first and highlighted, "2 running".
        let rows: Vec<_> = els
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("recent-")))
            .collect();
        assert_eq!(rows.len(), 5, "5 sidebar rows (4 recent + open conversation)");
        let open_row = keyed(&els, "recent-synthetic-ledger");
        assert_eq!(open_row.fill, l.c("bg-selected"), "open conversation row highlighted");
        let sample_2 = keyed(&els, "recent-sample-2");
        assert!(open_row.rect[1] < sample_2.rect[1], "open conversation stands first");
        let open_title = keyed(&els, "conversation-title-synthetic-ledger");
        assert_eq!(
            open_title.text.as_deref().or(open_title.label.as_deref()),
            Some("Inspect this synthetic fixture.")
        );
        assert!(open_title.rect[2] > 0.0 && open_title.rect[3] > 0.0, "sidebar title measured in {smoothing:?}");
        let running_words = keyed(&els, "titlebar-running-words");
        assert_eq!(running_words.text.as_deref(), Some("2 running"));
    }
}

// case: the live row began three seconds before the window's clock, so with that clock pinned it says "3s", as
// Electron's thread-rich picture does (the picture tests pin the clock the same way, before the scene is built)
#[test]
fn the_live_row_began_three_seconds_before_the_windows_clock() {
    let _pin = PinNow::at(1_796_000_000_000);
    let mut s = State::default();
    thread_rich_scene(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let words: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w.trim().trim_start_matches('·').trim() == "3s"), "no \"3s\" in the live row: {words:?}");
}

#[test]
fn the_rich_pictures_show_the_three_agents_ready_in_the_electron_fixture() {
    // electron-refs.mjs READY is the three teammate runtimes, all installed and authenticated.
    for light in [false, true] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let (_pin, _, els) = render_rich(light, smoothing);
            assert_eq!(
                keyed(&els, "sidebar-ready-words").text.as_deref(),
                Some("3 agents ready"),
                "same discovery state as Electron for light={light}, smoothing={smoothing:?}",
            );
        }
    }
}

#[test]
fn the_rich_pictures_show_the_same_edit_choice_as_the_electron_composer() {
    // App.tsx:2387 at 3f8b2e0b2 starts the fixture's open composer in accept-edits; Composer.tsx:2622 calls it Edit.
    for light in [false, true] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let (_pin, _, els) = render_rich(light, smoothing);
            let chip = keyed(&els, "mode-chip");
            assert_eq!(chip.label.as_deref(), Some("Mode: Edit"));
            assert!(els.iter().any(|e| {
                e.text.as_deref() == Some("Edit")
                    && e.rect[0] >= chip.rect[0] && e.rect[0] < chip.rect[0] + chip.rect[2]
                    && e.rect[1] >= chip.rect[1] && e.rect[1] < chip.rect[1] + chip.rect[3]
            }), "Edit is drawn inside the permission chip");
        }
    }
}
