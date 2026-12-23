//! The Settings page entry to Locust MCP. Only a thread-local fake door and in-window clipboard are used.
use super::*;
use locust_core::{claude_app::Connection, door, engine_api::DoorChange};
use rune::{ElementInfo, Env, Runtime};
use std::{cell::RefCell, rc::Rc};

fn state(dark: bool) -> State {
    let mut s = State::default();
    s.appearance = Some(dark);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::App);
    s.settings_panel.voice.platform = Some("darwin");
    s.settings_panel.door = Some(door::State {
        settings: door::Settings { enabled: true, editor_seen: true, ..Default::default() },
        claude_command: Some("claude mcp add fixture".into()),
        codex_config: Some("[mcp_servers.fixture]".into()),
        openclaw_command: Some("openclaw mcp list".into()),
        message: None,
    });
    s
}

fn window(s: State, smoothing: rune::FontSmoothing, page: bool) -> Runtime<State> {
    let dark = s.appearance.unwrap_or(true);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let draw: fn(&State, &mut Cx<State>) -> El = if page {
        |s, cx| view(s, &Palette::new(cx.system_dark()))
    } else {
        |s, cx| col().w_full().child(door_section_at(s, &Palette::new(cx.system_dark()), true))
    };
    let mut rt = Runtime::with_text(s, draw, (1215.0, 1650.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn labelled(rt: &Runtime<State>, label: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing {label}"))
}

fn keyed(rt: &Runtime<State>, name: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing {name}"))
}
fn said(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}
fn press(rt: &mut Runtime<State>, e: ElementInfo) {
    let [x, y, w, h] = e.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.02);
}

struct Policy;
impl Policy {
    fn deny_other_apps() -> Self {
        let mut policy = locust_core::org_policy::PolicyState {
            path: "/fixture/policy.json".into(), present: true, policy: Default::default(), error: None,
        };
        policy.policy.insert("otherApps".into(), false.into());
        locust_core::org_policy::use_policy_on_this_thread(Some(policy));
        Self
    }
}
impl Drop for Policy {
    fn drop(&mut self) { locust_core::org_policy::use_policy_on_this_thread(None); }
}

struct DoorLog(Rc<RefCell<Vec<DoorChange>>>);
impl DoorLog {
    fn new() -> Self {
        let log: Rc<RefCell<Vec<_>>> = Default::default();
        let calls = log.clone();
        crate::TEST_DOOR.with(|host| *host.borrow_mut() = Some(Box::new(move |change| {
            calls.borrow_mut().push(change);
            state(true).settings_panel.door.unwrap()
        })));
        Self(log)
    }
}
impl Drop for DoorLog {
    fn drop(&mut self) { crate::TEST_DOOR.with(|host| *host.borrow_mut() = None); }
}

#[test]
fn the_mounted_managed_door_keeps_an_existing_claude_connections_removal() {
    // LocustMcpSettings.tsx:51–59,99–120. Managed off retains removal and restart, not Add.
    let _policy = Policy::deny_other_apps();
    let mut s = state(true);
    s.settings_panel.door = None;
    s.claude_app.managed = true;
    s.claude_app.connection = Some(Connection::Added { restart: true, stale: false });
    let rt = window(s, rune::FontSmoothing::Off, true);
    assert!(!keyed(&rt, "door-switch").focusable);
    assert!(said(&rt).contains("No local server is listening."));
    assert!(said(&rt).contains("Set by your organization"));
    assert!(keyed(&rt, "claude-app-remove").focusable);
    assert!(keyed(&rt, "claude-app-restart").focusable);
    assert!(!said(&rt).contains("Add to the Claude app"));
}

#[test]
fn the_unread_setting_stays_off_and_disabled_instead_of_giving_the_person_a_stand_in() {
    // LocustMcpSettings.tsx:50–59.
    let mut s = state(true);
    s.settings_panel.door = None;
    let rt = window(s, rune::FontSmoothing::Off, true);
    assert!(!keyed(&rt, "door-switch").focusable);
    assert!(said(&rt).contains("No local server is listening."));
    assert!(!said(&rt).contains(BY_HAND));
}

#[test]
fn the_four_switches_refuse_old_frame_presses_after_policy_changes() {
    let calls = DoorLog::new();
    for label in [DOOR_HEADING, "Use each teammate's own mode", "Let editors answer cards for their own turns", "Let apps see your conversations"] {
        let mut rt = window(state(true), rune::FontSmoothing::Off, false);
        let old_control = labelled(&rt, label);
        let _policy = Policy::deny_other_apps();
        press(&mut rt, old_control);
        assert!(calls.0.borrow().is_empty(), "{label} reached the door from its old frame");
    }
}

#[test]
fn the_conversation_scope_press_names_the_folder_and_keeps_the_right_command() {
    let calls = DoorLog::new();
    let mut s = state(true);
    s.settings_panel.door.as_mut().unwrap().settings.conversations = true;
    s.settings_panel.folds.toggle("more-door-conversations");
    let mut rt = window(s, rune::FontSmoothing::Off, false);
    assert!(said(&rt).contains("your conversations in this folder, with a teammate or without one, answer a question one asks you with choices"));
    let e = labelled(&rt, "Let apps see your conversations");
    press(&mut rt, e);
    assert_eq!(calls.0.borrow().as_slice(), [DoorChange::Conversations(false)]);
}

#[test]
fn the_hand_setup_uses_a_26_square_icon_and_copies_only_the_current_host_value() {
    // shell.css:12897–12928 and 13228–13232; CopyButton.tsx:43–50, keyboard and clipboard.
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let mut rt = window(state(dark), smoothing, false);
            let summary = keyed(&rt, BY_HAND_KEY);
            press(&mut rt, summary);
            let fold = keyed(&rt, "door-by-hand-fold");
            let summary = keyed(&rt, BY_HAND_KEY);
            assert_eq!(fold.border_width, 1.0);
            assert!((summary.rect[1] - fold.rect[1] - 14.0).abs() < 0.25);
            let e = labelled(&rt, "Copy the Claude Code command");
            assert_eq!([e.rect[2], e.rect[3]], [26.0, 26.0]);
            assert_eq!(e.fill.a, 0.0);
            assert!(e.focusable);
            assert!(!said(&rt).lines().any(|line| line == "Copy"));
            let memory = rune::clipboard::memory();
            rt.use_clipboard(&memory);
            press(&mut rt, e);
            // The in-memory clipboard enqueues the read-back for the next frame.
            rt.frame(0.02);
            assert_eq!(memory.content().unwrap().text(), "claude mcp add fixture");
            assert_eq!(labelled(&rt, "Copied the Claude Code command").role, "button");
            let old = labelled(&rt, "Copied the Claude Code command");
            let (x, y) = (old.rect[0] + old.rect[2] / 2.0, old.rect[1] + old.rect[3] / 2.0);
            rt.pointer_down(x, y);
            rt.update(|s, _| { s.settings_panel.door.as_mut().unwrap().claude_command = Some("new example".into()); });
            memory.set_content(rune::ClipboardContent::new("keep"));
            rt.pointer_up(x, y);
            rt.frame(0.02);
            assert_eq!(memory.content().unwrap().text(), "keep");
        }
    }
}

