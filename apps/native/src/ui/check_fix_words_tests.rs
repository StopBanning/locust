//! a-turn-sent-back-to-fix-is-said-as-locusts.test.tsx, the line and card cases, drawn headless.
use super::*;
use locust_core::edit_check::EditCheckOutcome;
use rune::{Env, Runtime};

type Draw = Box<dyn Fn(&State, &Palette) -> El>;
thread_local! {
    static DRAW: std::cell::RefCell<Option<Draw>> = const { std::cell::RefCell::new(None) };
}
fn view(s: &State, _: &mut Cx<State>) -> El {
    DRAW.with(|d| col().w_full().child(d.borrow().as_ref().map_or_else(col, |f| f(s, &Palette::new(true)))))
}
fn words(el: impl Fn(&State, &Palette) -> El + 'static) -> String {
    DRAW.with(|d| *d.borrow_mut() = Some(Box::new(el)));
    let mut rt = Runtime::new(State::default(), view, (900.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

#[test]
fn says_what_failed_and_which_fix_it_is_with_what_was_sent_a_click_away() {
    let first = words(|s, p| check_fix_line("npm test", 1, 2, "FAIL adds two numbers", None, p, s, "fix-1"));
    assert!(first.contains("npm test failed, so Locust sent it back"), "{first}");
    assert!(first.contains("fix 1 of 2"), "{first}");
    assert!(first.contains("What Locust sent"), "{first}");
    // What was sent waits behind the click.
    assert!(!first.contains("FAIL adds two numbers"), "{first}");
    let second = words(|s, p| check_fix_line("npm test", 2, 2, "FAIL adds three numbers", None, p, s, "fix-2"));
    assert!(second.contains("npm test still failed, so Locust sent it back again"), "{second}");
    assert!(second.contains("fix 2 of 2"), "{second}");
}

#[test]
fn names_whom_it_went_back_to_when_the_conversation_has_a_teammate() {
    let first = words(|s, p| check_fix_line("npm test", 1, 2, "x", Some("Wren"), p, s, "fix-1"));
    assert!(first.contains("failed, so Locust sent it back to Wren"), "{first}");
    let second = words(|s, p| check_fix_line("npm test", 2, 2, "x", Some("Wren"), p, s, "fix-2"));
    assert!(second.contains("still failed, so Locust sent it back to Wren again"), "{second}");
}

// case: a pass after a fix is the fix's; after the person's own turn it is the turn's
#[test]
fn a_pass_after_a_fix_is_the_fixs_after_the_persons_own_turn_it_is_the_turns() {
    let after_fix = words(|s, p| card("m_fix2", "npm test", EditCheckOutcome::Passed, &[], false, false, Some(2), true, Some("Wren"), p, s));
    assert!(after_fix.contains("passed after fix 2."), "{after_fix}");
    let after_turn = words(|s, p| card("m_1", "npm test", EditCheckOutcome::Passed, &[], false, false, None, true, Some("Wren"), p, s));
    assert!(after_turn.contains("passed after this turn."), "{after_turn}");
}

fn fix_line_window(dark: bool, smoothing: rune::FontSmoothing) -> Runtime<State> {
    fixture(dark, smoothing, (900.0, 600.0), false)
}

fn fixture(dark: bool, smoothing: rune::FontSmoothing, size: (f32, f32), long: bool) -> Runtime<State> {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut initial = State::default();
    initial.demo = long;
    let mut rt = Runtime::with_text(initial, |s, cx| {
        let command = if s.demo { "npm test -- --test-name-pattern=check ".repeat(6) } else { "npm test".into() };
        let prompt = "npm test says the checks failed.\n".repeat(80);
        col().w_full().child(check_fix_line(&command, 2, 4, &prompt, Some("Wren"),
            &Palette::new(cx.system_dark()), s, "fix"))
    }, size, Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn fix_part(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn press_fix_summary(rt: &mut Runtime<State>) {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (x, y) = rt.find("check-fix-toggle-fix").expect("the send disclosure");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

// case: shell.css:10508–10519 limits and indents the border-backed note.
#[test]
fn the_check_fix_line_is_a_narrow_note_with_a_left_edge() {
    for dark in [true, false] {
        // Keep the exact cap assertion, but use content wide enough to hit it.
        // Electron shell.css:10509–10510 uses a cap, not a forced width.
        let rt = fixture(dark, rune::FontSmoothing::Off, (900.0, 600.0), true);
        let card = fix_part(&rt, "check-fix-line-fix");
        let toggle = fix_part(&rt, "check-fix-toggle-fix");
        let l = crate::look::controls::Look::new(dark);
        assert_eq!(card.role, "note");
        assert_eq!(card.border, l.c("border-button"));
        assert_eq!(card.border_width, 2.0);
        assert_eq!(card.rect[2], 640.0);
        assert!((toggle.rect[0] - card.rect[0] - 12.0).abs() < 0.5, "10px padding and 2px border");
        assert_eq!(card.fill, rune::Color::TRANSPARENT);
    }
}

// case: CheckFixLine.tsx:29–35 and shell.css:10521–10535 give only the command the secondary mono ink.
#[test]
fn the_check_fix_sentence_keeps_both_inks_in_one_line() {
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = fix_line_window(dark, smoothing);
            let words = fix_part(&rt, "check-fix-sentence-fix");
            assert_eq!(words.text.as_deref(), Some("npm test still failed, so Locust sent it back to Wren again"));
            let [x, y, w, h] = words.rect;
            assert!((h - 13.0 * 1.55).abs() <= 1.0, "description line: {words:?}");
            for token in ["text-secondary", "text-muted"] {
                assert!(rt.instances.iter().any(|i| {
                    i.params[1] == rune::render::KIND_GLYPH && i.fill == l.c(token).premul(1.0)
                        && i.rect[0] >= x - 1.0 && i.rect[0] < x + w && i.rect[1] >= y - 1.0 && i.rect[1] < y + h
                }), "line has {token} glyphs");
            }
        }
    }
}

// case: CheckFixLine.tsx:37–39 and shell.css:10537–10545; the summary's name is its words, with muted resting ink.
#[test]
fn the_check_fix_summary_is_a_muted_disclosure_named_by_its_words() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let mut rt = fix_line_window(dark, rune::FontSmoothing::Off);
        let summary = fix_part(&rt, "check-fix-summary-fix");
        let toggle = fix_part(&rt, "check-fix-toggle-fix");
        assert_eq!(summary.text.as_deref(), Some("What Locust sent"));
        assert_eq!(summary.text_color, Some(l.c("text-muted")));
        assert_eq!(toggle.role, "button");
        assert!(toggle.focusable);
        assert_eq!(toggle.label.as_deref(), Some("What Locust sent"));
        assert!(toggle.rect[2] < 200.0, "the disclosure is only as wide as its words and marker");
        let (x, y) = rt.find("check-fix-toggle-fix").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..60 { rt.frame(0.016); }
        let ink = l.c("text-secondary").premul(1.0);
        let pixels: Vec<_> = rt.instances.iter().filter(|i| {
            i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0] >= summary.rect[0] - 0.5 && i.rect[0] < summary.rect[0] + summary.rect[2]
                && i.rect[1] >= summary.rect[1] - 1.0 && i.rect[1] < summary.rect[1] + summary.rect[3]
        }).map(|i| i.fill).collect();
        assert!(pixels.iter().any(|p| p.iter().zip(ink).all(|(a,b)| (a-b).abs() < 1e-4)),
            "hover must paint secondary ink, hover: {}, inks: {pixels:?}",
            fix_part(&rt, "check-fix-toggle-fix").hover);
        assert!(!rt.frame(0.016), "the hover is at rest");
    }
}

// case: CheckFixLine.tsx:37–39, shell.css:10547–10554 puts the full prompt behind a disclosure in a bare capped scroller.
#[test]
fn what_locust_sent_opens_a_capped_plain_scroller_and_closes_it_again() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        let mut rt = fix_line_window(dark, rune::FontSmoothing::Off);
        assert!(rt.find("check-fix-prompt-fix").is_none());
        press_fix_summary(&mut rt);
        let shown = fix_part(&rt, "check-fix-prompt-fix");
        assert_eq!(shown.fill, rune::Color::TRANSPARENT);
        assert_eq!(shown.border_width, 0.0);
        assert_eq!(shown.rect[3], 320.0);
        let prompt = || "npm test says the checks failed.\n".repeat(80);
        let find_prompt = |rt: &Runtime<State>| rt.elements().into_iter()
            .find(|e| e.text.as_deref() == Some(prompt().as_str())).expect("the prompt words are drawn");
        let prior = find_prompt(&rt);
        assert!(prior.rect[3] > shown.rect[3]);
        assert!(prior.visible[3] <= shown.rect[3]);
        rt.wheel(shown.rect[0] + 24.0, shown.rect[1] + 24.0, -110.0);
        assert!(rt.frame(0.016), "the wheel starts motion");
        let mut at_rest = false;
        for _ in 0..120 {
            if !rt.frame(0.016) {
                at_rest = true;
                break;
            }
        }
        let settled = find_prompt(&rt).rect;
        assert!(settled[1] < prior.rect[1], "the prompt can be scrolled independently");
        assert!(at_rest && !rt.frame(0.016), "the scroll stops drawing frames");
        assert_eq!(find_prompt(&rt).rect, settled, "the settled prompt does not drift");
        press_fix_summary(&mut rt);
        assert!(rt.find("check-fix-prompt-fix").is_none());
        assert!(rt.state.draft.text.is_empty() && rt.state.flight.is_none());
    }
}

