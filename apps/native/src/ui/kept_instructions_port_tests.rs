//! The kept tune strip (KeptInstructions.tsx) against Electron at main 3f8b2e0b2: its sentences, its two offers and
//! their own Not now, the folded words, the note row with its cost, the lesson with Remove, and `.lc-tuneoffer`
//! (shell.css:25062-25072 at 3f8b2e0b2) with `.lc-ghostbutton` (:11272-11289). These rules are the same text in this
//! tree's shell.css, so the tests read it. Each press is tried after the window's state moved and before the next
//! frame, so it acts on what is true then: keeping is not saving, and nothing runs until its own button is pressed.
use super::*;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration as the cascade gives it: the last top-level rule naming `selector` that sets `prop`.
fn css(selector: &str, prop: &str) -> String {
    let mut sheet = SHELL.to_owned();
    while let Some(open) = sheet.find("/*") {
        let close = sheet[open..].find("*/").map_or(sheet.len(), |c| open + c + 2);
        sheet.replace_range(open..close, "");
    }
    let mut found = None;
    let mut at = 0;
    while let Some(open) = sheet[at..].find('{').map(|o| at + o) {
        let head = sheet[at..open].trim();
        if head.starts_with('@') {
            let mut depth = 0;
            let mut end = open;
            for (k, c) in sheet[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            at = end + 1;
            continue;
        }
        let close = open + sheet[open..].find('}').unwrap();
        if head.split(',').any(|s| s.trim() == selector) {
            if let Some(value) = sheet[open + 1..close].split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
                found = Some(value.trim().to_owned());
            }
        }
        at = close + 1;
    }
    found.unwrap_or_else(|| panic!("no {prop} in {selector}"))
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

/// A CSS shorthand of one to four lengths as top, right, bottom, left.
fn sides(value: &str) -> [f32; 4] {
    let v: Vec<f32> = value.split_whitespace().map(length).collect();
    match v.len() {
        1 => [v[0]; 4],
        2 => [v[0], v[1], v[0], v[1]],
        3 => [v[0], v[1], v[2], v[1]],
        _ => [v[0], v[1], v[2], v[3]],
    }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

/// `1px solid var(--lc-border-hairline)`'s width and colour.
fn line(value: &str) -> (f32, Color) {
    let mut parts = value.split_whitespace();
    let w = length(parts.next().unwrap());
    assert_eq!(parts.next(), Some("solid"));
    (w, colour(parts.next().unwrap()))
}

fn same(a: Color, b: Color, what: &str) {
    let d = [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(d < 1e-4, "{what}: {a:?} against Electron's {b:?}");
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} against Electron's {b}");
}

fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    // TextSystem::new notes its families for rune::text::measure process-wide; scoped, so a test measuring on another
    // thread of the same process keeps its own (scripts/linux-tests.sh runs a whole test binary in one process).
    let _scope = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

/// Both ways glyphs are rasterised (`On` is macOS's default, `Off` the default elsewhere).
const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Wren as each Electron case writes it: `instructions` 'Be concise.' on `runtime`. Wren has moved to a model no
/// column ran on since the tune, so a side turn that was pressed refuses before it reaches any agent ("This teammate’s
/// model or account changed since the tune. Nothing was started.") and the test sees that it was asked for, with
/// nothing run.
fn wren(runtime: &str, model: &str) -> (Temp, locust_core::store::Store) {
    let dir = Temp(std::env::temp_dir().join(format!("locust-kept-strip-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(dir.0.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    store
        .save_json(
            "teammates.json",
            &serde_json::json!({
                "schemaVersion": 1,
                "teammates": [{"teammateId": "tm_wren", "name": "Wren", "role": "Code & Migrations", "instructions": "Be concise.",
                    "route": {"runtime": runtime, "model": format!("{model}-since"), "mode": "accept-edits"}}],
                "missionOwners": {}, "settings": {}
            }),
        )
        .unwrap();
    (dir, store)
}

fn edit(instructions: &str) -> locust_core::tune::TuneEdit {
    locust_core::tune::TuneEdit { instructions: instructions.into(), why: "It stopped before checking.".into(), skill: None }
}

/// tune.ts `tuneRoutes` over 'Be concise.', as each Electron case builds its comparison, with `kept` kept.
fn tune(runtime: &str, model: &str, how: locust_core::tune::TuneEdit, knows: locust_core::tune::TuneEdit, kept: CompareSlotId) -> Compare {
    let routes = locust_core::tune::tune_routes(runtime, model, None, None, Some("accept-edits"), "Be concise.", &how, &knows);
    Compare {
        compare_id: "cmp_tune".into(),
        teammate_id: Some("tm_wren".into()),
        prompt: "Explain it.".into(),
        created_at: "2026-10-20T12:00:00.000Z".into(),
        slots: routes
            .into_iter()
            .zip([CompareSlotId::A, CompareSlotId::B, CompareSlotId::C])
            .enumerate()
            .map(|(k, (route, slot))| locust_core::compare::CompareSlot { slot, route, mission_ids: vec![format!("m_{k}")], refused: None, retried: vec![], folder: None })
            .collect(),
        changes: true,
        changes_in: None,
        blind: true,
        kept: Some(locust_core::compare::CompareKept { slot: kept, at: "2026-10-20T12:00:00.000Z".into(), brought: None }),
        judge: None,
        base: None,
        rerun_of: None,
        reruns: vec![],
        settled: false,
        point_drafts: vec![],
    }
}

/// a-tune-can-give-a-claude-teammate-a-skill.test.tsx:24-28.
fn check_the_cause() -> locust_core::tune::TuneSkill {
    locust_core::tune::TuneSkill {
        name: "check-the-cause".into(),
        description: "Use when explaining why something failed: name the evidence before the cause.".into(),
        body: "- Quote the line that shows the failure.".into(),
    }
}

/// That case's tune: How it works writes words, What it knows is a skill beside Current's words.
fn skill_tune(runtime: &str, model: &str, kept: CompareSlotId) -> Compare {
    let knows = locust_core::tune::TuneEdit { instructions: "Be concise.".into(), why: "It named a cause with no evidence.".into(), skill: Some(check_the_cause()) };
    tune(runtime, model, edit("Be concise. Check your work before you finish."), knows, kept)
}

type Strip = Runtime<State>;

/// The strip as the comparison draws it, under its bar, in a window as wide as Electron's.
fn strip_of(store: &locust_core::store::Store, cmp: Compare, smoothing: rune::FontSmoothing) -> Strip {
    let mut s = State::default();
    s.data = Some(store.clone());
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some(cmp.compare_id.clone());
    s.compare.compares = vec![cmp];
    poll_kept_sources_test(&mut s);
    let mut rt = Runtime::with_text(
        s,
        |s, _| {
            let l = crate::look::controls::Look::new(true);
            let cmp = s.compare.compares[0].clone();
            col().w_full().child(render_kept_tune_strip(s, &cmp, &Palette::new(true), &l))
        },
        (960.0, 600.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    settle(&mut rt);
    rt
}

/// Through the Compare page's production mount, not just the strip's renderer.
#[test]
fn the_compare_page_offers_the_kept_instructions_without_saving_them() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let cmp = tune("opencode", "opencode/example-free", edit("Check your work."), edit("Name assumptions."), CompareSlotId::B);
    let mut s = State::default();
    s.data = Some(store.clone());
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some(cmp.compare_id.clone());
    s.compare.compares = vec![cmp];
    poll_kept_sources_test(&mut s);
    let mut rt = Runtime::with_text(
        s,
        |s, _| view(s, &Palette::new(true)),
        (960.0, 600.0),
        Env::new(true, 1.0),
        fonts(rune::FontSmoothing::default()),
    );
    settle(&mut rt);
    assert_eq!(label(&rt, "tune-use-instructions"), "Use these instructions for Wren");
    assert_eq!(saved_words(&store), "Be concise.");
}

/// Frames enough for what was pressed to land and for anything new to finish coming in.
fn settle(rt: &mut Strip) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn keyed(rt: &Strip, key: &str) -> ElementInfo {
    keyed_opt(rt, key).unwrap_or_else(|| panic!("no {key}"))
}

fn keyed_opt(rt: &Strip, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// Every word the strip shows, in order.
fn words(rt: &Strip) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join(" | ")
}

fn label(rt: &Strip, key: &str) -> String {
    keyed(rt, key).label.unwrap_or_default()
}

/// Down and up on `key` as it was last drawn; it lands at the next frame.
fn press(rt: &Strip, key: &str) -> impl FnOnce(&mut Strip) + use<> {
    let [x, y, w, h] = keyed(rt, key).rect;
    move |rt: &mut Strip| {
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
    }
}

fn click(rt: &mut Strip, key: &str) {
    press(rt, key)(rt);
    settle(rt);
    // The old assertions read the result of the completed save. A held
    // worker now delivers that same receipt via the regular poll.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty() {
        rt.update_if(|s, _| poll_kept_sources_test(s));
        assert!(std::time::Instant::now() < deadline, "kept write did not answer");
        std::thread::yield_now();
    }
    settle(rt);
}

fn saved_words(store: &locust_core::store::Store) -> String {
    crate::tune_teammate::read_teammate_saved(store, "tm_wren").unwrap().1
}

fn glyphs_over(instances: &[rune::render::Instance], r: [f32; 4]) -> Vec<[f32; 3]> {
    let mut glyphs: Vec<[f32; 3]> = instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        .map(|i| [i.rect[0] - r[0], i.rect[2], i.rect[3]])
        .collect();
    glyphs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    glyphs
}

/// Electron's `words` painted in `style` and `ink`, rasterised as `smoothing` has it.
fn painted_as(words: &str, style: rune::TextStyle, ink: Color, smoothing: rune::FontSmoothing) -> Vec<[f32; 3]> {
    let mut probe = Runtime::with_text(
        (words.to_owned(), style, ink),
        |(words, style, ink): &(String, rune::TextStyle, Color), _| row().child(text(words.clone()).key("probe").font(*style).color(*ink).no_wrap()),
        (1400.0, 100.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    probe.frame(0.0);
    let r = probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect;
    glyphs_over(&probe.instances, r)
}

/// The words at `key` drawn as Electron draws them: `size` in `face` (Figtree, or the mono face) and `ink`.
fn drawn_as(rt: &Strip, key: &str, size: f32, mono: bool, ink: Color, smoothing: rune::FontSmoothing) {
    let e = keyed(rt, key);
    let words = e.text.clone().unwrap_or_else(|| panic!("{key} has no words"));
    let body = crate::look::controls::Look::new(true).ty.body;
    let style = if mono { rune::TextStyle { size, ..body.mono() } } else { rune::TextStyle { size, ..body } };
    let drawn = glyphs_over(&rt.instances, e.rect);
    let electron = painted_as(&words, style, ink, smoothing);
    let alike = drawn.len() == electron.len() && drawn.iter().zip(&electron).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01));
    assert!(alike, "{key} ({smoothing:?}): painted {drawn:?} against Electron's {electron:?}");
    if let Some(c) = e.text_color {
        same(c, ink, &format!("{key}'s ink"));
    }
}

// ---- Electron renderer/a-tune-names-its-setups.test.tsx ---------------------------------------------------------

// case: offers the kept setup’s words with its two choices side by side, the words folded beneath
#[test]
fn offers_the_kept_setups_words_with_its_two_choices_side_by_side_the_words_folded_beneath() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut rt = strip_of(&store, tune("opencode", "opencode/example-free", edit("Check your work."), edit("Name your assumptions."), CompareSlotId::B), rune::FontSmoothing::default());
    let shown = words(&rt);
    assert!(shown.contains("The setup you kept uses different instructions from Wren’s own."), "{shown}");
    // The two choices sit in their own group, side by side, and the words fold out beneath them.
    let actions = keyed(&rt, "tune-actions");
    let (use_btn, not_now) = (keyed(&rt, "tune-use-instructions"), keyed(&rt, "tune-not-now"));
    assert_eq!(use_btn.label.as_deref(), Some("Use these instructions for Wren"));
    assert_eq!(not_now.label.as_deref(), Some("Not now"));
    for b in [&use_btn, &not_now] {
        assert!(b.rect[0] >= actions.rect[0] - 0.5 && b.rect[0] + b.rect[2] <= actions.rect[0] + actions.rect[2] + 0.5, "{:?} is in the group", b.label);
    }
    near(use_btn.rect[1], not_now.rect[1], "side by side");
    let review = keyed(&rt, "tune-review");
    assert!(review.rect[1] >= not_now.rect[1] + not_now.rect[3], "the words fold out beneath the choices");
    assert_eq!(label(&rt, "tune-review-summary"), "Review the instructions");
    // Folded until asked for; open, the kept setup's words as written.
    assert!(keyed_opt(&rt, "tune-review-words").is_none(), "folded at first");
    click(&mut rt, "tune-review-summary");
    let opened = keyed(&rt, "tune-review-words");
    assert!(words(&rt).contains("Check your work."), "{}", words(&rt));
    assert!(opened.rect[1] > keyed(&rt, "tune-review-summary").rect[1]);
    assert_eq!(saved_words(&store), "Be concise.", "reading the words saves nothing");
}

// ---- Electron renderer/tuning-never-applies-instructions-by-itself.test.tsx -------------------------------------

// case: never applies instructions on render or Not now; only the explicit button calls the save path
#[test]
fn never_applies_instructions_on_render_or_not_now_only_the_explicit_button_calls_the_save_path() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let cmp = tune("opencode", "opencode/example-free", edit("Check your work."), edit("Name the assumptions behind each conclusion."), CompareSlotId::B);
    let mut rt = strip_of(&store, cmp.clone(), rune::FontSmoothing::default());
    assert_eq!(saved_words(&store), "Be concise.", "drawing saves nothing");
    click(&mut rt, "tune-not-now");
    assert_eq!(saved_words(&store), "Be concise.", "Not now saves nothing");
    assert!(keyed_opt(&rt, "tune-use-instructions").is_none(), "Not now puts the offer away");
    // A fresh strip: Use saves the kept draft's words, and says when they take effect.
    let mut rt = strip_of(&store, cmp, rune::FontSmoothing::default());
    click(&mut rt, "tune-use-instructions");
    assert_eq!(saved_words(&store), "Check your work.");
    let shown = words(&rt);
    assert!(shown.contains("These instructions take effect from the next turn. You can edit them in Edit teammate."), "{shown}");
    assert!(keyed_opt(&rt, "tune-use-instructions").is_none(), "the offer gives way to what happened");
}

/// KeptInstructions.tsx:170-182: a press acts only on the words still offered, over the teammate's words still as
/// they were drawn. Words Combine both edits brought back, or newer words saved for the teammate, between the frame
/// and the press stop it; the next frame offers what is true then.
#[test]
fn use_these_instructions_never_writes_words_that_went_stale_before_the_next_frame() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let cmp = tune("opencode", "opencode/example-free", edit("Check your work."), edit("Name the assumptions behind each conclusion."), CompareSlotId::B);
    // Newer words saved in Edit teammate after the strip was drawn.
    let mut rt = strip_of(&store, cmp.clone(), rune::FontSmoothing::default());
    let go = press(&rt, "tune-use-instructions");
    let team = locust_core::people::team(&store).unwrap();
    let mut entry = team["teammates"][0].clone();
    entry["instructions"] = serde_json::json!("Be concise. Quote the file.");
    locust_core::people::save_teammate_id(&store, entry).unwrap();
    go(&mut rt);
    rt.frame(1.0 / 60.0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty() {
        rt.update_if(|s,_| poll_kept_sources_test(s));
        assert!(std::time::Instant::now() < deadline, "the actual stale press answered");
        std::thread::yield_now();
    }
    assert_eq!(saved_words(&store), "Be concise. Quote the file.", "the newer words stand");
    assert!(rt.state.compare.kept_offer.problem.is_none());
    // Combined words that came back after the strip was drawn: the old press does not save the kept words over them.
    let (_dir2, store) = wren("opencode", "opencode/example-free");
    let mut rt = strip_of(&store, cmp, rune::FontSmoothing::default());
    let go = press(&rt, "tune-use-instructions");
    rt.update(|s, _| {
        s.compare.tune_combine_compare_id = Some("cmp_tune".into());
        s.compare.tune_combine_instructions = Some("Be concise. Check your work. Name the assumption.".into());
        s.compare.tune_combine_note = Some("Both edits.".into());
    });
    go(&mut rt);
    rt.frame(1.0 / 60.0);
    assert_eq!(saved_words(&store), "Be concise.", "nothing drawn before the words came back is saved");
    settle(&mut rt);
    assert_eq!(label(&rt, "tune-use-instructions"), "Use the combined instructions for Wren");
    click(&mut rt, "tune-use-instructions");
    assert_eq!(saved_words(&store), "Be concise. Check your work. Name the assumption.");
}

// ---- Electron renderer/a-tune-can-give-a-claude-teammate-a-skill.test.tsx ---------------------------------------

// case: is offered with Use this skill for the teammate, its words to review, and used only when pressed
#[test]
fn is_offered_with_use_this_skill_for_the_teammate_its_words_to_review_and_used_only_when_pressed() {
    let (_dir, store) = wren("claude", "claude-haiku-5-5");
    let mut rt = strip_of(&store, skill_tune("claude", "claude-haiku-5-5", CompareSlotId::C), rune::FontSmoothing::default());
    let shown = words(&rt);
    assert!(shown.contains("The setup you kept adds a skill, check-the-cause."), "{shown}");
    assert_eq!(label(&rt, "tune-use-skill"), "Use this skill for Wren");
    assert_eq!(label(&rt, "tune-skill-review-summary"), "Review the skill");
    // Its instructions are Wren's own, so only the skill is offered; and a skill is added, not combined.
    assert!(keyed_opt(&rt, "tune-use-instructions").is_none());
    assert!(keyed_opt(&rt, "tune-combine-edits").is_none());
    click(&mut rt, "tune-skill-review-summary");
    assert!(words(&rt).contains("When to use it: Use when explaining why something failed: name the evidence before the cause."), "{}", words(&rt));
    assert!(locust_core::teammate_skills::list(&store, Some("tm_wren")).is_empty(), "nothing is kept before the press");
    click(&mut rt, "tune-use-skill");
    let kept = locust_core::teammate_skills::list(&store, Some("tm_wren"));
    assert_eq!(kept.len(), 1, "used once");
    assert_eq!((kept[0].name.as_str(), kept[0].compare_id.as_deref()), ("check-the-cause", Some("cmp_tune")));
    assert!(words(&rt).contains("Wren has this skill from the next turn. You can remove it in Edit teammate."), "{}", words(&rt));
    assert!(keyed_opt(&rt, "tune-use-skill").is_none());
}

// case: with How it works kept, offers the other setup’s skill beside the kept instructions
#[test]
fn with_how_it_works_kept_offers_the_other_setups_skill_beside_the_kept_instructions() {
    let (_dir, store) = wren("claude", "claude-haiku-5-5");
    let mut rt = strip_of(&store, skill_tune("claude", "claude-haiku-5-5", CompareSlotId::B), rune::FontSmoothing::default());
    assert_eq!(label(&rt, "tune-use-instructions"), "Use these instructions for Wren");
    let shown = words(&rt);
    assert!(shown.contains("What it knows added a skill, check-the-cause, which can go beside the setup you kept."), "{shown}");
    // Each offer has its own Not now (KeptInstructions.tsx:185, 214): putting the words away leaves the skill.
    click(&mut rt, "tune-not-now");
    assert!(keyed_opt(&rt, "tune-use-instructions").is_none());
    assert_eq!(label(&rt, "tune-use-skill"), "Use this skill for Wren");
    click(&mut rt, "tune-use-skill");
    let kept = locust_core::teammate_skills::list(&store, Some("tm_wren"));
    assert_eq!(kept.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["check-the-cause"], "the other setup's skill");
    assert_eq!(saved_words(&store), "Be concise.", "the skill's press leaves the words");
    // And the skill's own Not now puts only the skill away, keeping nothing.
    let (_dir2, store) = wren("claude", "claude-haiku-5-5");
    let mut rt = strip_of(&store, skill_tune("claude", "claude-haiku-5-5", CompareSlotId::B), rune::FontSmoothing::default());
    click(&mut rt, "tune-skill-not-now");
    assert!(keyed_opt(&rt, "tune-use-skill").is_none(), "the skill's offer is put away");
    assert_eq!(label(&rt, "tune-use-instructions"), "Use these instructions for Wren", "the words' offer stays");
    assert!(locust_core::teammate_skills::list(&store, Some("tm_wren")).is_empty(), "Not now keeps nothing");
}

// case: is not offered once used from this tune, when Current was kept, or for a teammate off Claude Code
#[test]
fn is_not_offered_once_used_from_this_tune_when_current_was_kept_or_for_a_teammate_off_claude_code() {
    let offered = |runtime: &str, model: &str, kept: CompareSlotId, used_from: Option<&str>| {
        let (dir, store) = wren(runtime, model);
        if let Some(compare_id) = used_from {
            locust_core::teammate_skills::add(&store, "tm_wren", &check_the_cause(), Some(compare_id)).unwrap();
        }
        let rt = strip_of(&store, skill_tune(runtime, model, kept), rune::FontSmoothing::default());
        let shown = (keyed_opt(&rt, "tune-use-skill").is_some(), words(&rt));
        drop(dir);
        shown
    };
    assert!(!offered("claude", "claude-haiku-5-5", CompareSlotId::C, Some("cmp_tune")).0, "used from this tune");
    assert!(!offered("claude", "claude-haiku-5-5", CompareSlotId::A, None).0, "Current was kept");
    assert!(!offered("gemini", "account-default", CompareSlotId::C, None).0, "an agent that takes no skill");
    assert!(offered("codex", "gpt-6", CompareSlotId::C, None).0, "Codex takes a skill");
    // Kept from another tune under the same name: offered, saying it replaces that one.
    let (shown, said) = offered("claude", "claude-haiku-5-5", CompareSlotId::C, Some("cmp_earlier"));
    assert!(shown);
    assert!(said.contains("The setup you kept adds a skill, check-the-cause. It replaces the skill of that name Wren has."), "{said}");
}

// ---- Electron renderer/combining-a-tunes-two-edits.test.tsx -----------------------------------------------------

fn combine_tune(kept: CompareSlotId, knows: &str) -> Compare {
    tune("opencode", "opencode/example-free", edit("Be concise. Check your work before you finish."), edit(knows), kept)
}

const KNOWS: &str = "Be concise. Name the assumption behind each conclusion.";

// case: is offered beside Note what this tune showed when there are two edits to combine, and runs only when pressed
#[test]
fn is_offered_beside_note_what_this_tune_showed_when_there_are_two_edits_to_combine_and_runs_only_when_pressed() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut rt = strip_of(&store, combine_tune(CompareSlotId::B, KNOWS), rune::FontSmoothing::default());
    let (note, combine) = (keyed(&rt, "tune-note-lesson"), keyed(&rt, "tune-combine-edits"));
    assert_eq!(note.label.as_deref(), Some("Note what this tune showed"));
    assert_eq!(combine.label.as_deref(), Some("Combine both edits"));
    near(note.rect[1], combine.rect[1], "on the note's line");
    assert!(combine.rect[0] > note.rect[0], "beside it");
    assert!(rt.state.compare.tune_combine_compare_id.is_none() && rt.state.compare.tune_combine_mission_id.is_none(), "nothing runs on render");
    click(&mut rt, "tune-combine-edits");
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    // The press asked for the side turn; this teammate's account is not the tune's, so it refused before any agent.
    assert_eq!(rt.state.compare.tune_combine_compare_id.as_deref(), Some("cmp_tune"));
    assert!(rt.state.compare.tune_combine_mission_id.is_none(), "nothing was started");
    let said = keyed(&rt, "tune-combine-message");
    assert_eq!(said.text.as_deref(), Some("This teammate’s model or account changed since the tune. Nothing was started."));
    assert!(rt.state.compare.tune_note_compare_id.is_none(), "Combine starts only itself");
}

// case: is not offered when Current was kept or there is no second edit
#[test]
fn is_not_offered_when_current_was_kept_or_there_is_no_second_edit() {
    for (kept, knows, why) in [
        (CompareSlotId::A, KNOWS, "Current was kept"),
        (CompareSlotId::B, "Be concise. Check your work before you finish.", "the other edit is the kept one"),
        (CompareSlotId::B, "Be concise.", "the other edit changed nothing"),
    ] {
        let (_dir, store) = wren("opencode", "opencode/example-free");
        let rt = strip_of(&store, combine_tune(kept, knows), rune::FontSmoothing::default());
        assert!(keyed_opt(&rt, "tune-combine-edits").is_none(), "{why}");
        assert!(keyed_opt(&rt, "tune-note-lesson").is_some(), "{why}: Note what this tune showed stays");
    }
}

/// KeptInstructions.tsx:95, 127-128, 239, 290: one side turn at a time on the teammate's route. While either runs,
/// Note and Combine say so and hold, and a press drawn before it started does nothing when it lands.
#[test]
fn while_a_side_turn_runs_note_and_combine_hold_even_for_a_press_drawn_before_it_began() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut rt = strip_of(&store, combine_tune(CompareSlotId::B, KNOWS), rune::FontSmoothing::default());
    let (combine, note) = (press(&rt, "tune-combine-edits"), press(&rt, "tune-note-lesson"));
    rt.update(|s, _| s.compare.tune_note_mission_id = Some("m_noting".into()));
    combine(&mut rt);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.compare.tune_combine_compare_id.is_none() && rt.state.compare.tune_combine_error.is_none(), "Combine waits for the note");
    note(&mut rt);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.compare.tune_note_compare_id.is_none() && rt.state.compare.tune_note_error.is_none(), "one note at a time");
    settle(&mut rt);
    assert_eq!(label(&rt, "tune-note-lesson"), "Noting what this tune showed…");
    assert!(!keyed(&rt, "tune-note-lesson").focusable && !keyed(&rt, "tune-combine-edits").focusable, "both held");
    rt.update(|s, _| {
        s.compare.tune_note_mission_id = None;
        s.compare.tune_combine_mission_id = Some("m_combining".into());
    });
    settle(&mut rt);
    assert_eq!(label(&rt, "tune-combine-edits"), "Combining the two edits…");
    assert_eq!(label(&rt, "tune-note-lesson"), "Note what this tune showed");
    assert!(!keyed(&rt, "tune-note-lesson").focusable, "the note waits for the combine");
}

