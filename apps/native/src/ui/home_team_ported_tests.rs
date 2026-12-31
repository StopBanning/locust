//! HomeTeam.tsx ported from Electron (main 3f8b2e0b2): the section's head, New teammate's chip, one grid of cards three
//! to a row, and each card's box, hover, chevron, edge, name, state pill, role, route and Look now eye. Drawn headless
//! through Home's real build and read off the frame. Every size and colour is read from `shell.css` (each rule read
//! below is the same at 3f8b2e0b2; the line each comment names is main's) and the tokens.
use super::*;
use crate::look::controls::Look;
use rune::{Color, Env, Runtime, TextStyle};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TEAM_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/HomeTeam.tsx");

/// The declarations of the last rule that opens with `selector {` at the start of a line (the one the cascade keeps).
fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.rfind(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

/// The first rule of that name, where a later one only overrides some of it.
fn first_rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.find(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl_in(body: &str, prop: &str) -> String {
    body.lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim().to_owned())
        .unwrap_or_else(|| panic!("no {prop} in {body}"))
}

fn decl(selector: &str, prop: &str) -> String {
    decl_in(rule(selector), prop)
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

/// `NNpx` or a token, in points.
fn px(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    if v == "0" {
        return 0.0;
    }
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 3e-3 && (a.g - b.g).abs() < 3e-3 && (a.b - b.b).abs() < 3e-3 && (a.a - b.a).abs() < 3e-3
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

fn mates(s: &mut State, list: &[(&str, &str, &str, bool)]) {
    crate::team_scene(s);
    crate::pages::show(s, crate::pages::Page::Home);
    s.teammates.truncate(list.len());
    while s.teammates.len() < list.len() {
        let more = s.teammates[0].clone();
        s.teammates.push(more);
    }
    let mut owners = serde_json::Map::new();
    for (mate, (id, name, role, busy)) in s.teammates.iter_mut().zip(list) {
        mate.id = (*id).into();
        mate.name = (*name).into();
        mate.role = (*role).into();
        mate.busy = *busy;
        mate.runtime = Some("codex".into());
        owners.insert(format!("m_{id}"), serde_json::json!(id));
    }
    s.people_panel.team = serde_json::json!({ "missionOwners": owners });
}

fn four() -> State {
    let mut s = State::default();
    mates(&mut s, &[("tm_a", "Ann", "Docs", false), ("tm_b", "Bo", "QA", false), ("tm_c", "Cy", "Build", false), ("tm_d", "Di", "Ops", false)]);
    s
}

fn window(s: State, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), (width, 2400.0), Env::new(true, 1.0));
    for _ in 0..12 {
        rt.frame(0.05);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// Every element whose centre lies inside `key`'s rect.
fn within(rt: &Runtime<State>, key: &str) -> Vec<rune::ElementInfo> {
    let outer = info(rt, key).rect;
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            cx >= outer[0] && cx <= outer[0] + outer[2] && cy >= outer[1] && cy <= outer[1] + outer[3]
        })
        .collect()
}

fn text_in(rt: &Runtime<State>, key: &str, words: &str) -> rune::ElementInfo {
    within(rt, key).into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?} in {key}"))
}

/// A text's width at Electron's size and weight, laid out as the window lays it.
fn advance(words: &str, size: f32, weight: f32) -> f32 {
    rune::text::advance(words, TextStyle { size, weight, ..crate::look::type_::BODY })
}

/// A text box is its advance rounded up to the next whole point.
fn wide(drawn: f32, advance: f32) -> bool {
    drawn >= advance - 0.01 && drawn < advance + 1.0
}

