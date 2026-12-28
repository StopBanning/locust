//! The mounted Claude-app row from LocustMcpSettings.tsx, with no live Claude app or global fake door.
use super::*;
use rune::{ElementInfo, Env, Runtime, TextStyle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

const CSS: &str = include_str!("fixtures/claude-app-3f8b2e0b2.css");
const ORIGINAL: &str = r#"{"preferences":{"theme":"dark"},"mcpServers":{"notes":{"command":"notes.exe"}}}"#;

struct Scratch {
    root: PathBuf,
    file: PathBuf,
    entry: Entry,
    door_calls: Arc<AtomicUsize>,
    started: Arc<AtomicI64>,
    restarts: Arc<AtomicUsize>,
}

impl Scratch {
    fn new(contents: Option<&str>, door_enabled: Option<bool>) -> Self {
        let root = std::env::temp_dir().join(format!(
            "locust-claude-settings-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()
        ));
        let folder = root.join("Claude");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("claude_desktop_config.json");
        if let Some(contents) = contents {
            std::fs::write(&file, contents).unwrap();
        }
        let exe = root.join("locust");
        std::fs::write(&exe, "").unwrap();
        let entry = Entry {
            command: exe.to_string_lossy().into(),
            args: vec!["--door-bridge".into(), root.join("door.json").to_string_lossy().into()],
        };
        let f = Self {
            root, file, entry,
            door_calls: Arc::new(AtomicUsize::new(0)),
            started: Arc::new(AtomicI64::new(0)),
            restarts: Arc::new(AtomicUsize::new(0)),
        };
        f.install(door_enabled);
        f
    }

    fn install(&self, door_enabled: Option<bool>) {
        let started = self.started.clone();
        let launched = started.clone();
        let restarts = self.restarts.clone();
        let door_calls = self.door_calls.clone();
        use_connector(Connector {
            file: Some(self.file.clone()),
            entry: self.entry.clone(),
            marks_file: self.root.join("marks.json"),
            started_at: Box::new(move || {
                let start = started.load(Ordering::SeqCst);
                (start != 0).then_some(Some(start))
            }),
            relaunch: Some(Box::new(move || {
                restarts.fetch_add(1, Ordering::SeqCst);
                launched.store(1_500, Ordering::SeqCst);
                Ok(())
            })),
            now: Box::new(|| 1_000),
        }, Arc::new(move || {
            door_calls.fetch_add(1, Ordering::SeqCst);
            door_enabled.map(|enabled| locust_core::door::State {
                settings: locust_core::door::Settings { enabled, ..Default::default() },
                ..Default::default()
            })
        }));
    }

    fn config(&self) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(&self.file).unwrap()).unwrap()
    }

    fn as_entry(&self) -> serde_json::Value {
        serde_json::json!({"command": self.entry.command, "args": self.entry.args, "env": {}})
    }

    fn backup(&self) -> String {
        std::fs::read_to_string(format!("{}.before-locust", self.file.display())).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        TEST_HOST.with_borrow_mut(|host| *host = None);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn state() -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.settings_panel.door = Some(Default::default());
    s
}

fn settings(s: &State, _cx: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(s.appearance.unwrap_or(true)))
}

fn fixture(s: &State, _cx: &mut Cx<State>) -> El {
    let p = Palette::new(s.appearance.unwrap_or(true));
    col().w_full().h_full().fill(crate::look::tokens(p.dark).color("bg-app")).child(section(s, &p).unwrap_or_else(el))
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.02);
    }
}

