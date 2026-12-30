//! OwnModels.tsx's Test states. No Electron test names these renderer paths: the messages and layout come from the
//! component and CSS. The only fake is this window's endpoint. The actual Settings panel and worker are used.
use super::*;
use rune::{ElementInfo, Env, Runtime};
use std::sync::mpsc::{self, Receiver};

const ELECTRON: &str = include_str!("../../../desktop/src/renderer/src/components/OwnModels.tsx");
const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn phrase(prefix: &str) -> &'static str {
    ELECTRON.split_once(prefix).unwrap().1.split_once('\'').unwrap().0
}

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Host(bool);
impl Fetch for Host {
    fn request(
        &self, method: &str, _: &str, _: &[(&str, String)], _: Option<&str>, _: Duration,
    ) -> endpoint_test::Outcome {
        assert!(!self.0, "a private stand-in for an endpoint job aborting instead of answering");
        if method == "GET" {
            endpoint_test::Outcome::Answered {
                status: 200, status_text: String::new(), body: r#"{"data":[{"id":"acme-70b"}]}"#.into(),
            }
        } else {
            endpoint_test::Outcome::Answered {
                status: 400, status_text: String::new(), body: "this model does not support tools".into(),
            }
        }
    }
}

fn window(fails: bool) -> (Temp, Runtime<State>, String, Receiver<()>) {
    let root = Temp(std::env::temp_dir().join(format!(
        "locust-model-probe-{}-{}", std::process::id(), locust_core::invariants::unique_nanos(),
    )));
    std::fs::create_dir_all(root.0.join("electron")).unwrap();
    let data = crate::store::Store::new(root.0.join("home"), root.0.join("electron")).unwrap();
    let mut s = State::default();
    s.browser.initialized = true;
    s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("models");
    s.data = Some(data);
    let id = store(&s).unwrap().add("Acme Chat", "https://llm.example.com/v1", "acme-70b", None, false).unwrap().own_id;
    reload(&mut s);
    finish_list_test(&mut s);
    use_fetch(&mut s, Arc::new(Host(fails)));
    let (tx, rx) = mpsc::channel();
    s.own_models.set_waker(Arc::new(move || { let _ = tx.send(()); }));
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1060.0, 1000.0), Env::new(true, 1.0), fonts);
    settle(&mut rt);
    (root, rt, id, rx)
}

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    for _ in 0..10 { rt.frame(0.05); }
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|n| !n.exiting && n.key.as_deref() == Some(key)).expect(key)
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
    finish_remove_test(&mut rt.state);
    finish_list_test(&mut rt.state);
    rt.invalidate();settle(rt);
}

fn answer(rt: &mut Runtime<State>, rx: &Receiver<()>) {
    rx.recv_timeout(Duration::from_secs(5)).expect("the background request woke the window");
    rt.update(|s, _| assert!(poll(s), "app model poll took its answer"));
    finish_list_test(&mut rt.state);
    while rx.try_recv().is_ok(){}
    rt.invalidate();settle(rt);
}

fn css<'a>(source: &'a str, key: &str) -> &'a str {
    source.lines().map(str::trim).find_map(|l| l.strip_prefix(&format!("{key}:")))
        .map(|raw| raw.trim().trim_end_matches(';')).expect(key)
}

fn var<'a>(source: &'a str, key: &str) -> &'a str {
    let reference = css(source, key).strip_prefix("var(").unwrap().trim_end_matches(')');
    css(TOKENS, reference)
}

fn said(rt: &Runtime<State>, key: &str, good: bool, expected: &str) {
    let e = element(rt, key);
    assert_eq!(e.text.as_deref(), Some(expected));
    let rule = if good { ".lc-ownmodel__said" } else { ".lc-tone-amber.lc-tone-amber" };
    let style = SHELL.split_once(&format!("\n{rule} {{")).unwrap().1.split('}').next().unwrap();
    let paint = crate::look::parse_color(var(style, "color")).unwrap();
    assert_eq!(e.text_color.unwrap().hex(), paint.hex());
}

#[test]
fn testing_a_kept_model_says_it_is_waiting_then_says_if_it_was_kept_as_it_was() {
    let (_dir, mut rt, id, rx) = window(true);
    let button = format!("own-model-test-{id}");
    let note = format!("own-model-said-{id}");
    press(&mut rt, &button);
    said(&rt, &note, true, phrase("export const OWN_MODEL_TESTING = '"));
    assert!(!element(&rt, &button).focusable, "the kept Test control cannot be repeated while waiting");
    answer(&mut rt, &rx);
    said(&rt, &note, false, phrase(".catch(() => tested({ text: '"));
    assert!(element(&rt, &button).focusable);
    let kept = store(&rt.state).unwrap().list().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].own_id, id);
    assert!(!kept[0].chat_only);
}