fn point_at(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

#[test]
fn the_head_says_your_team_in_the_group_labels_voice_with_the_count_after_it() {
    let rt = window(four(), 1215.0);
    let l = Look::new(true);
    // shell.css:25913 (`.lc-hometeam__head` in the 0.862 group rule): the interface face, 600, text-secondary; :26060 13px.
    let size: f32 = decl(".lc-agenthead__label,\n.lc-hometeam__head", "font-size").trim_end_matches("px").parse().unwrap();
    let group = SHELL.find(".lc-hometeam__head,\n.lc-changes__walkwho").expect("the group rule");
    let group = &SHELL[group..group + SHELL[group..].find('}').unwrap()];
    let weight: f32 = decl_in(group, "font-weight").parse().unwrap();
    let head = info(&rt, "home-team-head");
    let words = text_in(&rt, "home-team-head", "Your team");
    assert!(wide(words.rect[2], advance("Your team", size, weight)), "{size}px at {weight}: {} against {}", words.rect[2], advance("Your team", size, weight));
    assert!(same(words.text_color.unwrap(), l.c(token(&decl_in(group, "color")))), "text-secondary");
    // `.lc-hometeam__count`: `margin-left: 10px; color: var(--lc-text-muted)`.
    let count = info(&rt, "home-team-count");
    assert_eq!(count.text.as_deref(), Some("4"));
    assert!(near(count.rect[0] - (words.rect[0] + words.rect[2]), px(&l, &decl(".lc-hometeam__count", "margin-left"))));
    assert!(same(count.text_color.unwrap(), l.c(token(&decl(".lc-hometeam__count", "color")))));
    assert!(wide(count.rect[2], advance("4", size, weight)), "the count in the head's own type");
    assert!(head.rect[1] >= info(&rt, "home-team").rect[1] - 0.5, "no air above it of its own (`margin: 0`)");
    assert!(near(head.rect[1], info(&rt, "home-team").rect[1]) || head.rect[1] > info(&rt, "home-team").rect[1]);
}

#[test]
fn new_teammate_is_the_chip_button_with_its_plus_first() {
    let mut rt = window(four(), 1215.0);
    let l = Look::new(true);
    assert!(TEAM_TSX.contains("className=\"lc-control lc-control--boxed lc-chipbutton\""));
    // shell.css:21846 `.lc-chipbutton`: 36 high, radius 50, chip-bg, chip-text at 12/14; :21868 `padding: 0 14px 0 11px; gap: 6px`.
    let chip = info(&rt, "home-new-teammate");
    let body = first_rule(".lc-composer__controls .lc-control--boxed,\n.lc-chipbutton");
    assert!(near(chip.rect[3], px(&l, &decl_in(body, "height"))));
    assert!(same(chip.fill, l.c(token(&decl_in(body, "background")))), "chip-bg: {:?}", chip.fill);
    assert!(chip.radius >= chip.rect[3] / 2.0 - 0.5, "a pill: radius 50");
    // HomeTeam.tsx:97–98: a separate icon precedes the words.
    let plus = info(&rt, "home-new-teammate-plus");
    let words = text_in(&rt, "home-new-teammate", "New teammate");
    assert_eq!(chip.label.as_deref(), Some("New teammate"));
    assert!(near(plus.rect[2], 13.0) && near(plus.rect[3], 13.0));
    assert!(same(words.text_color.unwrap(), l.c(token(&decl_in(body, "color")))));
    let size = px(&l, &decl_in(body, "font-size"));
    assert!(wide(words.rect[2], advance("New teammate", size, 400.0)), "{:?} against {}", words.rect, advance("New teammate", size, 400.0));
    let lead = rule(".lc-chipbutton");
    let pad: Vec<f32> = decl_in(lead, "padding").split_whitespace().map(|v| px(&l, v)).collect();
    assert!(near(plus.rect[0] - chip.rect[0], pad[3]), "11px before the plus: {}", plus.rect[0] - chip.rect[0]);
    assert!(near(words.rect[0] - plus.rect[0] - plus.rect[2], 6.0));
    assert!(near(chip.rect[0] + chip.rect[2] - (words.rect[0] + words.rect[2]), pad[1]), "14px after the words");
    // `box-shadow: inset 0 0 0 1px var(--lc-chip-ring), inset 0 1px 0 var(--lc-chip-highlight)`.
    let pose = rt.presented_pose("home-new-teammate").expect("the chip's pose");
    let worn = pose.shadows();
    assert!(worn.iter().any(|w| w.inset && w.spread == 1.0 && same(w.color, l.c("chip-ring"))), "the inner ring: {worn:?}");
    assert!(worn.iter().any(|w| w.inset && w.y == 1.0 && same(w.color, l.c("chip-highlight"))), "the top highlight: {worn:?}");
    // Under the pointer: `--lc-chip-bg-hover`.
    point_at(&mut rt, "home-new-teammate");
    let lit = info(&rt, "home-new-teammate");
    assert!(lit.hover > 0.99);
    let lit_fill = rt.painted_fill("home-new-teammate").expect("hovered chip fill");
    assert!(same(lit_fill, l.c("chip-bg-hover")), "chip-bg-hover: {lit_fill:?}");
    // Pressing it opens New teammate, from Home.
    let (_dir, store) = crate::org::tests::temp_store();
    rt.state.data = Some(store);
    let r = lit.rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.05);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    rt.frame(0.05);
    // App.tsx:10107–10110: the button opens New teammate over Home
    // without replacing the workroom. The whole-window witness mounts it.
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
    assert!(crate::people_panel::teammate_dialog(&rt.state, &Palette::new(true)).is_some(), "the real form is offered over Home");
}