fn clicked(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn node(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|n| n.key.as_deref() == Some(key) && !n.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    node(rt, key).text.unwrap_or_default()
}

fn where_now(rt: &Runtime<State>) -> String {
    words(rt, "claude-app-lede")
}

fn finish(rt: &mut Runtime<State>, wake: &Receiver<()>) {
    wake.recv_timeout(Duration::from_secs(2)).expect("Claude fixture job did not finish");
    rt.update(|s, _| assert!(poll(s), "worker must have posted an answer"));
    settle(rt);
}

fn panel() -> (Runtime<State>, Receiver<()>) {
    let s = state();
    let (tx, wake) = mpsc::channel();
    s.claude_app_job.set_waker(Arc::new(move || { let _ = tx.send(()); }));
    let mut rt = Runtime::new(s, settings, (1160.0, 1000.0), Env::new(true, 1.0));
    rt.update(|s, _| request(s));
    finish(&mut rt, &wake);
    (rt, wake)
}

fn acted(rt: &mut Runtime<State>, wake: &Receiver<()>, key: &str) {
    clicked(rt, key);
    assert!(rt.state.claude_app.busy, "{key} must schedule its own action");
    finish(rt, wake);
}

fn property(rule: &str, name: &str) -> &'static str {
    let (_, body) = CSS.split_once(&format!("{rule} {{")).unwrap_or_else(|| panic!("no CSS rule for {rule}"));
    let body = body.split_once('}').unwrap().0;
    body.split(';').find_map(|line| {
        let (left, right) = line.trim().split_once(':')?;
        (left == name).then(|| right.trim())
    }).unwrap_or_else(|| panic!("{rule} has no {name}"))
}

fn token(s: &str) -> &'static str {
    let var = s.strip_prefix("var(").unwrap().strip_suffix(')').unwrap();
    property(":root", var)
}

