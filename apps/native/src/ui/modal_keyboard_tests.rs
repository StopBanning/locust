//! EVERY MODAL DIALOG HOLDS THE KEYBOARD (`renderer/src/every-modal-dialog-holds-the-keyboard.test.tsx`, design pass
//! 2026-10-19). A dialog drawn over the window takes focus in, keeps Tab inside, closes on Escape and gives the focus back
//! (Electron's `useModal`; here Rune's `.modal`). Driven in the whole window: real Tab, Shift-Tab and Escape presses.
use super::*;
use rune::{Env, Mods, Runtime};

fn window() -> Runtime<State> {
    let mut rt = Runtime::new(State::default(), crate::view, (1400.0, 900.0), Env::new(true, 1.0));
    // The window's own keys, as `main` hands them to the app.
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..8 {
        rt.frame(0.05);
    }
}

fn key(rt: &mut Runtime<State>, key: Key, shift: bool) {
    settle(rt);
    rt.key(KeyEvent { key, mods: Mods { shift, ..Default::default() } });
    settle(rt);
}

/// The focused element's key, or its path when it has none.
fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).map(|e| e.key.unwrap_or(e.path))
}

/// Whether the focused element sits inside the element keyed `within` (walking up its parents).
fn focus_inside(rt: &Runtime<State>, within: &str) -> bool {
    let all = rt.elements();
    let Some(mut at) = all.iter().position(|e| e.focused) else { return false };
    loop {
        if all[at].key.as_deref() == Some(within) {
            return true;
        }
        match all[at].parent {
            Some(up) => at = up,
            None => return false,
        }
    }
}

struct Dialog {
    /// The name its scrim carries (`dialog-scrim-<name>`), or the Tune card's own backdrop.
    within: &'static str,
    open: fn(&mut State),
    is_open: fn(&State) -> bool,
}

/// Every dialog the window draws over itself, one per `dialog_scrim("…")` in `view`, and the Tune card.
fn dialogs() -> Vec<Dialog> {
    vec![
        Dialog { within: "dialog-scrim-splash", open: |s| s.home.splash_open = true, is_open: |s| s.home.splash_open },
        Dialog { within: "dialog-scrim-usage", open: |s| s.usage_panel.open = true, is_open: |s| s.usage_panel.open },
        Dialog { within: "dialog-scrim-keyboard-sheet", open: |s| s.keyboard_sheet.open = true, is_open: |s| s.keyboard_sheet.open },
        Dialog { within: "dialog-scrim-team-card", open: |s| s.people_panel.share_card_open = true, is_open: |s| s.people_panel.share_card_open },
        // TeammateSetup.tsx:21–30 uses the same modal focus and Escape contract as the other dialogs.
        Dialog {
            within: "dialog-scrim-setup",
            open: |s| {
                s.teammates.push(Teammate {
                    id: "tm_modal_setup".into(), name: "Wren".into(), role: "Engineer".into(),
                    runtime: Some("codex".into()), model: None, account: None, busy: false,
                    runs_in: "local".into(), folder: None,
                });
                crate::setup_card::open_for_teammate(s, "tm_modal_setup");
            },
            is_open: |s| s.setup_card.is_some(),
        },
        Dialog { within: "dialog-scrim-save-record", open: |s| crate::save_record::open(s, "m1"), is_open: |s| s.save_record.open },
        Dialog { within: "dialog-scrim-import", open: |s| s.import_dialog.open = true, is_open: |s| s.import_dialog.open },
        Dialog { within: "dialog-scrim-scout-invite", open: |s| s.scout.invite_open = true, is_open: |s| s.scout.invite_open },
        Dialog { within: "dialog-scrim-feedback", open: |s| s.feedback_dialog.open = true, is_open: |s| s.feedback_dialog.open },
        Dialog { within: "dialog-scrim-group-settings", open: |s| s.group_settings.open = true, is_open: |s| s.group_settings.open },
        Dialog { within: "dialog-scrim-quit-guard", open: |s| s.quit_guard.open = true, is_open: |s| s.quit_guard.open },
        Dialog { within: "dialog-scrim-palette", open: |s| s.palette_open = true, is_open: |s| s.palette_open },
        Dialog {
            within: "tune-backdrop",
            open: |s| s.tune_card = Some(crate::tune_teammate::sample_card("claude")),
            is_open: |s| s.tune_card.is_some(),
        },
    ]
}

