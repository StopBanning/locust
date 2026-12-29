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

fn window(current: Option<&str>) -> (Scratch, Box<Runtime<State>>) {
    window_with(current, crate::view)
}

fn window_with(current: Option<&str>, view: fn(&State, &mut Cx<State>) -> El) -> (Scratch, Box<Runtime<State>>) {
    window_with_editor(current, view, true)
}

fn window_with_editor(
    current: Option<&str>, view: fn(&State, &mut Cx<State>) -> El, prime_editor: bool,
) -> (Scratch, Box<Runtime<State>>) {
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
    // Thread receives a landed teammate prop (Thread.tsx:1872–1878).
    // The old disk assertions below still read the actual file.
    s.people_panel.team = people::team(&store).unwrap();
    s.data = Some(store);
    s.teammates = vec![Teammate {
        id: "tm_ada".into(), name: "Ada".into(), role: "Research & Briefs".into(), runtime: None, model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: None,
    }];
    s.selected = 0;
    if crate::pages::is(&s, crate::pages::Page::Home) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.conversations.entry("tm_ada".into()).or_default().turns = vec![
        ("You".into(), OPENING.into()),
        ("Ada".into(), format!("Thanks, that is enough.\n\n<locust-instructions>\n{WRITTEN}\n</locust-instructions>")),
    ];
    if prime_editor { sync_state(&mut s); }
    let mut rt = Box::new(Runtime::new(s, view, (1280.0, 1200.0), Env::new(true, 1.0)));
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

// case: InstructionsCard.tsx:42–45; shell.css:10597,10838–10844: a fresh editor's grip
// changes height only, snaps to the drag without a tween, and stops when released.
#[test]
fn the_interview_grip_resizes_before_the_first_edit_and_stops_after_release() {
    let (_root, mut rt) = window_with_editor(None, |s, _| {
        col().w_full().h_full().child(card(s, &Palette::new(true)).expect("finished interview"))
    }, false);
    let input_height = |r: &Runtime<State>| element(r, "instructions-card-input").rect[3];
    assert_eq!(input_height(&rt), 124.0);
    let (x, y) = rt.find("instructions-card-resize").expect("the fresh textarea has a grip");
    rt.pointer_down(x, y);
    rt.frame(0.0);
    rt.pointer_move(x - 25.0, y + 32.0);
    rt.frame(0.0);
    assert_eq!(input_height(&rt), 156.0, "the textarea follows the pointer, without layout easing");
    rt.pointer_move(x - 20.0, y - 110.0);
    rt.frame(0.0);
    assert_eq!(input_height(&rt), 34.0, "the later .lc-input:where(textarea) minimum wins");
    rt.pointer_up(x - 20.0, y - 110.0);
    frame(&mut rt);
    assert!(!rt.frame(0.05), "the released grip requests no animation frame");
    assert!(!rt.has_pending_input());
    assert_eq!(input_height(&rt), 34.0);
    assert_eq!(rt.state.instructions_card.draft.text, WRITTEN);
    assert!(!rt.state.instructions_card.saved);
}

// case: InstructionsCard.tsx:44 and Thread.tsx:1872–1878: textarea layout belongs to the mounted offer.
#[test]
fn the_interview_grip_does_not_resize_the_replacement_offer() {
    let (_root, mut rt) = window_with_editor(None, |s, _| {
        col().w_full().h_full().child(card(s, &Palette::new(true)).expect("finished interview"))
    }, false);
    let (x, y) = rt.find("instructions-card-resize").expect("textarea grip");
    rt.pointer_down(x, y);
    rt.frame(0.0);
    rt.update(|s, _| {
        s.conversations.get_mut("tm_ada").unwrap().conversation_id = Some("a-second-interview".into());
    });
    rt.pointer_move(x, y + 55.0);
    rt.pointer_up(x, y + 55.0);
    frame(&mut rt);
    assert_eq!(element(&rt, "instructions-card-input").rect[3], 124.0);
    assert_eq!(rt.state.instructions_card.draft.text, WRITTEN);
    assert!(rt.find("instructions-card-resize").is_some());
}

// case: InstructionsCard.tsx:31–43: once saved the card is the saved note, with no textarea left to resize, so a
// drag still under way when Save lands changes nothing.
#[test]
fn a_drag_still_going_when_the_instructions_save_never_resizes_the_saved_card() {
    let (_root, mut rt) = window_with_editor(None, |s, _| {
        col().w_full().h_full().child(card(s, &Palette::new(true)).expect("finished interview"))
    }, false);
    let (x, y) = rt.find("instructions-card-resize").expect("textarea grip");
    rt.pointer_down(x, y);
    rt.frame(0.0);
    rt.update(|s, _| s.instructions_card.saved = true);
    rt.pointer_move(x, y + 55.0);
    rt.frame(0.0);
    rt.pointer_up(x, y + 55.0);
    frame(&mut rt);
    assert!(rt.find("instructions-card-saved").is_some(), "the saved note");
    rt.update(|s, _| s.instructions_card.saved = false);
    frame(&mut rt);
    assert_eq!(element(&rt, "instructions-card-input").rect[3], 124.0, "the drag after Save did not land");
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

/// CSS-only: .lc-diagnostic and .lc-editcheck__body (shell.css:10572–10577,10609–10617);
/// .lc-input:focus-visible (shell.css:10846–10861).
#[test]
fn instructions_keep_the_note_gaps_and_soft_textarea_focus() {
    let (_root, mut rt) = window(None);
    let l = controls::Look::new(true);
    let note = element(&rt, "instructions-card");
    let icon = element(&rt, "instructions-card-icon");
    let body = element(&rt, "instructions-card-body");
    let intro = element(&rt, "instructions-card-intro");
    let input = element(&rt, "instructions-card-input");
    let near = |actual: f32, expected: f32| assert!((actual - expected).abs() < 0.1, "{actual} != {expected}");
    near(icon.rect[0] - note.rect[0], 2.0 + l.t.px("space-4"));
    near(body.rect[0] - (icon.rect[0] + icon.rect[2]), l.t.px("space-4"));
    near(input.rect[1] - (intro.rect[1] + intro.rect[3]), l.t.px("space-3"));
    assert_eq!(intro.text_color, Some(l.c("text-muted")));
    click(&mut rt, "instructions-card-input");
    let focused = element(&rt, "instructions-card-input");
    assert!(focused.focused);
    assert_eq!(focused.border, l.c("focus-edge"));
}

/// Reveal the still-painted Save before starting a press; subsequent state edits do not redraw it.
fn painted_save_target(rt: &mut Runtime<State>) -> (f32, f32) {
    let key = "instructions-card-save";
    rt.update(move |_, tx| tx.scroll_into_view(key));
    frame(rt);
    let node = element(rt, key);
    let [x, y, w, h] = node.visible;
    assert!(w > 1.0 && h > 1.0, "{key} is clipped: {node:?}");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    let hit = rt.element_at(x, y).expect("Save is reachable");
    assert!(hit.path() == node.path || hit.path().starts_with(&format!("{}/", node.path)));
    (x, y)
}

/// An old painted control can still receive the release after an interview switches, even for the same teammate.
#[test]
fn the_painted_save_cannot_save_another_interview_of_the_same_teammate() {
    let (_root, mut rt) = window(Some(PRIOR));
    edit(&mut rt, "This is the first interview's draft.");
    let (x, y) = painted_save_target(&mut rt);
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        // Exactly the same model words, but in another conversation that now owns the thread.
        s.conversations.get_mut("tm_ada").unwrap().conversation_id = Some("m_other_interview".into());
    });
    // No frame between the change and the click: it is the still-painted Save.
    rt.pointer_up(x, y);
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(PRIOR));
    frame(&mut rt);
    assert_eq!(element(&rt, "instructions-card-input").text.as_deref(), Some(WRITTEN));
}