fn css_color(dark: bool, s: &str) -> Color {
    let var = s.strip_prefix("var(").unwrap().strip_suffix(')').unwrap();
    let theme = if dark { "dark" } else { "light" };
    crate::look::parse_color(property(&format!(r#"[data-theme="{theme}"]"#), var)).unwrap()
}

fn px(value: &str) -> f32 { value.strip_suffix("px").unwrap().parse().unwrap() }
fn close(a: f32, b: f32) { assert!((a - b).abs() <= 0.1, "{a} differs from {b}"); }

// Code-only CSS measurement, not a picture pin. Also proves the production Settings page still mounts the row.
#[test]
fn the_mounted_claude_row_measures_like_its_settingline_and_keeps_the_note_quiet() {
    // Keep Rune’s measured font on this test thread while the window lays out.
    let _font = rune::text::with_families("Inter", "Inter");
    const NOTE: &str = ".lc-settings__pane .lc-settings__note";
    const ROW: &str = ".lc-settings__pane .lc-settingline";
    const BOXED: &str = ".lc-control--boxed";
    const CLAUDE: &str = ".lc-settings__pane .lc-claudeapp";
    for dark in [true, false] {
        // Test each color at rest. Reusing the window here was measuring a color in the middle of a theme transition.
        let mut s = state();
        s.appearance = Some(dark);
        s.claude_app.connection = Some(Connection::Added { stale: true, restart: true });
        s.claude_app.said = "The Claude app was not changed.".into();
        let mut rt = Runtime::new(s, settings, (1160.0, 1000.0), Env::new(dark, 1.0));
        settle(&mut rt);
        let card = node(&rt, "claude-app-card");
        let heading = node(&rt, "claude-app-heading");
        let lede = node(&rt, "claude-app-lede");
        let note = node(&rt, "claude-app-said");
        let left = node(&rt, "claude-app-words");
        let controls = node(&rt, "claude-app-acts");
        let update = node(&rt, "claude-app-update");
        let restart = node(&rt, "claude-app-restart");
        let remove = node(&rt, "claude-app-remove");
        assert_eq!(heading.text.as_deref(), Some("The Claude app"));
        assert_eq!((heading.role, heading.level), ("heading", Some(3)));
        close(heading.rect[1], card.rect[1] + px(property(CLAUDE, "padding-top")) + card.border_width);
        let border = property(CLAUDE, "border-top").split_whitespace().collect::<Vec<_>>();
        close(card.border_width, px(border[0]));
        assert_eq!(card.border, css_color(dark, border[2]));
        close(controls.rect[0] - (left.rect[0] + left.rect[2]), px(property(ROW, "gap")));
        close(lede.rect[1] - (heading.rect[1] + heading.rect[3]), px(property(".lc-settings__pane .lc-settingline__text", "gap")));
        close(note.rect[1] - (lede.rect[1] + lede.rect[3]), px(property(NOTE, "font-size")) + px(property(".lc-settings__pane .lc-settingline__text", "gap")));
        assert_eq!(note.role, "status");
        assert_eq!(note.text_color, Some(css_color(dark, property(NOTE, "color"))));
        assert_eq!(note.text.as_deref(), Some("The Claude app was not changed."));
        let size = px(property(NOTE, "font-size"));
        let leading = property(NOTE, "line-height").parse::<f32>().unwrap();
        close(note.rect[3], size * leading);
        let style = TextStyle { size, ..type_::BODY }.lh(size * leading);
        let ch = property(NOTE, "max-width").strip_suffix("ch").unwrap().parse::<f32>().unwrap();
        assert!(lede.rect[2] <= rune::text::advance("0", style) * ch + 0.1);
        let pad = property(".lc-control", "padding").split_whitespace().map(|v| px(token(v))).collect::<Vec<_>>();
        let size = px(token(property(".lc-control", "font-size")));
        let leading = property(":root", "--lc-leading-prose").parse::<f32>().unwrap();
        let button_gap = px(token(property(".lc-claudeapp__acts", "gap")));
        for boxed in [&update, &restart] {
            assert_eq!(boxed.fill, css_color(dark, property(BOXED, "background")));
            let border = property(BOXED, "border").split_whitespace().collect::<Vec<_>>();
            assert_eq!(boxed.border, css_color(dark, border[2]));
            close(boxed.border_width, px(border[0]));
            close(boxed.rect[3], size * leading + 2.0 * (pad[0] + px(border[0])));
            close(boxed.radius, px(token(property(".lc-control", "border-radius"))));
        }
        close(remove.rect[3], size * leading + 2.0 * pad[0]);
        close(remove.border_width, 0.0);
        assert_eq!(remove.fill, Color::TRANSPARENT);
        close(restart.rect[0] - (update.rect[0] + update.rect[2]), button_gap);
        close(remove.rect[0] - (restart.rect[0] + restart.rect[2]), button_gap);
    }
}

// case: is not offered where the Claude app is not installed
#[test]
fn the_claude_line_is_absent_without_the_app() {
    let f = Scratch::new(None, Some(true));
    std::fs::remove_dir(f.file.parent().unwrap()).unwrap();
    let (rt, _) = panel();
    assert_eq!(rt.state.claude_app.connection, Some(Connection::NoApp));
    assert!(rt.find("claude-app-card").is_none());
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 0);
    assert!(!f.file.exists());
}

// case: adds one entry beside the person’s own settings, and keeps the original once
#[test]
fn add_writes_only_locust_and_keeps_the_original() {
    let f = Scratch::new(Some(ORIGINAL), Some(true));
    let (mut rt, wake) = panel();
    assert_eq!(where_now(&rt), "Lets a Claude chat ask your teammates and read their replies. Locust backs up Claude’s settings first.");
    assert_eq!(std::fs::read_to_string(&f.file).unwrap(), ORIGINAL, "mount does not change Claude");
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 0, "mount or reading cannot enable the door");
    acted(&mut rt, &wake, "claude-app-add");
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 1);
    assert!(rt.state.settings_panel.door.as_ref().unwrap().settings.enabled);
    let mut want: serde_json::Value = serde_json::from_str(ORIGINAL).unwrap();
    want["mcpServers"]["locust"] = f.as_entry();
    assert_eq!(f.config(), want);
    assert_eq!(f.backup(), ORIGINAL);
    assert_eq!(where_now(&rt), "Added. Ask a Claude chat about your Locust teammates; it asks before it uses them.");
    // Exercise the same Add after removing; the first backup, not the most recent file, still stands.
    acted(&mut rt, &wake, "claude-app-remove");
    acted(&mut rt, &wake, "claude-app-add");
    assert_eq!(f.backup(), ORIGINAL);
}

