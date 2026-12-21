//! The controls that set a comparison up, before it starts (Composer.tsx, RoutePicker.tsx, App.tsx `startCompare`),
//! pressed as a person presses them. Electron has no test of its own for most of them; where it has one, the test here
//! names it on a `// case:` line.
use super::*;
use locust_core::compare::{Compare, CompareStore};

const COMPOSER: &str = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");

const OWN_COPY: &str = "Each model works in its own copy and runs what it needs without asking; only the one you keep comes into your folder. A copy is not a wall: like Auto anywhere, a model can still change files outside it.";
const IN_PLACE: &str = "This folder is too big to copy, so each model works in the folder itself and runs what it needs without asking: every model’s changes land in your folder as it makes them, whichever one you keep.";
const ANSWERS: &str = "Each model answers. Nothing in your folder changes.";

fn one(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element {key} on screen"))
}

fn compare_on(rt: &mut Runtime<State>) {
    click(rt, "compare-mode-chip");
    click(rt, "compare-mode-compare");
}

/// A folder over the test's own limits, which are counted by the same job the app counts with.
fn too_big(rt: &mut Runtime<State>, folder: &Path) {
    std::fs::write(folder.join("big.bin"), [b'x'; 64]).unwrap();
    rt.update(|s, _| s.compare.copy_limits = Some(locust_core::routine_copy::Limits { files: 1, bytes: 10 }));
}

/// The engine on a fake agent. A test that sends must hold this: with no fake, a start runs the real one.
fn stand_in(store: &Store) -> native::hooks::Guard {
    native::hooks::install(store.clone(), fake("m1-app-server.py", "success"))
}

/// Send what is in the box and read back the comparison the store was given.
fn sent(rt: &mut Runtime<State>, store: &Store, words: &str) -> Compare {
    type_and_send(rt, words);
    pump(rt, "the comparison to be kept", |s| s.compare.active_id.is_some());
    let id = rt.state.compare.active_id.clone().unwrap();
    CompareStore::from_store(store).unwrap().get(&id).unwrap().unwrap()
}

// ---- What the comparison does (Composer.tsx:2544-2575, :2643-2660) ----------------------------------------------------

#[test]
fn auto_says_before_the_start_that_a_folder_too_big_to_copy_is_edited_itself() {
    assert!(COMPOSER.replace("\\u2019", "’").contains(IN_PLACE), "Electron's own sentence");
    let (dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store.clone(), None);
    too_big(&mut rt, &dirs.0.join("work"));
    compare_on(&mut rt);
    pump(&mut rt, "the folder to be measured", |s| s.compare.in_place.is_some());
    click(&mut rt, "mode-chip");
    assert_eq!(one(&rt, "comparison-mode-menu").label.as_deref(), Some("What the comparison does"));
    assert!(text_in(&rt, "comparison-mode-auto").contains(&IN_PLACE.to_owned()), "{:?}", text_in(&rt, "comparison-mode-auto"));
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some(OWN_COPY)), "no copy is promised here");
    assert!(CompareStore::from_store(&store).unwrap().list().unwrap().is_empty(), "said before anything starts");
}

#[test]
fn auto_promises_a_copy_where_the_folder_fits_one() {
    assert!(COMPOSER.contains(OWN_COPY) && COMPOSER.contains(ANSWERS));
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store, None);
    compare_on(&mut rt);
    pump(&mut rt, "the folder to be measured", |s| s.compare.in_place.is_some());
    click(&mut rt, "mode-chip");
    assert!(text_in(&rt, "comparison-mode-ask").contains(&ANSWERS.to_owned()));
    assert!(text_in(&rt, "comparison-mode-auto").contains(&OWN_COPY.to_owned()));
}

// App.tsx:2877-2895: asked again for another folder, and the last folder's answer is not this one's.
#[test]
fn the_warning_is_about_the_folder_open_now() {
    let (dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store, None);
    too_big(&mut rt, &dirs.0.join("work"));
    compare_on(&mut rt);
    pump(&mut rt, "the big folder to be measured", |s| s.compare.in_place.is_some());
    click(&mut rt, "mode-chip");
    assert!(text_in(&rt, "comparison-mode-auto").contains(&IN_PLACE.to_owned()));
    let small = dirs.0.join("small");
    std::fs::create_dir_all(&small).unwrap();
    std::fs::write(small.join("a.txt"), "hi").unwrap();
    let folder = small.to_string_lossy().into_owned();
    rt.update(move |s, _| s.teammates[0].folder = Some(folder));
    settle(&mut rt);
    assert!(text_in(&rt, "comparison-mode-auto").contains(&OWN_COPY.to_owned()), "the big folder's answer is not this one's");
    pump(&mut rt, "the small folder to be measured", |s| s.compare.in_place.as_ref().is_some_and(|(at, _)| *at == small));
    assert_eq!(rt.state.compare.in_place.as_ref().map(|(_, in_place)| *in_place), Some(false));
}