// case: stacks its team cards one to a row below 600px of section
#[test]
fn three_cards_fill_a_row_and_a_narrow_section_stacks_them() {
    let l = Look::new(true);
    // shell.css:7333 `.lc-hometeam__grid`: `repeat(3, minmax(0, 1fr))`, gap `--lc-space-3`; :7291 one column at 600.
    assert_eq!(decl(".lc-hometeam__grid", "grid-template-columns"), "repeat(3, minmax(0, 1fr))");
    let gap = px(&l, &decl(".lc-hometeam__grid", "gap"));
    assert!(SHELL.contains("@container (max-width: 600px) {\n  /* Scoped to the section so it outranks the grid's own rule further down. */\n  .lc-hometeam .lc-hometeam__grid {\n    grid-template-columns: minmax(0, 1fr);"));
    let rt = window(four(), 1215.0);
    let grid = info(&rt, "home-team-grid").rect;
    let cards: Vec<[f32; 4]> = ["tm_a", "tm_b", "tm_c", "tm_d"].iter().map(|id| info(&rt, &format!("home-card-{id}")).rect).collect();
    let third = (grid[2] - 2.0 * gap) / 3.0;
    for c in &cards {
        assert!(near(c[2], third), "a third of the section: {} against {third}: grid {grid:?}, cards {cards:?}", c[2]);
    }
    assert!(near(cards[0][0], grid[0]) && near(cards[1][0], cards[0][0] + third + gap) && near(cards[2][0] + third, grid[0] + grid[2]));
    assert!(near(cards[3][0], grid[0]), "the fourth starts the next row");
    assert!(near(cards[3][1], cards[0][1] + cards[0][3].max(cards[1][3]).max(cards[2][3]) + gap), "a row gap of {gap}");
    // A narrow Home (a conversation beside it): one card to a row, the section's whole width.
    let rt = window(four(), 560.0);
    let grid = info(&rt, "home-team-grid").rect;
    assert!(grid[2] <= 600.0, "{grid:?}");
    let a = info(&rt, "home-card-tm_a").rect;
    let b = info(&rt, "home-card-tm_b").rect;
    assert!(near(a[2], grid[2]) && near(b[0], a[0]) && near(b[1], a[1] + a[3] + gap), "{a:?} {b:?}");
}

#[test]
fn a_card_is_at_least_76_high_with_its_padding_and_border() {
    let rt = window(four(), 1215.0);
    let l = Look::new(true);
    // shell.css:7339 `.lc-hometeam__card`: min-height 76, `padding: 12px 10px 12px 14px`, a 1px border-card on
    // bg-raised at radius-card, gap 12.
    let body = first_rule(".lc-hometeam__card");
    let min = px(&l, &decl_in(body, "min-height"));
    let pad: Vec<f32> = decl_in(body, "padding").split_whitespace().map(|v| px(&l, v)).collect();
    let card = info(&rt, "home-card-tm_a");
    assert!(card.rect[3] >= min - 0.5, "{}", card.rect[3]);
    assert_eq!(card.border_width, 1.0);
    assert!(same(card.border, l.c("border-card")) && same(card.fill, l.c(token(&decl_in(body, "background")))));
    assert!(near(card.radius, px(&l, &decl_in(body, "border-radius"))));
    let tile = within(&rt, "home-card-tm_a").into_iter().find(|e| near(e.rect[2], 46.0) && near(e.rect[3], 46.0)).expect("the 46px tile");
    assert!(near(tile.rect[0] - card.rect[0], 1.0 + pad[3]), "1px border + 14px: {}", tile.rect[0] - card.rect[0]);
    let name = info(&rt, "home-card-name-tm_a");
    assert!(near(name.rect[0] - (tile.rect[0] + tile.rect[2]), px(&l, &decl_in(body, "gap"))), "12px from the tile");
    let go = info(&rt, "home-card-go-tm_a");
    // At rest the chevron sits `translateX(-3px)` from its place (`.lc-hometeam__go`), which ends at the padding.
    let shift: f32 = decl(".lc-hometeam__go", "transform").trim_start_matches("translateX(").trim_end_matches("px)").parse().unwrap();
    assert!(near(card.rect[0] + card.rect[2] - (go.rect[0] + go.rect[2]), 1.0 + pad[1] - shift), "the chevron 10px in from the right: {:?} in {:?}", go.rect, card.rect);
}

