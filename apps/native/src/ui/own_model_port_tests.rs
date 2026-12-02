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
    use_fetch(&mut s, Arc::new(Host(fails)));
    let (tx, rx) = mpsc::channel();
    s.own_models.set_waker(Arc::new(move || { let _ = tx.send(()); }));
    let mut rt = Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)), (1060.0, 1000.0), Env::new(true, 1.0));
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
}

fn answer(rt: &mut Runtime<State>, rx: &Receiver<()>) {
    rx.recv_timeout(Duration::from_secs(5)).expect("the background request woke the window");
    rt.update(|s, _| assert!(poll(s), "app model poll took its answer"));
    settle(rt);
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
