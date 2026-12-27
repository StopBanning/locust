//! The sidebar rows of the 30 Nov redraw audit (`reference/redraw-audit/half-2.md`, "### Sidebar"), measured on the
//! sidebar as drawn against Electron's stylesheet. The expected numbers and colours are read from `shell.css`,
//! `tokens.css` and `botSizes.ts` beside this app. Those files differ from 3f8b2e0b2 elsewhere (swarm, ruletry and type
//! rules), but every rule read here is 3f8b2e0b2's, word for word, at a shifted line; each is named by its selector and
//! its 3f8b2e0b2 line. Words and icon sizes Electron writes in Sidebar.tsx are literals with that file's 3f8b2e0b2 line.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const BOT_SIZES: &str = include_str!("../../../desktop/src/renderer/src/botSizes.ts");
const AT: &str = "2026-11-28T07:31:07.919Z";

/// What `prop` is in the last rule written exactly `selector { … }` that sets it (a later rule wins, as in the cascade).
fn css(selector: &str, prop: &str) -> String {
    let head = format!("\n{selector} {{");
    let mut before = SHELL_CSS.len();
    while let Some(at) = SHELL_CSS[..before].rfind(&head) {
        let rest = &SHELL_CSS[at + head.len()..];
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

/// A token's dark value: the `:root` block comes first in tokens.css.
fn token(name: &str) -> String {
    let key = format!("--lc-{name}:");
    let at = TOKENS_CSS.find(&key).unwrap_or_else(|| panic!("no {key}"));
    TOKENS_CSS[at + key.len()..].split(';').next().unwrap().trim().to_owned()
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')'))
}

/// A length as the stylesheet resolves it: `6px`, `0`, or a token.
fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&token(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

/// A shorthand's four sides, top, right, bottom, left.
fn sides(value: &str) -> [f32; 4] {
    let v: Vec<f32> = value.split_whitespace().map(length).collect();
    match v.len() {
        1 => [v[0]; 4],
        2 => [v[0], v[1], v[0], v[1]],
        3 => [v[0], v[1], v[2], v[1]],
        _ => [v[0], v[1], v[2], v[3]],
    }
}

/// A colour as the stylesheet resolves it, in tokens.css's dark values.
fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return colour(&token(name));
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn conversation<'a>(s: &'a mut State, id: &str, title: &str) -> &'a mut ledger::Summary {
    s.recent.push(ConversationRow { id: id.into(), title: title.into(), teammate: String::new(),
        started_by: "native".into(), state: "completed".into(), updated: AT.into() });
    s.ledger_summaries.entry(id.into()).or_insert(ledger::Summary {
        mission_id: id.into(), title: title.into(), created_at: AT.into(), updated: AT.into(), ..Default::default()
    })
}

fn one(id: &str, title: &str) -> State {
    let mut s = State::default();
    s.demo = true;
    conversation(&mut s, id, title);
    s
}

fn fonts() -> rune::text::TextSystem {
    rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"))
}

/// The sidebar alone, dark, in Electron's faces, at the column's width.
fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::with_text(s, |s, _| sidebar(s, &Palette::new(true)),
        (crate::window_glass::SIDEBAR_WIDTH, 900.0), Env::new(true, 1.0), fonts());
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// The text element saying exactly `words` inside `within`.
fn words_in(rt: &Runtime<State>, words: &str, within: [f32; 4]) -> rune::ElementInfo {
    rt.elements().into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words) && inside(e.rect, within))
        .unwrap_or_else(|| panic!("no {words:?} in {within:?}"))
}

