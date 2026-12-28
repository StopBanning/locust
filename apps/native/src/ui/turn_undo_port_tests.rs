//! TurnUndo's look and its presses against Electron at main 3f8b2e0b2: TurnUndo.tsx (the ask, the question with Undo and
//! Keep them, what was done and the files left alone) and shell.css `.lc-turnundo*` (:23419-23473 at 3f8b2e0b2; the
//! same text in this tree's shell.css, which the tests read). Drawn by `message_column` under a turn's files card, as
//! the window draws it. Electron's own cases for this foot are in turn_undo_tests.rs; these measure what its code and
//! stylesheet decide. Every press is also made after the state under it changed, before the next frame.
use super::*;
use crate::store::Store;
use locust_core::checkpoints::{Turn, UndoState};
use rune::{Color, ElementInfo, Env, Runtime};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const UNDO_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/TurnUndo.tsx");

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
    // A rule written as a list of selectors (`.a,\n.b {`) holds each of them.
    let listed = SHELL.match_indices(&format!("\n{selector},")).chain(SHELL.match_indices(&format!("\n{selector} {{"))).map(|(at, _)| at).collect::<Vec<_>>();
    for at in listed.into_iter().rev() {
        let rest = &SHELL[at..];
        let body = &rest[rest.find('{').unwrap() + 1..rest.find('}').unwrap()];
        if let Some(value) = body.split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
            return value.trim().to_owned();
        }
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

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} against Electron's {b}");
}

fn same(a: [f32; 4], b: Color, what: &str) {
    let b = b.premul(1.0);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 4e-3), "{what}: {a:?} against Electron's {b:?}");
}

fn items(paths: &[&str]) -> Vec<ledger::Item> {
    let mut rows: Vec<(&str, Value)> = vec![("run.started", json!({}))];
    for (i, path) in paths.iter().enumerate() {
        let id = format!("w{i}");
        let patch = json!({"text": format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+x\n"), "truncated": false, "added": 1, "removed": 0});
        rows.push(("tool.started", json!({"itemId": id, "toolKind": "file_change", "name": "Write", "command": path, "phase": "started"})));
        rows.push(("tool.completed", json!({"itemId": id, "toolKind": "file_change", "name": "Write", "command": path, "phase": "completed", "patch": patch})));
    }
    rows.push(("run.completed", json!({"process": {"exitCode": 0}})));
    let mut t = locust_core::ledger::Transcript::default();
    t.apply(
        rows.iter()
            .enumerate()
            .map(|(i, (kind, payload))| json!({"recordType": "mission.event", "event": {"type": kind, "sequence": i + 1, "occurredAt": "2026-10-28T05:00:00.000Z", "payload": payload}}))
            .collect(),
    );
    t.items
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A store and a folder in which `mission` wrote `report.md` and `notes.md`, its checkpoint finished.
fn turn_that_wrote(mission: &str) -> (Temp, Store, PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("locust-turn-undo-port-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("work")).unwrap();
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let work = root.join("work").canonicalize().unwrap();
    let turn = Turn::begin(&store, &work);
    std::fs::write(work.join("report.md"), "x\n").unwrap();
    std::fs::write(work.join("notes.md"), "x\n").unwrap();
    turn.finish(&store, mission).unwrap();
    (Temp(root), store, work)
}

/// A finished turn of `mission` in `folder`, its foot in `state`, drawn by the thread's own message column.
fn window(folder: &Path, mission: &str, state: UndoState, width: f32) -> Runtime<State> {
    window_in(folder, mission, state, width, rune::FontSmoothing::default())
}

/// Both ways glyphs are rasterised, so a test that holds here holds on the Mac too.
const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

/// The same, its glyphs rasterised as `smoothing` has it.
fn window_in(folder: &Path, mission: &str, state: UndoState, width: f32, smoothing: rune::FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    let header = Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: Some(folder.to_string_lossy().into_owned()), runs_in: "ask".into(), account: None, busy: false };
    s.teammates.push(header.clone());
    s.conversations.insert("tm".into(), Default::default());
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some(mission.into()), turns: Vec::new() },
        items: items(&["report.md", "notes.md"]),
        dir: PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { turn_metas: vec![ledger::Metadata { mission_id: mission.into(), ..Default::default() }], ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    s.turn_undo.states.insert(mission.into(), state);
    let text = fonts(smoothing);
    let mut rt = Runtime::with_text(
        s,
        |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s),
        (width, 1600.0),
        Env::new(true, 1.0),
        text,
    );
    settle(&mut rt);
    rt
}

fn ready(files: usize, not_kept: &[&str]) -> UndoState {
    UndoState::Ready { files, not_kept: not_kept.iter().map(|s| (*s).to_owned()).collect(), own_repositories: Vec::new() }
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn keyed(rt: &Runtime<State>, ending: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with(ending))).unwrap_or_else(|| panic!("no {ending}"))
}

fn words(rt: &Runtime<State>, said: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(said)).unwrap_or_else(|| panic!("no {said:?}"))
}

