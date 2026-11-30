//! TeamCard.tsx's ShareTeamDialog and TeamCardView, drawn: the 640 dialog, the 560 card with LOCUST and the count, the
//! teammates two to a row (face, name, role, model), the foot words, what the image carries, and Close beside Save image.
//! Electron's own cases for the card are its data (team_picture_tests); these measure what its stylesheet decides, each
//! size and colour read from shell.css and the tokens (the repository's copy matches 3f8b2e0b2 in every rule read here).
use super::*;
use rune::{Env, Runtime};
use serde_json::json;

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let start = SHELL_CSS.find(&head).unwrap_or_else(|| panic!("no `{selector}` rule in shell.css")) + head.len();
    let body = &SHELL_CSS[start..];
    &body[..body.find('}').expect("a closed rule")]
}

fn decl(selector: &str, property: &str) -> String {
    rule(selector)
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .find(|(p, _)| p.trim() == property)
        .map(|(_, v)| v.trim().to_owned())
        .unwrap_or_else(|| panic!("`{selector}` has no `{property}`"))
}

/// A token's own value in tokens.css's first (dark) block, for values that are not px (`0.14em`, `700`).
fn token_value(name: &str) -> String {
    let head = format!("--lc-{name}:");
    let start = TOKENS_CSS.find(&head).unwrap_or_else(|| panic!("no --lc-{name}")) + head.len();
    TOKENS_CSS[start..].split(';').next().unwrap().trim().to_owned()
}

fn px(l: &crate::look::controls::Look, value: &str) -> f32 {
    let value = value.trim();
    if let Some(token) = value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')) {
        return l.t.px(token);
    }
    value.strip_suffix("px").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{value} is not px"))
}

fn colour(l: &crate::look::controls::Look, value: &str) -> Color {
    l.c(value.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value} is not a token")))
}

thread_local! {
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn dialog_view(s: &State, _: &mut rune::Cx<State>) -> El {
    // As main.rs mounts it: inside a scrim that fills the window and centres it.
    el().w_full().h_full().center().child(share_card_dialog(s, &Palette::new(DARK.with(std::cell::Cell::get))))
}

fn mates() -> Value {
    json!([
        {"teammateId": "tm_wren", "name": "Wren", "role": "Code & Migrations", "hue": "amber", "route": {"runtime": "codex", "model": "gpt-5.1-codex", "mode": "ask"}},
        {"teammateId": "tm_juno", "name": "Juno", "role": "Custom", "roleTitle": "Release captain", "hue": "teal", "route": {"runtime": "claude", "model": "claude-sonnet-4-5", "mode": "ask"}},
        {"teammateId": "tm_atlas", "name": "Atlas", "role": "Docs & QA", "hue": "rose", "route": {"runtime": "ollama", "model": "own-llama", "mode": "ask"}},
        {"teammateId": "tm_moss", "name": "Moss", "role": "Writer", "hue": "lime"}
    ])
}

fn opened_with(dark: bool, teammates: Value) -> Runtime<State> {
    DARK.with(|d| d.set(dark));
    let mut s = State::default();
    s.people_panel.team = json!({ "teammates": teammates });
    s.people_panel.share_card_open = true;
    let mut rt = Runtime::new(s, dialog_view, (1215.0, 900.0), Env::new(dark, 1.0));
    for _ in 0..3 {
        rt.frame(0.05);
    }
    rt
}

fn opened(dark: bool) -> Runtime<State> {
    opened_with(dark, mates())
}

fn by_key(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 {
        rt.frame(0.05);
    }
}

#[test]
fn the_dialog_is_640_wide_with_the_dialog_head_and_its_x() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let dialog = by_key(&rt, "team-card-dialog");
    assert_eq!(dialog.rect[2], px(&l, &decl(".lc-shareteam", "width")));
    assert_eq!(dialog.radius, px(&l, &decl(".lc-dialog", "border-radius")));
    assert_eq!(dialog.fill, colour(&l, &decl(".lc-dialog", "background")));
    assert_eq!(dialog.role, "dialog");
    let title = by_key(&rt, "dialog-title");
    assert_eq!(title.text.as_deref(), Some("Share your team"));
    assert_eq!(type_::DIALOG_TITLE.size, px(&l, &decl(".lc-dialog__title", "font-size")));
    let close = by_key(&rt, "team-card-close");
    assert_eq!((close.rect[2], close.rect[3]), (px(&l, &decl(".lc-dialog__close", "width")), px(&l, &decl(".lc-dialog__close", "height"))));
    // `margin-left: auto`: the X at the head's end, 12 in (the head's right padding) and the edge's 1.
    assert_eq!(close.rect[0] + close.rect[2], dialog.rect[0] + dialog.rect[2] - 1.0 - 12.0);
    assert_eq!(close.role, "button");
}

