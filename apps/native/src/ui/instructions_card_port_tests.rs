//! InstructionsCard.tsx in the real Rust thread, with a private team file and no engine launch.
use super::*;
use rune::{Color, Env, Runtime};

const WRITTEN: &str = "You are Ada. Answer in three bullet points at most.";
const OPENING: &str = "Interview me so you can write your own standing instructions.";
const PRIOR: &str = "Be brief.";

struct Scratch(std::path::PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn window(current: Option<&str>) -> (Scratch, Runtime<State>) {
    let root = std::env::temp_dir().join(format!(
        "locust-instructions-card-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()
    ));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut teammate = json!({"teammateId":"tm_ada","name":"Ada","role":"Research & Briefs"});
    if let Some(current) = current {
        teammate["instructions"] = json!(current);
    }
    store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[teammate]})).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    s.teammates = vec![Teammate {
        id: "tm_ada".into(), name: "Ada".into(), role: "Research & Briefs".into(), runtime: None, model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: None,
    }];
    s.selected = 0;
    s.home.home_open = false;
    s.conversations.entry("tm_ada".into()).or_default().turns = vec![
        ("You".into(), OPENING.into()),
        ("Ada".into(), format!("Thanks, that is enough.\n\n<locust-instructions>\n{WRITTEN}\n</locust-instructions>")),
    ];
    sync_state(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1280.0, 1200.0), Env::new(true, 1.0));
    frame(&mut rt);
    (Scratch(root), rt)
}

fn frame(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.update(move |_, tx| tx.scroll_into_view(key));
    frame(rt);
    let node = element(rt, key);
    let [x, y, w, h] = node.visible;
    assert!(w > 1.0 && h > 1.0, "{key} is clipped: {node:?}");
    // The middle of a partly clipped control is not necessarily inside its viewport.
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    let hit = rt.element_at(x, y).unwrap_or_else(|| panic!("{key} cannot be reached at {x},{y}"));
    assert!(hit.path() == node.path || hit.path().starts_with(&format!("{}/", node.path)),
        "{key} is covered by {} at {x},{y}", hit.path());
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(rt);
}

fn edit(rt: &mut Runtime<State>, words: &str) {
    click(rt, "instructions-card-input");
    assert!(element(rt, "instructions-card-input").focused, "the textarea did not receive focus");
    rt.key(Key::Command('a').into());
    frame(rt);
    rt.paste(words);
    frame(rt);
    assert_eq!(rt.state.instructions_card.draft.text, words, "the textarea did not take the edit");
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key}"))
}

fn said(rt: &Runtime<State>, needle: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|s| s.contains(needle)))
}

// case: draws the card under an interview’s answer, with the words to change and Save
#[test]
fn the_finished_interview_draws_the_editable_diagnostic_and_save() {
    let (_root, rt) = window(Some(PRIOR));
    let note = element(&rt, "instructions-card");
    assert_eq!(note.fill, Color::TRANSPARENT, "shell.css:10609–10619 does not paint a box");
    let icon = element(&rt, "instructions-card-icon");
    assert_eq!([icon.rect[2], icon.rect[3]], [12.0, 12.0], "InstructionsCard.tsx:41");
    assert_eq!(note.role, "group");
    assert!(said(&rt, "Ada wrote its own instructions from your answers."));
    assert!(said(&rt, "They take the place of the instructions Ada has now."));
    let input = element(&rt, "instructions-card-input");
    assert_eq!(input.text.as_deref(), Some(WRITTEN));
    assert!(!said(&rt, "<locust-instructions>"), "ThreadItems must strip the protocol tag");
    assert!(said(&rt, "Save as Ada’s instructions"));
}

// case: draws no card outside an interview, nor while the turn is still going
#[test]
fn the_interview_never_offers_a_running_or_already_saved_answer() {
    let (_root, mut rt) = window(Some(WRITTEN));
    assert!(rt.find("instructions-card-save").is_none());
    assert!(said(&rt, "Saved as Ada’s instructions."));
    rt.update(|s, _| s.conversations.get_mut("tm_ada").unwrap().turns[0].1 = "Summarize the folder".into());
    frame(&mut rt);
    assert!(rt.find("instructions-card").is_none() && rt.find("instructions-card-saved").is_none());
    rt.update(|s, _| {
        s.conversations.get_mut("tm_ada").unwrap().turns[0].1 = OPENING.into();
        s.flight = Some(Flight {
            teammate_id: "tm_ada".into(), conversation_id: None, header: None, after_tip: None, message: Some("next".into()),
        });
    });
    frame(&mut rt);
    assert!(rt.find("instructions-card").is_none() && rt.find("instructions-card-saved").is_none());
}