fn press(rt: &mut Runtime<State>, ending: &str) {
    let r = keyed(rt, ending).rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    // The press is queued; its handler runs on this frame, against the state as it stands now.
    rt.frame(1.0 / 60.0);
}

fn point_at(rt: &mut Runtime<State>, ending: &str) {
    let r = keyed(rt, ending).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(rt);
}

fn painted(rt: &Runtime<State>, rect: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
    let at: Vec<&rune::render::Instance> = rt
        .instances
        .iter()
        // A ground is painted on whole pixels: the element's rectangle, or that rectangle snapped out to the pixel grid.
        .filter(|i| {
            let snapped = [rect[0].floor(), rect[1].floor(), (rect[0] + rect[2]).ceil() - rect[0].floor(), (rect[1] + rect[3]).ceil() - rect[1].floor()];
            ((0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) || (0..4).all(|k| (i.rect[k] - snapped[k]).abs() < 0.01))
                && i.params[1] == rune::render::KIND_RECT
        })
        .collect();
    let ground = at.iter().find(|i| i.fill[3] > 0.0).map(|i| i.fill);
    let edge = at.iter().find(|i| i.params[0] > 0.0 && i.border[3] > 0.0 && i.fill[3] > 0.0).or(at.iter().find(|i| i.params[0] > 0.0 && i.border[3] > 0.0)).map(|i| i.border);
    (ground.is_some() || edge.is_some()).then(|| (ground.unwrap_or([0.0; 4]), edge.unwrap_or([0.0; 4])))
}

