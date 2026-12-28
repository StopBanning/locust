use super::*;
use crate::buddy::{PetChoice, PetSheet, State};
use locust_core::buddy::moves::{Doing, Pose};

fn pet(source: &str, id: &str, name: &str) -> PetChoice {
    PetChoice { source: source.into(), id: id.into(), name: name.into() }
}

fn chosen(source: &str, id: &str) -> Option<(String, String)> {
    Some((source.into(), id.into()))
}

fn menu(settings: &BuddySettings, pets: &[PetChoice]) -> Vec<DotItem> {
    dot_menu_named(&Board::new(), settings, Some(false), &Status::Absent, &HashMap::new(), pets).into_iter().filter(|item| item.id.starts_with("avatar")).collect()
}

fn with_pixel_buddies() -> State {
    let mut s = State::new(BuddySettings::default());
    s.pets = crate::buddy::pet_choices(None);
    s
}

#[test]
fn a_new_buddy_is_the_furry_ghost_and_it_heads_the_menu() {
    let s = with_pixel_buddies();
    assert_eq!(s.settings.pet, None);
    let menu = menu(&s.settings, &s.pets);
    assert_eq!((menu[0].id.as_str(), menu[0].label.as_str()), ("avatar", "Buddy: Furry ghost"));
    assert_eq!((menu[1].label.as_str(), menu[1].checked), ("Furry ghost", true));
    let names: Vec<&str> = menu[2..].iter().map(|item| item.label.as_str()).collect();
    assert_eq!(names, ["Duckling", "Cat", "Robot", "Frog", "Ladybug", "Hamster", "Axolotl", "Crab", "Pixel ghost"]);
    assert!(menu[2..].iter().all(|item| !item.checked));
}

#[test]
fn the_menu_names_and_ticks_the_one_chosen() {
    let pets = [pet("gallery", "rocky", "Rocky"), pet("codex", "rocky", "Other Rocky")];
    let of = |pick: Option<(String, String)>| {
        let menu = menu(&BuddySettings { pet: pick, ..BuddySettings::default() }, &pets);
        (menu[0].label.clone(), menu.iter().filter(|item| item.checked).map(|item| item.label.clone()).collect::<Vec<_>>())
    };
    assert_eq!(of(chosen("gallery", "rocky")), ("Buddy: Rocky".into(), vec!["Rocky".into()]));
    // The same id from another source is another pet, and one no longer installed goes by its id.
    assert_eq!(of(chosen("codex", "rocky")), ("Buddy: Other Rocky".into(), vec!["Other Rocky".into()]));
    assert_eq!(of(chosen("gallery", "gone")), ("Buddy: gone".into(), vec![]));
}

#[test]
fn every_pixel_buddy_can_be_picked_is_drawn_at_once_and_the_furry_ghost_comes_back() {
    let mut s = with_pixel_buddies();
    for pet in s.pets.clone() {
        assert_eq!(dot_picked(&mut s, &format!("avatar:buddy:{}", pet.id), None), DotEffect::Nothing);
        assert_eq!(s.settings.pet, chosen("buddy", &pet.id));
        let PetSheet::Buddy(poses) = &s.sheet else { panic!("{} is not drawn", pet.name) };
        assert_eq!(poses.len(), 12, "{}", pet.name);
        assert!(s.ghost_activity().is_none(), "the furry ghost is not drawn under {}", pet.name);
        assert_eq!(s.buddy_stance(0).expect("it stands").pose, Pose::Stand);
    }
    dot_picked(&mut s, "avatar:furry", None);
    assert_eq!(s.settings.pet, None);
    assert!(matches!(s.sheet, PetSheet::None) && s.ghost_activity().is_some() && s.buddy_stance(0).is_none());
}

#[test]
fn no_buddy_is_cut_at_the_edges_of_its_sheet() {
    // A cell's outermost pixels are empty, so nothing drawn runs into the next pose or past the sheet.
    for pet in crate::buddy::pet_choices(None) {
        let bytes = crate::buddy_pixel::sheet(&pet.id).expect("a sheet");
        let (width, height, rgba) = crate::pet_picks::decode_webp(bytes).expect("a webp");
        let clear = |x: u32, y: u32| rgba[((y * width + x) * 4 + 3) as usize] < 32;
        for x in 0..width {
            assert!([0, 215, 216, 431].iter().all(|y| clear(x, *y)), "{}: column {x}", pet.name);
        }
        for y in 0..height {
            assert!((0..width).filter(|x| x % 192 == 0 || x % 192 == 191).all(|x| clear(x, y)), "{}: line {y}", pet.name);
        }
    }
}

