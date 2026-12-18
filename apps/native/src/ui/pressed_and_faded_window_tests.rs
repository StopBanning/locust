//! The real window's quiet controls under the mouse (Big Brother, 6 Dec, M1 and M2), through `look::press`: the
//! sidebar's conversation row and its `⋯`, the header's icons and the model chip under the message box.
//!
//! Electron: `.lc-conv` fades its background over `--lc-motion-hover` on `--lc-ease` (shell.css:20039; tokens.css:586,
//! 588) and its `⋯` its opacity on the same (shell.css:11402); `.lc-headicon` likewise (shell.css:15976). None of the
//! three has an `:active` rule, so the pressed wash is Electron's one, `--lc-lime-tint-strong`
//! (`.lc-dialog__close:active`, shell.css:10790-10792), let go over `--lc-motion-press` (tokens.css:585).
use super::*;
use rune::{Env, FontSmoothing, Runtime};

const ROW: &str = "recent-row-press";
const TITLE: &str = "conversation-open-row-press";
const ACTION: &str = "org-menu-open-row-press";
const STEP: f64 = 1.0 / 60.0;

/// The demo window with one conversation in the sidebar, open in the thread, in both themes and both window sizes.
fn every_window(mut check: impl FnMut(&mut Runtime<State>, bool)) {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            let mut s = State {
                demo: true,
                appearance: Some(dark),
                layout_pref: "wide".into(),
                ..State::default()
            };
            s.browser.initialized = true;
            s.teammates.push(Teammate {
                id: "tm_row".into(),
                name: "Row".into(),
                role: "Custom".into(),
                runtime: None,
                model: None,
                account: None,
                busy: false,
                runs_in: "ask".into(),
                folder: None,
            });
            let id = "row-press".to_owned();
            s.recent.push(ConversationRow {
                id: id.clone(),
                title: "Check the folder".into(),
                teammate: "Row".into(),
                started_by: "native".into(),
                state: "completed".into(),
                updated: "2026-11-08T21:24:00Z".into(),
            });
            s.conversations.insert(
                "tm_row".into(),
                Conversation {
                    conversation_id: Some(id.clone()),
                    turns: vec![("You".into(), "Check the folder".into())],
                },
            );
            // App.tsx:9954,10159–10161: press the workroom tools on a held
            // conversation, rather than a saved sidebar row with no held run.
            s.ledger = Some(crate::LedgerPane {
                cold_tip: None,
                header: s.teammates[0].clone(),
                conversation: crate::Conversation {
                    conversation_id: Some(id.clone()),
                    turns: vec![("You".into(), "Check the folder".into())],
                },
                items: vec![ledger::Item::User("Check the folder".into())],
                dir: std::path::PathBuf::new(),
                worker: None,
                snapshot: ledger::Snapshot { tip: id, ..Default::default() },
                due: f64::INFINITY,
                loading: false,
                after_tip: None,
                after_tip_deadline: None,
                backoff: 0.0,
            });
            let mut fonts =
                rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
            fonts.set_font_smoothing(FontSmoothing::On);
            let mut rt = Runtime::with_text(s, crate::view, size, Env::new(dark, 1.0), fonts);
            run(&mut rt, 0.5);
            check(&mut rt, dark);
        }
    }
}

fn run(rt: &mut Runtime<State>, seconds: f64) {
    for _ in 0..(seconds / STEP).round() as usize {
        rt.frame(STEP);
    }
}

fn part(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("real window did not draw {key}"))
}