/// Looking at another interview and coming back does not cost the words changed in the first.
#[test]
fn an_unsaved_edit_is_still_there_after_another_interview_was_opened() {
    let (_root, mut rt) = window(Some(PRIOR));
    edit(&mut rt, "Two bullet points, and no jokes.");
    let show = |rt: &mut Runtime<State>, id: Option<&str>| {
        let id = id.map(str::to_owned);
        rt.update(move |s, _| s.conversations.get_mut("tm_ada").unwrap().conversation_id = id);
        rt.update(|s, _| sync_state(s));
        frame(rt);
    };
    show(&mut rt, Some("m_other_interview"));
    assert_eq!(element(&rt, "instructions-card-input").text.as_deref(), Some(WRITTEN), "the other one's own words");
    show(&mut rt, None);
    assert_eq!(rt.state.instructions_card.draft.text, "Two bullet points, and no jokes.");
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(PRIOR), "and nothing was saved");
}

/// Saving edited instructions acknowledges this offer, not the original
/// model prose nor another interview from the same teammate.
#[test]
fn job257_f4307_an_edited_saved_interview_stays_saved_when_reopened() {
    let (_root, mut rt) = window(Some(PRIOR));
    let changed = "Two bullet points, and no jokes.";
    edit(&mut rt, changed);
    click(&mut rt, "instructions-card-save");
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(changed));
    assert!(said(&rt, "Saved as Ada’s instructions."));
    let show = |rt: &mut Runtime<State>, id: Option<&str>| {
        let id = id.map(str::to_owned);
        rt.update(move |s, _| s.conversations.get_mut("tm_ada").unwrap().conversation_id = id);
        rt.update(|s, _| sync_state(s));
        frame(rt);
    };
    show(&mut rt, Some("m_other_interview"));
    assert_eq!(element(&rt, "instructions-card-input").text.as_deref(), Some(WRITTEN),
        "another interview has not been saved, even if its original offer is identical");
    show(&mut rt, None);
    assert!(said(&rt, "Saved as Ada’s instructions."), "the edited receipt still belongs to this offer");
    assert!(rt.find("instructions-card-save").is_none(), "do not offer the unedited model text again");
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(changed));

    // A later deliberate Settings edit changes the current instructions.
    // The old receipt must not claim that the teammate still follows them.
    show(&mut rt, Some("m_other_interview"));
    rt.update(|s, _| {
        let store = s.data.as_ref().unwrap();
        let mut row = people::team(store).unwrap()["teammates"][0].clone();
        row["instructions"] = json!("Changed later in Settings.");
        people::save_teammate(store, row).unwrap();
        s.people_panel.team_revision = s.people_panel.team_revision.wrapping_add(1);
        s.people_panel.team = people::team(store).unwrap();
    });
    show(&mut rt, None);
    assert!(rt.find("instructions-card-save").is_some(), "the old edited receipt is no longer the current instructions");
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some("Changed later in Settings."));
}

