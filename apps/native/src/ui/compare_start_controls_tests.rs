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

// ---- Which models (RoutePicker.tsx `slot` and `compare`, App.tsx:4865-4931) ---------------------------------------------

fn listed(runtime: &str, models: &[&str]) -> engine::Models {
    engine::Models {
        teammate: Some("tm_codec".into()), runtime: runtime.into(), model: None, effort: None,
        models: models.iter().map(|id| engine::Model { id: (*id).into(), name: (*id).into(), efforts: vec![] }).collect(),
    }
}

/// The two picks' own names, with others of two agents beside them.
fn with_choices(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        s.models.insert("tm_codec".into(), vec![
            listed("codex", &["synthetic-model", "synthetic-model-beta", "gamma one"]),
            listed("opencode", &["delta one"]),
        ]);
    });
    settle(rt);
}

fn picks(rt: &Runtime<State>) -> Vec<&str> {
    rt.state.compare.picks.iter().map(|pick| pick.model.as_str()).collect()
}

fn chord(rt: &mut Runtime<State>, c: char) {
    let event = KeyEvent { key: Key::Command(c), mods: rune::Mods { cmd: true, shift: true, ..Default::default() } };
    rt.update(|s, tx| assert!(on_key(s, &event, tx)));
    settle(rt);
}

#[test]
fn a_models_chip_opens_the_message_boxs_own_picker_for_that_column() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    with_choices(&mut rt);
    click(&mut rt, "compare-pick-0");
    let menu = text_in(&rt, "compare-model-picker");
    for said in ["Codex CLI · your account", "OpenCode", "ACTIVE", "Privacy and permissions live in Settings."] {
        assert!(menu.iter().any(|text| text == said), "{said}: {menu:?}");
    }
    let mine = one(&rt, "compare-slot-choice-codex:synthetic-model");
    assert!(mine.label.as_deref().unwrap().ends_with(", in use"), "{:?}", mine.label);

    // What another column has is listed, and says why it cannot be picked twice.
    let taken = one(&rt, "compare-slot-choice-codex:synthetic-model-beta");
    assert!(taken.label.as_deref().unwrap().ends_with(". Already in this comparison."), "{:?}", taken.label);
    assert!(!taken.focusable && (taken.opacity - 0.75).abs() < 0.01, "{taken:?}");
    click(&mut rt, "compare-slot-choice-codex:synthetic-model-beta");
    assert_eq!(picks(&rt), ["synthetic-model", "synthetic-model-beta"], "a press on it does nothing");
    assert!(shown(&rt, "compare-model-picker"));
    // The hand moves on the row after its press: Rune pauses hover at a press until the pointer moves (pointer.rs:15,183).
    let (x, y) = rt.find("compare-slot-choice-codex:synthetic-model-beta").unwrap();
    rt.pointer_move(x + 1.0, y);
    rt.frame(0.016);
    rt.frame(0.6);
    let tip = rt.elements().into_iter()
        .find(|e| e.key.as_deref() == Some("compare-slot-choice-codex:synthetic-model-beta-tip-tooltip"));
    assert_eq!(tip.and_then(|e| e.label).as_deref(), Some("Already in this comparison."));

    // A search, and Enter takes the one model left.
    click(&mut rt, "model-search");
    rt.paste("delta");
    settle(&mut rt);
    assert!(!shown(&rt, "compare-slot-choice-codex:synthetic-model"));
    rt.key(Key::Enter.into());
    settle(&mut rt);
    assert_eq!(picks(&rt), ["delta one", "synthetic-model-beta"], "only that column changed");
    assert!(!shown(&rt, "compare-model-picker"), "and the picker goes");
    let kept = sent(&mut rt, &store, "Compare what was picked");
    assert_eq!(kept.slots.iter().map(|slot| (slot.route.runtime.as_str(), slot.route.model.as_str())).collect::<Vec<_>>(),
        [("opencode", "delta one"), ("codex", "synthetic-model-beta")]);
}

#[test]
fn an_agent_that_cannot_edit_says_so_only_when_the_comparison_edits() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    rt.update(|s, _| {
        s.models.insert("tm_codec".into(), vec![listed("codex", &["synthetic-model"]), listed("apple", &["on-device"])]);
        s.compare.changes = true;
    });
    click(&mut rt, "compare-pick-0");
    let row = one(&rt, "compare-slot-choice-apple:on-device");
    assert!(row.label.as_deref().unwrap().ends_with("So it cannot join a comparison that edits."), "{:?}", row.label);
    click(&mut rt, "compare-slot-choice-apple:on-device");
    assert_eq!(picks(&rt), ["synthetic-model", "synthetic-model-beta"]);
    rt.update(|s, _| s.compare.changes = false);
    settle(&mut rt);
    click(&mut rt, "compare-slot-choice-apple:on-device");
    assert_eq!(picks(&rt), ["on-device", "synthetic-model-beta"], "it can answer");
}