// case: shell.css:10509–10516 (align-self: flex-start, max-width: 640px); a compact note fits its text,
// but the 640px maximum still bites once the words need it.
#[test]
fn the_check_fix_note_fits_its_contents_instead_of_filling_the_thread() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        for mode in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = fixture(dark, mode, (900.0, 600.0), false);
            let card = fix_part(&rt, "check-fix-line-fix").rect;
            let said = fix_part(&rt, "check-fix-said-fix").rect;
            let count = fix_part(&rt, "check-fix-count-fix").rect;
            assert!(card[2] < 600.0, "short content must not fill the 640px cap: {card:?}");
            assert!((said[0] - card[0] - 12.0).abs() < 0.5, "2px rule plus 10px inset");
            assert!((card[0] + card[2] - count[0] - count[2]).abs() < 0.5,
                "the note should end at the count, not add a right inset");
            assert!((said[1] - card[1] - 2.0).abs() < 0.5, "2px top inset");

            let narrow = fixture(dark, mode, (380.0, 600.0), true);
            let wrapped = fix_part(&narrow, "check-fix-line-fix").rect;
            let words = fix_part(&narrow, "check-fix-sentence-fix").rect;
            assert!(wrapped[2] <= 380.5, "the long note must not spill past its column: {wrapped:?}");
            assert!(words[3] > 13.0 * 1.55, "the capped sentence wraps: {words:?}");
        }
    }
}

