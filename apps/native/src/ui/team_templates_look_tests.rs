//! TeamTemplates.tsx drawn as Electron's stylesheet lays it out: the head in Home's section name with its two chips at
//! the end, the three cards three across (faces at 30, the team's name, its line, who is on it), why a team could not
//! be made, and the note. Electron's cases for what it says are in empty_home_team_tests; these measure what its CSS
//! and App.tsx decide, each value read from shell.css and the tokens (the repository's copy matches 3f8b2e0b2 in every
//! rule read here).
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// What the cascade leaves for `property` on `member`, among the top-level rules that list it on a line of its own
/// (`member,` or `member {`): the last one to set it wins, as rules of one specificity do.
fn cascade(member: &str, property: &str) -> String {
    let mut found: Option<(usize, String)> = None;
    for (at, _) in SHELL_CSS.match_indices(&format!("\n{member},")).chain(SHELL_CSS.match_indices(&format!("\n{member} {{"))) {
        let open = at + SHELL_CSS[at..].find('{').unwrap() + 1;
        let body = &SHELL_CSS[open..];
        let body = &body[..body.find('}').unwrap()];
        if let Some(value) = body.split(';').filter_map(|d| d.split_once(':')).find(|(p, _)| p.trim() == property).map(|(_, v)| v.trim().to_owned())
            && found.as_ref().is_none_or(|(f, _)| open > *f)
        {
            found = Some((open, value));
        }
    }
    found.unwrap_or_else(|| panic!("nothing sets `{property}` on `{member}`")).1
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

fn home_sized(dark: bool, height: f32) -> Runtime<State> {
    let mut s = State::default();
    home_scene(&mut s);
    s.home.splash_open = false;
    s.home.splash_entries.clear();
    s.teammates.clear();
    s.appearance = Some(dark);
    let mut rt = Runtime::new(s, crate::view, (1200.0, height), Env::new(dark, 1.0));
    // Long enough for Home to measure itself and settle.
    for _ in 0..30 {
        rt.frame(0.05);
    }
    rt
}

fn home(dark: bool) -> Runtime<State> {
    home_sized(dark, 3000.0)
}

fn by_key(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

#[test]
fn the_three_teams_stand_three_across_6_apart_each_a_raised_card() {
    for dark in [true, false] {
        let rt = home(dark);
        let l = crate::look::controls::Look::new(dark);
        let cards: Vec<_> = ["software", "money", "writing"].iter().map(|id| by_key(&rt, &format!("home-template-{id}"))).collect();
        let gap = px(&l, &cascade(".lc-hometeam__grid", "gap"));
        assert_eq!(gap, 6.0);
        for pair in cards.windows(2) {
            assert_eq!(pair[0].rect[1], pair[1].rect[1], "one row");
            assert!((pair[1].rect[0] - (pair[0].rect[0] + pair[0].rect[2]) - gap).abs() < 0.5, "{gap} apart");
            assert!((pair[0].rect[2] - pair[1].rect[2]).abs() < 0.5, "equal thirds");
        }
        let grid = by_key(&rt, "home-templates-grid");
        assert!((cards[0].rect[0] - grid.rect[0]).abs() < 0.5 && (cards[2].rect[0] + cards[2].rect[2] - grid.rect[0] - grid.rect[2]).abs() < 0.5, "the row's width");
        for card in &cards {
            assert!(card.rect[3] >= px(&l, &cascade(".lc-hometeam__card", "min-height")));
            assert_eq!(card.radius, px(&l, &cascade(".lc-hometeam__card", "border-radius")));
            assert_eq!(card.fill, colour(&l, &cascade(".lc-hometeam__card", "background")));
            assert_eq!(card.border, colour(&l, &cascade(".lc-hometeam__card", "border")));
            assert_eq!(card.border_width, 1.0);
            assert_eq!(card.role, "button", "the whole card is the button");
        }
    }
}

#[test]
fn a_card_is_its_faces_at_30_6_apart_then_its_words_10_under_14_inside() {
    let rt = home(true);
    let l = crate::look::controls::Look::new(true);
    let card = by_key(&rt, "home-template-software");
    let pad = px(&l, &cascade(".lc-teamtemplate", "padding"));
    assert_eq!(pad, 14.0);
    // Rune's border takes no room: the card's edge, then the 14.
    let faces: Vec<_> = ["Wren", "Juno", "Atlas"].iter().map(|name| by_key(&rt, &format!("bot-static-template_software_{name}-30"))).collect();
    assert_eq!((faces[0].rect[0], faces[0].rect[1]), (card.rect[0] + 1.0 + pad, card.rect[1] + 1.0 + pad));
    for pair in faces.windows(2) {
        assert_eq!(pair[0].rect[2], 30.0);
        assert_eq!(pair[1].rect[0] - (pair[0].rect[0] + pair[0].rect[2]), px(&l, &cascade(".lc-teamtemplate__faces", "gap")));
    }
    let title = by_key(&rt, "home-template-title-software");
    assert_eq!(title.rect[1] - (faces[0].rect[1] + faces[0].rect[3]), px(&l, &cascade(".lc-teamtemplate", "gap")));
    assert_eq!(title.rect[0], faces[0].rect[0]);
}

#[test]
fn each_face_is_the_bot_electron_picked_in_the_teammates_hue_on_its_seeded_face() {
    // team-templates.ts's bots; templateAvatar seeds the rest from `template_{id}_{name}`.
    for (id, name, shape, face) in [("software", "Wren", "droid", "eyes"), ("software", "Juno", "cat", "mouth"), ("money", "Rook", "mech", "eyes"), ("writing", "Moss", "pebble", "mouth")] {
        let mate = starters::template_by_id(id).unwrap().teammates.iter().find(|m| m.name == name).unwrap();
        let look = locust_core::native::FaceLook { hue: mate.hue.to_owned(), bot: template_bot(name).map(|(s, f)| (s.to_owned(), f.to_owned())), ..Default::default() };
        assert_eq!(crate::look::faces::bot_of(&format!("template_{id}_{name}"), Some(&look)), (shape.to_owned(), face, mate.hue.to_owned()), "{name}");
    }
    let rt = home(true);
    for template in &TEAM_TEMPLATES {
        for mate in template.teammates {
            by_key(&rt, &format!("bot-static-template_{}_{}-30", template.template_id, mate.name));
        }
    }
}

#[test]
fn the_name_line_and_route_are_teammate_name_600_description_secondary_and_12_muted_2_apart() {
    let rt = home(true);
    let l = crate::look::controls::Look::new(true);
    assert_eq!(type_::TEMPLATE_NAME.size, px(&l, &cascade(".lc-hometeam__name", "font-size")));
    assert_eq!(type_::TEMPLATE_NAME.weight, cascade(".lc-hometeam__name", "font-weight").parse::<f32>().unwrap());
    assert_eq!(type_::TEMPLATE_LINE.size, px(&l, &cascade(".lc-teamtemplate__line", "font-size")));
    assert_eq!(type_::TEMPLATE_LINE.line_height, type_::TEMPLATE_LINE.size * cascade(".lc-teamtemplate__line", "line-height").parse::<f32>().unwrap());
    assert_eq!(type_::LABEL.size, px(&l, &cascade(".lc-hometeam__route", "font-size")));
    let title = by_key(&rt, "home-template-title-software");
    let line = by_key(&rt, "home-template-line-software");
    let names = by_key(&rt, "home-template-names-software");
    assert_eq!(title.text.as_deref(), Some("Build software"));
    assert_eq!(title.text_color, Some(l.c("text-primary")));
    assert_eq!(line.text_color, Some(colour(&l, &cascade(".lc-teamtemplate__line", "color"))));
    assert_eq!(names.text_color, Some(colour(&l, &cascade(".lc-hometeam__route", "color"))));
    let gap = px(&l, &cascade(".lc-hometeam__text", "gap"));
    assert_eq!(line.rect[1] - (title.rect[1] + title.rect[3]), gap);
    assert_eq!(names.rect[1] - (line.rect[1] + line.rect[3]), gap);
}

#[test]
fn the_head_is_homes_section_name_with_team_from_an_image_and_new_teammate_at_its_end() {
    let rt = home(true);
    let l = crate::look::controls::Look::new(true);
    let head = by_key(&rt, "home-templates-head");
    assert_eq!(type_::TITLE.size, px(&l, &cascade(".lc-hometeam__head", "font-size")));
    assert_eq!(type_::TITLE.weight, cascade(".lc-hometeam__head", "font-weight").parse::<f32>().unwrap());
    assert_eq!(head.text_color, Some(colour(&l, &cascade(".lc-hometeam__head", "color"))));
    let top = by_key(&rt, "home-templates-top");
    let image = by_key(&rt, "home-team-from-image");
    let add = by_key(&rt, "home-templates-new-teammate");
    assert_eq!(add.rect[0] + add.rect[2], top.rect[0] + top.rect[2], "at the head's end");
    // The row's `--lc-space-4` and the chip's own `--lc-space-3` (`.lc-teamtemplates__image + .lc-chipbutton`).
    assert_eq!(add.rect[0] - (image.rect[0] + image.rect[2]), px(&l, &cascade(".lc-hometeam__top", "gap")) + px(&l, &cascade(".lc-teamtemplates__image + .lc-chipbutton", "margin-left")));
    let grid = by_key(&rt, "home-templates-grid");
    assert_eq!(grid.rect[1] - (top.rect[1] + top.rect[3]), px(&l, &cascade(".lc-hometeam", "gap")));
}

#[test]
fn the_note_is_the_description_size_muted_and_a_team_that_could_not_be_made_says_why_in_amber() {
    let mut rt = home(true);
    let l = crate::look::controls::Look::new(true);
    let note = by_key(&rt, "home-templates-note");
    assert_eq!(type_::BODY.size, px(&l, &cascade(".lc-teamtemplates__note", "font-size")));
    assert_eq!(note.text_color, Some(colour(&l, &cascade(".lc-teamtemplates__note", "color"))));
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("home-templates-problem")));
    // No data folder here: App.tsx's "could not be made here", under the cards, and nothing else changes.
    let (x, y) = rt.find("home-template-software").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 {
        rt.frame(0.05);
    }
    let problem = by_key(&rt, "home-templates-problem");
    assert_eq!(problem.text.as_deref(), Some("That team could not be made here."));
    assert_eq!(problem.text_color, Some(l.c("amber-text")));
    assert_eq!(problem.role, "alert");
    let grid = by_key(&rt, "home-templates-grid");
    let note = by_key(&rt, "home-templates-note");
    assert!(problem.rect[1] > grid.rect[1] + grid.rect[3] && problem.rect[1] < note.rect[1], "between the cards and the note");
}