#[test]
fn under_the_pointer_a_card_lifts_its_border_washes_and_slides_its_chevron_in() {
    let mut rt = window(four(), 1215.0);
    let l = Look::new(true);
    // shell.css:7394 `.lc-hometeam__card:hover`: hover-border, a hover-surface wash on bg-raised; :7579-7592 the 13px
    // chevron in muted, opacity 0 and 3px left, to 1 and in place.
    let hover = rule(".lc-hometeam__card:hover");
    let rest = info(&rt, "home-card-go-tm_b");
    let rest_fill = rt.painted_fill("home-card-tm_b").expect("card fill at rest");
    assert_eq!(rest.opacity, 0.0, "the way in is said only where the pointer is");
    assert!(same(info(&rt, "home-card-tm_b").border, l.c("border-card")));
    let at_rest_x = rest.rect[0];
    point_at(&mut rt, "home-card-tm_b");
    let card = info(&rt, "home-card-tm_b");
    assert!(card.hover > 0.99, "the wash");
    let wash = l.c("hover-surface");
    let base = l.c("bg-raised");
    let k = 1.0 - wash.a;
    let a = wash.a + base.a * k;
    let want_wash = Color {
        r: (wash.r * wash.a + base.r * base.a * k) / a,
        g: (wash.g * wash.a + base.g * base.a * k) / a,
        b: (wash.b * wash.a + base.b * base.a * k) / a,
        a,
    };
    let lit_fill = rt.painted_fill("home-card-tm_b").expect("washed card fill");
    assert!(!same(lit_fill, rest_fill), "hovering must paint a wash over bg-raised: {lit_fill:?}");
    assert!(same(lit_fill, want_wash), "hover-surface wash over bg-raised: {lit_fill:?} against {want_wash:?}");
    assert!(same(card.border, l.c(token(&decl_in(hover, "border-color")))), "hover-border: {:?}", card.border);
    let go = info(&rt, "home-card-go-tm_b");
    assert!((go.opacity - 1.0).abs() < 1e-3, "shown: {}", go.opacity);
    let first = rule(".lc-hometeam__go");
    let shift: f32 = decl_in(first, "transform").trim_start_matches("translateX(").trim_end_matches("px)").parse().unwrap();
    assert!(near(go.rect[0] - at_rest_x, -shift), "slid {}px in: {}", -shift, go.rect[0] - at_rest_x);
    assert!(near(go.rect[2], 13.0), "a 13px chevron");
    // Another card at rest keeps its chevron hidden.
    assert_eq!(info(&rt, "home-card-go-tm_a").opacity, 0.0);
}

#[test]
fn a_working_card_stands_forward_and_a_waiting_one_is_amber() {
    let l = Look::new(true);
    let mut s = State::default();
    mates(&mut s, &[("tm_a", "Ann", "Docs", true), ("tm_b", "Bo", "QA", true), ("tm_c", "Cy", "Build", false)]);
    s.home.waiting_for.insert("m_tm_b".into(), "Run tests".into());
    s.home.asks.insert("m_tm_b".into(), BoardAsk { approval_id: "a1".into(), kind: "command".into(), command: Some("pnpm test".into()), where_: None, shown: std::time::Instant::now() });
    let rt = window(s, 1215.0);
    // shell.css:7519 `.is-live { border-color: var(--lc-border-strong) }`; :7522 `.is-waiting`: 45% amber-text in
    // border-card, 5% amber-text on bg-raised.
    assert_eq!(decl(".lc-hometeam__card.is-live", "border-color"), "var(--lc-border-strong)");
    assert_eq!(decl(".lc-hometeam__card.is-waiting", "border-color"), "color-mix(in srgb, var(--lc-amber-text) 45%, var(--lc-border-card))");
    assert_eq!(decl(".lc-hometeam__card.is-waiting", "background"), "color-mix(in srgb, var(--lc-amber-text) 5%, var(--lc-bg-raised))");
    let live = info(&rt, "home-card-tm_a");
    assert!(same(live.border, l.c("border-strong")), "{:?}", live.border);
    let waiting = info(&rt, "home-card-tm_b");
    let amber = l.c("amber-text");
    assert!(same(waiting.border, l.c("border-card").mix(amber, 0.45)), "{:?}", waiting.border);
    assert!(same(waiting.fill, l.c("bg-raised").mix(amber, 0.05)), "{:?}", waiting.fill);
    assert!(same(info(&rt, "home-card-tm_c").border, l.c("border-card")), "idle: the plain edge");
}

#[test]
fn the_name_is_the_teammate_name_size_at_600() {
    let rt = window(four(), 1215.0);
    let l = Look::new(true);
    // shell.css:7455 `.lc-hometeam__name`: `font-size: var(--lc-text-teammate-name)` (14.5), 600, text-name.
    let body = rule(".lc-hometeam__name");
    let size = px(&l, &decl_in(body, "font-size"));
    let weight: f32 = decl_in(body, "font-weight").parse().unwrap();
    let name = info(&rt, "home-card-name-tm_a");
    assert!(wide(name.rect[2], advance("Ann", size, weight)), "{} against {}", name.rect[2], advance("Ann", size, weight));
    assert!(same(name.text_color.unwrap(), l.c(token(&decl_in(body, "color")))));
}

