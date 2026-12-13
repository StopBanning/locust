//! The AwayList inside Home and the Board's focus state, drawn with Locust's actual fonts.
use super::*;
use crate::look::controls::Look;
use locust_core::away::{AwayItem, AwayMissed};
use rune::{Color, ElementInfo, Env, FontSmoothing, Key, KeyEvent, Mods, Runtime, TextStyle};

const NOW: i64 = 1_760_000_000_000;
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn css_rule(selector: &str) -> &str {
    let marker = format!("\n{selector} {{");
    SHELL.split_once(&marker).unwrap().1.split_once('}').unwrap().0
}

fn css(rule: &str, property: &str) -> String {
    rule.lines().map(str::trim).find_map(|line| line.strip_prefix(&format!("{property}:")))
        .unwrap().trim().trim_end_matches(';').to_owned()
}

fn token(value: &str) -> &str {
    value.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap()
}

fn away_state() -> State {
    let mut s = State::default();
    home_scene(&mut s);
    s.browser.initialized = true;
    s.home.splash_open = false;
    s.home.splash_entries.clear();
    s.scene_live_now_ms = Some(NOW);
    let item = |id: &str, title: &str| AwayItem {
        mission_id: id.into(), title: title.into(), at: "2025-10-09T02:00:00.000Z".into(),
        owner_id: None, routine_id: None,
    };
    s.home.away = Some(AwaySummary {
        since: "2025-10-08T22:00:00.000Z".into(),
        ran: (1..=7).map(|n| item(&format!("run-{n}"), &format!("A finished run {n}"))).collect(),
        failed: vec![item("failed", "Check the build")],
        missed: vec![AwayMissed {
            routine_id: "digest".into(), name: "Morning digest".into(),
            due_at: "2025-10-09T07:00:00.000Z".into(),
        }],
        waiting: 1,
    });
    s.home.away_said.insert("failed".into(), "A nightly check stopped.".into());
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s
}

fn board_state() -> State {
    let mut s = State::default();
    s.browser.initialized = true;
    s.scene_live_now_ms = Some(NOW);
    s.recent = vec![ConversationRow {
        id: "board-test".into(), teammate: String::new(), title: "Read the spec".into(),
        started_by: "the person".into(), state: "completed".into(),
        updated: "2025-10-09T02:00:00.000Z".into(),
    }];
    crate::pages::show(&mut s, crate::pages::Page::Board);
    s
}

fn draw(
    state: State, dark: bool, smoothing: FontSmoothing, size: (f32, f32),
    view: fn(&State, &mut rune::Cx<State>) -> El,
) -> Runtime<State> {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(state, view, size, Env::new(dark, 1.0), fonts);
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("did not draw {key}"))
}

fn close(actual: f32, expected: f32) -> bool { (actual - expected).abs() < 0.75 }

fn ink(actual: Color, expected: Color) -> bool {
    [actual.r - expected.r, actual.g - expected.g, actual.b - expected.b, actual.a - expected.a]
        .into_iter().all(|d| d.abs() < 0.003)
}

// case: AwayList.tsx:88–112 and shell.css:5776–5781 — the Home paragraph rule wins over the standalone overflow note.
#[test]
fn home_away_overflow_uses_the_home_paragraph_size_in_mono() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let rt = draw(away_state(), dark, smoothing, (1215.0, 2400.0), |s, cx| {
                home_view(s, &Palette::new(cx.system_dark()))
            });
            let l = Look::new(dark);
            let note = info(&rt, "away-more");
            let card = info(&rt, "home-away");
            let run = info(&rt, "away-row-run-6");
            let text = note.text.as_deref().unwrap();
            assert_eq!(text, "and 1 more in the sidebar");
            let px = l.t.px(token(&css(css_rule(".lc-empty p"), "font-size")));
            let standalone_px = l.t.px(token(&css(css_rule(".lc-away__more"), "font-size")));
            let r = note.rect;
            let span = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).map(|i| i.rect)
                .filter(|g| g[0] >= r[0] - 0.5 && g[0] + g[2] <= r[0] + r[2] + 0.5
                    && g[1] + g[3] / 2.0 > r[1] && g[1] + g[3] / 2.0 < r[1] + r[3])
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(left, right), g| (left.min(g[0]), right.max(g[0] + g[2])));
            let span = span.1 - span.0;
            let expected = rune::text::advance(text, TextStyle { size: px, ..type_::AWAY_LINE });
            let standalone = rune::text::advance(text, TextStyle { size: standalone_px, ..type_::AWAY_LINE });
            assert!((span - expected).abs() < 6.0 && (span - standalone).abs() > 12.0,
                "Home overflow glyphs span {span}; Home mono {expected}; standalone mono {standalone}");
            assert!(ink(note.text_color.unwrap(), l.c(token(&css(css_rule(".lc-empty p"), "color")))));
            let gap = l.t.px(token(&css(css_rule(".lc-away"), "gap")));
            assert!(close(r[1] - (run.rect[1] + run.rect[3]), gap));
            assert!(r[1] + r[3] <= card.rect[1] + card.rect[3]);
            assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("away-row-run-7")));
        }
    }
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
}