fn type_probe(rt: &mut Runtime<State>) {
    // The draft does not need a display name for Test.
    rt.update(|s, _| {
        s.own_models.address.replace_text("https://llm.example.com/v1");
        s.own_models.model.replace_text("acme-70b");
    });
    settle(rt);
}

#[test]
fn testing_the_form_waits_without_a_name_and_rejection_adds_nothing() {
    let (_dir, mut rt, _id, rx) = window(true);
    assert!(!element(&rt, "own-model-test-draft").focusable);
    type_probe(&mut rt);
    assert!(element(&rt, "own-model-test-draft").focusable);
    assert!(!element(&rt, "own-model-add").focusable);
    press(&mut rt, "own-model-test-draft");
    said(&rt, "own-model-said", true, phrase("export const OWN_MODEL_TESTING = '"));
    assert_eq!(element(&rt, "own-model-said").role, "status");
    assert!(!element(&rt, "own-model-test-draft").focusable);
    answer(&mut rt, &rx);
    said(&rt, "own-model-said", false, phrase(".catch(() => setSaid({ text: '"));
    assert!(element(&rt, "own-model-test-draft").focusable);
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(), 1, "only the original kept model");
    assert_eq!(rt.state.own_models.model.text, "acme-70b", "the form is not cleared on Test");
}

#[test]
fn a_successful_draft_test_sets_only_the_form_tools_switch() {
    let (_dir, mut rt, id, rx) = window(false);
    type_probe(&mut rt);
    press(&mut rt, "own-model-test-draft");
    answer(&mut rt, &rx);
    let words = "It answered, and serves acme-70b. It cannot use tools, so it is set to chat only.";
    assert_eq!(element(&rt, "own-model-said").text.as_deref(), Some(words));
    assert!(rt.state.own_models.chat_only);
    let kept = store(&rt.state).unwrap().list().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].own_id, id);
    assert!(!kept[0].chat_only, "a Test of the form cannot change the already-kept model");
}

// OwnModels.tsx:136–141 resets the form's mode as well as its four fields.
#[test]
fn job257_f3709_test_then_add_keeps_the_tested_mode_but_the_next_form_uses_tools() {
    let (_dir, rt, _id, wake) = window(false);
    let mut rt = Box::new(rt);
    for (key, words) in [
        ("own-model-name", "Fixture Chat"),
        ("own-model-model", "acme-70b"),
        ("own-model-address", "https://llm.example.com/v1"),
    ] {
        press(&mut rt, key);
        rt.paste(words);
        settle(&mut rt);
    }
    press(&mut rt, "own-model-test-draft");
    answer(&mut rt, &wake);
    assert!(rt.state.own_models.chat_only, "the test result is chat only");
    press(&mut rt, "own-model-add");
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.own_models.pending_add.is_some() {
        rt.update_if(|s, _| poll(s));
        if rt.state.own_models.pending_add.is_some() {
            assert!(std::time::Instant::now() < deadline);
            let _ = wake.recv_timeout(Duration::from_millis(20));
        }
    }
    finish_list_test(&mut rt.state);
    rt.invalidate();
    settle(&mut rt);
    let kept = store(&rt.state).unwrap().list().unwrap();
    assert!(kept.iter().any(|row| row.name == "Fixture Chat" && row.chat_only));
    assert!(!rt.state.own_models.chat_only, "the next form's default is Uses tools");
    for (key, words) in [
        ("own-model-name", "Another fixture"),
        ("own-model-model", "next-model"),
        ("own-model-address", "https://llm.example.com/v1"),
    ] {
        press(&mut rt, key);
        rt.paste(words);
        settle(&mut rt);
    }
    press(&mut rt, "own-model-add");
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.own_models.pending_add.is_some() {
        rt.update_if(|s, _| poll(s));
        if rt.state.own_models.pending_add.is_some() {
            assert!(std::time::Instant::now() < deadline);
            let _ = wake.recv_timeout(Duration::from_millis(20));
        }
    }
    assert!(store(&rt.state).unwrap().list().unwrap().iter()
        .any(|row| row.name == "Another fixture" && !row.chat_only));
}

#[test]
fn form_test_and_add_follow_electrons_action_row() {
    let (_dir, rt, _id, _rx) = window(false);
    let form = element(&rt, "own-model-form");
    let test = element(&rt, "own-model-test-draft").rect;
    let add = element(&rt, "own-model-add").rect;
    let row = element(&rt, "own-model-actions").rect;
    let actions = SHELL.split_once("\n.lc-ownmodel__actions {").unwrap().1.split('}').next().unwrap();
    assert_eq!(css(actions, "justify-content"), "flex-end");
    let gap: f32 = var(actions, "gap").trim_end_matches("px").parse().unwrap();
    assert!((add[0] - test[0] - test[2] - gap).abs() < 0.35);
    assert!((add[0] + add[2] - row[0] - row[2]).abs() < 0.35);
    assert!(row[0] > form.rect[0]);
}


