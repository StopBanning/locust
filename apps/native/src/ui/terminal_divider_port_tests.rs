//! TerminalDivider.tsx at 3f8b2e0b2, drawn: the seam either side of a runtime's own terminal, laid out and read back.
//! Electron's case for the words is in terminal_thread_tests.rs; these measure what TerminalDivider.tsx and
//! `.lc-handoff` (shell.css:15389-15470 at 3f8b2e0b2, written beside each value: the repository's copy has moved) decide.
use super::*;
use locust_core::conversation_turns::TerminalSeam;

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3
}

fn drawn(s: &(TerminalSeam, bool), cx: &mut rune::Cx<(TerminalSeam, bool)>) -> El {
    col()
        .w_full()
        .child(el().key("above").w_full().h(10.0).child(
            // Width of one body-text zero, measured with the same active fonts as the mounted seam.
            el().key("body-zero").w(rune::text::advance("0", type_::BODY_INHERITED)),
        ))
        .child(crate::terminal_divider::view_with(&s.0, s.1, &Palette::new(cx.system_dark())).key("seam"))
        .child(el().key("below").w_full().h(10.0))
}

/// The seam between two blocks, in a column `w` wide.
fn seam(seam: TerminalSeam, background: bool, w: f32) -> rune::Runtime<(TerminalSeam, bool)> {
    seam_in(seam, background, w, true)
}

fn seam_in(seam: TerminalSeam, background: bool, w: f32, dark: bool) -> rune::Runtime<(TerminalSeam, bool)> {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text((seam, background), drawn, (w, 400.0), rune::Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn info(rt: &rune::Runtime<(TerminalSeam, bool)>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn said(rt: &rune::Runtime<(TerminalSeam, bool)>, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?}"))
}

/// TerminalDivider.tsx:30-45: a turn brought in from the runtime's own background session has its own seam, a 12 clock
/// and "In the background", and says whose session ran it.
#[test]
fn a_turn_from_the_background_has_its_own_seam() {
    let rt = seam(TerminalSeam::Into("claude".into()), true, 800.0);
    let s = info(&rt, "seam");
    assert_eq!((s.role, s.label.as_deref()), ("separator", Some("In the background")));
    said(&rt, "In the background");
    said(&rt, "Sent from Locust to Claude Code's own background session, which ran it with Claude Code's own permissions.");
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("In Claude Code's terminal")));
    let glyphs: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "icon" || e.path.contains("icon")).collect();
    assert!(glyphs.iter().any(|g| (g.rect[2] - 12.0).abs() < 0.1), "a 12 glyph: {:?}", glyphs.iter().map(|g| g.rect).collect::<Vec<_>>());
}

/// TerminalDivider.tsx:19-27,48-57: the entering seam leads with a generic 12 code glyph (Icon name="code" size={12}),
/// whatever the runtime, never the runtime's own mark; "Back in Locust" has none.
#[test]
fn the_entering_seam_has_a_twelve_code_glyph_and_back_in_locust_none() {
    for runtime in ["claude", "codex", "a-runtime-with-no-mark"] {
        let rt = seam(TerminalSeam::Into(runtime.into()), false, 800.0);
        let title = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("In ") && t.ends_with("'s terminal"))).expect("the title");
        let glyph = rt.elements().into_iter().filter(|e| (e.rect[2] - 12.0).abs() < 0.1 && (e.rect[3] - 12.0).abs() < 0.1).find(|e| e.rect[0] < title.rect[0]);
        assert!(glyph.is_some(), "{runtime}: a 12 glyph before the title");
        assert!(!rt.elements().iter().any(|e| (e.rect[2] - 11.0).abs() < 0.1 && (e.rect[3] - 11.0).abs() < 0.1), "{runtime}: no 11-point mark");
    }
    let rt = seam(TerminalSeam::Back, false, 800.0);
    assert!(!rt.elements().iter().any(|e| (e.rect[2] - 12.0).abs() < 0.1 && (e.rect[3] - 12.0).abs() < 0.1), "no glyph coming back");
}