#[test]
fn a_recent_model_follows_the_rules_of_its_own_row() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    rt.update(|s, _| {
        s.models.insert("tm_codec".into(), vec![
            listed("codex", &["synthetic-model", "synthetic-model-beta", "m3", "m4", "m5", "m6"]),
            listed("opencode", &["o1", "o2", "o3", "o4"]),
        ]);
        s.recent_route_keys = vec!["codex:synthetic-model-beta".into(), "opencode:o3".into()];
    });
    click(&mut rt, "compare-pick-0");
    let taken = one(&rt, "compare-recent-codex:synthetic-model-beta");
    assert!(taken.label.as_deref().unwrap().ends_with(". Already in this comparison."), "{:?}", taken.label);
    click(&mut rt, "compare-recent-codex:synthetic-model-beta");
    assert_eq!(picks(&rt), ["synthetic-model", "synthetic-model-beta"]);
    // Its agent signed out, the shortcut is as dead as the row in its group (status.ts:236-242).
    let agent = |auth, status| locust_core::agents::Found {
        id: "opencode".into(), display_name: "OpenCode".into(), installed: true, version: None,
        auth, ready: false, status, unsupported_note: None, through_cli: false, checking: false,
    };
    rt.update(|s, _| s.settings_panel.agents = Some(vec![agent(locust_core::agents::Auth::Unauthenticated, locust_core::agents::Probe::AuthRequired)]));
    settle(&mut rt);
    for key in ["compare-recent-opencode:o3", "compare-slot-choice-opencode:o3"] {
        assert!(one(&rt, key).label.as_deref().unwrap().ends_with(", sign in"), "{key}: {:?}", one(&rt, key).label);
        assert!(!one(&rt, key).focusable, "{key}");
    }
    click(&mut rt, "compare-recent-opencode:o3");
    assert_eq!(picks(&rt), ["synthetic-model", "synthetic-model-beta"]);
    rt.update(|s, _| s.settings_panel.agents = None);
    click(&mut rt, "compare-recent-opencode:o3");
    assert_eq!(picks(&rt), ["o3", "synthetic-model-beta"]);
    assert_eq!(rt.state.compare.picks[0].runtime, "opencode");

    // A model the person added stays listed without OpenCode, which runs it. Neither of its rows can be picked.
    rt.update(|s, _| {
        s.models.get_mut("tm_codec").unwrap()[1] = listed("opencode", &["o1", "o2", "o3", "own-a1b2c3d0/mine"]);
        s.recent_route_keys = vec!["codex:synthetic-model-beta".into(), "opencode:own-a1b2c3d0/mine".into()];
        let mut gone = agent(locust_core::agents::Auth::Unknown, locust_core::agents::Probe::Missing);
        gone.installed = false;
        s.settings_panel.agents = Some(vec![gone]);
    });
    if !shown(&rt, "compare-model-picker") { click(&mut rt, "compare-pick-0"); }
    settle(&mut rt);
    for key in ["compare-recent-opencode:own-a1b2c3d0/mine", "compare-slot-choice-opencode:own-a1b2c3d0/mine"] {
        assert!(one(&rt, key).label.as_deref().unwrap().ends_with(", not installed"), "{key}: {:?}", one(&rt, key).label);
        click(&mut rt, key);
        assert_eq!(picks(&rt), ["o3", "synthetic-model-beta"], "{key}");
    }
}

// Composer.tsx:1118-1124 and RoutePicker.tsx:827-838: with nothing picked the route chip's list ticks the first two.
#[test]
fn the_route_chips_list_ticks_the_first_two_models() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    with_choices(&mut rt);
    rt.update(|s, _| s.compare.picks.clear());
    click(&mut rt, "model-chip");
    assert!(rt.state.model_menu.is_none(), "not the turn's own picker");
    let foot = |rt: &Runtime<State>, words: &str| assert!(text_in(rt, "compare-model-picker").iter().any(|t| t == words),
        "{words}: {:?}", text_in(rt, "compare-model-picker"));
    foot(&rt, "Pick two or three models. Each answers the same ask without changing files.");
    let ticked = |rt: &Runtime<State>, key: &str| text_in(rt, key).contains(&"✓".to_owned());
    let alpha = "compare-slot-choice-codex:synthetic-model";
    click(&mut rt, alpha);
    assert!(ticked(&rt, alpha) && !ticked(&rt, "compare-slot-choice-opencode:delta one"));
    assert!(shown(&rt, "model-chip") && !shown(&rt, "compare-slots"), "one is not a comparison yet");
    rt.update(|s, _| s.compare.changes = true);
    settle(&mut rt);
    foot(&rt, "Pick one or two more. Each works in its own copy of your folder.");
    click(&mut rt, alpha);
    assert!(picks(&rt).is_empty() && !ticked(&rt, alpha), "a second press takes it off");
    click(&mut rt, alpha);
    click(&mut rt, "compare-slot-choice-opencode:delta one");
    assert_eq!(picks(&rt), ["synthetic-model", "delta one"]);
    assert!(shown(&rt, "compare-slots") && !shown(&rt, "compare-model-picker"), "two are, each on its own chip");
}

#[test]
fn escape_closes_the_picker_and_the_chords_open_the_first_columns() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    with_levels(&mut rt);
    chord(&mut rt, 'i');
    assert!(shown(&rt, "compare-model-picker") && rt.state.model_menu.is_none());
    assert_eq!(rt.state.compare.model_menu, Some(0));
    chord(&mut rt, 'e');
    assert!(shown(&rt, "compare-effort-menu") && !shown(&rt, "compare-model-picker"));
    chord(&mut rt, 'm');
    assert!(shown(&rt, "comparison-mode-menu") && !shown(&rt, "compare-effort-menu"));
    click(&mut rt, "compare-pick-1");
    rt.update(|s, tx| assert!(on_key(s, &KeyEvent::from(Key::Escape), tx)));
    settle(&mut rt);
    assert!(!shown(&rt, "compare-model-picker"));
    assert!(shown(&rt, "compare-slots"), "the models picked stay");
}

