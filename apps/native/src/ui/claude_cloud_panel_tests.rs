//! Electron `renderer/src/claudes-cloud-says-what-it-works-on.test.tsx`: Colin's first send went from `.claude`, which is
//! not on GitHub; the panel now says so before a send, with his folders that are on GitHub.

use super::*;
use rune::{Cx, Env, Runtime};

fn words(panel: Panel) -> String {
    fn render(s: &Panel, _: &mut Cx<Panel>) -> El {
        view(s, &Palette::new(true))
    }
    let mut rt = Runtime::new(panel, render, (480.0, 640.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().iter().filter_map(|e| e.text.clone().or(e.label.clone())).collect::<Vec<_>>().join("\n")
}

fn dot_claude(claude: Option<ClaudeSide>) -> Panel {
    Panel {
        place: Some(CloudWhere { folder_name: Some(".claude".into()), repo: None, branch: None }),
        folders: Some(vec![CloudFolder {
            id: "f1".into(),
            name: "locust-astra".into(),
            repo: "owner/repo".into(),
            path: "/work/locust-astra".into(),
            environment_ready: false,
        }]),
        claude,
        codex_tasks: 0,
    }
}

#[test]
// case: says a folder not on GitHub starts with no project, and offers the folders that are
fn says_a_folder_not_on_github_starts_with_no_project_and_offers_the_folders_that_are() {
    let html = words(dot_claude(Some(ClaudeSide { picked: true, sessions: vec![] })));
    assert!(html.contains("Claude’s cloud works on a copy of a"), "{html}");
    assert!(html.contains("starts with no project"), "{html}");
    assert!(!html.contains("Codex Cloud, not on this computer"), "{html}");
    assert!(html.contains("locust-astra"), "{html}");
    // Codex's environment is not Claude's concern.
    assert!(!html.contains("no cloud environment"), "{html}");
}

#[test]
fn codex_cloud_still_says_its_own_words_and_the_missing_environment() {
    let html = words(dot_claude(None));
    assert!(html.contains(".claude is not on GitHub. A cloud task runs on a copy of a GitHub repository in Codex Cloud, not on this computer"), "{html}");
    assert!(!html.contains("starts with no project"), "{html}");
    assert!(html.contains("owner/repo · no cloud environment"), "{html}");
    assert!(html.contains("Codex Cloud"), "{html}");
}

#[test]
fn codex_tasks_here_keep_codexs_words_even_with_claude_picked() {
    let mut panel = dot_claude(Some(ClaudeSide { picked: true, sessions: vec![] }));
    panel.codex_tasks = 1;
    let html = words(panel);
    assert!(html.contains("Codex Cloud, not on this computer"), "{html}");
    assert!(html.contains("owner/repo · no cloud environment"), "{html}");
}

#[test]
fn a_folder_on_github_says_nothing_of_it_and_names_its_repository() {
    let mut panel = dot_claude(None);
    panel.place = Some(CloudWhere { folder_name: Some("locust".into()), repo: Some("owner/locust".into()), branch: Some("main".into()) });
    let html = words(panel);
    assert!(!html.contains("is not on GitHub"), "{html}");
    assert!(html.contains("owner/locust · main"), "{html}");
}

#[test]
fn while_folders_are_checked_and_when_none_is_on_github_it_says_so() {
    let mut panel = dot_claude(Some(ClaudeSide { picked: true, sessions: vec![] }));
    panel.folders = None;
    assert!(words(panel.clone()).contains("Checking your other folders…"));
    panel.folders = Some(vec![]);
    assert!(words(panel).contains("None of the folders Locust knows is on GitHub yet. Push this project to GitHub, or open one that is."));
}

// Electron `renderer/src/a-cloud-environment-is-optional-and-validated.test.tsx` (W6: "In the cloud start form add an
// optional field"). Its third case renders the Composer, which has no cloud start form here yet.

const FIELD: &str = "cloud-environment";

/// The field's words held in the app's state, as a start form would hold them.
fn field(value: &str) -> Runtime<State> {
    fn render(s: &State, _: &mut Cx<State>) -> El {
        let value = s.approval_forms.get("cloud-test").and_then(|form| form.answers.typed.get(FIELD)).cloned().unwrap_or_default();
        environment_field(&value, |s: &mut State| s.approval_forms.entry("cloud-test".into()).or_default().answers.typed.entry(FIELD.into()).or_default(), &Palette::new(true))
    }
    let mut s = State::default();
    s.approval_forms.entry("cloud-test".into()).or_default().answers.typed.entry(FIELD.into()).or_default().text = value.into();
    let mut rt = Runtime::new(s, render, (480.0, 240.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn field_words(rt: &Runtime<State>) -> String {
    rt.elements().iter().filter_map(|e| e.text.clone().or(e.label.clone())).collect::<Vec<_>>().join("\n")
}

#[test]
// case: The cloud form names the optional environment and explains when it is saved.
fn the_cloud_form_names_the_optional_environment_and_explains_when_it_is_saved() {
    let rt = field("");
    let html = field_words(&rt);
    assert!(html.contains("Run on your organization's environment (ID)"), "{html}");
    assert!(html.contains("Optional"), "{html}");
    assert!(html.contains("Saved for this folder"), "{html}");
    // aria-invalid="false"
    assert!(rt.find("cloud-environment-help").is_some() && rt.find("cloud-environment-invalid").is_none());
}

#[test]
// case: The cloud form marks invalid environment ids and explains how to correct them.
fn the_cloud_form_marks_invalid_environment_ids_and_explains_how_to_correct_them() {
    let rt = field("bad & calc");
    let html = field_words(&rt);
    // aria-invalid="true"
    assert!(rt.find("cloud-environment-invalid").is_some() && rt.find("cloud-environment-help").is_none());
    assert!(html.contains("Use ccpool_ followed by 1 to 80"), "{html}");
    let rt = field("ccpool_test");
    assert!(rt.find("cloud-environment-help").is_some(), "a real id is valid");
}

fn cloud_field_window(value: &str, dark: bool) -> Runtime<State> {
    let mut s = State::default();
    s.approval_forms.entry("cloud-test".into()).or_default().answers.typed.entry(FIELD.into()).or_default().text = value.to_owned();
    let mut rt = Runtime::new(s, |s, cx| {
        environment_field(&s.approval_forms["cloud-test"].answers.typed[FIELD],
            |s: &mut State| s.approval_forms.entry("cloud-test".into()).or_default().answers.typed.entry(FIELD.into()).or_default(),
            &Palette::new(cx.system_dark()))
    }, (480.0, 240.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn environment_part(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

// case: shell.css:22541–22565 — explanatory text is muted even when the field's border turns amber.
#[test]
fn the_cloud_environment_marks_only_the_invalid_edge() {
    for dark in [false, true] {
        let l = Look::new(dark);
        for (value, valid) in [("", true), ("bad & calc", false), ("ccpool_org", true)] {
            let rt = cloud_field_window(value, dark);
            let field = environment_part(&rt, FIELD);
            let help = environment_part(&rt, if valid { "cloud-environment-help" } else { "cloud-environment-invalid" });
            assert_eq!(field.border, l.c(if valid { "border-card" } else { "amber-text" }));
            assert_eq!(help.text_color, Some(l.c("text-muted")));
        }
    }
}

// case: CloudEnvironmentField.tsx:11 uses .lc-input, shell.css:10821–10830 and 10846–10862.
#[test]
fn the_cloud_environment_field_uses_the_standard_input_and_focus_glow() {
    for dark in [false, true] {
        let l = Look::new(dark);
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut rt = cloud_field_window("", dark);
            rt.set_font_smoothing(smoothing);
            let input = environment_part(&rt, FIELD);
            assert_eq!(input.fill, l.c("bg-raised"));
            assert_eq!(input.radius, 8.0);
            assert_eq!(input.border_width, 1.0);
            assert_eq!(input.rect[3], 34.0);
            let (x, y) = rt.find(FIELD).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            let [caret_x, _, _, _] = environment_part(&rt, FIELD).caret.expect("the field receives focus");
            assert!((caret_x - input.rect[0] - 12.0).abs() < 0.5);
            for (width, tone) in [(1.0, "focus-edge"), (3.0, "focus-glow")] {
                assert!(rt.instances.iter().any(|i| {
                    i.fill == [0.0; 4] && i.params[0] == width && i.border == l.c(tone).premul(1.0)
                }), "focused field paints {tone}");
            }
        }
    }
}

// case: shell.css:22553–22561 — 6px by 8px inset and 4px between the label, field and note.
#[test]
fn the_cloud_environment_insets_its_parts_under_the_label() {
    let rt = cloud_field_window("", true);
    let surround = environment_part(&rt, "cloud-environment-field");
    let label = environment_part(&rt, "cloud-environment-label");
    let input = environment_part(&rt, FIELD);
    let help = environment_part(&rt, "cloud-environment-help");
    for part in [&label, &input, &help] {
        assert!((part.rect[0] - surround.rect[0] - 8.0).abs() < 0.5);
    }
    assert!((label.rect[1] - surround.rect[1] - 6.0).abs() < 0.5);
    assert!((input.rect[1] - label.rect[1] - label.rect[3] - 4.0).abs() < 0.5);
    assert!((help.rect[1] - input.rect[1] - input.rect[3] - 4.0).abs() < 0.5);
    assert_eq!(label.text_color, Some(Look::new(true).c("text-primary")));
}

// case: shell.css:22563–22565 — focused while invalid, the amber edge wins over the focus edge; the glow stays.
#[test]
fn a_focused_invalid_environment_keeps_its_amber_edge_and_the_focus_glow() {
    for dark in [false, true] {
        let l = Look::new(dark);
        let mut rt = cloud_field_window("bad & calc", dark);
        let (x, y) = rt.find(FIELD).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        let ring = |width: f32, tone: &str| rt.instances.iter()
            .any(|i| i.fill == [0.0; 4] && i.params[0] == width && i.border == l.c(tone).premul(1.0));
        assert!(ring(1.0, "amber-text"), "the focused invalid field keeps the amber edge, dark={dark}");
        assert!(!ring(1.0, "focus-edge"), "and not the focus edge, dark={dark}");
        assert!(ring(3.0, "focus-glow"), "the glow stays, dark={dark}");
    }
}

/// CloudTasks.tsx:350–355,440. Opening a row's reading takes its own
/// one-minute clock, which updates the drawn receipt and stops when hidden.
#[test]
fn job210_expanded_cloud_row_age_ticks_and_hiding_stops_its_deadline() {
    const ID: &str = "cc_fixture_clock";
    struct ResetWall;
    impl Drop for ResetWall {
        fn drop(&mut self) { crate::LABEL_WALL_BASE.with(|clock| clock.set(None)); }
    }
    let _reset = ResetWall;
    let base = chrono::Utc::now().timestamp();
    crate::LABEL_WALL_BASE.with(|clock| clock.set(Some(base as f64)));
    let at = chrono::DateTime::from_timestamp(base - 60, 0).unwrap().to_rfc3339();
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.window_focused = false;
    s.browser.initialized = true;
    s.home.folder_path = Some("/fixture".into());
    s.cloud.open = true;
    s.cloud.panel.claude = Some(ClaudeSide {
        picked: true,
        sessions: vec![ClaudeCloudSession {
            id: ID.into(), started_at: at.clone(), prompt: "A test of the visible age.".into(),
            folder: "/fixture".into(), teammate_id: None, session_id: Some("session_fixture".into()),
            url: None, title: None, note: None,
        }],
    });
    s.cloud.rows.insert(ID.into(), Row { reading: Some(ClaudeCloudReading::Ok {
        exchanges: Vec::new(), checked_at: at, diff: None, change_too_big: false, note: None,
    }), ..Row::default() });
    // There is no data store or real service; the row already has a reading.
    // Its real Check again press expands it and leaves that reading in place.
    let mut rt = Runtime::new(s, crate::view, (1219.0, 1000.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.poll = Some(crate::poll);
    rt.frame(0.0);
    let age = |rt: &Runtime<State>| rt.elements().iter().filter(|e| !e.exiting).find_map(|e|
        e.text.as_ref().filter(|words| words.starts_with("Updated ")).cloned());
    let words = |rt: &Runtime<State>| age(rt).expect("the mounted reading's age");
    assert!(age(&rt).is_none());
    assert!(rt.accessibility_action(&format!("cloud-session-check-{ID}"), rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    let ready = |rt: &Runtime<State>| rt.has_pending_input() || rt.wake_deadline().is_some_and(|due| due <= 1e-6);
    assert!(ready(&rt), "the actual expanded row asks for its first frame after the press");
    for _ in 0..4 {
        if ready(&rt) { rt.frame(0.0); }
    }
    assert_eq!(words(&rt), "Updated 1 min ago");
    // What the window reads at its start asks for quick looks until its workers have answered: wait for them, with the
    // window's own clock standing still.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while rt.wake_deadline().is_some_and(|due| due < 1.0) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
        rt.frame(0.0);
    }
    let due = rt.wake_deadline().expect("a visible reading has a minute wake");
    assert!((due - 60.0).abs() < 0.001, "one minute: {due}");
    rt.frame(59.999);
    assert_eq!(words(&rt), "Updated 1 min ago");
    rt.frame(0.002);
    assert_eq!(words(&rt), "Updated 2 min ago", "the actual receipt changes without input");
    assert!(rt.accessibility_action(&format!("cloud-session-hide-{ID}"), rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    assert!(age(&rt).is_none());
    assert!(rt.find(&format!("cloud-session-updated-{ID}")).is_none(), "the mounted receipt is gone");
    rt.frame(60.0);
    assert!(rt.wake_deadline().is_none(), "collapsed row has no recurring minute wake");
}
