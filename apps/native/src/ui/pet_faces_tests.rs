//! Electron's `a-teammate-can-be-a-pet.test.tsx`, "a teammate wearing a pet": the four cases, drawn through the live face.

use super::*;
use crate::look::bot_stage::PresenceDot;
use crate::look::faces::{self, BotFaceOpts};
use locust_core::native::FaceLook;
use std::sync::Arc;

const SLOT: &str = "pet-test";

fn cat() -> PetRef {
    PetRef { source: PetSource::Bundled, id: "hoodie-cat".into(), screen: None }
}

fn look(screen: Option<bool>) -> FaceLook {
    FaceLook { hue: "lime".into(), parts: Some([1, 2, 3]), bot: Some(("droid".into(), "eyes".into())), bot_screen: screen, pet: Some(cat()) }
}

/// A state whose cat's sheet is cut and ready: a 16x22 sheet, eleven rows of 2x2 cells.
fn with_sheet(sheet: Option<()>) -> State {
    let mut s = State::default();
    s.settings_panel.settings.terminal_faces = true;
    let entry = match sheet {
        Some(()) => {
            let cache = rune::ImageCache::new(Arc::new(|| {}));
            let rgba = vec![200u8; 16 * 22 * 4];
            let cells = cut_sheet(16, 22, &rgba, 11).into_iter().map(|(at, w, h, px)| (at, cache.rgba(w, h, px))).collect();
            Sheet::Ready { cells, rows: 11, tweens: 1, puppet: None }
        }
        None => Sheet::Missing,
    };
    s.pet_faces.sheets.borrow_mut().insert("bundled/hoodie-cat".into(), entry);
    s
}

thread_local! {
    static DRAWING: std::cell::RefCell<Option<(FaceLook, FaceActivity, Option<PresenceDot>)>> = const { std::cell::RefCell::new(None) };
}

