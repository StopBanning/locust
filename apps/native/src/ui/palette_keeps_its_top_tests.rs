//! Big Brother M4: typing in the command palette shrinks its list, and the palette kept dropping, centred on its own
//! height. Electron holds its top 120 from the window's top (`.lc-scrim--top`, shell.css:13277-13283) whatever the
//! list holds; the height follows the list over ~120 ms (Big Brother's time: Electron sets no transition on it).
use super::*;
use rune::{ElementInfo, Env, Runtime};

/// Big Brother M4's "~120 ms", held here as a number so a different time in the code is caught.
const ABOUT_120_MS: f64 = 0.12;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} on screen"))
}

/// The palette alone on its scrim, as main.rs's `view` draws it, its box focused.
fn palette_on_its_scrim(query: &str) -> Runtime<State> {
    let mut s = State {
        palette_actions: default_palette_actions_on(&[], true, true, "darwin"),
        palette_open: true,
        ..State::default()
    };
    s.palette_query.focused = true;
    s.palette_query.replace_text(query);
    let mut rt = Runtime::new(
        s,
        |s, _| {
            el().w_full().h_full().child(
                palette_scrim(&Palette::new(true)).child(command_palette_on(
                    s,
                    &Palette::new(true),
                    "darwin",
                )),
            )
        },
        (1215.0, 800.0),
        Env::new(true, 1.0),
    );
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn type_words(rt: &mut Runtime<State>, words: &str) {
    for letter in words.chars() {
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(letter.to_string()),
            mods: Default::default(),
        });
    }
}

/// The `[x, y, w, h]` of the element keyed `key` in a `--tree` dump.
fn tree_rect(tree: &serde_json::Value, key: &str) -> Option<[f64; 4]> {
    if tree["key"] == key
        && let Some([x, y, w, h]) = tree["rect"].as_array().map(|r| r.as_slice())
    {
        return Some([x, y, w, h].map(|v| v.as_f64().unwrap_or(0.0)));
    }
    tree["children"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(tree["elements"].as_array().into_iter().flatten())
        .find_map(|e| tree_rect(e, key))
}

/// The `org-palette` scene drawn by the window's own view (`crate::picture_render`) at 1 s, after `script`'s events.
fn org_palette_tree(name: &str, script: Option<serde_json::Value>) -> serde_json::Value {
    let base =
        std::env::temp_dir().join(format!("locust-palette-top-{}-{name}", std::process::id()));
    let (out, tree, events) = (
        base.with_extension("png"),
        base.with_extension("json"),
        base.with_extension("script.json"),
    );
    let mut args: Vec<String> = [
        "--scene",
        "org-palette",
        "--snap",
        &out.to_string_lossy(),
        "--tree",
        &tree.to_string_lossy(),
        "--at",
        "1",
        "--scale",
        "1",
    ]
    .map(str::to_owned)
    .into();
    if let Some(script) = script {
        std::fs::write(&events, script.to_string()).unwrap();
        args.extend(["--script".to_owned(), events.to_string_lossy().into_owned()]);
    }
    crate::picture_render(crate::SCENES, args);
    let dump: serde_json::Value = serde_json::from_slice(
        &std::fs::read(&tree).unwrap_or_else(|e| panic!("{name}: no tree written: {e}")),
    )
    .unwrap();
    let _ = (
        std::fs::remove_file(&out),
        std::fs::remove_file(&tree),
        std::fs::remove_file(&events),
    );
    dump
}

// case: the window's own palette keeps its top edge 120 from the window's top with the full list and after "set"
#[test]
fn the_windows_palette_keeps_its_top_when_typing_set_shrinks_its_list() {
    let full = org_palette_tree("full", None);
    let typed = org_palette_tree(
        "set",
        Some(serde_json::json!([
            {"t": 0.2, "type": "click", "key": "palette-query"},
            {"t": 0.4, "type": "key", "name": "s"},
            {"t": 0.45, "type": "key", "name": "e"},
            {"t": 0.5, "type": "key", "name": "t"},
        ])),
    );
    let before = tree_rect(&full, "command-palette").expect("the palette in the full scene");
    let after = tree_rect(&typed, "command-palette").expect("the palette after typing");
    assert!(
        tree_rect(&typed, "palette-settings").is_some(),
        "\"set\" finds Settings"
    );
    assert!(
        tree_rect(&typed, "palette-go-missions").is_none(),
        "\"set\" leaves Conversations out"
    );
    assert!(
        after[3] + 40.0 < before[3],
        "the list shrank: {before:?} → {after:?}"
    );
    // `.lc-scrim--top` (shell.css:13277-13283): `padding-top: calc(120px - var(--lc-titlebar-height))` inside a scrim
    // that starts under the title bar puts the box 120 from the window's top, whatever it holds.
    assert_eq!(before[1], 120.0, "the full palette's top: {before:?}");
    assert_eq!(
        after[1], before[1],
        "the top stays put as the list shrinks: {before:?} → {after:?}"
    );
    // Across, `place-items: center` (shell.css:10677).
    assert_eq!(
        before[0] + before[2] / 2.0,
        1215.0 / 2.0,
        "centred across: {before:?}"
    );
    assert_eq!(
        (after[0], after[2]),
        (before[0], before[2]),
        "only the height changed"
    );
}

// case: the palette is as high as its head, its list (to 380) and its two edges, and fewer matches make it shorter
#[test]
fn the_palettes_height_follows_its_result_count() {
    // `.lc-palette__list { max-height: 380px; overflow-y: auto }` (shell.css:13333-13337): the full list scrolls.
    let full = palette_on_its_scrim("");
    let (palette, head) = (info(&full, "command-palette"), info(&full, "palette-head"));
    assert!(
        info(&full, "palette-list").rect[3] > 380.0,
        "the full list is longer than the cap"
    );
    assert!(
        near(palette.rect[3], head.rect[3] + 380.0 + 2.0),
        "the full palette stops at the cap: {:?}",
        palette.rect
    );
    let mut heights = vec![];
    for query in ["go", "set", "nothing like this"] {
        let rt = palette_on_its_scrim(query);
        let shown = palette_matches(&rt.state.palette_actions, query);
        let rows: Vec<ElementInfo> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.role == "button"
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("palette-") && k != "palette-close")
            })
            .collect();
        assert_eq!(rows.len(), shown.len(), "{query:?}: one row a match");
        let (palette, head, list) = (
            info(&rt, "command-palette"),
            info(&rt, "palette-head"),
            info(&rt, "palette-list"),
        );
        assert!(
            near(palette.rect[3], head.rect[3] + list.rect[3] + 2.0),
            "{query:?}: head + list + the 1px edges: {:?}",
            palette.rect
        );
        assert!(
            near(palette.rect[1], 120.0),
            "{query:?}: the top: {:?}",
            palette.rect
        );
        heights.push((query, shown.len(), palette.rect[3]));
    }
    for pair in heights.windows(2) {
        let ((a, count_a, high_a), (b, count_b, high_b)) = (pair[0], pair[1]);
        assert!(
            count_a > count_b && high_a > high_b,
            "fewer matches, a shorter palette: {a:?} {count_a} {high_a} → {b:?} {count_b} {high_b}"
        );
    }
    // An empty list says so (`.lc-inspector__empty`), so the palette never folds to its head alone.
    assert!(
        heights.last().unwrap().2
            > info(&palette_on_its_scrim("nothing like this"), "palette-head").rect[3] + 20.0
    );
}