fn inside(r: [f32; 4], within: [f32; 4]) -> bool {
    r[0] >= within[0] - 0.5 && r[1] >= within[1] - 0.5 && right(r) <= right(within) + 0.5 && bottom(r) <= bottom(within) + 0.5
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

fn close(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

/// A text's laid-out width against the width its words measure: the layout keeps whole points, up to one under.
fn as_wide(a: f32, b: f32, what: &str) {
    assert!(a >= b - 1.0 && a < b + 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

/// How wide `words` set in `font` are.
fn measured(words: &str, font: rune::TextStyle) -> f32 {
    fonts().measure(words, font, 1.0).0
}

fn ui(size: f32, weight: f32) -> rune::TextStyle {
    rune::TextStyle { size, weight, ..type_::BODY }
}

/// The colour the first glyph inside `rect` is painted in (premultiplied, as instances carry it).
fn ink(rt: &Runtime<State>, rect: [f32; 4]) -> [f32; 4] {
    rt.instances.iter()
        .find(|i| i.params[1] == rune::render::KIND_GLYPH && i.rect[0] >= rect[0] - 0.5 && i.rect[0] < right(rect)
            && i.rect[1] >= rect[1] - 2.0 && i.rect[1] < bottom(rect))
        .map(|i| i.fill)
        .unwrap_or_else(|| panic!("no glyph in {rect:?}"))
}

fn near(a: [f32; 4], b: Color, what: &str) {
    let b = b.premul(1.0);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 4e-3), "{what}: {a:?} against Electron's {b:?}");
}

/// The box an element's own fill and border draw in, if it draws one: (fill, border).
fn painted(rt: &Runtime<State>, rect: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
    rt.instances.iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.params[1] != rune::render::KIND_GLYPH
            && (i.fill[3] > 0.0 || i.border[3] > 0.0))
        .map(|i| (i.fill, i.border))
}

fn point_at(rt: &mut Runtime<State>, rect: [f32; 4]) {
    rt.pointer_move(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    settle(rt);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

// `.lc-project__head` (shell.css:20415 at 3f8b2e0b2) around `.lc-project__name` (:20437), Sidebar.tsx:685-788: a
// heading is 14 UI words, weight 400, in its own case, 8 16 4 around it; muted, and Needs you amber (`lc-tone-amber`).
#[test]
fn the_list_headings_are_electrons_project_heads() {
    let pad = sides(&css(".lc-project__head", "padding"));
    let size = length(&css(".lc-project__head", "font-size"));
    let weight: f32 = css(".lc-project__name", "font-weight").parse().unwrap();
    assert_eq!((pad, size, weight), ([8.0, 16.0, 4.0, 16.0], 14.0, 400.0), "Electron's values, as read");
    let muted = colour(&css(".lc-project__head", "color"));
    let amber = colour(&css(".lc-tone-amber.lc-tone-amber", "color"));
    let mut s = one("m_a", "Alpha");
    conversation(&mut s, "m_b", "Bravo");
    conversation(&mut s, "m_w", "Waiting one").waiting_question = Some("Which folder?".into());
    s.org.pins = vec!["m_b".into()];
    let rt = draw(s);
    for (key, words, ink) in [("sidebar-needs-you", "Needs you", amber), ("sidebar-head-pinned", "Pinned", muted),
        ("sidebar-head-rest", "Recents", muted)]
    {
        let head = info(&rt, key).rect;
        let said = words_in(&rt, words, head);
        close(said.rect[0] - head[0], pad[3], &format!("{words}: in from the left"));
        close(said.rect[1] - head[1], pad[0], &format!("{words}: under the top"));
        close(bottom(head) - bottom(said.rect), pad[2], &format!("{words}: over the bottom"));
        as_wide(said.rect[2], measured(words, ui(size, weight)), &format!("{words}: 14 UI words"));
        assert_eq!(said.text_color, Some(ink), "{words}");
    }
}

// `.lc-convlist` and `.lc-convgroup` (shell.css:19900,20383 at 3f8b2e0b2) set no gap, and a heading's words sit on the
// body's line height: every heading and row starts where the one before it ends, however many are pinned.
#[test]
fn the_lists_headings_and_rows_touch() {
    assert!(!SHELL_CSS.split(".lc-convgroup {").nth(1).unwrap().split('}').next().unwrap().contains("gap"), "as read");
    let mut s = one("m_a", "Alpha");
    conversation(&mut s, "m_b", "Bravo");
    conversation(&mut s, "m_c", "Charlie");
    conversation(&mut s, "m_w", "Waiting one").waiting_question = Some("Which folder?".into());
    s.org.pins = vec!["m_b".into(), "m_c".into()];
    let rt = draw(s);
    let mut drawn: Vec<_> = ["sidebar-needs-you", "recent-m_w", "sidebar-head-pinned", "recent-m_b", "recent-m_c",
        "sidebar-head-rest", "recent-m_a"].map(|key| (key, info(&rt, key).rect)).into();
    drawn.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    for pair in drawn.windows(2) {
        close(pair[1].1[1], bottom(pair[0].1), &format!("{} after {}", pair[1].0, pair[0].0));
    }
    let line = length(&css(".lc-project__head", "font-size")) * crate::look::type_::LEADING;
    for key in ["sidebar-needs-you", "sidebar-head-pinned", "sidebar-head-rest"] {
        close(info(&rt, key).rect[3], 8.0 + line + 4.0, key);
    }
}

// `.lc-conv { color: var(--lc-text-secondary) }` (shell.css:19913 at 3f8b2e0b2), `:hover` raises it to text-name
// (:19933): an idle title is the quieter grey until the pointer is on its row.
#[test]
fn an_idle_title_is_text_secondary_until_the_pointer_is_on_its_row() {
    let rest = colour(&css(".lc-conv", "color"));
    let lit = colour(&css(".lc-conv:hover", "color"));
    assert_eq!((rest, lit), (colour("var(--lc-text-secondary)"), colour("var(--lc-text-name)")), "as read");
    let mut rt = draw(one("quick", "A quick check"));
    let title = info(&rt, "conversation-title-quick");
    assert_eq!(title.text_color, Some(rest));
    near(ink(&rt, title.rect), rest, "at rest");
    let target = info(&rt, "recent-quick").rect;
    point_at(&mut rt, target);
    near(ink(&rt, info(&rt, "conversation-title-quick").rect), lit, "under the pointer");
}

// `.lc-conv { border-radius: var(--lc-radius-control) }` (shell.css:19913 at 3f8b2e0b2).
#[test]
fn a_row_rounds_at_the_control_radius() {
    let radius = length(&css(".lc-conv", "border-radius"));
    assert_eq!(radius, 7.0, "as read");
    let rt = draw(one("quick", "A quick check"));
    assert_eq!(info(&rt, "recent-quick").radius, radius);
}

fn comparison(id: &str, a: &str, b: &str) -> locust_core::compare::Compare {
    use locust_core::compare::{Compare, CompareRoute, CompareSlot, CompareSlotId};
    let slot = |slot, route, mission: &str| CompareSlot { slot, route, mission_ids: vec![mission.into()], refused: None,
        retried: Vec::new(), folder: None };
    Compare { compare_id: id.into(), teammate_id: None, prompt: "Add a discount code field.".into(), created_at: AT.into(),
        slots: vec![slot(CompareSlotId::A, CompareRoute::new("claude", "fable"), a),
            slot(CompareSlotId::B, CompareRoute::new("codex", "gpt-6-astra"), b)],
        changes: false, changes_in: None, blind: false, kept: None, judge: None, base: None, rerun_of: None,
        reruns: Vec::new(), settled: false, point_drafts: Vec::new() }
}

// `.lc-conv__vs` (shell.css:15157 at 3f8b2e0b2), Sidebar.tsx:1016 `<span className="lc-conv__vs lc-mono">vs</span>`:
// a boxed mono "vs" before the title, 10, text-primary, a 1 lime-border edge, radius 4, 0 4 inside it.
#[test]
fn a_comparison_wears_a_boxed_vs_before_its_title() {
    let size = length(&css(".lc-conv__vs", "font-size"));
    let ink = colour(&css(".lc-conv__vs", "color"));
    let edge = css(".lc-conv__vs", "border");
    let (edge_width, edge_colour) = edge.split_once(" solid ").unwrap();
    let radius = length(&css(".lc-conv__vs", "border-radius"));
    let pad = sides(&css(".lc-conv__vs", "padding"));
    let mut s = one("m_vs", "Add a discount code field.");
    conversation(&mut s, "m_vs_b", "Add a discount code field.");
    s.compare.compares.push(comparison("cmp_one", "m_vs", "m_vs_b"));
    let rt = draw(s);
    let vs = info(&rt, "conversation-vs-m_vs");
    let title = info(&rt, "conversation-title-m_vs").rect;
    assert_eq!(vs.text.as_deref(), Some("vs"));
    assert_eq!(vs.label.as_deref(), Some("A comparison"), "Sidebar.tsx:1016 aria-label");
    assert!(right(vs.rect) <= title[0], "before the title: {:?}, {title:?}", vs.rect);
    assert_eq!(vs.text_color, Some(ink));
    assert_eq!((vs.border_width, vs.border), (length(edge_width), colour(edge_colour)));
    assert_eq!(vs.radius, radius);
    let font = ui(size, 400.0).mono();
    as_wide(vs.rect[2], measured("vs", font) + pad[1] + pad[3] + 2.0 * length(edge_width), "10 mono, 4 a side, the edge");
}

// Sidebar.tsx:1011-1026: before the title, a routine's clock, then "vs", then an app's plug.
#[test]
fn the_marks_before_a_title_go_clock_then_vs_then_plug() {
    let mut s = one("m_rt", "A routine's comparison");
    {
        let run = s.ledger_summaries.get_mut("m_rt").unwrap();
        run.started_by_kind = Some("routine".into());
        run.started_by_routine = Some("rt_gone".into());
    }
    conversation(&mut s, "m_rt_b", "A routine's comparison");
    conversation(&mut s, "m_app", "An app's comparison").started_by_kind = Some("mcp".into());
    conversation(&mut s, "m_app_b", "An app's comparison").started_by_kind = Some("mcp".into());
    s.compare.compares.push(comparison("cmp_rt", "m_rt", "m_rt_b"));
    s.compare.compares.push(comparison("cmp_app", "m_app", "m_app_b"));
    let rt = draw(s);
    let clock = info(&rt, "conversation-routine-m_rt").rect;
    let vs = info(&rt, "conversation-vs-m_rt").rect;
    assert!(right(clock) <= vs[0] + 2.5 && vs[0] < info(&rt, "conversation-title-m_rt").rect[0], "clock, vs, title");
    let vs = info(&rt, "conversation-vs-m_app").rect;
    let plug = info(&rt, "conversation-app-m_app").rect;
    assert!(right(vs) <= plug[0] && plug[0] < info(&rt, "conversation-title-m_app").rect[0], "vs, plug, title");
}

// Sidebar.tsx:1034 `<span className="lc-conv__age lc-mono lc-conv__oncall"><Icon name="waveform" size={11} />on a
// call</span>`; `.lc-conv__age` (shell.css:19958 at 3f8b2e0b2) mono caption, muted; `.lc-conv__oncall` (:19972) gap 4.
// The row puts this in its age's slot while a call is in it (b09_live_call_tests.rs and voice_panel_tests.rs draw that
// on a live call); a call can only be made inside voice_panel.rs, so the mark is drawn here as the row builds it.
#[test]
fn on_a_call_is_a_waveform_and_mono_caption_words() {
    let size = length(&css(".lc-conv__age", "font-size"));
    let ink = colour(&css(".lc-conv__age", "color"));
    let gap = length(&css(".lc-conv__oncall", "gap"));
    let mut rt = Runtime::with_text((), |_, _| on_a_call(&crate::look::controls::Look::new(true), "m_x"),
        (200.0, 40.0), Env::new(true, 1.0), fonts());
    rt.frame(0.0);
    let find = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let icon = find("conversation-call-icon-m_x");
    let words = find("conversation-on-call-m_x");
    assert_eq!((icon.rect[2], icon.rect[3]), (11.0, 11.0), "Sidebar.tsx:1034 size={{11}}");
    assert_eq!(words.text.as_deref(), Some("on a call"));
    close(words.rect[0] - right(icon.rect), gap, "4 between");
    as_wide(words.rect[2], measured("on a call", ui(size, 400.0).mono()), "mono caption");
    assert_eq!(words.text_color, Some(ink));
}

// Sidebar.tsx:1048 `title="Actions — including Save as routine"`.
#[test]
fn the_rows_menu_names_save_as_routine_on_hover() {
    let mut rt = draw(one("quick", "A quick check"));
    let (x, y) = rt.find("recent-quick").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.05);
    assert_eq!(info(&rt, "org-menu-open-quick").help.as_deref(), Some("Actions — including Save as routine"));
}

fn background_run(id: &str, state: locust_core::claude_background::BackgroundState) -> locust_core::claude_background::BackgroundRun {
    locust_core::claude_background::BackgroundRun { account: None, id: id.into(), session_id: None, folder: "/work".into(),
        prompt: "Tidy the docs".into(), started_at: AT.into(), conversation: None, teammate_id: None, model: None, state,
        waiting_for: None, name: None, brought_in: None, not_brought_in: None }
}

fn with_background() -> State {
    use locust_core::claude_background::BackgroundState::{Blocked, Done, Unknown, Working};
    let mut s = one("quick", "A quick check");
    s.background_runs.runs = vec![background_run("bg_1", Working), background_run("bg_2", Blocked),
        background_run("bg_3", Unknown), background_run("bg_4", Done)];
    s
}

// Sidebar.tsx:1190-1198 and App.tsx:9401-9402: while any background run is kept, "In the background" sits under the
// places with the runs still working, blocked or unknown counted, and opens the workroom's background panel.
#[test]
fn in_the_background_counts_the_live_runs_and_opens_their_panel() {
    let mut rt = draw(with_background());
    let place = info(&rt, "sidebar-place-background");
    assert_eq!(place.help.as_deref(), Some("In the background — Claude turns that keep going if you close Locust"));
    words_in(&rt, "In the background", place.rect);
    assert_eq!(info(&rt, "sidebar-background-count").text.as_deref(), Some("3"), "working, blocked, unknown");
    rt.update(|s, _| s.cloud.open = true);
    rt.frame(0.1);
    let (x, y) = rt.find("sidebar-place-background").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    assert!(rt.state.background_runs.open, "the panel opens");
    assert!(!rt.state.cloud.open, "the cloud panel shuts");
    assert!(draw(one("quick", "A quick check")).find("sidebar-place-background").is_none(), "no runs, no place");
}

// `.lc-sidebar__nav.lc-sidebar__places` (shell.css:9562 at 3f8b2e0b2) 4 6 6, whose padding-top beats
// `.lc-sidebar__places--pinned`'s 0 (:9623, one class against two); `.lc-sidebar__places button` (:9589) 6 3, gap 4,
// text-secondary; `--pinned button` (:9631) 6 on the left; `> button` (:25957) 12 words; a 14 icon (Sidebar.tsx:1194);
// `.lc-sidebar__count` (:9638) muted, 4 from the end; `:hover` (:9617) text-primary and no fill.
#[test]
fn a_pinned_place_is_a_places_button() {
    let bar = sides(&css(".lc-sidebar__nav.lc-sidebar__places", "padding"));
    let pad = sides(&css(".lc-sidebar__places button", "padding"));
    let left = length(&css(".lc-sidebar__places--pinned button", "padding-left"));
    let gap = length(&css(".lc-sidebar__places button", "gap"));
    let size = length(&css(".lc-sidebar__nav.lc-sidebar__places > button", "font-size"));
    let rest = colour(&css(".lc-sidebar__places button", "color"));
    let lit = colour(&css(".lc-sidebar__places button:hover", "color"));
    let count_ink = colour(&css(".lc-sidebar__count", "color"));
    let count_right = length(&css(".lc-sidebar__count", "padding-right"));
    assert_eq!(css(".lc-sidebar__places button", "background"), "transparent");
    let mut rt = draw(with_background());
    let row = info(&rt, "sidebar-place-background-row").rect;
    let button = info(&rt, "sidebar-place-background").rect;
    close(button[0] - row[0], bar[3], "6 in");
    close(button[1] - row[1], bar[0], "4 above");
    close(bottom(row) - bottom(button), bar[2], "6 under");
    let words = words_in(&rt, "In the background", button);
    let icon = rt.elements().into_iter().find(|e| e.role == "icon" && inside(e.rect, button))
        .or_else(|| rt.elements().into_iter().find(|e| e.text.is_none() && e.key.is_none() && inside(e.rect, button)
            && e.rect[2] == e.rect[3] && e.rect[2] > 0.0 && e.rect[0] < words.rect[0]))
        .expect("an icon before the words");
    assert_eq!((icon.rect[2], icon.rect[3]), (14.0, 14.0), "Sidebar.tsx:1194 size={{14}}");
    close(icon.rect[0] - button[0], left, "6 before the icon");
    close(words.rect[0] - right(icon.rect), gap, "4 between icon and words");
    close(bottom(button) - bottom(icon.rect).max(bottom(words.rect)), pad[2], "6 under the words");
    as_wide(words.rect[2], measured("In the background", ui(size, 400.0)), "12 words");
    assert_eq!(words.text_color, Some(rest));
    assert_eq!(icon.text_color.or(Some(icon.fill)), Some(rest), "the icon in the words' colour");
    let count = info(&rt, "sidebar-background-count");
    assert_eq!(count.text_color, Some(count_ink));
    close(right(button) - right(count.rect), pad[1], "the count at the button's end");
    as_wide(count.rect[2], measured("3", ui(size, 400.0)) + count_right, "the count's own 4 after it");
    point_at(&mut rt, button);
    near(ink(&rt, info(&rt, "sidebar-place-background").rect), lit, "under the pointer");
    assert!(painted(&rt, info(&rt, "sidebar-place-background").rect).is_none(), "no fill under the pointer");
}

// Sidebar.tsx:1200-1208 and App.tsx:9400: Benchmarks, counted, once a comparison has been run again.
#[test]
fn benchmarks_say_how_many_comparisons_were_run_again() {
    let mut s = one("quick", "A quick check");
    assert!(draw(one("quick", "A quick check")).find("sidebar-place-benchmarks").is_none(), "none run again, no place");
    let mut first = comparison("cmp_first", "m_x", "m_y");
    first.reruns = vec!["cmp_again".into()];
    let mut again = comparison("cmp_again", "m_x2", "m_y2");
    again.rerun_of = Some("cmp_first".into());
    s.compare.compares = vec![first, again];
    let rt = draw(s);
    assert_eq!(info(&rt, "sidebar-place-benchmarks").help.as_deref(),
        Some("Benchmarks — every comparison you ran again, and which model leads it"));
    assert_eq!(info(&rt, "sidebar-benchmarks-count").text.as_deref(), Some("1"));
}

// `.lc-sidebar__nav.lc-sidebar__places` (shell.css:9562 at 3f8b2e0b2) 4 6 6, straight under `.lc-search` (no margin
// under it, :276); `.lc-sidebar__places button:hover` (:9617) text-primary.
#[test]
fn the_places_stand_4_under_the_search_and_brighten_under_the_pointer() {
    let bar = sides(&css(".lc-sidebar__nav.lc-sidebar__places", "padding"));
    assert_eq!(sides(&css(".lc-search", "margin"))[2], 0.0, "no margin under the search");
    let rest = colour(&css(".lc-sidebar__places button", "color"));
    let lit = colour(&css(".lc-sidebar__places button:hover", "color"));
    let mut rt = draw(one("quick", "A quick check"));
    let search = info(&rt, "sidebar-search-box").rect;
    let places = info(&rt, "sidebar-places").rect;
    let conversations = info(&rt, "sidebar-place-conversations").rect;
    close(places[1], bottom(search), "the bar starts where the search ends");
    close(conversations[1] - places[1], bar[0], "4 above the places");
    close(bottom(places) - bottom(conversations), bar[2], "6 under");
    // `flex: 1 1 auto` (:9592): each place gets a third of the spare room, its word centred in it, 6 in at each end.
    assert_eq!(css(".lc-sidebar__places button", "flex"), "1 1 auto");
    let rooms = info(&rt, "sidebar-place-rooms").rect;
    let routines = info(&rt, "sidebar-place-routines").rect;
    // The places fill the bar, so the line on Rooms' and Routines' left edge (:9584) stands halfway between two words.
    close(conversations[0], places[0] + bar[3], "from the bar's own padding");
    close(rooms[0], right(conversations), "one place ends where the next begins");
    close(routines[0], right(rooms), "one place ends where the next begins");
    close(right(routines), right(places) - bar[1], "to the bar's own padding");
    let room = |words: &str, place: [f32; 4], line: f32| {
        let drawn = words_in(&rt, words, place).rect;
        // The 14 icon and its 4 gap stand before the word, inside the line and 3 of padding.
        let before = drawn[0] - 18.0 - place[0] - line;
        close(before, right(place) - right(drawn), "the word is centred in its place");
        before
    };
    let sixth = room("Conversations", conversations, 0.0);
    close(room("Rooms", rooms, 1.0), sixth, "the same room beside every word");
    close(room("Routines", routines, 1.0), sixth, "the same room beside every word");
    assert_eq!(css(".lc-sidebar__places button + button", "border-radius"), "0", "a straight line");
    near(ink(&rt, words_in(&rt, "Rooms", rooms).rect), rest, "at rest");
    point_at(&mut rt, rooms);
    near(ink(&rt, words_in(&rt, "Rooms", info(&rt, "sidebar-place-rooms").rect).rect), lit, "under the pointer");
}

// `.lc-search` (shell.css:276 at 3f8b2e0b2): 14 in from each side; Sidebar.tsx:1098 `<Icon name="search" size={13} />`.
#[test]
fn the_search_stands_14_in_with_a_13_magnifier() {
    let margin = sides(&css(".lc-search", "margin"));
    let rt = draw(one("quick", "A quick check"));
    let column = info(&rt, "sidebar-places").rect;
    let search = info(&rt, "sidebar-search-box").rect;
    close(search[0] - column[0], margin[3], "14 from the left");
    close(right(column) - right(search), margin[1], "14 from the right");
    let field = info(&rt, "sidebar-search").rect;
    assert!(rt.elements().into_iter().any(|e| inside(e.rect, search) && e.rect[2] == 13.0 && e.rect[3] == 13.0
        && right(e.rect) <= field[0]), "a 13 magnifier before the field");
}

// case: ${wrapper} shows focus
// case: shows focus as a glow on the two fields, not a hard outline
// case: lets focus win over hover, which needs source order at equal specificity
// `.lc-search:hover` (shell.css:301 at 3f8b2e0b2) `--lc-border-hover`; `:focus-within` (:305) `--lc-focus-edge` and
// `0 0 0 3px var(--lc-focus-glow)`, written after the hover rule so it wins while the pointer is there too.
#[test]
fn the_search_edge_lifts_on_hover_and_glows_with_focus() {
    let rest = colour(&css(".lc-search", "border").split_once(" solid ").unwrap().1.to_owned());
    let hover = colour(&css(".lc-search:hover", "border-color"));
    let focus = colour(&css(".lc-search:focus-within", "border-color"));
    let shadow = css(".lc-search:focus-within", "box-shadow");
    let glow = shadow.trim_start_matches("0 0 0 ");
    let (glow_width, glow_colour) = glow.split_once(' ').unwrap();
    let (glow_width, glow_colour) = (length(glow_width), colour(glow_colour));
    assert!(SHELL_CSS.find("\n.lc-search:hover {").unwrap() < SHELL_CSS.find("\n.lc-search:focus-within {").unwrap());
    let glows = |rt: &Runtime<State>| rt.instances.iter()
        .any(|i| i.fill == [0.0; 4] && i.params[0] == glow_width && i.border == glow_colour.premul(1.0));
    let mut rt = draw(one("quick", "A quick check"));
    let edge = |rt: &Runtime<State>| painted(rt, info(rt, "sidebar-search-box").rect).expect("the box").1;
    near(edge(&rt), rest, "at rest");
    assert!(!glows(&rt), "no glow at rest");
    let search = info(&rt, "sidebar-search-box").rect;
    point_at(&mut rt, search);
    near(edge(&rt), hover, "under the pointer");
    let (x, y) = rt.find("sidebar-search").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.sidebar_query.focused, "the field has focus");
    near(edge(&rt), focus, "with focus, the pointer still on it");
    assert!(glows(&rt), "a 3 glow of --lc-focus-glow");
    rt.pointer_move(1.0, 899.0);
    settle(&mut rt);
    near(edge(&rt), focus, "with focus, the pointer gone");
}

fn mate(id: &str, name: &str) -> Teammate {
    Teammate { id: id.into(), name: name.into(), role: "Custom".into(), runtime: None, model: None, account: None,
        busy: false, runs_in: "ask".into(), folder: None }
}

/// The number botSizes.ts gives `name`.
fn bot_size(name: &str) -> f32 {
    let key = format!("{name}:");
    let at = BOT_SIZES.find(&key).unwrap_or_else(|| panic!("no {name}"));
    BOT_SIZES[at + key.len()..].split(',').next().unwrap().trim().parse().unwrap()
}

// botSizes.ts:27 `sidebarFaces: 32` in `.lc-faces__one` (shell.css:20119 at 3f8b2e0b2: padding 1, a 1 edge); `.lc-faces`
// (:20109) padding 4 6 6, gap 4.
#[test]
fn the_faces_are_32_in_a_strip_padded_4_6_6() {
    let face = bot_size("sidebarFaces");
    let one_pad = length(&css(".lc-faces__one", "padding"));
    let one_edge = length(css(".lc-faces__one", "border").split_whitespace().next().unwrap());
    let pad = sides(&css(".lc-faces", "padding"));
    let gap = length(&css(".lc-faces", "gap"));
    assert_eq!((face, pad, gap), (32.0, [4.0, 6.0, 6.0, 6.0], 4.0), "as read");
    let mut s = one("quick", "A quick check");
    s.teammates = vec![mate("tm_wren", "Wren"), mate("tm_ada", "Ada")];
    let rt = draw(s);
    let strip = info(&rt, "sidebar-faces").rect;
    let first = info(&rt, "teammate-tm_wren").rect;
    let second = info(&rt, "teammate-tm_ada").rect;
    let outer = face + 2.0 * (one_pad + one_edge);
    assert_eq!((first[2], first[3]), (outer, outer), "a 32 face, 1 inside a 1 edge");
    close(first[0] - strip[0], pad[3], "6 in");
    close(first[1] - strip[1], pad[0], "4 above");
    close(bottom(strip) - bottom(first), pad[2], "6 under");
    close(second[0] - right(first), gap, "4 between");
}

// Sidebar.tsx:1313 and `.lc-faces__team` (shell.css:20145 at 3f8b2e0b2): padding 4 4, gap 4, radius 7, 11.5 UI words,
// muted; `:hover` (:20162) the hover surface and text-secondary; `[aria-current='page']` (:20168) on the Team page, the
// selected surface and text-primary.
#[test]
fn the_team_pill_lifts_on_hover_and_stays_chosen_on_the_team_page() {
    let pad = sides(&css(".lc-faces__team", "padding"));
    let gap = length(&css(".lc-faces__team", "gap"));
    let radius = length(&css(".lc-faces__team", "border-radius"));
    let size = length(&css(".lc-faces__team", "font-size"));
    let rest = colour(&css(".lc-faces__team", "color"));
    let lit = colour(&css(".lc-faces__team:hover", "color"));
    let lit_ground = colour(&css(".lc-faces__team:hover", "background"));
    let chosen = colour(&css(".lc-faces__team[aria-current='page']", "color"));
    let chosen_ground = colour(&css(".lc-faces__team[aria-current='page']", "background"));
    let mut s = one("quick", "A quick check");
    s.teammates = vec![mate("tm_wren", "Wren")];
    let mut rt = draw(s);
    let team = info(&rt, "sidebar-faces-team");
    let words = info(&rt, "sidebar-faces-team-words");
    assert_eq!(team.help, Some(format!("Team ({})", window_keys("Ctrl 2"))), "Sidebar.tsx:1313 title");
    assert_eq!(team.radius, radius);
    close(right(team.rect) - right(words.rect), pad[1], "4 after the words");
    let icon = rt.elements().into_iter().find(|e| inside(e.rect, team.rect) && e.rect[2] == 13.0 && e.rect[3] == 13.0)
        .expect("Sidebar.tsx:1314 a 13 icon");
    close(team.rect[3], pad[0] + icon.rect[3].max(words.rect[3]) + pad[2], "4 above and under");
    close(icon.rect[0] - team.rect[0], pad[3], "4 before the icon");
    close(words.rect[0] - right(icon.rect), gap, "4 between");
    as_wide(words.rect[2], measured("Team", ui(size, 400.0)), "11.5 UI words");
    assert_eq!(words.text_color, Some(rest));
    point_at(&mut rt, team.rect);
    near(ink(&rt, info(&rt, "sidebar-faces-team-words").rect), lit, "words under the pointer");
    near(painted(&rt, info(&rt, "sidebar-faces-team").rect).expect("a surface").0, lit_ground, "surface under the pointer");
    let mut s = one("quick", "A quick check");
    s.teammates = vec![mate("tm_wren", "Wren")];
    crate::people_panel::open(&mut s);
    assert_eq!(crate::page_shown(&s), crate::pages::Page::Team);
    let rt = draw(s);
    assert_eq!(info(&rt, "sidebar-faces-team-words").text_color, Some(chosen), "on the Team page");
    assert_eq!(info(&rt, "sidebar-faces-team").fill, chosen_ground, "the selected surface");
}

// `.lc-faces__clear` (shell.css:20190 at 3f8b2e0b2): margin 0 6 4, padding 4 6, gap 6, radius 7, the hover surface,
// mono caption size in the UI face; `.lc-faces__clearlink:hover` (:20219) text-name.
#[test]
fn the_narrowing_line_is_electrons_and_clear_lifts_under_the_pointer() {
    let margin = sides(&css(".lc-faces__clear", "margin"));
    let pad = sides(&css(".lc-faces__clear", "padding"));
    let radius = length(&css(".lc-faces__clear", "border-radius"));
    let ground = colour(&css(".lc-faces__clear", "background"));
    let size = length(&css(".lc-faces__clear", "font-size"));
    let lit = colour(&css(".lc-faces__clearlink:hover", "color"));
    let mut s = one("m_alpha", "Alpha");
    conversation(&mut s, "m_bravo", "Bravo");
    s.sidebar_query = TextEdit::new("Alpha");
    let mut rt = draw(s);
    let column = info(&rt, "sidebar-places").rect;
    let line = info(&rt, "sidebar-faces-clear");
    let said = info(&rt, "sidebar-faces-clearsaid").rect;
    let link = info(&rt, "sidebar-faces-clearlink");
    close(line.rect[0] - column[0], margin[3], "6 in");
    close(right(column) - right(line.rect), margin[1], "6 from the right");
    close(said[0] - line.rect[0], pad[3], "6 inside");
    close(right(line.rect) - right(link.rect), pad[1], "6 after Clear");
    assert_eq!((line.radius, line.fill), (radius, ground));
    as_wide(link.rect[2], measured("Clear", ui(size, 400.0)), "Clear at 11.5");
    point_at(&mut rt, link.rect);
    near(ink(&rt, info(&rt, "sidebar-faces-clearlink").rect), lit, "Clear under the pointer");
}

// `.lc-sidebar__footer` (shell.css:16975 at 3f8b2e0b2) a 1 hairline over padding 6 8 8; its buttons (:16994) padding
// 7 4, gap 5, 13 words (`--lc-text-description`), radius 7; Sidebar.tsx:2021-2028 14 icons and their titles.
#[test]
fn the_footer_buttons_are_electrons() {
    let pad = sides(&css(".lc-sidebar__footer", "padding"));
    let edge = length(css(".lc-sidebar__footer", "border-top").split_whitespace().next().unwrap());
    let button = sides(&css(".lc-sidebar__footer button", "padding"));
    let gap = length(&css(".lc-sidebar__footer button", "gap"));
    let size = length(&css(".lc-sidebar__footer button", "font-size"));
    let radius = length(&css(".lc-sidebar__footer button", "border-radius"));
    assert_eq!((pad, button, gap, size), ([6.0, 8.0, 8.0, 8.0], [7.0, 4.0, 7.0, 4.0], 5.0, 13.0), "as read");
    let rt = draw(one("quick", "A quick check"));
    let footer = info(&rt, "sidebar-footer").rect;
    let settings = info(&rt, "sidebar-footer-settings");
    let board = info(&rt, "sidebar-footer-board");
    assert_eq!(settings.help, Some(format!("Settings ({})", window_keys("Ctrl 3"))));
    assert_eq!(board.help.as_deref(), Some("Board — every conversation by what it needs from you"));
    close(settings.rect[0] - footer[0], pad[3], "8 in");
    close(settings.rect[1] - footer[1], edge + pad[0], "the hairline and 6 above");
    close(bottom(footer) - bottom(settings.rect), pad[2], "8 under");
    assert_eq!(settings.radius, radius);
    let words = words_in(&rt, "Settings", settings.rect);
    close(words.rect[0] - settings.rect[0], button[3] + 14.0 + gap, "4, a 14 icon, 5");
    as_wide(words.rect[2], measured("Settings", ui(size, 400.0)), "13 words");
    close(settings.rect[3], button[0] + words.rect[3].max(14.0) + button[2], "7 above and under");
}

// The scroller (shell.css:18185-18211 at 3f8b2e0b2), "The scroller, everywhere": `* { scrollbar-color:
// var(--lc-scroll-thumb) transparent }`, no trough; `::-webkit-scrollbar { width: 10px }` and a thumb with a 3 clear
// border each side, so it paints 4 wide; `--lc-scroll-thumb` at rest, `--lc-scroll-thumb-hover` under the pointer.

/// The thumb's painted width and its two colours, as the stylesheet gives them.
fn electrons_thumb() -> (f32, Color, Color) {
    assert_eq!(css("*", "scrollbar-color"), "var(--lc-scroll-thumb) transparent");
    let bar = length(&css("::-webkit-scrollbar", "width"));
    let edge = css("::-webkit-scrollbar-thumb", "border");
    assert!(edge.ends_with(" solid transparent"), "{edge}");
    let width = bar - 2.0 * length(edge.split_whitespace().next().unwrap());
    let rest = colour(&css("::-webkit-scrollbar-thumb", "background-color"));
    let lit = colour(&css("::-webkit-scrollbar-thumb:hover", "background-color"));
    assert_eq!((width, rest, lit), (4.0, colour("var(--lc-scroll-thumb)"), colour("var(--lc-scroll-thumb-hover)")), "as read");
    (width, rest, lit)
}

fn thumb(rt: &Runtime<State>) -> Option<[f32; 4]> {
    rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("thumb") && e.rect[2] > 0.0 && e.rect[3] > 0.0 && e.opacity > 0.0)
        .map(|e| e.rect)
}