// ---- Electron renderer/noting-what-a-tune-showed-is-explicit.test.tsx -------------------------------------------

fn noting_tune() -> Compare {
    tune("opencode", "opencode/example-free", edit("Check your work."), edit("Name the assumptions behind each conclusion."), CompareSlotId::B)
}

// case: runs nothing before Note what this tune showed is pressed, whether or not the person used the instructions
#[test]
fn runs_nothing_before_note_what_this_tune_showed_is_pressed_whether_or_not_the_person_used_the_instructions() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut rt = strip_of(&store, noting_tune(), rune::FontSmoothing::default());
    assert_eq!(label(&rt, "tune-note-lesson"), "Note what this tune showed");
    let model = locust_core::teammate_tooltip::route_model_name("opencode", "opencode/example-free");
    assert_eq!(keyed(&rt, "tune-cost").text, Some(format!("One side turn on {model} — free.")));
    // A paid model counts against the plan (shared/tune.ts:75-76).
    let (_paid_dir, paid) = wren("codex", "gpt-6-luna");
    let paid_rt = strip_of(&paid, tune("codex", "gpt-6-luna", edit("Check your work."), edit("Name the assumptions."), CompareSlotId::B), rune::FontSmoothing::default());
    let model = locust_core::teammate_tooltip::route_model_name("codex", "gpt-6-luna");
    assert_eq!(keyed(&paid_rt, "tune-cost").text, Some(format!("One side turn on {model} — counts against your plan.")));
    // After the kept words are used, Note what this tune showed is still offered, and still runs nothing.
    click(&mut rt, "tune-use-instructions");
    assert_eq!(saved_words(&store), "Check your work.");
    assert_eq!(label(&rt, "tune-note-lesson"), "Note what this tune showed");
    assert!(rt.state.compare.tune_note_compare_id.is_none() && rt.state.compare.tune_note_mission_id.is_none(), "nothing runs before the press");
    click(&mut rt, "tune-note-lesson");
    // The press asked for the side turn; the kept run has no finished record here, so it refused before any agent. The
    // record is read in the worker: this strip can be open in a conversation whose runs were never on this screen.
    rt.update(|s, _| await_admissions(s));
    settle(&mut rt);
    assert_eq!(rt.state.compare.tune_note_compare_id.as_deref(), Some("cmp_tune"));
    assert!(rt.state.compare.tune_note_mission_id.is_none());
    assert_eq!(keyed(&rt, "tune-note-message").text.as_deref(), Some("Wait for the kept run to finish first. Nothing was started."));
}