/// `.lc-handoff__title { color: var(--lc-text-muted) }` and `.lc-handoff__to { color: var(--lc-text-primary) }`
/// (shell.css:15421-15428,15454-15456): muted words (tokens.css:260 `#8b9190`), the name primary (:255 `#f2efe9`);
/// "Back in Locust" muted too.
#[test]
fn the_title_is_muted_with_the_runtimes_name_in_primary() {
    let rt = seam(TerminalSeam::Into("claude".into()), false, 800.0);
    let title = said(&rt, "In Claude Code's terminal");
    assert!(same(title.text_color.unwrap(), color("#8b9190")), "{:?}", title.text_color);
    // The name's own ink is a span: read where it paints.
    let painted: Vec<[f32; 4]> = rt.instances.iter().filter(|i| i.rect[0] >= title.rect[0] && i.rect[0] < title.rect[0] + title.rect[2] && i.rect[1] >= title.rect[1] - 1.0 && i.rect[1] < title.rect[1] + title.rect[3]).map(|i| i.fill).collect();
    let primary = color("#f2efe9");
    assert!(painted.iter().any(|f| f[3] > 0.0 && (f[0] / f[3] - primary.r).abs() < 0.02 && (f[1] / f[3] - primary.g).abs() < 0.02), "the name paints primary");
    let back = seam(TerminalSeam::Back, false, 800.0);
    assert!(same(said(&back, "Back in Locust").text_color.unwrap(), color("#8b9190")));
}

/// The title inherits the body's 13.5 (shell.css:24-30, tokens.css:500) on its 1.55 line; the note is
/// `--lc-text-description`, 13 (shell.css:15466-15470, tokens.css:545). Rust had one 10.5 mono label for both.
#[test]
fn the_title_is_the_bodys_thirteen_and_a_half_and_the_note_thirteen() {
    let rt = seam(TerminalSeam::Into("claude".into()), false, 1400.0);
    let title = said(&rt, "In Claude Code's terminal");
    let note = said(&rt, "Typed there and brought back. Claude Code ran it with its own permissions, not this conversation's mode.");
    let body_size = css_px(css("--lc-text-body", TOKENS));
    let note_size = css_px(css("--lc-text-description", TOKENS));
    let leading: f32 = css("--lc-leading-prose", TOKENS).parse().unwrap();
    assert_eq!(css("font-size", handoff_rule(".lc-handoff__note {")), "var(--lc-text-description)");
    assert!((title.rect[3] - body_size * leading).abs() < 0.6, "title line {}", title.rect[3]);
    assert!((note.rect[3] / (note.rect[3] / (note_size * leading)).round() - note_size * leading).abs() < 0.6, "note lines {}", note.rect[3]);
    assert_eq!(type_::BODY_INHERITED.size, body_size);
    assert_eq!(type_::BODY.size, note_size);
}

/// `.lc-handoff__body { max-width: 46ch; text-align: center }` (shell.css:15411-15419): the body never passes 46 of the
/// body text's "0", and sits in the middle of the seam with its note centred.
#[test]
fn the_body_is_at_most_forty_six_ch_and_centred() {
    let rt = seam(TerminalSeam::Into("claude".into()), false, 1400.0);
    let body = info(&rt, "terminal-seam-body");
    let ch = info(&rt, "body-zero").rect[2];
    let cap: f32 = css("max-width", handoff_rule(".lc-handoff__body {")).strip_suffix("ch").unwrap().parse().unwrap();
    assert!((body.rect[2] - cap * ch).abs() < 0.75, "{} against {cap}ch = {}", body.rect[2], cap * ch);
    let s = info(&rt, "seam");
    let mid = |r: [f32; 4]| r[0] + r[2] / 2.0;
    assert!((mid(body.rect) - mid(s.rect)).abs() < 1.0, "centred in the seam");
    let note = said(&rt, "Typed there and brought back. Claude Code ran it with its own permissions, not this conversation's mode.");
    assert!((mid(note.rect) - mid(body.rect)).abs() < 1.0, "the note is centred in the body");
}