#[test]
fn main_window_a_modal_dialog_is_found_where_this_test_looks() {
    // case: is found where this test looks
    // Every dialog `view` draws over a scrim is in this test's list, so a new one cannot skip the keyboard checks below.
    let source = include_str!("../main.rs");
    let mut drawn: Vec<String> = source
        .split("dialog_scrim(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|name| !name.is_empty() && !name.contains('{'))
        .map(|name| format!("dialog-scrim-{name}"))
        .collect();
    // The command palette sits on its own scrim, held at the window's top (command_palette.rs `palette_scrim_for`).
    if source.contains("command_palette::palette_scrim_for(&p, s.reduced_motion.get()).child(command_palette(") {
        assert!(
            include_str!("command_palette.rs").contains(".key(\"dialog-scrim-palette\")"),
            "the palette's scrim key"
        );
        drawn.push("dialog-scrim-palette".into());
    }
    // WhatsNewSplash.tsx:94–106 puts the same modal contract inside its own scrim.
    if source.contains("app.child(home_panel::splash_layer(s, &p))") {
        assert!(include_str!("home_panel.rs").contains(".key(\"dialog-scrim-splash\")"), "the splash's scrim key");
        drawn.push("dialog-scrim-splash".into());
    }
    // TeammateSetup.tsx:25–26 owns a scrim below the titlebar, not the generic full window one.
    if source.contains("app.children(setup_card::layer(s, &p))") {
        assert!(include_str!("setup_card.rs").contains(".key(\"dialog-scrim-setup\")"), "the setup scrim key");
        drawn.push("dialog-scrim-setup".into());
    }
    let listed: Vec<&str> = dialogs().iter().map(|d| d.within).collect();
    assert!(drawn.len() >= 11, "the dialogs drawn over the window: {drawn:?}");
    for name in &drawn {
        assert!(listed.contains(&name.as_str()), "{name} is drawn over the window and is not checked here");
    }
    for wanted in ["dialog-scrim-team-card", "dialog-scrim-save-record", "dialog-scrim-splash", "dialog-scrim-setup"] {
        assert!(listed.contains(&wanted), "{wanted}");
    }
    // And each one, opened in the window, is there.
    for d in dialogs() {
        let mut rt = window();
        rt.update(|s, _| (d.open)(s));
        settle(&mut rt);
        assert!(rt.find(d.within).is_some(), "{} opens in the window", d.within);
    }
}

#[test]
fn main_window_every_dialog_over_it_closes_on_escape_and_keeps_tab_inside() {
    // case: closes on Escape and keeps Tab inside
    // Electron main: apps/desktop/src/renderer/src/every-modal-dialog-holds-the-keyboard.test.tsx:25–27.
    // case: %s closes on Escape and keeps Tab inside
    for d in dialogs() {
        let mut rt = window();
        rt.update(|s, _| (d.open)(s));
        settle(&mut rt);
        assert!((d.is_open)(&rt.state), "{} opened", d.within);
        let mut reached = Vec::new();
        for i in 0..14 {
            key(&mut rt, Key::Tab, i >= 10);
            assert!(focus_inside(&rt, d.within), "{}: Tab {i} walked out to {:?}", d.within, focused(&rt));
            reached.extend(focused(&rt));
        }
        assert!(!reached.is_empty(), "{}: Tab reaches something inside it", d.within);
        assert!((d.is_open)(&rt.state), "{}: Tab does not close it", d.within);
        key(&mut rt, Key::Escape, false);
        assert!(!(d.is_open)(&rt.state), "{}: Escape closes it", d.within);
        assert!(rt.find(d.within).is_none(), "{}: and it is gone from the window", d.within);
    }
}

#[test]
fn people_panel_share_your_team_gives_the_focus_back_to_the_button_that_opened_it() {
    let mut rt = window();
    rt.update(|s, _| {
        crate::people_panel::open(s);
        // Screens.tsx:922 shows Share team only when there is someone to share.
        s.people_panel.team = serde_json::json!({"schemaVersion": 1, "teammates": [
            {"teammateId": "tm_wren", "name": "Wren", "role": "Custom"}
        ]});
    });
    settle(&mut rt);
    // From the keyboard: Tab to the button, Space opens the card.
    let mut on_button = false;
    for _ in 0..120 {
        key(&mut rt, Key::Tab, false);
        if focused(&rt).as_deref() == Some("team-share") {
            on_button = true;
            break;
        }
    }
    assert!(on_button, "Tab reaches Share your team");
    key(&mut rt, Key::Text(" ".into()), false);
    assert!(rt.state.people_panel.share_card_open);
    key(&mut rt, Key::Tab, false);
    assert!(focus_inside(&rt, "dialog-scrim-team-card"), "focus goes in: {:?}", focused(&rt));
    key(&mut rt, Key::Escape, false);
    assert!(!rt.state.people_panel.share_card_open);
    assert_eq!(focused(&rt).as_deref(), Some("team-share"), "the focus is given back");
}

#[test]
fn tune_teammate_card_escape_does_what_cancel_does() {
    let mut rt = window();
    rt.update(|s, _| s.tune_card = Some(crate::tune_teammate::sample_card("claude")));
    settle(&mut rt);
    assert!(rt.find("tune-cancel").is_some());
    key(&mut rt, Key::Escape, false);
    assert!(rt.state.tune_card.is_none(), "Escape cancels the tune");
}

#[test]
fn save_record_dialog_save_the_record_has_an_x() {
    // case: Save the record has an x
    let mut rt = window();
    rt.update(|s, _| crate::save_record::open(s, "m1"));
    settle(&mut rt);
    let x = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("save-record-x")).expect("the x is drawn");
    assert_eq!(x.role, "button");
    assert_eq!(x.label.as_deref(), Some("Close"));
    assert!(x.focusable, "the keyboard reaches the x");
    // Tab walks to it, and Space on it closes the dialog.
    let mut on_x = false;
    for _ in 0..8 {
        key(&mut rt, Key::Tab, false);
        if focused(&rt).as_deref() == Some("save-record-x") {
            on_x = true;
            break;
        }
    }
    assert!(on_x, "Tab reaches the x");
    key(&mut rt, Key::Text(" ".into()), false);
    assert!(!rt.state.save_record.open, "the x closes it");
}

