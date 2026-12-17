//! The size Electron gives Home's column, and so its cover, bots and team cards.
use super::*;
use rune::{Env, Runtime};

const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn clamp() -> [f32; 3] {
    let value = TOKENS.split("--lc-thread-max-width:").nth(1).unwrap().split(';').next().unwrap().trim();
    let parts: Vec<&str> = value.trim_start_matches("clamp(").trim_end_matches(')').split(',').map(str::trim).collect();
    let number = |text: &str| text.trim_end_matches("px").trim_end_matches("vw").parse::<f32>().unwrap();
    [number(parts[0]), number(parts[1]), number(parts[2])]
}

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn window(width: f32) -> Runtime<State> {
    window_at(width, 800.0)
}

fn window_at(width: f32, height: f32) -> Runtime<State> {
    let mut s = State::default();
    crate::apply_team(&mut s, vec![crate::Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(), runtime: None, model: None, account: None,
        busy: false, runs_in: String::new(), folder: None,
    }]);
    s.demo = true;
    s.window_focused = true;
    s.settings_panel.agents = Some(Vec::new());
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let mut rt = Runtime::new(s, crate::view, (width, height), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(0.05);
    }
    rt
}

// case: .lc-empty__inner takes the thread's width curve, 68% of the window between 760 and 840
#[test]
fn homes_column_follows_electrons_width_curve() {
    let [floor, vw, ceiling] = clamp();
    for width in [1000.0, 1215.0, 1400.0, 1700.0] {
        let rt = window(width);
        let column = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("home-column")).expect("Home's column").rect;
        let want = (width * vw / 100.0).clamp(floor, ceiling);
        assert!((column[2] - want).abs() <= 1.0, "{width}: the column is {}, Electron's is {want}", column[2]);
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

/// The text between the first `open` after `from` and the next closing brace.
fn block<'a>(source: &'a str, from: &str, open: &str) -> &'a str {
    source.split_once(from).unwrap().1.split_once(open).unwrap().1.split_once('}').unwrap().0
}

fn px(block: &str, property: &str) -> Vec<f32> {
    block
        .split_once(&format!("{property}:"))
        .unwrap()
        .1
        .split(';')
        .next()
        .unwrap()
        .split_whitespace()
        .map(|word| word.trim_end_matches("px").parse().unwrap())
        .collect()
}

// case: @media (max-height: 860px) draws the cover at --lc-cover-fit of its size and hands the height back
#[test]
fn a_short_window_draws_the_cover_at_electrons_fit() {
    let fit = SHELL.split_once("--lc-cover-fit: ").unwrap().1.split(';').next().unwrap().parse::<f64>().unwrap();
    let limit = SHELL
        .split_once("@media (max-height: ")
        .map(|_| {
            let from = SHELL.find("--lc-cover-fit: ").unwrap();
            let media = &SHELL[..from];
            let at = media.rfind("@media (max-height: ").unwrap() + "@media (max-height: ".len();
            media[at..].split("px").next().unwrap().parse::<f32>().unwrap()
        })
        .unwrap();
    for (height, fitted) in [(limit, true), (limit + 1.0, false)] {
        let rt = window_at(1215.0, height);
        let fit_state = &rt.state.home.fit;
        let plain = locust_core::home_cover::cover_place(fit_state.card_width.unwrap(), fit_state.grow.unwrap_or(1.0));
        let want = plain.height * if fitted { fit } else { 1.0 };
        let got = f64::from(rect(&rt, "home-cover")[3]);
        assert!((got - want).abs() < 0.5, "{height} tall: the cover is {got} high, Electron's is {want}");
    }
}

// case: the team card's own box, the tight rule's and the short window's
#[test]
fn a_team_cards_box_follows_the_stylesheets_three_rules() {
    let card = block(SHELL, "\n.lc-hometeam__card {", "\n");
    let normal_min = px(&format!("{card}\n}}"), "min-height")[0];
    let normal_pad = px(&format!("{card}\n}}"), "padding");
    assert_eq!((normal_min, normal_pad.clone()), (76.0, vec![12.0, 10.0, 12.0, 14.0]));
    assert_eq!(card_box(false, false), (normal_min, normal_pad[0], normal_pad[3]));
    let tight = block(SHELL, ".lc-empty.is-tight .lc-hometeam__card {", "\n");
    let tight = format!("{tight}\n}}");
    let short = block(SHELL, "  .lc-empty .lc-hometeam__card {", "\n");
    let short = format!("{short}\n}}");
    let (short_min, short_pad) = (px(&short, "min-height")[0], px(&short, "padding"));
    assert_eq!(card_box(true, false), (short_min, short_pad[0], short_pad[3]));
    // Tight is the more specific rule: its height and its vertical padding win, the short rule's left padding stays.
    assert_eq!(card_box(true, true), (px(&tight, "min-height")[0], px(&tight, "padding-top")[0], short_pad[3]));
    assert_eq!(card_box(false, true), (px(&tight, "min-height")[0], px(&tight, "padding-top")[0], normal_pad[3]));
}

// case: a drawn card in a short window takes the short rule's left padding, a tall window's card the card's own
#[test]
fn a_short_windows_drawn_card_insets_its_face_by_the_short_rule() {
    let pad_left = |rule: &str| px(&format!("{}\n}}", block(SHELL, rule, "\n")), "padding")[3];
    let (normal_left, short_left) = (pad_left("\n.lc-hometeam__card {"), pad_left("  .lc-empty .lc-hometeam__card {"));
    assert!(normal_left != short_left, "the two rules differ, so the drawn inset can show which one the card took");
    let inset = |rt: &Runtime<State>| rect(rt, "home-card-name-tm_wren")[0] - rect(rt, "home-card-tm_wren")[0];
    let (short, tall) = (window_at(1215.0, 800.0), window_at(1215.0, 1200.0));
    assert!((inset(&tall) - inset(&short) - (normal_left - short_left)).abs() < 0.5, "tall {} short {}", inset(&tall), inset(&short));
}

// case: .lc-empty__inner's auto margins centre Home when there is room and let it scroll when there is none
#[test]
fn home_is_centred_when_it_fits_and_scrolls_from_its_top_when_it_does_not() {
    assert!(SHELL.contains("margin-top: auto;\n  margin-bottom: auto;"));
    let roomy = window_at(1215.0, 1600.0);
    let (above, below) = (rect(&roomy, "home-room-above")[3], rect(&roomy, "home-room-below")[3]);
    assert!(above > 1.0 && (above - below).abs() <= 1.0, "room above {above}, below {below}");
    let cramped = window_at(1215.0, 420.0);
    assert_eq!((rect(&cramped, "home-room-above")[3], rect(&cramped, "home-room-below")[3]), (0.0, 0.0));
}

// case: the short window's team card sits its lines on line-height 1.2
#[test]
fn a_short_windows_team_card_lines_sit_on_electrons_line_height() {
    let line = SHELL.split_once("  .lc-empty .lc-hometeam__card {").unwrap().1.split_once("line-height: ").unwrap().1.split(';').next().unwrap().parse::<f32>().unwrap();
    let size = TOKENS.split("--lc-text-teammate-name: ").nth(1).unwrap().split("px").next().unwrap().parse::<f32>().unwrap();
    let short = window_at(1215.0, 800.0);
    assert!((rect(&short, "home-card-name-tm_wren")[3] - size * line).abs() < 0.5);
    let tall = window_at(1215.0, 1200.0);
    assert!(rect(&tall, "home-card-name-tm_wren")[3] > size * line + 1.0, "a window past 860 keeps the looser lines");
}