#[test]
fn the_card_is_560_on_the_raised_fill_with_a_card_edge_radius_16_and_24_inside_centred_in_the_body() {
    for dark in [true, false] {
        let rt = opened(dark);
        let l = crate::look::controls::Look::new(dark);
        let card = by_key(&rt, "share-card");
        let dialog = by_key(&rt, "team-card-dialog");
        assert_eq!(card.rect[2], px(&l, &decl(".lc-teamcard", "width")));
        assert_eq!(card.fill, colour(&l, &decl(".lc-teamcard", "background")));
        assert_eq!(card.radius, px(&l, &decl(".lc-teamcard", "border-radius")));
        assert_eq!(card.border, colour(&l, decl(".lc-teamcard", "border").trim_start_matches("1px solid ")));
        // `.lc-shareteam__frame { align-self: center }`: as far from either side of the dialog.
        let left = card.rect[0] - dialog.rect[0];
        let right = dialog.rect[0] + dialog.rect[2] - (card.rect[0] + card.rect[2]);
        assert!((left - right).abs() < 0.5, "centred: {left} {right}");
        // 18 above it in the body (`.lc-dialog__body { padding: 18px }`), under the head.
        let head_bottom = by_key(&rt, "dialog-title").rect[1];
        assert!(card.rect[1] > head_bottom);
        let brand = by_key(&rt, "share-card-brand");
        let inside = px(&l, &decl(".lc-teamcard", "padding"));
        assert_eq!(brand.rect[0], card.rect[0] + 1.0 + inside, "the edge, then `--lc-space-7`");
        let grid = by_key(&rt, "share-card-grid");
        let gap = px(&l, &decl(".lc-teamcard", "gap"));
        let head_box = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("share-card-count") || e.key.as_deref() == Some("share-card-brand")).map(|e| e.rect[1] + e.rect[3]).fold(0.0_f32, f32::max);
        assert!((grid.rect[1] - (head_box + gap)).abs() < 1.0, "the head, `--lc-space-6`, the grid: {} {}", grid.rect[1], head_box);
    }
}

#[test]
fn locust_is_the_title_type_tracked_and_the_count_is_mono_caption_muted_at_the_other_end() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let brand = by_key(&rt, "share-card-brand");
    assert_eq!(brand.text.as_deref(), Some("LOCUST"));
    assert_eq!(brand.text_color, Some(colour(&l, &decl(".lc-teamcard__brand", "color"))));
    assert_eq!(decl(".lc-teamcard__brand", "font-size"), "var(--lc-title-size)");
    assert_eq!(type_::TEAM_CARD_BRAND.size, px(&l, &token_value("title-size")));
    assert_eq!(type_::TEAM_CARD_BRAND.weight, token_value("title-weight").parse::<f32>().unwrap());
    let em: f32 = token_value("title-tracking").strip_suffix("em").unwrap().parse().unwrap();
    assert_eq!(type_::TEAM_CARD_BRAND.tracking, em * type_::TEAM_CARD_BRAND.size);
    let (w, _) = rune::text::measure("LOCUST", &[], type_::TEAM_CARD_BRAND, None);
    assert_eq!(brand.rect[2], w, "drawn at that type");
    let count = by_key(&rt, "share-card-count");
    assert_eq!(count.text.as_deref(), Some("4 teammates"));
    assert_eq!(count.text_color, Some(colour(&l, &decl(".lc-teamcard__count", "color"))));
    assert_eq!(l.ty.mono.size, px(&l, &decl(".lc-teamcard__count", "font-size")));
    let card = by_key(&rt, "share-card");
    let inside = px(&l, &decl(".lc-teamcard", "padding"));
    assert_eq!(count.rect[0] + count.rect[2], card.rect[0] + card.rect[2] - 1.0 - inside, "`space-between`: at the card's other end");
    let one = opened_with(true, json!([mates()[0].clone()]));
    assert_eq!(by_key(&one, "share-card-count").text.as_deref(), Some("1 teammate"));
}