fn centre(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = part(rt, key).rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// The premultiplied fills drawn on the element's rect, back to front (a row and its title share one).
fn fills_on(rt: &Runtime<State>, key: &str) -> Vec<[f32; 4]> {
    let r = part(rt, key).rect;
    rt.instances
        .iter()
        .filter(|i| (0..4).all(|k| (i.rect[k] - r[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .map(|i| i.fill)
        .collect()
}

/// The premultiplied fill of the element's own instance, if it draws one.
fn painted(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    fills_on(rt, key).first().copied()
}

fn away(rt: &mut Runtime<State>) {
    // The middle of the thread, clear of every control.
    let r = part(rt, "thread-header-actions").rect;
    rt.pointer_move(r[0] - 200.0, r[1] + 300.0);
}

// case: shell.css:20039 (`.lc-conv`: background over --lc-motion-hover, 140 ms, on --lc-ease), in and out. Big
// Brother asked ~80 ms in and ~150 ms out (M2); Electron's 140 ms both ways is the spec, so the wash is still on its
// way at 80 ms and gone by 150 ms.
#[test]
fn the_conversation_rows_wash_fades_in_and_out_over_140ms() {
    every_window(|rt, dark| {
        let (x, y) = centre(rt, TITLE);
        rt.pointer_move(x, y);
        run(rt, 0.08);
        let early = part(rt, ROW).hover;
        assert!(
            early > 0.05 && early < 0.99,
            "dark {dark}: not at once, and not yet whole at 80ms: {early}"
        );
        run(rt, 0.08);
        assert!(part(rt, ROW).hover > 0.999, "dark {dark}: whole by 140ms");
        away(rt);
        run(rt, 0.07);
        let half = part(rt, ROW).hover;
        assert!(
            half > 0.05 && half < 0.95,
            "dark {dark}: on its way out at 70ms: {half}"
        );
        run(rt, 0.08);
        assert_eq!(part(rt, ROW).hover, 0.0, "dark {dark}: gone by 150ms");
    });
}

// case: shell.css:11402 (`.lc-teammate__missionmenu { transition: opacity var(--lc-motion-hover) var(--lc-ease) }`)
// beside shell.css:20190-20193 (shown on `.lc-convrow:hover`): the `⋯` comes and goes with the row's wash, frame by
// frame, never ahead of it or behind it.
#[test]
fn the_rows_dots_follow_its_wash_frame_by_frame() {
    every_window(|rt, dark| {
        let (x, y) = centre(rt, TITLE);
        rt.pointer_move(x, y);
        let mut between = 0;
        for _ in 0..12 {
            rt.frame(STEP);
            let (wash, dots) = (part(rt, ROW).hover, part(rt, ACTION).opacity);
            assert!(
                (wash - dots).abs() < 0.02,
                "dark {dark}: the ⋯ at {dots} beside a wash at {wash}"
            );
            between += (wash > 0.05 && wash < 0.95) as usize;
        }
        assert!(
            between >= 3,
            "dark {dark}: the ⋯ fades in over several frames, not one ({between})"
        );
        away(rt);
        let mut between = 0;
        for _ in 0..12 {
            rt.frame(STEP);
            let (wash, dots) = (part(rt, ROW).hover, part(rt, ACTION).opacity);
            assert!(
                (wash - dots).abs() < 0.02,
                "dark {dark}: the ⋯ at {dots} beside a wash at {wash}"
            );
            between += (wash > 0.05 && wash < 0.95) as usize;
        }
        assert!(
            between >= 3,
            "dark {dark}: the ⋯ fades out over several frames, not one ({between})"
        );
        assert_eq!(
            part(rt, ACTION).opacity,
            0.0,
            "dark {dark}: gone with the wash"
        );
    });
}

// case: shell.css:20022-20045 (`.lc-conv`, no `:active`) and :10790-10792; Big Brother M1. The row draws its
// pressed wash while the mouse is down (on the part that takes the press), and lets go over 120 ms.
#[test]
fn the_conversation_row_draws_its_pressed_wash_while_the_mouse_is_down() {
    every_window(|rt, dark| {
        let l = crate::look::controls::Look::new(dark);
        let (x, y) = centre(rt, TITLE);
        rt.pointer_move(x, y);
        run(rt, 0.3);
        // The row and its title share a rect: under the pointer only the row draws there (its ground and hover).
        let hovered = fills_on(rt, TITLE).len();
        rt.pointer_down(x, y);
        rt.frame(STEP);
        assert!(
            part(rt, TITLE).press > 0.99,
            "dark {dark}: lands on the down"
        );
        let fills = fills_on(rt, TITLE);
        assert_eq!(
            fills.len(),
            hovered + 1,
            "dark {dark}: the title draws its pressed wash over the row"
        );
        let wash = *fills.last().unwrap();
        let want = crate::look::controls::over_to(l.c("hover-surface"), l.c("lime-tint-strong"));
        assert!(
            (wash[3] - want.a).abs() < 2e-3,
            "dark {dark}: {wash:?} over the hover, want {want:?}"
        );
        rt.pointer_up(x, y);
        run(rt, 0.06);
        let half = part(rt, TITLE).press;
        assert!(
            half > 0.05 && half < 0.95,
            "dark {dark}: on its way out at 60ms: {half}"
        );
        run(rt, 0.08);
        assert_eq!(part(rt, TITLE).press, 0.0, "dark {dark}: gone by 120ms");
        assert_eq!(
            fills_on(rt, TITLE).len(),
            hovered,
            "dark {dark}: nothing of the press left drawn"
        );
    });
}

// case: shell.css:11387-11414 (`.lc-teammate__missionmenu`, no `:active`) and :10790-10792; Big Brother M1. The `⋯`
// is a header icon (controls::head_icon) and presses as one.
#[test]
fn the_rows_dots_draw_their_pressed_wash_while_the_mouse_is_down() {
    every_window(|rt, dark| {
        let (x, y) = centre(rt, ACTION);
        rt.pointer_move(x, y);
        run(rt, 0.3);
        rt.pointer_down(x, y);
        rt.frame(STEP);
        assert!(
            part(rt, ACTION).press > 0.99,
            "dark {dark}: the ⋯ lands its press on the down"
        );
        let want = crate::look::controls::Look::new(dark).c("lime-tint-strong");
        assert!(
            (painted(rt, ACTION).unwrap()[3] - want.a).abs() < 2e-3,
            "dark {dark}: shows lime-tint-strong"
        );
    });
}

// case: shell.css:15965-15983 (`.lc-headicon`: 140 ms fade, no `:active`) and :10790-10792; Big Brother M1 and M2.
// Every icon in the thread's header (rune-kit's IconButton, the terminal toggle's own row, header_menu's own row)
// presses and fades by the same rule.
#[test]
fn every_header_icon_draws_its_pressed_wash_and_fades_its_hover() {
    every_window(|rt, dark| {
        let want = crate::look::controls::Look::new(dark).c("lime-tint-strong");
        for key in [
            "inspector-open",
            "terminal-toggle",
            "browser-toggle",
            "thread-header-more",
        ] {
            let (x, y) = centre(rt, key);
            rt.pointer_move(x, y);
            run(rt, 0.07);
            let half = part(rt, key).hover;
            assert!(
                half > 0.05 && half < 0.95,
                "dark {dark}: {key}'s hover on its way at 70ms: {half}"
            );
            run(rt, 0.1);
            assert!(
                part(rt, key).hover > 0.999,
                "dark {dark}: {key}'s hover whole by 140ms"
            );
            rt.pointer_down(x, y);
            rt.frame(STEP);
            assert!(
                part(rt, key).press > 0.99,
                "dark {dark}: {key} lands its press on the down"
            );
            let wash = painted(rt, key).unwrap_or_else(|| panic!("{key} draws its press"));
            assert!(
                (wash[3] - want.a).abs() < 2e-3,
                "dark {dark}: {key} shows lime-tint-strong, drew {wash:?}"
            );
            // Let go off the icon: the press goes out the same way, and nothing opens.
            away(rt);
            rt.pointer_up(0.0, 0.0);
            run(rt, 0.06);
            let half = part(rt, key).press;
            assert!(
                half > 0.05 && half < 0.95,
                "dark {dark}: {key}'s press on its way out at 60ms: {half}"
            );
            run(rt, 0.1);
            assert_eq!(
                part(rt, key).press,
                0.0,
                "dark {dark}: {key}'s press gone by 120ms"
            );
            assert_eq!(
                part(rt, key).hover,
                0.0,
                "dark {dark}: {key}'s hover gone by 150ms"
            );
        }
    });
}

// case: Big Brother M1 and M2 for the model chip, which Electron neither fades nor presses (`.lc-control`,
// shell.css:9104-9121; `.lc-composer__under`, shell.css:25234-25254): ~80 ms in, ~150 ms out, the pressed wash on
// the down.
#[test]
fn the_model_chip_under_the_box_fades_and_presses() {
    every_window(|rt, dark| {
        let (x, y) = centre(rt, "model-chip");
        rt.pointer_move(x, y);
        run(rt, 0.04);
        let half = part(rt, "model-chip").hover;
        assert!(
            half > 0.05 && half < 0.95,
            "dark {dark}: on its way at 40ms: {half}"
        );
        run(rt, 0.06);
        assert!(
            part(rt, "model-chip").hover > 0.999,
            "dark {dark}: whole by 80ms"
        );
        rt.pointer_down(x, y);
        rt.frame(STEP);
        assert!(
            part(rt, "model-chip").press > 0.99,
            "dark {dark}: lands its press on the down"
        );
        let want = crate::look::controls::Look::new(dark).c("lime-tint-strong");
        // The chip's wash is a layer over its row: what the two draw together.
        let wash = fills_on(rt, "model-chip")
            .into_iter()
            .reduce(|under, over| std::array::from_fn(|k| over[k] + under[k] * (1.0 - over[3])))
            .expect("the chip draws its press");
        assert!(
            (wash[3] - want.a).abs() < 2e-3,
            "dark {dark}: shows lime-tint-strong, drew {wash:?}"
        );
        away(rt);
        rt.pointer_up(0.0, 0.0);
        run(rt, 0.1);
        let late = part(rt, "model-chip").hover;
        assert!(
            late > 0.0 && late < 0.5,
            "dark {dark}: still going out at 100ms: {late}"
        );
        run(rt, 0.07);
        assert_eq!(
            part(rt, "model-chip").hover,
            0.0,
            "dark {dark}: gone by 150ms"
        );
        assert_eq!(
            part(rt, "model-chip").press,
            0.0,
            "dark {dark}: its press gone too"
        );
    });
}