/// A full box takes no more, wherever the caret is: its own last words stay.
#[test]
fn typing_in_a_full_box_takes_nothing_from_its_end() {
    let (_root, mut rt) = window(None);
    let full = format!("{}END", "a".repeat(MAX_TEAMMATE_INSTRUCTIONS - 3));
    edit(&mut rt, &full);
    rt.update(|s, _| {
        s.instructions_card.draft.set_caret(0);
        s.instructions_card.draft.insert("x");
    });
    assert_eq!(rt.state.instructions_card.draft.text, full);
    rt.paste("more");
    frame(&mut rt);
    assert_eq!(rt.state.instructions_card.draft.text, full);
}

/// An already dispatched Save cannot write again while its replacement receipt is still unpainted.
#[test]
fn a_second_still_painted_save_does_not_undo_a_later_settings_write() {
    let (_root, mut rt) = window_with(Some(PRIOR), |s, cx| {
        col().w_full().h_full().child(crate::view(s, cx)).child(
            el().absolute(1080.0, 60.0).size(80.0, 24.0).raise().key("test-settings-writer")
                .on_press(|s: &mut State| {
                    assert_eq!(current_teammate_instructions(s, "tm_ada").as_deref(), Some("Answer only in English."));
                    let store = s.data.as_ref().unwrap();
                    let mut row = people::team(store).unwrap()["teammates"][0].clone();
                    row["instructions"] = json!("Change made in Settings.");
                    people::save_teammate(store, row).unwrap();
                }),
        )
    });
    edit(&mut rt, "Answer only in English.");
    let save = painted_save_target(&mut rt);
    let writer = rt.find("test-settings-writer").expect("separate fixture write");
    // All three presses are dispatched in order from the same painted tree.
    for (x, y) in [save, writer, save] {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    frame(&mut rt);
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some("Change made in Settings."));
    assert!(rt.state.instructions_card.saved);
}

