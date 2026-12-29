//! The running-command row (the look list of 29 Nov, item 4: "Running export CARGO_TARGET_DIR=… · 7m 53s" with the face
//! and the orb), as Electron draws a live turn with a command open (Electron main 3f8b2e0b2): LiveStepCard's
//! `.lc-livestep` (ThreadItems.tsx:1375), its words missionView.ts `liveActionLine` (:2234, a shell command is
//! `Running ${clip(first, 40)}`), the action as the headline with no aside saying the command again (ThreadItems.tsx
//! `aside` drops the runtime's words when an action leads), then the clock. Measured on the drawn `thread-command` scene,
//! a Codex command (`toolKind` commandExecution, name `shell`), every size read from shell.css/tokens.css/botSizes.ts.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const BOT_SIZES: &str = include_str!("../../../desktop/src/renderer/src/botSizes.ts");

/// The last rule for exactly `selector`, up to its closing brace.
fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("a closed rule")]
}

fn decl<'a>(rule: &'a str, name: &str) -> &'a str {
    rule.lines().map(str::trim).filter_map(|l| l.strip_prefix(&format!("{name}:"))).last().unwrap_or_else(|| panic!("no {name} in {rule}")).trim().trim_end_matches(';')
}

fn px(v: &str) -> f32 {
    v.trim().trim_end_matches("px").parse().unwrap_or_else(|_| panic!("{v} is not px"))
}

fn token_px(name: &str) -> f32 {
    let at = TOKENS_CSS.find(&format!("--lc-{name}:")).unwrap_or_else(|| panic!("tokens.css has no {name}"));
    let rest = &TOKENS_CSS[at + name.len() + 6..];
    px(&rest[..rest.find(';').expect(";")])
}

/// botSizes.ts `BOT_SIZE.<name>`.
fn bot_size(name: &str) -> f32 {
    let at = BOT_SIZES.find(&format!("  {name}: ")).unwrap_or_else(|| panic!("botSizes.ts has no {name}"));
    let rest = &BOT_SIZES[at + name.len() + 4..];
    rest[..rest.find(',').expect(",")].trim().parse().unwrap()
}

fn drawn() -> Vec<rune::ElementInfo> {
    drawn_with(crate::scenes::thread_command_scene)
}

fn drawn_with(scene: impl FnOnce(&mut State)) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    scene(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed<'a>(els: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

/// missionView.ts liveActionLine's `clip`: past `max` characters, the first `max - 1` and an ellipsis.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max { format!("{}\u{2026}", text.chars().take(max - 1).collect::<String>()) } else { text.to_owned() }
}

fn centre_y(e: &rune::ElementInfo) -> f32 {
    e.rect[1] + e.rect[3] / 2.0
}

// case: leads with what the open call is doing, in words (0.569, Claude Code's status line)
#[test]
fn a_running_command_leads_with_running_and_its_first_forty_characters() {
    let els = drawn();
    let words = keyed(&els, "live-step-label");
    let said = format!("Running {}", clip(crate::scenes::THREAD_COMMAND_LINE, 40));
    assert_eq!(said, "Running cargo test --release --manifest-path ap\u{2026}");
    assert_eq!(words.text.as_deref(), Some(said.as_str()), "liveActionLine's words for a command");
    assert_eq!(words.help.as_deref(), Some(said.as_str()), "the label's title is the headline alone: no aside");
    // ThreadItems.tsx: `aside = [action === undefined ? trimmed : undefined, detail]`, so the runtime's own words (the
    // whole command) are not said again beside the clock, and "Using a tool" never leads.
    let whole = els.iter().filter_map(|e| e.text.as_deref()).filter(|t| t.contains("cargo test --release") || t.contains("Using a tool")).collect::<Vec<_>>();
    assert_eq!(whole, [said.as_str()], "the command said once, as the action");
}

#[test]
fn a_running_command_is_named_past_its_set_up() {
    // Electron leads with "Running export CARGO_TARGET_DIR=…"; here the set-up is left out (Big Brother, 29 Dec).
    let els = drawn_with(|s| crate::scenes::running_command_scene(s, "export CARGO_TARGET_DIR=/tmp/locust-target && cargo test --release"));
    let words = keyed(&els, "live-step-label");
    assert_eq!(words.text.as_deref(), Some("Running cargo test --release"));
    assert_eq!(words.help.as_deref(), Some("Running cargo test --release"));
    assert!(!els.iter().filter_map(|e| e.text.as_deref()).any(|t| t.contains("CARGO_TARGET_DIR")), "the set-up is said nowhere else");
}

// case: draws the words, then the clock, then the note
#[test]
fn the_face_the_orb_the_words_and_the_clock_sit_one_row_gap_apart_on_one_centre() {
    let row = rule(".lc-livestep");
    assert_eq!(decl(row, "gap"), "var(--lc-space-4)");
    assert_eq!(super::LIVE_GAP, token_px("space-4"));
    let clock_rule = rule(".lc-livestep__clock::before");
    assert!(clock_rule.contains("content: '· ';"), "{clock_rule}");
    let register = rule(".lc-livestep__register");
    assert_eq!(crate::working_shimmer::LIVE_WORD.size, px(decl(register, "font-size")));
    assert_eq!(crate::working_shimmer::LIVE_WORD.weight, decl(register, "font-weight").parse::<f32>().unwrap());

    let els = drawn();
    let face = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("thread-face-live-"))).expect("the live face");
    let orb = keyed(&els, "live-step-orb");
    let words = keyed(&els, "live-step-label");
    let clock = keyed(&els, "live-step-time");
    let threadlive = bot_size("threadLive");
    assert_eq!([face.rect[2], face.rect[3]], [threadlive, threadlive], "BOT_SIZE.threadLive");
    let gap = token_px("space-4");
    assert!((orb.rect[0] - (face.rect[0] + face.rect[2]) - gap).abs() < 0.6, "the orb one gap after the face");
    assert!(words.rect[0] > orb.rect[0] + orb.rect[2], "the words after the orb");
    // The clock sits right after the words (0.631), "· " its own, in `.lc-rail__meta`'s mono caption.
    assert!((keyed(&els, "live-step-clock").rect[0] - (words.rect[0] + words.rect[2]) - gap).abs() < 0.6, "the clock one gap after the words");
    let shown = clock.text.as_deref().unwrap_or_default();
    assert_eq!((keyed(&els, "live-step-time-dot").role, keyed(&els, "live-step-time-dot").text.as_deref()), ("presentation", None));
    assert_eq!(shown, "8m 4s", "the turn's clock at the Electron review fixture's sampled age");
    assert_eq!(decl(rule(".lc-rail__meta"), "font-size"), "var(--lc-text-mono-caption)");
    assert_eq!(super::RAIL_META.size, token_px("text-mono-caption"));
    // rune sets a line's height in 1/64 pt steps.
    assert!((clock.rect[3] - super::RAIL_META.size * type_::LEADING).abs() < 0.02, "the caption on the prose leading: {}", clock.rect[3]);
    // `.lc-livestep { align-items: center }`.
    assert_eq!(decl(row, "align-items"), "center");
    for (name, e) in [("orb", orb), ("words", words), ("clock", clock)] {
        assert!((centre_y(e) - centre_y(face)).abs() < 0.6, "the {name} on the face's centre: {} vs {}", centre_y(e), centre_y(face));
    }
}