/// Sixty conversations, scroll bars shown always (as a mouse user's system has them), scrolled a little.
fn long_list() -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    for i in 0..60 {
        conversation(&mut s, &format!("m_{i:02}"), &format!("Conversation {i}"));
    }
    let mut rt = draw(s);
    rt.set_system_scroll_bars(rune::ScrollBars::Always);
    settle(&mut rt);
    let list = info(&rt, "team-list").rect;
    rt.wheel(list[0] + 40.0, list[1] + 40.0, -200.0);
    settle(&mut rt);
    rt
}

#[test]
fn a_list_that_fits_shows_no_thumb() {
    let mut rt = draw(one("quick", "A quick check"));
    rt.set_system_scroll_bars(rune::ScrollBars::Always);
    settle(&mut rt);
    assert!(thumb(&rt).is_none());
}

#[test]
fn a_long_list_shows_a_thumb_painted_4_wide_at_rest_and_under_the_pointer() {
    let (width, _, _) = electrons_thumb();
    let mut rt = long_list();
    let list = info(&rt, "team-list").rect;
    let at = thumb(&rt).expect("a thumb on the long list");
    assert!(inside(at, list), "on the list: {at:?} in {list:?}");
    close(at[2], width, "at rest");
    point_at(&mut rt, at);
    close(thumb(&rt).expect("the thumb under the pointer")[2], width, "under the pointer");
}