// case: starts below the title bar, which is a drag region
// Electron apps/desktop/src/main/a-dialog-fits-the-window.test.ts:29-32, on shell.css:10661-10672 `.lc-scrim`: every
// dialog's dim lies under the title bar in Standard and in Liquid glass, is `--lc-overlay-scrim`, and blurs the page
// behind it by `--lc-scrim-blur`.
#[test]
fn main_window_every_dialogs_dim_starts_below_the_title_bar_and_blurs_the_page() {
    use locust_core::workspace_settings::LookChoice;
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = css.split_once("\n.lc-scrim {").unwrap().1.split_once('}').unwrap().0;
    for declared in ["inset: var(--lc-titlebar-height) 0 0 0;", "background: var(--lc-overlay-scrim);",
        "  backdrop-filter: blur(var(--lc-scrim-blur));"] {
        assert!(rule.contains(declared), "{declared}");
    }
    for d in dialogs() {
        for (dark, look, bar) in [(true, LookChoice::Standard, 38.0), (false, LookChoice::Standard, 38.0), (true, LookChoice::Liquid, 50.0)] {
            let mut rt = window();
            rt.update(|s, _| {
                s.appearance = Some(dark);
                s.mac_glass = true;
                s.settings_panel.liquid_offered = true;
                s.settings_panel.look = look;
                (d.open)(s);
            });
            settle(&mut rt);
            let l = crate::look::controls::Look::new(dark);
            let scrim = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(d.within))
                .unwrap_or_else(|| panic!("{} opens", d.within));
            assert_eq!(scrim.rect, [0.0, bar, 1400.0, 900.0 - bar], "{} under the title bar, {look:?}", d.within);
            assert_eq!(scrim.fill, l.c("overlay-scrim"), "{} dark {dark}", d.within);
            let blur = rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR
                && i.rect.iter().zip(scrim.rect).all(|(px, pt)| (px / i.params[3] - pt).abs() <= 1.0))
                .unwrap_or_else(|| panic!("{} blurs the page behind it, {look:?}", d.within));
            assert!((blur.params[0] / blur.params[3] - l.t.px("scrim-blur")).abs() < 0.01, "{}", d.within);
        }
    }
}