// case: CheckFixLine.tsx:37–39 and shell.css:10547–10554 (pre has 4px before it and
// fills the intrinsic note width; it does not expand the note to the width cap).
#[test]
fn what_locust_sent_fills_the_short_note_with_the_browser_disclosure_gap() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        for mode in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut rt = fix_line_window(dark, mode);
            let before = fix_part(&rt, "check-fix-line-fix").rect;
            press_fix_summary(&mut rt);
            let card = fix_part(&rt, "check-fix-line-fix").rect;
            let summary = fix_part(&rt, "check-fix-toggle-fix").rect;
            let prompt = fix_part(&rt, "check-fix-prompt-fix").rect;
            assert!((before[2] - card[2]).abs() < 0.5, "a shorter pre must not widen the note");
            assert!((prompt[0] - summary[0]).abs() < 0.5, "pre and disclosure begin at the same inset");
            assert!((prompt[1] - summary[1] - summary[3] - 4.0).abs() < 0.5, "space-2 before the pre");
            assert!((card[0] + card[2] - prompt[0] - prompt[2]).abs() < 0.5,
                "pre fills the width already set by the short explanation");
        }
    }
}

// case: Thread.tsx:1740–1744 mounts the note at the automatic turn, instead of rendering a person's bubble.
#[test]
fn a_rendered_check_fix_turn_reaches_the_note_and_its_disclosure() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = Runtime::with_text(State::default(), |s, _| {
        crate::messages::message_column(
            &[ledger::Item::CheckFix {
                command: "npm test".into(), fix: 2, of: 4, prompt: "Fix the check.".into(),
            }],
            "Wren", &Palette::new(true), s,
        )
    }, (900.0, 600.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.frame(0.0);
    assert_eq!(fix_part(&rt, "check-fix-line-preview/ledger-item-0").role, "note");
    let toggle = "check-fix-toggle-preview/ledger-item-0";
    let (x, y) = rt.find(toggle).expect("the mounted turn offers its own disclosure");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(fix_part(&rt, toggle).label.as_deref(), Some("What Locust sent"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Fix the check.")));
    assert!(rt.state.draft.text.is_empty() && rt.state.flight.is_none(), "disclosing never sends");
}

fn fix_turn_gap_window(preceding: &str) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::thread_attachment_scene(&mut s);
    s.ledger_restored = preceding == "marker";
    let pane = s.ledger.as_mut().unwrap();
    pane.items.clear();
    if preceding == "turn" {
        pane.items.push(ledger::Item::User("Check our sample.".into()));
        pane.items.push(ledger::Item::Assistant {
            item_id: "before-fix".into(), text: "The sample is ready.".into(), r#final: true,
        });
    }
    pane.items.push(ledger::Item::CheckFix {
        command: "npm test".into(), fix: 1, of: 2, prompt: "The check has something to fix.".into(),
    });
    pane.snapshot.items = pane.items.clone();
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.1);
    rt
}

// case: the check-fix line opens a turn with the 22px gap, except when it is the column's first child
// Thread.tsx:1817; shell.css:10500–10506; tokens.css --lc-thread-turn-gap and --lc-space-5 (3f8b2e0b2).
#[test]
fn the_mounted_check_fix_gap_follows_the_preceding_painted_child() {
    let tokens = crate::look::tokens(true);
    let gap = tokens.px("thread-turn-gap");
    for preceding in ["marker", "first", "turn"] {
        let rt = fix_turn_gap_window(preceding);
        let nodes = rt.elements();
        let line = nodes.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("check-fix-line-"))).unwrap();
        let before = match preceding {
            "marker" => nodes.iter().find(|e| e.key.as_deref() == Some("mission-started")).unwrap().rect,
            "turn" => nodes.iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/ledger-item-1"))).unwrap().rect,
            _ => {
                // Removing the start marker leaves the line as the first painted child. Nothing inserted above it.
                let book = nodes.iter().find(|e| e.key.as_deref() == Some("messages")).unwrap();
                let inset = tokens.px("space-7");
                assert!((line.rect[1] - book.rect[1] - inset).abs() < 0.5, "{:?} {:?}", line.rect, book.rect);
                continue;
            }
        };
        let observed = line.rect[1] - before[1] - before[3];
        assert!((observed - gap).abs() < 0.5, "{preceding} gives {observed} not {gap}");
    }
}

/// The restored conversation's marker lives inside the thread's normal 24-point
/// column inset, not against the title strip. Thread.tsx:1700–1702 and shell.css:721–735.
#[test]
fn job232_started_marker_keeps_the_threads_top_inset() {
    let rt = fix_turn_gap_window("marker");
    let all = rt.elements();
    let rect = |key: &str| all.iter().find(|e| e.key.as_deref()==Some(key)).expect(key).rect;
    let top = rect("mission-started")[1] - rect("messages")[1];
    assert!(top >= 23.5, "marker has {top} points above it");
}
