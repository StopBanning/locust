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
    assert_eq!(seen, ["home_panel.rs", "look_picker.rs", "people_panel.rs", "quick.rs", "thread_view.rs"]);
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
        rt.state.pet_faces.tx.send((key.clone(), Some(receipt))).unwrap();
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