#[test]
fn the_teammates_stand_two_to_a_row_16_apart_and_24_between_the_columns() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let [wren, juno, atlas, moss] = ["tm_wren", "tm_juno", "tm_atlas", "tm_moss"].map(|id| by_key(&rt, &format!("share-card-member-{id}")));
    let gaps: Vec<f32> = decl(".lc-teamcard__grid", "gap").split_whitespace().map(|v| px(&l, v)).collect();
    assert_eq!(decl(".lc-teamcard__grid", "grid-template-columns"), "repeat(2, minmax(0, 1fr))");
    assert_eq!(wren.rect[1], juno.rect[1], "Wren and Juno share a row");
    assert_eq!(atlas.rect[1], moss.rect[1], "Atlas and Moss share the next");
    assert_eq!(atlas.rect[0], wren.rect[0], "one left edge");
    assert_eq!(juno.rect[0], wren.rect[0] + wren.rect[2] + gaps[1], "`--lc-space-7` between the columns");
    assert_eq!(wren.rect[2], juno.rect[2], "two equal columns");
    let row_bottom = wren.rect[1] + wren.rect[3].max(juno.rect[3]);
    assert!((atlas.rect[1] - (row_bottom + gaps[0])).abs() < 1.0, "`--lc-space-6` between the rows: {} {}", atlas.rect[1], row_bottom);
    // An odd one out keeps its column's width.
    let three = opened_with(true, json!([mates()[0].clone(), mates()[1].clone(), mates()[2].clone()]));
    assert_eq!(by_key(&three, "share-card-member-tm_atlas").rect[2], by_key(&three, "share-card-member-tm_wren").rect[2]);
}

#[test]
fn a_teammate_is_its_44_face_then_its_name_role_and_model_2_apart() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let member = by_key(&rt, "share-card-member-tm_wren");
    let face = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("bot-static-tm_wren-44")).expect("Wren's face at 44");
    assert_eq!((face.rect[2], face.rect[3]), (44.0, 44.0));
    assert_eq!(face.rect[0], member.rect[0]);
    let name = by_key(&rt, "share-card-member-tm_wren-name");
    let role = by_key(&rt, "share-card-member-tm_wren-role");
    let model = by_key(&rt, "share-card-member-tm_wren-model");
    assert_eq!(name.rect[0], face.rect[0] + 44.0 + px(&l, &decl(".lc-teamcard__member", "gap")), "`--lc-space-5` from the face");
    assert_eq!(name.text.as_deref(), Some("Wren"));
    assert_eq!(name.text_color, Some(colour(&l, &decl(".lc-teamcard__name", "color"))));
    assert_eq!(type_::CONTROL_STRONG.size, px(&l, &decl(".lc-teamcard__name", "font-size")));
    assert_eq!(type_::CONTROL_STRONG.weight, decl(".lc-teamcard__name", "font-weight").parse::<f32>().unwrap());
    assert_eq!(role.text.as_deref(), Some("Code & Migrations"));
    assert_eq!(role.text_color, Some(colour(&l, &decl(".lc-teamcard__role", "color"))));
    assert_eq!(type_::BODY.size, px(&l, &decl(".lc-teamcard__role", "font-size")));
    let gap = px(&l, &decl(".lc-teamcard__text", "gap"));
    assert!((role.rect[1] - (name.rect[1] + name.rect[3] + gap)).abs() < 0.5, "2 under the name");
    assert!((model.rect[1] - (role.rect[1] + role.rect[3] + gap)).abs() < 0.5, "2 under the role");
    let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(locust_core::teammate_tooltip::route_model_name("codex", "gpt-5.1-codex").as_str())).expect("the model by its route name");
    assert_eq!(words.text_color, Some(colour(&l, &decl(".lc-teamcard__model", "color"))));
    assert_eq!(l.ty.mono.size, px(&l, &decl(".lc-teamcard__model", "font-size")));
    // TeamCard.tsx:36: a custom role says its title.
    assert_eq!(by_key(&rt, "share-card-member-tm_juno-role").text.as_deref(), Some("Release captain"));
}