#[test]
fn choosing_auto_turns_auto_on_and_the_chip_says_what_will_run() {
    let (_dirs, store, mut rt) = window();
    compare_on(&mut rt);
    assert_eq!(one(&rt, "mode-chip").label.as_deref(), Some("Mode: Ask"));
    // Picked for editing with Settings' Auto off, the columns run in Edit, and the chip says so (Composer.tsx:2655).
    rt.update(|s, _| s.compare.changes = true);
    settle(&mut rt);
    assert_eq!(one(&rt, "mode-chip").label.as_deref(), Some("Mode: Edit"));
    rt.update(|s, _| s.compare.changes = false);

    click(&mut rt, "mode-chip");
    click(&mut rt, "comparison-mode-auto");
    assert!(rt.state.compare.changes, "the models may edit");
    assert!(locust_core::workspace_settings::load(&store).unwrap().auto_mode, "choosing Auto is switching it on");
    assert!(!rt.state.mode_menu, "and the menu goes");
    assert_eq!(one(&rt, "mode-chip").label.as_deref(), Some("Mode: Auto"));

    click(&mut rt, "mode-chip");
    click(&mut rt, "comparison-mode-ask");
    assert!(!rt.state.compare.changes);
    assert_eq!(one(&rt, "mode-chip").label.as_deref(), Some("Mode: Ask"));
    assert_eq!(rt.state.composer_mode, None, "the box's own permission mode is not what was chosen");
}

#[test]
fn a_digit_picks_the_row_of_the_menu_that_is_open() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    click(&mut rt, "mode-chip");
    rt.update(|s, tx| assert!(on_key(s, &KeyEvent::from(Key::Text("2".into())), tx)));
    assert!(rt.state.compare.changes, "the second row is Auto");
    assert!(!rt.state.mode_menu);
    assert_eq!(rt.state.composer_mode, None, "not the second permission mode");
}

// Composer.tsx:1095,2577: until a model is picked the chip and its menu are the permission mode's.
#[test]
fn the_permission_modes_are_there_until_a_model_is_picked() {
    let (_dirs, _store, mut rt) = window();
    rt.update(|s, _| {
        s.compare.composer_mode = compare_view::CompareComposerMode::Compare;
        s.compare.picks.clear();
    });
    click(&mut rt, "mode-chip");
    assert!(rt.find("mode-menu").is_some());
    assert!(rt.find("comparison-mode-menu").is_none());
}

// App.tsx:5172 and main/index.ts:8009. The fake agent answers only a turn on the widest sandbox (scenario `auto`), so the
// answers themselves say that both columns ran in Auto.
#[test]
fn auto_chosen_there_runs_every_column_in_auto_whatever_the_box_is_on() {
    let (_dirs, store, mut rt) = window();
    let _hooks = native::hooks::install(store.clone(), fake("m1-app-server.py", "auto"));
    rt.update(|s, _| s.composer_mode = Some("ask".into()));
    compare_on(&mut rt);
    click(&mut rt, "mode-chip");
    click(&mut rt, "comparison-mode-auto");
    let kept = sent(&mut rt, &store, "Synthetic prompt");
    assert!(kept.changes);
    assert_eq!(kept.slots.iter().map(|slot| slot.route.mode.as_deref()).collect::<Vec<_>>(), [Some("auto"), Some("auto")]);
    pump(&mut rt, "both columns to answer in Auto", all_slots_answered);
}

// ---- A chip per model (Composer.tsx:1122-1124, :2790-2859) -------------------------------------------------------------

fn shown(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn a_running_turn(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        s.engine = Some(Kind::Door);
        s.flight = Some(Flight {
            teammate_id: "tm_codec".into(), conversation_id: None, header: None, after_tip: None, message: None,
        });
    });
    settle(rt);
}