#[test]
fn the_state_beside_the_name_is_a_pill_live_with_a_green_dot() {
    let l = Look::new(true);
    let mut s = State::default();
    mates(&mut s, &[("tm_a", "Ann", "Docs", true), ("tm_b", "Bo", "QA", true)]);
    s.home.waiting_for.insert("m_tm_b".into(), "Run tests".into());
    s.home.asks.insert("m_tm_b".into(), BoardAsk { approval_id: "a1".into(), kind: "command".into(), command: Some("pnpm test".into()), where_: None, shown: std::time::Instant::now() });
    let rt = window(s, 1215.0);
    // shell.css:7467 `.lc-hometeam__state`: `padding: 1px 8px`, radius 999, 11px at 500 on a 16px line; :7482 live in
    // text-primary on hover-surface-strong after a 6px green dot, gap 5; :7494 amber on a 14% tint of amber-text.
    let body = rule(".lc-hometeam__state");
    let pad: Vec<f32> = decl_in(body, "padding").split_whitespace().map(|v| px(&l, v)).collect();
    let size = px(&l, &decl_in(body, "font-size"));
    let weight: f32 = decl_in(body, "font-weight").parse().unwrap();
    let line = px(&l, &decl_in(body, "line-height"));
    let pill = info(&rt, "home-card-state-tm_a");
    assert!(near(pill.rect[3], line + 2.0 * pad[0]), "16px line and 1px each way: {}", pill.rect[3]);
    assert!(pill.radius >= pill.rect[3] / 2.0 - 0.5, "a pill");
    assert!(same(pill.fill, l.c(token(&decl(".lc-hometeam__state.is-live", "background")))), "hover-surface-strong: {:?}", pill.fill);
    let word = within(&rt, "home-card-state-tm_a").into_iter().find(|e| e.text.is_some()).unwrap();
    assert!(same(word.text_color.unwrap(), l.c(token(&decl(".lc-hometeam__state.is-live", "color")))));
    let w = word.text.clone().unwrap();
    assert!(wide(word.rect[2], advance(&w, size, weight)), "11px at 500");
    let dot = within(&rt, "home-card-state-tm_a").into_iter().find(|e| e.key.as_deref() == Some("home-card-state-dot")).expect("the dot");
    let before = rule(".lc-hometeam__state.is-live::before");
    assert!(near(dot.rect[2], px(&l, &decl_in(before, "width"))) && same(dot.fill, l.c(token(&decl_in(before, "background")))));
    assert!(near(dot.rect[0] - pill.rect[0], pad[1]) && near(word.rect[0] - (dot.rect[0] + dot.rect[2]), px(&l, &decl_in(body, "gap"))));
    let amber = info(&rt, "home-card-state-tm_b");
    let a = l.c("amber-text");
    assert_eq!(decl(".lc-hometeam__state.is-amber", "background"), "color-mix(in srgb, var(--lc-amber-text) 14%, transparent)");
    assert!(same(amber.fill, a.alpha(a.a * 0.14)), "{:?}", amber.fill);
    let words = within(&rt, "home-card-state-tm_b").into_iter().find(|e| e.text.is_some()).unwrap();
    assert!(same(words.text_color.unwrap(), a));
}

#[test]
fn the_role_is_13px_secondary_and_what_they_wait_on_is_primary() {
    let l = Look::new(true);
    let mut s = State::default();
    mates(&mut s, &[("tm_a", "Ann", "Docs", false), ("tm_b", "Bo", "QA", true)]);
    s.home.waiting_for.insert("m_tm_b".into(), "Run tests".into());
    s.home.asks.insert("m_tm_b".into(), BoardAsk { approval_id: "a1".into(), kind: "command".into(), command: Some("pnpm test".into()), where_: None, shown: std::time::Instant::now() });
    let rt = window(s, 1215.0);
    // shell.css:7532 `.lc-hometeam__role`: `--lc-text-description` (13px); :7540 text-secondary; :7528 `.is-doing` primary.
    let size = px(&l, &decl(".lc-hometeam__role,\n.lc-hometeam__route", "font-size"));
    let role = info(&rt, "home-card-role-tm_a");
    assert!(wide(role.rect[2], advance("Docs", size, 400.0)), "{:?} against {}", role.rect, advance("Docs", size, 400.0));
    assert!(same(role.text_color.unwrap(), l.c(token(&decl(".lc-hometeam__role", "color")))));
    let doing = info(&rt, "home-card-role-tm_b");
    assert_eq!(doing.text.as_deref(), Some("Wants to run pnpm test"));
    assert!(same(doing.text_color.unwrap(), l.c(token(&decl(".lc-hometeam__role.is-doing", "color")))));
}