fn select_paint(rt: &Runtime<State>, r: [f32; 4], color: Color) -> bool {
    rt.instances.iter().any(|i| i.rect.iter().zip(r).all(|(a, b)| close(*a, b))
        && i.fill.iter().zip(color.premul(1.0)).all(|(a, b)| (*a - b).abs() < 0.003))
}

// case: shell.css:7196–7200 — Away row takes the selection wash on keyboard focus, without an outline.
#[test]
fn away_tabs_to_the_row_and_focus_paints_only_the_selected_wash() {
    for dark in [true, false] {
        let l = Look::new(dark);
        let mut rt = draw(away_state(), dark, FontSmoothing::Off, (650.0, 440.0), |s, cx| {
            away_card(s, s.home.away.as_ref().unwrap(), &Look::new(cx.system_dark()), NOW)
        });
        let row = info(&rt, "away-row-failed");
        let color = l.c(token(&css(css_rule(".lc-away__row:hover,\n.lc-away__row:focus-visible"), "background")));
        assert!(!select_paint(&rt, row.rect, color));
        press(&mut rt, Key::Tab); // Got it.
        press(&mut rt, Key::Tab); // Failed row.
        let paint = |rt: &Runtime<State>| {
            let r = row.rect;
            rt.instances.iter().filter(|i| {
                i.rect[0] < r[0] && i.rect[0] >= r[0] - 6.0 && i.rect[2] > r[2]
                    && i.rect[1] < r[1] && i.rect[1] >= r[1] - 6.0 && i.rect[3] > r[3]
            }).count()
        };
        assert!(select_paint(&rt, row.rect, color), "keyboard focus gives the row the same ground as :hover");
        assert_eq!(paint(&rt), 0, "the focused row must not paint an external outline");
        assert!(!rt.frame(0.016), "focus styling does not keep asking for frames");
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.open_when_listed.as_ref().map(|(id, _)| id.as_str()), Some("failed"));
    }
}