#[test]
fn no_model_line_for_a_model_of_ones_own_or_none_set() {
    let rt = opened(true);
    assert!(rt.find("share-card-member-tm_juno-model").is_some(), "Claude's model is said");
    assert!(rt.find("share-card-member-tm_atlas-model").is_none(), "own-llama is the person's own");
    assert!(rt.find("share-card-member-tm_moss-model").is_none(), "no route, no model");
}

#[test]
fn the_card_foot_says_how_to_add_it_over_a_hairline_in_the_caption_muted() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let foot = by_key(&rt, "share-card-foot");
    assert_eq!(foot.text.as_deref(), Some("To add this team, open this image in Locust with Add team from image."));
    assert_eq!(foot.text_color, Some(colour(&l, &decl(".lc-teamcard__foot", "color"))));
    assert_eq!(type_::CAPTION.size, px(&l, &decl(".lc-teamcard__foot", "font-size")));
    assert_eq!(foot.border, colour(&l, decl(".lc-teamcard__foot", "border-top").trim_start_matches("1px solid ")));
    let (_, h) = rune::text::measure("To add this team, open this image in Locust with Add team from image.", &[], type_::CAPTION, Some(foot.rect[2]));
    assert!((foot.rect[3] - (h + px(&l, &decl(".lc-teamcard__foot", "padding-top")))).abs() < 0.5, "12 over the words");
}

#[test]
fn under_the_card_it_says_what_the_image_carries_in_the_muted_description() {
    let rt = opened(true);
    let l = crate::look::controls::Look::new(true);
    let claim = by_key(&rt, "team-card-claim");
    let words = claim.text.clone().unwrap();
    for said in ["name, role, look and model", "Routines arrive paused", "no conversations, memories, folders, limits, schedules or keys", "can add the team from it with Add team from image"] {
        assert!(words.contains(said), "{said}: {words}");
    }
    assert_eq!(claim.text_color, Some(colour(&l, &decl(".lc-shareteam__claim", "color"))));
    let card = by_key(&rt, "share-card");
    assert!((claim.rect[1] - (card.rect[1] + card.rect[3] + px(&l, &decl(".lc-shareteam__body", "gap")))).abs() < 0.5, "`--lc-space-4` under the card");
    assert!(rt.elements().iter().all(|e| !e.text.as_deref().is_some_and(|t| t.contains("Also carries") || t.contains("secrets and credentials"))), "Rust's own lines are gone");
}