#[test]
fn a_pick_brings_a_hidden_buddy_out_and_an_unknown_one_changes_nothing() {
    let mut s = with_pixel_buddies();
    s.settings.look = Look::DotOnly;
    dot_picked(&mut s, "avatar:gallery:gone", None);
    assert_eq!((s.settings.pet.clone(), s.settings.look), (None, Look::DotOnly));
    dot_picked(&mut s, "avatar:buddy:frog", None);
    assert_eq!((s.settings.pet.clone(), s.settings.look), (chosen("buddy", "frog"), Look::Pet));
}

#[test]
fn an_installed_pets_last_sheet_is_dropped_for_the_furry_ghost() {
    let mut s = State::new(BuddySettings { pet: chosen("gallery", "rocky"), ..BuddySettings::default() });
    s.sheet = PetSheet::Ready { cells: HashMap::new(), rows: 9, tweens: 1 };
    dot_picked(&mut s, "avatar:furry", None);
    assert!(matches!(s.sheet, PetSheet::None));
}

#[test]
fn a_pixel_buddy_answers_a_pat_the_sessions_and_the_hand() {
    let mut s = with_pixel_buddies();
    s.screens = || vec![[0.0, 25.0, 1512.0, 957.0]];
    dot_picked(&mut s, "avatar:buddy:cat", None);
    let doing = |s: &State, at: u64| s.buddy_doing(at).expect("a buddy").0;
    assert_eq!(doing(&s, 0), Doing::Resting);
    crate::buddy::pet_clicked_at(&mut s, 1_000);
    crate::buddy::pet_clicked_at(&mut s, 1_100);
    assert_eq!(doing(&s, 1_150), Doing::Squeezed);
    assert!(matches!(doing(&s, 1_600), Doing::Act(_)));
    // It draws every step of it.
    assert!(crate::buddy::next_wake_ms(&s, 1_600).is_some_and(|at| at <= 1_640));
    crate::buddy::pet_drag_began(&mut s, (0.0, 0.0), (500.0, 500.0));
    assert!(!matches!(doing(&s, 1_600), Doing::Carried { .. }), "a press alone does not lift it");
    crate::buddy::pet_drag_moved(&mut s, (560.0, 500.0));
    assert!(matches!(doing(&s, 1_600), Doing::Carried { .. }));
    // Put down at the time of the last pat, 1,100.
    crate::buddy::pet_drag_ended(&mut s, false, None);
    assert_eq!(doing(&s, 1_150), Doing::Landed);
    assert!(matches!(doing(&s, 1_600), Doing::Act(_)));
}

#[test]
fn ascii_is_a_switch_for_the_furry_ghost_and_every_pixel_buddy() {
    let mut s = with_pixel_buddies();
    assert!(!s.settings.ascii, "off until asked for");
    dot_picked(&mut s, "ascii", None);
    assert!(matches!(&s.sheet, PetSheet::Ascii(id) if id == "furry") && s.ghost_activity().is_none());
    for pet in s.pets.clone() {
        dot_picked(&mut s, &format!("avatar:buddy:{}", pet.id), None);
        assert!(matches!(&s.sheet, PetSheet::Ascii(id) if *id == pet.id), "{}", pet.name);
        assert_eq!(s.buddy_stance(0).expect("it stands").pose, Pose::Stand);
    }
    // Off again, the picture is back; and the furry ghost is himself.
    dot_picked(&mut s, "ascii", None);
    assert!(matches!(s.sheet, PetSheet::Buddy(_)));
    dot_picked(&mut s, "avatar:furry", None);
    assert!(matches!(s.sheet, PetSheet::None) && s.ghost_activity().is_some());
}

#[test]
fn an_installed_pet_has_no_ascii_switch_and_stays_a_picture() {
    let settings = BuddySettings { pet: chosen("gallery", "rocky"), ascii: true, ..BuddySettings::default() };
    let menu = dot_menu_named(&Board::new(), &settings, None, &Status::Absent, &HashMap::new(), &[pet("gallery", "rocky", "Rocky")]);
    assert!(menu.iter().all(|item| item.id != "ascii"));
    let mut s = State::new(settings);
    crate::buddy::pet_changed(&mut s, None);
    assert!(!matches!(s.sheet, PetSheet::Ascii(_)));
}
