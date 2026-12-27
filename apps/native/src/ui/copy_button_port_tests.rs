//! The reply's Copy against Electron at main 3f8b2e0b2: CopyButton.tsx (its hover words and the word it shows once
//! pressed) and shell.css `.lc-agentline__copy` / `.lc-copy__said` (:23083-23120 at 3f8b2e0b2; the rules are the same
//! text in this tree's shell.css, which the tests read). Electron has no test of its own for these; each test measures
//! what Electron's code decides, through the button as a reply draws it.
use super::*;
use rune::Color;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COPY_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/CopyButton.tsx");

const BODY: &str = "The tests pass on the branch.";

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

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

/// The words CopyButton.tsx writes in single quotes right after `before` on the line that holds it.
fn tsx_quoted(before: &str) -> String {
    let line = COPY_TSX.lines().find(|l| l.contains(before)).unwrap_or_else(|| panic!("no {before} in CopyButton.tsx"));
    let from = line.find(before).unwrap() + before.len();
    line[from..].split('\'').nth(1).unwrap().to_owned()
}

/// The reply's Copy alone, as a reply's foot draws it, with what the clipboard last said.
fn drawn(feedback: Option<bool>) -> rune::Runtime<State> {
    // The layout cases pin the label, not whether real time on this machine has elapsed.
    let draw: fn(&State, &mut rune::Cx<State>) -> El = match feedback {
        Some(true) => |_, _| copy_fixture(copy_button_after_reading_label("Copied", BODY.into(), &Palette::new(true))),
        Some(false) => |_, _| copy_fixture(copy_button_after_reading_label("Not copied", BODY.into(), &Palette::new(true))),
        None => |s, _| copy_fixture(copy_button(s.copy_feedback.as_ref(), BODY.into(), &Palette::new(true))),
    };
    let mut rt = rune::Runtime::with_text(
        State::default(),
        draw,
        (400.0, 100.0),
        rune::Env::new(true, 1.0),
        { let _scope = rune::text::with_families("Figtree", "Geist Mono"); rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")) },
    );
    rt.frame(0.0);
    rt
}

fn copy_fixture(button: El) -> El {
    col().child(row().child(button.key("copy")))
}

fn info(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// How wide `words` lay out at `px`, in the mono face or the UI face: the advance the layout gives them, which places
/// the glyphs. It comes from the fonts' own metrics alone, so it is the same on every platform; the glyphs' masks are
/// not (whole pixels, and on the Mac grown by font smoothing's dilation by an amount set by the ink), so a run of their
/// edges cannot stand for the words' width everywhere.
fn laid_width(words: &str, px: f32, mono: bool) -> f32 {
    let mut probe = rune::Runtime::with_text(
        (words.to_owned(), px, mono),
        |(words, px, mono): &(String, f32, bool), _| {
            let mut t = text(words.clone()).key("probe").font(rune::TextStyle { size: *px, ..type_::BODY }).no_wrap();
            if *mono {
                t = t.spans(vec![rune::Span::new(0, words.len()).mono()]);
            }
            row().child(t)
        },
        (800.0, 100.0),
        rune::Env::new(true, 1.0),
        { let _scope = rune::text::with_families("Figtree", "Geist Mono"); rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")) },
    );
    probe.frame(0.0);
    probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect[2]
}

/// The glyphs drawn inside `rect`: their left and right edges and the colour of the first.
fn glyph_run(rt: &rune::Runtime<State>, rect: [f32; 4]) -> Option<(f32, f32, [f32; 4])> {
    let glyphs: Vec<&rune::render::Instance> = rt
        .instances
        .iter()
        .filter(|i| {
            i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0] >= rect[0] - 0.5
                && i.rect[0] + i.rect[2] <= rect[0] + rect[2] + 0.5
                && i.rect[1] >= rect[1] - 2.0
                && i.rect[1] + i.rect[3] <= rect[1] + rect[3] + 2.0
        })
        .collect();
    let first = glyphs.first()?;
    let left = glyphs.iter().map(|i| i.rect[0]).fold(f32::MAX, f32::min);
    let right = glyphs.iter().map(|i| i.rect[0] + i.rect[2]).fold(f32::MIN, f32::max);
    Some((left, right, first.fill))
}

// `.lc-copy__said { margin-left: var(--lc-space-1); font-size: var(--lc-text-description) }` (shell.css:23117-23120),
// inside `.lc-agentline__copy`'s `gap: var(--lc-space-1)` and `color: var(--lc-text-muted)` (:23083-23091): "Copied"
// and "Not copied" (CopyButton.tsx:50-51) at 13 in the interface's face, 2 + 2 after the 12 icon, in the button's own
// muted colour, the refusal included.
#[test]
fn copied_and_not_copied_are_thirteen_point_interface_words_four_after_the_icon_in_the_buttons_own_colour() {
    let size = length(&css(".lc-copy__said", "font-size"));
    let after = length(&css(".lc-agentline__copy", "gap")) + length(&css(".lc-copy__said", "margin-left"));
    let ink = colour(&css(".lc-agentline__copy", "color"));
    for (ok, said) in [(true, "Copied"), (false, "Not copied")] {
        assert!(COPY_TSX.contains(&format!("<span className=\"lc-copy__said\">{said}</span>")), "CopyButton.tsx says {said}");
        let rt = drawn(Some(ok));
        let button = info(&rt, "copy");
        let words = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(said)).unwrap_or_else(|| panic!("{said} is shown"));
        let icon = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && (e.rect[2] - 12.0).abs() < 0.01 && (e.rect[3] - 12.0).abs() < 0.01)
            .find(|e| e.rect[0] >= button.rect[0] && e.rect[0] < words.rect[0])
            .expect("the 12 icon before the words");
        // case: shell.css:23087 — success and refusal both keep the 3px vertical inset.
        let pad_y = length(css(".lc-agentline__copy", "padding").split_whitespace().next().unwrap());
        assert!((button.rect[3] - words.rect[3] - 2.0 * pad_y).abs() < 0.01, "the copy receipt's vertical padding");
        assert!((words.rect[0] - (icon.rect[0] + icon.rect[2]) - after).abs() < 0.01, "{said} {after} after the icon: {:?} {:?}", icon.rect, words.rect);
        assert_eq!(words.text_color, Some(ink), "{said} in the button's colour");
        assert_eq!(icon.text_color, Some(ink), "the icon in the button's colour beside {said}");
        glyph_run(&rt, words.rect).expect("the words draw");
        let (ui, mono, half_off) = (laid_width(said, size, false), laid_width(said, size, true), laid_width(said, size - 0.5, false));
        assert!((words.rect[2] - ui).abs() < 0.01, "{said} at {size} in the interface's face: laid out {} against Electron's {ui}", words.rect[2]);
        assert!((ui - mono).abs() > 1.0, "the probe tells the faces apart: {ui} and {mono}");
        assert!((ui - half_off).abs() > 0.5, "the probe tells half a point apart: {ui} and {half_off}");
    }
}