#[test]
fn the_foot_is_close_then_save_image_the_one_filled_button() {
    for dark in [true, false] {
        let rt = opened(dark);
        let l = crate::look::controls::Look::new(dark);
        let dialog = by_key(&rt, "team-card-dialog");
        let close = by_key(&rt, "team-card-foot-close");
        let save = by_key(&rt, "team-card-save");
        assert_eq!(close.rect[0], dialog.rect[0] + 1.0 + 20.0, "the foot's 20 left padding, nothing pushing right");
        assert_eq!(save.rect[0], close.rect[0] + close.rect[2] + 10.0, "10 after Close");
        assert_eq!(close.rect[3], px(&l, &decl(".lc-button", "height")));
        assert_eq!(save.rect[3], px(&l, &decl(".lc-primarybutton", "height")));
        assert_eq!(save.fill, colour(&l, &decl(".lc-primarybutton", "background")));
        assert_eq!(save.radius, px(&l, &decl(".lc-primarybutton", "border-radius")));
        let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Save image")).unwrap();
        assert_eq!(words.text_color, Some(colour(&l, &decl(".lc-primarybutton", "color"))));
        let pad = px(&l, decl(".lc-primarybutton", "padding").split_whitespace().nth(1).unwrap());
        assert!((save.rect[2] - (words.rect[2] + 2.0 * pad + 2.0)).abs() < 0.5, "`--lc-space-6` either side and the edge");
    }
}

#[test]
fn saving_asks_where_with_electrons_words_stays_open_and_says_where_it_went() {
    let mut rt = opened(true);
    press(&mut rt, "team-card-save");
    assert!(rt.state.people_panel.share_card_busy, "busy while it saves");
    let (_, options) = rt.file_dialog().expect("the save dialog");
    assert_eq!(options.title, "Save your team as an image");
    assert_eq!(options.file_name.as_deref(), Some("Locust team.png"));
    // No store to read the team from: the save fails, as Electron's does, in its words, and the dialog stays.
    let path = std::env::temp_dir().join(format!("locust-share-card-{}.png", std::process::id()));
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    for _ in 0..3 {
        rt.frame(0.05);
    }
    assert!(!rt.state.people_panel.share_card_busy);
    assert!(rt.state.people_panel.share_card_open, "the dialog stays up");
    let said = by_key(&rt, "team-card-said");
    assert_eq!(said.text.as_deref(), Some("The team card could not be saved. Nothing was written."));
    assert_eq!(said.role, "status");
    let l = crate::look::controls::Look::new(true);
    assert_eq!(said.text_color, Some(colour(&l, &decl(".lc-shareteam__said", "color"))));
    // With a store, it is written and the dialog says where.
    let root = std::env::temp_dir().join(format!("locust-share-card-store-{}", std::process::id()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    rt.state.data = Some(store);
    press(&mut rt, "team-card-save");
    assert!(rt.find("team-card-said").is_none(), "what it said before is cleared");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    for _ in 0..3 {
        rt.frame(0.05);
    }
    assert!(path.is_file(), "the image is written");
    assert_eq!(by_key(&rt, "team-card-said").text, Some(format!("Saved to {}. Anyone with Locust can add this team from it.", path.display())));
    // A cancel says nothing.
    press(&mut rt, "team-card-save");
    rt.resolve_file_dialog(None).unwrap();
    for _ in 0..3 {
        rt.frame(0.05);
    }
    assert!(rt.find("team-card-said").is_none());
    let _ = (std::fs::remove_file(&path), std::fs::remove_dir_all(&root));
}

#[test]
fn save_image_waits_at_038_while_it_saves_and_close_forgets_what_was_said() {
    let mut rt = opened(true);
    press(&mut rt, "team-card-save");
    assert_eq!(decl(".lc-primarybutton:disabled", "opacity"), "0.38");
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let save = by_key(&rt, "team-card-save");
    assert!((save.opacity - 0.38).abs() < 1e-6, "at 0.38 while it saves: {}", save.opacity);
    assert!(rt.accessibility_json().to_string().contains("disabled"), "Save image is disabled while busy");
    rt.resolve_file_dialog(None).unwrap();
    rt.state.people_panel.share_card_said = Some("Saved to x.".into());
    rt.invalidate();
    rt.frame(0.05);
    press(&mut rt, "team-card-foot-close");
    assert!(!rt.state.people_panel.share_card_open);
    assert!(rt.state.people_panel.share_card_said.is_none(), "opened again, it starts clean");
}