// ---- A third model, and back to two (Composer.tsx:2823, 2911-2923; RoutePicker.tsx:839-845) -----------------------------

#[test]
fn the_plus_adds_a_third_model_and_its_own_picker_takes_one_away() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    with_choices(&mut rt);
    let add = one(&rt, "compare-add-model");
    assert_eq!(add.label.as_deref(), Some("Add a third model"));
    assert!(add.rect[0] > one(&rt, "compare-pick-1").rect[0], "after the models picked");
    click(&mut rt, "compare-pick-0");
    assert!(!shown(&rt, "compare-remove-model"), "two is the fewest");

    click(&mut rt, "compare-add-model");
    assert!(shown(&rt, "compare-model-picker") && !shown(&rt, "compare-remove-model"));
    for taken in ["compare-slot-choice-codex:synthetic-model", "compare-slot-choice-codex:synthetic-model-beta"] {
        assert!(one(&rt, taken).label.as_deref().unwrap().ends_with(". Already in this comparison."), "{taken}");
    }
    click(&mut rt, "compare-slot-choice-opencode:delta one");
    assert_eq!(picks(&rt), ["synthetic-model", "synthetic-model-beta", "delta one"]);
    assert!(shown(&rt, "compare-pick-2") && !shown(&rt, "compare-model-picker"));
    assert!(!shown(&rt, "compare-add-model"), "three is the most");

    click(&mut rt, "compare-pick-1");
    let menu = text_in(&rt, "compare-model-picker");
    assert!(menu.contains(&"Compare two instead of three.".to_owned()), "{menu:?}");
    click(&mut rt, "compare-remove-model");
    assert_eq!(picks(&rt), ["synthetic-model", "delta one"], "that column and no other");
    assert!(!shown(&rt, "compare-model-picker") && shown(&rt, "compare-add-model"));

    click(&mut rt, "compare-add-model");
    click(&mut rt, "compare-slot-choice-codex:gamma one");
    let kept = sent(&mut rt, &store, "Compare three");
    assert_eq!(kept.slots.iter().map(|slot| slot.route.model.as_str()).collect::<Vec<_>>(),
        ["synthetic-model", "delta one", "gamma one"]);
}

#[test]
fn the_plus_beside_one_model_adds_the_second() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    with_choices(&mut rt);
    rt.update(|s, _| s.compare.picks.truncate(1));
    settle(&mut rt);
    assert_eq!(one(&rt, "compare-add-model").label.as_deref(), Some("Add a second model"));
    click(&mut rt, "compare-add-model");
    assert!(shown(&rt, "compare-slots"), "the chip stays while its own picker is open");
    click(&mut rt, "compare-slot-choice-codex:gamma one");
    assert_eq!(picks(&rt), ["synthetic-model", "gamma one"]);
}

// ---- After the start (App.tsx:5180-5189) --------------------------------------------------------------------------------

#[test]
fn a_started_comparison_leaves_the_box_on_one_model() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    rt.update(|s, _| s.compare.changes = true);
    let kept = sent(&mut rt, &store, "Compare once");
    assert!(kept.changes && kept.slots.len() == 2, "what was set up is what was started");
    assert_eq!(rt.state.compare.composer_mode, compare_view::CompareComposerMode::Direct);
    assert!(rt.state.compare.picks.is_empty() && !rt.state.compare.changes, "the next Send is an ordinary one");
}

#[test]
fn a_comparison_that_could_not_start_keeps_its_models() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    rt.update(|s, _| s.compare.changes = true);
    let (entered, release) = hold_compare_io(&mut rt);
    type_and_send(&mut rt, "Compare, but the list cannot be read");
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    std::fs::write(store.root().join("compares.json"), "{bad JSON").unwrap();
    release.send(()).unwrap();
    pump(&mut rt, "the refusal", |s| !compare_view::file_work_busy(s));
    assert_eq!(rt.state.compare.composer_mode, compare_view::CompareComposerMode::Compare);
    assert_eq!(picks(&rt), ["synthetic-model", "synthetic-model-beta"]);
    assert!(rt.state.compare.changes);
}

// ---- Round 41: Compare's start, finished against Electron ------------------------------------------------------------

/// main/index.ts:2045-2046, Electron's words when no folder is chosen.
const NO_FOLDER: &str = "Choose the folder your teammates work in first. Locust was opened from its own install folder, and no teammate should work in there.";