// case: makes the file when Claude has not written one yet
#[test]
fn add_can_make_the_absent_file_in_an_installed_app() {
    let f = Scratch::new(None, Some(true));
    let (mut rt, wake) = panel();
    assert!(!f.file.exists());
    acted(&mut rt, &wake, "claude-app-add");
    assert_eq!(f.config(), serde_json::json!({"mcpServers":{"locust":f.as_entry()}}));
}

// case: #7: an entry for a Locust that is not this one, or whose files are gone, says so
#[test]
fn update_points_the_stale_entry_here_only_after_a_press() {
    let f = Scratch::new(Some(ORIGINAL), Some(true));
    let mut old: serde_json::Value = serde_json::from_str(ORIGINAL).unwrap();
    old["mcpServers"]["locust"] = serde_json::json!({"command":"/old/locust", "args":["--door-bridge", "/old/door.json"]});
    std::fs::write(&f.file, old.to_string()).unwrap();
    let (mut rt, wake) = panel();
    assert_eq!(where_now(&rt), "Added, but for a copy of Locust that is not this one, or that has moved. Update points it here.");
    assert_eq!(f.config(), old);
    acted(&mut rt, &wake, "claude-app-update");
    assert_eq!(f.config()["mcpServers"]["locust"], f.as_entry());
    assert!(rt.find("claude-app-update").is_none());
    std::fs::remove_file(Path::new(&f.entry.command)).unwrap();
    rt.update(|s, _| request(s));
    finish(&mut rt, &wake);
    assert!(rt.find("claude-app-update").is_some(), "its own missing files also count as stale");
}

// case: takes out Locust’s entry and leaves the rest
#[test]
fn remove_does_not_change_the_other_entries_or_turn_on_the_door() {
    let f = Scratch::new(Some(ORIGINAL), Some(true));
    let expected = f.config();
    let mut existing = expected.clone();
    existing["mcpServers"]["locust"] = f.as_entry();
    std::fs::write(&f.file, existing.to_string()).unwrap();
    let (mut rt, wake) = panel();
    // Component-local policy test: Settings' own managed early return is outside this port.
    rt.update(|s, _| s.claude_app.managed = true);
    settle(&mut rt);
    assert!(rt.find("claude-app-remove").is_some(), "old entries may still be removed here");
    acted(&mut rt, &wake, "claude-app-remove");
    assert_eq!(f.config(), expected);
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 0);
    assert!(rt.find("claude-app-card").is_none());
}

// case: drops an emptied list rather than leave {} behind
#[test]
fn remove_drops_the_server_list_when_locust_was_the_only_entry() {
    let f = Scratch::new(None, Some(true));
    std::fs::write(&f.file, serde_json::json!({"preferences":{},"mcpServers":{"locust":f.as_entry()}}).to_string()).unwrap();
    let (mut rt, wake) = panel();
    acted(&mut rt, &wake, "claude-app-remove");
    assert_eq!(f.config(), serde_json::json!({"preferences":{}}));
}

// case: #8: Claude still has to restart after Locust restarts, and not after Claude restarted
#[test]
fn restart_requires_its_own_press_and_clears_the_hint_when_it_finishes() {
    let f = Scratch::new(Some(ORIGINAL), Some(true));
    f.started.store(500, Ordering::SeqCst);
    let (mut first, wake) = panel();
    acted(&mut first, &wake, "claude-app-add");
    assert_eq!(f.restarts.load(Ordering::SeqCst), 0);
    assert!(first.find("claude-app-restart").is_some());
    drop(first);
    f.install(Some(true)); // Fresh connector reads the same marks as a restarted Locust.
    let (mut fresh, wake) = panel();
    assert!(where_now(&fresh).contains("Restarting closes everything running in the Claude app."));
    acted(&mut fresh, &wake, "claude-app-restart");
    assert_eq!(f.restarts.load(Ordering::SeqCst), 1);
    assert!(fresh.find("claude-app-restart").is_none());
}