#[test]
fn a_chip_per_model_stands_in_the_route_chips_place() {
    let (_dirs, _store, mut rt) = window();
    assert!(shown(&rt, "model-chip") && !shown(&rt, "compare-slots"));
    compare_on(&mut rt);
    assert!(!shown(&rt, "model-chip"), "the models being compared, not the box's own");
    let (a, b) = (one(&rt, "compare-pick-0"), one(&rt, "compare-pick-1"));
    assert_eq!(a.label.as_deref(), Some("Model A: model-alpha"));
    assert_eq!(b.label.as_deref(), Some("Model B: model-beta"));
    let mode = one(&rt, "mode-chip");
    assert!(mode.rect[0] < a.rect[0] && a.rect[0] < b.rect[0], "{:?} {:?} {:?}", mode.rect, a.rect, b.rect);
    assert!((mode.rect[1] - a.rect[1]).abs() < 4.0, "on the message box's own row");
    // shell.css:25238-25243: the folder gives the chips its room.
    assert!(shown(&rt, "folder-chip-mark") && !shown(&rt, "folder-chip-name"));

    // Composer.tsx:2850: the agent and the model, one hover away.
    let (x, y) = rt.find("compare-pick-0").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("compare-pick-0-tip-tooltip"));
    assert_eq!(tip.and_then(|e| e.label).as_deref(), Some("Codex CLI / model-alpha"));
}

#[test]
fn a_running_turn_and_a_comparison_of_none_keep_the_route_chip() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    a_running_turn(&mut rt);
    assert!(shown(&rt, "model-chip") && !shown(&rt, "compare-slots"), "Composer.tsx:1123: not while a turn runs");
    rt.update(|s, _| { s.flight = None; s.compare.picks.clear(); });
    settle(&mut rt);
    assert!(shown(&rt, "model-chip") && !shown(&rt, "compare-slots"), "nothing picked, nothing to name");
}

#[test]
fn one_menu_over_the_box_at_a_time() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    click(&mut rt, "compare-pick-0");
    assert_eq!(rt.state.compare.model_menu, Some(0));
    click(&mut rt, "mode-chip");
    assert!(rt.state.mode_menu && rt.state.compare.model_menu.is_none());
    click(&mut rt, "compare-pick-1");
    assert!(!rt.state.mode_menu && rt.state.compare.model_menu == Some(1));
}

// ---- Each model's own effort (Composer.tsx:2829-2908, App.tsx:5155-5171) ------------------------------------------------

/// The models the two picks come from, with levels: the first plain, the second with fast variants.
fn with_levels(rt: &mut Runtime<State>) {
    let model = |id: &str, name: &str, efforts: &[&str]| engine::Model {
        id: id.into(), name: name.into(), efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
    };
    let models = vec![
        model("synthetic-model", "model-alpha", &["low", "medium", "high", "xhigh"]),
        model("synthetic-model-beta", "model-beta", &["low", "low-fast", "medium", "medium-fast", "high", "high-fast"]),
    ];
    rt.update(move |s, _| {
        s.models.insert("tm_codec".into(), vec![engine::Models {
            teammate: Some("tm_codec".into()), runtime: "codex".into(), model: Some("synthetic-model".into()),
            effort: Some("medium".into()), models,
        }]);
    });
    settle(rt);
}

fn lit_bars(rt: &Runtime<State>, chip: &str) -> usize {
    let within = format!("{}/", one(rt, chip).path);
    rt.elements().iter().filter(|e| e.path.starts_with(&within)
        && e.key.as_deref().is_some_and(|key| key.starts_with("effort-bar-on-"))).count()
}

/// Press the slider's track at one end of it.
fn press_track(rt: &mut Runtime<State>, smarter: bool) {
    let ([x, y, w, h], _) = rt.presented("effort-scale").expect("the effort slider");
    let at = if smarter { x + w - 4.0 } else { x + 4.0 };
    rt.pointer_down(at, y + h / 2.0);
    rt.frame(0.016);
    rt.pointer_up(at, y + h / 2.0);
    settle(rt);
}

fn efforts(kept: &Compare) -> Vec<(Option<&str>, Option<&str>)> {
    kept.slots.iter().map(|slot| (slot.route.effort.as_deref(), slot.route.label.as_deref())).collect()
}