// main/index.ts:8017-8020 (COMPARE_START_CHANNEL): with no folder chosen, the start says so before anything else, and
// nothing is kept. The words stay in the box, as any start that could not begin leaves them.
#[test]
fn with_no_folder_a_comparison_says_to_choose_one_and_starts_nothing() {
    assert!(include_str!("../../../desktop/src/main/index.ts").contains(NO_FOLDER), "Electron's own sentence");
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    rt.update(|s, _| {
        for mate in &mut s.teammates { mate.folder = None; }
        s.home.folder_path = None;
    });
    compare_on(&mut rt);
    type_and_send(&mut rt, "Compare with no folder");
    settle(&mut rt);
    assert_eq!(rt.state.compare.problem.as_deref(), Some(NO_FOLDER));
    assert!(!compare_view::file_work_busy(&rt.state), "nothing was sent off to start");
    assert!(CompareStore::from_store(&store).unwrap().list().unwrap().is_empty(), "no comparison was kept");
    assert_eq!(rt.state.draft.text, "Compare with no folder");
}

// Composer.tsx:2497 `disabled={running || asking !== undefined}` and :2618 `disabled={running || ...}`: while a turn runs
// neither the chat mode chip nor the permission mode chip can be pressed.
#[test]
fn the_mode_chips_cannot_be_pressed_while_a_turn_runs() {
    let (_dirs, _store, mut rt) = window();
    a_running_turn(&mut rt);
    for key in ["compare-mode-chip", "mode-chip"] {
        click(&mut rt, key);
        assert!(!rt.state.compare.mode_menu && !rt.state.mode_menu, "{key} opens nothing");
    }
    rt.update(|s, _| s.flight = None);
    click(&mut rt, "mode-chip");
    assert!(rt.state.mode_menu, "once the turn is over it opens again");
}

/// A point that no control and no menu covers: a press there is a press outside every menu.
fn a_bare_spot(rt: &Runtime<State>) -> (f32, f32) {
    let elements = rt.elements();
    let covers = |e: &rune::ElementInfo, x: f32, y: f32|
        x >= e.rect[0] && x <= e.rect[0] + e.rect[2] && y >= e.rect[1] && y <= e.rect[1] + e.rect[3];
    // Under the workroom's header (its 60 points drag the window, thread_view.rs), above the message box.
    for y in (160..700).step_by(20) {
        for x in (340..1240).step_by(20) {
            let (x, y) = (x as f32, y as f32);
            if !elements.iter().any(|e| !e.exiting && covers(e, x, y) && (e.focusable || e.role == "button"
                || e.role == "textbox" || e.key.as_deref().is_some_and(|k| k.contains("menu") || k.contains("picker"))))
            {
                return (x, y);
            }
        }
    }
    panic!("no bare spot in the window");
}

fn press_outside(rt: &mut Runtime<State>) {
    let (x, y) = a_bare_spot(rt);
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

// Composer.tsx:822-839 and useDismissOnOutsidePress.ts:29-70: a press anywhere else puts away each menu over the box
// while a comparison is set up: a model's picker, its effort, the comparison's mode, and the chat mode.
#[test]
fn a_press_outside_puts_the_comparisons_menus_away() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    with_levels(&mut rt);
    click(&mut rt, "compare-pick-0");
    assert!(shown(&rt, "compare-model-picker"));
    press_outside(&mut rt);
    assert!(!shown(&rt, "compare-model-picker") && rt.state.compare.model_menu.is_none(), "the model's picker");
    click(&mut rt, "compare-effort-0");
    assert!(shown(&rt, "compare-effort-menu"));
    press_outside(&mut rt);
    assert!(!shown(&rt, "compare-effort-menu") && rt.state.compare.effort_menu.is_none(), "its effort");
    click(&mut rt, "mode-chip");
    assert!(shown(&rt, "comparison-mode-menu"));
    press_outside(&mut rt);
    assert!(!shown(&rt, "comparison-mode-menu") && !rt.state.mode_menu, "the comparison's mode");
    click(&mut rt, "compare-mode-chip");
    assert!(rt.state.compare.mode_menu);
    press_outside(&mut rt);
    assert!(!rt.state.compare.mode_menu, "the chat mode");
    assert_eq!(picks(&rt), ["synthetic-model", "synthetic-model-beta"], "a press outside picks nothing");
}

// useDismissOnOutsidePress.ts:39-43: a press on the panel itself is the panel's business, so a press in a menu's own
// padding leaves it open.
#[test]
fn a_press_inside_a_menu_off_its_rows_leaves_it_open() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    with_levels(&mut rt);
    click(&mut rt, "compare-effort-0");
    let [mx, my, mw, mh] = one(&rt, "compare-effort-menu").rect;
    let elements = rt.elements();
    let covers = |e: &rune::ElementInfo, x: f32, y: f32|
        x >= e.rect[0] && x <= e.rect[0] + e.rect[2] && y >= e.rect[1] && y <= e.rect[1] + e.rect[3];
    // A point of the panel that no control in it covers: its words, its padding.
    let spot = (0..(mh as i32 - 4)).step_by(2).flat_map(|dy| (0..(mw as i32 - 4)).step_by(4).map(move |dx| (dx, dy)))
        .map(|(dx, dy)| (mx + 2.0 + dx as f32, my + 2.0 + dy as f32))
        .find(|&(x, y)| !elements.iter().any(|e| !e.exiting && covers(e, x, y)
            && (e.focusable || e.role == "button" || e.role == "slider" || e.role == "switch" || e.role == "checkbox")))
        .expect("a bare spot in the effort panel");
    // The hand comes to it, and presses.
    rt.pointer_move(spot.0, spot.1);
    rt.frame(0.016);
    rt.pointer_down(spot.0, spot.1);
    rt.pointer_up(spot.0, spot.1);
    settle(&mut rt);
    assert!(rt.state.compare.effort_menu.is_some() && shown(&rt, "compare-effort-menu"), "still open after a press at {spot:?}");
}