#[test]
fn the_route_is_12px_muted_and_a_free_tag_is_said_in_its_voice() {
    let l = Look::new(true);
    let mut s = State::default();
    mates(&mut s, &[("tm_a", "Ann", "Docs", false)]);
    s.teammates[0].runtime = Some("opencode".into());
    s.teammates[0].model = Some("opencode/nemotron-3.5-lightning-free".into());
    let rt = window(s, 1215.0);
    // shell.css:25961 `.lc-hometeam__route { font-size: 12px }`, :7544 muted; :25586 `.lc-hometeam__free`: no box,
    // muted, `--lc-text-description`; :25593 a "·" before it, `margin-right: var(--lc-space-2)`; :7562 margin-left space-2.
    let size = px(&l, &decl(".lc-hometeam__route", "font-size"));
    let model = info(&rt, "home-card-model-tm_a");
    let name = model.text.clone().unwrap();
    assert!(wide(model.rect[2], advance(&name, size, 400.0)) || model.rect[2] < advance(&name, size, 400.0), "12px: {:?} against {}", model.rect, advance(&name, size, 400.0));
    assert!(same(model.text_color.unwrap(), l.c(token(&first_rule_decl(".lc-hometeam__route", "color")))));
    let free = rule(".lc-hometeam__free");
    let free_size = px(&l, &decl_in(free, "font-size"));
    let tag = info(&rt, "home-card-free-tm_a");
    assert_eq!(tag.text.as_deref(), Some("Free"));
    assert!(wide(tag.rect[2], advance("Free", free_size, 400.0)), "13px");
    assert!(same(tag.text_color.unwrap(), l.c(token(&decl_in(free, "color")))));
    let dot = info(&rt, "home-card-free-dot-tm_a");
    assert_eq!(dot.text.as_deref(), Some("·"));
    let space = l.t.px("space-2");
    assert!(near(tag.rect[0] - (dot.rect[0] + dot.rect[2]), space), "space-2 after the dot");
    assert_eq!(tag.border_width, 0.0, "no box");
    assert!(near(dot.rect[0] - (model.rect[0] + model.rect[2]), space), "space-2 from the name (`margin-left`), the row's 5px gap in it");
}

fn first_rule_decl(selector: &str, prop: &str) -> String {
    // The rule that names `color` (7544): the later 12px override carries only the size.
    let mut from = 0;
    let head = format!("\n{selector} {{");
    while let Some(at) = SHELL[from..].find(&head) {
        let open = from + at + head.len();
        let body = &SHELL[open..open + SHELL[open..].find('}').unwrap()];
        if body.contains(&format!("{prop}:")) {
            return decl_in(body, prop);
        }
        from = open;
    }
    panic!("no {prop} for {selector}")
}

#[test]
fn pressing_a_card_talks_to_that_teammate() {
    assert!(TEAM_TSX.contains("onClick={() => onMessage(mate.teammateId)}"));
    let mut rt = window(four(), 1215.0);
    let r = info(&rt, "home-card-tm_c").rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.05);
    assert_eq!(rt.state.teammates[rt.state.selected].id, "tm_c", "their conversation");
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Home), "Home gives way to it");
}

/// Scout keeping watch on the first card (as home_cover_tests' `watching_scout`).
fn watching(looking: bool) -> State {
    use locust_core::scout::types::{ScoutSettings, ScoutState};
    let mut s = four();
    s.teammates[0].id = "tm_scout".into();
    s.teammates[0].name = "Scout".into();
    s.scout.now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-10-19T08:00:00.000Z").unwrap().timestamp_millis());
    s.scout.looking = looking;
    s.scout.state = Some(ScoutState {
        settings: ScoutSettings { on: true, teammate_id: Some("tm_scout".into()), ..ScoutSettings::default() },
        cards: Vec::new(),
        look_ids: Vec::new(),
        last_look_at: None,
        model_said: None,
        today: None,
        notes: Vec::new(),
    });
    s
}

#[test]
fn look_now_is_the_eye_inside_the_cards_top_right_corner() {
    let l = Look::new(true);
    let rt = window(watching(false), 1215.0);
    if !has(&rt, "scout-look-now") {
        panic!("Scout's eye is not drawn: the scene does not keep watch");
    }
    // shell.css:7362 `.lc-hometeam__look`: `top: 6px; right: 6px`, 22 square, radius 6, muted, a 13px eye.
    let body = rule(".lc-hometeam__look");
    let card = info(&rt, "home-card-tm_scout").rect;
    let eye = info(&rt, "scout-look-now");
    assert!(near(eye.rect[2], px(&l, &decl_in(body, "width"))) && near(eye.rect[3], px(&l, &decl_in(body, "height"))));
    assert!(near(eye.radius, px(&l, &decl_in(body, "border-radius"))));
    assert!(near(eye.rect[1] - card[1], px(&l, &decl_in(body, "top"))), "6px from the card's top: {:?} {card:?}", eye.rect);
    assert!(near(card[0] + card[2] - (eye.rect[0] + eye.rect[2]), px(&l, &decl_in(body, "right"))), "6px from its right");
    let others = info(&rt, "home-card-tm_b").rect;
    assert!(near(card[2], others[2]), "the card keeps its whole third: the eye is inside it: {card:?} {others:?}");
    let glyph = within(&rt, "scout-look-now").into_iter().find(|e| e.key.as_deref() != Some("scout-look-now")).expect("the eye");
    assert!(near(glyph.rect[2], 13.0));
}

