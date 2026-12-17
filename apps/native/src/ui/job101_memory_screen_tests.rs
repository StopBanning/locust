//! Check the actual Memory page and its in-row editor, not the standalone layout helpers.
use super::*;
use rune::{ElementInfo, Env, Runtime};

fn memory_fixture() -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.tab = 1;
    s.people_panel.memory_tab = true;
    s.people_panel.memory_mode = "auto".into();
    s.home.folder_path = Some("/tmp/shop".into());
    let workspace = current_workspace_id(&s).unwrap();
    let kept = |id: &str, words: &str| json!({
        "memoryId":id, "text":words, "enabled":true, "status":"kept",
        "scope":"workspace", "workspaceId":workspace, "workspaceName":"shop",
        "by":{"name":"Alexandra Washington"}, "createdAt":"2026-09-01T12:00:00Z"
    });
    s.people_panel.memories = json!({"memories":[
        kept("first", "Use the compact fixture for the preview."),
        kept("second", "Keep a clean record.")
    ], "forgotten":[]});
    s
}

fn window(s: State, width: f32, dark: bool, smoothing: rune::FontSmoothing) -> Runtime<State> {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = Runtime::new(s, |s, cx| col().w_full().h_full().child(view(s, &Palette::new(cx.system_dark()))),
        (width, 1100.0), Env::new(dark, 1.0));
    rt.set_font_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key} on the Memory page"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn drag_grip(rt: &mut Runtime<State>, dy: f32) {
    let (x, y) = rt.find("memory-resize-first").expect("Edit must mount the in-row resize grip");
    rt.pointer_move(x, y);
    rt.frame(0.125);
    let (x, y) = rt.find("memory-resize-first").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.pointer_move(x, y + dy);
    rt.frame(0.016);
    rt.pointer_up(x, y + dy);
    rt.frame(0.016);
}

#[test]
// case: MemoryScreen.tsx:193–201 and shell.css:3776–3779,10838–10844 — Edit opens a draggable two-line textarea in its row.
fn the_memory_edit_grip_changes_only_height_and_remounts_fresh() {
    const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = SHELL.split_once(".lc-input:where(textarea) {").unwrap().1.split_once('}').unwrap().0;
    let px = |name: &str| rule.split_once(name).unwrap().1.split_once("px").unwrap().0.trim().parse::<f32>().unwrap();
    let floor = px("min-height:");
    let initial = 2.0 * (px("line-height:") + px("padding:") + 1.0);
    assert!(rule.contains("resize: vertical"), "Electron's textarea is vertical-only");
    for dark in [false, true] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut rt = window(memory_fixture(), 820.0, dark, smoothing);
            press(&mut rt, "memory-edit-button-first");
            assert_eq!(rt.state.people_panel.memory_editing.as_deref(), Some("first"));
            let [_, _, width, height] = item(&rt, "memory-edit-first").rect;
            assert!((height - initial).abs() < 0.51, "a two-line editor starts at {initial}, got {height}");
            drag_grip(&mut rt, 40.0);
            let [_, _, w, h] = item(&rt, "memory-edit-first").rect;
            assert!((w - width).abs() < 0.51 && (h - initial - 40.0).abs() < 0.51, "only height changes: {w}×{h}");
            assert_eq!(rt.state.people_panel.memory_edit.text, "Use the compact fixture for the preview.");
            rt.frame(1.0);
            assert!(!rt.frame(0.016), "a released grip does not keep requesting frames");
            drag_grip(&mut rt, -120.0);
            assert!((item(&rt, "memory-edit-first").rect[3] - floor).abs() < 0.51, "clamped to CSS min-height");
            press(&mut rt, "memory-cancel-first");
            assert!(rt.find("memory-resize-first").is_none(), "Cancel removes the editor and grip");
            press(&mut rt, "memory-edit-button-first");
            assert_eq!(rt.state.people_panel.memory_editing.as_deref(), Some("first"));
            // The keyed textarea can still be transitioning from the last height when remounted.
            // Check the settled second mount rather than the partially presented first frame.
            rt.settle_all();
            rt.frame(0.0);
            let reopened = item(&rt, "memory-edit-first").rect[3];
            assert!((reopened - initial).abs() < 0.51, "new Edit resets the resize to {initial}, got {reopened}");
        }
    }
}

