//! StarterList.tsx drawn on Home as Electron's stylesheet lays it out: the head (Home's section name, Start from an issue
//! and Compare models as flat words with their hovers), the rows two to a row with `--lc-space-7` between the columns and
//! no hairline under the last row, each row's start button (an 18 slot for its 16 glyph, the name at 500, 6 by 8 inside,
//! 4 when Home is short) and its Compare pill, shown while the row is pointed at. Electron's cases for what a row does
//! are in home_starter_compares_tests; these measure what its CSS and its handlers decide (the repository's shell.css
//! matches 3f8b2e0b2 in every rule read here).
use super::*;

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// Every rule whose selector list names `member` (on a line of its own), in the stylesheet's order.
fn rules_naming(member: &str) -> Vec<&'static str> {
    let mut found: Vec<usize> = SHELL_CSS
        .match_indices(&format!("\n{member},"))
        .chain(SHELL_CSS.match_indices(&format!("\n{member} {{")))
        .map(|(at, _)| at + SHELL_CSS[at..].find('{').unwrap() + 1)
        .collect();
    found.sort_unstable();
    found.dedup();
    found.into_iter().map(|open| { let body = &SHELL_CSS[open..]; &body[..body.find('}').unwrap()] }).collect()
}

/// `property` as the cascade leaves it for `member`: the last rule naming it that sets it (none of these are in a media
/// query or of higher specificity).
fn cascaded(member: &str, property: &str) -> String {
    rules_naming(member)
        .into_iter()
        .filter_map(|rule| rule.split(';').filter_map(|d| d.split_once(':')).find(|(p, _)| p.trim() == property).map(|(_, v)| v.trim().to_owned()))
        .last()
        .unwrap_or_else(|| panic!("nothing sets `{property}` on `{member}`"))
}

fn px(l: &crate::look::controls::Look, value: &str) -> f32 {
    let value = value.trim();
    if let Some(token) = value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')) {
        return l.t.px(token);
    }
    value.strip_suffix("px").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{value} is not px"))
}

fn colour(l: &crate::look::controls::Look, value: &str) -> Color {
    let value = value.trim().rsplit(' ').next().unwrap();
    l.c(value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value} is not a token")))
}

fn home_with(change: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    let mut s = State::default();
    home_scene(&mut s);
    // The scene opens the big-update splash; Home is what is measured here.
    s.home.splash_open = false;
    s.home.splash_entries.clear();
    change(&mut s);
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 3000.0), rune::Env::new(true, 1.0));
    // Long enough for Home to measure itself and settle.
    for _ in 0..30 {
        rt.frame(0.05);
    }
    rt
}

fn home() -> rune::Runtime<State> {
    home_with(|_| {})
}

