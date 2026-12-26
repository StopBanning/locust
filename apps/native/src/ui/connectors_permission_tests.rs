//! The native Settings switch, through the real pane and workspace store. Electron's browser-only case already
//! lives in core/src/desk_settings_tests.rs; the source-derived native geometry has no Electron UI test.
use super::*;
use crate::settings_pages::SettingsPageId;
use rune::{ElementInfo, Env, FontSmoothing, Runtime};
use serde_json::json;

const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SWITCH: &str = "settings-ask-connectors";
const FOLD: &str = "how-it-works-connectors";

fn view(s: &State, cx: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(cx.system_dark()))
}

fn fixture(dark: bool, smoothing: FontSmoothing, width: f32, on: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Connectors);
    s.settings_panel.settings.ask_connectors = on;
    s.connectors.connectors = Some(vec![]);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(s, view, (width, 1800.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn shown(rt: &Runtime<State>, key: &str, word: &str) {
    assert_eq!(element(rt, key).text.as_deref(), Some(word));
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(1.0);
}

fn unfold(rt: &mut Runtime<State>) {
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("how-it-works-connectors-text")));
    press(rt, FOLD);
    assert_eq!(element(rt, FOLD).expanded, Some(true));
}

fn near(got: f32, want: f32) {
    assert!((got - want).abs() < 0.25, "got {got}, want {want}");
}

fn px(selector: &str, property: &str) -> f32 {
    let body = CSS.rsplit_once(selector).unwrap().1.split('}').next().unwrap();
    body.lines().find_map(|line| line.trim().strip_prefix(property)).unwrap().trim()
        .split_ascii_whitespace().next().unwrap().trim_end_matches(';').trim_end_matches("px").parse().unwrap()
}

struct Temp(std::path::PathBuf);

impl Temp {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("locust-connector-permission-{}-{n}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }

    fn path(&self) -> &std::path::Path { &self.0 }
}

impl Drop for Temp {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn store(path: &std::path::Path) -> locust_core::store::Store {
    locust_core::store::Store::new(path.join("locust"), path.join("electron")).unwrap()
}

fn mount_store(rt: &mut Runtime<State>, store: &locust_core::store::Store) {
    rt.update(|s, _| s.data = Some(store.clone()));
    rt.frame(0.0);
}

#[test]
fn the_connectors_pane_names_each_state_and_draws_the_switch_before_health() {
    // Screens.tsx:2647–2689 and the pinned shell.css. The rules are measured in the real pane, not in a stand-in.
    let component = SCREENS.split_once(">Connectors</h2>").unwrap().1
        .split_once("<ConnectorHealth").unwrap().0;
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            for (on, width, label, lede, note) in [
                (false, 1215.0, "Ask before every connector call",
                    "Not asking. A teammate may use any connector your Claude Code can reach, without asking.",
                    "Off. Connectors you have are used without asking."),
                (true, 1900.0, "Stop asking before connector calls",
                    "Asking. A Claude Code teammate stops and asks before every connector call.",
                    "On. Every connector call raises an approval card first."),
            ] {
                for source in [label, lede, note] {
                    assert!(component.contains(source), "Electron source no longer says {source}");
                }
                let rt = fixture(dark, smoothing, width, on);
                shown(&rt, "settings-connectors-lede", lede);
                shown(&rt, "settings-ask-connectors-note", note);
                let control = element(&rt, SWITCH);
                assert_eq!(control.role, "switch");
                assert_eq!(control.label.as_deref(), Some(label));
                assert!(control.focusable && !control.inert);
                let l = Look::new(dark);
                assert_eq!(crate::look::controls::switch_track_is_on(&rt.elements(), &control, &l), on);
                near(control.rect[2], px("\n.lc-switch {", "width:"));
                near(control.rect[3], px("\n.lc-switch {", "height:"));
                let row = element(&rt, "settings-ask-connectors-row");
                let section = element(&rt, "settings-connectors-box");
                let lede = element(&rt, "settings-connectors-lede");
                let fold = element(&rt, "settings-connectors-more-line");
                let health = element(&rt, "connectors-health");
                near(fold.rect[1] - lede.rect[1] - lede.rect[3],
                    10.0);
                assert!(fold.rect[3] >= type_::BODY.line_height);
                // Job232 fixes the reference's 4pt inter-block margin
                // when these two elements appear to touch.
                near(row.rect[1] - fold.rect[1] - fold.rect[3],l.t.px("space-4"));
                near(health.rect[1] - row.rect[1] - row.rect[3], l.t.px("space-6"));
                near(element(&rt, "connector-empty-note").rect[1] - health.rect[1], type_::LABEL.size);
                near(row.rect[3], px("\n.lc-settingrow {", "min-height:"));
                near(control.rect[1] * 2.0 + control.rect[3], 2.0 * row.rect[1] + row.rect[3]);
                near(row.rect[0] - section.rect[0], 16.0); // shell.css:25620–25637
                near(row.rect[0] + row.rect[2], control.rect[0] + control.rect[2]);
            }
        }
    }
}