/// One finished run on disk: a step that changed `file`, when one is named, then its answer.
pub(super) fn finished_run(store: &locust_core::store::Store, id: &str, answer: &str, file: Option<&str>) {
    use serde_json::json;
    let mut rows = vec![json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": {
        "missionId": id, "runtime": "opencode", "model": "opencode/example-free", "prompt": "Explain it.", "cwd": "/work/app",
        "createdAt": "2026-10-20T12:00:00.000Z"
    }})];
    let mut event = |kind: &str, payload: serde_json::Value| {
        let sequence = rows.len();
        rows.push(json!({"schemaVersion": 27, "recordType": "mission.event", "event": {
            "sequence": sequence, "occurredAt": format!("2026-10-20T12:00:0{sequence}.000Z"), "type": kind, "payload": payload
        }}));
    };
    if let Some(file) = file {
        let patch = json!({"text": format!("diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n@@ -1 +1,2 @@\n-before\n+after\n+more\n"),
            "added": 2, "removed": 1, "truncated": false});
        event("tool.completed", json!({"itemId": "t1", "toolKind": "file_change", "name": "Write", "command": file, "phase": "completed", "patch": patch}));
    }
    event("message.delta", json!({"itemId": "a1", "text": answer, "operation": "replace", "final": true}));
    event("run.completed", json!({}));
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{id}.jsonl")), rows.iter().map(|row| format!("{row}\n")).collect::<String>()).unwrap();
}