// case: refuses instructions that hold a key, before anything is saved
#[test]
fn save_refuses_a_key_before_a_write() {
    let (_root, mut rt) = window(Some(PRIOR));
    edit(&mut rt, &format!("Use the key sk-ant-{} for the API.", "abcdefghijklmnopqrstuvwxyz0123"));
    click(&mut rt, "instructions-card-save");
    let refusal = "They hold an Anthropic API key, and Ada’s model is given them on every turn, so they were not saved. Take it out first.";
    assert_eq!(rt.state.instructions_card.problem.as_deref(), Some(refusal), "Save did not report the refusal");
    assert!(said(&rt, refusal));
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(PRIOR));
    assert!(rt.find("instructions-card-saved").is_none());
}

/// shell.css:686–700,10597–10599,10821–10845; Electron does not have a geometry test.
#[test]
fn the_interview_field_and_save_are_the_shared_input_and_button_sizes() {
    let (_root, rt) = window(None);
    let l = controls::Look::new(true);
    let input = element(&rt, "instructions-card-input");
    assert!((120.0..=640.0).contains(&input.rect[2]));
    // The 6 rows in InstructionsCard.tsx:44 get shell.css:10838–10844's 18 line, 7+7 padding and 1+1 border.
    assert_eq!(input.rect[3], 124.0);
    assert_eq!(input.border_width, 1.0);
    assert_eq!((input.fill, input.border), (l.c("bg-raised"), l.c("border-card")));
    let save = element(&rt, "instructions-card-save");
    assert_eq!(save.rect[3], 30.0);
    assert_eq!(save.fill, l.c("bg-control"));
    assert_eq!(save.border, l.c("border-control"));
    assert!((save.rect[0] - input.rect[0]).abs() < 1.0);
}

/// InstructionsCard.tsx:48–56; no Electron test presses this control.
#[test]
fn blank_cannot_save_but_an_explicit_press_keeps_the_trimmed_edit() {
    let (_root, mut rt) = window(Some(PRIOR));
    edit(&mut rt, "   ");
    assert!(!element(&rt, "instructions-card-save").focusable);
    click(&mut rt, "instructions-card-save");
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(PRIOR));
    edit(&mut rt, "  Answer in two sentences.  ");
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(PRIOR));
    click(&mut rt, "instructions-card-save");
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some("Answer in two sentences."),
        "Save result: {:?}", rt.state.instructions_card.problem);
    assert!(said(&rt, "Saved as Ada’s instructions."));
    assert!(rt.find("instructions-card-input").is_none());
}

#[test]
fn job47_render_instructions_card() {
    let Some(dir) = std::env::var_os("JOB47_RENDER_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    // The source view is rendered against the 642px reference fixture, apart from conversation chrome.
    let reference_width = 642.0;
    let fixture = rune::tooling::AppSpec {
        scenes: &[("instructions", |s: &mut State| {
            s.appearance = Some(true);
            s.teammates = vec![Teammate {
                id: "tm_ada".into(), name: "Ada".into(), role: "Research & Briefs".into(), runtime: None, model: None,
                account: None, busy: false, runs_in: "ask".into(), folder: None,
            }];
            s.selected = 0;
            s.conversations.entry("tm_ada".into()).or_default().turns = vec![
                ("You".into(), OPENING.into()),
                ("Ada".into(), format!("<locust-instructions>{WRITTEN}</locust-instructions>")),
            ];
            sync_state(s);
        })],
        fonts: crate::look::FONTS,
        families: crate::look::families_for("geist"),
        ..rune::tooling::AppSpec::new("Instructions", (reference_width, 360.0), State::default, |s, _| {
            col().w_full().h_full().fill(crate::look::tokens(true).color("bg-app"))
                .child(card(s, &Palette::new(true)).expect("finished interview"))
        })
    };
    let args = vec![
        "--scene".to_owned(), "instructions".to_owned(), "--scale".to_owned(), "1".to_owned(),
        "--snap".to_owned(), dir.join("instructions-card.png").to_string_lossy().into_owned(),
        "--crop".to_owned(), "instructions-card".to_owned(),
    ];
    rune::tooling::headless(rune::App::new(fixture), rune::tooling::Args::parse_from(args));
}