#[test]
fn the_thumb_is_the_scroll_thumb_colour_at_rest() {
    let (_, rest, _) = electrons_thumb();
    let rt = long_list();
    near(painted(&rt, thumb(&rt).expect("a thumb")).expect("the thumb paints").0, rest, "at rest");
}

#[test]
fn the_thumb_lifts_to_the_hover_colour_under_the_pointer() {
    let (_, _, lit) = electrons_thumb();
    let mut rt = long_list();
    let at = thumb(&rt).expect("a thumb");
    point_at(&mut rt, at);
    near(painted(&rt, thumb(&rt).expect("a thumb")).expect("the thumb paints").0, lit, "under the pointer");
}

// shell.css:29,16975,20232,20278 at 3f8b2e0b2: footer buttons inherit 1.55 leading, and `.lc-sidebar__nav .lc-connected`
// centres the ready count in the spare track inside the sidebar's right border.
#[test]
fn the_footer_ready_count_centres_in_its_track_with_electrons_leading() {
    let mut s = State::default();
    crate::scenes::empty_scene(&mut s);
    let rt = draw(s);
    let footer = info(&rt, "sidebar-footer").rect;
    let board = info(&rt, "sidebar-footer-board").rect;
    let ready = info(&rt, "sidebar-ready").rect;
    let settings_words = words_in(&rt, "Settings", info(&rt, "sidebar-footer-settings").rect);
    close(settings_words.rect[3], 13.0 * type_::LEADING, "13px footer text inherits 1.55 leading");
    let track_left = right(board) + FOOTER_ROW_GAP;
    let track_right = right(footer) - (FOOTER_SIDE + 1.0);
    let want_left = track_left + (track_right - track_left - ready[2]) / 2.0;
    close(ready[0], want_left, "ready count centred in spare footer track");
}