#[test]
fn the_model_form_fields_have_electrons_chrome_and_widths() {
    let (_dir, rt, _id, _rx) = window(false);
    let form_css = SHELL.split_once("\n.lc-ownmodel__form {").unwrap().1.split('}').next().unwrap();
    let input_css = SHELL.split_once("\n.lc-input {").unwrap().1.split('}').next().unwrap();
    let height: f32 = css(input_css, "height").trim_end_matches("px").parse().unwrap();
    let radius: f32 = var(input_css, "border-radius").trim_end_matches("px").parse().unwrap();
    let border: f32 = css(input_css, "border").split_whitespace().next().unwrap().trim_end_matches("px").parse().unwrap();
    let gap_token = css(form_css, "gap").split_whitespace().nth(1).unwrap()
        .strip_prefix("var(").unwrap().trim_end_matches(')');
    let gap: f32 = css(TOKENS, gap_token).trim_end_matches("px").parse().unwrap();
    let fields: Vec<_> = ["own-model-name", "own-model-model", "own-model-address", "own-model-key"]
        .iter().map(|key| element(&rt, key)).collect();
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.35, "{a} vs {b}");
    for field in &fields {
        near(field.rect[3], height);
        near(field.radius, radius);
        near(field.border_width, border);
        assert_eq!(field.fill.hex(), crate::look::parse_color(var(input_css, "background")).unwrap().hex());
    }
    near(fields[0].rect[2], fields[1].rect[2]);
    near(fields[1].rect[0] - fields[0].rect[0] - fields[0].rect[2], gap);
    near(fields[2].rect[2], 2.0 * fields[0].rect[2] + gap);
    near(fields[3].rect[2], fields[2].rect[2]);
}

#[test]
fn kept_models_name_the_tools_switch_and_keep_its_explanation_as_help() {
    // case: OwnModels.tsx:69–82
    let (_dir, mut rt, id, _) = window(false);
    let key = format!("own-model-tools-{id}");
    assert_eq!(element(&rt, &key).label.as_deref(), Some("Acme Chat uses tools"));
    assert_eq!(element(&rt, &key).help.as_deref(), Some("Uses tools: it may read and change files"));
    press(&mut rt, &key);
    assert!(store(&rt.state).unwrap().list().unwrap()[0].chat_only);
    assert_eq!(element(&rt, &key).help.as_deref(), Some("Chat only: its runs get no tools"));
}

#[test]
fn removal_asks_first_and_a_quick_second_press_is_not_confirmation() {
    // case: OwnModels.tsx:104–116; ArmedButton.tsx:40–69
    let (_dir, mut rt, id, _) = window(false);
    let key = format!("own-model-remove-{id}");
    press(&mut rt, &key);
    assert_eq!(element(&rt, &key).label.as_deref(), Some("Remove Acme Chat?"));
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(), 1);
    rt.state.own_models.remove_milliseconds = 399;
    press(&mut rt, &key);
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(), 1, "rapid repetition cannot remove it");
    rt.state.own_models.remove_milliseconds = 400;
    press(&mut rt, &key);
    assert!(store(&rt.state).unwrap().list().unwrap().is_empty());
}

#[test]
fn removing_a_model_disarms_on_escape_or_leaving_the_button() {
    // case: ArmedButton.tsx:54–69
    let (_dir, mut rt, id, _) = window(false);
    let key = format!("own-model-remove-{id}");
    press(&mut rt, &key);
    assert_eq!(element(&rt, &key).label.as_deref(), Some("Remove Acme Chat?"));
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: Default::default() });
    settle(&mut rt);
    assert_eq!(element(&rt, &key).label.as_deref(), Some("Remove Acme Chat"));
    press(&mut rt, &key);
    press(&mut rt, "own-model-name");
    assert_eq!(element(&rt, &key).label.as_deref(), Some("Remove Acme Chat"));
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(), 1);
}

#[test]
fn model_form_caps_all_fields_in_utf16_units_and_keeps_key_masked() {
    // case: OwnModels.tsx:148–187
    let (_dir, mut rt, _, _) = window(false);
    for (key, cap) in [("own-model-name", 60), ("own-model-model", 200), ("own-model-address", 500), ("own-model-key", 4000)] {
        press(&mut rt, key);
        rt.paste(format!("{}a", "🦀".repeat(cap / 2)));
        settle(&mut rt);
        let card = &rt.state.own_models;
        let actual = match key {
            "own-model-name" => &card.name.text,
            "own-model-model" => &card.model.text,
            "own-model-address" => &card.address.text,
            _ => &card.key.text,
        };
        assert_eq!(actual.encode_utf16().count(), cap, "{key} uses the renderer's HTML length");
    }
    assert!(element(&rt, "own-model-key").text.is_none());
}