/// A dialog's own box, its head and its foot, by the scrim it lies on. None for the two that are no `.lc-dialog`: the
/// command palette (`.lc-palette`, shell.css:13276-13285, which has no `max-height`) and the quit question, which
/// Electron asks in a box of the system's.
fn parts_of(within: &str) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    Some(match within {
        "dialog-scrim-splash" => ("whats-new-splash", "whats-new-head", Some("whats-new-foot")),
        "dialog-scrim-usage" => ("usage-dialog", "usage-head", Some("usage-foot")),
        "dialog-scrim-keyboard-sheet" => ("keyboard-sheet", "keyboard-head", None),
        "dialog-scrim-team-card" => ("team-card-frame", "dialog-head", Some("dialog-foot")),
        "dialog-scrim-setup" => ("setup-card", "setup-head", Some("setup-foot")),
        "dialog-scrim-save-record" => ("save-record-dialog", "dialog-head", Some("dialog-foot")),
        "dialog-scrim-import" => ("import-dialog", "dialog-head", Some("dialog-foot")),
        "dialog-scrim-scout-invite" => ("scout-invite-dialog", "dialog-head", Some("dialog-foot")),
        "dialog-scrim-feedback" => ("feedback-sheet", "dialog-head", Some("dialog-foot")),
        "dialog-scrim-group-settings" => ("group-settings-dialog", "dialog-head", Some("dialog-foot")),
        "team-dialog-scrim" => ("team-form", "team-dialog-head", Some("team-dialog-foot")),
        "dialog-scrim-routines" => ("routine-templates-dialog", "dialog-head", None),
        "tune-backdrop" => ("tune-modal", "tune-head", Some("tune-footer")),
        "dialog-scrim-palette" | "dialog-scrim-quit-guard" => return None,
        other => panic!("{other} says neither its parts nor that it is no `.lc-dialog`"),
    })
}

/// Every dialog of `dialogs`, and the two whose scrims are their pages' own.
fn dialogs_and_forms() -> Vec<Dialog> {
    let mut all = dialogs();
    all.push(Dialog {
        within: "team-dialog-scrim",
        open: |s| { crate::pages::show(s, crate::pages::Page::Team); crate::people_panel::edit(s, None); },
        is_open: |_| true,
    });
    all.push(Dialog {
        within: "dialog-scrim-routines",
        open: |s| {
            crate::pages::show(s, crate::pages::Page::Routines);
            s.routines.templates_open = true;
        },
        is_open: |s| s.routines.templates_open,
    });
    all
}

fn drawn(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"))
}

