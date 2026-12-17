//! the-runtimes-wear-their-marks.test.tsx, "the marks": Electron reads `RUNTIME_MARKS` and `RuntimeMark`. The Rust app draws
//! the same marks, generated from Electron's own file by `scripts/marks.py` (`icons.rs`), so the same cases read the
//! generated drawings. Cases about where a mark is placed are in the window tests.

use super::icons::{self, RUNTIMES};

/// `EVERY_RUNTIME` in the Electron test (the-runtimes-wear-their-marks.test.tsx:28; "apple" since 0.878).
const EVERY_RUNTIME: [&str; 11] = ["codex", "claude", "cursor", "gemini", "opencode", "copilot", "antigravity", "muse", "kilo", "acp", "apple"];

fn body(runtime: &str) -> &'static str {
    icons::mark(runtime).unwrap_or_else(|| panic!("no mark for {runtime}")).body
}

// "cover every runtime a teammate can run on".
#[test]
fn the_marks_cover_every_runtime_a_teammate_can_run_on() {
    for runtime in EVERY_RUNTIME {
        let mark = icons::mark(runtime).unwrap_or_else(|| panic!("no mark for {runtime}"));
        assert!(mark.body.contains("<path"), "{runtime} has a drawing");
    }
    let mut listed: Vec<&str> = RUNTIMES.to_vec();
    listed.sort_unstable();
    let mut every = EVERY_RUNTIME.to_vec();
    every.sort_unstable();
    assert_eq!(listed, every);
}

// "are bundled: nothing in the module is a place to fetch one from".
#[test]
fn the_marks_are_bundled_nothing_in_them_is_a_place_to_fetch_one_from() {
    for runtime in EVERY_RUNTIME {
        let drawn = body(runtime);
        assert!(!drawn.contains("http://") && !drawn.contains("https://"), "{runtime} names an address");
        for bad in ["fetch(", "new Image", "<img", "<image", "xlink:href", "data:image"] {
            assert!(!drawn.contains(bad), "{runtime} draws with {bad}");
        }
    }
}