fn by_key(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn inside(rt: &rune::Runtime<State>, key: &str, words: &str) -> rune::ElementInfo {
    let outer = by_key(rt, key);
    rt.elements().into_iter().find(|e| e.path.starts_with(&format!("{}/", outer.path)) && e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?} in {key}"))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

#[test]
fn the_head_is_homes_section_name_in_13_at_600_secondary_with_no_paragraph_under_it() {
    let rt = home();
    let l = crate::look::controls::Look::new(true);
    let label = by_key(&rt, "starters-head-label");
    assert_eq!(label.text.as_deref(), Some(START_A_CONVERSATION));
    assert_eq!(type_::TITLE.size, px(&l, &cascaded(".lc-agenthead__label", "font-size")), "13 on Home (26059-26063)");
    assert_eq!(type_::TITLE.weight, cascaded(".lc-agenthead__label", "font-weight").parse::<f32>().unwrap());
    assert_eq!(cascaded(".lc-agenthead__label", "text-transform"), "none");
    assert_eq!(label.text_color, Some(colour(&l, &cascaded(".lc-agenthead__label", "color"))));
    let (w, _) = rune::text::measure(START_A_CONVERSATION, &[], type_::TITLE, None);
    assert_eq!(label.rect[2], w, "the UI face at that size, as written");
    let said: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(!said.iter().any(|t| t.contains(starters::PICK_ONE) || t.contains(starters::CONNECT_RUNTIME)), "StarterList.tsx has no paragraph under its head");
    // `.lc-homestarts { gap: 4px }`: the rows 4 under the head.
    let head = by_key(&rt, "starters-head");
    let list = by_key(&rt, "starters-list");
    assert_eq!(list.rect[1], head.rect[1] + head.rect[3] + 4.0);
}

#[test]
fn compare_models_is_flat_words_in_secondary_with_its_hover_and_opens_the_picker() {
    let mut rt = home();
    let l = crate::look::controls::Look::new(true);
    let link = by_key(&rt, "home-compare-models");
    assert_eq!(link.role, "button");
    assert_eq!(link.help.as_deref(), Some("Ask two or three models anything and see the answers side by side"));
    assert_eq!(link.fill, Color::TRANSPARENT, "no chip behind it");
    let words = inside(&rt, "home-compare-models", COMPARE_MODELS);
    assert_eq!(words.text_color, Some(colour(&l, &cascaded(".lc-buildhead__compare", "color"))));
    assert_eq!(type_::BODY.size, px(&l, &cascaded(".lc-buildhead__compare", "font-size")));
    let pad: Vec<f32> = cascaded(".lc-buildhead__compare", "padding").split_whitespace().map(|v| if v == "0" { 0.0 } else { px(&l, v) }).collect();
    assert_eq!(words.rect[0], link.rect[0] + pad[3], "8 on the left");
    let (_, h) = rune::text::measure(COMPARE_MODELS, &[], type_::BODY, None);
    assert!((link.rect[3] - (h + pad[0] + pad[2])).abs() < 0.5, "4 over and under: {}", link.rect[3]);
    let head = by_key(&rt, "starters-head");
    assert_eq!(link.rect[0] + link.rect[2], head.rect[0] + head.rect[2], "`margin-left: auto`: at the head's end");
    press(&mut rt, "home-compare-models");
    assert_eq!(rt.state.compare.composer_mode, crate::compare_view::CompareComposerMode::Compare);
    assert_eq!(rt.state.compare.model_menu, Some(0), "the picker opens (App.tsx:10121-10124)");
}

#[test]
fn the_rows_stand_two_to_a_row_24_apart_with_a_hairline_under_all_but_the_last_row() {
    let rt = home();
    let l = crate::look::controls::Look::new(true);
    let [plan, debug, review, page] = ["plan", "debug", "review", "page"].map(|id| by_key(&rt, &format!("starter-{id}")));
    assert_eq!(cascaded(".lc-homestarts__list", "grid-template-columns"), "repeat(2, minmax(0, 1fr))");
    assert_eq!(plan.rect[1], debug.rect[1]);
    assert_eq!(review.rect[1], page.rect[1]);
    assert_eq!(review.rect[1], plan.rect[1] + plan.rect[3], "no gap between the rows");
    assert_eq!(debug.rect[0], plan.rect[0] + plan.rect[2] + px(&l, &cascaded(".lc-homestarts__list", "column-gap")), "`--lc-space-7` between the columns");
    assert_eq!(plan.rect[2], debug.rect[2], "two equal columns");
    assert_eq!(plan.border, colour(&l, &cascaded(".lc-homestart", "border-bottom")), "a hairline under the first row");
    assert_eq!(debug.border, l.c("border-hairline"));
    assert_eq!(review.border_width, 0.0, "none under the last row (6535-6539)");
    assert_eq!(page.border_width, 0.0);
    // Three rows (a team without a coder): the odd one alone on the last row has none, the one above it keeps its own.
    let rt = home_with(|s| {
        for (mate, role) in s.teammates.iter_mut().zip(["Research & Briefs", "Writer", "Designer"]) {
            mate.role = role.into();
        }
        s.teammates.truncate(3);
    });
    let drawn: Vec<rune::ElementInfo> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("starter-") && !k.starts_with("starter-compare-"))).collect();
    assert_eq!(drawn.len(), 4, "three of the team's own and Plan before making");
    assert_eq!(drawn[3].border_width, 0.0);
    assert_eq!(drawn[2].border_width, 0.0, "the last row's two");
    assert_eq!(drawn[1].border, l.c("border-hairline"));
}

