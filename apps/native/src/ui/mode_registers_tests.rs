//! Electron `renderer/src/mode-says-one-thing.test.ts`, on the Rust surfaces: each surface that names a mode uses its
//! register from `locust_core::mode_facts`, so a teammate's card says read-only for Ask and Plan and whole machine for
//! Auto (modeLabel, Screens.tsx), the teammate form says the summary (modeSummary, NewTeammateDialog.tsx), and the
//! setup card names the mode as a control does (App.tsx). The idle sentence (modeSentence) is held by
//! `idle_teammate`'s own tests, the picker rows (consequence) by `thread_view`'s. The registers' cases are in
//! `core/src/mode_says_one_thing_tests.rs`.

use super::*;
use rune::{Env, Runtime};

fn text_in(rt: &Runtime<State>, key: &str) -> String {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn team() -> State {
    let mate = |id: &str, mode: Option<&str>| {
        let mut route = json!({"runtime": "codex", "model": "synthetic-model"});
        if let Some(mode) = mode {
            route["mode"] = json!(mode);
        }
        json!({"teammateId": id, "name": id, "role": "Engineer", "route": route})
    };
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.team = json!({"teammates": [
        mate("tm_ask", Some("ask")),
        mate("tm_plan", Some("plan")),
        mate("tm_auto", Some("auto")),
        mate("tm_edit", Some("accept-edits")),
        mate("tm_none", None),
    ]});
    s
}

/// The whole window on the Team page: App.tsx:11610-11624 (3f8b2e0b2) mounts New/Edit teammate at the shell, not in the pane.
fn draw(mut s: State) -> Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Team);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 2400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// case: says read-only for every mode that is read-only, on every surface
#[test]
fn a_teammates_card_says_read_only_for_ask_and_plan_and_whole_machine_for_auto() {
    let rt = draw(team());
    // Screens.tsx:776 provides the same mode facts; shell.css:26235–26243 capitalizes this tag.
    assert_eq!(text_in(&rt, "team-mode-tm_ask"), "Ask · Read-Only");
    assert_eq!(text_in(&rt, "team-mode-tm_plan"), "Plan · Read-Only");
    assert_eq!(text_in(&rt, "team-mode-tm_auto"), "Auto · Whole Machine");
    assert_eq!(text_in(&rt, "team-mode-tm_edit"), "Edit");
    assert_eq!(text_in(&rt, "team-mode-tm_none"), "Not Set Yet");
}

// case: names each mode the same way everywhere it is named
#[test]
fn the_teammate_form_says_the_summary_and_the_setup_card_names_the_mode_as_a_control_does() {
    for (id, said) in [
        ("tm_plan", "Plan · answers with the steps it would take, changes nothing"),
        ("tm_auto", "Auto · may edit anything on this machine"),
    ] {
        let mut s = team();
        edit(&mut s, Some(id));
        assert_eq!(text_in(&draw(s), "team-permissions"), said);
    }
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Engineer".into(),
        runtime: Some("codex".into()),
        model: Some("synthetic-model".into()),
        account: None,
        busy: false,
        runs_in: "approve-each".into(),
        folder: None,
    });
    crate::setup_card::open_for_teammate(&mut s, "tm_codec");
    // App.tsx:11617–11620 and routeName.ts:248–259,273–284 name even an unlisted model, rather than expose its id.
    let mut rt = Runtime::new(s, |s, _| crate::setup_card::view(s, &Palette::new(true)).unwrap(), (1200.0, 1000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(text_in(&rt, "setup-model"), "Model Codex CLI / Synthetic Model · Approve each action");
}