#[test]
fn a_key_is_refused_even_without_a_writable_team_store() {
    let (_root, mut rt) = window(Some(PRIOR));
    edit(&mut rt, &format!("Use the key sk-ant-{} for the API.", "abcdefghijklmnopqrstuvwxyz0123"));
    let (x, y) = painted_save_target(&mut rt);
    let store = rt.state.data.take();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(&mut rt);
    assert_eq!(rt.state.instructions_card.problem.as_deref(),
        Some("They hold an Anthropic API key, and Ada’s model is given them on every turn, so they were not saved. Take it out first."));
    rt.state.data = store;
    assert_eq!(current_teammate_instructions(&rt.state, "tm_ada").as_deref(), Some(PRIOR));
}

// case: InstructionsCard.tsx:29–36 and shell.css:10609–10617,19031–19033: a saved
// answer is a muted standing note with the check, and its long sentence uses pretty wrapping.
#[test]
fn job175_the_saved_interview_note_keeps_electrons_status_and_pretty_wrapping() {
    // Two whole windows built and drawn in one debug test need more than a test thread's 2 MB on a Mac (it overflowed
    // there, not on Linux); the app draws on its main thread, which has 8 MB, so the test gets the same.
    std::thread::Builder::new().stack_size(8 << 20)
        .spawn(the_saved_interview_note_keeps_electrons_status_and_pretty_wrapping).unwrap().join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn the_saved_interview_note_keeps_electrons_status_and_pretty_wrapping() {
    const WORDS: &str = "Saved as Ada’s instructions. Ada follows them from its next turn; change them any time in Ada’s settings.";
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    const TSX: &str = include_str!("../../../desktop/src/renderer/src/components/InstructionsCard.tsx");
    let diagnostic = CSS.split_once(".lc-diagnostic {").unwrap().1.split('}').next().unwrap();
    let check = TSX.split_once("if (saved) {").unwrap().1.split("return (").nth(1).unwrap().split("</div>").next().unwrap();
    assert!(check.contains("role=\"status\"") && check.contains("name=\"check\" size={12}"));
    assert!(diagnostic.contains("text-wrap: pretty;") && diagnostic.contains("border-left: 2px solid var(--lc-border-card)"));

    fn words<S: 'static>(rt: &Runtime<S>) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(WORDS)).expect("saved note is mounted")
    }
    fn painted_lines<S: 'static>(rt: &Runtime<S>, [x, y, w, h]: [f32; 4]) -> Vec<usize> {
        let line = type_::BODY.line_px();
        let mut counts = vec![0; (h / line).round() as usize];
        for glyph in rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
            && i.rect[0] >= x - 1.0 && i.rect[0] < x + w && i.rect[1] >= y && i.rect[1] < y + h)
        {
            if let Some(count) = counts.get_mut(((glyph.rect[1] - y) / line).floor() as usize) { *count += 1; }
        }
        while counts.last() == Some(&0) { counts.pop(); }
        counts
    }
    let (_root, mut fixture) = window(Some(WRITTEN));
    let state = std::mem::take(&mut fixture.state);
    drop(fixture);
    let fonts = || rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut actual = Runtime::with_text(state, crate::view, (1280.0, 1200.0), Env::new(true, 1.0), fonts());
    frame(&mut actual);
    let saved = element(&actual, "instructions-card-saved");
    assert_eq!(saved.role, "status");
    assert_eq!(saved.fill, Color::TRANSPARENT);
    assert_eq!(element(&actual, "instructions-card-icon").rect[2..], [12.0, 12.0]);
    assert_eq!(words(&actual).text_color, Some(controls::Look::new(true).c("text-muted")));
    assert!(actual.find("instructions-card-input").is_none());
    let oracle = |pretty| Runtime::with_text(pretty, |&pretty, _| {
        let label = text(WORDS).font(type_::BODY).w_full().wrap();
        if pretty { label.pretty_lines() } else { label }
    }, (400.0, 240.0), Env::new(true, 1.0), fonts());
    let mut pretty = oracle(true);
    let mut plain = oracle(false);
    let mut witnessed = 0;
    for width in (520..=1100).step_by(2) {
        actual.set_viewport((width as f32, 1200.0), 1.0);
        actual.frame(0.0);
        let bounds = words(&actual).rect;
        let card = element(&actual, "instructions-card-saved").rect;
        let available = card[0] + card[2] - bounds[0];
        pretty.set_viewport((available, 240.0), 1.0);
        plain.set_viewport((available, 240.0), 1.0);
        pretty.frame(0.0);
        plain.frame(0.0);
        let want = painted_lines(&pretty, words(&pretty).rect);
        let greedy = painted_lines(&plain, words(&plain).rect);
        if want != greedy && !want.is_empty() && want.iter().all(|count| *count > 0) {
            assert_eq!(painted_lines(&actual, bounds), want, "the real thread's saved note at {width}px");
            witnessed += 1;
            if witnessed == 3 { break; }
        }
    }
    assert!(witnessed > 0, "exercise a width at which pretty wrapping changes the saved line");
}


