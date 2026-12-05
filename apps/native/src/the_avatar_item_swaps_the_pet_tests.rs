use super::*;
use crate::buddy::{PetChoice, PetSheet, State};

fn pet(source: &str, id: &str, name: &str) -> PetChoice {
    PetChoice { source: source.into(), id: id.into(), name: name.into() }
}

fn chosen(source: &str, id: &str) -> Option<(String, String)> {
    Some((source.into(), id.into()))
}

#[test]
fn the_avatar_steps_from_the_ghost_through_each_installed_pet_and_back() {
    let pets = [pet("gallery", "rocky", "Rocky"), pet("bundled", "mochi", "Mochi")];
    assert_eq!(next_avatar(&None, &pets), chosen("gallery", "rocky"));
    assert_eq!(next_avatar(&chosen("gallery", "rocky"), &pets), chosen("bundled", "mochi"));
    assert_eq!(next_avatar(&chosen("bundled", "mochi"), &pets), None);
    // A pet taken off the computer steps back to the ghost, and with no pets the ghost stays.
    assert_eq!(next_avatar(&chosen("gallery", "gone"), &pets), None);
    assert_eq!(next_avatar(&None, &[]), None);
    // The same id from another source is another pet.
    assert_eq!(next_avatar(&chosen("codex", "rocky"), &pets), None);
}

#[test]
fn the_menu_names_the_avatar_by_the_pets_own_name() {
    let pets = [pet("gallery", "rocky", "Rocky")];
    let label = |settings: &BuddySettings| {
        dot_menu_named(&Board::new(), settings, Some(false), &Status::Absent, &HashMap::new(), &pets).into_iter().find(|item| item.id == "avatar").unwrap().label
    };
    assert_eq!(label(&BuddySettings::default()), "Avatar: Ghost");
    assert_eq!(label(&BuddySettings { pet: chosen("gallery", "rocky"), ..BuddySettings::default() }), "Avatar: Rocky");
    assert_eq!(label(&BuddySettings { pet: chosen("gallery", "gone"), ..BuddySettings::default() }), "Avatar: gone");
}

#[test]
fn pressing_the_avatar_swaps_the_pet_and_back_to_the_ghost_drops_the_sheet() {
    let mut s = State::new(BuddySettings::default());
    s.pets = vec![pet("gallery", "rocky", "Rocky")];
    assert_eq!(dot_picked(&mut s, "avatar", None), DotEffect::Nothing);
    assert_eq!(s.settings.pet, chosen("gallery", "rocky"));
    s.sheet = PetSheet::Ready { cells: HashMap::new(), rows: 9, tweens: 1 };
    dot_picked(&mut s, "avatar", None);
    assert_eq!(s.settings.pet, None);
    assert!(matches!(s.sheet, PetSheet::None), "the ghost is drawn again, not Rocky's last sheet");
}