// useDismissOnOutsidePress(pickerOpen, ...) (Composer.tsx:839): the box's own picker goes the same way.
#[test]
fn a_press_outside_puts_the_ordinary_picker_away_too() {
    let (_dirs, _store, mut rt) = window();
    click(&mut rt, "model-chip");
    rt.update(|s, _| { s.models.insert("tm_codec".into(), vec![listed("codex", &["synthetic-model", "m2"])]); });
    settle(&mut rt);
    assert!(rt.state.model_menu.is_some());
    press_outside(&mut rt);
    assert!(rt.state.model_menu.is_none(), "a press outside puts the picker away");
}

// Composer.tsx:1565: Escape in the box stops a running turn only while neither the mode menu nor the picker is open. The
// comparison's own mode menu is that menu while models are picked (Composer.tsx:2507-2511).
#[test]
fn escape_in_the_box_leaves_a_running_turn_alone_while_the_comparisons_mode_menu_is_open() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    click(&mut rt, "mode-chip");
    assert!(shown(&rt, "comparison-mode-menu"));
    a_running_turn(&mut rt);
    assert!(rt.state.mode_menu, "a run that starts leaves the open menu open");
    rt.update(|s, tx| assert!(
        !crate::composer_wiring::composer_input_key(s, &KeyEvent::from(Key::Escape), tx),
        "the menu's Escape, not the run's"));
}

fn signed_out(id: &str) -> locust_core::agents::Found {
    locust_core::agents::Found {
        id: id.into(), display_name: id.into(), installed: true, version: None,
        auth: locust_core::agents::Auth::Unauthenticated, ready: false, status: locust_core::agents::Probe::AuthRequired,
        unsupported_note: None, through_cli: false, checking: false,
    }
}

fn ordinary_picker(rt: &mut Runtime<State>) {
    click(rt, "model-chip");
    rt.update(|s, _| {
        s.models.insert("tm_codec".into(), vec![listed("codex", &["synthetic-model", "m2"]), listed("opencode", &["o1", "o2"])]);
        s.settings_panel.agents = Some(vec![signed_out("opencode")]);
    });
    settle(rt);
    assert!(rt.state.model_menu.is_some());
}

// RoutePicker.tsx:550 `disabled={!row.selectable || ...}` and status.ts:241-246: an agent that is not signed in is
// listed and none of its rows can be pressed, in the message box's ordinary picker too; its Recent shortcut is the same
// row (status.ts:1230 copies it whole).
#[test]
fn a_signed_out_agents_rows_cannot_be_pressed_in_the_ordinary_picker() {
    let (_dirs, _store, mut rt) = window();
    ordinary_picker(&mut rt);
    // Each row is pressed where it is drawn inside the list, so a press that misses it cannot pass for one that was refused.
    let inside = |rt: &Runtime<State>, key: &str| {
        let (row, list) = (one(rt, key).rect, one(rt, "model-menu").rect);
        assert!(row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3], "{key} is in view: {row:?} {list:?}");
    };
    inside(&rt, "model-opencode-o2");
    assert!((one(&rt, "model-opencode-o2").opacity - 0.75).abs() < 0.01, "drawn as `:disabled` (shell.css:14250)");
    click(&mut rt, "model-opencode-o2");
    assert!(rt.state.model_menu.is_some(), "the press picks nothing and the picker stays");
    // Enough models that Recent is drawn (recent_routes.rs `shortcut_keys`): its shortcut is the same dead row.
    rt.update(|s, _| {
        s.models.insert("tm_codec".into(), vec![
            listed("codex", &["synthetic-model", "m2", "m3", "m4", "m5", "m6"]),
            listed("opencode", &["o1", "o2", "o3", "o4"]),
        ]);
        s.recent_route_keys = vec!["opencode:o1".into(), "codex:m2".into()];
    });
    settle(&mut rt);
    inside(&rt, "recent-model-opencode-o1");
    click(&mut rt, "recent-model-opencode-o1");
    assert!(rt.state.model_menu.is_some(), "the shortcut picks nothing either");
    assert!(rt.state.picks.values().all(|pick| pick.runtime.as_deref() != Some("opencode")));
    inside(&rt, "recent-model-codex-m2");
    click(&mut rt, "recent-model-codex-m2");
    assert!(rt.state.model_menu.is_none(), "a signed-in agent's row still picks");
    assert!(rt.state.picks.values().any(|pick| pick.model == "m2"));
}