fn list_during_conversation_open(
    dark: bool, smoothing: rune::FontSmoothing, size: (f32, f32), scrolled: bool, put_away: bool,
) -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    s.appearance = Some(dark);
    s.teammates.push(Teammate {
        id: "tm_still".into(), name: "Still".into(), role: "Custom".into(), runtime: None, model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    for i in 0..60 {
        s.recent.push(ConversationRow {
            id: format!("still-{i:02}"), title: format!("Conversation {i:02}"), teammate: "Still".into(),
            started_by: "native".into(), state: "completed".into(), updated: AT.into(),
        });
    }
    s.conversations.insert("tm_still".into(), Conversation {
        conversation_id: Some("still-00".into()), turns: vec![("You".into(), "Conversation 00".into())],
    });
    if put_away {
        s.org.settled.insert("still-00".into(), crate::settled::SettledEntry {
            at: "2026-11-29T00:00:00Z".into(), until: None,
        });
    }
    let mut text_system = fonts();
    text_system.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(s, |s, _| sidebar(s, &Palette::new(s.appearance.unwrap_or(true))), size, Env::new(dark, 1.0), text_system);
    if scrolled {
        rt.frame(0.0);
        // A fractional starting offset so the anchor row at the top straddles the viewport edge.
        rt.update(|_, tx| tx.scroll_to_instant("team-list", 0.0, 135.0));
    }
    settle(&mut rt);
    rt
}

fn click_and_watch_sidebar(
    rt: &mut Runtime<State>, target: &str, witness: &str,
) {
    let row_at = info(rt, &format!("conversation-open-{target}")).rect;
    assert!(inside(row_at, info(rt, "team-list").rect), "the clicked row starts wholly visible");
    let first_at = info(rt, &format!("recent-{witness}")).rect;
    let (x, y) = (row_at[0] + row_at[2] * 0.4, row_at[1] + row_at[3] * 0.5);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
        assert_eq!(info(rt, &format!("conversation-open-{target}")).rect, row_at, "the selected row stayed still");
        assert_eq!(info(rt, &format!("recent-{witness}")).rect, first_at, "the first visible row stayed still");
    }
    assert_eq!(rt.state.conversations["tm_still"].conversation_id.as_deref(), Some(target), "the real press opened it");
    rt.pointer_leave();
    settle(rt);
    assert!(!rt.frame(1.0 / 60.0), "a still sidebar asks for no more frames");
}