// case: is capped at the window height, as a column
// case: keeps its name and its buttons on screen, and scrolls what is between
// Electron apps/desktop/src/main/a-dialog-fits-the-window.test.ts:22-27,34-41, on `.lc-dialog`'s `max-height: calc(100% -
// var(--lc-space-8))` (shell.css:10708). The window is far shorter than the app lets it be, so that every dialog has
// more to say than fits.
#[test]
fn main_window_no_dialog_is_taller_than_the_window_and_its_head_and_foot_stay_on_screen() {
    const TALL: f32 = 240.0;
    let gap = crate::look::controls::Look::new(true).t.px("space-8") / 2.0;
    let (top, bottom) = (38.0 + gap, TALL - gap);
    for d in dialogs_and_forms() {
        let Some((dialog, head, foot)) = parts_of(d.within) else { continue };
        let mut rt = Runtime::new(State::default(), crate::view, (1120.0, TALL), Env::new(true, 1.0));
        settle(&mut rt);
        rt.update(|s, _| {
            (d.open)(s);
            s.scout.invite_message = Some("Scout could not be turned on. ".repeat(6));
        });
        settle(&mut rt);
        let at = drawn(&rt, dialog).rect;
        assert!(at[1] >= top - 0.5 && at[1] + at[3] <= bottom + 0.5, "{dialog} lies between {top} and {bottom}: {at:?}");
        for part in [Some(head), foot].into_iter().flatten() {
            let part_at = drawn(&rt, part);
            assert!(part_at.rect[3] > 20.0, "{dialog}: {part} keeps its size, {:?}", part_at.rect);
            // Rune cuts a clip on whole device pixels (`El::pixel_snap`), inward: a dialog centred on a half point loses
            // that half point at its edge, no more.
            assert!(part_at.visible.iter().zip(part_at.rect).all(|(seen, whole)| (seen - whole).abs() <= 0.5),
                "{dialog}: all of {part} shows, {:?} of {:?}", part_at.visible, part_at.rect);
            assert!(part_at.rect[1] >= at[1] - 0.5 && part_at.rect[1] + part_at.rect[3] <= at[1] + at[3] + 0.5,
                "{dialog}: {part} is inside it, {:?} in {at:?}", part_at.rect);
        }
    }
}