// RoutePicker.tsx:421-430: the picker opens with its search focused, so a digit typed is a search. RoutePicker.tsx:456-471
// (menuDigit.ts): a digit no text field takes presses the nth row that can be pressed, counting from the top.
#[test]
fn the_ordinary_picker_opens_on_its_search_and_a_digit_presses_its_row() {
    let (_dirs, _store, mut rt) = window();
    ordinary_picker(&mut rt);
    assert!(one(&rt, "model-search").focused, "the search has the focus");
    rt.key(Key::Text("3".into()).into());
    settle(&mut rt);
    assert_eq!(rt.state.model_query.text, "3", "typed into the search");
    rt.update(|s, _| s.model_query.clear());
    // A press in the picker off its search, in the head's padding at its right end.
    let [x, y, w, _] = one(&rt, "model-picker").rect;
    rt.pointer_down(x + w - 4.0, y + 4.0);
    rt.pointer_up(x + w - 4.0, y + 4.0);
    settle(&mut rt);
    assert!(rt.state.model_menu.is_some(), "a press inside the picker leaves it open");
    assert!(!one(&rt, "model-search").focused, "and the search without the focus");
    rt.key(Key::Text("3".into()).into());
    settle(&mut rt);
    assert!(rt.state.model_menu.is_some(), "the third row is a signed-out agent's: nothing to press");
    rt.key(Key::Text("2".into()).into());
    settle(&mut rt);
    assert!(rt.state.model_menu.is_none(), "2 pressed the second row");
    assert!(rt.state.picks.values().any(|pick| pick.model == "m2"), "{:?}", rt.state.picks.values().map(|p| &p.model).collect::<Vec<_>>());
}

// RoutePicker.tsx:421-430: a compared model's picker is the same picker, and opens on its search too.
#[test]
fn a_compared_models_picker_opens_on_its_search() {
    let (_dirs, _store, mut rt) = window();
    compare_on(&mut rt);
    with_choices(&mut rt);
    click(&mut rt, "compare-pick-0");
    assert!(shown(&rt, "compare-model-picker"));
    assert!(one(&rt, "model-search").focused, "the search has the focus");
    rt.key(Key::Text("d".into()).into());
    settle(&mut rt);
    assert_eq!(rt.state.model_query.text, "d", "typing searches at once");
}

/// The page's words that are on their way out just after `change`. A page that is only covered keeps its place.
fn leaving_words(rt: &mut Runtime<State>, change: fn(&mut State)) -> Vec<String> {
    settle(rt);
    assert!(!rt.elements().iter().any(|e| e.exiting && e.text.is_some()), "nothing is leaving before");
    rt.update(move |s, _| change(s));
    rt.frame(0.016);
    rt.elements().into_iter().filter(|e| e.exiting && !e.path.contains("mode-menu")).filter_map(|e| e.text).collect()
}

// Seen in the window on 22 December: the page under the box faded out and slid in again each time a menu over the box
// opened, and again when it closed. Composer.tsx:822-839 only listens for the press; the page is not drawn anew.
#[test]
fn the_page_stays_where_it_is_as_a_menu_over_the_box_opens_and_closes() {
    let (_dirs, _store, mut rt) = window();
    let none: Vec<String> = Vec::new();
    for (page, words) in [(None, "Codec"), (Some(crate::pages::Page::Home), "Locust")] {
        if let Some(page) = page {
            rt.update(move |s, _| crate::pages::show(s, page));
        }
        settle(&mut rt);
        let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(shown.iter().any(|t| t.contains(words)), "{words} is on the page: {shown:?}");
        assert_eq!(leaving_words(&mut rt, |s| s.mode_menu = true), none, "{words}: the mode menu opens");
        assert_eq!(leaving_words(&mut rt, |s| s.mode_menu = false), none, "{words}: it closes");
    }
}

// ---- The box under a comparison on screen (App.tsx:11066-11068, :5127-5136; Composer.tsx `asking`) ---------------------

fn asked_twice(cmp: &Compare) -> Vec<usize> {
    cmp.slots.iter().map(|slot| slot.mission_ids.len()).collect()
}

/// The next turns go on in the columns' own conversations: the fake agent then takes a resumed one, and no new one.
fn answers_on(store: &Store, guard: native::hooks::Guard) -> native::hooks::Guard {
    drop(guard);
    native::hooks::install(store.clone(), fake("m1-app-server.py", "resume"))
}

fn placeholder_of(rt: &Runtime<State>) -> Option<String> {
    rt.accessibility_tree().nodes.iter().find(|(_, n)| n.author_id() == Some("composer"))
        .and_then(|(_, n)| n.placeholder().map(str::to_owned))
}

/// The real adapter writes its resumed thread id to the terminal event.
fn recorded_compare_session(store:&Store,mission:&str)->String {
    let ledger=locust_core::ledger::read_ledger(&store.write_path(mission).unwrap()).unwrap();
    assert!(!ledger.unreadable);
    ledger.records.iter().rev().find_map(|r|{
        let ev=&r["event"];
        (ev["type"].as_str()==Some("run.completed")).then(||ev["payload"]["runtimeThreadId"].as_str()).flatten()
    }).expect("the completed runtime event names its session").to_owned()
}