// Thread.tsx:1872–1878, InstructionsCard.tsx:27–50: current instructions
// are a prop from the last roster answer, not a read during rendering.
#[test]
fn job216_interview_keeps_its_landed_instructions_while_the_profile_is_unknown() {
    let (_root, rt) = window(Some(PRIOR));
    let mut rt = rt;
    assert!(said(&rt, "They take the place of the instructions Ada has now."));
    let store = rt.state.data.as_ref().unwrap().clone();
    std::fs::write(store.root().join("teammates.json"), b"{not a profile").unwrap();
    rt.invalidate();
    frame(&mut rt);
    assert!(said(&rt, "They take the place of the instructions Ada has now."),
        "a redraw cannot erase the last landed instructions");
    assert_eq!(element(&rt, "instructions-card-input").text.as_deref(), Some(WRITTEN));
    rt.update(|s, _| { s.people_panel.team["teammates"][0].as_object_mut().unwrap().remove("instructions"); });
    frame(&mut rt);
    assert!(!said(&rt, "They take the place of the instructions Ada has now."),
        "a real new roster answer may say that there are no prior instructions");
}

#[test]
fn job216_a_cold_interview_does_not_claim_an_unknown_profile_has_no_instructions() {
    let (_root, rt) = window(Some(PRIOR));
    let mut rt = rt;
    let last = rt.state.people_panel.team.clone();
    rt.update(|s,_| {
        s.instructions_card = Default::default();
        s.people_panel.team = serde_json::Value::Null;
    });
    frame(&mut rt);
    assert!(rt.find("instructions-card-save").is_none(), "no teammate prop yet");
    rt.update(move |s,_| s.people_panel.team = last.clone());
    frame(&mut rt);
    assert!(rt.find("instructions-card-save").is_some());
    assert!(said(&rt, "They take the place of the instructions Ada has now."));
}