// case: Sidebar.tsx:901–912; opening a visible conversation does not move the list.
#[test]
fn opening_a_visible_sidebar_row_keeps_its_position_and_the_row_at_the_top() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
                let mut rt = list_during_conversation_open(dark, smoothing, size, false, false);
                click_and_watch_sidebar(&mut rt, "still-08", "still-00");
                let mut rt = list_during_conversation_open(dark, smoothing, size, true, false);
                click_and_watch_sidebar(&mut rt, "still-08", "still-04");
            }
        }
    }
}

// case: Sidebar.tsx:549–552 and shell.css:333–341; an open put-away row disappears above the reader without a jump.
#[test]
fn opening_a_visible_sidebar_row_anchors_the_list_when_a_put_away_row_above_it_disappears() {
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
                let mut rt = list_during_conversation_open(dark, smoothing, size, true, true);
                assert!(rt.find("recent-still-00").is_some(), "the currently open row is still listed before the click");
                click_and_watch_sidebar(&mut rt, "still-08", "still-04");
                assert!(rt.find("recent-still-00").is_none(), "the old conversation returns to Put away");
            }
        }
    }
}

// apps/desktop/src/renderer/src/a-team-card-says-what-it-waits-on.test.tsx:82–86;
// Sidebar.tsx:1313, shell.css .lc-faces__team[aria-current='page'].
// case: is current only on the Team screen, with the existing selected surface
#[test]
fn the_team_pill_has_the_selected_surface_on_team_and_not_elsewhere() {
    use crate::pages::Page;
    let chosen = colour(&css(".lc-faces__team[aria-current='page']", "color"));
    let chosen_ground = colour(&css(".lc-faces__team[aria-current='page']", "background"));
    let rest = colour(&css(".lc-faces__team", "color"));
    for page in [Page::Team, Page::Home, Page::Missions, Page::Settings, Page::Board] {
        let mut s = one("quick", "A quick check");
        s.teammates = vec![mate("tm_wren", "Wren")];
        crate::pages::show(&mut s, page);
        let rt = draw(s);
        let button = info(&rt, "sidebar-faces-team");
        assert_eq!(button.role, "button");
        assert_eq!(button.label.as_deref(), Some("Team"));
        let tree = rt.accessibility_tree();
        let (_, accessible_team) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some("sidebar-faces-team")).expect("the Team navigation control is exposed");
        assert_eq!(accessible_team.aria_current(), (page == Page::Team).then_some(rune::accesskit::AriaCurrent::Page),
            "Team is semantically current only on the Team page");
        assert_eq!(info(&rt, "sidebar-faces-team-words").text_color, Some(if page == Page::Team { chosen } else { rest }), "Team ink follows the current page");
        assert_eq!(button.fill == chosen_ground, page == Page::Team, "Team selected surface follows the current page");
    }
}

