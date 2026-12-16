use super::*;
use crate::pet_faces::Sheet;
use locust_core::bot_spec::{PetRef, PetSource};
use std::sync::Arc;

const HOME_TEAM: &str = include_str!("../../../desktop/src/renderer/src/components/HomeTeam.tsx");
const BOARD: &str = include_str!("../../../desktop/src/renderer/src/components/BoardScreen.tsx");
const BOT_SIZES: &str = include_str!("../../../desktop/src/renderer/src/botSizes.ts");

fn mount(scene: fn(&mut State), who: &str) -> (rune::Runtime<State>, String) {
    let mut s = State::default();
    scene(&mut s);
    let mate = s.teammates.iter().find(|mate| mate.name == who).expect("scene's teammate");
    let id = mate.id.clone();
    s.looks.entry(id.clone()).or_insert_with(|| native::FaceLook {
        hue: "lime".into(), parts: None, bot: None, bot_screen: None, pet: None,
    }).pet = Some(PetRef { id: "hoodie-cat".into(), source: PetSource::Bundled, screen: None });
    s.settings_panel.settings.terminal_faces = false;
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    let img = cache.rgba(2, 2, vec![200u8; 16]);
    let cells = (0..11).flat_map(|row| (0..8).map(move |col| (row, col))).map(|cell| (cell, img.clone())).collect();
    s.pet_faces.sheets.borrow_mut().insert("bundled/hoodie-cat".into(), Sheet::Ready {
        cells, rows: 11, tweens: 1, puppet: None,
    });
    let mut rt = rune::Runtime::new(s, crate::view, (1450.0, 1050.0), rune::Env::new(true, 1.0));
    for _ in 0..12 { rt.frame(0.025); }
    (rt, id)
}

fn assert_pet(rt: &rune::Runtime<State>, card: &str, slot: &str, size: f32) {
    let elements = rt.elements();
    let index = |key: &str| elements.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} was not drawn"));
    let card = index(card);
    let pet = index(&format!("pet-{slot}"));
    assert!(std::iter::successors(elements[pet].parent, |&i| elements[i].parent).any(|i| i == card), "pet is inside its own card");
    assert_eq!(crate::look::faces::drawn_pet(slot).as_deref(), Some("hoodie-cat"), "this card drew the worn pet");
    assert!((elements[pet].rect[2] - size).abs() < 0.5 && (elements[pet].rect[3] - size).abs() < 0.5,
        "pet footprint {:?}, expected {size}", elements[pet].rect);
}

// case: HomeTeam.tsx:123–125, TeammateBot.tsx:465–481 — the Home tile draws its teammate's worn pet.
#[test]
fn the_home_teammates_card_draws_its_worn_pet() {
    let bot = HOME_TEAM.lines().find(|line| line.contains("<TeammateBot") && line.contains("avatar={mate.avatar}")).unwrap();
    let size = bot.split("size={").nth(1).unwrap().split('}').next().unwrap().parse().unwrap();
    let (rt, id) = mount(home_reference_scene, "Argon");
    assert_pet(&rt, &format!("home-card-{id}"), &format!("home-card-face-{id}"), size);
}

// case: BoardScreen.tsx:193–196, botSizes.ts:41, TeammateBot.tsx:465–481 — the conversation card draws the owner's worn pet.
#[test]
fn the_board_conversation_card_draws_its_owners_worn_pet() {
    assert!(BOARD.lines().any(|line| line.contains("avatar={by.avatar}") && line.contains("size={BOT_SIZE.conversationOwner}")));
    let size = BOT_SIZES.lines().find_map(|line| line.trim().strip_prefix("conversationOwner:"))
        .unwrap().trim().trim_end_matches(',').parse().unwrap();
    let (rt, _) = mount(board_scene, "Codec");
    assert_pet(&rt, "board-card-m_done", "board-card-face-m_done", size);
}