// The kept conversation opened from the sidebar, or after a restart: nothing of the comparison is on screen, and Keep has
// removed the copies. The note is written from what each run recorded (main/index.ts:5637-5660).
#[test]
fn the_note_reads_each_runs_answer_and_changes_from_its_own_record() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut cmp = noting_tune();
    cmp.kept.as_mut().unwrap().brought = Some(vec!["src/b.rs".into(), "notes.md".into()]);
    finished_run(&store, "m_0", "The first answer.", None);
    finished_run(&store, "m_1", "The kept answer.", Some("src/b.rs"));
    let setups = tune_note_setups(&store, &cmp, &[]).unwrap();
    assert_eq!(setups.iter().map(|setup| setup.answer.as_str()).collect::<Vec<_>>(), ["The first answer.", "The kept answer.", ""]);
    assert_eq!(setups[0].changes.as_deref(), Some("no file changes"));
    assert_eq!(setups[1].changes.as_deref(), Some("src/b.rs (+2 -1), notes.md"), "its patch, then what else Keep brought in");
    assert!(setups[2].changes.as_deref().is_some_and(|said| said.contains("not known")), "a record that is not there is not called unchanged");
}

#[test]
fn a_teammate_with_twenty_skills_is_told_why_another_is_not_kept() {
    let (_dir, store) = wren("claude", "claude-sonnet-5");
    for i in 0..locust_core::teammate_skills::MAX_SKILLS_PER_TEAMMATE {
        let skill = locust_core::tune::TuneSkill { name: format!("skill-{i}"), ..check_the_cause() };
        locust_core::teammate_skills::add(&store, "tm_wren", &skill, None).unwrap();
    }
    let refused = use_tune_skill(&store, "tm_wren", "cmp_tune", &check_the_cause()).unwrap_err();
    assert_eq!(refused, "A teammate keeps at most 20 skills. Remove one in Edit teammate first.");
}

// case: shows the lesson as When … do … with Remove in the kept strip and in Edit teammate
#[test]
fn shows_the_lesson_as_when_do_with_remove_in_the_kept_strip() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let lesson = locust_core::tune::TuneLessonDraft {
        when: "explaining a cause".into(),
        r#do: "check assumptions before concluding".into(),
        because: "How it works checked its assumptions and was kept".into(),
        confidence: locust_core::tune::TuneLessonConfidence::Low,
    };
    locust_core::tune_lesson_store::add(&store, locust_core::tune_lesson_store::NewTuneLesson { teammate_id: "tm_wren", compare_id: "cmp_tune", lesson: &lesson }).unwrap();
    let mut rt = strip_of(&store, noting_tune(), rune::FontSmoothing::default());
    assert_eq!(keyed(&rt, "tune-saved-lesson").text.as_deref(), Some("When explaining a cause, check assumptions before concluding."));
    assert_eq!(label(&rt, "tune-lesson-remove"), "Remove");
    // The lesson stands where the note row was.
    assert!(keyed_opt(&rt, "tune-note-lesson").is_none());
    click(&mut rt, "tune-lesson-remove");
    assert!(locust_core::tune_lesson_store::list(&store, Some("tm_wren")).is_empty(), "removed");
    assert!(keyed_opt(&rt, "tune-saved-lesson").is_none());
    assert_eq!(label(&rt, "tune-note-lesson"), "Note what this tune showed", "the note row comes back");
}

// ---- shell.css at 3f8b2e0b2 -------------------------------------------------------------------------------------