/// `.lc-handoff { gap: var(--lc-space-5); margin: var(--lc-space-3) 0 }` and `.lc-handoff__body { gap:
/// var(--lc-space-2) }` (shell.css:15389-15400,15411-15418; tokens.css:574-577): 6 above and below the seam, 12 from
/// each rule to the body, 4 from the title to the note.
#[test]
fn the_seam_has_six_around_it_twelve_to_each_rule_and_four_under_the_title() {
    let rt = seam(TerminalSeam::Into("claude".into()), false, 1400.0);
    let (above, s, below) = (info(&rt, "above").rect, info(&rt, "seam").rect, info(&rt, "below").rect);
    assert!((s[1] - (above[1] + above[3]) - 6.0).abs() < 0.5, "6 above");
    assert!((below[1] - (s[1] + s[3]) - 6.0).abs() < 0.5, "6 below");
    let body = info(&rt, "terminal-seam-body").rect;
    let rules: Vec<[f32; 4]> = rt.elements().into_iter().filter(|e| (e.rect[3] - 1.0).abs() < 0.01 && e.rect[2] > 20.0).map(|e| e.rect).collect();
    assert_eq!(rules.len(), 2, "{rules:?}");
    assert!((body[0] - (rules[0][0] + rules[0][2]) - 12.0).abs() < 0.5, "12 from the first rule");
    assert!((rules[1][0] - (body[0] + body[2]) - 12.0).abs() < 0.5, "12 to the second rule");
    let title = said(&rt, "In Claude Code's terminal").rect;
    let note = said(&rt, "Typed there and brought back. Claude Code ran it with its own permissions, not this conversation's mode.").rect;
    assert!((note[1] - (title[1] + title[3]) - 4.0).abs() < 0.5, "4 from title to note: {title:?} {note:?}");
}

/// App.tsx:2220 `backgroundTurnIds`: a turn is from the background when a background run says it brought it in.
#[test]
fn a_turn_is_from_the_background_when_a_run_brought_it_in() {
    let mut s = State::default();
    assert!(!crate::terminal_divider::brought_in_from_background(&s, "mission_back"));
    use locust_core::claude_background::{BackgroundRun, BackgroundState};
    let mut run = BackgroundRun {
        account: None, id: "bg_1".into(), session_id: None, folder: "/tmp".into(), prompt: "p".into(), started_at: "1".into(),
        conversation: None, teammate_id: None, model: None, state: BackgroundState::Done, waiting_for: None, name: None,
        brought_in: None, not_brought_in: None,
    };
    run.brought_in = Some("mission_back".into());
    s.background_runs.runs.push(run);
    assert!(crate::terminal_divider::brought_in_from_background(&s, "mission_back"));
    assert!(!crate::terminal_divider::brought_in_from_background(&s, "mission_other"));
}

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn css<'a>(name: &str, source: &'a str) -> &'a str {
    source.lines().find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(':'))
        .unwrap_or_else(|| panic!("missing CSS property {name}")).trim().trim_end_matches(';')
}

fn css_px(s: &str) -> f32 { s.strip_suffix("px").unwrap().parse().unwrap() }

fn handoff_rule(selector: &str) -> &'static str {
    SHELL.split_once(selector).unwrap().1.split_once('}').unwrap().0
}

fn last_line_ink<S: 'static>(rt: &rune::Runtime<S>, rect: [f32; 4]) -> Option<f32> {
    let [x, y, w, h] = rect;
    let line_h = type_::BODY.size * type_::LEADING;
    let mut glyphs = rt.instances.iter().filter(|i| {
        let [left, top, wide, high] = i.rect;
        let mid = top + high / 2.0;
        i.uv[0] != i.uv[2] && i.fill[3] > 0.0
            && left >= x - 2.0 && left + wide <= x + w + 2.0
            && mid >= y + h - line_h && mid < y + h
    }).peekable();
    glyphs.peek()?;
    let (lo, hi) = glyphs.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), i| {
        (lo.min(i.rect[0]), hi.max(i.rect[0] + i.rect[2]))
    });
    Some(hi - lo)
}