#[test]
fn a_card_says_the_team_and_who_is_on_it_and_hovers_on_the_hover_edge() {
    let mut rt = home(true);
    let l = crate::look::controls::Look::new(true);
    let card = by_key(&rt, "home-template-money");
    assert_eq!(card.label.as_deref(), Some("Start with the Research & money team: Sable, Penny, Rook"));
    rt.pointer_move(card.rect[0] + 4.0, card.rect[1] + 4.0);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let card = by_key(&rt, "home-template-money");
    assert_eq!(card.border, colour(&l, &cascade(".lc-hometeam__card:hover", "border-color")));
}

#[test]
fn a_short_home_gives_each_card_66_and_8_over_and_under() {
    // Home decides it is short from what it measures (FirstLaunch.tsx `homeIsShort`): a window too short for the
    // smallest cover.
    let rt = home_sized(true, 560.0);
    assert!(rt.state.home.fit.tight, "Home is short at 560");
    let l = crate::look::controls::Look::new(true);
    let tight = |p: &str| {
        let head = "\n.lc-empty.is-tight .lc-hometeam__card {";
        let at = SHELL_CSS.find(head).unwrap() + head.len();
        let body = &SHELL_CSS[at..];
        let body = &body[..body.find('}').unwrap()];
        body.split(';').filter_map(|d| d.split_once(':')).find(|(k, _)| k.trim() == p).map(|(_, v)| v.trim().to_owned()).unwrap()
    };
    let card = by_key(&rt, "home-template-software");
    let face = by_key(&rt, "bot-static-template_software_Wren-30");
    assert_eq!(face.rect[1] - card.rect[1], 1.0 + px(&l, &tight("padding-top")));
    assert!(card.rect[3] >= px(&l, &tight("min-height")));
}