/// `.lc-tuneoffer` (shell.css:25062): a wrapping row padded 6/16, 4 between lines and 6 across, a hairline under it
/// and no fill; its sentences in `--lc-text-control` secondary (`.lc-tuneoffer__say`, :25063, `flex: 1 1 320px`).
#[test]
fn the_strip_is_a_wrapping_row_padded_6_16_with_a_hairline_under_it_and_no_fill() {
    let [top, right, bottom, left] = sides(&css(".lc-tuneoffer", "padding"));
    let [row_gap, col_gap, ..] = sides(&css(".lc-tuneoffer", "gap"));
    let (rule_w, rule_c) = line(&css(".lc-tuneoffer", "border-bottom"));
    assert_eq!(css(".lc-tuneoffer", "flex-wrap"), "wrap");
    let size = length(&css(".lc-tuneoffer", "font-size"));
    let ink = colour(&css(".lc-tuneoffer", "color"));
    let basis: f32 = css(".lc-tuneoffer__say", "flex").split_whitespace().nth(2).map(length).unwrap();
    for smoothing in SMOOTHINGS {
        let (_dir, store) = wren("opencode", "opencode/example-free");
        let rt = strip_of(&store, noting_tune(), smoothing);
        let strip = keyed(&rt, "compare-kept-tune");
        assert!(strip.fill.a < 1e-4, "no fill: {:?}", strip.fill);
        same(strip.border, rule_c, "the hairline");
        near(strip.border_width, rule_w, "the hairline's width");
        let say = keyed(&rt, "tune-offer-say");
        near(say.rect[0] - strip.rect[0], left, "left padding");
        // The line is as tall as its buttons, and the sentence sits in its middle (`align-items: center`).
        let actions = keyed(&rt, "tune-actions");
        near(actions.rect[1] - strip.rect[1], top, "top padding");
        near(say.rect[1] + say.rect[3] / 2.0, actions.rect[1] + actions.rect[3] / 2.0, "centred on the line");
        assert!(say.rect[2] >= basis - 0.5, "the sentence takes at least its 320");
        near(actions.rect[0] - (say.rect[0] + say.rect[2]), col_gap, "6 across");
        near(strip.rect[0] + strip.rect[2] - (actions.rect[0] + actions.rect[2]), right, "right padding");
        let review = keyed(&rt, "tune-review");
        near(review.rect[1] - (actions.rect[1] + actions.rect[3]), row_gap, "4 between lines");
        let note_row = keyed(&rt, "tune-note-row");
        near(strip.rect[1] + strip.rect[3] - rule_w - (note_row.rect[1] + note_row.rect[3]), bottom, "bottom padding");
        drawn_as(&rt, "tune-offer-say-words", size, false, ink, smoothing);
    }
}

/// `.lc-ghostbutton` (shell.css:11272-11289): 32 high, padded 0/15, `--lc-radius-control`, the strong edge, nothing
/// behind it, 14 secondary; under the pointer the strong wash and the hover edge. `.lc-tuneoffer__actions` (:25064)
/// keeps a pair 4 apart.
#[test]
fn every_choice_is_a_ghost_button_32_high_padded_15_with_the_strong_edge_and_the_hover_edge_under_the_pointer() {
    let h = length(&css(".lc-ghostbutton", "height"));
    let [_, px, ..] = sides(&css(".lc-ghostbutton", "padding"));
    let radius = length(&css(".lc-ghostbutton", "border-radius"));
    let (edge_w, edge) = line(&css(".lc-ghostbutton", "border"));
    assert_eq!(css(".lc-ghostbutton", "background"), "transparent");
    let size = length(&css(".lc-ghostbutton", "font-size"));
    let ink = colour(&css(".lc-ghostbutton", "color"));
    let wash = colour(&css(".lc-ghostbutton:hover", "background"));
    let hover_edge = colour(&css(".lc-ghostbutton:hover", "border-color"));
    let pair_gap = length(&css(".lc-tuneoffer__actions", "gap"));
    for smoothing in SMOOTHINGS {
        let (_dir, store) = wren("opencode", "opencode/example-free");
        let mut rt = strip_of(&store, combine_tune(CompareSlotId::B, KNOWS), smoothing);
        for key in ["tune-use-instructions", "tune-not-now", "tune-note-lesson", "tune-combine-edits"] {
            let b = keyed(&rt, key);
            near(b.rect[3], h, &format!("{key}'s height"));
            near(b.radius, radius, &format!("{key}'s corners"));
            same(b.border, edge, &format!("{key}'s edge"));
            near(b.border_width, edge_w, &format!("{key}'s edge width"));
            assert!(b.fill.a < 1e-4, "{key} sits on nothing");
            let words = rt.elements().into_iter().find(|e| !e.exiting && e.parent.is_some_and(|p| rt.elements()[p].key.as_deref() == Some(key)) && e.text.is_some()).unwrap();
            near(words.rect[0] - b.rect[0], px + edge_w, &format!("{key}'s padding"));
            let drawn = glyphs_over(&rt.instances, words.rect);
            let body = crate::look::controls::Look::new(true).ty.body;
            let electron = painted_as(words.text.as_deref().unwrap(), rune::TextStyle { size, ..body }, ink, smoothing);
            assert!(drawn.len() == electron.len() && drawn.iter().zip(&electron).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01)), "{key} ({smoothing:?})");
        }
        let (a, b) = (keyed(&rt, "tune-use-instructions"), keyed(&rt, "tune-not-now"));
        near(b.rect[0] - (a.rect[0] + a.rect[2]), pair_gap, "the pair's gap");
        let [x, y, w, hh] = b.rect;
        rt.pointer_move(x + w / 2.0, y + hh / 2.0);
        settle(&mut rt);
        let b = keyed(&rt, "tune-not-now");
        assert!(b.hover > 0.99, "under the pointer");
        same(b.border, hover_edge, "the hover edge");
        // The instance the button's own fill draws in, premultiplied.
        let want = [wash.r * wash.a, wash.g * wash.a, wash.b * wash.a, wash.a];
        let hovered = rt.instances.iter().any(|i| (0..4).all(|k| (i.rect[k] - b.rect[k]).abs() < 0.75) && (0..4).all(|k| (i.fill[k] - want[k]).abs() < 2e-3));
        assert!(hovered, "the strong wash under the pointer");
    }
}

/// `.lc-tuneoffer__cost` (:25070): 13 muted, `flex: 1 1 280px`, on the note's line; `.lc-tuneoffer__review` (:25065-25067):
/// the summary in 13 muted, and open, the words in the mono face, primary, padded 6 in a hairline box with the
/// control radius on the raised fill, 4 under the summary; empty words read "No standing instructions.".
#[test]
fn the_cost_reads_13_muted_and_the_folded_words_open_in_a_mono_box_on_the_raised_fill() {
    let cost_size = length(&css(".lc-tuneoffer__cost", "font-size"));
    let cost_ink = colour(&css(".lc-tuneoffer__cost", "color"));
    let summary_size = length(&css(".lc-tuneoffer__review", "font-size"));
    let summary_ink = colour(&css(".lc-tuneoffer__review", "color"));
    let [margin_top, ..] = sides(&css(".lc-tuneoffer__review pre", "margin"));
    let [pad, ..] = sides(&css(".lc-tuneoffer__review pre", "padding"));
    let (box_w, box_c) = line(&css(".lc-tuneoffer__review pre", "border"));
    let box_r = length(&css(".lc-tuneoffer__review pre", "border-radius"));
    let box_fill = colour(&css(".lc-tuneoffer__review pre", "background"));
    let box_ink = colour(&css(".lc-tuneoffer__review pre", "color"));
    assert_eq!(css(".lc-tuneoffer__review pre", "font-family"), "var(--lc-font-mono)");
    let note_message_ink = colour(&css(".lc-tuneoffer__note", "color"));
    for smoothing in SMOOTHINGS {
        let (_dir, store) = wren("opencode", "opencode/example-free");
        let mut rt = strip_of(&store, tune("opencode", "opencode/example-free", edit(""), edit("Name the assumptions."), CompareSlotId::B), smoothing);
        drawn_as(&rt, "tune-cost", cost_size, false, cost_ink, smoothing);
        let summary = keyed(&rt, "tune-review-summary");
        let summary_words = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Review the instructions")).unwrap();
        let drawn = glyphs_over(&rt.instances, summary_words.rect);
        let body = crate::look::controls::Look::new(true).ty.body;
        let electron = painted_as("Review the instructions", rune::TextStyle { size: summary_size, ..body }, summary_ink, smoothing);
        assert!(drawn.len() == electron.len() && drawn.iter().zip(&electron).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01)), "the summary ({smoothing:?})");
        click(&mut rt, "tune-review-summary");
        let open = keyed(&rt, "tune-review-words");
        near(open.rect[1] - (summary.rect[1] + summary.rect[3]), margin_top, "4 under the summary");
        same(open.border, box_c, "the box's hairline");
        near(open.border_width, box_w, "the hairline's width");
        near(open.radius, box_r, "the box's corners");
        same(open.fill, box_fill, "the raised fill");
        let empty = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("No standing instructions.")).expect("empty words say so");
        near(empty.rect[0] - open.rect[0], pad + box_w, "padded 6");
        let drawn = glyphs_over(&rt.instances, empty.rect);
        let electron = painted_as("No standing instructions.", rune::TextStyle { size: summary_size, ..body.mono() }, box_ink, smoothing);
        assert!(drawn.len() == electron.len() && drawn.iter().zip(&electron).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01)), "the words in mono ({smoothing:?})");
        // A side turn's one line of its own, in the review's 13 muted.
        click(&mut rt, "tune-note-lesson");
        rt.update(|s, _| await_admissions(s));
        settle(&mut rt);
        drawn_as(&rt, "tune-note-message", summary_size, false, note_message_ink, smoothing);
        let row = keyed(&rt, "tune-note-row");
        near(keyed(&rt, "tune-note-message").rect[2], row.rect[2], "a line of its own");
    }
}