#[test]
fn the_effort_chip_opens_that_models_slider_and_its_level_goes_out_with_its_column() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    with_levels(&mut rt);
    assert_eq!(one(&rt, "compare-effort-0").label.as_deref(), Some("Effort for model A: Medium"));
    assert_eq!(lit_bars(&rt, "compare-effort-0"), 2, "the second of four");

    click(&mut rt, "compare-effort-0");
    assert_eq!(one(&rt, "compare-effort-menu").label.as_deref(), Some("Reasoning effort for model A"));
    assert!(text_in(&rt, "compare-effort-menu").contains(&"Smarter".to_owned()));
    assert!(!shown(&rt, "effort-fast") && !shown(&rt, "effort-footer"), "this model has no fast variant, nor a note");
    let (menu, group) = (one(&rt, "compare-effort-menu").rect, one(&rt, "compare-slot-0").rect);
    assert!((menu[0] + menu[2] - group[0] - group[2]).abs() < 1.0 || menu[0] <= 9.0, "its right edge over its model's: {menu:?} {group:?}");
    assert!(menu[1] + menu[3] <= group[1], "above it");

    press_track(&mut rt, true);
    assert_eq!(one(&rt, "compare-effort-0").label.as_deref(), Some("Effort for model A: Extra high"));
    assert_eq!(lit_bars(&rt, "compare-effort-0"), 4);
    assert_eq!(one(&rt, "compare-effort-1").label.as_deref(), Some("Effort for model B: Medium"), "the other keeps its own");
    assert!(shown(&rt, "compare-effort-menu"), "still open to choose another");

    click(&mut rt, "compare-effort-0");
    let kept = sent(&mut rt, &store, "Compare the levels");
    // App.tsx:5160: a level only shown is sent and named too, so the columns read apart.
    assert_eq!(efforts(&kept), [
        (Some("xhigh"), Some("model-alpha · Extra high")),
        (Some("medium"), Some("model-beta · Medium")),
    ]);
}

#[test]
fn the_fast_variant_of_a_compared_model_goes_out_with_its_column() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    with_levels(&mut rt);
    click(&mut rt, "compare-effort-1");
    assert_eq!(one(&rt, "compare-effort-menu").label.as_deref(), Some("Reasoning effort for model B"));
    click(&mut rt, "effort-fast");
    assert_eq!(one(&rt, "compare-effort-1").label.as_deref(), Some("Effort for model B: Medium, fast"));
    click(&mut rt, "compare-effort-1");
    let kept = sent(&mut rt, &store, "Compare the variants");
    assert_eq!(kept.slots[0].route.effort.as_deref(), Some("medium"));
    assert_eq!(kept.slots[1].route.effort.as_deref(), Some("medium-fast"));
}

#[test]
fn a_cursor_model_says_where_its_effort_goes() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    rt.update(|s, _| {
        s.models.insert("tm_codec".into(), argon_catalog());
        s.compare.picks[0] = compare_view::ComparePick {
            runtime: "cursor".into(), model: "gemini-4-argon-low".into(), account: None, effort: None,
            label: Some("Gemini 4 Argon".into()),
        };
    });
    settle(&mut rt);
    assert_eq!(lit_bars(&rt, "compare-effort-0"), 1, "the level its id names");
    click(&mut rt, "compare-effort-0");
    assert!(text_in(&rt, "compare-effort-menu").contains(&"Cursor puts the effort in the model name.".to_owned()));
    click(&mut rt, "compare-effort-0");
    let kept = sent(&mut rt, &store, "Compare a named level");
    assert_eq!(efforts(&kept)[0], (None, Some("Gemini 4 Argon · Low")), "the id says it, so nothing else does");
}

#[test]
fn a_model_with_no_levels_has_no_effort_chip_and_the_menu_closes_as_the_others_do() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    assert!(!shown(&rt, "compare-effort-0"), "no levels are known for it");
    with_levels(&mut rt);
    let escape = |rt: &mut Runtime<State>| {
        rt.update(|s, tx| assert!(on_key(s, &KeyEvent::from(Key::Escape), tx)));
        settle(rt);
    };
    click(&mut rt, "compare-effort-0");
    click(&mut rt, "compare-effort-0");
    assert!(!shown(&rt, "compare-effort-menu"), "a second press puts it away");
    click(&mut rt, "compare-effort-0");
    escape(&mut rt);
    assert!(!shown(&rt, "compare-effort-menu"), "and so does Escape");
    click(&mut rt, "compare-effort-0");
    click(&mut rt, "compare-pick-1");
    assert!(!shown(&rt, "compare-effort-menu"), "and so does another chip");
}