#[test]
fn return_adds_one_model_via_the_live_form_and_refuses_an_incomplete_form() {
    // case: OwnModels.tsx:122–146,224–225
    let (_dir, mut rt, _, rx) = window(false);
    press(&mut rt, "own-model-name");
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: Default::default() });
    settle(&mut rt);
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(), 1);
    type_probe(&mut rt);
    rt.state.own_models.name.replace_text("Another model");
    press(&mut rt, "own-model-name");
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: Default::default() });
    settle(&mut rt);
    // The Enter path owns the same add receipt as the physical button.
    // Await the actual UI update, not only the file write's completion.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.own_models.pending_add.is_some() {
        rt.update_if(|s, _| poll(s));
        if rt.state.own_models.pending_add.is_some() {
            assert!(std::time::Instant::now() < deadline, "the model save did not land");
            let _ = rx.recv_timeout(Duration::from_millis(20));
        }
    }
    settle(&mut rt);
    assert!(store(&rt.state).unwrap().list().unwrap().iter().any(|m| m.name == "Another model"));
    assert!(rt.state.own_models.name.text.is_empty());
}

#[test]
fn the_model_form_is_capped_and_keeps_two_equal_tracks_when_the_pane_narrows() {
    let selector = ".lc-settings__pane .lc-settings__section,\n.lc-settings__pane .lc-settings__section--line {";
    let section = SHELL.rsplit_once(selector).unwrap().1.split_once('}').unwrap().0;
    let cap = css(section, "max-width").trim_end_matches("px").parse::<f32>().unwrap();
    let form = SHELL.split_once(".lc-ownmodel__form {").unwrap().1.split_once('}').unwrap().0;
    assert_eq!(css(form, "grid-template-columns"), "repeat(2, minmax(0, 1fr))");
    let (_dir, mut rt, _, _) = window(false);
    for width in [1200.0, 750.0] {
        rt.set_viewport((width, 1350.0), 1.0);
        settle(&mut rt);
        let [x, _, w, _] = element(&rt, "own-model-form").rect;
        let name = element(&rt, "own-model-name").rect;
        let model = element(&rt, "own-model-model").rect;
        let address = element(&rt, "own-model-address").rect;
        let key = element(&rt, "own-model-key").rect;
        let near = |a: f32, b: f32| assert!((a-b).abs() < 0.35, "{a} vs {b}");
        if width == 1200.0 { near(w, cap); } else { assert!(w < cap); }
        near(name[0] - x, 13.0);
        near(name[2], model[2]);
        near(model[0] - name[0] - name[2], 8.0);
        near(address[2], w - 26.0);
        near(key[2], address[2]);
        for control in ["own-model-test-draft", "own-model-add"] {
            let button = element(&rt, control);
            assert!(!button.focusable);
            assert!(button.rect[0] + button.rect[2] <= x + w - 12.75);
        }
    }
}

#[test]
fn model_inputs_center_the_focused_line_and_the_disabled_submit_dims() {
    let (_dir, mut rt, _, _) = window(false);
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - 268.0; // tokens.css --lc-sidebar-width
    rt.set_viewport((width, 1050.0), 1.0);
    settle(&mut rt);
    let submit = element(&rt, "own-model-add");
    assert!(!submit.focusable && (submit.opacity - 0.38).abs() < 0.01);
    for key in ["own-model-name", "own-model-model", "own-model-address", "own-model-key"] {
        press(&mut rt, key);
        let entry = element(&rt, key);
        let [_, y, _, height] = entry.rect;
        let [_, caret_y, _, caret_height] = entry.caret.expect("the input takes focus");
        assert!((caret_y + caret_height * 0.5 - (y + height * 0.5)).abs() < 2.0, "{entry:?}");
    }
}

#[test]
fn an_own_model_field_paints_the_input_edge_only_while_focused() {
    let (_dir, mut rt, _, _) = window(false);
    let look = crate::look::controls::Look::new(true);
    let key = "own-model-address";
    assert_eq!(element(&rt, key).border, look.c("border-card"));
    press(&mut rt, key);
    assert_eq!(element(&rt, key).border, look.c("focus-edge"));
    press(&mut rt, "own-model-name");
    assert_eq!(element(&rt, key).border, look.c("border-card"));
}

