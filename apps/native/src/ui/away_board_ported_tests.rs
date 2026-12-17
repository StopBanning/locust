//! AwayList.tsx and BoardScreen.tsx ported from Electron (main 3f8b2e0b2): the away list's box, its heading with the
//! clock, the counts in mono, Got it as the ghost button, the waiting line; and a Board card's hover, which lifts only its
//! edge. Drawn headless through the window's real build and read off the frame; every size and colour from shell.css
//! (each rule read here is the same at 3f8b2e0b2; the line each comment names is main's) and the tokens.
use super::*;
use crate::look::controls::Look;
use locust_core::away::{AwayItem, AwayMissed};
use rune::{Color, Env, Runtime, TextStyle};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const AWAY_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/AwayList.tsx");

/// The declarations of the first rule that opens with `selector {` at the start of a line.
fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.find(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> String {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim().to_owned())
        .unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

/// `NNpx` or a token, in points.
fn px(l: &Look, v: &str) -> f32 {
    match v.trim().strip_suffix("px") {
        Some(n) if !v.contains("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 3e-3 && (a.g - b.g).abs() < 3e-3 && (a.b - b.b).abs() < 3e-3 && (a.a - b.a).abs() < 3e-3
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

/// A text box is its advance rounded up to the next whole point.
fn wide(drawn: f32, advance: f32) -> bool {
    drawn >= advance - 0.01 && drawn < advance + 1.0
}

fn item(mission_id: &str, title: &str, at: &str, owner: Option<&str>) -> AwayItem {
    AwayItem { mission_id: mission_id.into(), title: title.into(), at: at.into(), owner_id: owner.map(Into::into), routine_id: None }
}

fn summary(waiting: usize) -> AwaySummary {
    AwaySummary {
        since: "2026-10-03T22:00:00.000Z".into(),
        ran: vec![item("m1", "Tidy the build folder", "2026-10-04T05:00:00.000Z", Some("tm_wren"))],
        failed: vec![item("m3", "Run the nightly tests", "2026-10-04T02:00:00.000Z", Some("tm_wren"))],
        missed: vec![AwayMissed { routine_id: "rt_2".into(), name: "Morning digest".into(), due_at: "2026-10-04T07:00:00.000Z".into() }],
        waiting,
    }
}

fn home_with(summary: AwaySummary, prep: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    home_scene(&mut s);
    s.home.splash_open = false;
    s.home.splash_entries.clear();
    s.home.away = Some(summary);
    prep(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 4000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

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

#[test]
fn the_away_list_is_a_hairline_card_padded_6_by_8_with_a_4_gap() {
    let rt = home_with(summary(0), |_| {});
    let l = Look::new(true);
    // shell.css:7122 `.lc-away`: `gap: --lc-space-2; padding: --lc-space-3 --lc-space-4`, a 1px hairline, radius-card,
    // bg-raised.
    let pad: Vec<f32> = decl(".lc-away", "padding").split_whitespace().map(|v| px(&l, v)).collect();
    let gap = px(&l, &decl(".lc-away", "gap"));
    let card = info(&rt, "home-away");
    assert_eq!(card.border_width, 1.0, "a 1px edge");
    assert!(same(card.border, l.c(token(decl(".lc-away", "border").rsplit(' ').next().unwrap()))), "border-hairline: {:?}", card.border);
    assert!(near(card.radius, px(&l, &decl(".lc-away", "border-radius"))));
    assert!(same(card.fill, l.c(token(&decl(".lc-away", "background")))));
    let heading = info(&rt, "home-away-heading").rect;
    let seen = info(&rt, "home-away-seen").rect;
    // The head is as tall as Got it; it starts one border and the padding in.
    assert!(near(seen[1] - card.rect[1], 1.0 + pad[0]), "6px from the top: {:?} in {:?}", seen, card.rect);
    assert!(near(heading[0] - card.rect[0], 1.0 + pad[1]), "8px from the left: {heading:?} in {:?}", card.rect);
    assert!(near(card.rect[0] + card.rect[2] - (seen[0] + seen[2]), 1.0 + pad[1]), "8px from the right");
    let row = info(&rt, "away-row-m3").rect;
    let missed = info(&rt, "away-missed-rt_2-2026-10-04T07:00:00.000Z").rect;
    assert!(row[1] >= seen[1] + seen[3] + gap - 0.5, "the list a gap of {gap} under the head");
    assert!(missed[1] > row[1]);
}

#[test]
fn the_heading_has_its_clock_and_says_since_you_were_away_as_a_group_label() {
    let rt = home_with(summary(0), |_| {});
    let l = Look::new(true);
    assert!(AWAY_TSX.contains("<Icon name=\"clock\" size={13} /> Since you were away"));
    // shell.css:25913: `.lc-away__heading` in the 0.862 group rule -- the interface face, 12px, 600, secondary; :7139
    // `gap: var(--lc-space-2)`.
    let group = SHELL.find(".lc-away__heading,\n.lc-hometeam__head,").expect("the group rule");
    let group = &SHELL[group..group + SHELL[group..].find('}').unwrap()];
    let size: f32 = group.split("font-size:").nth(1).unwrap().trim().trim_start_matches(' ').split("px").next().unwrap().parse().unwrap();
    let weight: f32 = group.split("font-weight:").nth(1).unwrap().split(';').next().unwrap().trim().parse().unwrap();
    let ink = l.c(token(group.split("color:").nth(1).unwrap().split(';').next().unwrap()));
    let words = within(&rt, "home-away-heading").into_iter().find(|e| e.text.as_deref() == Some("Since you were away")).expect("the words");
    let advance = rune::text::advance("Since you were away", TextStyle { size, weight, ..crate::look::type_::BODY });
    assert!(wide(words.rect[2], advance), "{size}px at {weight}: {:?} against {advance}", words.rect);
    assert!(same(words.text_color.unwrap(), ink), "text-secondary");
    let clock = info(&rt, "home-away-clock");
    assert!(near(clock.rect[2], 13.0) && near(clock.rect[3], 13.0), "a 13px clock: {:?}", clock.rect);
    assert!(clock.rect[0] + clock.rect[2] <= words.rect[0], "before the words");
    assert!(near(words.rect[0] - (clock.rect[0] + clock.rect[2]), px(&l, &decl(".lc-away__heading", "gap"))), "space-2 between");
}

#[test]
fn the_counts_are_one_mono_muted_line_that_gives_way_with_an_ellipsis() {
    let rt = home_with(summary(2), |_| {});
    let l = Look::new(true);
    // shell.css:7151 `.lc-away__line` (with `lc-mono`): `--lc-text-mono-label` in muted, one line, ellipsis.
    assert!(AWAY_TSX.contains("className=\"lc-away__line lc-mono\""));
    assert_eq!(decl(".lc-away__line", "white-space"), "nowrap");
    assert_eq!(decl(".lc-away__line", "text-overflow"), "ellipsis");
    let size = px(&l, &decl(".lc-away__line", "font-size"));
    let line = info(&rt, "home-away-line");
    let said = line.text.clone().unwrap();
    assert_eq!(said, "1 ran · 1 failed · 1 missed · 2 waiting on you");
    let advance = rune::text::advance(&said, TextStyle { size, ..crate::look::type_::BODY.mono() });
    assert!(wide(line.rect[2], advance) || line.rect[2] > advance, "mono at {size}: {:?} against {advance}", line.rect);
    // The line grows into the head row, so its box says nothing of the face: its glyphs as painted span the mono advance
    // at 10.5, not the 12px body label's.
    let label = rune::text::advance(&said, crate::look::type_::LABEL);
    let r = line.rect;
    let glyphs: Vec<[f32; 4]> = rt
        .instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .map(|i| i.rect)
        .filter(|g| g[1] + g[3] / 2.0 > r[1] && g[1] + g[3] / 2.0 < r[1] + r[3] && g[0] >= r[0] - 0.5 && g[0] + g[2] <= r[0] + r[2] + 0.5)
        .collect();
    let span = glyphs.iter().map(|g| g[0] + g[2]).fold(f32::MIN, f32::max) - glyphs.iter().map(|g| g[0]).fold(f32::MAX, f32::min);
    assert!((span - advance).abs() < 4.0 && (span - label).abs() > 8.0, "glyphs span {span} against mono {advance} (label {label})");
    assert!(near(line.rect[3], info(&rt, "home-away-line").rect[3]) && line.rect[3] < 2.0 * size * 1.6, "one line");
    assert!(same(line.text_color.unwrap(), l.c(token(&decl(".lc-away__line", "color")))));
    // Between the heading and Got it, `--lc-space-3` from each.
    let gap = px(&l, &decl(".lc-away__head", "gap"));
    let heading = info(&rt, "home-away-heading").rect;
    let seen = info(&rt, "home-away-seen").rect;
    assert!(near(line.rect[0] - (heading[0] + heading[2]), gap), "space-3 after the heading");
    assert!(seen[0] - (line.rect[0] + line.rect[2]) >= gap - 0.5, "and before Got it");
}

#[test]
fn got_it_is_the_ghost_button_and_takes_the_list_away() {
    assert!(AWAY_TSX.contains("className=\"lc-ghostbutton lc-away__seen\""));
    let root = std::env::temp_dir().join(format!("locust-away-seen-{}", std::process::id()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut rt = home_with(summary(0), |s| s.data = Some(store));
    let l = Look::new(true);
    // shell.css:11272 `.lc-ghostbutton`: 32 high, `padding: 0 15px`, radius-control, a 1px border-strong edge, no ground,
    // text-secondary.
    let seen = info(&rt, "home-away-seen");
    assert!(near(seen.rect[3], px(&l, &decl(".lc-ghostbutton", "height"))));
    assert_eq!(seen.border_width, 1.0);
    assert!(same(seen.border, l.c(token(decl(".lc-ghostbutton", "border").rsplit(' ').next().unwrap()))), "border-strong");
    assert!(seen.fill.a < 0.01, "transparent: {:?}", seen.fill);
    assert!(near(seen.radius, px(&l, &decl(".lc-ghostbutton", "border-radius"))));
    let words = within(&rt, "home-away-seen").into_iter().find(|e| e.text.as_deref() == Some("Got it")).expect("Got it");
    assert!(same(words.text_color.unwrap(), l.c(token(&decl(".lc-ghostbutton", "color")))));
    // AwayList.tsx `onClick={onSeen}`: the list goes, and the mark moves.
    let r = seen.rect;
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.0);
    assert!(rt.state.home.away.is_none(), "the list is taken away");
    let _ = std::fs::remove_dir_all(root);
}

// case: shell.css:5776–5781 — the higher-specificity .lc-empty paragraph rule overrides Away’s base waiting rule.
#[test]
fn the_waiting_line_in_home_uses_the_muted_description_rule() {
    let rt = home_with(summary(2), |_| {});
    let l = Look::new(true);
    // shell.css:5776–5781 wins over :7165–7169 on Home. Both styles use the same face.
    let size = px(&l, &decl(".lc-empty p", "font-size"));
    let line = info(&rt, "home-away-waiting");
    let said = line.text.clone().unwrap();
    assert_eq!(said, "2 conversations are waiting on you -- the sidebar marks them.");
    // The line wraps, so its box is the column's; its glyphs span Home’s description size, not the standalone Away body size.
    let advance = rune::text::advance(&said, TextStyle { size, ..crate::look::type_::BODY });
    let standalone = px(&l, &decl(".lc-away__waiting", "font-size"));
    let larger = rune::text::advance(&said, TextStyle { size: standalone, ..crate::look::type_::BODY });
    let r = line.rect;
    let glyphs: Vec<[f32; 4]> = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).map(|i| i.rect).filter(|g| g[1] + g[3] / 2.0 > r[1] && g[1] + g[3] / 2.0 < r[1] + r[3]).collect();
    let span = glyphs.iter().map(|g| g[0] + g[2]).fold(f32::MIN, f32::max) - glyphs.iter().map(|g| g[0]).fold(f32::MAX, f32::min);
    assert!((span - advance).abs() < 4.0 && (span - larger).abs() > 8.0, "{size}px: glyphs span {span} against {advance} ({larger} at {standalone})");
    assert!(same(line.text_color.unwrap(), l.c(token(&decl(".lc-empty p", "color")))), "Home uses muted description ink");
}

fn board() -> Runtime<State> {
    let mut s = State::default();
    s.teammates = vec![Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: Some("claude".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None }];
    let ago = (chrono::Utc::now() - chrono::Duration::minutes(30)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    s.recent = vec![ConversationRow { id: "ended".into(), teammate: "Wren".into(), title: "Write the brief".into(), started_by: "the person".into(), state: "completed".into(), updated: ago }];
    crate::pages::show(&mut s, crate::pages::Page::Board);
    let mut rt = Runtime::new(s, |s, _| board_view(s, &Palette::new(true)), (1400.0, 1400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn under_the_pointer_a_board_card_lifts_only_its_edge() {
    let mut rt = board();
    let l = Look::new(true);
    // shell.css:11992 `.lc-convcard:hover, .lc-convcard:focus-visible { border-color: var(--lc-border-strong) }` -- the
    // only hover rule a card has: its ground stays bg-raised.
    let hover = rule(".lc-convcard:hover,\n.lc-convcard:focus-visible");
    assert_eq!(hover.trim(), "border-color: var(--lc-border-strong);");
    let rest = info(&rt, "board-card-ended");
    assert!(same(rest.border, l.c("border-hairline")), "{:?}", rest.border);
    let r = rest.rect;
    let rest_ground: Vec<[f32; 4]> = rt.instances.iter().filter(|i| (0..4).all(|n| (i.rect[n] - r[n]).abs() < 1.0)).map(|i| i.fill).collect();
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    for _ in 0..12 {
        rt.frame(0.05);
    }
    let lit = info(&rt, "board-card-ended");
    assert!(same(lit.border, l.c("border-strong")), "border-strong: {:?}", lit.border);
    // No wash: the card's own box is painted in the same ground under the pointer as at rest.
    let painted = |rt: &Runtime<State>, r: [f32; 4]| -> Vec<[f32; 4]> { rt.instances.iter().filter(|i| (0..4).all(|n| (i.rect[n] - r[n]).abs() < 1.0)).map(|i| i.fill).collect() };
    let lit_ground = painted(&rt, lit.rect);
    assert!(!lit_ground.is_empty(), "the card is painted");
    assert_eq!(lit_ground, rest_ground, "the ground stays bg-raised under the pointer");
    assert!(same(lit.fill, rest.fill));
}

// case: AwayList.tsx:63–85 and shell.css:7171–7264 — a coloured mark, title/said and a right-hand time for each row.
#[test]
fn away_rows_keep_their_dots_words_and_times_in_three_columns() {
    let mut rt = home_with(summary(1), |s| {
        s.home.away_said.insert("m3".into(), "A nightly check stopped.".into());
    });
    let l = Look::new(true);
    let gap = px(&l, &decl(".lc-away__row", "gap"));
    let missed = "rt_2-2026-10-04T07:00:00.000Z";
    for (id, key, kind, expected_title, prefix) in [
        ("m3", "away-row-m3", "failed", "Run the nightly tests", "failed "),
        (missed, "away-missed-rt_2-2026-10-04T07:00:00.000Z", "missed", "Morning digest", "missed, due "),
        ("m1", "away-row-m1", "ran", "Tidy the build folder", "finished "),
    ] {
        let row = info(&rt, key);
        let dot = info(&rt, &format!("away-dot-{id}"));
        let title = info(&rt, &format!("away-title-{id}"));
        let when = info(&rt, &format!("away-when-{id}"));
        let size = px(&l, &decl(".lc-away__mark", "width"));
        assert!(near(dot.rect[2], size) && near(dot.rect[3], size) && near(dot.radius, size / 2.0));
        assert!(same(dot.fill, l.c(token(&decl(&format!(".lc-away__mark--{kind}"), "background")))));
        assert_eq!(title.text.as_deref(), Some(expected_title));
        assert!(when.text.as_deref().unwrap().starts_with(prefix));
        assert!(near(title.rect[0], dot.rect[0] + dot.rect[2] + gap), "{dot:?} is left of {title:?}");
        assert!(near(when.rect[0] + when.rect[2], row.rect[0] + row.rect[2] - l.t.px("space-2")), "{when:?} at right of {row:?}");
        assert!(same(when.text_color.unwrap(), l.c(token(&decl(".lc-away__when", "color")))));
    }
    let title = info(&rt, "away-title-m3");
    let said = info(&rt, "away-said-m3");
    assert!(near(title.rect[0], said.rect[0]) && near(said.rect[1] - title.rect[1] - title.rect[3], px(&l, &decl(".lc-away__text", "gap"))));
    assert!(same(said.text_color.unwrap(), l.c(token(&decl(".lc-away__said", "color")))));
    // AwayList.tsx:63: the same wide row is the button that opens the recorded run.
    let (x, y) = rt.find("away-row-m3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.open_when_listed.as_ref().map(|(id, _)| id.as_str()), Some("m3"));
}

// case: AwayList.tsx:77–78 — a missed routine's row is the button that opens Routines (onOpenRoutines), not a run.
#[test]
fn a_missed_routines_row_opens_routines() {
    let mut rt = home_with(summary(1), |_| {});
    let (x, y) = rt.find("away-missed-rt_2-2026-10-04T07:00:00.000Z").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Routines), "the press opened Routines");
    assert_eq!(rt.state.open_when_listed, None, "a missed slot has no run to open");
}

// case: shell.css:7196–7200 — just the pointed-to row takes the selected ground.
#[test]
fn away_row_hover_paints_selected_without_leaving_a_frame_loop() {
    let l = Look::new(true);
    let mut rt = Runtime::new(State::default(), |s, _| {
        away_rows(s, &summary(0), &Look::new(true), 1_791_104_400_000)
    }, (800.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let target = info(&rt, "away-row-m3");
    assert!(target.fill.a < 0.01);
    let (x, y) = rt.find("away-row-m3").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..20 { rt.frame(0.05); }
    let hover = rule(".lc-away__row:hover,\n.lc-away__row:focus-visible");
    let ground = hover.split_once("background:").unwrap().1.split(';').next().unwrap().trim();
    let lit = info(&rt, "away-row-m3");
    let expected = l.c(token(ground)).premul(1.0);
    let selected_ground = |r: [f32; 4]| {
        rt.instances.iter().any(|i| i.rect.iter().zip(r).all(|(a,b)| (*a-b).abs() < 0.75)
            && i.fill.iter().zip(expected).all(|(a,b)| (*a-b).abs() < 0.003))
    };
    assert!(selected_ground(lit.rect), "the selected wash is actually painted");
    assert_eq!(lit.rect, target.rect);
    assert!(!selected_ground(info(&rt, "away-row-m1").rect));
    assert!(!rt.frame(0.016), "the hover is at rest");
}

// case: BoardScreen.tsx:289–294 and shell.css:25930–25952 — section labels read in sentence case and secondary ink.
#[test]
fn board_column_heading_uses_the_group_label_not_the_mono_caps() {
    let rt = board();
    let l = Look::new(true);
    let label = info(&rt, "board-column-name/done");
    let group = SHELL.find(".lc-away__heading,\n.lc-hometeam__head,").expect("the group rule");
    let group = &SHELL[group..group + SHELL[group..].find('}').unwrap()];
    let value = |name: &str| group.split_once(name).unwrap().1.split(';').next().unwrap().trim();
    let size = px(&l, value("font-size:"));
    let weight = value("font-weight:").parse().unwrap();
    let style = TextStyle { size, weight, ..crate::look::type_::BODY };
    assert_eq!(label.text.as_deref(), Some("Done"));
    assert!(wide(label.rect[2], rune::text::advance("Done", style)), "{:?}", label.rect);
    assert!(same(label.text_color.unwrap(), l.c(token(value("color:")))));
    assert_eq!(info(&rt, "board-done-count").text.as_deref(), Some("1"));
}

// case: BoardScreen.tsx:198–202; shell.css:12011–12038 and 26110–26116 — separate interface-font facts.
#[test]
fn board_window_lays_out_the_owner_and_state_separately() {
    let rt = board();
    let l = Look::new(true);
    let who = info(&rt, "board-card-meta-who-ended");
    let state = info(&rt, "board-card-meta-state-ended");
    assert_eq!(who.text.as_deref(), Some("Wren"));
    assert!(state.text.as_deref().unwrap().starts_with("done · "));
    assert!(same(who.text_color.unwrap(), l.c(token(&decl(".lc-convcard__who", "color")))));
    assert!(same(state.text_color.unwrap(), l.c(token(&decl(".lc-convcard__meta", "color")))));
    let sep_gap = px(&l, &decl(".lc-convcard__meta", "gap"));
    assert!(state.rect[0] > who.rect[0] + who.rect[2] + sep_gap, "the separator has space around it");
    assert!(near(state.rect[1], who.rect[1]), "the facts share one line");
    let meta = info(&rt, "board-card-meta-ended");
    assert!(within(&rt, "board-card-meta-ended").iter().any(|e| e.text.as_deref() == Some("·")));
    assert!(state.rect[0] + state.rect[2] <= meta.rect[0] + meta.rect[2] + 0.5);
}