// App.tsx:3915–3938: the roster reply owns the profile that the thread
// renders. A file changing after that worker read is not a second read.
#[test]
fn job216_roster_receipt_lands_the_profile_read_on_its_worker() {
    let (_root, rt) = window(Some(PRIOR));
    let mut rt = rt;
    rt.state.engine = Some(Kind::Native);
    rt.state.browser.initialized = true;
    let store = rt.state.data.as_ref().unwrap().clone();
    let mut newer = rt.state.people_panel.team.clone();
    newer["teammates"][0]["hue"] = json!("blue");
    newer["teammates"][0]["createdAt"] = json!("2026-11-01T00:00:00Z");
    newer["teammates"][0]["instructions"] = json!("The roster worker read this.");
    store.save_json("teammates.json", &newer).unwrap();
    let (entered, entry) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let (wake, woke) = std::sync::mpsc::channel();
    rt.state.team.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    rt.state.team_read_hold = Some(Box::new(move || {
        entered.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    rt.update(|s,_| crate::load_team_for(s, Some(Kind::Native)));
    entry.recv_timeout(Duration::from_secs(30)).expect("the roster worker read its profile");
    std::fs::write(store.root().join("teammates.json"), b"{not a profile").unwrap();
    frame(&mut rt);
    assert!(said(&rt, "They take the place of the instructions Ada has now."));
    // Keys remain live during the held request.
    edit(&mut rt, "My editor still works.");
    release.send(()).unwrap();
    if rt.state.team.is_pending() {
        woke.recv_timeout(Duration::from_secs(30)).expect("the roster answer wakes the window");
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update_if(|s,_| crate::poll_team(s));
        frame(&mut rt);
        if rt.state.people_panel.team["teammates"][0]["instructions"] == "The roster worker read this." { break; }
        assert!(std::time::Instant::now() < deadline, "the worker's roster profile did not land");
        std::thread::yield_now();
    }
    assert_eq!(element(&rt, "instructions-card-input").text.as_deref(), Some("My editor still works."));
}


#[test]
fn job216_an_unread_profile_in_a_roster_reply_does_not_replace_the_last_one() {
    let (_root, rt) = window(Some(PRIOR));
    let mut rt = rt;
    let store = rt.state.data.as_ref().unwrap().clone();
    let mut other = rt.state.people_panel.team.clone();
    other["teammates"][0]["instructions"] = json!("An unasked later disk write.");
    store.save_json("teammates.json", &other).unwrap();
    rt.state.engine = Some(Kind::Door);
    let roster = rt.state.teammates.clone();
    // A door can return teammate rows without the Native profile it could
    // not read. This is the actual Latest receipt handling, not a new reader.
    rt.state.team.request(roster, |roster| Ok((Kind::Door, roster, None)));
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.team.is_pending() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    rt.update_if(|s,_| crate::poll_team(s));
    frame(&mut rt);
    assert_eq!(rt.state.people_panel.team["teammates"][0]["instructions"], PRIOR);
    assert!(said(&rt, "They take the place of the instructions Ada has now."));
}

#[test]
fn job216_the_interview_initial_saved_state_uses_the_landed_teammate_prop() {
    let (_root, mut rt) = window(Some(WRITTEN));
    let store = rt.state.data.as_ref().unwrap().clone();
    assert!(said(&rt,"Saved as Ada’s instructions."));
    std::fs::write(store.root().join("teammates.json"),b"{bad profile").unwrap();
    rt.update(|s,_| {
        s.instructions_card = Default::default();
        sync_state(s);
    });
    frame(&mut rt);
    assert!(said(&rt,"Saved as Ada’s instructions."));
    assert!(rt.find("instructions-card-save").is_none());
}