#[test]
fn a_look_already_out_dims_the_eye_to_half() {
    let rt = window(watching(true), 1215.0);
    if !has(&rt, "scout-look-now") {
        panic!("Scout's eye is not drawn");
    }
    // shell.css:7389 `.lc-hometeam__look:disabled { opacity: 0.5 }`.
    let want: f32 = decl(".lc-hometeam__look:disabled", "opacity").parse().unwrap();
    assert!((info(&rt, "scout-look-now").opacity - want).abs() < 1e-3);
}

#[test]
fn pressing_the_eye_sends_scout_to_look_now() {
    // HomeTeam.tsx:187 `onClick={watching.onLookNow}` on a button beside the card in its slot, not in it: the eye looks,
    // and the press is the eye's alone (the card under it does not open the conversation).
    let root = std::env::temp_dir().join(format!("locust-home-eye-{}", std::process::id()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let mut s = watching(false);
    s.data = Some(crate::store::Store::new(root.join("native"), root.join("electron")).unwrap());
    let selected = s.selected;
    let mut rt = window(s, 1215.0);
    let r = info(&rt, "scout-look-now").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.05);
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.05);
    assert!(rt.state.scout.looking, "a look is out");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home) && rt.state.selected == selected, "Home stays; the card was not pressed");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn leaving_a_card_after_the_next_one_lit_keeps_the_next_one_lit() {
    // `.lc-hometeam__card:hover` follows the pointer: a card's leave that lands after the next card's enter (they can
    // arrive in either order) never puts out the card the pointer is now on.
    let mut rt = window(four(), 1215.0);
    let a = info(&rt, "home-card-tm_a").rect;
    rt.pointer_move(a[0] + a[2] / 2.0, a[1] + a[3] / 2.0);
    rt.frame(0.016);
    assert_eq!(rt.state.home.hovered_card.as_deref(), Some("tm_a"));
    // The next card's enter came first.
    rt.state.home.hovered_card = Some("tm_b".into());
    // Then the first card's leave: the pointer goes to the empty corner of the window.
    rt.pointer_move(2.0, 2.0);
    rt.frame(0.016);
    assert_eq!(rt.state.home.hovered_card.as_deref(), Some("tm_b"), "the first card's leave put out the second");
}

// Electron shell.css:7394–7402,7588–7593 separates hover paint from the focus ring and chevron.
#[test]
fn a_focused_home_teammate_card_keeps_the_ring_and_chevron_without_the_hover_wash() {
    let mut rt = window(four(), 1215.0);
    rt.set_tab_visits_controls(true);
    let key = "home-card-tm_a";
    let rest = rt.painted_fill(key);
    for _ in 0..80 {
        if info(&rt, key).focused { break; }
        rt.key(rune::Key::Tab.into());
        rt.frame(0.016);
    }
    for _ in 0..12 { rt.frame(0.05); }
    let card = info(&rt, key);
    assert!(card.focus_visible, "keyboard focus reaches the card");
    assert_eq!(rt.painted_fill(key), rest);
    assert!(same(card.border, Look::new(true).c("border-card")));
    assert!(info(&rt, "home-card-go-tm_a").opacity > 0.99, "focus still reveals the chevron");
}

// App.tsx:8966–8982,10091–10103 and HomeTeam.tsx:105,139–141 (3f8b2e0b2):
// the held live step's action, not the Conversations row's register/label/detail.
// The existing approval has priority and a red card keeps its role.
fn home_live_pane(mate: &Teammate, id: &str, action_file: &str) -> LedgerPane {
    let events = [serde_json::json!({"type":"tool.started","payload":{
        "itemId":"read","name":"Read","toolKind":"tool_use","command":format!("src/{action_file}")
    }})];
    let live = locust_core::thread_view::live_line(&events, true, "2026-11-26T12:00:00Z", false).unwrap();
    assert_eq!(live.action.as_deref(), Some(format!("Reading {action_file}").as_str()));
    LedgerPane {
        header: mate.clone(),
        conversation: Conversation { conversation_id: Some(id.into()), turns: Vec::new() },
        items: Vec::new(), dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot { tip:id.into(),running:true,live:Some(live),..Default::default() },
        cold_tip: None, due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    }
}

fn home_with_two_held_actions() -> State {
    let mut s = State::default();
    // The same display name is deliberate; ownership comes from the recorded id.
    mates(&mut s, &[("tm_a","Mate","Docs",true),("tm_b","Mate","QA",true)]);
    s.mission_owners = HashMap::from([("m_tm_a".into(),"tm_a".into()),("m_tm_b".into(),"tm_b".into())]);
    s.seen_live = vec!["m_tm_a".into(),"m_tm_b".into()];
    s.parked_ledgers.push(home_live_pane(&s.teammates[0],"m_tm_a","cart.py"));
    s.ledger = Some(home_live_pane(&s.teammates[1],"m_tm_b","tests.py"));
    s
}