// case: #9: Remove while Claude is open says Claude keeps Locust until it restarts
#[test]
fn remove_says_claude_keeps_using_locust_until_it_restarts() {
    let f = Scratch::new(Some(ORIGINAL), Some(true));
    f.started.store(500, Ordering::SeqCst);
    let (mut rt, wake) = panel();
    acted(&mut rt, &wake, "claude-app-add");
    acted(&mut rt, &wake, "claude-app-remove");
    assert_eq!(where_now(&rt), "Removed. The Claude app keeps using Locust until it restarts; restarting closes everything running in it.");
    assert!(rt.find("claude-app-restart").is_some());
    assert_eq!(f.restarts.load(Ordering::SeqCst), 0);
}

// case: leaves a file it cannot read exactly as it is
#[test]
fn unreadable_settings_show_the_reason_and_offer_no_press() {
    let broken = r#"{ "preferences": { "theme": "dark" }, "#;
    let f = Scratch::new(Some(broken), Some(true));
    let (rt, _) = panel();
    assert_eq!(where_now(&rt), "The Claude app’s settings file could not be read, so Locust left it as it is.");
    for key in ["add", "update", "restart", "remove"] {
        assert!(rt.find(&format!("claude-app-{key}")).is_none());
    }
    assert_eq!(std::fs::read_to_string(&f.file).unwrap(), broken);
}

// LocustMcpSettings.tsx:116–119, index.ts:10985–10987. Electron has no renderer test for these exact button paths.
#[test]
fn the_busy_buttons_and_managed_update_cannot_write_and_add_needs_a_listening_door() {
    let f = Scratch::new(Some(ORIGINAL), Some(false));
    let (mut rt, wake) = panel();
    clicked(&mut rt, "claude-app-add");
    finish(&mut rt, &wake);
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 1);
    assert_eq!(words(&rt, "claude-app-said"), "The local server could not be turned on, so the Claude app was not changed.");
    assert!(!rt.state.claude_app.busy);
    assert_eq!(std::fs::read_to_string(&f.file).unwrap(), ORIGINAL);
    assert!(!f.root.join("marks.json").exists());
    rt.update(|s, _| {
        s.claude_app.connection = Some(Connection::Added { stale: true, restart: true });
        s.claude_app.managed = true;
    });
    settle(&mut rt);
    assert!(!node(&rt, "claude-app-update").focusable);
    assert!(node(&rt, "claude-app-remove").focusable);
    assert!(node(&rt, "claude-app-restart").focusable);
    clicked(&mut rt, "claude-app-update");
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 1);
    rt.update(|s, _| s.claude_app.busy = true);
    settle(&mut rt);
    for key in ["claude-app-remove", "claude-app-update", "claude-app-restart"] {
        assert!(!node(&rt, key).focusable);
        clicked(&mut rt, key);
    }
    assert!(!rt.state.claude_app_job.is_pending());
    assert_eq!(f.restarts.load(Ordering::SeqCst), 0);
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read_to_string(&f.file).unwrap(), ORIGINAL);
}

// LocustMcpSettings.tsx:46–47. The host may be unavailable after the row is already showing.
#[test]
fn an_unavailable_host_reports_that_claude_was_not_changed() {
    let f = Scratch::new(Some(ORIGINAL), Some(true));
    let (mut rt, _) = panel();
    TEST_HOST.with_borrow_mut(|host| *host = None);
    clicked(&mut rt, "claude-app-add");
    assert_eq!(words(&rt, "claude-app-said"), "The Claude app was not changed.");
    assert!(!rt.state.claude_app.busy);
    assert_eq!(f.door_calls.load(Ordering::SeqCst), 0);
    assert_eq!(std::fs::read_to_string(&f.file).unwrap(), ORIGINAL);
}

