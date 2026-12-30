//! The Memory screen and the memory card under a turn, ported from Electron's `MemoryScreen.tsx` and `MemoryCard.tsx`
//! (main 3f8b2e0b2), drawn headless. Every size and colour is read from `shell.css` (main's line named in each
//! comment), every word from the components.
//!
//! Electron has no test of its own for these layouts; these measure what its code decides.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SCREEN_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/MemoryScreen.tsx");
const CARD_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/MemoryCard.tsx");
const BOT_SIZES: &str = include_str!("../../../desktop/src/renderer/src/botSizes.ts");
const SECTION: &str = ".lc-screen__scroll:has(.lc-memoryform) > .lc-settings__section";

/// The declarations of the last rule naming `selector` on its own or in a list (the one the cascade keeps).
fn rule(selector: &str) -> &'static str {
    let mut at = None;
    for end in [" {", ",\n"] {
        let head = format!("\n{selector}{end}");
        if let Some(found) = SHELL.rfind(&head) {
            at = Some(at.map_or(found, |a: usize| a.max(found)));
        }
    }
    let at = at.unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + SHELL[at..].find('{').unwrap() + 1;
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> &'static str {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim())
        .unwrap_or_else(|| panic!("{selector} has no {prop}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

fn length(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

/// `padding: a b c d` (or fewer) as top, right, bottom, left.
fn sides(l: &Look, selector: &str) -> [f32; 4] {
    let parts: Vec<f32> = decl(selector, "padding").split_whitespace().map(|p| length(l, p)).collect();
    match parts.as_slice() {
        [a] => [*a; 4],
        [y, x] => [*y, *x, *y, *x],
        [t, x, b] => [*t, *x, *b, *x],
        [t, r, b, le] => [*t, *r, *b, *le],
        _ => panic!("{selector} padding"),
    }
}

/// The width of `border` / `border-left` (`1px solid var(..)`) and its colour token.
fn edge(l: &Look, selector: &str, prop: &str) -> (f32, Color) {
    let v = decl(selector, prop);
    let mut parts = v.split_whitespace();
    let w = length(l, parts.next().unwrap());
    (w, l.c(token(parts.nth(1).unwrap())))
}

fn colour(l: &Look, selector: &str, prop: &str) -> Color {
    l.c(token(decl(selector, prop)))
}

fn bot_size(name: &str) -> f32 {
    let at = BOT_SIZES.find(&format!("  {name}: ")).unwrap_or_else(|| panic!("no {name} in botSizes.ts"));
    BOT_SIZES[at + name.len() + 4..].split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap()
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn field_of(words: &str) -> TextEdit {
    super::field(words)
}

fn look() -> Look {
    Look::new(true)
}

fn here() -> String {
    people::workspace_id(std::path::Path::new("/tmp/shop"))
}

fn kept(id: &str, words: &str) -> Value {
    json!({"memoryId": id, "text": words, "scope": "workspace", "workspaceId": here(), "workspaceName": "shop",
        "by": {"name": "you"}, "createdAt": "2026-09-01T10:00:00.000Z", "status": "kept", "enabled": true})
}

fn proposed(id: &str, words: &str) -> Value {
    let mut m = kept(id, words);
    m["status"] = json!("proposed");
    m
}

fn screen_state(memories: Vec<Value>) -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.tab = 1;
    s.people_panel.memory_tab = true;
    s.people_panel.memory_mode = "auto".to_owned();
    s.people_panel.memories = json!({"memories": memories, "forgotten": []});
    s.home.folder_path = Some("/tmp/shop".into());
    s
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| col().w_full().child(memory_screen(s, &Palette::new(true))), (1000.0, 4000.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The drawn text that reads exactly `words`.
fn words(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?} on screen"))
}

fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5 && inner[1] >= outer[1] - 0.5 && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5 && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A Memory screen over a real data folder, so what a press saves is read back from disk.
fn on_disk(seed: impl FnOnce(&crate::store::Store)) -> (State, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("locust-memory-ported-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    seed(&store);
    let mut s = screen_state(vec![]);
    s.people_panel.memories = people::memories(&store).unwrap();
    s.data = Some(store);
    (s, root)
}

fn on_disk_memories(s: &State) -> Vec<Value> {
    people::memories(s.data.as_ref().unwrap()).unwrap()["memories"].as_array().cloned().unwrap_or_default()
}

// ---- MemoryCard.tsx ----

fn card_rt(memories: Vec<Value>, open: bool) -> Runtime<State> {
    let mut s = screen_state(memories);
    if open {
        s.activity_open.insert("turn-memory-mission_2".into(), true);
    }
    let mut rt = Runtime::new(
        s,
        |s, _| rune::col().w_full().children(crate::memory_card::view(s, Some("mission_2"), &Palette::new(true))),
        (900.0, 400.0),
        Env::new(true, 1.0),
    );
    settle(&mut rt);
    rt
}

fn from_turn(mut m: Value) -> Value {
    m["missionId"] = json!("mission_2");
    m["by"] = json!({"name": "Yurt"});
    m
}

#[test]
fn the_summary_is_a_card_with_its_spark_first_and_the_chevron_at_the_far_end() {
    // `.lc-activity` (shell.css:1958-1972), and MemoryCard.tsx's button: the spark at 14, the words, the chevron.
    let l = look();
    let rt = card_rt(vec![from_turn(kept("mem_1", "Tests run with pnpm test."))], false);
    let head = info(&rt, "memory-card-head-mission_2");
    let (bw, bc) = edge(&l, ".lc-activity", "border");
    // Read the face that paints the keyed button; hovered and resting paint
    // may be separate layers but the measured bounds and edge cannot change.
    let surface = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("memory-card-wash-rest-mission_2")).unwrap_or_else(|| head.clone());
    assert!(same(surface.border, bc) && near(surface.border_width, bw), "the card edge");
    for (actual, expected) in surface.rect.into_iter().zip(head.rect) {
        assert!(near(actual, expected), "the painted button has its original bounds");
    }
    let radius = l.t.px(token(decl(".lc-activity", "border-radius")));
    assert!(near(surface.radius, radius) && near(head.radius, radius));
    assert!(same(surface.fill, colour(&l, ".lc-activity", "background")));
    let [_, px, _, _] = sides(&l, ".lc-activity");
    let gap = length(&l, decl(".lc-activity", "gap"));
    let spark = info(&rt, "memory-card-spark-mission_2");
    let spark_size: f32 = CARD_TSX.split("<Icon name=\"spark\" size={").nth(1).unwrap().split('}').next().unwrap().parse().unwrap();
    assert!(near(spark.rect[2], spark_size), "the spark at {spark_size}: {:?}", spark.rect);
    assert!(near(spark.rect[0] - head.rect[0], bw + px), "the spark first, {px} in");
    let summary = info(&rt, "memory-card-summary-mission_2");
    assert!(near(summary.rect[0] - (spark.rect[0] + spark.rect[2]), gap), "the words {gap} after it");
    assert!(same(summary.text_color.unwrap(), colour(&l, ".lc-activity", "color")));
    let chevron = info(&rt, "memory-card-chev-mission_2");
    assert!(near(head.rect[0] + head.rect[2] - (chevron.rect[0] + chevron.rect[2]), bw + px), "the chevron at the far end");
    assert!(same(chevron.text_color.unwrap_or(chevron.fill), colour(&l, ".lc-activity__chev", "color")), "the chevron muted: {:?}", chevron);
}

#[test]
fn the_card_hangs_from_a_two_pixel_rule_its_padding_in() {
    // `.lc-memorycard` (shell.css:3920-3923): a 2px border-card rule down the left, space-4 inside it.
    let l = look();
    let rt = card_rt(vec![from_turn(kept("mem_1", "Tests run with pnpm test."))], false);
    let card = info(&rt, "turn-memory-mission_2");
    let head = info(&rt, "memory-card-head-mission_2");
    let (w, c) = edge(&l, ".lc-memorycard", "border-left");
    let pad = length(&l, decl(".lc-memorycard", "padding-left"));
    assert!(near(head.rect[0] - card.rect[0], w + pad), "the summary {} in from the rule's outside", w + pad);
    assert!(same(card.border, c), "the rule in border-card");
}

#[test]
fn an_open_line_is_indented_38_and_a_kept_one_is_primary_a_waiting_one_muted() {
    // `.lc-memorycard__list` (shell.css:3925-3933) and `.lc-memorycard__line.is-proposed` (3935-3937).
    let l = look();
    let rt = card_rt(vec![from_turn(kept("mem_1", "Tests run with pnpm test.")), from_turn(proposed("mem_2", "Deploys go out on Thursdays."))], true);
    let head = info(&rt, "memory-card-head-mission_2");
    let first = info(&rt, "memory-card-line-mission_2-0");
    let second = info(&rt, "memory-card-line-mission_2-1");
    let [top, _, _, left] = sides(&l, ".lc-memorycard__list");
    let gap = length(&l, decl(".lc-memorycard__list", "gap"));
    assert!(near(first.rect[0] - head.rect[0], left), "indented {left}: {:?} {:?}", head.rect, first.rect);
    assert!(near(first.rect[1] - (head.rect[1] + head.rect[3]), top), "{top} under the summary");
    assert!(near(second.rect[1] - (first.rect[1] + first.rect[3]), gap), "{gap} apart");
    assert!(same(first.text_color.unwrap(), colour(&l, ".lc-memorycard__list", "color")), "a kept line is primary");
    assert!(same(second.text_color.unwrap(), colour(&l, ".lc-memorycard__line.is-proposed", "color")), "a waiting line is muted");
    assert_eq!(second.text.as_deref(), Some("Deploys go out on Thursdays. · waiting for you on the Memory screen"));
}

#[test]
fn the_waiting_words_are_the_rails_mono_meta() {
    // MemoryCard.tsx: `<span className="lc-rail__meta"> · waiting for you on the Memory screen</span>`, `.lc-rail__meta`
    // (shell.css:9461-9466) mono at the caption size, muted.
    let l = look();
    let phrase = CARD_TSX.split("<span className=\"lc-rail__meta\">").nth(1).unwrap().split("</span>").next().unwrap();
    let line = "Deploys go out on Thursdays.".to_owned() + phrase;
    let (span, style) = crate::memory_card::waiting_span(&line, &l).expect("a waiting line carries the meta");
    assert_eq!(&line[span.clone()], phrase);
    assert!(style.mono, "mono");
    assert!(near(style.size, length(&l, decl(".lc-rail__meta", "font-size"))));
    assert!(same(style.color, colour(&l, ".lc-rail__meta", "color")));
    assert!(crate::memory_card::waiting_span("Tests run with pnpm test.", &l).is_none(), "a kept line has none");
}

// ---- MemoryScreen.tsx ----

#[test]
fn the_screen_opens_on_a_header_band_and_the_sections_scroll_under_it() {
    // `.lc-screen__header` (shell.css:11529-11538), `.lc-screen__title` (26130), `.lc-screen__scroll` (11666).
    let l = look();
    let rt = draw(screen_state(vec![kept("mem_1", "Tests run with pnpm test.")]));
    let band = info(&rt, "memory-header");
    assert!(near(band.rect[3], length(&l, decl(".lc-screen__header", "height"))));
    assert!(same(band.fill, colour(&l, ".lc-screen__header", "background")));
    let title = info(&rt, "memory-title");
    let px = length(&l, decl(".lc-screen__header", "padding").split_whitespace().nth(1).unwrap());
    assert!(near(title.rect[0] - band.rect[0], px), "the title {px} in");
    let meta = info(&rt, "memory-meta");
    assert!(near(meta.rect[0] - (title.rect[0] + title.rect[2]), length(&l, decl(".lc-screen__header", "gap"))));
    assert_eq!(meta.text.as_deref(), Some("1 remembered"));
    assert!(near(crate::conversation_board::SCREEN_TITLE.size, length(&l, decl(".lc-screen__title", "font-size"))));
    assert!(near(crate::conversation_board::SCREEN_TITLE.weight, decl(".lc-screen__title", "font-weight").parse().unwrap()));
    let [top, _, _, left] = sides(&l, ".lc-screen__scroll");
    let first = info(&rt, "memory-about");
    assert!(near(first.rect[1] - (band.rect[1] + band.rect[3]), top), "the sections start {top} under the band");
    assert!(near(first.rect[0] - band.rect[0], left), "and {left} in");
}

#[test]
fn the_sections_come_in_electrons_order() {
    // MemoryScreen.tsx:381-575: Waiting for you, About you, How memory is kept, This folder, Everywhere, Other folders,
    // Recently forgotten, Remember something, Forget.
    let mut elsewhere = kept("mem_3", "The other folder builds with make.");
    elsewhere["workspaceId"] = json!("ws_elsewhere");
    let mut s = screen_state(vec![proposed("mem_1", "Deploys go out on Thursdays."), kept("mem_2", "Tests run with pnpm test."), elsewhere]);
    s.people_panel.memories["forgotten"] = json!([{"memory": kept("mem_9", "Old."), "forgottenAt": "2026-11-03T15:00:00.000Z", "forgottenBy": {"name": "you"}}]);
    let rt = draw(s);
    let order = ["memory-waiting", "memory-about", "memory-mode", "memory-here", "memory-everywhere", "memory-elsewhere", "memory-forgotten", "memory-remember-section", "memory-forget"];
    let tops: Vec<f32> = order.iter().map(|k| info(&rt, k).rect[1]).collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "{order:?} at {tops:?}");
    // The headings, in the order the component writes them.
    let at = |h: &str| SCREEN_TSX.find(&format!(">{h}</h2>")).unwrap_or_else(|| panic!("no {h} heading"));
    assert!(at("Waiting for you") < at("How memory is kept") && at("Other folders") < at("Remember something") && at("Remember something") < at("Forget"));
}

#[test]
fn each_section_is_a_box_of_its_own_with_its_heading_inside() {
    // shell.css:26086-26107: max 680, 20 under each, padded 14/16, radius 12, a 3.5% wash, a 0.5 ring at 7%.
    let l = look();
    let rt = draw(screen_state(vec![kept("mem_1", "Tests run with pnpm test.")]));
    let about = info(&rt, "memory-about");
    let mode = info(&rt, "memory-mode");
    let ink = l.c("text-primary");
    assert!(about.rect[2] <= length(&l, decl(SECTION, "max-width")) + 0.5, "{:?}", about.rect);
    assert!(near(about.radius, length(&l, decl(SECTION, "border-radius"))));
    let wash: f32 = decl(SECTION, "background").split("var(--lc-text-primary) ").nth(1).unwrap().split('%').next().unwrap().parse().unwrap();
    assert!(same(about.fill, ink.alpha(ink.a * wash / 100.0)), "{:?}", about.fill);
    let ring: f32 = decl(SECTION, "box-shadow").split("var(--lc-text-primary) ").nth(1).unwrap().split('%').next().unwrap().parse().unwrap();
    assert!(same(about.border, ink.alpha(ink.a * ring / 100.0)) && near(about.border_width, 0.5));
    let below: f32 = decl(SECTION, "margin").split_whitespace().nth(2).unwrap().trim_end_matches("px").parse().unwrap();
    assert!(near(mode.rect[1] - (about.rect[1] + about.rect[3]), below), "{below} between sections");
    let [py, px, _, _] = sides(&l, SECTION);
    let heading = words(&rt, "About you");
    assert!(near(heading.rect[1] - about.rect[1], py) && near(heading.rect[0] - about.rect[0], px), "padded {py}/{px}");
    let lede = words(&rt, "Every teammate reads this before each run, on every runtime — how you like to work, what to always or never do. Only you change it.");
    assert!(same(lede.text_color.unwrap(), l.c(token(decl(&format!("{SECTION} .lc-settings__lede"), "color")))), "lede secondary");
}

#[test]
fn a_memory_is_a_card_of_its_own_and_a_suggestion_is_dashed() {
    // `.lc-memory` (shell.css:3694-3702), `.lc-memorylist` gap (3688), `.lc-memory.is-proposed` dashed (3709).
    let l = look();
    let rt = draw(screen_state(vec![kept("mem_1", "Tests run with pnpm test."), kept("mem_2", "Deploys go out on Fridays.")]));
    let one = info(&rt, "memory-mem_1");
    let two = info(&rt, "memory-mem_2");
    let (bw, bc) = edge(&l, ".lc-memory", "border");
    assert!(same(one.border, bc) && near(one.border_width, bw));
    assert!(near(one.radius, l.t.px(token(decl(".lc-memory", "border-radius")))));
    assert!(same(one.fill, colour(&l, ".lc-memory", "background")));
    let pad = length(&l, decl(".lc-memory", "padding"));
    let gap = length(&l, decl(".lc-memory", "gap"));
    let switch = info(&rt, "memory-switch-mem_1");
    assert!(near(switch.rect[0] - one.rect[0], bw + pad) && near(switch.rect[1] - one.rect[1], bw + pad + 1.0), "the switch in the corner, 1 down");
    let body = info(&rt, "memory-body-mem_1");
    assert!(near(body.rect[0] - (switch.rect[0] + switch.rect[2]), gap), "the words {gap} after the switch");
    let list_gap = length(&l, decl(".lc-memorylist", "gap"));
    assert!(near(two.rect[1] - (one.rect[1] + one.rect[3]), list_gap), "{list_gap} between memories");
    assert!(decl(".lc-memory.is-proposed", "border-style") == "dashed" && memory_edge_dashed(&proposed("mem_3", "x")) && !memory_edge_dashed(&kept("mem_1", "x")));
    let is_dashed = |rt: &Runtime<State>, rect: [f32; 4]| {
        rt.instances.iter().any(|i| {
            i.params[1] == rune::render::KIND_DASHED
                && i.uv[0] > 0.0
                && i.uv[1] > 0.0
                && i.rect.iter().zip(rect).all(|(a, b)| (*a - b).abs() < 0.6)
        })
    };
    let rt_prop = draw(screen_state(vec![proposed("mem_3", "Deploys go out on Thursdays.")]));
    let prop_card = info(&rt_prop, "memory-mem_3");
    assert!(is_dashed(&rt_prop, prop_card.rect), "a proposed memory card paints a dashed border");
    assert!(!is_dashed(&rt, one.rect), "a kept memory card paints a solid border");
}

#[test]
fn a_switched_off_memory_is_muted_and_struck_through() {
    // `.lc-memory.is-off .lc-memory__text` (shell.css:3704-3707).
    let l = look();
    let mut off = kept("mem_2", "Deploys go out on Fridays.");
    off["enabled"] = json!(false);
    let rt = draw(screen_state(vec![kept("mem_1", "Tests run with pnpm test."), off.clone()]));
    let kept_words = info(&rt, "memory-words-mem_1");
    let off_words = info(&rt, "memory-words-mem_2");
    assert!(same(kept_words.text_color.unwrap(), colour(&l, ".lc-memory__text", "color")));
    assert!(same(off_words.text_color.unwrap(), colour(&l, ".lc-memory.is-off .lc-memory__text", "color")));
    assert_eq!(decl(".lc-memory.is-off .lc-memory__text", "text-decoration"), "line-through");
    assert!(memory_struck(&off) && !memory_struck(&kept("mem_1", "x")));
    let has_strike = |r: [f32; 4]| {
        rt.instances.iter().any(|i| {
            i.params[1] == rune::render::KIND_RECT
                && i.fill[3] > 0.0
                && i.rect[3] > 0.0
                && i.rect[3] <= 3.0
                && i.rect[2] > 40.0
                && i.rect[0] >= r[0] - 1.0
                && i.rect[0] + i.rect[2] <= r[0] + r[2] + 1.0
                && i.rect[1] >= r[1]
                && i.rect[1] + i.rect[3] <= r[1] + r[3]
        })
    };
    assert!(has_strike(off_words.rect), "a switched-off memory paints a strikethrough line");
    assert!(!has_strike(kept_words.rect), "an enabled memory is not struck through");
}

#[test]
fn what_a_suggestion_asks_and_the_lines_under_it_are_muted() {
    // `.lc-memory__change` (3734), `.lc-memory__was` (3739, the description size), `.lc-memory__stale` (3729), and the
    // meta (26111-26116: the interface face at 12).
    let l = look();
    let mut change = proposed("mem_2", "Deploys go out on Thursdays.");
    change["replaces"] = json!("mem_1");
    let mut s = screen_state(vec![kept("mem_1", "Deploys go out on Fridays."), change]);
    s.people_panel.changed_since.insert("mem_1".into(), vec!["deploy.sh".into()]);
    let rt = draw(s);
    let muted = colour(&l, ".lc-memory__change", "color");
    assert!(same(words(&rt, "Wants to change this to: ").text_color.unwrap(), muted));
    assert!(same(words(&rt, "Now: Deploys go out on Fridays.").text_color.unwrap(), colour(&l, ".lc-memory__was", "color")));
    let stale = info(&rt, "memory-stale-mem_1");
    assert!(same(stale.text_color.unwrap(), colour(&l, ".lc-memory__stale", "color")));
    assert!(near(memory_was(&l).size, length(&l, decl(".lc-memory__was", "font-size"))));
    let meta = rule(".lc-convcard__meta");
    assert!(meta.contains("font-size: 12px") && near(MEMORY_META.size, 12.0) && MEMORY_META.family != crate::look::type_::BODY.mono().family);
    assert!(near(memory_text(&l).size, l.t.px("text-body")), "the memory's words at the screen's body size");
}

#[test]
fn a_memorys_answers_sit_at_its_right_and_the_yes_is_filled() {
    // `.lc-memory__actions` (shell.css:3770-3774) and MemoryScreen.tsx:295-325: Keep is `lc-button is-active`, Forget a
    // ghost button.
    let l = look();
    let rt = draw(screen_state(vec![proposed("mem_1", "Tests run with pnpm test.")]));
    let row = info(&rt, "memory-mem_1");
    let body = info(&rt, "memory-body-mem_1");
    let keep = info(&rt, "memory-keep-mem_1");
    let forget = info(&rt, "memory-drop-mem_1");
    let (bw, _) = edge(&l, ".lc-memory", "border");
    let pad = length(&l, decl(".lc-memory", "padding"));
    assert!(keep.rect[0] >= body.rect[0] + body.rect[2] - 0.5, "the answers after the words, not under them");
    assert!(near(keep.rect[1] - row.rect[1], bw + pad), "at the row's top");
    assert!(near(row.rect[0] + row.rect[2] - (forget.rect[0] + forget.rect[2]), bw + pad), "at the row's right");
    // Job232 corrects Electron's squeezed space-1 gap (:3770–3774).
    assert!(near(forget.rect[0] - (keep.rect[0] + keep.rect[2]), l.t.px("space-2")));
    assert_eq!(keep.rect[3],forget.rect[3],"the pair has one height");
    let first=info(&rt,"memory-words-mem_1").rect;
    assert!(near(first[1]+first[3]/2.0,keep.rect[1]+keep.rect[3]/2.0));
    assert!(same(keep.fill, l.c("lime-tint")), "the yes is the active button");
    assert!(same(forget.border, l.c("border-strong")), "the other a ghost button");
}

#[test]
fn edit_rewrites_the_memory_in_its_row_and_save_keeps_it() {
    // MemoryScreen.tsx:145-152, 193-212, 306-314: a textarea in the row, Save writes the words (not a proposal).
    let (s, root) = on_disk(|store| {
        people::add_memory(store, "Tests run with npm test.", None, "global", "native", json!({"name": "you"}), "kept").unwrap();
    });
    let id = s.people_panel.memories["memories"][0]["memoryId"].as_str().unwrap().to_owned();
    let mut rt = draw(s);
    press(&mut rt, &format!("memory-edit-button-{id}"));
    let row = info(&rt, &format!("memory-{id}"));
    let field = info(&rt, &format!("memory-edit-{id}"));
    assert!(inside(row.rect, field.rect), "the box is in the memory's own row");
    assert!(!has(&rt, &format!("memory-edit-button-{id}")) && has(&rt, &format!("memory-cancel-{id}")));
    rt.update(|s, _| s.people_panel.memory_edit = field_of("Tests run with pnpm test."));
    settle(&mut rt);
    press(&mut rt, &format!("memory-save-{id}"));
    let saved = on_disk_memories(&rt.state);
    assert_eq!(saved.len(), 1, "a save, not a proposal beside it: {saved:?}");
    assert_eq!(saved[0]["text"], "Tests run with pnpm test.");
    assert_eq!(saved[0]["status"], "kept");
    assert!(!has(&rt, &format!("memory-edit-{id}")), "the row reads again");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remember_something_is_its_own_section_with_the_count_the_place_and_remember() {
    // MemoryScreen.tsx:507-538 and LengthLeft (653-661); `.lc-memorycount` (shell.css:22378-22389).
    let l = look();
    let (s, root) = on_disk(|_| {});
    let mut rt = draw(s);
    let section = info(&rt, "memory-remember-section");
    assert!(inside(section.rect, info(&rt, "memory-text").rect));
    assert_eq!(info(&rt, "memory-text").label.as_deref(), Some("What to remember"));
    assert!(!has(&rt, "memory-count"), "no count under 240");
    assert!(info(&rt, "memory-remember").opacity < 1.0, "Remember is off with nothing written");
    rt.update(|s, _| s.people_panel.memory = field_of(&"a".repeat(240)));
    settle(&mut rt);
    assert_eq!(info(&rt, "memory-count").text.as_deref(), Some("240 of 300"));
    rt.update(|s, _| s.people_panel.memory = field_of(&"a".repeat(300)));
    settle(&mut rt);
    let full = info(&rt, "memory-count");
    assert_eq!(full.text.as_deref(), Some("300 of 300: a memory is one or two sentences"));
    assert!(same(full.text_color.unwrap(), colour(&l, ".lc-memorycount.is-full", "color")));
    rt.update(|s, _| s.people_panel.memory = field_of("The API is on port 3001."));
    settle(&mut rt);
    assert!(has(&rt, "memory-scope-workspace") && has(&rt, "memory-scope-global"), "the choice of where it applies");
    press(&mut rt, "memory-remember");
    let saved = on_disk_memories(&rt.state);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["scope"], "workspace", "This folder, unless Everywhere was chosen");
    assert_eq!(saved[0]["workspaceId"], here().as_str());
    rt.update(|s, _| s.people_panel.memory = field_of("Every folder uses pnpm."));
    settle(&mut rt);
    press(&mut rt, "memory-scope-global");
    press(&mut rt, "memory-remember");
    let saved = on_disk_memories(&rt.state);
    assert!(saved.iter().any(|m| m["text"] == "Every folder uses pnpm." && m["scope"] == "global"), "{saved:?}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn memories_of_other_folders_have_a_section_and_count() {
    // MemoryScreen.tsx:120-123 (`elsewhere`), 360 (counted), 468-474.
    let mut elsewhere = kept("mem_3", "The other folder builds with make.");
    elsewhere["workspaceId"] = json!("ws_elsewhere");
    elsewhere["workspaceName"] = json!("tools");
    let rt = draw(screen_state(vec![kept("mem_1", "Tests run with pnpm test."), elsewhere]));
    let section = info(&rt, "memory-elsewhere");
    assert!(inside(section.rect, info(&rt, "memory-mem_3").rect));
    assert!(!inside(info(&rt, "memory-here").rect, info(&rt, "memory-mem_3").rect), "not this folder's");
    assert!(inside(section.rect, words(&rt, "Remembered for folders Locust has been opened in. Teammates here do not read these.").rect));
    assert_eq!(info(&rt, "memory-meta").text.as_deref(), Some("2 remembered"));
}

#[test]
fn a_suggestion_for_about_you_waits_with_the_memories() {
    // MemoryScreen.tsx:333-358, 391-412.
    let l = look();
    let mut s = screen_state(vec![]);
    s.people_panel.team = json!({"settings": {"aboutYou": "", "aboutYouSuggestions": [{"id": "ays_1", "text": "Prefers diffs.", "by": "Wren", "at": "2026-11-03T15:00:00.000Z"}]}});
    let rt = draw(s);
    let waiting = info(&rt, "memory-waiting");
    let row = info(&rt, "memory-suggestion-ays_1");
    assert!(inside(waiting.rect, row.rect), "in Waiting for you");
    assert!(!inside(info(&rt, "memory-about").rect, row.rect), "not in the About you box");
    assert!(same(words(&rt, "Suggested for About you: ").text_color.unwrap(), colour(&l, ".lc-memory__change", "color")));
    assert!(inside(row.rect, words(&rt, "Prefers diffs.").rect));
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Wren · "))), "who and when");
    assert!(same(info(&rt, "memory-suggestion-add-ays_1").fill, l.c("lime-tint")));
    assert!(same(info(&rt, "memory-suggestion-dismiss-ays_1").border, l.c("border-strong")));
    let add=info(&rt,"memory-suggestion-add-ays_1").rect;
    let dismiss=info(&rt,"memory-suggestion-dismiss-ays_1").rect;
    let lead=words(&rt,"Suggested for About you: ").rect;
    assert!((add[3]-32.0).abs()<0.5 && (dismiss[3]-32.0).abs()<0.5);
    assert!((dismiss[0]-add[0]-add[2]-l.t.px("space-2")).abs()<0.5);
    assert!((lead[1]+lead[3]/2.0-add[1]-add[3]/2.0).abs()<0.6);
    assert_eq!(info(&rt, "memory-meta").text.as_deref(), Some("nothing remembered yet · 1 waiting for you"));
}

#[test]
fn about_you_says_what_happened_and_saves_only_a_change() {
    // AboutYouCard (MemoryScreen.tsx:584-646).
    let (mut s, root) = on_disk(|store| people::settings(store, "I read diffs.", None).unwrap());
    s.people_panel.team = json!({"settings": {"aboutYou": "I read diffs."}});
    s.people_panel.note = field_of("I read diffs.");
    let mut rt = draw(s);
    assert!(info(&rt, "about-you-save").opacity < 1.0, "Save is off until something changed");
    assert_eq!(info(&rt, "about-you-status").text.as_deref(), Some(""));
    rt.update(|s, _| s.people_panel.note = field_of(&"x".repeat(1301)));
    settle(&mut rt);
    assert_eq!(info(&rt, "about-you-status").text.as_deref(), Some("199 characters left"));
    rt.update(|s, _| s.people_panel.note = field_of(""));
    settle(&mut rt);
    assert_eq!(words(&rt, "Remove").text.as_deref(), Some("Remove"), "emptied, Save reads Remove");
    rt.update(|s, _| s.people_panel.note = field_of("I read diffs. Keep answers short."));
    settle(&mut rt);
    press(&mut rt, "about-you-save");
    assert_eq!(info(&rt, "about-you-status").text.as_deref(), Some("Saved. Every teammate reads this from their next run."));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn how_memory_is_kept_is_a_segmented_track_with_the_choice_on_its_thumb() {
    // `.lc-segmented` (shell.css:3608-3618) and its segments (3624-3645).
    let l = look();
    let rt = draw(screen_state(vec![]));
    let track = info(&rt, "memory-mode-choice");
    assert!(same(track.fill, colour(&l, ".lc-segmented", "background")));
    assert!(near(track.radius, length(&l, decl(".lc-segmented", "border-radius"))));
    let on = info(&rt, "memory-mode-auto");
    let off = info(&rt, "memory-mode-ask");
    let pad = length(&l, decl(".lc-segmented", "padding"));
    assert!(near(on.rect[0] - track.rect[0], pad), "padded {pad}");
    assert!(near(on.rect[3], length(&l, decl(".lc-segmented > .lc-button", "height"))));
    assert!(near(on.radius, length(&l, decl(".lc-segmented > .lc-button", "border-radius"))));
    assert!(near(off.rect[0] - (on.rect[0] + on.rect[2]), length(&l, decl(".lc-segmented", "gap"))));
    assert!(same(on.fill, l.c(token(decl(".lc-segmented > .lc-button.is-active", "background")))), "the choice on the thumb");
    assert!(off.fill.a < 0.01, "the others on the track");
    assert!(same(words(&rt, crate::workspace_settings::MEMORY_KEEP).text_color.unwrap(), l.c("text-primary")));
    assert!(same(words(&rt, crate::workspace_settings::MEMORY_ASK).text_color.unwrap(), colour(&l, ".lc-segmented > .lc-button", "color")));
}

#[test]
fn the_meta_shows_the_writers_face_and_opens_the_conversation() {
    // MemoryScreen.tsx:273-292; `BOT_SIZE.memoryAuthor`.
    let mut m = kept("mem_1", "Deploys go out on Thursdays.");
    m["updatedBy"] = json!({"teammateId": "codec", "name": "Codec"});
    m["updatedAt"] = json!("2026-09-24T05:00:00.000Z");
    m["missionId"] = json!("mission_2");
    let mut s = screen_state(vec![m]);
    crate::scenes::team_scene(&mut s);
    s.people_panel.memories = json!({"memories": [s.people_panel.memories["memories"][0].clone()], "forgotten": []});
    s.home.folder_path = Some("/tmp/shop".into());
    assert!(s.teammates.iter().any(|t| t.id == "codec"), "the scene has Codec");
    let rt = draw(s);
    let face = info(&rt, "memory-author-mem_1");
    assert!(near(face.rect[2], bot_size("memoryAuthor")), "{:?}", face.rect);
    let meta = info(&rt, "memory-meta-mem_1");
    assert!(inside(meta.rect, face.rect));
    let open = info(&rt, "memory-open-mem_1");
    assert_eq!(open.text.as_deref(), Some("Open the conversation"));
    assert!(inside(meta.rect, open.rect));
}

// MemoryScreen.tsx:604-606: the box keeps its own draft while the rest of the page saves and is read again.
#[test]
fn a_half_written_about_you_stays_through_every_other_save_on_the_page() {
    let line = json!({"id": "ays_1", "text": "Prefers diffs.", "by": "Wren", "at": "2026-11-03T15:00:00.000Z"});
    let (mut s, root) = on_disk(|store| people::settings(store, "I read diffs.", Some(vec![line])).unwrap());
    // The team is known from start-up, before the box was ever filled: the saved note still reaches it.
    s.people_panel.team = people::team(s.data.as_ref().unwrap()).unwrap();
    s.people_panel.note = field_of("");
    reload(&mut s);
    assert_eq!(s.people_panel.note.text, "I read diffs.");
    let mut rt = draw(s);
    rt.update(|s, _| s.people_panel.note = field_of("Keep answers short"));
    settle(&mut rt);
    press(&mut rt, "memory-mode-ask");
    assert_eq!(rt.state.people_panel.memory_mode, "ask", "the other choice was saved");
    assert_eq!(rt.state.people_panel.note.text, "Keep answers short", "and the draft is as it was typed");
    press(&mut rt, "memory-suggestion-add-ays_1");
    let saved = |rt: &Runtime<State>| people::team(rt.state.data.as_ref().unwrap()).unwrap()["settings"]["aboutYou"].clone();
    assert_eq!(saved(&rt), "I read diffs.\nPrefers diffs.");
    assert_eq!(rt.state.people_panel.note.text, "Keep answers short\nPrefers diffs.", "saving the draft will not take the line out again");
    press(&mut rt, "about-you-save");
    assert_eq!(saved(&rt), "Keep answers short\nPrefers diffs.");
    let _ = std::fs::remove_dir_all(root);
}

// people.rs `keep`: a suggestion whose memory has gone is dropped as it is refused.
#[test]
fn a_suggestion_dropped_as_it_was_refused_leaves_the_page_and_says_why() {
    let (mut s, root) = on_disk(|store| {
        let mut stale = proposed("mem_1", "Deploys go out on Fridays.");
        stale["replaces"] = json!("mem_gone");
        stale["basis"] = json!("from before");
        store.save_json("memories.json", &json!({"schemaVersion": 1, "memories": [stale], "forgotten": []})).unwrap();
    });
    assert_eq!(s.people_panel.memories["memories"].as_array().unwrap().len(), 1);
    action(&mut s, "mem_1", "keep");
    wait_for_profile_test(&mut s);
    assert!(s.people_panel.memory_error.as_deref().is_some_and(|why| why.contains("it was dropped")), "{:?}", s.people_panel.memory_error);
    assert!(s.people_panel.memories["memories"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root);
}