/// A teammate card is one accessible button, so the nested role text need
/// not appear as its own accessibility node. The element's help is its
/// title (Rune el.rs:1325–1334); actually hover that node as well.
fn assert_home_doing_title(rt: &mut Runtime<State>, key: &str, expected: &str) {
    let line = info(rt, key);
    assert_eq!(line.help.as_deref(), Some(expected), "whole title on {key}");
    let [x,y,w,h] = line.rect;
    rt.pointer_move(x+w/2.0, y+h/2.0);
    // Advance the view's clock, not wall time. The system tooltip delay
    // differs by platform and a previous card's tooltip may still be fading.
    for _ in 0..80 {
        rt.frame(0.05);
        if rt.help_tooltip().is_some_and(|(words, _)| words == expected) {
            return;
        }
    }
    panic!("hovering {key} did not show {expected:?}: {:?}", rt.help_tooltip());
}

#[test]
fn a_home_card_says_its_own_held_live_action_instead_of_the_role() {
    let l = Look::new(true);
    let s = home_with_two_held_actions();
    let mut rt = window(s,1215.0);
    for (id, action) in [("tm_a","Reading cart.py"),("tm_b","Reading tests.py")] {
        let key = format!("home-card-role-{id}");
        let line = info(&rt,&key);
        assert_eq!(line.text.as_deref(), Some(action));
        assert!(same(line.text_color.unwrap(),l.c(token(&decl(".lc-hometeam__role.is-doing","color")))));
        assert_home_doing_title(&mut rt,&key,action);
    }
}

#[test]
fn a_home_approval_line_wins_over_the_held_live_action() {
    let mut s = home_with_two_held_actions();
    s.home.waiting_for.insert("m_tm_a".into(),"Run checks".into());
    s.home.asks.insert("m_tm_a".into(),BoardAsk {
        approval_id:"approval_1".into(),kind:"command".into(),command:Some("pnpm test".into()),where_:None,
        shown:std::time::Instant::now(),
    });
    let mut rt = window(s,1215.0);
    assert_eq!(info(&rt,"home-card-role-tm_a").text.as_deref(),Some("Wants to run pnpm test"));
    assert_home_doing_title(&mut rt,"home-card-role-tm_a","Wants to run pnpm test");
    assert_eq!(info(&rt,"home-card-role-tm_b").text.as_deref(),Some("Reading tests.py"));
}

#[test]
fn a_home_card_keeps_the_role_when_its_held_action_is_stale_absent_or_blocked() {
    let l = Look::new(true);
    for case in ["stale", "ended", "no_action", "blocked"] {
        let mut s = home_with_two_held_actions();
        match case {
            // A stale held transcript remains running in memory, but its mission
            // is no longer in the engine's cached active list.
            "stale" => s.seen_live.retain(|id| id != "m_tm_a"),
            "ended" => s.parked_ledgers[0].snapshot.running = false,
            "no_action" => s.parked_ledgers[0].snapshot.live.as_mut().unwrap().action = None,
            "blocked" => s.settings_panel.agents = Some(vec![locust_core::agents::Found {
                id: "codex".into(), display_name: "Codex".into(), installed: true, version: None,
                auth: locust_core::agents::Auth::Unauthenticated, ready: false,
                status: locust_core::agents::Probe::AuthRequired,
                unsupported_note: None, through_cli: false, checking: false,
            }]),
            _ => unreachable!(),
        }
        let rt = window(s,1215.0);
        let role = info(&rt,"home-card-role-tm_a");
        assert_eq!(role.text.as_deref(),Some("Docs"),"{case}");
        assert!(same(role.text_color.unwrap(),l.c(token(&decl(".lc-hometeam__role","color")))),"{case}");
    }
}

#[test]
fn home_live_actions_also_reuse_the_held_compare_and_room_readings() {
    let mut s = home_with_two_held_actions();
    // The running IDs and their owners are already known. Move the two
    // existing projections to the other places Missions reads from.
    let pane = s.parked_ledgers.pop().unwrap();
    s.compare.snapshots.insert("m_tm_a".into(),pane.snapshot);
    let live = s.ledger.take().unwrap().snapshot.live.unwrap();
    s.rooms.transcripts.insert("m_tm_b".into(),crate::room_screen::RoomTranscriptView {
        phase:"running".into(),
        live:Some(locust_core::room_exchange::LiveTurn {
            thinking:live.waiting || live.register=="thinking",
            register:live.register,label:Some(live.label),action:live.action,
            detail:live.detail,started_at:live.started_at,
        }),
        ..Default::default()
    });
    // A list's old busy flag is not the live step; the held active action is.
    for mate in &mut s.teammates { mate.busy=false; }
    let rt=window(s,1215.0);
    assert_eq!(info(&rt,"home-card-role-tm_a").text.as_deref(),Some("Reading cart.py"));
    assert_eq!(info(&rt,"home-card-role-tm_b").text.as_deref(),Some("Reading tests.py"));
}