// CopyButton.tsx:45 `title={refused ?? (state === 'copied' ? 'Copied' : 'Copy')}`, with the clipboard's refusal from
// :37: the hover says "Copy", "Copied", or why nothing was copied.
#[test]
fn the_hover_words_say_copy_copied_or_why_nothing_was_copied() {
    let title = COPY_TSX.lines().find(|l| l.contains("title={refused ??")).expect("the title line");
    // `'copied' ? 'Copied' : 'Copy'`: the second and third quoted words.
    let copied = title.split('\'').nth(3).unwrap();
    let copy = title.split('\'').nth(5).unwrap();
    let refused = tsx_quoted("copyText(got)) ? 'copied' : { refused:");
    assert_eq!(info(&drawn(None), "copy").help.as_deref(), Some(copy));
    assert_eq!(info(&drawn(Some(true)), "copy").help.as_deref(), Some(copied));
    assert_eq!(info(&drawn(Some(false)), "copy").help.as_deref(), Some(refused.as_str()));
}

// CopyButton.tsx:46 `onClick={() => void copy()}`: a press puts the reply on the clipboard, and once it lands the
// button says "Copied" (:50) and its hover says so.
#[test]
fn a_press_puts_the_reply_on_the_clipboard_and_then_says_copied() {
    let mut rt = drawn(None);
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let r = info(&rt, "copy").rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(board.text().map(|t| t.to_string()).as_deref(), Some(BODY), "the reply is put on the clipboard");
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.copy_feedback.as_ref().is_some_and(|f| f.ok), "the clipboard took it");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Copied")), "and the button says so");
    assert_eq!(info(&rt, "copy").help.as_deref(), Some("Copied"));
}

// CopyButton.tsx:31–37,44–50: an unsuccessful attempted write is a
// refusal even when the old clipboard happens to contain these words.
#[test]
fn job244_a_refused_reply_copy_does_not_claim_a_matching_old_clipboard() {
    let mut rt = drawn(None);
    let board = rune::clipboard::memory();
    board.set_text(BODY);
    board.fail_writes(Some("fixture: write refused"));
    rt.use_clipboard(&board);
    let press = |rt: &mut rune::Runtime<State>| {
        let (x, y) = rt.find("copy").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 { rt.frame(1.0 / 60.0); }
    };
    press(&mut rt);
    assert_eq!(board.text().as_deref().map(String::as_str), Some(BODY));
    assert_eq!(info(&rt, "copy").label.as_deref(), Some("Copy this reply"));
    assert_eq!(info(&rt, "copy").help.as_deref(), Some(CLIPBOARD_REFUSED));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Not copied")));
    board.fail_writes(None);
    press(&mut rt);
    assert_eq!(info(&rt, "copy").label.as_deref(), Some("Copied this reply"));
    assert_eq!(info(&rt, "copy").help.as_deref(), Some("Copied"));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Copied")));
}

#[test]
fn the_copy_verb_changes_but_keeps_the_electron_reply_subject() {
    // case: CopyButton.tsx:44 and Thread.tsx:343,688 — the copied subject remains "this reply".
    for (feedback, label) in [(None, "Copy this reply"), (Some(true), "Copied this reply"), (Some(false), "Copy this reply")] {
        assert_eq!(info(&drawn(feedback), "copy").label.as_deref(), Some(label));
    }
}

#[test]
fn the_copy_receipt_uses_the_hover_ink_then_stops_drawing_frames() {
    // case: shell.css:23083–23109 and :23117–23120 — the glyph and words inherit the hover ink on the same clock.
    let mut rt = drawn(Some(true));
    rt.pointer_move(380.0, 90.0);
    for _ in 0..10 { rt.frame(0.04); }
    let (x, y) = rt.find("copy").unwrap();
    rt.pointer_move(x, y);
    assert!(rt.frame(0.04), "the hover needs a frame");
    let phases = [0, 1, 2].map(|_| {
        let hover = info(&rt, "copy").hover;
        rt.frame(0.04);
        hover
    });
    assert!(phases.into_iter().any(|hover| 0.0 < hover && hover < 1.0), "{phases:?}");
    for _ in 0..10 { rt.frame(0.04); }
    assert!(!rt.animating, "the hover must stop once settled");
    let said = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Copied")).unwrap();
    let (_, _, ink) = glyph_run(&rt, said.rect).expect("the receipt paints");
    let expected = crate::look::tokens(true).color("text-primary").premul(1.0);
    assert!(ink.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3), "hover ink: {ink:?}");
}