#[test]
fn a_start_button_is_its_glyph_slot_and_the_name_at_500_6_by_8_inside_4_when_home_is_short() {
    let rt = home();
    let l = crate::look::controls::Look::new(true);
    let start = by_key(&rt, "homestart-debug");
    let name = inside(&rt, "homestart-debug", "Debug an issue");
    assert_eq!(start.radius, px(&l, &cascaded(".lc-homestart__start", "border-radius")));
    assert_eq!(start.role, "button");
    let pad: Vec<f32> = cascaded(".lc-homestart__start", "padding").split_whitespace().map(|v| px(&l, v)).collect();
    let slot = px(&l, &cascaded(".lc-homestart__icon", "width"));
    let gap = px(&l, &cascaded(".lc-homestart__start", "gap"));
    assert_eq!(name.rect[0], start.rect[0] + pad[1] + slot + gap, "8 in, the 18 slot, 12 on");
    assert!((start.rect[3] - (name.rect[3].max(slot) + 2.0 * pad[0])).abs() < 0.5, "6 over and under: {}", start.rect[3]);
    assert_eq!(type_::STARTER_NAME.weight, cascaded(".lc-homestart__name", "font-weight").parse::<f32>().unwrap());
    assert_eq!(type_::STARTER_NAME.size, l.t.px("text-body"), "the button's inherited body size");
    assert_eq!(name.text_color, Some(colour(&l, &cascaded(".lc-homestart__start", "color"))));
    // Home decides it is short from what it measures (FirstLaunch.tsx `homeIsShort`): a window too short for the
    // smallest cover.
    let mut fresh = State::default();
    home_scene(&mut fresh);
    let mut short = rune::Runtime::new(fresh, crate::view, (1200.0, 560.0), rune::Env::new(true, 1.0));
    for _ in 0..30 {
        short.frame(0.05);
    }
    assert!(short.state.home.fit.tight, "Home is short at 560");
    let tight = px(&l, &cascaded(".lc-empty.is-tight .lc-homestart__start", "padding-top"));
    let start = by_key(&short, "homestart-debug");
    let name = inside(&short, "homestart-debug", "Debug an issue");
    assert!((start.rect[3] - (name.rect[3].max(slot) + 2.0 * tight)).abs() < 0.5, "4 when Home is short: {} {} {}", start.rect[3], name.rect[3], short.state.home.fit.tight);
}

#[test]
fn each_row_says_what_it_does_on_hover_and_its_compare_says_which_comparison() {
    let rt = home();
    let plan = starters::coder_starters().into_iter().find(|st| st.id == "plan").unwrap();
    let debug = starters::coder_starters().into_iter().find(|st| st.id == "debug").unwrap();
    assert_eq!(by_key(&rt, "homestart-plan").help, Some(format!("{}. Puts the words in the box for your teammate, in Plan mode. Nothing is sent until you press Send.", plan.line)));
    assert_eq!(by_key(&rt, "homestart-debug").help, Some(format!("{}. Puts the words in the box for your teammate. Nothing is sent until you press Send.", debug.line)));
    assert_eq!(by_key(&rt, "homestart-review").help.as_deref().map(|h| h.contains(", in Ask mode.")), Some(true));
    let compare = by_key(&rt, "starter-compare-debug");
    assert_eq!(compare.label.as_deref(), Some("Compare models on: Debug an issue"));
    assert_eq!(compare.help.as_deref(), Some("Two models do this side by side, each in its own copy; you keep the one you like"));
    assert_eq!(by_key(&rt, "starter-compare-plan").help.as_deref(), Some("Two models answer this side by side"));
}