#[test]
fn the_message_box_under_a_comparison_asks_every_column_of_it() {
    let (_dirs, store, mut rt) = boxed_window();
    let hooks = stand_in(&store);
    compare_on(&mut rt);
    let first = sent(&mut rt, &store, "Synthetic prompt");
    pump(&mut rt, "both columns to answer", all_slots_answered);
    let sessions:Vec<String>=first.slots.iter().map(|col|recorded_compare_session(&store,&col.mission_ids[0])).collect();
    assert_ne!(sessions[0],sessions[1],"the fake runtime must give each initial column its own real session");
    assert!(shown(&rt, "compare-scroll") && shown(&rt, "composer-box"), "the comparison, and the box under it");
    let (page, bx) = (one(&rt, "compare-scroll").rect, one(&rt, "composer-box").rect);
    assert!(page[1] + page[3] <= bx[1], "one over the other: {page:?} {bx:?}");
    assert_eq!(placeholder_of(&rt).as_deref(), Some("Ask both…"));

    // The chips speak for the comparison, and are fixed (Composer.tsx:2497,2618).
    assert_eq!(one(&rt, "compare-mode-chip").label.as_deref(), Some("Chat mode: Compare"));
    assert_eq!(one(&rt, "mode-chip").label.as_deref(), Some("Mode: Ask"));
    for (chip, menu) in [("compare-mode-chip", "compare-mode-compare"), ("mode-chip", "comparison-mode-menu")] {
        click(&mut rt, chip);
        assert!(!shown(&rt, menu), "{chip} opens nothing");
    }
    assert!(!shown(&rt, "compare-slots"), "no chip per model to change");
    let names: Vec<String> = first.slots.iter().map(|slot| locust_core::compare::compare_route_name(&slot.route)).collect();
    assert_eq!(text_in(&rt, "model-chip"), [names.join(" vs ")]);

    let _hooks = answers_on(&store, hooks);
    type_and_send(&mut rt, "Synthetic follow-up");
    pump(&mut rt, "the columns to be asked", |s| !crate::compare_view::file_work_busy(s));
    let again = CompareStore::from_store(&store).unwrap().get(&first.compare_id).unwrap().unwrap();
    assert_eq!(asked_twice(&again), [2, 2], "each column got it, in its own conversation");
    assert_eq!(CompareStore::from_store(&store).unwrap().list().unwrap().len(), 1, "and no second comparison began");
    assert_eq!(rt.state.draft.text, "");
    assert_eq!(rt.state.composer_note, None);
    pump(&mut rt, "both columns to answer again", all_slots_answered);
    for (col,session) in again.slots.iter().zip(&sessions){
        let ledger=locust_core::ledger::read_ledger(&store.write_path(&col.mission_ids[1]).unwrap()).unwrap();
        assert_eq!(ledger.records[0]["metadata"]["continuesFrom"]["missionId"], col.mission_ids[0]);
        assert_eq!(ledger.records[0]["metadata"]["continuesFrom"]["runtimeThreadId"],session.as_str());
        assert_eq!(recorded_compare_session(&store,&col.mission_ids[1]),*session,
            "the follow-up resumed its own previous runtime session, not the other column's");
    }
}

#[test]
fn words_no_column_would_take_come_back_with_the_reason() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    let first = sent(&mut rt, &store, "Synthetic prompt");
    pump(&mut rt, "both columns to answer", all_slots_answered);
    CompareStore::from_store(&store).unwrap().remove(&first.compare_id).unwrap();
    type_and_send(&mut rt, "And why?");
    pump(&mut rt, "the refusal", |s| !crate::compare_view::file_work_busy(s));
    assert_eq!(rt.state.draft.text, "And why?", "nothing was lost");
    assert_eq!(rt.state.composer_note.as_deref(), Some("That comparison is no longer here."), "{}", first.compare_id);
}

fn kept_id(rt: &Runtime<State>) -> Option<String> {
    selected_conversation(&rt.state).and_then(|(_, conversation)| conversation.conversation_id.clone())
}

// App.tsx:5205-5239: Keep opens the conversation it became, on that column's model and in the mode the person had.
// App.tsx:5138: with the kept comparison opened again over it, the next message goes to that conversation.
#[test]
fn keeping_an_answer_opens_its_conversation_and_the_box_carries_it_on() {
    let (_dirs, store, mut rt) = window();
    let hooks = stand_in(&store);
    compare_on(&mut rt);
    let first = sent(&mut rt, &store, "Synthetic prompt");
    pump(&mut rt, "both columns to answer", all_slots_answered);
    let column = first.slots[1].mission_ids[0].clone();
    rt.update(|s, _| s.composer_mode = Some("ask".into()));
    click(&mut rt, "compare-keep-b");
    pump(&mut rt, "the kept conversation to open", |s| {
        crate::pages::is(s, crate::pages::Page::Conversation) && s.ledger.as_ref().is_some_and(|pane| !pane.loading)
    });
    assert_eq!(kept_id(&rt).as_deref(), Some(column.as_str()), "the column that was kept, not the first");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("ask"), "in the mode the person had");
    assert!(!shown(&rt, "compare-scroll"), "in the comparison's place");

    let id = first.compare_id.clone();
    rt.update(|s, _| crate::sidebar::open_comparison(s, &id));
    settle(&mut rt);
    assert!(shown(&rt, "compare-scroll") && shown(&rt, "composer-box"), "the kept comparison, and the box under it");
    assert_ne!(placeholder_of(&rt).as_deref(), Some("Ask both…"), "it no longer asks the columns");
    let _hooks = answers_on(&store, hooks);
    type_and_send(&mut rt, "Synthetic follow-up");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Conversation), "the message is in the conversation");
    assert_eq!(kept_id(&rt).as_deref(), Some(column.as_str()));
    let after = CompareStore::from_store(&store).unwrap().get(&id).unwrap().unwrap();
    assert_eq!(asked_twice(&after), [1, 1], "no column was asked");
}