/// KeptInstructions.tsx:305-309 with `.lc-tone-red` (shell.css:19023): a refusal is one red line at the end of the
/// strip, said at once, in Electron's words.
#[test]
fn a_refused_use_is_one_red_line_at_the_end_in_electrons_words() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut rt = strip_of(&store, noting_tune(), rune::FontSmoothing::default());
    // The teammate is gone between the frame and the press.
    store.save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": [], "missionOwners": {}, "settings": {}})).unwrap();
    rt.update(|s, _| s.compare.kept_offer = KeptOfferState { for_key: "cmp_tune:b".into(), ..Default::default() });
    let res = use_tune_instructions(&mut rt.state, "tm_wren", "Check your work.");
    assert_eq!(res, Err("That teammate is no longer available. Nothing was changed.".to_owned()));
    rt.state.data = None;
    assert_eq!(use_tune_instructions(&mut rt.state, "tm_wren", "x"), Err("Locust is not ready. The teammate is unchanged.".to_owned()));
    // Drawn: a red line after the note row.
    let (_dir2, store) = wren("opencode", "opencode/example-free");
    let mut rt = strip_of(&store, noting_tune(), rune::FontSmoothing::default());
    rt.update(|s, _| s.compare.kept_offer = KeptOfferState { for_key: "cmp_tune:b".into(), problem: Some("The instructions could not be saved. The teammate is unchanged.".into()), ..Default::default() });
    settle(&mut rt);
    let red = keyed(&rt, "tune-problem");
    assert_eq!(red.role, "alert");
    same(red.text_color.unwrap(), colour(&css(".lc-tone-red.lc-tone-red", "color")), "the red text");
    assert!(red.rect[1] >= keyed(&rt, "tune-note-row").rect[1], "at the end");
}

/// App.tsx:10517–10533 and compareRows.ts:42–45: any turn in the shown
/// conversation may lead to the band, between the recap and the scroll pane.
#[test]
fn the_kept_instructions_are_mounted_for_the_shown_conversation_not_the_active_compare() {
    let (_dir, store) = wren("claude", "sonnet");
    let cmp = tune("claude", "sonnet", edit("Check your work."), edit("Name assumptions."), CompareSlotId::B);
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.data = Some(store.clone());
    s.compare.compares = vec![cmp];
    s.compare.active_id = Some("cmp_tune".into());
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.turn_metas.push(ledger::Metadata { mission_id: "m_1".into(), ..Default::default() });
    poll_kept_sources_test(&mut s);
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0), fonts(rune::FontSmoothing::default()));
    settle(&mut rt);
    let [_, banner_y, _, banner_h] = keyed(&rt, "thread-kept-tune").rect;
    let [band_x, band_y, band_w, band_h] = keyed(&rt, "thread-kept-instructions").rect;
    let [pane_x, pane_y, pane_w, _] = keyed(&rt, "messages").rect;
    assert!(banner_y + banner_h <= band_y + 0.6, "the recap comes before the band");
    assert!(band_y + band_h <= pane_y + 0.6, "the band is not a scroll row");
    near(band_x, pane_x, "the band goes across the workroom");
    near(band_w, pane_w, "the band goes across the workroom");
    assert_eq!(label(&rt, "tune-use-instructions"), "Use these instructions for Wren");

    // The stale pointer must not write even before the next frame has unmounted
    // the band. Keep the comparison cached and associated with the old turn.
    let late_use = press(&rt, "tune-use-instructions");
    rt.state.ledger.as_mut().unwrap().conversation.conversation_id = Some("other_conversation".into());
    late_use(&mut rt);
    // Rune queues Press at pointer-up. Deliver it before reading the disk,
    // while the new conversation still contains the same tune member.
    rt.frame(1.0 / 60.0);
    assert_eq!(saved_words(&store), "Be concise.", "the previous conversation cannot use this offer");
    assert_eq!(label(&rt, "tune-use-instructions"), "Use these instructions for Wren",
        "the new conversation still belongs to the same tune");
    click(&mut rt, "tune-use-instructions");
    assert_eq!(saved_words(&store), "Check your work.", "the newly drawn offer takes a real press");
    rt.update(|s, _| {
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.tip = "other_conversation".into();
        pane.snapshot.turn_metas.clear();
        poll_kept_sources_test(s);
    });
    settle(&mut rt);
    assert!(keyed_opt(&rt, "thread-kept-instructions").is_none(), "the previously open comparison does not mount this band");
    assert!(keyed_opt(&rt, "tune-use-instructions").is_none());
}

/// KeptInstructions.tsx:193–196; shell.css:24–29,25065–25067; tokens.css:545,570.
#[test]
fn kept_review_uses_electrons_inherited_leading_for_summary_and_each_mono_line() {
    let leading: f32 = crate::look::tokens(true).raw(var(&css("body", "line-height")).unwrap()).parse().unwrap();
    let size = length(&css(".lc-tuneoffer__review", "font-size"));
    let (_dir, store) = wren("claude", "sonnet");
    let kept = "Check the first turn.\nThen compare its answer.";
    let cmp = tune("claude", "sonnet", edit(kept), edit("Name assumptions."), CompareSlotId::B);
    let mut rt = strip_of(&store, cmp, rune::FontSmoothing::default());
    let summary = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Review the instructions")).unwrap();
    near(summary.rect[3], size * leading, "the disclosure's line");
    click(&mut rt, "tune-review-summary");
    let lines = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(kept)).unwrap();
    near(lines.rect[3], 2.0 * size * leading, "the review's two preserved lines");
}

/// Composer.tsx:1692–1719, routeName.ts:273–284 at 3f8b2e0b2: a concrete
/// recorded model and the route it used agree, with or without a draft.
#[test]
fn the_kept_conversation_composer_keeps_its_recorded_model_when_you_type() {
    let (_dir, store) = wren("claude", "claude-sonnet-4");
    let mut s = State::default();
    crate::scenes::thread_end_scene(&mut s);
    s.browser.initialized = true;
    s.demo = false;
    s.settings_panel.settings.metal = "off".into();
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.data = Some(store);
    let mut cmp = tune("claude", "claude-sonnet-4", edit("Check tests first."), edit("Cite edge cases."), CompareSlotId::B);
    cmp.slots[1].mission_ids = vec!["synthetic-ledger".into()];
    s.compare.compares = vec![cmp];
    let pane = s.ledger.as_mut().unwrap();
    // Leave its roster alias (sonnet) alone: the shown receipt is the explicit model.
    pane.snapshot.turn_metas[0].model = "claude-sonnet-4".into();
    poll_kept_sources_test(&mut s);
    let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(true, 1.0), fonts(rune::FontSmoothing::default()));
    settle(&mut rt);
    assert!(keyed_opt(&rt, "thread-kept-instructions").is_some());
    for typed in ["", "Follow up on the same receipt."] {
        rt.update(|s, _| s.draft.replace_text(typed));
        settle(&mut rt);
        assert!(label(&rt, "model-chip").contains("Sonnet 4"), "the shown route is Sonnet 4: {}", label(&rt, "model-chip"));
        assert!(!label(&rt, "model-chip").contains("Sonnet 5.5"));
        let send = keyed(&rt, "send");
        assert_eq!(send.focusable, !typed.is_empty(), "the actual composer admits the typed draft");
        let disc = ".lc-composer__controls .lc-send";
        near(send.rect[2], length(&css(disc, "width")), "the disc's width");
        near(send.rect[3], length(&css(disc, "height")), "the disc's height");
        same(send.fill, colour(&css(disc, "background")), "the disc's fill");
        let disabled = css(".lc-send:disabled", "opacity").parse().unwrap();
        near(send.opacity, if typed.is_empty() { disabled } else { 1.0 }, "the disabled button dims as a unit");
        // For typed, keep the later selected dark disc and full-ink arrow
        // (Electron 8ab3161bf, Dec 10), not 3f8b2e0b2's ivory primary.
        let arrow_rule = if typed.is_empty() { disc } else { ".lc-send:not(:disabled):not(.is-stop):not(.is-queue)" };
        same(keyed(&rt, "send-arrow").text_color.unwrap(), colour(&css(arrow_rule, "color")), "the button's arrow ink");
    }
}