#[test]
// case: MemoryScreen.tsx:146–152,306–314 — each editor has its own Save and Cancel.
fn a_stale_save_or_cancel_cannot_act_on_another_memory_editor() {
    for verb in ["save", "cancel"] {
        let mut rt = window(memory_fixture(), 820.0, true, rune::FontSmoothing::Off);
        press(&mut rt, "memory-edit-button-first");
        let (x, y) = rt.find(&format!("memory-{verb}-first")).unwrap();
        rt.pointer_down(x, y);
        rt.state.people_panel.memory_editing = Some("second".into());
        rt.state.people_panel.memory_edit = field("A draft for the second row.");
        rt.state.people_panel.memory_error = Some("Earlier refusal.".into());
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(rt.state.people_panel.memory_editing.as_deref(), Some("second"), "stale {verb} closed another editor");
        assert_eq!(rt.state.people_panel.memory_error.as_deref(), Some("Earlier refusal."), "stale {verb} tried writing");
        assert_eq!(rt.state.people_panel.memory_edit.text, "A draft for the second row.");
    }
}

fn token_number(name: &str) -> f32 {
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    TOKENS.split_once(name).unwrap().1.split_once(';').unwrap().0
        .trim().trim_end_matches("px").parse().unwrap()
}

#[test]
// case: shell.css:24–30,26096–26100 — a Memory section heading inherits the body's leading.
fn memory_section_heading_uses_the_browser_line_height() {
    let leading = token_number("--lc-leading-prose:");
    for dark in [false, true] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = window(memory_fixture(), 900.0, dark, smoothing);
            let title = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("This folder · shop")).unwrap();
            assert!((title.rect[3] - 13.0 * leading).abs() < 0.52, "heading height: {:?}", title.rect);
        }
    }
}

#[test]
// case: shell.css:24–30,3739–3762,26111–26116 — the Memory rows inherit the body's leading.
fn memory_text_and_metadata_use_the_browser_line_height() {
    let leading = token_number("--lc-leading-prose:");
    for dark in [false, true] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut fixture = memory_fixture();
            fixture.people_panel.memories["memories"][0]["previousText"] = json!("Use the old fixture.");
            let rt = window(fixture, 900.0, dark, smoothing);
            let bounds = |words| rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).unwrap().rect;
            let [_, _, _, note_h] = bounds("Was: Use the old fixture.");
            let [_, _, _, body_h] = item(&rt, "memory-words-first").rect;
            let [_, _, _, meta_h] = item(&rt, "memory-meta-first").rect;
            for (label, h, size) in [("previous wording", note_h, token_number("--lc-text-description:")),
                ("memory body", body_h, token_number("--lc-text-body:")), ("meta", meta_h, 12.0)]
            {
                assert!((h - size * leading).abs() < 0.52, "{label}: {h}, Electron uses {}", size * leading);
            }
        }
    }
}

#[test]
// case: MemoryScreen.tsx:333–358,400–403 — already answered suggestions no longer offer Add or Dismiss.
fn a_stale_about_you_answer_does_not_replace_the_current_receipt() {
    for button in ["add", "dismiss"] {
        let mut s = memory_fixture();
        s.people_panel.team = json!({"settings":{"aboutYou":"Existing note","aboutYouSuggestions":[
            {"id":"suggested","text":"Prefer diffs.","by":"Wren","at":"2026-09-01T12:00:00Z"}
        ]}});
        let mut rt = window(s, 820.0, true, rune::FontSmoothing::Off);
        let (x, y) = rt.find(&format!("memory-suggestion-{button}-suggested")).unwrap();
        rt.pointer_down(x, y);
        rt.state.people_panel.team["settings"]["aboutYouSuggestions"] = json!([]);
        rt.state.people_panel.memory_error = Some("Earlier refusal.".into());
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(rt.state.people_panel.memory_error.as_deref(), Some("Earlier refusal."), "stale {button} touched the store");
        assert!(rt.find("memory-suggestion-suggested").is_none());
    }
}

// Optional paired review: the production Memory view, with the first edit already open.
#[test]
#[ignore = "optional Memory page review capture"]
fn capture_the_memory_editor() {
    let Ok(path) = std::env::var("JOB101_RENDER_OUT") else { return };
    let theme = std::env::var("JOB101_RENDER_THEME").unwrap_or_else(|_| "dark".into());
    let fixture = || {
        let mut s = memory_fixture();
        s.people_panel.memory_editing = Some("first".into());
        s.people_panel.memory_edit = field("Use the compact fixture for the preview.");
        s.people_panel.memory_edit.begin_textarea_resize();
        s
    };
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Memory", (850.0, 1100.0), fixture, |s, cx| {
            let l = crate::look::controls::Look::new(cx.system_dark());
            col().w_full().h_full().fill(l.c("bg-window")).child(view(s, &Palette::new(cx.system_dark())))
        })
    };
    let json = std::path::Path::new(&path).with_extension("json");
    let args = ["--snap", &path, "--tree", json.to_str().unwrap(), "--scale", "1", "--theme", &theme];
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}