/// Optional side-by-side fixture. GPU setup and Rune's CLI argument hooks stay in the child.
#[test]
fn draw_claude_app_reference_fixture() {
    const PATH: &str = "LOCUST_MCP_REFERENCE_OUT";
    const CHILD: &str = "LOCUST_MCP_REFERENCE_CHILD";
    let Ok(path) = std::env::var(PATH) else { return };
    if std::env::var_os(CHILD).is_none() {
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "claude_app_card::locust_mcp_settings_port_tests::draw_claude_app_reference_fixture", "--nocapture"])
            .env(CHILD, "1").status().unwrap().success());
        return;
    }
    let width = std::env::var("LOCUST_MCP_REFERENCE_WIDTH").ok().and_then(|w| w.parse().ok()).unwrap_or(720.0);
    fn init() -> State {
        let mut s = state();
        s.claude_app.connection = Some(Connection::Added { stale: true, restart: false });
        s
    }
    let spec = rune::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::AppSpec::new("Claude app reference", (width, 225.0), init, fixture)
    };
    let args = rune::tooling::Args::parse_from(vec![
        "--snap".into(), path, "--scale".into(), "1".into(), "--at".into(), "0.25".into(),
        "--crop".into(), "claude-app-card".into(),
    ]);
    rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING), args);
}

// LocustMcpSettings.tsx:36–48,59,116–119: enabling the listener is part of the one awaited Add action.
// The listener may take time; it must not hold the thread that owns the Settings controls.
#[test]
fn job211_adding_to_the_claude_app_waits_for_the_listener_only_on_its_worker() {
    let fixture = Scratch::new(Some(ORIGINAL), Some(true));
    let connector = TEST_HOST.with_borrow(|held| held.as_ref().unwrap().0.clone());
    let (asked, heard) = mpsc::channel();
    let (allow, allowed) = mpsc::channel();
    let allowed = std::sync::Mutex::new(allowed);
    let window_thread = std::thread::current().id();
    let count = fixture.door_calls.clone();
    TEST_HOST.with_borrow_mut(|held| *held = Some((connector, Arc::new(move || {
        assert_ne!(std::thread::current().id(), window_thread, "enabling the listener cannot hold the window");
        count.fetch_add(1, Ordering::SeqCst);
        asked.send(()).unwrap();
        allowed.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Some(locust_core::door::State {
            settings: locust_core::door::Settings { enabled: true, ..Default::default() },
            ..Default::default()
        })
    }))));
    let (mut rt, wake) = panel();
    rt.state.browser.initialized = true;
    rt.poll = Some(crate::poll);
    clicked(&mut rt, "claude-app-add");
    heard.recv_timeout(Duration::from_secs(30)).expect("Add reached the held listener");
    assert!(!node(&rt, "claude-app-add").focusable);
    assert!(rt.elements().iter().any(|n| n.role == "switch" && n.label.as_deref() == Some("Let your other AI apps use Locust") && !n.focusable));
    clicked(&mut rt, "claude-app-add");
    assert_eq!(fixture.door_calls.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read_to_string(&fixture.file).unwrap(), ORIGINAL, "the entry waits for the real listener");
    // Something on screen only paints meanwhile, as another conversation at work makes it: the answer is still looked for.
    rt.update(|_, tx| tx.paint_after(Duration::from_secs(100)));
    rt.frame(0.0);
    allow.send(()).unwrap();
    wake.recv_timeout(Duration::from_secs(30)).expect("the completed combined action wakes the window");
    rt.woken(); rt.frame(0.0);
    settle(&mut rt);
    assert!(rt.find("claude-app-remove").is_some());
    assert_eq!(fixture.config()["mcpServers"]["locust"], fixture.as_entry());
    assert!(rt.state.settings_panel.door.as_ref().is_some_and(|d| d.settings.enabled));
}
