//! ActivityCard.tsx's shell row (`.lc-filerow.is-shell`, ActivityCard.tsx:749-767): the command on ONE line, cut with an
//! ellipsis (`.lc-filerow__path`, shell.css:2223-2232: `white-space: nowrap; text-overflow: ellipsis`), the verdict
//! badge at its own height, centred on the row (`.lc-filerow { align-items: center }`, shell.css:2117-2126).
//! Colin, 10 Dec: a long Codex command wrapped to three lines and its "exit 0" badge stretched into a tall green block.
use super::*;

const LONG: &str = "/bin/zsh ./scripts/check-native.sh apps/native/core/src/bot_spec.rs apps/native/src/ui/home_cover_tests.rs apps/native/src/ui/shell_row_one_line_tests.rs apps/desktop/src/renderer/src/components/ActivityCard.tsx --report-summary";

fn draw(command: &str) -> rune::Runtime<(State, ledger::Item)> {
    let item = ledger::Item::Tool {
        name: "Bash".into(),
        summary: String::new(),
        detail: Box::new(ledger::ToolDetail {
            id: "c1".into(), arguments: command.into(), output: "Output".into(),
            exit_code: Some(0), duration_ms: Some(3000), finished: true, ..Default::default()
        }),
        status: ledger::Status::Done,
    };
    let mut rt = rune::Runtime::new((State::default(), item), |(s, item), _| activity_item(item, &Palette::new(true), s, "conv"), (900.0, 400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn drawn(command: &str) -> Vec<rune::ElementInfo> {
    draw(command).elements()
}

// case: ActivityCard.tsx:775-800 and shell.css:2223-2232, a long command keeps to one line and its badge keeps its own height
#[test]
fn a_long_command_keeps_to_one_line_and_its_badge_to_its_own_height() {
    let short = drawn("ls");
    let long = drawn(LONG);
    let badge = |els: &[rune::ElementInfo]| els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/badge"))).expect("a verdict badge").rect[3];
    let line = |els: &[rune::ElementInfo], starts: &str| els.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(starts))).expect("the command's words").rect[3];
    assert!((badge(&long) - badge(&short)).abs() < 0.5, "the badge is as tall for a long command as a short one: {} vs {}", badge(&long), badge(&short));
    assert!((line(&long, "/bin/zsh") - line(&short, "ls")).abs() < 0.5, "the long command is one line high, as `ls` is");
}

fn keyed<'a>(els: &'a [rune::ElementInfo], suffix: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with(suffix))).unwrap()
}

// case: ActivityCard.tsx:769-776 and shell.css:2223-2232, the one-line title elides in the middle per the Dec 10 decision
#[test]
fn a_long_command_paints_glyphs_from_both_ends() {
    let middle = "x".repeat(300);
    let painted = |head: &str, tail: &str| draw(&format!("A{head}A{middle}Z{tail}Z")).stats.glyphs;
    let head = "BBBBBBBBBBBBBBBB";
    let tail = "YYYYYYYYYYYYYYYY";
    let blank = "                ";
    let both = painted(head, tail);
    // Blank each end in turn, keeping the same number of mono cells.
    assert!(both > painted(blank, tail), "the head is visible");
    assert!(both > painted(head, blank), "the tail is visible");
}

// case: ActivityCard.tsx:788–818 and shell.css:2233–2242,2380–2387, only the time pushes to the right.
#[test]
fn a_short_and_long_command_leave_the_same_space_for_the_right_column() {
    let short = drawn("ls");
    let long = drawn(LONG);
    for key in ["/details", "/badge"] {
        let l = crate::look::controls::Look::new(true);
        for els in [&short, &long] {
            let command = keyed(els, "/command").rect;
            assert!((keyed(els, key).rect[0] - command[0] - command[2] - l.t.px("space-5")).abs() < 0.5,
                "{key} keeps exactly one row gap after its command");
        }
        assert!(keyed(&short, key).rect[0] < keyed(&long, key).rect[0], "{key} follows the length of the command");
    }
    for find in [
        (|e: &&rune::ElementInfo| e.text.as_deref() == Some("3s")) as fn(&&rune::ElementInfo) -> bool,
        |e| e.key.as_deref().is_some_and(|key| key.starts_with("arrow/")),
    ] {
        let short = short.iter().find(find).unwrap();
        let long = long.iter().find(find).unwrap();
        assert!((short.rect[0] - long.rect[0]).abs() < 0.5);
    }
}

// case: missionView.ts:2876-2889 and :3444, a wrapper and its encoded apostrophes come off the command shown
#[test]
fn a_shell_row_uses_shell_words_to_show_the_original_quoting() {
    let els = drawn(r#"/bin/zsh -lc 'python3 - <<'"'"'PY'"'"'
print(42)
PY'"#);
    assert_eq!(keyed(&els, "/command").text.as_deref(), Some("python3 - <<'PY'"));
}

// case: ActivityCard.tsx:753-800 and shell.css:2117-2126, the command is centred next to a taller child
#[test]
fn the_command_centres_next_to_a_taller_badge() {
    let mut rt = rune::Runtime::new(State::default(), |_, _| {
        shell_heading(
            "probe".into(), "ls · exit 0".into(), "exit 0", ShellBadge::Ok,
            vec![el().key("tall-badge").w(16.0).h(44.0)], None, None, None, None, false, true, false, &Palette::new(true),
        )
    }, (350.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    let title = keyed(&els, "/command").rect;
    let badge = keyed(&els, "tall-badge").rect;
    assert!(title[3] < badge[3], "the title keeps its text height");
    let centre = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
    assert!((centre(title) - centre(badge)).abs() < 0.5, "{title:?} vs {badge:?}");
}