// "draw Codex as OpenAI's blossom, as Colin asked (0.385), in the words' colour".
#[test]
fn codex_is_openais_blossom_in_the_words_colour() {
    let codex = body("codex");
    assert_eq!(codex.matches("<path").count(), 1, "one path");
    assert!(codex.contains(r#"d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108"#));
    assert!(!codex.contains("Gradient"), "no gradient");
    assert!(codex.contains(r#"fill="currentColor""#));
}

// "draw Gemini in Google's own gradient, its stops tokens" -- the Rust drawing carries the stops' values, which are the
// tokens' (`--lc-mark-gemini-violet`, `-blue`, `-cyan` in tokens.css, read by `scripts/marks.py`), in a 28 box.
#[test]
fn gemini_is_drawn_in_googles_gradient_with_the_token_stops_in_a_28_box() {
    let gemini = body("gemini");
    assert!(gemini.contains("<radialGradient"));
    for stop in ["#9168c0", "#5684d1", "#1ba1e3"] {
        assert!(gemini.contains(&format!(r#"stop-color="{stop}""#)), "{stop}");
    }
    assert_eq!(icons::mark("gemini").unwrap().view, 28.0);
}

// "draw Antigravity's own arch": Electron's viewBox '14 14.2 83.6 83.6' is a 83.6 box moved by (-14, -14.2).
#[test]
fn antigravity_is_its_own_arch_in_its_own_box() {
    let arch = icons::mark("antigravity").unwrap();
    assert_eq!(arch.view, 83.6);
    assert!(arch.body.contains(r#"translate(-14 -14.2)"#));
    assert!(arch.body.contains("M89.754 92.75"));
}

// "draw nothing for what no teammate runs on".
#[test]
fn nothing_is_drawn_for_what_no_teammate_runs_on() {
    assert!(icons::mark("omniroute").is_none());
    assert!(icons::mark("").is_none());
}

// "the picker's runtime groups carry their marks" (and the rows that name a runtime): each is drawn by `controls::agent_mark`,
// which gives a mark for every runtime that has one and nothing for one that does not.
#[test]
fn a_mark_is_drawn_for_every_runtime_that_has_one_and_nothing_for_one_that_does_not() {
    let l = crate::look::controls::Look::new(true);
    for runtime in EVERY_RUNTIME {
        assert!(crate::look::controls::agent_mark(&l, runtime, 12.0, l.c("text-muted")).is_some(), "{runtime}");
    }
    assert!(crate::look::controls::agent_mark(&l, "omniroute", 12.0, l.c("text-muted")).is_none());
}


// "are decorative beside a name, and named where they stand in for one" and "grey Gemini with its words".

thread_local! {
    static VIEW: std::cell::Cell<Option<fn(&crate::State) -> rune::El>> = const { std::cell::Cell::new(None) };
}

fn a11y_of(el_fn: fn(&crate::State) -> rune::El) -> serde_json::Value {
    VIEW.with(|v| v.set(Some(el_fn)));
    let mut rt = rune::Runtime::new(crate::State::default(), |s, _| VIEW.with(|v| v.get()).unwrap()(s), (60.0, 60.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.accessibility_json()
}

#[test]
fn a_mark_is_decorative_beside_a_name_and_named_where_it_stands_in_for_one() {
    let plain = a11y_of(|_| rune::el().child(crate::look::controls::runtime_mark(&crate::look::controls::Look::new(true), "claude", 14.0, rune::Color::WHITE, None, false).unwrap()));
    assert!(!plain.to_string().contains("\"image\""), "{plain}");
    let named = a11y_of(|_| {
        rune::el().child(crate::look::controls::runtime_mark(&crate::look::controls::Look::new(true), "copilot", 14.0, rune::Color::WHITE, Some("Copilot CLI"), false).unwrap())
    });
    let text = named.to_string();
    assert!(text.contains("\"role\":\"image\",\"name\":\"Copilot CLI\""), "{text}");
}

#[test]
fn gemini_greys_with_its_words_no_gradient_when_muted() {
    let muted = crate::look::controls::mark_drawn("gemini", true).unwrap();
    assert!(!muted.body.contains("radialGradient"));
    assert!(muted.body.contains("fill=\"currentColor\""));
    assert!(crate::look::controls::mark_drawn("gemini", false).unwrap().body.contains("radialGradient"), "not muted: the gradient");
    assert_eq!(crate::look::controls::mark_drawn("codex", true).map(|i| i.name), Some("mark-codex"), "the others keep their drawing");
    assert!(crate::look::controls::mark_drawn("omniroute", true).is_none());
}

// case: runtimeMarks.ts:85–86; the-runtimes-wear-their-marks.test.tsx:103–116 — use the maker's Apple mark.
#[test]
fn apple_draws_the_makers_exact_path_in_both_states() {
    let electron = include_str!("../../../desktop/src/renderer/src/runtimeMarks.ts");
    let line = electron.lines().find(|line| line.trim_start().starts_with("apple: { paths:")).expect("Electron's Apple maker mark");
    let path = line.split_once("paths: ['").unwrap().1.split_once("']").unwrap().0;
    for muted in [false, true] {
        let drawn = super::controls::mark_drawn("apple", muted).expect("Apple Intelligence's mark");
        assert_eq!(drawn.name, "mark-apple");
        assert_eq!(drawn.view, 24.0);
        let drawn_path = drawn.body.split_once(r#"d=""#).unwrap().1.split_once('"').unwrap().0;
        assert_eq!(drawn_path, path, "the runtime draw path must use Apple's glyph");
    }
}

// apps/desktop/src/renderer/src/the-runtimes-wear-their-marks.test.tsx:81.
// RuntimeMark.tsx:38–42,55–65; shell.css:409–427 and tokens.css:394–396.
// case: draw Gemini in Google's own gradient, its stops tokens, each instance its own
#[test]
fn two_gemini_marks_each_keep_their_own_gradient() {
    let two = a11y_of(|_| {
        let look = crate::look::controls::Look::new(true);
        let mark = |name| crate::look::controls::runtime_mark(&look, "gemini", 24.0, rune::Color::WHITE, Some(name), false);
        rune::row().child(mark("First Gemini").unwrap()).child(mark("Second Gemini").unwrap())
    });
    for name in ["First Gemini", "Second Gemini"] {
        assert!(two.to_string().contains(&format!(r#""role":"image","name":"{name}""#)), "{two}");
    }
    // Rune parses each coloured icon as its own SVG document, not as elements in an
    // HTML page (vendor/rune/crates/rune/src/text/color_icon.rs:93–99). Its local ID
    // must resolve to its own gradient; no globally unique HTML ID is necessary.
    let painted = crate::look::controls::mark_drawn("gemini", false).unwrap();
    assert_eq!(painted.view, 28.0);
    let id = painted.body.split_once("<radialGradient id=\"").unwrap().1.split_once('"').unwrap().0;
    assert!(painted.body.contains(&format!(r#"fill="url(#{id})""#)), "Gemini must reference its own gradient");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    for stop in ["violet", "blue", "cyan"] {
        let token = format!("--lc-mark-gemini-{stop}: ");
        let colour = tokens.split_once(&token).unwrap().1.split_once(';').unwrap().0;
        assert!(painted.body.contains(&format!(r#"stop-color="{colour}""#)), "{token}{colour}");
    }
}

// apps/desktop/src/renderer/src/the-runtimes-wear-their-marks.test.tsx:103.
// RuntimeMark.tsx:45–65 and runtimeMarks.ts:77–82; shell.css:409–427.
// case: draw Antigravity's own arch and Meta's mark for Muse Code, not Locust's monograms
#[test]
fn antigravity_and_muse_keep_the_makers_exact_paths() {
    let reference = include_str!("../../../desktop/src/renderer/src/runtimeMarks.ts");
    for (runtime, maker, view) in [("antigravity", r"Antigravity\'s own", 83.6), ("muse", "Meta", 24.0)] {
        let (_, from_entry) = reference.split_once(&format!("  {runtime}: {{")).unwrap();
        let (entry, _) = from_entry.split_once(if runtime == "antigravity" { "\n  }," } else { "\n" }).unwrap();
        let path = entry.split_once("paths: [\"").unwrap().1.split_once('"').unwrap().0;
        let drawn = crate::look::controls::mark_drawn(runtime, false).unwrap();
        assert!(entry.contains(maker));
        assert_eq!(drawn.view, view, "{runtime}");
        assert!(drawn.body.contains(path), "{runtime} lost its maker's path");
    }
}