// case: BoardScreen.tsx:185–202 and shell.css:11992–11995 — Tab reaches the card and lights its edge as under the pointer.
#[test]
fn a_board_card_is_a_button_whose_keyboard_focus_lifts_its_edge() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let l = Look::new(dark);
            let mut rt = draw(board_state(), dark, smoothing, (980.0, 460.0), |s, cx| {
                board_view(s, &Palette::new(cx.system_dark()))
            });
            let card = info(&rt, "board-card-board-test");
            assert!(ink(card.border, l.c("border-hairline")));
            press(&mut rt, Key::Tab);
            for _ in 0..12 { rt.frame(0.05); }
            let focused = info(&rt, "board-card-board-test");
            let strong = token(&css(css_rule(".lc-convcard:hover,\n.lc-convcard:focus-visible"), "border-color")).to_owned();
            assert!(ink(focused.border, l.c(&strong)), "the card at keyboard focus gains {strong}");
            assert_eq!(focused.rect, card.rect);
            assert!(ink(focused.fill, card.fill), "the card's ground does not change at focus");
            let rule = TOKENS.split_once("textarea:focus-visible {").unwrap().1.split_once('}').unwrap().0;
            let outline = css(rule, "outline");
            let (width, color) = outline.split_once(" solid ").unwrap();
            let length = |px: &str| px.strip_suffix("px").unwrap().parse::<f32>().unwrap();
            let width = length(width);
            let outside = width + length(&css(rule, "outline-offset"));
            // ElementInfo holds fractional layout; Rune snaps each painted edge separately.
            // Use the card's actual painted ground as the reference for two exact pixel distances,
            // not its layout width/height (whose differences can each exceed a half pixel).
            let r = focused.rect;
            let edges = |r: [f32; 4]| [r[0], r[1], r[0] + r[2], r[1] + r[3]];
            let ground = focused.fill.premul(1.0);
            let same_paint = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (*a - b).abs() < 0.003);
            let painted = rt.instances.iter().find(|i| {
                i.params[1] == rune::render::KIND_RECT && same_paint(i.fill, ground)
                    && edges(i.rect).iter().zip(edges(r)).all(|(actual, layout)| (*actual - layout).abs() <= 0.5)
            }).expect("the focused board card paints its original raised ground").rect;
            let outline_bounds = [painted[0] - outside, painted[1] - outside, painted[2] + 2.0 * outside, painted[3] + 2.0 * outside];
            let expected = l.c(token(color)).premul(1.0);
            assert!(rt.instances.iter().any(|i| {
                i.fill == [0.0; 4] && i.params[1] == rune::render::KIND_RECT
                    && (i.params[0] - width).abs() < 0.01 && same_paint(i.rect, outline_bounds)
                    && same_paint(i.border, expected)
            }), "keyboard focus also draws the exact tokens.css outline outside {painted:?}");
            assert!(!rt.frame(0.016), "the focus transition has settled");
            press(&mut rt, Key::Enter);
            assert_eq!(rt.state.open_when_listed.as_ref().map(|(id, _)| id.as_str()), Some("board-test"));
            assert!(crate::pages::is(&rt.state, crate::pages::Page::Conversation));
        }
    }
}

// case: shell.css:11992–11995, 12040–12042 — the later equally specific Needs you edge wins over :hover.
#[test]
fn a_plain_needs_you_cards_amber_edge_wins_on_hover() {
    for dark in [true, false] {
        let l = Look::new(dark);
        let mut rt = draw(board_state(), dark, FontSmoothing::Off, (980.0, 460.0), |s, cx| {
            let p = Palette::new(cx.system_dark());
            let l = Look::new(cx.system_dark());
            let missions = recent_as_missions(s);
            let card = conversation_board::ConversationCard { row: missions[0].clone(), parent_id: None };
            board_card(s, &p, &l, &missions, ConversationBoardKey::NeedsYou, card,
                chrono::DateTime::from_timestamp_millis(NOW).unwrap())
        });
        let selector = ".lc-convcard[data-column='needs-you']";
        let border = css(css_rule(selector), "border-color");
        let amber = l.c(token(&border));
        let card = info(&rt, "board-card-board-test");
        assert!(ink(card.border, amber));
        let (x, y) = rt.find("board-card-board-test").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..12 { rt.frame(0.05); }
        let hovered = info(&rt, "board-card-board-test");
        assert!(ink(hovered.border, amber), "the later rule keeps the hovered Needs you card amber");
        assert_eq!(hovered.rect, card.rect);
        assert!(ink(hovered.fill, card.fill));
        assert!(!rt.frame(0.016));
    }
}

// Native rule (as sidebar.rs enter_on_conversation_button): only a fresh Return opens an away row. A held Return's
// auto-repeats (the key still down from whatever was sent before) must open nothing; my break that dropped the
// `key_repeat` check in away_or_board_button got past every other test (9 Dec).
#[test]
fn a_held_returns_repeat_on_an_away_row_opens_nothing_and_a_fresh_return_opens_it() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = draw(away_state(), true, FontSmoothing::Off, (650.0, 440.0), |s, cx| {
        away_card(s, s.home.away.as_ref().unwrap(), &Look::new(cx.system_dark()), NOW)
    });
    press(&mut rt, Key::Tab); // Got it.
    press(&mut rt, Key::Tab); // Failed row.
    rt.repeat_key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(0.016);
    assert_eq!(rt.state.open_when_listed, None, "a held Return's repeat opened the row");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.open_when_listed.as_ref().map(|(id, _)| id.as_str()), Some("failed"));
}