#[test]
fn model_buttons_keep_css_padding_inside_their_borders() {
    let (_dir, mut rt, id, _) = window(false);
    rt.settle_all();
    rt.frame(0.0);
    let nodes = rt.elements();
    for (key, inset) in [
        (format!("own-model-test-{id}"), 13.0),
        (format!("own-model-remove-{id}"), 13.0),
        ("own-model-test-draft".to_owned(), 13.0),
        ("own-model-add".to_owned(), 17.0),
    ] {
        let (index, button) = nodes.iter().enumerate().find(|(_, n)| n.key.as_deref() == Some(key.as_str())).unwrap();
        let words = nodes.iter().find(|n| n.parent == Some(index) && n.text.is_some()).unwrap();
        assert_eq!(button.border_width, 1.0);
        assert!((words.rect[0] - button.rect[0] - inset).abs() < 0.25, "{key}");
    }
}

// OwnModels.tsx:124–145,224 and shell.css:11338–11340: the real Add
// model button stays in view, dimmed and disabled until its save answers.
#[test]
fn job216_adding_an_own_model_holds_the_submit_while_its_save_waits() {
    let (_dir, rt, _id, wake) = window(false);
    let mut rt = Box::new(rt);
    rt.update(|s, _| {
        s.own_models.address.replace_text("https://models.example.invalid/v1");
        s.own_models.name.replace_text("Another model");
        s.own_models.model.replace_text("another");
    });
    settle(&mut rt);
    let (arrived, entered) = mpsc::channel();
    let (finish, held) = mpsc::channel();
    rt.state.own_models.add_gate = Some(Box::new(move || {
        arrived.send(std::thread::current().id()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    let owner = std::thread::current().id();
    // Queue a second real press from the old idle frame as well as one on
    // the disabled frame. The action/receipt guard, not merely paint, owns it.
    let (x, y) = rt.find("own-model-add").unwrap();
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    // OwnModels.tsx:213: the same busy request holds the draft Test too,
    // including a Test queued from the stale, still-enabled frame.
    let (x, y) = rt.find("own-model-test-draft").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(), owner);
    let button = element(&rt, "own-model-add");
    assert!(!button.focusable);
    assert!((button.opacity - 0.38).abs() < 0.01);
    assert_eq!(button.label.as_deref(), Some("Add model"));
    assert!(!element(&rt, "own-model-test-draft").focusable);
    assert!(rt.state.own_models.pending_draft.is_none(), "stale Test started no endpoint request");
    press(&mut rt, "own-model-add");
    press(&mut rt, "own-model-test-draft");
    assert!(rt.state.own_models.pending_draft.is_none(), "disabled Test started no endpoint request");
    rt.update_if(|s, _| poll(s));
    settle(&mut rt);
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(), 1);
    assert!(rt.state.own_models.pending_add.is_some());
    assert!(!element(&rt, "own-model-add").focusable, "a premature poll leaves the held save disabled");
    finish.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    // A fast answer can arrive in the same look as a wake. Never demand a
    // second wake after the complete receipt was consumed.
    while rt.state.own_models.pending_add.is_some() {
        rt.update_if(|s, _| poll(s));
        if rt.state.own_models.pending_add.is_some() {
            assert!(std::time::Instant::now() < deadline);
            let _ = wake.recv_timeout(Duration::from_millis(20));
        }
    }
    settle(&mut rt);
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(), 2);
    assert_eq!(rt.state.own_models.models.len(), 2);
    assert!(rt.state.own_models.name.text.is_empty());
    assert!(!element(&rt, "own-model-add").focusable, "the completed form is now empty, not still saving");
}

#[test]
fn a_test_answer_is_not_shown_for_a_model_typed_since() {
    let (_dir, mut rt, _id, rx) = window(false);
    type_probe(&mut rt);
    press(&mut rt, "own-model-test-draft");
    rt.update(|s, _| s.own_models.model.replace_text("another-model"));
    answer(&mut rt, &rx);
    assert_eq!(rt.state.own_models.said, None, "the answer was about the model before");
    assert!(!rt.state.own_models.chat_only, "and does not set this one to chat only");
    assert_eq!(rt.state.own_models.model.text, "another-model");
}

#[test]
fn words_typed_while_a_model_is_added_stay() {
    let (_dir, rt, _id, wake) = window(false);
    let mut rt = Box::new(rt);
    type_probe(&mut rt);
    rt.update(|s, _| s.own_models.name.replace_text("One model"));
    settle(&mut rt);
    let (finish, held) = mpsc::channel();
    rt.state.own_models.add_gate = Some(Box::new(move || held.recv_timeout(Duration::from_secs(30)).unwrap()));
    press(&mut rt, "own-model-add");
    rt.update(|s, _| s.own_models.name.replace_text("The next one"));
    finish.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.own_models.pending_add.is_some() {
        rt.update_if(|s, _| poll(s));
        assert!(std::time::Instant::now() < deadline);
        let _ = wake.recv_timeout(Duration::from_millis(20));
    }
    assert_eq!(rt.state.own_models.name.text, "The next one");
    assert!(rt.state.own_models.model.text.is_empty(), "what was added goes");
}

#[test]
fn a_sign_in_inside_a_models_address_is_not_on_screen() {
    let (_dir, mut rt, id, _rx) = window(false);
    rt.update(|s, _| {
        let kept = s.own_models.models.iter_mut().find(|model| model.own_id == id).unwrap();
        kept.base_url = "https://me:secret@llm.example.com:8080/v1".into();
    });
    settle(&mut rt);
    let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(shown.iter().any(|text| text.contains("llm.example.com:8080")), "{shown:?}");
    assert!(!shown.iter().any(|text| text.contains("secret")), "{shown:?}");
}

#[test]
fn job216_own_model_receipt_does_not_clear_another_profiles_form() {
    let (_dir, rt, _id, wake) = window(false);
    let mut rt = Box::new(rt);
    let other_root = Temp(std::env::temp_dir().join(format!("locust-second-profile-{}", locust_core::invariants::unique_nanos())));
    let other = crate::store::Store::new(other_root.0.join("native"), other_root.0.join("electron")).unwrap();
    rt.update(|s, _| {
        s.own_models.address.replace_text("https://models.example.invalid/v1");
        s.own_models.name.replace_text("One model");
        s.own_models.model.replace_text("one");
    });
    settle(&mut rt);
    let (arrived, entered) = mpsc::channel();
    let (finish, held) = mpsc::channel();
    rt.state.own_models.add_gate = Some(Box::new(move || {
        arrived.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    press(&mut rt, "own-model-add");
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s, _| {
        s.data = Some(other.clone());
        reload(s);
        s.own_models.name.replace_text("New draft");
        s.own_models.model.replace_text("new");
        s.own_models.address.replace_text("https://models.example.invalid/v1");
    });
    finish.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.own_models.pending_add.is_some() {
        rt.update_if(|s, _| poll(s));
        if rt.state.own_models.pending_add.is_some() {
            assert!(std::time::Instant::now() < deadline);
            let _ = wake.recv_timeout(Duration::from_millis(20));
        }
    }
    settle(&mut rt);
    assert!(element(&rt, "own-model-add").focusable);
    assert_eq!(rt.state.own_models.name.text, "New draft");
    assert!(store(&rt.state).unwrap().list().unwrap().is_empty());
}

// OwnModels.tsx:124–145: a completed refusal releases Add and keeps the form.
// A panicking stand-in must still return a real refusal receipt that wakes the
// window; an unhandled worker panic has no Latest answer/wake.
#[test]
fn job218_a_panicking_add_wakes_the_window_with_a_refusal_and_keeps_the_form() {
    let (_dir, rt, _id, wake) = window(false);
    let mut rt = Box::new(rt);
    for (key, value) in [
        ("own-model-name", "Fixture draft"),
        ("own-model-model", "fixture-model"),
        ("own-model-address", "https://fixture.example.invalid/v1"),
    ] {
        press(&mut rt, key);
        rt.paste(value);
        settle(&mut rt);
    }
    assert!(element(&rt, "own-model-add").focusable);
    let (entered, started) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let window_thread = std::thread::current().id();
    rt.state.own_models.add_gate = Some(Box::new(move || {
        entered.send(std::thread::current().id()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        panic!("fixture add did not answer");
    }));
    press(&mut rt, "own-model-add");
    assert_ne!(started.recv_timeout(Duration::from_secs(30)).unwrap(), window_thread);
    assert!(!element(&rt, "own-model-add").focusable);
    release.send(()).unwrap();
    // Do not poll to manufacture a refusal for a missing answer. The actual
    // worker receipt owns the wake, including if it lands immediately.
    if rt.state.own_models.pending_add.is_some() {
        wake.recv_timeout(Duration::from_secs(30)).expect("the refused add receipt wakes the window");
        rt.update_if(|s,_| poll(s));
    }
    settle(&mut rt);
    said(&rt, "own-model-said", false, "That model could not be added. Nothing was changed.");
    assert!(element(&rt, "own-model-add").focusable);
    assert_eq!(element(&rt, "own-model-name").text.as_deref(), Some("Fixture draft"));
    assert_eq!(element(&rt, "own-model-model").text.as_deref(), Some("fixture-model"));
    assert_eq!(element(&rt, "own-model-address").text.as_deref(), Some("https://fixture.example.invalid/v1"));
    assert_eq!(store(&rt.state).unwrap().list().unwrap().len(),1);
}

#[test]
fn job225_a_held_model_list_keeps_the_old_model_and_does_not_land_in_another_profile(){
    let (_dir,mut rt,id,_)=window(false);
    let (entered,seen)=mpsc::channel();
    let (release,held)=mpsc::channel();
    let held=std::sync::Mutex::new(Some(held));
    rt.state.own_models.list_gate=Some(Arc::new(move||{
        if let Some(held)=held.lock().unwrap().take(){
            entered.send(()).unwrap();
            held.recv_timeout(Duration::from_secs(30)).unwrap();
        }
    }));
    rt.update(|s,_|reload(s));
    seen.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(rt.find(&format!("own-model-remove-{id}")).is_some());
    // The actual model form is interactive while the old list is held.
    let p=rt.find("own-model-name").unwrap();
    rt.pointer_down(p.0,p.1);rt.pointer_up(p.0,p.1);rt.frame(0.0);
    rt.paste("Another draft");rt.frame(0.0);
    assert_eq!(rt.state.own_models.name.text,"Another draft");
    let other=Temp(std::env::temp_dir().join(format!("locust-list-replace-{}",locust_core::invariants::unique_nanos())));
    rt.state.data=Some(crate::store::Store::new(other.0.join("native"),other.0.join("electron")).unwrap());
    let new=store(&rt.state).unwrap().add("Other kept","https://example.invalid/v1","other",None,false).unwrap();
    rt.state.own_models.models=vec![new.clone()];
    release.send(()).unwrap();finish_list_test(&mut rt.state);rt.invalidate();rt.frame(0.0);
    assert!(rt.find(&format!("own-model-remove-{}",new.own_id)).is_some());
    assert!(rt.find(&format!("own-model-remove-{id}")).is_none());
}

// OwnModels.tsx:124–145,148–225 (Add), 69–82 (tools), 104–116
// (Remove): the next run's provider and model catalog must see the same
// durable row that a brand-new Settings window does.
#[inline(never)]
fn job247_model_window(data: &crate::store::Store) -> (Box<Runtime<State>>, Receiver<()>) {
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("models");
    s.data = Some(data.clone());
    reload(&mut s);
    finish_list_test(&mut s);
    let (tx, rx) = mpsc::channel();
    s.own_models.set_waker(Arc::new(move || { let _ = tx.send(()); }));
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(Runtime::with_text(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1215.0, 1500.0), Env::new(true, 1.0), fonts));
    settle(&mut rt);
    (rt, rx)
}

#[test]
fn job247_add_tools_and_confirm_remove_reach_the_next_runs_provider_and_fresh_window() {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = Temp(std::env::temp_dir().join(format!("locust-job247-model-{}-{}", std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    let data = crate::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let (mut rt, wake) = job247_model_window(&data);
    for (key, value) in [
        ("own-model-name", "Fixture model"),
        ("own-model-model", "fixture-model"),
        ("own-model-address", "https://fixture.example.invalid/v1"),
    ] {
        press(&mut rt, key);
        rt.paste(value);
        settle(&mut rt);
    }
    // The list a model picker read before, which has not got this model.
    let picker = |s: &mut State| s.models.insert(crate::LEDGER_TARGET.into(), Vec::new());
    picker(&mut rt.state);
    press(&mut rt, "own-model-add");
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.own_models.pending_add.is_some() {
        rt.update_if(|s, _| poll(s));
        if rt.state.own_models.pending_add.is_some() {
            assert!(std::time::Instant::now() < until, "add receipt did not land");
            let _ = wake.recv_timeout(Duration::from_millis(20));
        }
    }
    assert!(!rt.state.models.contains_key(crate::LEDGER_TARGET), "the next picker reads its list again");
    finish_list_test(&mut rt.state);
    rt.invalidate(); settle(&mut rt);
    let reader = locust_core::own_models::OwnModels::new(data.root(), Arc::new(locust_core::own_models::NoBox));
    let [row]: [PublicOwnModel; 1] = reader.list().unwrap().try_into().unwrap();
    assert_eq!(row.name, "Fixture model");
    let route = locust_core::own_models::own_route_model(&row.own_id, &row.model);
    let tools = format!("own-model-tools-{}", row.own_id);
    let remove = format!("own-model-remove-{}", row.own_id);
    assert!(rt.find(&tools).is_some());
    assert_eq!(reader.catalog().unwrap()[0]["id"], route);
    assert!(reader.provider_for(&route).unwrap().unwrap().1.tool_calls);
    press(&mut rt, &tools);
    assert!(reader.list().unwrap()[0].chat_only);
    assert!(!reader.provider_for(&route).unwrap().unwrap().1.tool_calls);
    assert_eq!(reader.catalog().unwrap()[0]["chatOnly"], true);
    drop(rt);
    let (mut fresh, _) = job247_model_window(&data);
    assert_eq!(element(&fresh, &tools).help.as_deref(), Some("Chat only: its runs get no tools"));
    // Cancel the first confirmation; it cannot remove the real provider.
    press(&mut fresh, &remove);
    assert_eq!(element(&fresh, &remove).label.as_deref(), Some("Remove Fixture model?"));
    fresh.key(rune::Key::Escape.into());
    settle(&mut fresh);
    assert_eq!(element(&fresh, &remove).label.as_deref(), Some("Remove Fixture model"));
    assert!(reader.provider_for(&route).unwrap().is_some());
    press(&mut fresh, &remove);
    fresh.state.own_models.remove_milliseconds = 400;
    picker(&mut fresh.state);
    press(&mut fresh, &remove);
    assert!(reader.list().unwrap().is_empty());
    assert!(reader.catalog().unwrap().is_empty());
    finish_remove_test(&mut fresh.state);
    assert!(!fresh.state.models.contains_key(crate::LEDGER_TARGET), "a removed model leaves the picker");
    assert!(reader.provider_for(&route).unwrap().is_none());
    drop(fresh);
    let (after, _) = job247_model_window(&data);
    assert!(after.find(&remove).is_none());
}

#[test]
fn job253_unsubmitted_model_key_does_not_survive_page_unmount() {
    let (_dir, mut rt, _, _) = window(false);
    rt.update(|s, _| {
        crate::pages::show(s, crate::pages::Page::Settings);
        s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("models");
    });
    settle(&mut rt);
    press(&mut rt, "own-model-key");
    rt.paste("synthetic-fixture-only"); // public-guard: allow
    settle(&mut rt);
    assert!(!rt.state.own_models.key.text.is_empty());
    press(&mut rt, "settings-nav-app");
    assert!(rt.find("own-model-key").is_none());
    press(&mut rt, "settings-nav-models");
    assert!(rt.find("own-model-key").is_some());
    assert!(rt.state.own_models.key.text.is_empty(), "the new mounted form inherits an abandoned secret");
}

fn opencode(installed: bool) -> locust_core::agents::Found {
    use locust_core::agents::{Auth, Found, Probe};
    Found { id: "opencode".into(), display_name: "OpenCode".into(), installed, version: None, auth: Auth::NotApplicable,
        ready: installed, status: if installed { Probe::Ready } else { Probe::Missing }, unsupported_note: None,
        through_cli: false, checking: false }
}

/// Test answered, Add answered, and the first message then failed for want of OpenCode.
#[test]
fn a_computer_without_opencode_says_so_beside_the_form_and_offers_to_install_it() {
    let (_root, mut rt, _id, _rx) = window(false);
    assert!(rt.find("needs-opencode").is_none(), "nobody has looked yet");
    rt.update(|s, _| s.settings_panel.agents = Some(vec![opencode(false)]));
    settle(&mut rt);
    assert!(rt.find("needs-opencode").is_some());
    assert!(rt.find("agents-install-opencode").is_some(), "with its Install");
    rt.update(|s, _| s.settings_panel.agents = Some(vec![opencode(true)]));
    settle(&mut rt);
    assert!(rt.find("needs-opencode").is_none());
}

#[test]
fn testing_an_address_without_its_beginning_says_what_an_address_looks_like() {
    let (_root, mut rt, _id, rx) = window(false);
    rt.update(|s, _| {
        s.own_models.address.replace_text("api.example.com/v1");
        s.own_models.model.replace_text("acme-70b");
    });
    settle(&mut rt);
    press(&mut rt, "own-model-test-draft");
    answer(&mut rt, &rx);
    said(&rt, "own-model-said", false, locust_core::own_models::BAD_ADDRESS);
}

/// A key this computer no longer opens was "could not be tested", which names nothing to do about it.
#[test]
fn a_kept_key_that_no_longer_opens_says_to_add_the_model_again() {
    let (_dir, mut rt, id, rx) = window(true);
    let path = rt.state.data.as_ref().unwrap().root().join(locust_core::own_models::FILE);
    let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    kept["models"][0]["key"] = "keychain:gone".into();
    std::fs::write(&path, kept.to_string()).unwrap();
    rt.update(|s, _| { reload(s); finish_list_test(s); });
    settle(&mut rt);
    press(&mut rt, &format!("own-model-test-{id}"));
    answer(&mut rt, &rx);
    said(&rt, &format!("own-model-said-{id}"), false,
        "The key kept for Acme Chat could not be opened on this computer. Remove it and add it again with its key.");
}