#[test]
fn mcp_subsettings_use_the_same_left_edge_and_a_fourteen_point_inset_under_the_rule() {
    // Electron has no geometry case. shell.css:25761–25768,25780–25786.
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let rt = window(state(dark), smoothing, false);
            let first = keyed(&rt, "settings-line-let-your-other-ai-apps-use-locust-row");
            let base = keyed(&rt, "settings-line-use-each-teammate's-own-mode");
            let sub = keyed(&rt, "settings-line-use-each-teammate's-own-mode-row");
            let rule = keyed(&rt, "settings-line-use-each-teammate's-own-mode-hairline");
            assert_eq!(sub.rect[0], first.rect[0]);
            assert_eq!(sub.rect[1] - base.rect[1], 14.0);
            assert_eq!(base.rect[1] - (first.rect[1] + first.rect[3]), 14.0);
            assert_eq!((rule.rect[2], rule.rect[3]), (sub.rect[2], 1.0));
        }
    }
}

#[test]
fn the_settings_copy_shows_the_shared_receipt_beside_the_copy_glyph() {
    // case: LocustMcpSettings.tsx:129–144, CopyButton.tsx:48–50 and shell.css:23117–23120.
    for dark in [true, false] {
        let mut rt = window(state(dark), rune::FontSmoothing::Off, false);
        let summary = keyed(&rt, BY_HAND_KEY);
        press(&mut rt, summary);
        let memory = rune::clipboard::memory();
        rt.use_clipboard(&memory);
        let copy = labelled(&rt, "Copy the Claude Code command");
        press(&mut rt, copy);
        rt.frame(0.02);
        let copy = labelled(&rt, "Copied the Claude Code command");
        let prefix = format!("{}/", copy.path);
        let receipt = rt.elements().into_iter().find(|e| {
            !e.exiting && e.text.as_deref() == Some("Copied") && e.path.starts_with(prefix.as_str())
        }).expect("the Settings CopyButton draws its shared receipt");
        assert_eq!(receipt.text_color, Some(crate::look::tokens(dark).color("text-muted")));
        assert_eq!(copy.help.as_deref(), Some("Copied"));
    }
}

// LocustMcpSettings.tsx:16–21,100–123 inserts the row at its full footprint after the read.
#[test]
fn the_late_claude_app_row_never_overlaps_the_settings_rows_around_it() {
    for dark in [true, false] {
        let mut rt = window(state(dark), rune::FontSmoothing::Off, true);
        assert!(rt.find("claude-app-card").is_none());
        let old_y = keyed(&rt, "door-by-hand-fold").rect[1];
        // The job's result, as claude_app_card::poll publishes it to the mounted page.
        rt.update(|s, _| {
            s.claude_app.connection = Some(Connection::Added { restart: true, stale: false });
        });
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            let [_, y, _, h] = keyed(&rt, "claude-app-card").rect;
            let manual = keyed(&rt, "door-by-hand-fold").rect;
            assert!(manual[1] > old_y, "the following row makes room on the first frame");
            assert!(y + h <= manual[1] + 0.5, "Claude app {y}–{}, By hand at {}", y + h, manual[1]);
            let lede = keyed(&rt, "claude-app-lede").rect;
            assert!(lede[1] + lede[3] <= manual[1] + 0.5, "the description clears the following hairline");
        }
    }
}