// App.tsx:8399-8400: what is typed under a comparison stays with it.
#[test]
fn words_typed_under_a_comparison_wait_there_and_not_at_home() {
    let (_dirs, store, mut rt) = window();
    let _hooks = stand_in(&store);
    compare_on(&mut rt);
    let first = sent(&mut rt, &store, "Synthetic prompt");
    pump(&mut rt, "both columns to answer", all_slots_answered);
    click(&mut rt, "composer");
    rt.paste("Half a thought");
    rt.frame(0.016);
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "");
    rt.update(|s, _| crate::sidebar::open_comparison(s, &first.compare_id));
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "Half a thought");
}

// Job235 D rank49: Composer.tsx:2848–2864; shell.css:13389–13400,
// 18270–18276,18299–18307. This later rule removes the generic menu's
// max-height and overflow clip. The actual track paint must not be masked
// by the panel, not just a state bit saying it is open.
#[test]
fn job235_d_compared_effort_menu_keeps_244_point_card_and_visible_overflow() {
    let (_dirs,store,mut rt)=window();
    let _hooks=native::hooks::install(store,None);
    compare_on(&mut rt);with_levels(&mut rt);
    click(&mut rt,"compare-effort-0");
    let l=crate::look::controls::Look::new(true);
    let menu=one(&rt,"compare-effort-menu");let head=one(&rt,"effort-head");
    let ends=one(&rt,"effort-ends");let track=one(&rt,"effort-track");
    let near=|a:f32,b:f32|(a-b).abs()<0.2;
    assert!(near(menu.rect[2],244.0));
    assert_eq!((menu.border_width,menu.radius),(1.0,11.0));
    assert_eq!(menu.border,l.c("border-strong"));assert_eq!(menu.fill,l.c("bg-raised-2"));
    assert!(near(head.target[0]-menu.target[0],13.0));
    assert!(near(head.target[1]-menu.target[1],13.0));
    assert!(near(ends.target[1]-head.target[1]-head.target[3],8.0));
    assert!(near(track.target[1]-ends.target[1]-ends.target[3],4.0));
    assert_eq!(&track.target[2..],&[216.0,20.0],"the inline EffortSlider sets its own 216-point track");
    let [x,y,w,h]=menu.rect;
    let actual=rt.instances.iter().find(|i|i.params[1]==rune::render::KIND_RECT
        && i.rect.iter().zip(track.rect).all(|(a,b)|near(*a,b))
        && i.fill.iter().zip(l.c("effort-track").premul(1.0)).all(|(a,b)|(*a-b).abs()<0.004)).expect("painted track");
    assert!(actual.clip[0]<x-0.5&&actual.clip[1]<y-0.5&&actual.clip[2]>x+w+0.5&&actual.clip[3]>y+h+0.5,
        "the generic menu mask must not truncate the actual effort track paint: panel {:?}, clip {:?}",menu.rect,actual.clip);
    // A model with a footer and Fast control still mounts its whole own panel.
    click(&mut rt,"compare-effort-1");
    let menu=one(&rt,"compare-effort-menu");let fast=one(&rt,"effort-fast");
    assert!(fast.visible[3]>=fast.rect[3]-0.1);
    assert!(near(menu.target[1]+menu.target[3]-fast.target[1]-fast.target[3],13.0));
    let natural_height=menu.target[3];
    // 220 × .6 = 132: the generic right menu's cap would now be
    // shorter than this panel. The standalone later rule expressly omits it.
    assert!(natural_height>132.0,"the fixture must exercise the generic height cap: {natural_height}");
    rt.set_viewport((1100.0,220.0),1.0);settle(&mut rt);
    let short=one(&rt,"compare-effort-menu");
    assert!(near(short.target[3],natural_height),"the standalone menu retains its natural height on a short window: {:?}",short.target);
    assert!(rt.state.compare.active_id.is_none(),"a menu read starts nothing");
}

/// Composer.tsx:2808–2823, 2825–2845, 2870–2879: the comparison footer
/// controls are ordinary buttons, in reading order, not pointer-only seats.
fn keyboard_footer_button(key: &str, label: &str, menu: &str, activation: Key) {
    let (_dirs, store, mut rt) = boxed_window();
    let _hooks = native::hooks::install(store, None);
    compare_on(&mut rt);
    with_levels(&mut rt);
    assert_eq!(one(&rt, key).label.as_deref(), Some(label));
    for _ in 0..80 {
        if one(&rt, key).focused { break; }
        rt.key(Key::Tab.into());
        settle(&mut rt);
    }
    assert!(one(&rt, key).focused, "Tab never reached {key}");
    rt.key(activation.into());
    settle(&mut rt);
    assert!(shown(&rt, menu), "keyboard press did not open {menu}");
}

#[test]
fn job256_tab_opens_the_comparison_model() {
    keyboard_footer_button("compare-pick-0", "Model A: model-alpha", "compare-model-picker", Key::Enter);
}

#[test]
fn job256_tab_opens_the_comparison_effort() {
    keyboard_footer_button("compare-effort-0", "Effort for model A: Medium", "compare-effort-menu", Key::Enter);
}

#[test]
fn job256_tab_opens_the_add_model_picker() {
    keyboard_footer_button("compare-add-model", "Add a third model", "compare-model-picker", Key::Enter);
}