// shell.css:19933–19941 and 20081–20089: focus reveals Actions without lighting the old row.
#[test]
fn the_sidebar_focus_stays_on_the_pressed_row_when_another_conversation_opens() {
    for dark in [true, false] {
        let mut rt = list_during_conversation_open(dark, rune::FontSmoothing::On, (1215.0, 800.0), false, false);
        click_and_watch_sidebar(&mut rt, "still-01", "still-00");
        rt.update(|s, tx| {
            let other = s.recent.iter().find(|row| row.id == "still-02").unwrap().clone();
            open_recent(s, other, tx);
        });
        settle(&mut rt);
        let p = Palette::new(dark);
        let l = crate::window_glass::sidebar_look(&rt.state, dark);
        assert_eq!(rt.painted_fill("recent-still-01"), Some(crate::window_glass::sidebar_row_ground(&rt.state, &p)));
        assert_eq!(rt.painted_fill("conversation-open-still-01"), Some(Color::TRANSPARENT));
        assert_eq!(rt.painted_fill("recent-still-02"), Some(l.c("bg-selected")));
        assert_eq!(info(&rt, "org-menu-open-still-01").opacity, 1.0, "Actions still follows focus");
        let (x, y) = rt.find("conversation-open-still-02").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(rt.painted_fill("conversation-open-still-02"), Some(Color::TRANSPARENT), "selection wins over hover");
    }
}