// case: shell.css:15466-15470, TerminalDivider.tsx:59 — the mounted note uses pretty wrapping, not a last-word orphan.
#[test]
fn job154_terminal_divider_pretty_wraps_its_real_permissions_note() {
    assert!(handoff_rule(".lc-handoff__note {").contains("text-wrap: pretty;"));
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let style = type_::BODY;
    let seam_state = TerminalSeam::Into("claude".into());
    let (_, note) = crate::terminal_divider::words(&seam_state);
    let note = note.unwrap();
    let fonts = || rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut reference = fonts();
    let mut rt = rune::Runtime::with_text((seam_state, false), drawn, (440.0, 400.0), rune::Env::new(true, 1.0), fonts());
    // Select widths from the app's own font metrics, not the platform's font fallback or a fixture's pixels.
    for width in (120..440).step_by(3) {
        rt.set_viewport((width as f32, 400.0), 1.0);
        rt.frame(0.0);
        let note_box = said(&rt, &note).rect;
        let w = note_box[2];
        let options = rune::text::RichLayoutOptions::new();
        let greedy = reference.layout_rich_with(&note, &[], style, 1.0, Some(w), options);
        let pretty = reference.layout_rich_with(&note, &[], style, 1.0, Some(w), options.pretty_lines());
        let g = greedy.lines().last().map(|l| l.metrics().advance - l.metrics().hanging_advance).unwrap_or_default();
        let p = pretty.lines().last().map(|l| l.metrics().advance - l.metrics().hanging_advance).unwrap_or_default();
        if p > g + 13.0 {
            let drawn = last_line_ink(&rt, note_box).expect("the mounted production note painted its last line");
            assert!((drawn - p).abs() < (drawn - g).abs(), "mounted last line {drawn} at {w}px is greedy {g}, not pretty {p}");
            return;
        }
    }
    panic!("a width where the real note's orphan can move");
}

// case: TerminalDivider.tsx:19-27,34-44,48-61 — a conversation separator is not a resize handle.
#[test]
fn job154_terminal_divider_does_not_react_to_hover_or_drag() {
    let mut rt = seam(TerminalSeam::Into("claude".into()), false, 800.0);
    let before = info(&rt, "seam");
    let body = info(&rt, "terminal-seam-body").rect;
    let ink = rt.painted_fill("seam");
    assert_eq!(before.role, "separator");
    assert!(!before.focusable);
    let x = body[0] + body[2] / 2.0;
    let y = body[1] + body[3] / 2.0;
    rt.pointer_move(x, y);
    rt.frame(0.25);
    assert_eq!(rt.painted_fill("seam"), ink);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 70.0, y + 5.0);
    rt.frame(0.016);
    assert_eq!(info(&rt, "terminal-seam-body").rect, body);
    assert_eq!(rt.painted_fill("seam"), ink);
    rt.pointer_up(x + 70.0, y + 5.0);
    rt.frame(0.016);
    let after = info(&rt, "seam");
    assert_eq!((after.rect, after.fill, after.label), (before.rect, before.fill, before.label));
}

#[test]
#[ignore = "Job 154 optional capture: set LOCUST_JOB154_DIVIDER_PNG, LOCUST_JOB154_THEME and LOCUST_JOB154_DIVIDER_LOOK"]
fn render_job154_terminal_divider() {
    let Ok(path) = std::env::var("LOCUST_JOB154_DIVIDER_PNG") else { return };
    let theme = std::env::var("LOCUST_JOB154_THEME").unwrap_or_else(|_| "dark".into());
    let look = std::env::var("LOCUST_JOB154_DIVIDER_LOOK").unwrap_or_else(|_| "enter".into());
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Terminal divider", (846.0, 86.0), || Look::Enter, |look, cx| {
            let p = Palette::new(cx.system_dark());
            let l = crate::look::controls::Look::new(p.dark);
            let seam = match look {
                Look::Back => TerminalSeam::Back,
                Look::Enter | Look::Background => TerminalSeam::Into("claude".into()),
            };
            col().w_full().h_full().padding(10.0).fill(l.c("bg-app")).justify_center().child(
                crate::terminal_divider::view_with(&seam, matches!(look, Look::Background), &p),
            )
        })
    };
    #[derive(Clone, Copy)]
    enum Look { Back, Enter, Background }
    let look = match look.as_str() {
        "enter" | "into" => Look::Enter,
        "background" => Look::Background,
        "back" => Look::Back,
        _ => panic!("unknown TerminalDivider fixture"),
    };
    let app = rune::App::new(spec).init(move || look).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let mut args = vec!["--snap", &path, "--at", "0.2", "--scale", "1", "--theme", &theme];
    let script = std::env::var("LOCUST_JOB154_DIVIDER_SCRIPT").ok();
    if let Some(script) = &script { args.extend(["--script", script]); }
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
}