fn draw(s: State, look: FaceLook, activity: FaceActivity, presence: Option<PresenceDot>) -> rune::Runtime<State> {
    DRAWING.with(|d| *d.borrow_mut() = Some((look, activity, presence)));
    let mut rt = rune::Runtime::new(
        s,
        |s, _| {
            let (look, activity, presence) = DRAWING.with(|d| d.borrow().clone()).unwrap();
            faces::bot_face_with_look(
                s,
                SLOT,
                "tm_pet",
                Some(&look),
                34.0,
                BotFaceOpts { activity, presence, ..Default::default() },
                &crate::look::controls::Look::new(true),
            )
        },
        (100.0, 100.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

/// Puts the cat on `id`, its sheet read (or gone), for a window test elsewhere.
pub(crate) fn wear_the_cat(s: &mut State, id: &str, ready: bool) {
    let from = with_sheet(ready.then_some(()));
    let sheets = std::mem::take(&mut *from.pet_faces.sheets.borrow_mut());
    s.pet_faces.sheets.borrow_mut().extend(sheets);
    s.looks.insert(id.to_owned(), look(None));
}

// Every place Electron stands a teammate it uses the one pet-aware `TeammateBot`. The still bot (`faces::face`) knows no
// pets, so only these may call it: `worn_face` itself, Board cards with no pet, the look picker's bots, the plain
// chat's face, and the two drawn from a record with no window behind them (the team picture and the quick window).
#[test]
fn only_faces_with_no_pet_to_wear_are_drawn_as_the_still_bot() {
    fn walk(at: &std::path::Path, seen: &mut Vec<String>) {
        for entry in std::fs::read_dir(at).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() { walk(&path, seen); continue; }
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") { continue; }
            let code = std::fs::read_to_string(&path).unwrap();
            let calls = code.lines().filter(|line| !line.trim_start().starts_with("//"))
                .filter(|line| line.contains("faces::face(") || line.contains("use crate::look::faces::face;")).count();
            if calls > 0 { seen.push(name); }
        }
    }
    let mut seen = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut seen);
    seen.sort();
    assert_eq!(seen, ["home_panel.rs", "look_picker.rs", "quick.rs", "thread_view.rs"]);
}

#[test]
fn draws_the_pet_where_the_bot_was_saying_what_it_is_doing() {
    let rt = draw(with_sheet(Some(())), look(None), FaceActivity::Working, None);
    assert_eq!(faces::drawn_pet(SLOT).as_deref(), Some("hoodie-cat"));
    // Working plays the running row (data-pet-state="running").
    assert_eq!(pet_state_for(FaceActivity::Working), PetState::Running);
    assert!(rt.state.pet_faces.clocks.borrow().get(SLOT).is_some_and(|(state, _)| *state == PetState::Running));
}

#[test]
fn keeps_a_bots_marks_the_waiting_ring_and_the_presence_dot() {
    let _rt = draw(with_sheet(Some(())), look(None), FaceActivity::Waiting, Some(PresenceDot::Working));
    assert_eq!(faces::drawn_pet(SLOT).as_deref(), Some("hoodie-cat"));
    let bare = crate::look::bots::pet_marks_shape(34.0, false, None, false);
    let ring = crate::look::bots::pet_marks_shape(34.0, true, None, false);
    let dot = crate::look::bots::pet_marks_shape(34.0, false, Some(PresenceDot::Working), false);
    assert!(bare.is_empty() && !ring.is_empty() && !dot.is_empty() && ring != dot);
    assert_eq!(pet_state_for(FaceActivity::Waiting), PetState::Waiting);
}

#[test]
fn never_wears_a_screen_or_code_eyes_even_on_a_shape_that_suits_one_with_terminal_faces_on() {
    let _rt = draw(with_sheet(Some(())), look(Some(true)), FaceActivity::Thinking, None);
    assert_eq!(faces::drawn_pet(SLOT).as_deref(), Some("hoodie-cat"), "the pet, never the droid's screen");
}

#[test]
fn shows_its_bot_when_the_pet_cannot_be_drawn_never_an_empty_box() {
    let _rt = draw(with_sheet(None), look(None), FaceActivity::Idle, None);
    assert_eq!(faces::drawn_pet(SLOT), None);
    assert!(faces::drawn_shape(SLOT).is_some_and(|shape| !shape.is_empty()), "the bot is drawn");
}

#[test]
fn a_pet_with_no_sheet_yet_is_asked_for_and_its_bot_stands_in_meanwhile() {
    let s = State::default();
    let rt = draw(s, look(None), FaceActivity::Idle, None);
    assert_eq!(faces::drawn_pet(SLOT), None);
    assert_eq!(rt.state.pet_faces.wanted.borrow().iter().map(|p| p.id.clone()).collect::<Vec<_>>(), vec!["hoodie-cat".to_owned()]);
}

#[test]
fn a_sheet_is_cut_eight_across_and_its_rows_down() {
    // A 16x6 sheet of three rows: each cell 2x2, its pixels the ones in its square.
    let mut rgba = Vec::new();
    for y in 0..6u8 {
        for x in 0..16u8 {
            rgba.extend_from_slice(&[x, y, 0, 255]);
        }
    }
    let cells = cut_sheet(16, 6, &rgba, 3);
    assert_eq!(cells.len(), 24);
    let (at, w, h, px) = &cells[8 + 3];
    assert_eq!((*at, *w, *h), ((1, 3), 2, 2));
    assert_eq!(px, &vec![6, 2, 0, 255, 7, 2, 0, 255, 6, 3, 0, 255, 7, 3, 0, 255]);
}

// A version 2 sheet three times as wide is cut 24 across where something plays, and only the format's 8 drawings on the
// rows nothing plays through (its walks and head turns), so the fuller sheet costs no more than it is used for.
#[test]
fn a_sheet_with_in_betweens_is_cut_24_across_where_it_plays() {
    let (width, height) = (4608u32, 2288u32);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    // Mark each cell's top-left pixel with its column.
    for row in 0..11u32 {
        for col in 0..24u32 {
            let at = (((row * 208) * width + col * 192) * 4) as usize;
            rgba[at] = col as u8;
            rgba[at + 1] = row as u8;
        }
    }
    assert_eq!(sheet_tweens(width, height, 11), 3);
    let cells = cut_sheet(width, height, &rgba, 11);
    assert_eq!(cells.len(), 7 * 24 + 4 * 8);
    let find = |row: u32, col: u32| cells.iter().find(|(at, ..)| *at == (row, col));
    let (_, w, h, px) = find(7, 17).expect("running's 18th drawing");
    assert_eq!((*w, *h, px[0], px[1]), (192, 208, 17, 7));
    assert!(find(9, 4).is_none() && find(9, 6).is_some(), "a head turn keeps only the format's own drawings");
    // Today's sheet is cut as it always was.
    assert_eq!(sheet_tweens(1536, 2288, 11), 1);
    assert_eq!(cut_sheet(16, 22, &vec![0u8; 16 * 22 * 4], 11).len(), 88);
}

// case: is drawn as he is when his sheet is not the one measured
// Electron: apps/desktop/src/renderer/src/codex-buddy-wears-a-screen.test.tsx:241–246.
#[test]
fn buddy_with_another_ready_sheet_draws_its_cell_and_no_screen() {
    use locust_core::buddy_moves::{CODEX_BUDDY, screen_fits};
    let mut s = State::default();
    s.browser.initialized = true; // The browser is unrelated; don't install its process-wide engine hooks.
    s.settings_panel.settings.terminal_faces = true;
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let mut l = look(None);
    let pet = l.pet.as_mut().unwrap();
    pet.id = CODEX_BUDDY.id.into();
    let key = key_of(pet);
    let (width, height) = (CODEX_BUDDY.frame_width * 8, CODEX_BUDDY.frame_height * 9);
    let mut rgba = vec![0; (width * height * 4) as usize];
    for (row, &count) in CODEX_BUDDY.counts.iter().enumerate() {
        for (col, &[left, right]) in CODEX_BUDDY.edges[row].iter().take(count).enumerate() {
            let x = col * CODEX_BUDDY.frame_width as usize;
            let y = row * CODEX_BUDDY.frame_height as usize;
            for pixel in x + left as usize..x + right as usize {
                rgba[(y * width as usize + pixel) * 4 + 3] = 255;
            }
        }
    }
    assert!(screen_fits(&CODEX_BUDDY, &rgba, width as usize, height as usize));

    let mut rt = draw(s, l, FaceActivity::Working, None);
    assert_eq!(rt.state.pet_faces.wanted.borrow().iter().map(key_of).collect::<Vec<_>>(), [key.clone()],
        "the rendered Buddy asks for the sheet it actually wears");

    let receive = |rt: &mut rune::Runtime<State>, rgba: &[u8], at| {
        let receipt = atlas_cells(CODEX_BUDDY.id, width, height, rgba, 9);
        rt.state.pet_faces.tx.send((rt.state.pet_faces.generation.get(), key.clone(), Some(receipt))).unwrap();
        rt.update(|s, tx| { crate::poll(s, at, tx); });
        rt.frame(at);
    };
    // Positive control: with the measured sheet, the real live face wears a CRT.
    receive(&mut rt, &rgba, 0.1);
    let dark_glass = format!("{:?}", crate::look::bots::color_from_rgb_f64([12.0, 16.0, 22.0], 1.0));
    let rig = faces::drawn_shape(SLOT).expect("the measured atlas wears the CRT glass");
    assert!(format!("{rig:?}").contains(&dark_glass), "the measured atlas wears the CRT glass");
    assert!(rt.presented("pet-pet-test").is_none(), "measured Buddy does not use a sprite cell");

    // Same id, dimensions, and format, but a visible mark in a cell the measured sheet leaves empty.
    rgba[(7 * CODEX_BUDDY.frame_width as usize + 90) * 4 + 3] = 255;
    assert!(!screen_fits(&CODEX_BUDDY, &rgba, width as usize, height as usize));
    receive(&mut rt, &rgba, 0.2);
    assert_eq!(faces::drawn_pet(SLOT).as_deref(), Some(CODEX_BUDDY.id),
        "the unmeasured atlas draws Buddy's own sprite");
    assert_eq!(faces::drawn_puppet(SLOT), None);
    assert!(rt.presented("pet-pet-test").is_some(), "the unmeasured atlas draws its own cell");
    assert!(rt.find("bot-pet-test").is_none(), "the unmeasured atlas doesn't mount a live rig or screen");
    // The previous shape is retained by Rune's normal exit transition, not the new atlas renderer.
    rt.frame(1.0);
    assert!(rt.presented("bot-pet-test").is_none(), "the unmeasured atlas doesn't draw the rig or screen");
}

// apps/desktop/src/renderer/src/a-pet-plays-what-its-teammate-is-doing.test.ts:92.
// case: melts each drawing into the next over about half a frame, never longer than PET_FADE_MAX_MS
#[test]
fn each_pet_cell_keeps_the_old_drawing_only_until_its_fade_ends() {
    struct ResetClock;
    impl Drop for ResetClock {
        fn drop(&mut self) { TEST_NOW.set(None); }
    }
    let _clock = ResetClock;
    TEST_NOW.set(Some(0.0));
    let mut rt = draw(with_sheet(Some(())), look(None), FaceActivity::Working, None);
    let opacity = |rt: &rune::Runtime<State>| rt.elements().iter()
        .find(|el| el.key.as_deref() == Some("pet-fading-cell")).map(|el| el.opacity);
    assert_eq!(opacity(&rt), None, "the first frame has no previous drawing");
    let running = locust_core::pets::pet_row(PetState::Running);
    let boundary = running.ms / f64::from(running.frames) / 1000.0 + 0.001;
    let elapsed = 0.034;
    TEST_NOW.set(Some(boundary));
    assert!(poll(&mut rt.state, &mut Tx::default()), "the next cell deadline invalidates the real view");
    rt.invalidate();
    rt.frame(boundary);
    assert_eq!(opacity(&rt), Some(1.0), "the previous cell starts fully painted");
    assert_eq!(rt.state.pet_faces.next_change.get(), Some(boundary + crate::look::motion::PET_FACE_MIN_FRAME_SPACING_SECONDS));

    TEST_NOW.set(Some(boundary + elapsed));
    assert!(poll(&mut rt.state, &mut Tx::default()), "the fade deadline invalidates the real view");
    rt.invalidate();
    rt.frame(elapsed);
    let half = opacity(&rt).expect("a halfway frame must still paint the previous drawing");
    assert!((half - 0.5).abs() < 0.001, "half of the 68 ms fade");

    TEST_NOW.set(Some(boundary + elapsed + 0.04));
    assert!(poll(&mut rt.state, &mut Tx::default()), "the last fade frame invalidates the real view");
    rt.invalidate();
    rt.frame(0.04);
    assert_eq!(opacity(&rt), None, "no stale cell past the fade");
    assert!(rt.state.pet_faces.next_change.get().unwrap() - (boundary + elapsed + 0.04)
        > crate::look::motion::PET_FACE_MIN_FRAME_SPACING_SECONDS,
        "after the fade, wake for the next cell, not another fade frame");

    DRAWING.with(|d| d.borrow_mut().as_mut().unwrap().1 = FaceActivity::Idle);
    rt.state.pet_faces.next_change.take();
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(opacity(&rt), None, "rest changes without a fade");
    assert!(rt.state.pet_faces.next_change.get().is_none(), "rest asks for no frame");
}

#[test]
fn a_mounted_pet_reuses_both_slot_map_keys_on_redraw() {
    let mut rt = draw(with_sheet(Some(())), look(None), FaceActivity::Idle, None);
    assert!(rt.presented("pet-pet-test").is_some());
    OWNED_SLOT_KEYS.set(0);
    for i in 1..=16 {
        rt.invalidate();
        rt.frame(i as f64 / 60.0);
        assert!(rt.presented("pet-pet-test").is_some());
    }
    assert_eq!(OWNED_SLOT_KEYS.get(), 0, "already mounted pet slot map keys must be borrowed");
}

// Job 226: the root view's actual Home cards exercise ownership under pressure while
// the atlas worker's answer is a small known RGBA sheet. No gallery or network.
struct FixtureClock;
impl FixtureClock {
    fn at(at: f64) -> Self { TEST_NOW.set(Some(at)); Self }
}
impl Drop for FixtureClock { fn drop(&mut self) { TEST_NOW.set(None); } }

fn fixture_pet(id: &str) -> PetRef {
    PetRef { id: id.into(), source: PetSource::Bundled, screen: None }
}

fn set_worn(s: &mut State, mate: &str, pet: Option<PetRef>) {
    s.looks.entry(mate.into()).or_insert_with(|| FaceLook {
        hue: "lime".into(), parts: Some([1, 2, 3]), bot: Some(("droid".into(), "eyes".into())), bot_screen: None, pet: None,
    }).pet = pet;
}

fn fixture_cut(tag: u8) -> Cells {
    // Every drawing has different pixels, including the next running cell.
    let cells = (0..11u32).flat_map(|row| (0..8u32).map(move |col| {
        ((row, col), 2, 2, [tag, row as u8, col as u8, 255].repeat(4))
    })).collect();
    (cells, 11, 1, None, false)
}

#[inline(never)]
fn owned_home(pets: &[(&str, PetRef)], limits: Limits, store: Option<locust_core::store::Store>) -> Box<rune::Runtime<State>> {
    let mut s = State::default();
    crate::home_panel::home_reference_scene(&mut s);
    s.data = store;
    s.browser.initialized = true;
    s.pet_faces.limits = limits;
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    for (mate, pet) in pets { set_worn(&mut s, mate, Some(pet.clone())); }
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1240.0, 860.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

fn see_answer(rt: &mut rune::Runtime<State>, pet: &PetRef, cut: Cells) {
    // The stand-in worker has taken its request. The root rebuild may ask again for
    // any other face; this poll tests only the receipt, not the real disk loader.
    rt.state.pet_faces.wanted.borrow_mut().clear();
    rt.state.pet_faces.tx.send((rt.state.pet_faces.generation.get(), key_of(pet), Some(cut))).unwrap();
    rt.update(|s, tx| { poll(s, tx); });
    rt.frame(0.0);
}

fn home_wears(rt: &rune::Runtime<State>, mate: &str, pet: &PetRef) {
    let slot = format!("home-card-face-{mate}");
    assert_eq!(faces::drawn_pet(&slot).as_deref(), Some(pet.id.as_str()), "the card actually drew its own pet");
    assert!(rt.presented(&format!("pet-{slot}")).is_some(), "the pet stayed mounted");
}

#[test]
fn job226_worn_sheets_keep_their_cells_and_running_clock_under_other_face_pressure() {
    let _clock = FixtureClock::at(0.0);
    let first = fixture_pet("home-first");
    let second = fixture_pet("home-second");
    let mut rt = owned_home(&[("argon", first.clone())], Limits { sheets: 0, bytes: 0, slots: 0 }, None);
    see_answer(&mut rt, &first, fixture_cut(10));
    home_wears(&rt, "argon", &first);
    let slot = "home-card-face-argon";
    let started = rt.state.pet_faces.clocks.borrow()[slot];
    assert_eq!(started, (PetState::Running, 0.0));
    let (old_cell, old_image) = {
        let cell = rt.state.pet_faces.paint.borrow()[slot].cell.unwrap();
        let sheets = rt.state.pet_faces.sheets.borrow();
        let Sheet::Ready { cells, .. } = &sheets[&key_of(&first)] else { panic!("worn sheet missing") };
        cells[&cell].wait().expect("the drawn cell has its pixels");
        (cell, cells[&cell].id())
    };
    let running = locust_core::pets::pet_row(PetState::Running);
    let at = running.ms / f64::from(running.frames) / 1000.0 + 0.001;
    TEST_NOW.set(Some(at));
    rt.update(|s, _| set_worn(s, "codec", Some(second.clone())));
    rt.frame(0.0); // first pet advances while second asks for its atlas
    see_answer(&mut rt, &second, fixture_cut(20));
    home_wears(&rt, "argon", &first);
    home_wears(&rt, "codec", &second);
    assert_eq!(rt.state.pet_faces.clocks.borrow()[slot], started, "another sheet cannot re-start this face");
    let paint = rt.state.pet_faces.paint.borrow();
    assert_ne!(paint[slot].cell, Some(old_cell), "this face advanced while the other mounted");
    assert_eq!(paint[slot].fading.map(|(cell, _)| cell), Some(old_cell), "the face still has its cross-fade");
    let sheets = rt.state.pet_faces.sheets.borrow();
    let Sheet::Ready { cells, .. } = &sheets[&key_of(&first)] else { panic!("worn sheet was evicted") };
    assert_eq!(cells[&old_cell].id(), old_image, "the prior drawing still belongs to the face");
}

#[test]
fn job226_idle_sheets_drop_on_root_view_and_the_recent_small_sheet_is_reused() {
    let _clock = FixtureClock::at(1.0);
    let a = fixture_pet("idle-a");
    let b = fixture_pet("idle-b");
    let c = fixture_pet("idle-c");
    let mut rt = owned_home(&[("argon", a.clone())], Limits { sheets: 1, bytes: 8192, slots: 128 }, None);
    see_answer(&mut rt, &a, fixture_cut(10));
    for (tag, pet) in [(20, &b), (30, &c)] {
        rt.update(|s, _| set_worn(s, "argon", Some(pet.clone())));
        rt.frame(0.0);
        see_answer(&mut rt, pet, fixture_cut(tag));
        home_wears(&rt, "argon", pet);
    }
    assert!(!rt.state.pet_faces.sheets.borrow().contains_key(&key_of(&a)), "the older unowned sheet retired");
    assert!(rt.state.pet_faces.sheets.borrow().contains_key(&key_of(&b)), "the most recent small idle sheet is retained");
    rt.update(|s, _| set_worn(s, "argon", Some(b.clone())));
    rt.frame(0.0);
    home_wears(&rt, "argon", &b);
    assert!(!rt.state.pet_faces.wanted.borrow().iter().any(|p| p == &b), "returning to that recent pet does not need another read");
}

#[test]
fn job226_idle_byte_allowance_counts_the_pixels_and_puppets_not_only_the_number_of_sheets() {
    let a = fixture_pet("byte-a");
    let b = fixture_pet("byte-b");
    let cut_a = fixture_cut(10);
    let raw = cut_a.0.iter().map(|(_, _, _, bytes)| bytes.len()).sum::<usize>();
    // The kept pet's resting drawing also occupies a decoded image. Choose a budget which
    // fits ordinary cells exactly but not a sheet with that additional drawing.
    let mut cut_b = fixture_cut(20);
    cut_b.3 = Some((locust_core::pet_puppets::puppet_for("bitty").unwrap(), 2, 2, vec![255; 16]));
    let mut rt = owned_home(&[("argon", a.clone()), ("codec", b.clone())], Limits { sheets: 8, bytes: 2 * raw, slots: 128 }, None);
    see_answer(&mut rt, &a, cut_a);
    see_answer(&mut rt, &b, cut_b);
    rt.update(|s, _| set_worn(s, "codec", None));
    rt.frame(0.0);
    assert!(!rt.state.pet_faces.sheets.borrow().contains_key(&key_of(&b)), "an oversized idle sheet is not retained even by itself");
    home_wears(&rt, "argon", &a);
    rt.update(|s, _| set_worn(s, "argon", None));
    rt.frame(0.0);
    assert!(rt.state.pet_faces.sheets.borrow().contains_key(&key_of(&a)), "a sheet that fits is retained");
}

#[test]
fn job226_puppet_and_measured_buddy_own_the_sheet_even_without_drawing_an_atlas_cell() {
    let puppet = PetRef { id: "bitty".into(), source: PetSource::Gallery, screen: Some(true) };
    let buddy = fixture_pet(locust_core::buddy_moves::CODEX_BUDDY.id);
    let mut rt = owned_home(&[("argon", puppet.clone()), ("codec", buddy.clone())], Limits { sheets: 0, bytes: 0, slots: 128 }, None);
    rt.update(|s, _| s.settings_panel.settings.terminal_faces = true);
    rt.frame(0.0);
    let mut cut = fixture_cut(1);
    cut.3 = Some((locust_core::pet_puppets::puppet_for("bitty").unwrap(), 2, 2, vec![255; 16]));
    see_answer(&mut rt, &puppet, cut);
    see_answer(&mut rt, &buddy, fixture_cut(2));
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(faces::drawn_puppet("home-card-face-argon").as_deref(), Some("bitty"));
    assert!(rt.presented("pet-home-card-face-codec").is_none(), "the measured Buddy uses his vector rig");
    let sheets = rt.state.pet_faces.sheets.borrow();
    assert!(matches!(sheets.get(&key_of(&puppet)), Some(Sheet::Ready { .. })), "the screen's resting sheet is still held");
    assert!(matches!(sheets.get(&key_of(&buddy)), Some(Sheet::Ready { .. })), "Buddy's classification remains known");
    assert!(rt.state.pet_faces.wanted.borrow().is_empty(), "neither mounted rig starts another disk read");
}

struct PetScratch(std::path::PathBuf);
impl Drop for PetScratch { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
fn fixture_store() -> (PetScratch, locust_core::store::Store) {
    let root = std::env::temp_dir().join(format!("locust-pet-ownership-{}", locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    (PetScratch(root), store)
}

#[test]
fn job226_old_sheet_receipt_cannot_land_after_the_profile_or_its_face_has_gone() {
    let (_a, store_a) = fixture_store();
    let (_b, store_b) = fixture_store();
    let p = fixture_pet("profile-pet");
    let q = fixture_pet("gone-pet");
    let mut rt = owned_home(&[("argon", p.clone()), ("scout", q.clone())], Limits { sheets: 8, bytes: 8192, slots: 128 }, Some(store_a));
    see_answer(&mut rt, &q, fixture_cut(8));
    home_wears(&rt, "scout", &q);
    let old = rt.state.pet_faces.generation.get();
    // Only the worker is stood in for; this receipt takes the same poll as the disk read.
    rt.update(|s, _| s.data = Some(store_b));
    rt.frame(0.0);
    let new = rt.state.pet_faces.generation.get();
    assert_ne!(old, new);
    assert_eq!(faces::drawn_pet("home-card-face-scout"), None, "the new profile does not keep an old atlas with the same id");
    rt.update(|s, _| {
        s.pet_faces.wanted.borrow_mut().clear(); // no real disk work needed for this stand-in receipt
        s.pet_faces.tx.send((old, key_of(&p), Some(fixture_cut(1)))).unwrap();
    });
    rt.update(|s, tx| { poll(s, tx); });
    rt.frame(0.0);
    assert_eq!(faces::drawn_pet("home-card-face-argon"), None, "the old profile's pixels are not drawn");
    rt.update(|s, _| {
        // Stand in for the already admitted worker while this face leaves. The Asked
        // entry holds the identity until the worker answers, even under cache pressure.
        s.pet_faces.sheets.borrow_mut().insert(key_of(&q), Sheet::Asked);
        s.pet_faces.reads.borrow_mut().insert((new, key_of(&q)));
        set_worn(s, "scout", None);
    });
    rt.frame(0.0);
    rt.update(|s, _| {
        s.pet_faces.wanted.borrow_mut().clear();
        s.pet_faces.tx.send((new, key_of(&q), Some(fixture_cut(2)))).unwrap();
        s.pet_faces.tx.send((new, key_of(&p), Some(fixture_cut(3)))).unwrap();
    });
    rt.update(|s, tx| { poll(s, tx); });
    assert!(!rt.state.pet_faces.owners.borrow().sheets.contains_key(&key_of(&q)), "an idle poll retires the absent owner record too");
    rt.frame(0.0);
    home_wears(&rt, "argon", &p);
    assert!(!rt.state.pet_faces.sheets.borrow().contains_key(&key_of(&q)), "a late receipt cannot retain a sheet for a face that left");
}

#[test]
fn job226_at_most_two_sheet_reads_while_other_visible_faces_wait_for_their_own_reply() {
    use std::sync::{Condvar, Mutex};
    let (_scratch, store) = fixture_store();
    let (_replacement, replacement) = fixture_store();
    let pets = [fixture_pet("held-a"), fixture_pet("held-b"), fixture_pet("held-c")];
    let mut rt = owned_home(&[("argon", pets[0].clone()), ("codec", pets[1].clone()), ("scout", pets[2].clone())], Limits { sheets: 0, bytes: 0, slots: 128 }, Some(store));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    struct Release(Arc<(Mutex<bool>, Condvar)>);
    impl Drop for Release { fn drop(&mut self) { *self.0.0.lock().unwrap() = true; self.0.1.notify_all(); } }
    let release = Release(gate.clone());
    let (entered, reads) = channel();
    let (wake, woke) = std::sync::mpsc::sync_channel(8);
    *rt.state.pet_faces.waker.borrow_mut() = Some(Arc::new(move || { let _ = wake.try_send(()); }));
    rt.state.pet_faces.loader = Some(Arc::new(move |_, pet| {
        entered.send(pet.id.clone()).unwrap();
        let (lock, ready) = &*gate;
        drop(ready.wait_while(lock.lock().unwrap(), |opened| !*opened).unwrap());
        Some(fixture_cut(1))
    }));
    rt.update(|s, tx| { poll(s, tx); });
    let mut started = HashSet::new();
    for _ in 0..2 { started.insert(reads.recv_timeout(Duration::from_secs(5)).unwrap()); }
    assert_eq!(started.len(), 2);
    assert_eq!(rt.state.pet_faces.reads.borrow().len(), 2, "the held workers cannot grow with the roster");
    assert_eq!(rt.state.pet_faces.wanted.borrow().len(), 1, "the third face waits rather than starting another worker");
    let pending = rt.state.pet_faces.wanted.borrow()[0].clone();
    let mate_for = |pet: &PetRef| ["argon", "codec", "scout"][pets.iter().position(|p| p == pet).unwrap()];
    rt.update(|s, _| set_worn(s, mate_for(&pending), None));
    rt.frame(0.0);
    assert!(rt.state.pet_faces.wanted.borrow().is_empty(), "a face that leaves before its read starts must not use a worker");
    let held = pets.iter().find(|p| started.contains(&p.id)).unwrap();
    rt.update(|s, _| set_worn(s, mate_for(held), None));
    rt.frame(0.0);
    assert!(matches!(rt.state.pet_faces.sheets.borrow().get(&key_of(held)), Some(Sheet::Asked)), "unknown in-flight is not an idle cache entry");
    rt.update(|s, _| {
        set_worn(s, mate_for(held), Some(held.clone()));
        set_worn(s, mate_for(&pending), Some(pending.clone()));
    });
    rt.frame(0.0);
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(rt.state.pet_faces.reads.borrow().len(), 2);
    rt.update(|s, _| s.data = Some(replacement));
    rt.frame(0.0);
    rt.update(|s, tx| { poll(s, tx); });
    assert_eq!(rt.state.pet_faces.reads.borrow().len(), 2, "old profile workers still occupy their slots until they answer");
    assert_eq!(rt.state.pet_faces.wanted.borrow().len(), 3, "all new profile faces are queued, not started beside the old reads");
    while woke.try_recv().is_ok() {}
    drop(release); // permit the workers to answer, even if an assertion failed
    woke.recv_timeout(Duration::from_secs(5)).expect("the held reader wakes the window without an input");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        rt.update(|s, tx| { poll(s, tx); });
        rt.frame(0.0);
        if rt.state.pet_faces.sheets.borrow().values().filter(|s| matches!(s, Sheet::Ready { .. })).count() == 3 { break; }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        woke.recv_timeout(remaining).expect("the waiting face did not get its turn");
    }
    for (mate, pet) in ["argon", "codec", "scout"].into_iter().zip(&pets) { home_wears(&rt, mate, pet); }
}

#[inline(never)]
fn slot_view() -> Box<rune::Runtime<State>> {
    let mut s = with_sheet(Some(()));
    s.pet_faces.limits = Limits { sheets: 0, bytes: 0, slots: 1 };
    s.status = "slot-one".into();
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| {
        let _frame = s.pet_faces.begin_frame(None);
        assert_ne!(s.status, "fail-this-build", "a different part of the view failed");
        pet_face(s, &s.status, &cat(), FaceActivity::Working, 34.0, None, false).unwrap_or_else(|| el())
    }, (100.0, 100.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

#[test]
fn job226_inactive_pet_slots_retire_without_resetting_the_face_that_still_owns_its_motion() {
    let _clock = FixtureClock::at(1.0);
    let mut rt = slot_view();
    assert!(rt.presented("pet-slot-one").is_some());
    for slot in ["slot-two", "slot-three"] {
        rt.update(|s, _| s.status = slot.into());
        rt.frame(0.0);
        assert!(rt.presented(&format!("pet-{slot}")).is_some());
    }
    let clocks = rt.state.pet_faces.clocks.borrow();
    assert!(!clocks.contains_key("slot-one"));
    assert!(clocks.contains_key("slot-two"), "one recent idle slot is retained");
    assert_eq!(clocks["slot-three"], (PetState::Running, 1.0));
    assert_eq!(clocks.len(), 2, "the active slot does not compete for the idle limit");
    drop(clocks);
    assert!(!rt.state.pet_faces.paint.borrow().contains_key("slot-one"), "the discarded clock's fade is retired too");
    TEST_NOW.set(Some(2.0));
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("pet-slot-three").is_some());
    assert_eq!(rt.state.pet_faces.clocks.borrow()["slot-three"], (PetState::Running, 1.0));
}

#[test]
fn job226_an_aborted_build_cannot_retire_the_previous_completed_views_sheet() {
    let mut rt = slot_view();
    assert!(rt.presented("pet-slot-one").is_some());
    rt.update(|s, _| s.status = "fail-this-build".into());
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rt.frame(0.0))).is_err());
    assert!(matches!(rt.state.pet_faces.sheets.borrow().get(&key_of(&cat())), Some(Sheet::Ready { .. })), "a failed build must not remove the sheet still shown by the previous build");
}

#[test]
fn job226_a_panicking_atlas_reader_releases_its_worker_slot_and_other_faces_still_land() {
    let (_scratch, store) = fixture_store();
    let p = fixture_pet("panics");
    let q = fixture_pet("still-b");
    let r = fixture_pet("still-c");
    let mut rt = owned_home(&[("argon", p.clone()), ("codec", q.clone()), ("scout", r.clone())], Limits::default(), Some(store));
    let (wake, woke) = std::sync::mpsc::sync_channel(8);
    *rt.state.pet_faces.waker.borrow_mut() = Some(Arc::new(move || { let _ = wake.try_send(()); }));
    rt.state.pet_faces.loader = Some(Arc::new(|_, pet| {
        if pet.id == "panics" { panic!("stand-in atlas decode fault"); }
        Some(fixture_cut(42))
    }));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        rt.update(|s, tx| { poll(s, tx); });
        rt.frame(0.0);
        let sheets = rt.state.pet_faces.sheets.borrow();
        if sheets.len() == 3 && sheets.values().all(|entry| !matches!(entry, Sheet::Asked)) { break; }
        drop(sheets);
        woke.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).expect("the atlas reader left its permit behind");
    }
    assert!(matches!(rt.state.pet_faces.sheets.borrow().get(&key_of(&p)), Some(Sheet::Missing)));
    assert_eq!(faces::drawn_pet("home-card-face-argon"), None, "the failed sheet leaves the real bot in place");
    home_wears(&rt, "codec", &q);
    home_wears(&rt, "scout", &r);
    assert!(rt.state.pet_faces.reads.borrow().is_empty());
}