/// The glyphs drawn inside `rect`: their left and right edges and the colour of the first.
fn glyph_run(rt: &Runtime<State>, rect: [f32; 4]) -> Option<(f32, f32, [f32; 4])> {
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

/// The size a drawn text is at: as a11y gives it, or, for words a button's name stands in for, the half point whose
/// width in the UI face matches the drawn glyphs.
fn size_of(rt: &Runtime<State>, e: &ElementInfo) -> f32 {
    let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
    if let Some(node) = tree.iter().find(|n| n["p"] == e.path) {
        return node["s"].as_f64().unwrap() as f32;
    }
    let words = e.text.clone().unwrap_or_else(|| panic!("no words at {:?}", e.key));
    glyph_run(rt, e.rect).unwrap_or_else(|| panic!("{words:?} is not drawn"));
    // The width the layout gave the words, which is the same on every platform (their glyphs' masks are not).
    let drawn = e.rect[2];
    let (best, off) = (16..=36)
        .map(|half| half as f32 / 2.0)
        .map(|px| (px, (laid_width(&words, px, 0) - drawn).abs()))
        .fold((0.0, f32::MAX), |a, b| if b.1 < a.1 { b } else { a });
    assert!(off < 0.01, "{words:?} lays out {drawn} wide, which no half point gives");
    best
}

/// How wide `words` lay out in the UI face at `size`, with `mono_bytes` of their start in the mono face: the advance the
/// layout gives them, which places the glyphs. It comes from the fonts' own metrics alone, so it is the same on every
/// platform; the glyphs' masks are not (whole pixels, and on the Mac grown by font smoothing's dilation by an amount set
/// by the ink), so a run of their edges cannot stand for the words' width everywhere.
fn laid_width(words: &str, size: f32, mono_bytes: usize) -> f32 {
    let mut probe = Runtime::with_text(
        (words.to_owned(), size, mono_bytes),
        |(words, size, mono_bytes): &(String, f32, usize), _| row().child(styled(words, *size, *mono_bytes).key("probe").no_wrap()),
        (1600.0, 100.0),
        Env::new(true, 1.0),
        fonts(rune::FontSmoothing::default()),
    );
    probe.frame(0.0);
    probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect[2]
}

/// `words` in the UI face at `size`, the first `mono_bytes` of them in the mono face.
fn styled(words: &str, size: f32, mono_bytes: usize) -> El {
    let t = text(words.to_owned()).font(rune::TextStyle { size, ..crate::look::type_::BODY });
    if mono_bytes > 0 { t.spans(vec![rune::Span::new(0, mono_bytes).mono()]) } else { t }
}

/// The app's fonts, glyphs rasterised as `smoothing` has it: `On` is macOS's default (CoreText's dilation, which grows
/// each glyph's mask by a radius set by its ink and size), `Off` the default elsewhere.
fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    // TextSystem::new notes its families for rune::text::measure process-wide; scoped, so a test measuring on another
    // thread of the same process keeps its own (scripts/linux-tests.sh runs a whole test binary in one process).
    let _scope = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

/// How wide the glyphs of `words` paint when drawn as a screen draws them: in `ink`, from `at` across the window, their
/// masks rasterised as `smoothing` has it. A mask depends on its ink (the Mac's dilation) and on where its pen falls in
/// the pixel, so a probe painted alike differs from the drawn words only if their style does, on every platform.
fn painted_width(words: &str, size: f32, mono_bytes: usize, at: f32, ink: Color, smoothing: rune::FontSmoothing) -> f32 {
    let mut probe = Runtime::with_text(
        (words.to_owned(), size, mono_bytes, at, ink),
        |(words, size, mono_bytes, at, ink): &(String, f32, usize, f32, Color), _| row().pl(*at).child(styled(words, *size, *mono_bytes).color(*ink).no_wrap()),
        (1600.0, 100.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    probe.frame(0.0);
    let glyphs: Vec<_> = probe.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).collect();
    glyphs.iter().map(|i| i.rect[0] + i.rect[2]).fold(f32::MIN, f32::max) - glyphs.iter().map(|i| i.rect[0]).fold(f32::MAX, f32::min)
}

const QUESTION: &str = "Put back the 2 files this turn changed, as they were before it? A file changed since is left as it is.";

// `.lc-turnundo` (shell.css:23419) `font-size: var(--lc-text-description)`, and its buttons `font: inherit` (:23427-23437):
// the ask, the question, Undo, Keep them, what was done and each file left alone all at 13.
#[test]
fn every_word_of_the_foot_is_at_the_description_size() {
    let want = length(&css(".lc-turnundo", "font-size"));
    assert_eq!(css(".lc-turnundo__go", "font"), "inherit");
    let mut rt = window(Path::new("/nowhere"), "m", ready(2, &[]), 1400.0);
    let ask = words(&rt, "Undo these changes");
    assert_eq!(size_of(&rt, &ask), want, "the ask");
    rt.update(|s, _| { s.turn_undo.asking.insert("m".into()); });
    settle(&mut rt);
    for said in [QUESTION, "Undo", "Keep them"] {
        let e = words(&rt, said);
        assert_eq!(size_of(&rt, &e), want, "{said}");
    }
    rt.update(|s, _| {
        s.turn_undo.states.insert("m".into(), UndoState::from_receipt(&json!({"restored": ["a.md"], "leftAlone": [{"path": "notes.md", "why": "it changed after this turn"}]})));
    });
    settle(&mut rt);
    for said in ["Undone: 1 file put back as it was before this turn.", "notes.md left as it is: it changed after this turn"] {
        let e = words(&rt, said);
        assert_eq!(size_of(&rt, &e), want, "{said}");
    }
}

// `.lc-turnundo` (shell.css:23419): `flex-wrap: wrap`, `align-items: baseline`, `gap: var(--lc-space-2) var(--lc-space-3)`;
// `.lc-turnundo.is-asking` (:23448) `--lc-text-secondary`; `.lc-turnundo__actions` (:23451) an inline row, gap
// `--lc-space-2`. A short question has its buttons beside it on its line; a long one sends them to the next line.
#[test]
fn asking_flows_the_question_and_its_buttons_on_one_wrapping_line_in_secondary() {
    assert_eq!(css(".lc-turnundo", "flex-wrap"), "wrap");
    assert_eq!(css(".lc-turnundo", "align-items"), "baseline");
    let gaps: Vec<f32> = css(".lc-turnundo", "gap").split_whitespace().map(length).collect();
    let between = length(&css(".lc-turnundo__actions", "gap"));
    let mut rt = window(Path::new("/nowhere"), "m", ready(2, &[]), 1400.0);
    rt.update(|s, _| { s.turn_undo.asking.insert("m".into()); });
    settle(&mut rt);
    let question = words(&rt, QUESTION);
    assert_eq!(question.text_color, Some(colour(&css(".lc-turnundo.is-asking", "color"))), "the question is secondary");
    let (_, _, ink) = glyph_run(&rt, question.rect).expect("the question draws");
    same(ink, colour(&css(".lc-turnundo.is-asking", "color")), "the question drawn secondary");
    let go = keyed(&rt, "/undo-go");
    let keep = keyed(&rt, "/undo-keep");
    let go_words = words(&rt, "Undo");
    // On one line: the buttons' words share the question's line (the same face and leading put them on one baseline).
    near(go_words.rect[1], question.rect[1], "Undo's words on the question's line");
    near(go_words.rect[1] + go_words.rect[3], question.rect[1] + question.rect[3], "and the same height");
    near(go.rect[0], question.rect[0] + question.rect[2] + gaps[1], "Undo after the question, 6 across");
    near(keep.rect[0], go.rect[0] + go.rect[2] + between, "Keep them 4 after Undo");
    near(keep.rect[1], go.rect[1], "Keep them beside Undo");

    // A question too long for its line wraps, and its buttons start the next line, 4 below it.
    let long: Vec<String> = (0..40).map(|i| format!("big-file-{i}.bin")).collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    let mut rt = window(Path::new("/nowhere"), "m", ready(2, &long), 1400.0);
    rt.update(|s, _| { s.turn_undo.asking.insert("m".into()); });
    settle(&mut rt);
    let question = keyed(&rt, "/undo-question");
    let line = keyed(&rt, "/undo-line");
    let actions = keyed(&rt, "/undo-actions");
    assert!(question.rect[3] > 2.0 * keyed(&rt, "/undo-go").rect[3] - 10.0, "the long question wraps: {:?}", question.rect);
    near(actions.rect[1], question.rect[1] + question.rect[3] + gaps[0], "the buttons 4 under the question");
    near(actions.rect[0], line.rect[0], "the buttons start the next line");
}

// `.lc-turnundo__ask, __go, __cancel` (shell.css:23427-23437): padding 3 6, no edge, `--lc-radius-control`, no ground,
// muted words; `.lc-turnundo__ask` (:23438) pulled 6 left; ask and Keep them light to `--lc-bg-control` and secondary on
// hover (:23441-23447); Undo (:23455-23463) wears `--lc-bg-control` in primary, and a 1 `--lc-border-strong` outline on
// hover; a working Undo and Keep them (:23464-23468) at 0.6.
#[test]
fn the_ask_undo_and_keep_them_are_quiet_text_buttons_and_undo_is_filled() {
    let pad: Vec<f32> = css(".lc-turnundo__ask", "padding").split_whitespace().map(length).collect();
    let radius = length(&css(".lc-turnundo__ask", "border-radius"));
    let pull = length(&css(".lc-turnundo__ask", "margin-left"));
    let rest_ink = colour(&css(".lc-turnundo__ask", "color"));
    let lit_fill = colour(&css(".lc-turnundo__ask:hover", "background"));
    let lit_ink = colour(&css(".lc-turnundo__ask:hover", "color"));
    let go_fill = colour(&css(".lc-turnundo__go", "background"));
    let go_ink = colour(&css(".lc-turnundo__go", "color"));
    let outline = css(".lc-turnundo__go:hover", "outline");
    let outline_colour = colour(outline.split_once(" solid ").unwrap().1);
    let faded: f32 = css(".lc-turnundo__go:disabled", "opacity").parse().unwrap();

    let mut rt = window(Path::new("/nowhere"), "m", ready(2, &[]), 1400.0);
    let line = keyed(&rt, "/undo");
    let ask = keyed(&rt, "/undo-ask");
    let ask_words = words(&rt, "Undo these changes");
    near(ask.rect[0], line.rect[0] + pull, "the ask pulled 6 left");
    near(ask_words.rect[0] - ask.rect[0], pad[1], "6 across inside the ask");
    near(ask_words.rect[1] - ask.rect[1], pad[0], "3 down inside the ask");
    assert_eq!(ask.radius, radius);
    assert!(painted(&rt, ask.rect).is_none(), "the ask has no ground at rest");
    assert_eq!(ask_words.text_color, Some(rest_ink), "the ask is muted");
    point_at(&mut rt, "/undo-ask");
    let (fill, _) = painted(&rt, ask.rect).expect("the ask lights under the pointer");
    same(fill, lit_fill, "the ask under the pointer");
    same(glyph_run(&rt, ask_words.rect).unwrap().2, lit_ink, "the ask's words under the pointer");

    rt.pointer_move(1.0, 1599.0);
    rt.update(|s, _| { s.turn_undo.asking.insert("m".into()); });
    settle(&mut rt);
    let go = keyed(&rt, "/undo-go");
    let keep = keyed(&rt, "/undo-keep");
    let (fill, _) = painted(&rt, go.rect).expect("Undo is filled");
    same(fill, go_fill, "Undo's ground");
    assert_eq!(words(&rt, "Undo").text_color, Some(go_ink), "Undo is primary");
    assert_eq!(go.radius, radius);
    near(words(&rt, "Undo").rect[0] - go.rect[0], pad[1], "6 across inside Undo");
    let outlined = |rt: &Runtime<State>| rt.instances.iter().any(|i| i.border == outline_colour.premul(1.0) && i.params[0] == 1.0);
    assert!(!outlined(&rt), "no outline at rest");
    point_at(&mut rt, "/undo-go");
    assert!(outlined(&rt), "a 1 --lc-border-strong outline on Undo under the pointer");
    rt.pointer_move(1.0, 1599.0);
    settle(&mut rt);
    assert!(painted(&rt, keep.rect).is_none(), "Keep them has no ground at rest");
    assert_eq!(words(&rt, "Keep them").text_color, Some(rest_ink), "Keep them is muted");
    point_at(&mut rt, "/undo-keep");
    same(painted(&rt, keep.rect).expect("Keep them lights").0, lit_fill, "Keep them under the pointer");
    same(glyph_run(&rt, words(&rt, "Keep them").rect).unwrap().2, lit_ink, "Keep them's words under the pointer");

    // Working: "Undoing…", both faded, neither a Tab stop.
    rt.pointer_move(1.0, 1599.0);
    rt.update(|s, _| s.turn_undo.undoing = true);
    settle(&mut rt);
    assert!(UNDO_TSX.contains("{working ? 'Undoing…' : 'Undo'}"));
    let go = keyed(&rt, "/undo-go");
    let keep = keyed(&rt, "/undo-keep");
    assert_eq!(words(&rt, "Undoing\u{2026}").text_color, Some(go_ink));
    for (name, b) in [("Undo", go), ("Keep them", keep)] {
        assert!((b.opacity - faded).abs() < 1e-3, "{name} at {faded} while working: {}", b.opacity);
        assert!(!b.focusable, "{name} is disabled while working");
    }
}

// TurnUndo.tsx:63-70: the files left alone are a list (`.lc-turnundo__left`, shell.css:23469: its own line,
// `padding-left: var(--lc-space-4)`), each item one sentence, `<span className="lc-mono">{path}</span> left as it is: {why}`.
#[test]
fn the_files_left_alone_are_a_list_indented_8_each_one_sentence_with_its_path_in_mono() {
    let indent = length(&css(".lc-turnundo__left", "padding-left"));
    assert!(UNDO_TSX.contains("<span className=\"lc-mono\">{file.path}</span> left as it is: {file.why}"));
    let receipt = json!({"restored": [], "leftAlone": [
        {"path": "notes.md", "why": "it changed after this turn"},
        {"path": "src/lib.rs", "why": "it was deleted since"},
    ]});
    let rt = window(Path::new("/nowhere"), "m", UndoState::from_receipt(&receipt), 1400.0);
    let foot = keyed(&rt, "/undo");
    let said = words(&rt, "Nothing was put back.");
    let first = words(&rt, "notes.md left as it is: it changed after this turn");
    let second = words(&rt, "src/lib.rs left as it is: it was deleted since");
    let gap = length(&css(".lc-turnundo", "gap").split_whitespace().next().unwrap().to_owned());
    near(first.rect[0], foot.rect[0] + indent, "indented 8 under the line");
    near(second.rect[0], first.rect[0], "the list's items line up");
    near(first.rect[1], said.rect[1] + said.rect[3] + gap, "the list starts its own line, 4 below");
    assert!(second.rect[1] >= first.rect[1] + first.rect[3] - 0.5, "one item to a line");
    assert_eq!(first.text_color, Some(colour(&css(".lc-turnundo", "color"))), "muted, as the line");
    // One sentence, its path in the mono face: as wide as the same words drawn so, and not as wide as all in one face.
    let size = length(&css(".lc-turnundo", "font-size"));
    let line = "notes.md left as it is: it changed after this turn";
    let ink = colour(&css(".lc-turnundo", "color"));
    let path = "notes.md".len();
    for smoothing in SMOOTHINGS {
        let rt = window_in(Path::new("/nowhere"), "m", UndoState::from_receipt(&receipt), 1400.0, smoothing);
        let first = words(&rt, line);
        let (left, right, _) = glyph_run(&rt, first.rect).expect("the item draws");
        // Electron's sentence painted as the item is painted, its path in mono; and the same all in the UI face.
        let (electron, one_face) = (painted_width(line, size, path, first.rect[0], ink, smoothing), painted_width(line, size, 0, first.rect[0], ink, smoothing));
        near(right - left, electron, &format!("the path in mono, the rest in the UI face ({smoothing:?})"));
        assert!((electron - one_face).abs() > 2.0, "the probe tells the faces apart: {electron} and {one_face}");
    }
}

/// A blocked Changes-panel undo, released when dropped.
struct Held(Option<std::sync::mpsc::Sender<()>>);
impl Drop for Held {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

fn hold_changes_undo(rt: &mut Runtime<State>) -> Held {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    rt.update(move |s, _| {
        s.undo_job.request(rx, |rx| {
            let _ = rx.recv();
            (PathBuf::new(), String::new(), Err("held".to_owned()))
        });
    });
    assert!(rt.state.undo_job.is_pending(), "the Changes panel's undo is running");
    Held(Some(tx))
}

// TurnUndo.tsx:95-104: Undo is `disabled={working}`, so a second press while one runs starts nothing; the window keeps
// that inside the press (`undo`: nothing while its own undo or the Changes panel's runs). Pressed in the frame after the
// work started, with the button still drawn live, it starts no undo and the files stay as they are.
#[test]
fn undo_pressed_after_an_undo_started_starts_no_second_one_and_puts_nothing_back() {
    let (_t, store, work) = turn_that_wrote("mission_twice");
    let marker = (work.clone(), "mission_twice".to_owned(), "an earlier refusal".to_owned());

    // Its own undo running.
    let mut rt = window(&work, "mission_twice", ready(2, &[]), 1400.0);
    rt.update(|s, _| s.data = Some(store.clone()));
    rt.update(|s, _| { s.turn_undo.asking.insert("mission_twice".into()); });
    settle(&mut rt);
    assert!(keyed(&rt, "/undo-go").focusable, "Undo drawn live");
    let m = marker.clone();
    rt.update(move |s, _| {
        s.turn_undo.undoing = true;
        s.turn_undo.refusal = Some(m.clone());
    });
    press(&mut rt, "/undo-go");
    assert_eq!(rt.state.turn_undo.refusal.as_ref(), Some(&marker), "no second undo began (it would clear the refusal)");
    assert!(!rt.state.turn_undo_job.is_pending(), "nothing asked of the store");
    assert_eq!(std::fs::read(work.join("report.md")).unwrap(), b"x\n");
    assert_eq!(std::fs::read(work.join("notes.md")).unwrap(), b"x\n");

    // The Changes panel's undo running.
    let mut rt = window(&work, "mission_twice", ready(2, &[]), 1400.0);
    rt.update(|s, _| s.data = Some(store.clone()));
    rt.update(|s, _| { s.turn_undo.asking.insert("mission_twice".into()); });
    settle(&mut rt);
    assert!(keyed(&rt, "/undo-go").focusable, "Undo drawn live");
    let m = marker.clone();
    rt.update(move |s, _| s.turn_undo.refusal = Some(m.clone()));
    let held = hold_changes_undo(&mut rt);
    press(&mut rt, "/undo-go");
    assert!(!rt.state.turn_undo.undoing, "no undo began beside the Changes panel's");
    assert_eq!(rt.state.turn_undo.refusal.as_ref(), Some(&marker));
    assert!(!rt.state.turn_undo_job.is_pending(), "nothing asked of the store");
    drop(held);
    assert_eq!(std::fs::read(work.join("report.md")).unwrap(), b"x\n");
    assert!(locust_core::checkpoints::undone(&store, &work, "mission_twice").is_none(), "nothing was undone");
}

// TurnUndo.tsx:108 Keep them is `disabled={working}`: it never closes the ask under a running undo. Pressed in the frame
// after the undo started, the ask stays; pressed while nothing runs, it closes the ask and changes no file.
#[test]
fn keep_them_pressed_after_an_undo_started_keeps_the_ask() {
    let (_t, store, work) = turn_that_wrote("mission_keep");
    let mut rt = window(&work, "mission_keep", ready(2, &[]), 1400.0);
    rt.update(|s, _| s.data = Some(store.clone()));
    rt.update(|s, _| { s.turn_undo.asking.insert("mission_keep".into()); });
    settle(&mut rt);
    rt.update(|s, _| s.turn_undo.undoing = true);
    press(&mut rt, "/undo-keep");
    assert_eq!(rt.state.turn_undo.asking, HashSet::from(["mission_keep".to_owned()]), "the ask stays while the undo runs");
    rt.update(|s, _| s.turn_undo.undoing = false);
    settle(&mut rt);
    let m = (work.clone(), "mission_keep".to_owned(), "why".to_owned());
    rt.update(move |s, _| s.turn_undo.refusal = Some(m.clone()));
    press(&mut rt, "/undo-keep");
    assert!(rt.state.turn_undo.asking.is_empty(), "Keep them closes the ask");
    assert_eq!(rt.state.turn_undo.refusal, None, "and drops what was said of the last try");
    assert_eq!(std::fs::read(work.join("report.md")).unwrap(), b"x\n", "keeping changes no file");
}

// TurnUndo.tsx:76-83: the ask only asks (`setAsking(true)`): no file changes and nothing is asked of the store, even when
// pressed in the frame after the turn's state moved on.
#[test]
fn undo_these_changes_only_asks() {
    let (_t, store, work) = turn_that_wrote("mission_ask");
    let mut rt = window(&work, "mission_ask", ready(2, &[]), 1400.0);
    rt.update(|s, _| s.data = Some(store.clone()));
    press(&mut rt, "/undo-ask");
    assert_eq!(rt.state.turn_undo.asking, HashSet::from(["mission_ask".to_owned()]));
    assert!(!rt.state.turn_undo_job.is_pending() && !rt.state.turn_undo.undoing, "asking starts no undo");
    assert_eq!(std::fs::read(work.join("report.md")).unwrap(), b"x\n");
    // Drawn as an ask, then the turn is undone elsewhere before the next frame: the press only marks the ask, and the
    // foot still says what was done.
    let mut rt = window(&work, "mission_ask", ready(2, &[]), 1400.0);
    rt.update(|s, _| s.data = Some(store.clone()));
    rt.update(|s, _| {
        s.turn_undo.states.insert("mission_ask".into(), UndoState::from_receipt(&json!({"restored": ["report.md"], "leftAlone": []})));
    });
    press(&mut rt, "/undo-ask");
    assert!(!rt.state.turn_undo_job.is_pending() && !rt.state.turn_undo.undoing, "no undo began");
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Undone: 1 file put back as it was before this turn.")));
    assert_eq!(std::fs::read(work.join("notes.md")).unwrap(), b"x\n");
}

// case: TurnUndo.tsx:61–70 — the left-alone paths announce one ordered list with a reason for each.
#[test]
fn a_turn_undo_receipt_has_a_list_of_every_path_left_alone_and_its_reason() {
    let rt = window(Path::new("/nowhere"), "m", UndoState::from_receipt(&json!({
        "restored": ["restored.md"],
        "leftAlone": [
            {"path": "notes.md", "why": "it changed after this turn"},
            {"path": "src/config", "why": "it is no longer present"}
        ]
    })), 1400.0);
    let list = keyed(&rt, "/undo-left");
    assert_eq!(list.role, "list");
    let elements = rt.elements();
    let items: Vec<_> = elements.iter().filter(|el| el.key.as_ref().is_some_and(|k| k.contains("/undo-left/")))
        .map(|el| {
            let words = elements.iter().find(|word| word.path.starts_with(&format!("{}/", el.path))
                && word.key.as_deref() == Some("undo-left-words")).unwrap();
            (el.role, words.text.as_deref())
        }).collect();
    assert_eq!(items, [
        ("listitem", Some("notes.md left as it is: it changed after this turn")),
        ("listitem", Some("src/config left as it is: it is no longer present")),
    ]);
    assert_eq!(keyed(&rt, "/undo-said").role, "text");
}

// case: TurnUndo.tsx:19–31,75–110 — asking or cancelling one turn does not change another turn's confirmation.
#[test]
fn two_undo_cards_keep_independent_confirmations_and_keep_closes_only_its_own() {
    fn two(s: &State, _: &mut Cx<State>) -> El {
        let p = Palette::new(true);
        col().children(super::view(s, "first", "first", &p)).children(super::view(s, "second", "second", &p))
    }
    let mut s = State::default();
    s.turn_undo.states.insert("first".into(), ready(1, &[]));
    s.turn_undo.states.insert("second".into(), ready(2, &[]));
    let mut rt = Runtime::new(s, two, (980., 500.), Env::new(true, 1.0));
    rt.frame(0.0);
    press(&mut rt, "first/undo-ask");
    press(&mut rt, "second/undo-ask");
    assert!(rt.find("first/undo-keep").is_some() && rt.find("second/undo-keep").is_some());
    press(&mut rt, "first/undo-keep");
    assert!(rt.find("first/undo-ask").is_some() && rt.find("second/undo-keep").is_some());
    assert_eq!(rt.state.turn_undo.asking, HashSet::from(["second".to_owned()]));
    assert!(!rt.state.turn_undo_job.is_pending(), "these presses never dispatch undo");
}

// case: TurnUndo.tsx:31–56 — pending older cards retry too; an unrelated ready card is not read again.
#[test]
fn the_undo_reader_retries_each_unknown_mounted_turn_including_older_turns() {
    let scope = ReadScope { folder: "/fake".into(), turns: vec!["old".into(), "middle".into(), "latest".into()], running: false };
    let states = HashMap::from([("old".into(), UndoState::None), ("latest".into(), ready(1, &[]))]);
    assert_eq!(awaiting_state(&scope, &states), ["old", "middle"]);
}

// case: TurnUndo.tsx:31–56 — a reply for a card unmounted during a read cannot be consumed by the same-folder replacement.
#[test]
fn an_undo_read_answer_for_a_previous_same_folder_turn_is_ignored() {
    let mut rt = window(Path::new("/nowhere"), "old", UndoState::None, 1400.0);
    let scope = read_scope(&rt.state).expect("mounted turn and its folder");
    let (send, received) = std::sync::mpsc::channel();
    rt.state.turn_undo_job.set_waker(std::sync::Arc::new(move || { let _ = send.send(()); }));
    rt.state.turn_undo_job.request(scope, |scope| Answer::States(scope, vec![("old".into(), ready(1, &[]))]));
    received.recv_timeout(Duration::from_secs(3)).expect("fixture read completed");
    rt.state.ledger.as_mut().unwrap().snapshot.turn_metas[0].mission_id = "replacement".into();
    poll(&mut rt.state, 0.0, &mut Tx::default());
    assert!(matches!(rt.state.turn_undo.states.get("old"), Some(UndoState::None)), "a stale scope must not publish a Ready result");
    assert!(!rt.state.turn_undo.states.contains_key("replacement"));
}

/// Most teammates have no folder of their own and work in the one Locust has open. Their turns had no Undo at all.
#[test]
fn a_teammate_without_a_folder_of_its_own_is_offered_undo_where_it_worked() {
    let (_temp, store, work) = turn_that_wrote("mission_plain");
    let mut rt = window(&work, "mission_plain", UndoState::None, 800.0);
    rt.update(|s, _| {
        s.data = Some(store);
        s.ledger.as_mut().unwrap().header.folder = None;
        s.teammates[0].folder = None;
        s.home.folder_path = Some(work.to_string_lossy().into_owned());
    });
    let scope = read_scope(&rt.state).expect("its turns are read for Undo");
    assert_eq!(scope.folder, work);
    let state = locust_core::checkpoints::undo_state(rt.state.data.as_ref().unwrap(), &scope.folder, "mission_plain");
    assert!(matches!(state, UndoState::Ready { files: 2, .. }), "{state:?}");
}

// TurnUndo.tsx:39–53 — after the empty answer, even a completely quiet window
// asks again at 750 ms and can draw the newly written checkpoint.
#[test]
fn job209_turn_undo_uses_the_answer_clock_for_a_late_checkpoint() {
    let (_temp, store, work) = turn_that_wrote("unrelated");
    let _hook = locust_core::native::hooks::install(store.clone(), None);
    let mut rt = window(&work, "mission_late_undo", UndoState::None, 1400.0);
    crate::pages::show(&mut rt.state, crate::pages::Page::Conversation);
    let (send, received) = std::sync::mpsc::channel();
    rt.state.turn_undo_job.set_waker(std::sync::Arc::new(move || { let _ = send.send(()); }));
    rt.poll = Some(poll);
    rt.frame(0.0);
    received.recv_timeout(Duration::from_secs(30)).expect("first empty read completes");
    rt.frame(0.0);
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("Undo these changes")));
    let deadline = rt.wake_deadline().expect("an empty answer schedules the next read even with no other input");
    assert!((deadline - (0.5 + 0.75)).abs() < 0.001, "retry is due 750ms after the answer: {deadline}");
    // A checkpoint arrives after the card already asked for its receipt.
    let turn = Turn::begin(&store, &work);
    std::fs::write(work.join("report.md"), "later\n").unwrap();
    turn.finish(&store, "mission_late_undo").unwrap();
    rt.frame(0.749);
    assert!(!rt.state.turn_undo_job.is_pending(), "no early read");
    assert!(received.try_recv().is_err(), "no early answer");
    rt.frame(0.002);
    received.recv_timeout(Duration::from_secs(30)).expect("the timed reread reaches the store");
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Undo these changes")), "the real file card now offers Undo");
    assert_eq!(rt.wake_deadline(), None, "a ready receipt ends the retry");
}

// TurnUndo.tsx:51–55 — leaving the thread cancels the scheduled retry,
// including when the window still retains that ledger behind the new page.
#[test]
fn job209_turn_undo_does_not_read_the_hidden_thread_at_its_old_deadline() {
    let (_temp, store, work) = turn_that_wrote("unrelated");
    let _hook = locust_core::native::hooks::install(store, None);
    let mut rt = window(&work, "mission_hidden_undo", UndoState::None, 1400.0);
    let (send, received) = std::sync::mpsc::channel();
    rt.state.turn_undo_job.set_waker(std::sync::Arc::new(move || { let _ = send.send(()); }));
    rt.poll = Some(poll);
    // The test mounts the real file card, and its poll is the app's undo reader.
    rt.frame(0.0);
    received.recv_timeout(Duration::from_secs(30)).expect("first read");
    rt.frame(0.0);
    assert!(rt.wake_deadline().is_some());
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
    rt.frame(0.0);
    rt.frame(0.751);
    assert!(!rt.state.turn_undo_job.is_pending());
    assert!(received.try_recv().is_err(), "a hidden card never requests again");
    assert_eq!(rt.wake_deadline(), None);
}

// TurnUndo.tsx:31–56 asks each finished turn for its own receipt, not the
// conversation's current running state. The older file card remains mounted
// while a follow-up is running; its late checkpoint must still offer Undo.
#[test]
fn job210_finished_card_retries_undo_during_a_follow_up() {
    // This witness installs the core's process-wide ledger store. Keep it
    // out of another window test's engine even in a six-thread package run.
    const CHILD: &str = "LOCUST_JOB210_UNDO_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::job210_finished_card_retries_undo_during_a_follow_up", module_path!());
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let (_temp, store, work) = turn_that_wrote("unrelated");
    let _hook = locust_core::native::hooks::install(store.clone(), None);
    let old = "mission_undo_before_follow_up";
    let live = "mission_follow_up";
    let mut rt = window(&work, old, UndoState::None, 1400.0);
    rt.update(|s, _| {
        crate::pages::show(s, crate::pages::Page::Conversation);
        let pane = s.ledger.as_mut().unwrap();
        pane.items.insert(0, ledger::Item::User("Write those files.".into()));
        pane.items.push(ledger::Item::User("Keep working.".into()));
        pane.snapshot.turn_metas.push(ledger::Metadata { mission_id: live.into(), ..Default::default() });
        pane.snapshot.tip = live.into();
        pane.snapshot.running = true;
    });
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Edited 2 files")),
        "the old turn's real file card is still drawn");
    let (send, received) = std::sync::mpsc::channel();
    rt.state.turn_undo_job.set_waker(std::sync::Arc::new(move || { let _ = send.send(()); }));
    rt.poll = Some(poll);
    rt.frame(0.0);
    received.recv_timeout(Duration::from_secs(30)).expect("first read");
    rt.frame(0.0);
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("Undo these changes")));
    let deadline = rt.wake_deadline().expect("the older card asks again even during the follow-up");
    assert!((deadline - 1.25).abs() < 0.001, "answer + 750ms: {deadline}");
    let turn = Turn::begin(&store, &work);
    std::fs::write(work.join("report.md"), "late record\n").unwrap();
    turn.finish(&store, old).unwrap();
    rt.frame(0.751);
    received.recv_timeout(Duration::from_secs(30)).expect("the older card's retry");
    rt.frame(0.0);
    let offer = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Undo these changes"))
        .expect("the real older file card offers Undo while the follow-up is working");
    assert!(offer.rect[3] > 0.0);
    assert!(!rt.state.turn_undo.states.contains_key(live), "the unfinished card must not ask for Undo");
    settle(&mut rt);
    press(&mut rt, "/undo-ask");
    settle(&mut rt);
    assert!(rt.state.turn_undo.asking.contains(old), "the press reached the older card");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Keep them")), "a real press on the older card asks for confirmation");
    // Undo on the older card puts back the older turn's own file, with the follow-up still working.
    press(&mut rt, "/undo-go");
    received.recv_timeout(Duration::from_secs(30)).expect("Undo's answer");
    rt.frame(0.0);
    assert_eq!(std::fs::read_to_string(work.join("report.md")).unwrap(), "x\n", "the older card undid its own turn");
}