// The same rule on these two dialogs (SaveRecordDialog.tsx:50–76 now draws the shared frame): what does not fit is reached by scrolling, and the
// head and the buttons stay where they are.
#[test]
fn main_window_the_save_and_scout_dialogs_scroll_what_is_between() {
    for (within, body) in [("dialog-scrim-save-record", "dialog-body"), ("dialog-scrim-scout-invite", "dialog-body")] {
        let (_, head, foot) = parts_of(within).unwrap();
        let mut rt = Runtime::new(State::default(), crate::view, (1120.0, 240.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt.update(|s, _| {
            let d = dialogs().into_iter().find(|d| d.within == within).unwrap();
            (d.open)(s);
            s.save_record.said = Some("Saved nothing. ".repeat(12));
            s.scout.invite_message = Some("Scout could not be turned on. ".repeat(6));
        });
        settle(&mut rt);
        let words = |rt: &Runtime<State>| -> Vec<f32> {
            let path = drawn(rt, body).path;
            rt.elements().into_iter().filter(|e| e.path.starts_with(&format!("{path}/")) && e.text.is_some()).map(|e| e.rect[1]).collect()
        };
        let (before, held) = (words(&rt), [head, foot.unwrap()].map(|part| drawn(&rt, part).rect));
        let [x, y, w, h] = drawn(&rt, body).visible;
        rt.wheel(x + w / 2.0, y + h / 2.0, -40.0);
        settle(&mut rt);
        assert!(words(&rt)[0] < before[0] - 1.0, "{body} scrolls: {before:?} then {:?}", words(&rt));
        assert_eq!([head, foot.unwrap()].map(|part| drawn(&rt, part).rect), held, "{within}: its head and buttons stay");
    }
}

/// Opens `d` in a window that has been on screen a while, and runs the frame that mounts it.
fn just_opened(d: &Dialog, reduced: bool) -> Runtime<State> {
    let mut rt = window();
    rt.set_system_reduced_motion(reduced);
    settle(&mut rt);
    rt.update(|s, _| (d.open)(s));
    rt.frame(0.0);
    rt
}

// Electron shell.css:10670-10682,10716: the dim fades in over 160 ms and the dialog over it rises 8 points and grows from
// .98 over 220 ms, both on `--lc-ease-out`, once; React then takes both away at once. What is in the dialog moves with it.
#[test]
fn main_window_every_dialog_rises_in_over_its_fading_dim_and_leaves_at_once() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    for declared in ["animation: lcScrimIn 160ms var(--lc-ease-out);", "animation: lcDialogIn 220ms var(--lc-ease-out);",
        "from { opacity: 0; transform: translateY(8px) scale(0.98); }"] {
        assert!(css.contains(declared), "{declared}");
    }
    let ease = crate::look::motion::COMMAND_PALETTE_HEIGHT_EASE;
    for d in dialogs_and_forms() {
        let Some((dialog, head, _)) = parts_of(d.within) else { continue };
        let mut rt = just_opened(&d, false);
        let (dim, card) = (drawn(&rt, d.within), drawn(&rt, dialog));
        assert!(dim.opacity < 0.002, "{dialog}: the dim starts clear, {}", dim.opacity);
        assert!((card.scale - 0.98).abs() < 0.002, "{dialog} starts at .98, {}", card.scale);
        // Scaled about its middle, so its middle is what the 8 points show in.
        let middle = |r: [f32; 4]| r[1] + r[3] / 2.0;
        assert!((middle(card.rect) - middle(card.target) - 8.0).abs() < 0.5, "{dialog} starts 8 points low: {:?} for {:?}", card.rect, card.target);
        rt.frame(0.08);
        let (dim, card) = (drawn(&rt, d.within), drawn(&rt, dialog));
        assert!((dim.opacity - ease.eval(0.08 / 0.16)).abs() < 0.04, "{dialog}: its dim at 80 ms, {}", dim.opacity);
        assert!((card.opacity / dim.opacity - ease.eval(0.08 / 0.22)).abs() < 0.04, "{dialog} at 80 ms, {}", card.opacity / dim.opacity);
        assert!((drawn(&rt, head).opacity - card.opacity).abs() < 0.004, "{dialog}: its head does not fade a second time");
        settle(&mut rt);
        let card = drawn(&rt, dialog);
        assert!((card.scale - 1.0).abs() < 0.001 && (card.opacity - 1.0).abs() < 0.001, "{dialog} settles: {} and {}", card.scale, card.opacity);
        let mut still = just_opened(&d, true);
        settle(&mut still);
        for (a, b) in card.rect.iter().zip(drawn(&still, dialog).rect) {
            assert!((a - b).abs() < 0.05, "{dialog} ends where Reduce Motion has it: {:?}", card.rect);
        }
    }
    for d in dialogs() {
        let Some((dialog, ..)) = parts_of(d.within) else { continue };
        let mut rt = just_opened(&d, false);
        settle(&mut rt);
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(0.0);
        assert!(!(d.is_open)(&rt.state), "{dialog}: Escape closes it");
        assert!(rt.presented(dialog).is_none() && rt.presented(d.within).is_none(), "{dialog} and its dim are gone at once");
    }
}

// Electron shell.css:10684-10691: "With Reduce Motion on, a dialog, the palette and the dim behind them are simply there",
// and nothing in the dialog plays an entrance of its own in their place.
#[test]
fn main_window_with_reduce_motion_every_dialog_is_simply_there() {
    for d in dialogs_and_forms() {
        let Some((dialog, ..)) = parts_of(d.within) else { continue };
        let mut rt = just_opened(&d, true);
        assert!((drawn(&rt, d.within).opacity - 1.0).abs() < 0.001, "{dialog}: its dim");
        let card = drawn(&rt, dialog);
        assert!((card.scale - 1.0).abs() < 0.001 && (card.opacity - 1.0).abs() < 0.001, "{dialog}: {} and {}", card.scale, card.opacity);
        let inside = |rt: &Runtime<State>| -> std::collections::HashMap<String, f32> {
            let at = format!("{}/", drawn(rt, dialog).path);
            rt.elements().into_iter().filter(|e| !e.exiting && e.path.starts_with(&at)).map(|e| (e.path, e.opacity)).collect()
        };
        let first = inside(&rt);
        settle(&mut rt);
        let settled = inside(&rt);
        assert!(first.len() > 3, "{dialog} has something in it");
        for (path, opacity) in &first {
            if let Some(end) = settled.get(path) {
                assert!((opacity - end).abs() < 0.01, "{path} is there on the first frame: {opacity}, then {end}");
            }
        }
    }
}