#[test]
fn compare_is_a_quiet_pill_that_waits_for_its_row() {
    let mut rt = home();
    let l = crate::look::controls::Look::new(true);
    let compare = by_key(&rt, "starter-compare-debug");
    let words = inside(&rt, "starter-compare-debug", COMPARE);
    assert_eq!(compare.radius, 999.0);
    assert_eq!(words.text_color, Some(colour(&l, &cascaded(".lc-homestart__compare", "color"))));
    assert_eq!(type_::BODY.size, px(&l, &cascaded(".lc-homestart__compare", "font-size")));
    let pad: Vec<f32> = cascaded(".lc-homestart__compare", "padding").split_whitespace().map(|v| px(&l, v)).collect();
    let glyph = 13.0; // StarterList.tsx:149 `<Icon name="columns" size={13} />`
    let gap = px(&l, &cascaded(".lc-homestart__compare", "gap"));
    assert!((compare.rect[2] - (pad[1] + glyph + gap + words.rect[2] + pad[1])).abs() < 0.5, "10, the glyph, 6, the word, 10: {}", compare.rect[2]);
    let row = by_key(&rt, "starter-debug");
    let start = by_key(&rt, "homestart-debug");
    assert_eq!(compare.rect[0], start.rect[0] + start.rect[2] + px(&l, &cascaded(".lc-homestart", "gap")), "8 after the start button");
    assert_eq!(compare.rect[0] + compare.rect[2], row.rect[0] + row.rect[2]);
    // On a pointer it waits for its row (25569-25582): unseen at rest, there once the row is pointed at.
    assert!(compare.opacity < 0.01, "at rest: {}", compare.opacity);
    let [x, y, _, h] = start.rect;
    rt.pointer_move(x + 4.0, y + h / 2.0);
    for _ in 0..10 {
        rt.frame(0.05);
    }
    // Under the pointer the start button takes its strong hover surface, and its row's group lights.
    assert!(by_key(&rt, "homestart-debug").hover > 0.5, "the start button is lit under the pointer");
    assert!(by_key(&rt, "starter-compare-debug").opacity > 0.99, "Compare shown while its row is pointed at");
}

#[test]
fn on_home_with_a_box_a_row_with_nobody_suited_and_compare_leave_the_words_there() {
    // App.tsx:10125-10147: only a teammate whose work it is moves off Home; Compare fills Home's box and stays.
    let mut rt = home_with(|s| {
        for mate in s.teammates.iter_mut() {
            mate.role = "Code & Migrations".into();
        }
    });
    rt.update(|s, _| s.home.home_open = true);
    rt.frame(0.05);
    let boxed = home_has_box(&rt.state);
    press(&mut rt, "starter-compare-debug");
    assert_eq!(rt.state.home.home_open, boxed, "Compare leaves Home where it has its box");
    let mut rt = home();
    rt.update(|s, _| {
        s.home.home_open = true;
        for mate in s.teammates.iter_mut() {
            mate.role = "Writer".into();
        }
    });
    rt.frame(0.05);
    // Writers only: nobody suits Review (Docs & QA, else the coder), and the coder's rows are not drawn, so the
    // review starter is pressed by its handler, as the row would.
    let boxed = home_has_box(&rt.state);
    rt.update(|s, _| apply_starter(s, "review", "Review", Some("ask")));
    assert_eq!(rt.state.home.home_open, boxed, "nobody suited: the words wait on Home where it has its box");
    let mut rt = home();
    rt.update(|s, _| s.home.home_open = true);
    rt.frame(0.05);
    press(&mut rt, "homestart-debug");
    assert!(!rt.state.home.home_open, "the coder's row goes to the coder");
}