#[test]
fn how_it_works_keeps_the_two_explanations_above_the_switch_until_closed() {
    let mut rt = fixture(true, FontSmoothing::Off, 1215.0, false);
    unfold(&mut rt);
    let block = element(&rt, "how-it-works-connectors-text");
    let path = format!("{}/", block.path);
    let texts: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.path.starts_with(&path))
        .filter_map(|e| e.text).collect();
    assert_eq!(texts, [
        "A connector is not on this machine: it acts on the service it reaches, so no permission mode governs it. By default a teammate may use whichever connectors your own Claude Code has, the way you can — the question was answered when you connected them.",
        "Switch this on and every connector call stops the run and asks you first, with the exact input it would send. Approve once, allow that connector for the rest of the run, or deny with a reason the teammate reads. It is checked when a run starts, so the next run follows the switch without a restart. Auto never asks either way.",
    ]); // Screens.tsx:2654–2665
    assert!(block.rect[1] + block.rect[3] < element(&rt, SWITCH).rect[1]);
    press(&mut rt, FOLD);
    assert_eq!(element(&rt, FOLD).expanded, Some(false));
}

#[test]
fn connector_permission_switch_writes_only_its_key_and_shows_the_saved_answer() {
    let folder = Temp::new();
    let local = store(folder.path());
    locust_core::workspace_settings::write_settings(&local, &json!({"transcriptView": "verbose"})).unwrap();
    let mut rt = fixture(false, FontSmoothing::On, 1900.0, false);
    assert_eq!(rt.state.settings_panel.settings.transcript_view, "normal"); // Deliberately older window reading.
    mount_store(&mut rt, &local);
    press(&mut rt, SWITCH);
    assert!(rt.state.settings_panel.settings.ask_connectors);
    shown(&rt, "settings-ask-connectors-note", "On. Every connector call raises an approval card first.");
    let persisted = locust_core::workspace_settings::load(&local).unwrap();
    assert!(persisted.ask_connectors);
    assert_eq!(persisted.transcript_view, "verbose");
    press(&mut rt, SWITCH);
    assert!(!locust_core::workspace_settings::load(&local).unwrap().ask_connectors);
    shown(&rt, "settings-ask-connectors-note", "Off. Connectors you have are used without asking.");
}

#[test]
fn a_refused_connector_permission_write_does_not_change_the_switch() {
    let folder = Temp::new();
    let local = store(folder.path());
    let mut rt = fixture(true, FontSmoothing::Off, 1215.0, false);
    std::fs::create_dir_all(local.root()).unwrap();
    std::fs::create_dir(local.root().join("teammates.json")).unwrap(); // Cannot replace a directory with the saved file.
    mount_store(&mut rt, &local);
    press(&mut rt, SWITCH);
    assert!(!rt.state.settings_panel.settings.ask_connectors);
    assert!(!rt.state.settings_panel.error.is_empty());
    shown(&rt, "settings-ask-connectors-note", "Off. Connectors you have are used without asking.");
}

#[test]
fn a_stale_connector_permission_press_never_writes_the_next_pane_or_store_or_value() {
    for stale in 0..3 {
        let folder = Temp::new();
        let local = store(folder.path());
        let replacement = Temp::new();
        let other = store(replacement.path());
        let mut rt = fixture(true, FontSmoothing::Off, 1215.0, false);
        mount_store(&mut rt, &local);
        let (x, y) = rt.find(SWITCH).unwrap();
        rt.pointer_down(x, y);
        match stale {
            0 => rt.state.settings_panel.page = Some(SettingsPageId::Appearance),
            1 => rt.state.data = Some(other.clone()),
            _ => rt.state.settings_panel.settings.ask_connectors = true,
        }
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(!locust_core::workspace_settings::load(&local).unwrap().ask_connectors, "{stale}");
        assert!(!locust_core::workspace_settings::load(&other).unwrap().ask_connectors, "{stale}");
        assert_eq!(rt.state.settings_panel.settings.ask_connectors, stale == 2);
    }
}

#[test]
fn the_middle_connector_disclosure_keeps_its_muted_ink_when_hovered() {
    let rule = CSS.rsplit_once(".lc-settings__pane .lc-settings__more > summary {").unwrap().1
        .split_once('}').unwrap().0;
    assert!(rule.contains("color: var(--lc-text-muted);"));
    let mut rt = fixture(true, FontSmoothing::Off, 1120.0, false);
    let (x, y) = rt.find(FOLD).unwrap();
    rt.pointer_move(x, y);
    for _ in 0..12 { rt.frame(0.05); }
    let [x, y, w, h] = element(&rt, "settings-connectors-more-label").rect;
    let muted = Look::new(true).c("text-muted");
    assert!(rt.instances.iter().any(|i| {
        let (cx, cy) = (i.rect[0] + i.rect[2] * 0.5, i.rect[1] + i.rect[3] * 0.5);
        i.params[1] == rune::render::KIND_GLYPH && (x..x+w).contains(&cx)
            && (y..y+h).contains(&cy)
            && [muted.premul(1.0), muted.premul_srgb(1.0)].contains(&i.fill)
    }));
}