#[test]
fn job226_a_newly_worn_idle_face_asks_for_its_sheet_and_wakes_without_another_input() {
    let (_scratch, store) = fixture_store();
    let p = fixture_pet("wake-new-pet");
    let mut rt = owned_home(&[], Limits::default(), Some(store));
    let (wake, woke) = std::sync::mpsc::sync_channel(8);
    *rt.state.pet_faces.waker.borrow_mut() = Some(Arc::new(move || { let _ = wake.try_send(()); }));
    rt.state.pet_faces.loader = Some(Arc::new(|_, _| Some(fixture_cut(13))));
    // Codec's card is idle, so only the sheet request should wake this pet lane.
    rt.update(|s, _| set_worn(s, "codec", Some(p.clone())));
    rt.frame(0.0);
    woke.recv_timeout(Duration::from_secs(5)).expect("a newly mounted idle pet wakes the read lane");
    assert_eq!(rt.state.pet_faces.wanted.borrow().len(), 1, "two visible copies use one request");
    while woke.try_recv().is_ok() {}
    rt.invalidate();
    rt.frame(0.0);
    assert!(woke.try_recv().is_err(), "ordinary redraw of the already requested idle sheet wakes nothing");
    rt.update(|s, tx| { poll(s, tx); });
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        // The answer may be there already, including in the look that asked for it.
        rt.update_if(|s, tx| poll(s, tx));
        rt.frame(0.0);
        if faces::drawn_pet("home-card-face-codec").as_deref() == Some(p.id.as_str()) { break; }
        woke.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).expect("the loaded sheet did not wake its owner");
    }
    home_wears(&rt, "codec", &p);
}

#[test]
fn job226_retiring_an_unworn_buddy_sheet_retires_its_classification_too() {
    let buddy = fixture_pet(locust_core::buddy_moves::CODEX_BUDDY.id);
    let mut rt = owned_home(&[("codec", buddy.clone())], Limits { sheets: 0, bytes: 0, slots: 128 }, None);
    let mut cut = fixture_cut(1);
    cut.4 = true;
    see_answer(&mut rt, &buddy, cut);
    home_wears(&rt, "codec", &buddy);
    assert!(rt.state.pet_faces.other_buddies.borrow().contains(&key_of(&buddy)));
    rt.update(|s, _| set_worn(s, "codec", None));
    rt.frame(0.0);
    assert!(!rt.state.pet_faces.sheets.borrow().contains_key(&key_of(&buddy)));
    assert!(!rt.state.pet_faces.other_buddies.borrow().contains(&key_of(&buddy)), "the retired sheet leaves no stale classification entry");
}
