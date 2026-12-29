//! Electron's `a-teammate-can-be-a-pet.test.tsx`, "the look picker": the four cases, drawn in the real teammate form and
//! read through its accessibility tree. No data folder, so nothing is read or downloaded.

use super::*;
use crate::look_picker::tests::{checked_in, radios_in};
use serde_json::{json, Value};

fn form(avatar: Option<Value>) -> State {
    let mut s = State::default();
    s.settings_panel.settings.terminal_faces = true;
    let team = match &avatar {
        Some(avatar) => json!([{"teammateId":"tm_pet", "name":"Mochi", "hue":"lime", "role":"Docs & QA", "createdAt":"2026-10-03T00:00:00.000Z", "avatar": avatar}]),
        None => json!([]),
    };
    s.people_panel.team = json!({"teammates": team});
    crate::people_panel::edit(&mut s, avatar.as_ref().map(|_| "tm_pet"));
    s.people_panel.form_open = true;
    s
}

fn render(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| crate::people_panel::edit_form(s, &Palette::new(true)), (1100.0, 3000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn wearing_cat() -> Value {
    json!({"headwear": 1, "accessory": 2, "mouth": 3, "bot": {"shape": "droid", "face": "eyes"}, "pet": {"source": "bundled", "id": "hoodie-cat"}})
}

fn text_of(rt: &rune::Runtime<State>) -> String {
    rt.accessibility_json().to_string()
}

// case: offers exactly the pets Locust offers, under the bots, and no gallery (0.564)
#[test]
fn offers_exactly_the_pets_locust_offers_under_the_bots_and_no_gallery() {
    let rt = render(form(None));
    let tiles = radios_in(&rt, "team-pets");
    let names: Vec<&str> = tiles.iter().filter_map(|t| t["name"].as_str()).collect();
    assert_eq!(names, PET_PICKS.iter().map(|(_, name, _)| *name).collect::<Vec<_>>());
    // Electron shared/pet-picks.ts:32–52. Do not read the expected catalogue from the Rust picker.
    assert_eq!(names, [
        "Luna TechBot", "Pixel Terminal", "智屏小司令", "Reaper", "Glitchcat", "Dot", "Brew", "Rainbow Terminal Cat",
        "TmuxAI Official", "Meowbyte", "Robot", "Astro Bot", "Meowbot", "Bitty", "Cloud Puff", "Nori", "Bankr",
        "Cabin", "Dumpster Fire", "Macintosh", "Codex Buddy",
    ]);
    let all = text_of(&rt);
    assert!(!all.contains("Browse the gallery") && !all.contains("Search pets"));
    assert!(!all.contains("team-pet-hoodie-cat"), "no bundled Hoodie Cat tile");
    // Not on this computer yet: each says it downloads when picked.
    for tile in &tiles {
        assert!(tile.to_string().contains("downloads from openpets.dev when picked"), "{tile}");
    }
    assert!(all.contains("Rights stay with each pet\u{2019}s maker."));
}

// case: keeps a pet the teammate already wears that is not offered, shown as chosen
#[test]
fn keeps_a_pet_the_teammate_already_wears_that_is_not_offered_shown_as_chosen() {
    let rt = render(form(Some(wearing_cat())));
    assert_eq!(checked_in(&rt, "team-pets"), vec!["hoodie-cat".to_owned()]);
    assert_eq!(radios_in(&rt, "team-pets").len(), PET_PICKS.len() + 1);
}

// case: under a pet, steps the face choice aside and shows plain colours
#[test]
fn under_a_pet_steps_the_face_choice_aside_and_shows_plain_colours() {
    let rt = render(form(Some(wearing_cat())));
    assert!(!text_of(&rt).contains("\"team-look-face\""), "no Face choice under a pet");
    // No bot tile is the chosen one while a pet is worn.
    assert!(checked_in(&rt, "team-look-grid").is_empty());
    // Electron shell.css:11069–11075 uses a 24px circle, not a tinted face.
    let lime = element(&rt, "team-hue-lime");
    assert!(rt.elements().iter().any(|child| child.path == format!("{}/#0", lime.path)
        && child.rect[2..] == [24.0, 24.0] && child.radius == 12.0 && child.fill.a == 1.0));
}

// case: keeps the face choice for a bot
#[test]
fn keeps_the_face_choice_for_a_bot() {
    let rt = render(form(Some(json!({"headwear": 1, "accessory": 2, "mouth": 3, "bot": {"shape": "droid", "face": "eyes"}}))));
    assert!(text_of(&rt).contains("\"team-look-face\""));
    assert_eq!(checked_in(&rt, "team-look-grid").len(), 1);
}

#[test]
fn a_tile_says_its_name_once_the_pet_is_here_and_that_it_downloads_when_it_is_not() {
    assert_eq!(tile_help("Reaper", true), "Reaper");
    assert_eq!(tile_help("Reaper", false), "Reaper: downloads from openpets.dev when picked");
}

#[test]
fn a_webp_decodes_to_its_pixels_and_anything_else_to_none() {
    // A 1x1 lossless WebP of one opaque red pixel, made by the same library.
    let mut red = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut red).encode(&[255, 0, 0, 255], 1, 1, image::ExtendedColorType::Rgba8).unwrap();
    let (w, h, rgba) = decode_webp(&red).expect("decodes");
    assert_eq!((w, h, rgba.len()), (1, 1, 4));
    assert_eq!(rgba, vec![255, 0, 0, 255]);
    assert!(decode_webp(b"not a picture").is_none());
}

#[test]
fn a_pick_already_on_this_computer_goes_on_the_teammate_at_once_beside_its_bot() {
    let mut s = form(Some(json!({"headwear": 1, "accessory": 2, "mouth": 3, "bot": {"shape": "droid", "face": "eyes"}})));
    s.pet_picks.installed = Some(vec![PublicPet {
        source: PetSource::Gallery,
        id: "reaper".into(),
        display_name: "Reaper".into(),
        description: String::new(),
        rows: 11,
    }]);
    s.pet_picks.notice = Some("an old notice".into());
    pick(&mut s, "reaper");
    assert_eq!(s.people_panel.entry["avatar"]["pet"], json!({"source": "gallery", "id": "reaper"}));
    assert_eq!(s.people_panel.entry["avatar"]["bot"], json!({"shape": "droid", "face": "eyes"}), "the bot it falls back to stays");
    assert_eq!(s.pet_picks.notice, None);
    assert_eq!(s.pet_picks.adding, None, "nothing to download");
    let rt = render(s);
    assert_eq!(checked_in(&rt, "team-pets"), vec!["Reaper".to_owned()]);
}

// Taking pets out of the picker, several at once (0.569, usePetRemoval and PetRemovalControls).

fn names_of(rt: &rune::Runtime<State>) -> String {
    rt.accessibility_json().to_string()
}

#[test]
fn a_removal_reports_what_went_what_stays_on_whom_and_what_could_not_be_removed() {
    let done = Removal { removed: vec!["reaper".into()], ..Default::default() };
    assert_eq!(removal_report(&done), ("Removed 1 pet from the picker; Show removed brings any back.".into(), false));
    let done = Removal {
        removed: vec!["reaper".into(), "luna-techbot".into()],
        kept: vec![("luna-techbot".into(), vec!["Wren".into()])],
        failed: vec![],
    };
    assert_eq!(
        removal_report(&done).0,
        "Removed 2 pets from the picker; Show removed brings any back. Luna TechBot stays on Wren until they get another look."
    );
    let done = Removal { kept: vec![("reaper".into(), vec!["Wren".into(), "Sable".into(), "Juno".into()])], removed: vec!["reaper".into()], failed: vec![] };
    assert!(removal_report(&done).0.ends_with("Reaper stays on Wren, Sable and Juno until each gets another look."));
    let done = Removal { failed: vec!["reaper".into()], ..Default::default() };
    assert_eq!(removal_report(&done), ("Reaper could not be removed and is still in the picker.".into(), true));
    let done = Removal { failed: vec!["reaper".into(), "pixel-terminal".into()], ..Default::default() };
    assert_eq!(removal_report(&done).0, "Reaper and Pixel Terminal could not be removed and are still in the picker.");
}

#[test]
fn remove_some_turns_the_tiles_into_ticks_and_cancel_turns_them_back() {
    let mut s = form(None);
    s.pet_picks.report = Some(("old".into(), false));
    start_removing(&mut s);
    assert_eq!(s.pet_picks.report, None);
    let all = names_of(&render(std::mem::take(&mut s)));
    assert!(all.contains("Remove Reaper") && all.contains("Tick the pets to remove"), "{all}");
    let mut s = form(None);
    start_removing(&mut s);
    toggle_tick(&mut s, "reaper");
    toggle_tick(&mut s, "pixel-terminal");
    toggle_tick(&mut s, "pixel-terminal");
    assert_eq!(s.pet_picks.ticked, Some(vec!["reaper".to_owned()]));
    assert!(names_of(&render(std::mem::take(&mut s))).contains("\"Remove 1\""));
}

#[test]
fn removed_picks_are_left_out_until_show_removed_and_one_picked_again_comes_back() {
    let mut s = form(None);
    s.pet_picks.removed = vec!["reaper".into()];
    let rt = render(s);
    assert!(!radios_in(&rt, "team-pets").iter().any(|t| t["name"] == "Reaper"));
    let all = names_of(&rt);
    assert!(all.contains("1 removed.") && all.contains("Show removed"), "{all}");
    let mut s = form(None);
    s.pet_picks.removed = vec!["reaper".into()];
    s.pet_picks.show_removed = true;
    let rt = render(s);
    let reaper = radios_in(&rt, "team-pets").into_iter().find(|t| t["name"] == "Reaper").expect("shown");
    assert_eq!(reaper["description"], "Reaper: removed; pick it to bring it back");
    assert!(names_of(&rt).contains("Hide removed"));
}

#[test]
fn a_pick_a_teammate_wears_keeps_its_files_for_them() {
    let mut s = form(None);
    s.people_panel.team = json!({"teammates": [
        {"teammateId": "tm_a", "name": "Wren", "avatar": {"pet": {"source": "gallery", "id": "reaper"}}},
        {"teammateId": "tm_b", "name": "Sable", "avatar": {"pet": {"source": "codex", "id": "reaper"}}},
        {"teammateId": "tm_c", "name": "Juno", "avatar": {"bot": {"shape": "droid", "face": "eyes"}}}
    ]});
    assert_eq!(wearers(&s, "reaper"), vec!["Wren".to_owned()]);
    assert!(wearers(&s, "pixel-terminal").is_empty());
}

fn pet(source: PetSource, id: &str, name: &str) -> PublicPet {
    PublicPet { source, id: id.into(), display_name: name.into(), description: String::new(), rows: 11 }
}

#[test]
fn codexs_pets_and_a_worn_pet_not_offered_follow_the_picks_and_say_where_they_come_from() {
    let mochi = pet(PetSource::Codex, "mochi", "Mochi");
    let cat = pet(PetSource::Bundled, "hoodie-cat", "Hoodie Cat");
    let reaper = pet(PetSource::Gallery, "reaper", "Reaper");
    let installed = vec![mochi.clone(), cat.clone(), reaper];
    // Codex's always; the bundled cat only while worn; a gallery pick never (it has its own tile).
    assert_eq!(other_pets(Some(&installed), None), vec![mochi.clone()]);
    let worn_cat = PetRef { source: PetSource::Bundled, id: "hoodie-cat".into(), screen: None };
    assert_eq!(other_pets(Some(&installed), Some(&worn_cat)), vec![mochi.clone(), cat]);
    // Worn, not offered, the list not read yet: its tile now, named by its id.
    assert_eq!(other_pets(None, Some(&worn_cat)).iter().map(|p| p.display_name.clone()).collect::<Vec<_>>(), vec!["hoodie-cat".to_owned()]);
    assert_eq!(pet_origin(PetSource::Codex), "from Codex");
    assert_eq!(pet_origin(PetSource::Bundled), "comes with Locust");
    assert_eq!(pet_origin(PetSource::Gallery), "from openpets.dev");
    let mut s = form(None);
    s.pet_picks.installed = Some(installed);
    let rt = render(s);
    let tiles = radios_in(&rt, "team-pets");
    assert_eq!(tiles.len(), PET_PICKS.len() + 1);
    let last = tiles.last().unwrap();
    assert_eq!((last["name"].as_str(), last["description"].as_str()), (Some("Mochi"), Some("Mochi, from Codex")));
}


fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

// PetPicks.tsx:211–216. The installed tile wears immediately; it does not install or save a teammate.
#[test]
fn pressing_a_real_installed_pet_changes_only_the_draft_look() {
    let mut s = form(None);
    s.pet_picks.installed = Some(vec![pet(PetSource::Gallery, "reaper", "Reaper")]);
    let saved = s.people_panel.team.clone();
    let mut rt = render(s);
    press(&mut rt, "team-pet-reaper");
    assert_eq!(rt.state.people_panel.entry["avatar"]["pet"], json!({"source":"gallery","id":"reaper"}));
    assert_eq!(rt.state.people_panel.team, saved);
    assert_eq!(rt.state.pet_picks.adding, None);
    assert_eq!(element(&rt, "team-pets-caption").text.as_deref(), Some("Reaper, from openpets.dev"));
}

#[test]
fn an_old_pet_tile_does_not_change_the_look_when_a_download_started() {
    let mut s = form(None);
    s.pet_picks.installed = Some(vec![pet(PetSource::Gallery, "reaper", "Reaper")]);
    let before = s.people_panel.entry["avatar"].clone();
    let mut rt = render(s);
    // The old tile is still on screen. CSS disables it in the *next* frame.
    rt.update(|s, _| s.pet_picks.adding = Some("pixel-terminal".into()));
    press(&mut rt, "team-pet-reaper");
    assert_eq!(rt.state.people_panel.entry["avatar"], before);
    rt.settle_all();
    rt.frame(0.0);
    let other = element(&rt, "team-pet-reaper");
    assert!(!other.focusable);
    assert!((other.opacity - 0.55).abs() < 0.001);
}

#[test]
fn an_old_pet_tile_does_not_change_the_look_after_remove_some() {
    let mut s = form(None);
    s.pet_picks.installed = Some(vec![pet(PetSource::Gallery, "reaper", "Reaper")]);
    let before = s.people_panel.entry["avatar"].clone();
    let mut rt = render(s);
    rt.update(|s, _| start_removing(s));
    press(&mut rt, "team-pet-reaper");
    assert_eq!(rt.state.people_panel.entry["avatar"], before);
}

// Electron had no layout case. CSS:11017–11057,11092–11125 supplies the paint and numbers.
#[test]
fn remove_some_uses_text_actions_and_a_red_corner_cross_on_the_ticked_real_tile() {
    let mut rt = render(form(None));
    let some = element(&rt, "team-pets-remove-some");
    assert_eq!(some.border.a, 0.0);
    assert!((some.rect[3] - 20.15).abs() < 0.02);
    press(&mut rt, "team-pets-remove-some");
    rt.settle_all();
    rt.frame(0.0);
    let disabled = element(&rt, "team-pets-remove-confirm");
    assert!(!disabled.focusable);
    let label = element(&rt, "team-pets-remove-confirm-label");
    // #c7c3bc from dark tokens.css:259; the control itself has no paint.
    let dim = rune::color::hex("#c7c3bc").unwrap().alpha(0.6);
    assert_eq!(label.text_color, Some(dim), "{label:?}");
    press(&mut rt, "team-pet-reaper");
    rt.settle_all();
    rt.frame(0.0);
    let tile = element(&rt, "team-pet-reaper");
    let pic = element(&rt, "team-pet-picture-reaper");
    let placeholder = element(&rt, "team-pet-placeholder-reaper");
    let cross = element(&rt, "team-pet-tick-reaper");
    assert_eq!(&tile.rect[2..], &[44.0, 44.0]);
    assert_eq!(&pic.rect[2..], &[32.0, 34.0]);
    assert_eq!(&placeholder.rect[2..], &[22.0, 22.0]);
    assert_eq!(placeholder.radius, 11.0);
    let red = rune::color::hex("#ee9188").unwrap(); // dark tokens.css:310
    assert_eq!(tile.border, red);
    assert_eq!(cross.fill, red);
    assert_eq!(&cross.rect[2..], &[16.0, 16.0]);
    assert_eq!(cross.rect[1], tile.rect[1] - 4.0);
    assert_eq!(cross.rect[0] + cross.rect[2], tile.rect[0] + tile.rect[2] + 4.0);
}

fn removal_fixture() -> (State, std::path::PathBuf) {
    let mut s = form(None);
    s.pet_picks.ticked = Some(vec!["reaper".into()]);
    let root = std::env::temp_dir().join(format!("locust-pet-picks-{}", locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("native/pets/reaper")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    s.pet_picks.gallery = Some(Arc::new(gallery_for(&store)));
    (s, root)
}

// PetPicks.tsx:129–154 / :175–182. No account or network: only an isolated fake pet folder.
#[test]
fn pressing_remove_deletes_only_the_reviewed_unworn_pet_directory() {
    let (s, root) = removal_fixture();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    s.pet_picks.remove_job.set_waker(Arc::new(move || { let _ = tx.send(()); }));
    let mut rt = render(s);
    press(&mut rt, "team-pets-remove-confirm");
    assert!(rt.state.pet_picks.removing, "the real press scheduled removal");
    rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the removal worker reported back");
    let done = rt.state.pet_picks.remove_job.take().expect("one removal result");
    assert_eq!(done.removed, ["reaper"]);
    assert!(!root.join("native/pets/reaper").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_late_remove_press_does_not_remove_a_different_ticked_set() {
    let (s, root) = removal_fixture();
    let mut rt = render(s);
    rt.update(|s, _| s.pet_picks.ticked = Some(vec!["pixel-terminal".into()]));
    press(&mut rt, "team-pets-remove-confirm");
    assert!(!rt.state.pet_picks.removing, "a different set was not reviewed");
    assert!(root.join("native/pets/reaper").is_dir());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_late_cancel_or_tile_press_does_not_change_a_removal_under_way() {
    for key in ["team-pets-remove-cancel", "team-pet-reaper"] {
        let mut s = form(None);
        s.pet_picks.ticked = Some(vec!["reaper".into()]);
        let mut rt = render(s);
        rt.update(|s, _| s.pet_picks.removing = true);
        press(&mut rt, key);
        assert_eq!(rt.state.pet_picks.ticked, Some(vec!["reaper".into()]));
        assert!(!element(&rt, "team-pets-remove-cancel").focusable);
        assert!(!element(&rt, "team-pet-reaper").focusable);
    }
}

// PetPicks.tsx:299–317: one paragraph, two button ranges. A local opener records the exact destination.
#[test]
fn the_credit_opens_the_gallery_and_report_without_clicking_the_caption() {
    fn draw(_: &State, _: &mut rune::Cx<State>) -> El {
        let l = crate::look::controls::Look::new(true);
        col().w_full().child(credit(&l, |s, url| s.pet_picks.notice = Some(url.to_owned())))
    }
    let mut rt = rune::Runtime::new(State::default(), draw, (380.0, 120.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let credit = element(&rt, "team-pets-credit");
    assert!(credit.text.as_ref().unwrap().contains("Pets from openpets.dev, made by its community;"));
    assert!(credit.rect[3] < 61.0, "the narrow paragraph wraps in text-height lines");
    rt.pointer_down(2.0, 5.0);
    rt.pointer_up(2.0, 5.0);
    assert!(rt.state.pet_picks.notice.is_none());
    rt.set_tab_visits_controls(true);
    for url in ["https://openpets.dev", "mailto:admin@openpets.dev?subject=A%20pet%20on%20openpets.dev"] {
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: Default::default() });
        rt.frame(0.016);
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: Default::default() });
        rt.frame(0.016);
        assert_eq!(rt.state.pet_picks.notice.as_deref(), Some(url));
    }
}


// CSS:11060–11067. A shown removed tile becomes brighter under the pointer.
#[test]
fn a_shown_removed_pet_is_dim_until_the_pointer_reaches_it() {
    let mut s = form(None);
    s.pet_picks.removed = vec!["reaper".into()];
    s.pet_picks.show_removed = true;
    let mut rt = render(s);
    let before = element(&rt, "team-pet-reaper");
    assert!((before.opacity - 0.45).abs() < 0.001, "{before:?}");
    let (x, y) = rt.find("team-pet-reaper").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.2);
    let hover = element(&rt, "team-pet-reaper");
    assert!((hover.opacity - 0.85).abs() < 0.001, "{hover:?}");
}

#[test]
fn a_late_tile_press_does_not_tick_a_pick_that_was_removed_since() {
    // usePetRemoval's `toggle` skips a removed pick: a tile drawn before the pick left the picker cannot tick it.
    let mut s = form(None);
    s.pet_picks.ticked = Some(Vec::new());
    let mut rt = render(s);
    rt.update(|s, _| s.pet_picks.removed = vec!["reaper".into()]);
    press(&mut rt, "team-pet-reaper");
    assert_eq!(rt.state.pet_picks.ticked, Some(Vec::new()), "a removed pick was ticked for removal again");
}

#[test]
fn a_removal_pick_announces_a_toggled_button() {
    // case: PetPicks.tsx:251–268 — removal is a pressed button, not a checkbox.
    let mut s = form(None);
    s.pet_picks.ticked = Some(vec![]);
    let mut rt = render(s);
    let tile = element(&rt, "team-pet-reaper");
    assert_eq!(tile.label.as_deref(), Some("Remove Reaper"));
    assert_eq!(tile.role, "button");
    press(&mut rt, "team-pet-reaper");
    rt.frame(0.016);
    assert_eq!(rt.state.pet_picks.ticked.as_ref().unwrap(), &["reaper"]);
    assert_eq!(element(&rt, "team-pet-reaper").help.as_deref(), Some("Reaper will be removed"));
    assert!(rt.find("team-pet-tick-reaper").is_some());
}

#[test]
fn a_refused_pet_credit_link_says_so_beside_the_credit() {
    // case: PetPicks.tsx:297–318 — a refused link says so; the next link clears the prior receipt.
    fn refused(url: &str) -> Result<(), String> {
        if url == OPENPETS_LINK { Err("Your browser could not be opened.".into()) } else { Ok(()) }
    }
    fn draw(s: &State, _: &mut rune::Cx<State>) -> El {
        let l = crate::look::controls::Look::new(true);
        credit_and_receipt(col().w_full(), s, &l, |s, url| {
            s.pet_picks.notice = Some(url.to_owned());
            open_link_with(s, url, refused);
        })
    }
    let s = State::default();
    let (landed, answer) = std::sync::mpsc::channel();
    s.pet_picks.list_job.set_waker(Arc::new(move || { let _ = landed.send(()); }));
    let mut rt = rune::Runtime::new(s, draw, (380.0, 160.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    // Reset text focus to the beginning of the actual paragraph, as in the two-link keyboard test.
    rt.pointer_down(2.0, 5.0);
    rt.pointer_up(2.0, 5.0);
    rt.set_tab_visits_controls(true);
    for key in [rune::Key::Tab, rune::Key::Enter] {
        rt.key(rune::KeyEvent { key, mods: Default::default() });
        rt.frame(0.016);
    }
    assert_eq!(rt.state.pet_picks.notice.as_deref(), Some(OPENPETS_LINK), "the gallery link was pressed");
    answer.recv_timeout(std::time::Duration::from_secs(5)).expect("the fake gallery opener answers");
    assert!(rt.update_if(|s, _| poll(s)), "the receipt job redraws the pet section");
    rt.frame(0.016);
    let note = element(&rt, "team-pets-credit-refusal");
    assert_eq!(note.text.as_deref(), Some("Your browser could not be opened."));
    assert!(note.rect[1] >= element(&rt, "team-pets-credit").rect[1]);
    for key in [rune::Key::Tab, rune::Key::Enter] {
        rt.key(rune::KeyEvent { key, mods: Default::default() });
        rt.frame(0.016);
    }
    assert_eq!(rt.state.pet_picks.notice.as_deref(), Some(OPENPETS_REPORT_LINK), "the report link was pressed");
    assert!(rt.state.pet_picks.link_notice.is_none());
}

#[test]
fn the_live_pet_row_places_the_amber_receipt_after_credit() {
    // case: PetPicks.tsx:308–318 — a refusal follows both credit links and uses the amber tone.
    let mut s = form(None);
    s.pet_picks.link_notice = Some("Your browser could not be opened.".into());
    let rt = render(s);
    let note = element(&rt, "team-pets-credit-refusal");
    let credit = element(&rt, "team-pets-credit");
    assert_eq!(note.text.as_deref(), Some("Your browser could not be opened."));
    assert_eq!(note.text_color, Some(crate::look::controls::Look::new(true).c("amber-text")));
    assert!(note.rect[1] >= credit.rect[1]);
}

// The gallery's actual fetch, parse, validation, atomic save, list refresh and
// sheet decoder run. Only the HTTPS transport stands in for openpets.dev.
struct Job243PetScratch(std::path::PathBuf);
impl Drop for Job243PetScratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
struct Job243PetFetch {
    asked: Arc<std::sync::Mutex<Vec<String>>>,
    sheet: Vec<u8>,
    held: Option<Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>>,
    refuse_sheet: bool,
}
impl locust_core::pet_gallery::PetFetch for Job243PetFetch {
    fn get(&self, url: &str) -> Result<locust_core::pet_gallery::PetResponse, ()> {
        const PAGE: &str = "https://openpets.dev/pets/catalog.v3/page-000.json";
        const SEARCH: &str = "https://openpets.dev/pets/catalog.v3/search.json";
        const SEARCH_PAGE: &str = "https://openpets.dev/pets/catalog.v3/search-page-000.json";
        let sheet = |id: &str| format!("https://openpets.dev/pets/{id}-openpets/spritesheet.webp");
        let thumb = |id: &str| format!("https://openpets.dev/pets/{id}-openpets/thumb.webp");
        self.asked.lock().unwrap().push(url.to_owned());
        let bytes = if url == locust_core::pet_library::CATALOG_INDEX_URL {
            json!({"version":3,"total":2,"pageSize":100,"search":SEARCH,"pages":[PAGE]}).to_string().into_bytes()
        } else if url == SEARCH {
            json!({"version":3,"total":2,"pageSize":250,"pages":[SEARCH_PAGE]}).to_string().into_bytes()
        } else if url == SEARCH_PAGE {
            json!({"version":3,"page":0,"pets":[
                {"id":"reaper","displayName":"Reaper","searchText":"Reaper","catalogPage":0,"featured":true,"original":false},
                {"id":"robot","displayName":"Robot","searchText":"Robot","catalogPage":0,"featured":true,"original":false}
            ]}).to_string().into_bytes()
        } else if url == PAGE {
            json!({"version":3,"page":0,"pets":[
                {"id":"reaper","displayName":"Reaper","description":"Fixture","thumbnail":thumb("reaper"),"spritesheet":sheet("reaper")},
                {"id":"robot","displayName":"Robot","description":"Fixture","thumbnail":thumb("robot"),"spritesheet":sheet("robot")}
            ]}).to_string().into_bytes()
        } else if url == sheet("reaper") || url == sheet("robot") {
            if let Some(gate) = &self.held {
                let (lock, cv) = &**gate;
                let _released = cv.wait_while(lock.lock().unwrap(), |release| !*release).unwrap();
            }
            if self.refuse_sheet { return Err(()); }
            self.sheet.clone()
        } else {
            return Err(());
        };
        Ok(locust_core::pet_gallery::PetResponse {
            status: 200, url: url.to_owned(), redirected: false, content_length: Some(bytes.len() as u64),
            body: Box::new(std::io::Cursor::new(bytes)),
        })
    }
}
#[inline(never)]
fn job243_gallery_fixture(held: Option<Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>>, refuse_sheet: bool)
    -> (Job243PetScratch, locust_core::store::Store, Box<State>, Arc<std::sync::Mutex<Vec<String>>>)
{
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = Job243PetScratch(std::env::var_os("LOCUST_TEST_JOB243_PET_CHILD").map(std::path::PathBuf::from).unwrap_or_else(||std::env::temp_dir().join(format!("locust-pet-flow-{}-{}",
        std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))));
    std::fs::create_dir_all(root.0.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    // Version 1 accepts half-size cells. At least one transparent pixel is
    // real, so the lossless WebP carries the alpha bit, not a fabricated header.
    let (width,height)=(768u32,936u32);
    let mut rgba = vec![0u8; (width*height*4) as usize];
    for (i,pixel) in rgba.chunks_exact_mut(4).enumerate() {
        if i%3 != 0 { pixel.copy_from_slice(&[95,180,130,255]); }
    }
    let mut bytes=Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
        .encode(&rgba,width,height,image::ExtendedColorType::Rgba8).unwrap();
    let asked=Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut s=Box::new(form(None));
    s.browser.initialized=true;
    s.image_cache=Some(Arc::new(rune::ImageCache::new(Arc::new(||{}))));
    s.settings_panel.settings.terminal_faces=false;
    s.data=Some(store.clone());
    // Open the editor after the actual test profile and visit exist, so the
    // Save press has the same checked origin as an ordinary Team form.
    crate::pages::show(&mut s,crate::pages::Page::Team);
    crate::people_panel::edit(&mut s,None);
    s.people_panel.fields[0].replace_text("Fixture Reader");
    s.pet_picks.installed=Some(Vec::new());
    let lib=PetLibrary::new(store.root().join("pets"),store.root().join("pets-bundled"),None,None);
    s.pet_picks.gallery=Some(Arc::new(PetGallery::new(lib,store.root().join("pets-cache"),
        Box::new(Job243PetFetch{asked:asked.clone(),sheet:bytes,held,refuse_sheet}),Box::new(||1000000))));
    crate::pages::show(&mut s,crate::pages::Page::Team);
    (root,store,s,asked)
}
#[inline(never)]
fn job243_pet_window(s: Box<State>) -> Box<rune::Runtime<State>> {
    let mut rt=Box::new(rune::Runtime::new(*s,crate::view,(1100.0,3000.0),rune::Env::new(true,1.0)));
    rt.frame(0.0);
    rt
}
// Move through the actual shell's modal enter/exit, rather than pressing
// while the former dialog still owns the pointer. No production timer or sleep.
fn job243_pet_press(rt:&mut rune::Runtime<State>,key:&str) {
    rt.settle_all();
    rt.frame(0.0);
    press(rt,key);
    rt.settle_all();
    rt.frame(0.0);
}
fn job243_pet_wake(s: &mut State) -> std::sync::mpsc::Receiver<()> {
    let (send,recv)=std::sync::mpsc::sync_channel(32);
    let wake: Arc<dyn Fn()+Send+Sync>=Arc::new(move||{let _=send.try_send(());});
    s.pet_picks.add_job.set_waker(wake.clone());
    s.pet_picks.list_job.set_waker(wake.clone());
    s.pet_picks.remove_job.set_waker(wake.clone());
    *s.pet_faces.waker.borrow_mut()=Some(wake);
    recv
}
fn job243_pet_until(rt:&mut rune::Runtime<State>,woke:&std::sync::mpsc::Receiver<()>,
    what:&str,done:impl Fn(&rune::Runtime<State>)->bool)
{
    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(12);
    loop {
        rt.update_if(|s,tx|{
            let changed=poll(s);
            crate::pet_faces::poll(s,tx)||changed
        });
        rt.frame(0.016);
        if done(rt) { return; }
        woke.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .unwrap_or_else(|_|panic!("timed out awaiting {what}; {:?}",rt.state.pet_picks.notice));
    }
}
// PetPicks.tsx:211–216, NewTeammateDialog.tsx:475–482,754,1104–1116.
// A missing tile really downloads, then its draft and actual saved teammate wear it.
#[test]
fn job243_gallery_download_saves_and_draws_the_actual_worn_pet_and_removes_only_unworn_files() {
    // load_looks uses the real store resolution after saving a teammate. Give
    // this test its own isolated child profile, not any other test's profile.
    const CHILD: &str = "LOCUST_TEST_JOB243_PET_CHILD";
    if std::env::var_os(CHILD).is_none() {
        static NEXT_SAVE: std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
        let root=Job243PetScratch(std::env::temp_dir().join(format!("locust-pet-save-{}-{}",std::process::id(),NEXT_SAVE.fetch_add(1,std::sync::atomic::Ordering::Relaxed))));
        std::fs::create_dir_all(root.0.join("electron")).unwrap();
        let name="pet_picks::tests::job243_gallery_download_saves_and_draws_the_actual_worn_pet_and_removes_only_unworn_files";
        let out=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",name,"--nocapture"]).env(CHILD,&root.0)
            .env("LOCUST_NATIVE_DATA",root.0.join("native")).env("LOCUST_ELECTRON_DATA",root.0.join("electron"))
            .output().unwrap();
        let stdout=String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success()&&stdout.contains("1 passed; 0 failed"),"{stdout}{}",String::from_utf8_lossy(&out.stderr));
        return;
    }
    let (_root,store,mut s,asked)=job243_gallery_fixture(None,false);
    let _hook=locust_core::native::hooks::install(store.clone(),None);
    let woke=job243_pet_wake(&mut s);
    let mut rt=job243_pet_window(s);
    assert!(asked.lock().unwrap().is_empty(),"drawing never downloads a whole sheet");
    job243_pet_press(&mut rt,"team-pet-reaper");
    job243_pet_until(&mut rt,&woke,"picked Reaper",|rt|{
        rt.state.pet_picks.adding.is_none() && rt.state.pet_picks.installed.as_ref().is_some_and(|p|p.iter().any(|p|p.id=="reaper"))
    });
    assert_eq!(checked_in(&rt,"team-pets"),vec!["Reaper".to_owned()]);
    assert_eq!(element(&rt,"team-pets-caption").text.as_deref(),Some("Reaper, from openpets.dev"));
    assert!(locust_core::people::team(&store).unwrap()["teammates"].as_array().unwrap().is_empty(),"draft not saved by picking");
    job243_pet_press(&mut rt,"team-save");
    crate::people_panel::wait_form_write_test(&mut rt);
    assert!(!rt.state.people_panel.form_open,"save: {}",rt.state.people_panel.error);
    let team=locust_core::people::team(&store).unwrap();
    let entry=&team["teammates"][0];
    let id=entry["teammateId"].as_str().unwrap().to_owned();
    assert_eq!(entry["avatar"]["pet"],json!({"source":"gallery","id":"reaper"}));
    let slot=format!("team-face-{id}");
    // Team reload is owned by its ordinary worker; let that answer land before
    // expecting the mounted roster face to use the persisted look.
    rt.update(|s,_|crate::people_panel::wait_for_profile_test(s));
    rt.frame(0.016);
    job243_pet_until(&mut rt,&woke,"saved face",|_|crate::look::faces::drawn_pet(&slot).as_deref()==Some("reaper"));
    assert!(rt.find(&format!("team-card-{id}")).is_some());
    job243_pet_press(&mut rt,&format!("team-edit-{id}"));
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    rt.frame(0.016);
    assert!(rt.state.people_panel.form_open,"the saved teammate edit reopened");
    job243_pet_press(&mut rt,"team-pet-robot");
    job243_pet_until(&mut rt,&woke,"picked Robot",|rt|{
        rt.state.pet_picks.adding.is_none() && rt.state.pet_picks.installed.as_ref().is_some_and(|p|p.iter().any(|p|p.id=="robot"))
    });
    assert!(store.root().join("pets/robot/spritesheet.webp").is_file());
    // Draft Robot is not yet saved. The saved Reaper remains worn.
    job243_pet_press(&mut rt,"team-pets-remove-some");
    job243_pet_press(&mut rt,"team-pet-reaper");
    job243_pet_press(&mut rt,"team-pet-robot");
    job243_pet_press(&mut rt,"team-pets-remove-confirm");
    job243_pet_until(&mut rt,&woke,"removed both",|rt|{
        rt.state.pet_picks.removed.iter().any(|p|p=="reaper")&&rt.state.pet_picks.removed.iter().any(|p|p=="robot")
    });
    let said=element(&rt,"team-pets-report-line").text.unwrap();
    assert!(said.contains("Removed 2 pets from the picker") && said.contains("Reaper stays on Fixture Reader"),"{said}");
    assert!(store.root().join("pets/reaper/spritesheet.webp").is_file());
    assert!(!store.root().join("pets/robot").exists());
    assert_eq!(asked.lock().unwrap().iter().filter(|u|u.ends_with("spritesheet.webp")).count(),2,"two deliberate picks, no further downloads");
}

// NewTeammateDialog owns its request while mounted. PetPicks.tsx:211–216
// calls the onWear of that dialog, never a newly opened dialog's callback.
#[test]
fn job243_a_download_from_a_cancelled_editor_cannot_wear_the_next_draft() {
    struct Release(Arc<(std::sync::Mutex<bool>,std::sync::Condvar)>);
    impl Drop for Release {
        fn drop(&mut self) { *self.0.0.lock().unwrap()=true; self.0.1.notify_all(); }
    }
    let hold=Arc::new((std::sync::Mutex::new(false),std::sync::Condvar::new()));
    let (_root,store,mut s,_asked)=job243_gallery_fixture(Some(hold.clone()),false);
    let release=Release(hold);
    let woke=job243_pet_wake(&mut s);
    let mut rt=job243_pet_window(s);
    job243_pet_press(&mut rt,"team-pet-reaper");
    assert_eq!(rt.state.pet_picks.adding.as_deref(),Some("reaper"));
    job243_pet_press(&mut rt,"team-cancel");
    assert!(!rt.state.people_panel.form_open);
    // Team's actual New control reopens a fresh dialog. Use the form's own
    // open callback rather than resetting any PetPicks state in the fixture.
    job243_pet_press(&mut rt,"team-new");
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    rt.frame(0.016);
    assert!(rt.state.people_panel.form_open);
    let next=rt.state.people_panel.entry["avatar"].clone();
    drop(release);
    job243_pet_until(&mut rt,&woke,"the old download",|rt|{
        rt.state.pet_picks.adding.is_none()&&rt.state.pet_picks.installed.as_ref().is_some_and(|p|p.iter().any(|p|p.id=="reaper"))
    });
    assert!(store.root().join("pets/reaper/spritesheet.webp").is_file(),"the downloaded library pet is still available");
    assert_eq!(rt.state.people_panel.entry["avatar"],next,"a former editor cannot wear its new pet on another draft");
}


// A failed download belongs to the old dialog too: the next draft does not
// receive a failure notice for a pet it never asked for.
#[test]
fn job243_a_refusal_from_a_cancelled_pet_editor_does_not_appear_on_the_next() {
    struct Release(Arc<(std::sync::Mutex<bool>,std::sync::Condvar)>);
    impl Drop for Release {
        fn drop(&mut self) { *self.0.0.lock().unwrap()=true; self.0.1.notify_all(); }
    }
    let hold=Arc::new((std::sync::Mutex::new(false),std::sync::Condvar::new()));
    let (_root,store,mut s,_asked)=job243_gallery_fixture(Some(hold.clone()),true);
    let release=Release(hold);
    let woke=job243_pet_wake(&mut s);
    let mut rt=job243_pet_window(s);
    job243_pet_press(&mut rt,"team-pet-reaper");
    assert_eq!(rt.state.pet_picks.adding.as_deref(),Some("reaper"));
    job243_pet_press(&mut rt,"team-cancel");
    assert!(!rt.state.people_panel.form_open);
    job243_pet_press(&mut rt,"team-new");
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    rt.frame(0.016);
    assert!(rt.state.people_panel.form_open);
    let next=rt.state.people_panel.entry["avatar"].clone();
    drop(release);
    job243_pet_until(&mut rt,&woke,"the old refusal",|rt|rt.state.pet_picks.adding.is_none());
    assert!(!store.root().join("pets/reaper").exists());
    assert_eq!(rt.state.people_panel.entry["avatar"],next);
    assert!(rt.find("team-pets-notice").is_none(),"a refusal from the previous dialog is not this draft's notice");
}