// Electron shell.css:20119–20127 and tokens.css:1007–1015 reserve the wash for hover and the ring for focus.
#[test]
fn a_focused_sidebar_face_keeps_its_ring_without_the_hover_wash() {
    let mut s = one("quick", "A quick check");
    s.teammates = vec![mate("tm_wren", "Wren"), mate("tm_ada", "Ada")];
    let mut rt = draw(s);
    rt.set_tab_visits_controls(true);
    let key = "teammate-tm_wren";
    let rest = rt.painted_fill(key);
    for _ in 0..30 {
        if info(&rt, key).focused { break; }
        rt.key(rune::Key::Tab.into());
        rt.frame(0.016);
    }
    settle(&mut rt);
    assert!(info(&rt, key).focus_visible);
    assert_eq!(rt.painted_fill(key), rest);
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert!(info(&rt, key).hover > 0.99, "an unselected face still takes pointer hover");
}

// Electron App.tsx:9477–9480,9544–9550 clears the picked teammate on Home.
#[test]
fn going_home_turns_off_the_last_teammate_face_while_the_turn_keeps_running() {
    let mut s = State::default();
    crate::team_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.selected = 0;
    let id = s.teammates[0].id.clone();
    s.flight = Some(crate::Flight {
        teammate_id: id.clone(), conversation_id: None, header: None, after_tip: None, message: None,
    });
    let key = format!("teammate-{id}");
    let mut rt = draw(s);
    let selected = crate::window_glass::sidebar_look(&rt.state, true).c("bg-selected");
    assert_eq!(info(&rt, &key).fill, selected);
    rt.update(|s, _| crate::rail::go_home(s));
    settle(&mut rt);
    assert!(rt.state.flight.is_none(), "what is typed next is not a reply to it");
    assert!(!rt.state.stopping.is_pending() && rt.state.stopping_turn.is_none(), "Home leaves the running turn alone");
    assert_ne!(info(&rt, &key).fill, selected, "Home clears the painted selection");
}

// Sidebar.tsx:1168–1179 and 1183–1205 — six ordinary wide-place buttons.
// tokens.css:1007–1015: a keyboard-only 2px border 2px outside the element.
// The optional rows have held synthetic receipts; touching them would
// invoke a provider in a real window, so this test tabs through them only.
#[inline(never)]
fn job243_wide_places_state()->State{
    let mut s=with_background();
    s.layout_pref="wide".into();
    s.browser.initialized=true;
    let mut first=comparison("cmp_job243_first","m_a","m_b");
    first.reruns=vec!["cmp_job243_again".into()];
    let mut again=comparison("cmp_job243_again","m_a2","m_b2");
    again.rerun_of=Some("cmp_job243_first".into());
    s.compare.compares=vec![first,again];
    s.cloud.codex.tasks.push(locust_core::cloud_tasks::CloudTask {
        task_id:"task_job243_fixture".into(),url:"https://chatgpt.com/codex/tasks/task_job243_fixture".into(),
        runtime:"codex".into(),repo:"fixture/widgets".into(),branch:None,prompt:"Sample page".into(),
        folder:"/tmp/fixture".into(),created_at:AT.into(),teammate_id:None,
        status:locust_core::cloud_tasks::CloudStatus{state:locust_core::cloud_tasks::CloudState::Pending,title:None,added:None,removed:None,files:None},
        applied_at:None,
    });
    s
}

#[inline(never)]
fn job243_wide_places_window()->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::with_text(job243_wide_places_state(),crate::view,(1400.,1000.),Env::new(true,1.),fonts()));
    rt.on_key=Some(crate::on_key);
    rt.frame(0.0);
    rt
}
#[test]
fn job243_c2_task14_all_wide_places_have_actual_keyboard_focus_and_ring(){
    let mut rt=job243_wide_places_window();
    let places=[
        ("sidebar-place-conversations","Conversations",Some(crate::pages::Page::Missions)),
        ("sidebar-place-rooms","Rooms",Some(crate::pages::Page::Rooms)),
        ("sidebar-place-routines","Routines",Some(crate::pages::Page::Routines)),
        ("sidebar-place-cloud-tasks","Cloud tasks",None),
        ("sidebar-place-background","In the background",None),
        ("sidebar-place-benchmarks","Benchmarks",None),
    ];
    for (key,label,page) in places{
        for _ in 0..160 {
            if info(&rt,key).focused{break}
            rt.key(rune::Key::Tab.into());rt.frame(0.016);
        }
        let e=info(&rt,key);
        assert!(e.focused&&e.focus_visible,"{label} must have the keyboard");
        assert_eq!(e.role,"button");
        assert_eq!(e.label.as_deref(),Some(label));
        let bounds=[e.rect[0].round()-4.,e.rect[1].round()-4.,e.rect[2].round()+8.,e.rect[3].round()+8.];
        let ink=crate::look::tokens(true).color("focus-ring").premul(1.);
        assert!(rt.instances.iter().any(|i|(i.params[0]-2.).abs()<0.01
            &&i.border.iter().zip(ink).all(|(a,b)|(a-b).abs()<0.001)
            &&i.rect.iter().zip(bounds).all(|(a,b)|(a-b).abs()<1.01)),"{label} paints Electron's actual focus ring");
        if let Some(page)=page{
            rt.key(rune::Key::Text(" ".into()).into());rt.frame(0.016);
            assert!(crate::pages::is(&rt.state,page),"{label} takes the real keyboard press");
        }
    }
}