// KeptInstructions.tsx:174–188,214–217 — each button in the strip
// shares the save's busy state; dismissal is not a way around it.
#[test]
fn job216_kept_offer_holds_all_its_use_and_dismiss_presses_until_the_write_receipt() {
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};
    for first in ["tune-use-instructions", "tune-use-skill"] {
        let (_dir, store) = wren("claude", "claude-haiku-5-5");
        let cmp = skill_tune("claude", "claude-haiku-5-5", CompareSlotId::B);
        let mut rt = Box::new(strip_of(&store, cmp, rune::FontSmoothing::default()));
        let (arrived, entered) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let (wake, woken) = mpsc::channel();
        set_file_work_waker(&rt.state, Arc::new(move || { let _ = wake.send(()); }));
        rt.state.compare.kept_write_gate = Some(Box::new(move || {
            arrived.send(std::thread::current().id()).unwrap();
            held.recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        let window_thread = std::thread::current().id();
        press(&rt, first)(&mut rt);
        settle(&mut rt);
        let receipt = entered.recv_timeout(Duration::from_secs(30));
        assert_eq!(saved_words(&store), "Be concise.");
        assert!(locust_core::teammate_skills::list(&store, Some("tm_wren")).is_empty());
        assert_ne!(receipt.expect("the actual write was started"), window_thread);
        for key in ["tune-use-instructions", "tune-not-now", "tune-use-skill", "tune-skill-not-now", "tune-note-lesson"] {
            let button = keyed(&rt, key);
            assert!(!button.focusable, "held write disables {key}");
            press(&rt, key)(&mut rt);
            settle(&mut rt);
        }
        assert_eq!(rt.state.compare.kept_writes.len(), 1);
        assert_eq!(saved_words(&store), "Be concise.", "another press does not use or dismiss these words");
        assert!(locust_core::teammate_skills::list(&store, Some("tm_wren")).is_empty());
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !rt.state.compare.kept_writes.is_empty() {
            rt.update_if(|s, _| poll_kept_sources_test(s));
            if !rt.state.compare.kept_writes.is_empty() {
                assert!(Instant::now() < deadline);
                let _ = woken.recv_timeout(Duration::from_millis(20));
            }
        }
        settle(&mut rt);
        assert!(keyed_opt(&rt, first).is_none(), "the exact used offer is gone");
        if first == "tune-use-instructions" {
            assert_eq!(saved_words(&store), "Be concise. Check your work before you finish.");
            assert!(keyed(&rt, "tune-use-skill").focusable);
            assert!(locust_core::teammate_skills::list(&store, Some("tm_wren")).is_empty());
        } else {
            assert_eq!(saved_words(&store), "Be concise.");
            assert_eq!(locust_core::teammate_skills::list(&store, Some("tm_wren")).len(), 1);
            assert!(keyed(&rt, "tune-use-instructions").focusable);
        }
    }
}

/// A held request remains owned until its receipt is taken, even if the
/// worker has already written its result, and the real old-frame actions
/// cannot override the newly held save.
#[test]
fn job216_kept_writes_guard_old_frame_presses_and_an_untaken_receipt() {
    use std::time::{Duration, Instant};
    let (_dir, store) = wren("claude", "claude-haiku-5-5");
    let cmp = skill_tune("claude", "claude-haiku-5-5", CompareSlotId::B);
    let mut rt = Box::new(strip_of(&store, cmp, rune::FontSmoothing::default()));
    let (arrived, entered) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    rt.state.compare.kept_write_gate = Some(Box::new(move || {
        arrived.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    // Every press is queued from the same real idle frame. The first
    // request takes the write; the others cannot act before the redraw.
    for key in ["tune-use-instructions", "tune-not-now", "tune-use-skill", "tune-skill-not-now"] {
        press(&rt, key)(&mut rt);
    }
    settle(&mut rt);
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(rt.state.compare.kept_writes.len(), 1);
    assert!(keyed_opt(&rt, "tune-not-now").is_some(), "a stale dismiss did not lose the offered words");
    assert!(keyed_opt(&rt, "tune-skill-not-now").is_some(), "a stale dismiss did not lose the skill");
    assert!(locust_core::teammate_skills::list(&store, Some("tm_wren")).is_empty());
    release.send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while rt.state.compare.kept_writes[0].job.is_pending() {
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    // Deliberately do not take the saved result yet; a new paint alone
    // cannot let a second press race ahead of it.
    rt.update(|_, _| {});
    settle(&mut rt);
    assert!(!keyed(&rt, "tune-use-skill").focusable);
    assert!(!keyed(&rt, "tune-not-now").focusable);
    press(&rt, "tune-use-skill")(&mut rt);
    settle(&mut rt);
    assert_eq!(rt.state.compare.kept_writes.len(), 1);
    rt.update(|s, _| { poll_kept_sources_test(s); });
    settle(&mut rt);
    assert_eq!(saved_words(&store), "Be concise. Check your work before you finish.");
    assert!(locust_core::teammate_skills::list(&store, Some("tm_wren")).is_empty());
    assert!(keyed(&rt, "tune-use-skill").focusable);
}

#[test]
fn job216_kept_instruction_worker_does_not_replace_words_saved_since_the_press() {
    use std::time::{Duration, Instant};
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut rt = Box::new(strip_of(&store, noting_tune(), rune::FontSmoothing::default()));
    let (arrived, entered) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    rt.state.compare.kept_write_gate = Some(Box::new(move || {
        arrived.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    press(&rt, "tune-use-instructions")(&mut rt);
    settle(&mut rt);
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    let mut newer = locust_core::people::team(&store).unwrap()["teammates"][0].clone();
    newer["instructions"] = serde_json::json!("Newer words stay.");
    locust_core::people::save_teammate_id(&store, newer).unwrap();
    release.send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty() {
        rt.update_if(|s, _| poll_kept_sources_test(s));
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    settle(&mut rt);
    assert_eq!(saved_words(&store), "Newer words stay.");
    assert!(keyed(&rt, "tune-use-instructions").focusable);
    assert!(!words(&rt).contains("These instructions take effect from the next turn."));
}

#[test]
fn job216_late_kept_write_cannot_mark_another_profiles_same_named_strip_applied() {
    use std::time::{Duration, Instant};
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let (_elsewhere, other) = wren("opencode", "opencode/example-free");
    let mut rt = Box::new(strip_of(&store, noting_tune(), rune::FontSmoothing::default()));
    let (arrived, entered) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    rt.state.compare.kept_write_gate = Some(Box::new(move || {
        arrived.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    press(&rt, "tune-use-instructions")(&mut rt);
    settle(&mut rt);
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s, _| {
        s.data = Some(other.clone());
        poll_kept_sources_test(s);
    });
    settle(&mut rt);
    assert!(keyed(&rt, "tune-use-instructions").focusable);
    release.send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty() {
        rt.update_if(|s, _| poll_kept_sources_test(s));
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    settle(&mut rt);
    assert_ne!(saved_words(&store), "Be concise.");
    assert_eq!(saved_words(&other), "Be concise.");
    assert!(keyed(&rt, "tune-use-instructions").focusable);
    assert!(!words(&rt).contains("These instructions take effect from the next turn."));
}

#[test]
fn job216_a_lesson_removed_after_leaving_its_strip_is_not_offered_again() {
    use std::time::{Duration, Instant};
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let lesson = locust_core::tune::TuneLessonDraft {
        when: "explaining a cause".into(), r#do: "check assumptions".into(),
        because: "How it works checked its assumptions".into(),
        confidence: locust_core::tune::TuneLessonConfidence::Low,
    };
    let saved = locust_core::tune_lesson_store::add(&store,
        locust_core::tune_lesson_store::NewTuneLesson { teammate_id: "tm_wren", compare_id: "cmp_tune", lesson: &lesson }).unwrap();
    let mut rt = Box::new(strip_of(&store, noting_tune(), rune::FontSmoothing::default()));
    rt.state.compare.tune_note_saved = Some(saved);
    rt.state.compare.tune_note_compare_id = Some("cmp_tune".into());
    let (arrived, entered) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    rt.state.compare.kept_write_gate = Some(Box::new(move || {
        arrived.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    press(&rt, "tune-lesson-remove")(&mut rt);
    settle(&mut rt);
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    release.send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty() {
        rt.update_if(|s, _| poll_kept_sources_test(s));
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    rt.update(|s, _| {
        crate::pages::show(s, crate::pages::Page::Compare);
        s.compare.active_id = Some("cmp_tune".into());
        poll_kept_sources_test(s);
    });
    settle(&mut rt);
    assert!(locust_core::tune_lesson_store::list(&store, Some("tm_wren")).is_empty());
    assert!(keyed_opt(&rt, "tune-saved-lesson").is_none());
    assert!(keyed(&rt, "tune-note-lesson").focusable);
}

#[test]
fn job216_a_stale_compare_strip_cannot_save_after_the_active_comparison_changes() {
    let (_dir, store) = wren("opencode", "opencode/example-free");
    let mut rt = Box::new(strip_of(&store, noting_tune(), rune::FontSmoothing::default()));
    let old_press = press(&rt, "tune-use-instructions");
    // The actual pointer release is addressed to the previously drawn
    // comparison, before a different selection is painted.
    rt.state.compare.active_id = Some("a_different_comparison".into());
    old_press(&mut rt);
    settle(&mut rt);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty() {
        rt.update_if(|s, _| poll_kept_sources_test(s));
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(saved_words(&store), "Be concise.");
}

// KeptInstructions.tsx:111–126 and App.tsx:5032: only an offered skill is
// sent to the host, and the press's worker checks that it is still offered.
#[test]
fn job217_kept_skill_saved_elsewhere_during_held_press_is_not_overwritten() {
    let (_dir,store)=wren("claude","claude-haiku-5-5");
    let cmp=skill_tune("claude","claude-haiku-5-5",CompareSlotId::B);
    let mut rt=Box::new(strip_of(&store,cmp,rune::FontSmoothing::default()));
    let (entered,wait)=std::sync::mpsc::channel(); let (release,held)=std::sync::mpsc::channel();
    rt.state.compare.kept_write_gate=Some(Box::new(move ||{entered.send(()).unwrap();held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();}));
    press(&rt,"tune-use-skill")(&mut rt); settle(&mut rt); wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert!(!keyed(&rt,"tune-use-skill").focusable);
    let mut later=check_the_cause(); later.body="A newer saved skill's words".into();
    locust_core::teammate_skills::add(&store,"tm_wren",&later,Some("cmp_tune")).unwrap();
    release.send(()).unwrap();
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty() {rt.update_if(|s,_|poll_kept_sources_test(s)); assert!(std::time::Instant::now()<until);std::thread::yield_now();}
    settle(&mut rt);
    let skills=locust_core::teammate_skills::list(&store,Some("tm_wren"));
    assert_eq!(skills.len(),1);assert_eq!(skills[0].body.as_deref(),Some("A newer saved skill's words"));
    assert!(!words(&rt).contains("has this skill from the next turn"),"the late result did not claim it wrote a skill");
}

#[test]
fn job217_lesson_remove_worker_rechecks_its_own_comparison_after_press() {
    let (_dir,store)=wren("opencode","opencode/example-free");
    let lesson=locust_core::tune::TuneLessonDraft { when:"reviewing patches".into(), r#do:"check the caller".into(), because:"the comparison found a change".into(), confidence:locust_core::tune::TuneLessonConfidence::Low };
    let saved=locust_core::tune_lesson_store::add(&store,locust_core::tune_lesson_store::NewTuneLesson {teammate_id:"tm_wren",compare_id:"cmp_tune",lesson:&lesson}).unwrap();
    let mut rt=Box::new(strip_of(&store,noting_tune(),rune::FontSmoothing::default()));
    let (entered,wait)=std::sync::mpsc::channel();let (release,held)=std::sync::mpsc::channel();
    rt.state.compare.kept_write_gate=Some(Box::new(move||{entered.send(()).unwrap();held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();}));
    press(&rt,"tune-lesson-remove")(&mut rt);settle(&mut rt);wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    // A newer saved row with the same id no longer belongs to this tune.
    let path=store.root().join("tune-lessons.json");
    let mut file:serde_json::Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["lessons"][0]["compareId"]=serde_json::json!("another_tune"); store.save_json("tune-lessons.json",&file).unwrap();
    release.send(()).unwrap();let end=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty(){rt.update_if(|s,_|poll_kept_sources_test(s));assert!(std::time::Instant::now()<end);std::thread::yield_now();}
    settle(&mut rt);
    let lessons=locust_core::tune_lesson_store::list(&store,Some("tm_wren"));
    assert_eq!(lessons.len(),1);assert_eq!(lessons[0].lesson_id,saved.lesson_id); assert_eq!(lessons[0].compare_id,"another_tune");
    assert!(keyed_opt(&rt,"tune-saved-lesson").is_none());
}

#[test]
fn job217_late_held_kept_sources_cannot_bring_back_a_removed_lesson() {
    let (_dir,store)=wren("opencode","opencode/example-free");
    let lesson=locust_core::tune::TuneLessonDraft { when:"reviewing patches".into(), r#do:"check the caller".into(), because:"the comparison found a change".into(), confidence:locust_core::tune::TuneLessonConfidence::Low };
    locust_core::tune_lesson_store::add(&store,locust_core::tune_lesson_store::NewTuneLesson {teammate_id:"tm_wren",compare_id:"cmp_tune",lesson:&lesson}).unwrap();
    let mut rt=Box::new(strip_of(&store,noting_tune(),rune::FontSmoothing::default()));
    // The worker reads the still-present lesson, then waits before publishing.
    let (entered,wait)=std::sync::mpsc::channel();let (release,held)=std::sync::mpsc::channel();
    rt.state.compare.kept_read_gate=Some(Box::new(move||{entered.send(()).unwrap();held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();}));
    let mut team=locust_core::people::team(&store).unwrap();team["teammates"][0]["name"]=serde_json::json!("Updated name");store.save_json("teammates.json",&team).unwrap();
    rt.update(|s,_|{poll_kept_sources(s);});wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    press(&rt,"tune-lesson-remove")(&mut rt);settle(&mut rt);
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while !rt.state.compare.kept_writes.is_empty(){rt.update_if(|s,_|poll_kept_sources(s));assert!(std::time::Instant::now()<until);std::thread::yield_now();}
    assert!(locust_core::tune_lesson_store::list(&store,Some("tm_wren")).is_empty());
    release.send(()).unwrap();
    while rt.state.compare.kept_read_job.is_pending(){assert!(std::time::Instant::now()<until);std::thread::yield_now();}
    rt.update(|s,_|{poll_kept_sources(s);});settle(&mut rt);
    assert!(keyed_opt(&rt,"tune-saved-lesson").is_none(),"the pre-removal source receipt did not bring the lesson back");
    assert!(keyed(&rt,"tune-note-lesson").focusable);
}

#[test]
fn job233_an_unkept_column_opens_its_own_comparison_from_the_real_banner() {
    let mut cmp=tune("claude","sonnet",edit("Check your work."),edit("Name assumptions."),CompareSlotId::B);
    cmp.kept=None;
    let mut s=State::default();
    crate::scenes::ledger_scene(&mut s,false,false);
    crate::pages::show(&mut s,crate::pages::Page::Conversation);
    s.ledger.as_mut().unwrap().snapshot.turn_metas.push(ledger::Metadata{mission_id:"m_1".into(),..Default::default()});
    s.compare.compares=vec![cmp];
    s.compare.active_id=Some("other-comparison".into());
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1219.0,800.0),Env::new(true,1.0),fonts(rune::FontSmoothing::default())));
    settle(&mut rt);
    assert_eq!(keyed(&rt,"thread-kept-tune-said").text.as_deref(),Some("This answer is one column of a comparison you have not kept an answer from yet."));
    assert!(rt.find("thread-kept-instructions").is_none());
    assert_eq!(rt.elements().iter().filter(|e|e.key.as_deref()==Some("open-thread-comparison")&&!e.exiting).count(),1);
    click(&mut rt,"open-thread-comparison");
    assert_eq!(crate::page_shown(&rt.state),crate::pages::Page::Compare);
    assert_eq!(rt.state.compare.active_id.as_deref(),Some("cmp_tune"));
}

#[test]
fn job233_ordinary_kept_comparison_shows_other_models_and_exact_brought_fact() {
    let mut cmp=tune("claude","sonnet",edit("Check your work."),edit("Name assumptions."),CompareSlotId::B);
    for (i,slot) in cmp.slots.iter_mut().enumerate() {
        slot.route=locust_core::compare::CompareRoute::new("claude",match i {0=>"Alpha",1=>"Beta",_=>"Gamma"});
        slot.route.label=Some(match i {0=>"Alpha",1=>"Beta",_=>"Gamma"}.into());
    }
    cmp.kept.as_mut().unwrap().brought=Some(vec!["a.txt".into(),"b.txt".into()]);
    let mut s=State::default();
    crate::scenes::ledger_scene(&mut s,false,false);
    crate::pages::show(&mut s,crate::pages::Page::Conversation);
    s.ledger.as_mut().unwrap().snapshot.turn_metas.push(ledger::Metadata{mission_id:"m_1".into(),..Default::default()});
    s.compare.compares=vec![cmp];
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1219.0,800.0),Env::new(true,1.0),fonts(rune::FontSmoothing::default())));
    settle(&mut rt);
    assert_eq!(keyed(&rt,"thread-kept-tune-said").text.as_deref(),Some("Compared with Alpha and Gamma. Its changes came into your folder: 2 files."));
    assert!(rt.find("thread-kept-instructions").is_none());
    rt.update(|s,_|s.compare.compares[0].kept.as_mut().unwrap().brought=Some(Vec::new()));
    settle(&mut rt);
    assert_eq!(keyed(&rt,"thread-kept-tune-said").text.as_deref(),Some("Compared with Alpha and Gamma. It changed nothing, so nothing came into your folder."));
}