#[test]
fn a_team_made_from_a_card_keeps_the_faces_the_card_showed() {
    // App.tsx makeTeamFrom (6679-6688): each teammate made with `templateAvatar`, the card's own bot on its seeded face.
    let root = std::env::temp_dir().join(format!("locust-template-avatars-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut s = State::default();
    s.data = Some(store.clone());
    apply_template(&mut s, "writing");
    assert_eq!(s.home.template_problem, None);
    let team = people::team(&store).unwrap();
    for (name, shape, face) in [("Quill", "flower", "mouth"), ("Iris", "cloud", "eyes"), ("Moss", "pebble", "mouth")] {
        let mate = team["teammates"].as_array().unwrap().iter().find(|m| m["name"] == name).unwrap_or_else(|| panic!("{name} made"));
        let parts = crate::look::faces::seed_parts(&format!("template_writing_{name}"));
        assert_eq!(mate["avatar"]["bot"]["shape"], shape, "{name}");
        assert_eq!(mate["avatar"]["bot"]["face"], face, "{name}");
        assert_eq!((mate["avatar"]["headwear"].as_u64(), mate["avatar"]["accessory"].as_u64(), mate["avatar"]["mouth"].as_u64()), (Some(parts[0] as u64), Some(parts[1] as u64), Some(parts[2] as u64)), "{name}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
