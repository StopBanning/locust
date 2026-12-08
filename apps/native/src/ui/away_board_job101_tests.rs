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
        assert_eq!(rt.state.opening_conversation.as_deref(), Some("failed"));
    }
}