// case: typing "set" moves the height alone, settles it by ~120 ms, and asks for no frame once it has
#[test]
fn the_height_settles_at_about_120_ms_and_no_frame_is_asked_for_after() {
    let want = info(&palette_on_its_scrim("set"), "command-palette").rect;
    let mut rt = palette_on_its_scrim("");
    let from = info(&rt, "command-palette").rect;
    assert!(
        !rt.frame(1.0 / 60.0) && rt.wake_deadline().is_none(),
        "the open palette at rest draws nothing"
    );
    type_words(&mut rt, "set");
    rt.frame(0.0);
    assert_eq!(rt.state.palette_query.text, "set", "the words land at once");
    assert!(
        rt.find("palette-go-missions").is_none(),
        "the rows land at once"
    );
    let chosen = crate::look::controls::Look::new(true).c("hover-surface-strong");
    assert_eq!(
        info(&rt, "palette-settings").fill,
        chosen,
        "the newly chosen row is lit at once, as typing always lit it"
    );
    let step = 1.0 / 120.0;
    let (mut t, mut between, mut settled_at) = (0.0f64, false, None);
    while t < 1.0 {
        let animating = rt.frame(step);
        t += step;
        let now = info(&rt, "command-palette").rect;
        assert_eq!(
            (now[0], now[1], now[2]),
            (from[0], from[1], from[2]),
            "only the height moves, at {t:.3} s: {now:?}"
        );
        assert!(
            now[3] <= from[3] + 0.01 && now[3] >= want[3] - 0.01,
            "between the two heights at {t:.3} s: {now:?}"
        );
        between |= now[3] < from[3] - 1.0 && now[3] > want[3] + 1.0;
        if settled_at.is_none() && near(now[3], want[3]) {
            settled_at = Some(t);
        }
        if !animating {
            break;
        }
    }
    let settled_at = settled_at.expect("the height reached the shorter list's");
    assert!(
        between,
        "the height moved through the frames between, not in one jump"
    );
    assert!(
        settled_at > ABOUT_120_MS * 0.6 && settled_at <= ABOUT_120_MS + 2.0 * step,
        "settled at {settled_at:.3} s, about {ABOUT_120_MS} s"
    );
    assert!(
        t <= ABOUT_120_MS + 4.0 * step,
        "the window stopped drawing at {t:.3} s, by the end of the motion"
    );
    for _ in 0..30 {
        assert!(!rt.frame(1.0 / 60.0), "a frame after the height settled");
    }
    assert!(
        rt.wake_deadline().is_none(),
        "no wake asked for after the height settled"
    );
    assert!(near(info(&rt, "command-palette").rect[3], want[3]));
}

// case: deleting the words grows the box back on the same motion, the top still in place
#[test]
fn deleting_the_words_grows_the_palette_back_on_the_same_motion() {
    let mut rt = palette_on_its_scrim("set");
    let short = info(&rt, "command-palette").rect;
    let want = info(&palette_on_its_scrim(""), "command-palette").rect;
    for _ in 0..3 {
        rt.key(rune::Key::Backspace.into());
    }
    rt.frame(0.0);
    assert_eq!(rt.state.palette_query.text, "");
    rt.frame(ABOUT_120_MS / 2.0);
    let mid = info(&rt, "command-palette").rect;
    assert!(
        mid[3] > short[3] + 1.0 && mid[3] < want[3] - 1.0,
        "half way, the box is growing: {short:?} {mid:?} {want:?}"
    );
    assert_eq!(mid[1], short[1], "the top stays put while it grows");
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(near(info(&rt, "command-palette").rect[3], want[3]));
}
