use super::*;
use rune::{Env, Runtime};

struct TestFolder(std::path::PathBuf);

impl TestFolder {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!("locust-flyout-rename-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create rename fixture: {e}"),
            }
        }
    }

    fn store(&self) -> store::Store {
        store::Store::with_codex(self.0.join("native"), self.0.join("electron"), Vec::new()).unwrap()
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn teammate(runtime: Option<&str>, model: Option<&str>) -> Teammate {
    Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Code & Migrations".into(),
        runtime: runtime.map(Into::into), model: model.map(Into::into), account: None, busy: false,
        runs_in: "ask".into(), folder: Some("/not/the/window-folder".into()),
    }
}

fn item(id: &str, title: &str, phase: &str) -> ConversationRow {
    ConversationRow { id: id.into(), title: title.into(), teammate: "Wren".into(),
        started_by: "the person".into(), state: phase.into(), updated: "2026-09-08T12:00:00Z".into() }
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("expected live element {key}"))
}

fn capture(s: State, render: fn(&State, &mut Cx<State>) -> El) -> Runtime<State> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, render, (1000.0, 720.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn state() -> State {
    let mut s = State { demo: true, ..State::default() };
    s.teammates.push(teammate(Some("codex"), Some("account-default")));
    s.layout_pref = "compact".into();
    s.layout_compact.set(true);
    s.rail_open = Some("tm_wren".into());
    s.recent = vec![item("m_01", "Ship it", "completed"), item("m_02", "Explore it", "interrupted")];
    s
}

fn card(s: State) -> Runtime<State> {
    capture(s, |s, _| el().w_full().h_full().children(flyout(s, &Palette::new(true), 80.0)))
}

// case: RailFlyout.tsx:114–122 — same named dialog, whether hovering or pinned.
#[test]
fn both_flyout_states_are_a_dialog_named_for_the_teammate() {
    for pinned in [false, true] {
        let mut s = state();
        s.rail_pinned = pinned;
        let rt = card(s);
        let card = element(&rt, "rail-flyout");
        assert_eq!(card.role, "dialog");
        assert_eq!(card.label.as_deref(), Some("Wren's conversations"));
    }
}

// case: Sidebar.tsx:1839; RailFlyout.tsx:129–133; routeName.ts:216–227 — route, own route, no route.
#[test]
fn the_flyout_only_shows_a_runtime_mark_for_a_managed_route() {
    let rt = card(state());
    assert_eq!(element(&rt, "rail-flyout-route-label").text.as_deref(), Some("Codex"));
    element(&rt, "rail-flyout-runtime-mark");

    let mut s = state();
    s.teammates[0] = teammate(Some("opencode"), Some("own-12345678/Acme"));
    let rt = card(s);
    assert_eq!(element(&rt, "rail-flyout-route-label").text.as_deref(), Some("Acme"));
    assert!(rt.find("rail-flyout-runtime-mark").is_none(), "an own route has no mark");

    let mut s = state();
    s.teammates[0] = teammate(None, None);
    let rt = card(s);
    assert!(rt.find("rail-flyout-route").is_none(), "no route means no line");
}

// case: RailFlyout.tsx:175–188 — secondary press uses this conversation's shared menu.
#[test]
fn secondary_press_opens_the_shared_menu_on_this_flyout_row() {
    let mut rt = card(state());
    let (x, y) = rt.find("rail-row-m_02").expect("flyout row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    let menu = rt.state.row_menu.as_ref().expect("secondary press opens the shared menu");
    assert_eq!(menu.target, "m_02");
    assert_eq!(menu.title, "Explore it");
    assert!(menu.items.iter().any(|item| item.label == "Rename"));
    assert_eq!(rt.state.rail_open.as_deref(), Some("tm_wren"));
}

// case: RailFlyout.tsx:154–172 — replace only this row, begin with its title, and abandon Escape.
#[test]
fn flyout_rename_replaces_one_row_with_its_focused_name_and_can_cancel() {
    let mut s = state();
    s.rename_id = Some("m_01".into());
    let mut rt = card(s);
    rt.on_key = Some(crate::on_key);
    assert_eq!(element(&rt, "rail-rename-m_01").label.as_deref(), Some("Name this conversation"));
    assert!(rt.find("rail-row-m_01").is_none(), "renaming replaces the matching row");
    assert!(rt.find("rail-row-m_02").is_some(), "the other row is still here");
    assert!(rt.state.rename_draft.focused, "focus starts in the rename field");
    assert_eq!(rt.state.rename_draft.text, "Ship it");
    rt.key(Key::Escape.into());
    rt.frame(0.0);
    assert!(rt.state.rename_id.is_none());
    assert_eq!(rt.state.rail_open.as_deref(), Some("tm_wren"), "the field gets Escape before the app closes the flyout");
    assert!(rt.find("rail-row-m_01").is_some(), "Escape leaves the old title row");
    assert!(!rt.state.org.titles.contains_key("m_01"));
}

// case: RailFlyout.tsx:164,169 — UTF-16 maximum and Enter saves the changed name.
#[test]
fn flyout_rename_enforces_the_browser_limit_and_saves_on_enter() {
    let dir = TestFolder::new();
    let store = dir.store();
    let mut s = state();
    s.data = Some(store.clone());
    s.rename_id = Some("m_01".into());
    let mut rt = card(s);
    assert_eq!(rt.state.rename_draft.text, "Ship it");
    assert!(!org::load_org(&store).titles.contains_key("m_01"));
    rt.paste(format!("{}xx", "🦀".repeat(56)));
    rt.frame(0.0);
    let changed = format!("Ship it{}x", "🦀".repeat(56));
    assert_eq!(rt.state.rename_draft.text, changed);
    assert_eq!(rt.state.rename_draft.text.encode_utf16().count(), 120);
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    assert!(rt.state.rename_id.is_none());
    assert_eq!(rt.state.org.titles.get("m_01"), Some(&changed), "Enter saves the changed row title");
    let written = org::load_org(&store);
    assert_eq!(written.titles.get("m_01"), Some(&changed));
    assert!(!written.titles.contains_key("m_02"));
}

// case: RailFlyout.tsx:171 — blur saves a changed title in the same place as Enter.
#[test]
fn flyout_rename_saves_on_blur() {
    let dir = TestFolder::new();
    let store = dir.store();
    let mut s = state();
    s.data = Some(store.clone());
    s.rename_id = Some("m_01".into());
    let mut rt = capture(s, |s, _| el().w_full().h_full()
        .child(text_input(&s.sidebar_query, crate::look::type_::BODY)
            .key("elsewhere").single_line().absolute(620.0, 30.0).size(180.0, 28.0)
            .on_edit(|s: &mut State| &mut s.sidebar_query))
        .children(flyout(s, &Palette::new(true), 80.0)));
    assert_eq!(rt.state.rename_draft.text, "Ship it");
    assert!(!org::load_org(&store).titles.contains_key("m_01"));
    rt.key(Key::Command('a').into());
    rt.frame(0.0);
    let changed = "Ready for review".to_owned();
    rt.paste(&changed);
    rt.frame(0.0);
    assert_eq!(rt.state.rename_draft.text, changed, "select all replaces the old title");
    let (x, y) = rt.find("elsewhere").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.sidebar_query.focused, "the real click moves focus into the other text field");
    assert!(rt.state.rename_id.is_none());
    assert_eq!(rt.state.org.titles.get("m_01"), Some(&changed), "blur saves the changed title");
    let written = org::load_org(&store);
    assert_eq!(written.titles.get("m_01"), Some(&changed));
    assert!(!written.titles.contains_key("m_02"));
}

// case: RailFlyout.tsx:150,189; status.ts:490–507; shell.css:19119–19141 — phase tones.
#[test]
fn flyout_dots_carry_the_recorded_phase_colour() {
    let mut s = state();
    s.recent.extend([
        item("m_03", "Working", "running"),
        item("m_04", "Record cut short", "completed"),
        item("m_05", "Person stopped", "cancelled"),
    ]);
    s.ledger_summaries.insert("m_04".into(), ledger::Summary { integrity_issues: true, ..Default::default() });
    let rt = card(s);
    let l = crate::look::controls::Look::new(true);
    for (id, token) in [
        ("m_01", "blue-text"), ("m_02", "red-text"), ("m_03", "text-primary"),
        ("m_04", "amber-text"), ("m_05", "text-muted"),
    ] {
        assert_eq!(element(&rt, &format!("rail-flyout-dot-{id}")).fill, l.c(token), "the {id} dot says {token}");
    }
}

// case: RailFlyout.tsx:189; shell.css:478–492,7641–7644 — pulse live marks, rest under reduced motion.
#[test]
fn flyout_live_dot_pulses_and_goes_still_with_reduced_motion() {
    let mut s = state();
    s.recent.push(item("m_03", "Working", "running"));
    let mut rt = card(s);
    let alpha = |rt: &Runtime<State>| {
        let rect = element(rt, "rail-flyout-dot-m_03").rect;
        rt.instances.iter().find(|i| i.params[1] != rune::render::KIND_GLYPH
            && i.rect.iter().zip(rect).all(|(a, b)| (a - b).abs() < 0.75))
            .unwrap_or_else(|| panic!("painted running dot not found at {rect:?}")).fill[3]
    };
    assert!((alpha(&rt) - 1.0).abs() < 0.05, "full at start");
    for _ in 0..48 { rt.frame(1.0 / 60.0); }
    assert!((alpha(&rt) - 0.28).abs() < 0.05, "dim half-way: {}", alpha(&rt));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    assert!((alpha(&rt) - 1.0).abs() < 0.05, "the reduced-motion mark is still whole");
    assert!(!rt.frame(0.1), "no further frame after the pulse stops");
}

// RailFlyout.tsx:210 has a literal Ctrl 1. Use the native Command mark on macOS.
#[test]
fn all_their_conversations_shows_the_platforms_visible_key_hint() {
    let rt = card(state());
    assert_eq!(element(&rt, "rail-all-theirs").label.as_deref(), Some("All of Wren's conversations"));
    let hint = if cfg!(target_os = "macos") { "⌘ 1" } else { "Ctrl 1" };
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(hint)));
}

fn title(folder: Option<&str>, version: &str) -> String {
    title_with(folder, None, version)
}

/// The title bar's words with the window's folder and the open conversation's teammate folder (where its turn runs
/// when there is no data folder to ask: thread_view::conversation_folders).
fn title_with(folder: Option<&str>, teammate_folder: Option<&str>, version: &str) -> String {
    let mut s = state();
    s.home.folder_path = folder.map(Into::into);
    s.teammates[0].folder = teammate_folder.map(Into::into);
    s.home.current_version = version.into();
    s.ledger = Some(LedgerPane {
        header: s.teammates[0].clone(),
        conversation: Conversation { conversation_id: Some("m_01".into()), turns: Vec::new() },
        items: Vec::new(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot::default(),
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    element(&capture(s, |s, _| title_bar_with_needs_you(s, &Palette::new(true), false, 0, 0, false)),
        "titlebar-workspace-name").text.unwrap()
}

// case: App.tsx:9344–9347; main/index.ts:9438 — the basename of the folder the turns run in. Rust runs a conversation
// in its own folder (e6f62f322, 2 Dec; KNOWN-DIFFERENCES title row), so a teammate's folder wins over the window's.
#[test]
fn title_bar_names_the_folder_the_conversation_runs_in_over_the_windows_folder() {
    assert_eq!(title(Some("/workspace/project"), "1.2.3"), "project");
    assert_eq!(title_with(Some("/workspace/project"), Some("/teams/wren"), "1.2.3"), "wren");
}

// case: main/index.ts:9438 — basename or the chosen path itself at a root.
#[test]
fn title_bar_shows_the_chosen_root_when_it_has_no_basename() {
    assert_eq!(title(Some("/"), "1.2.3"), "/");
}

// case: App.tsx:9347 — build name and version when a folder has not been chosen.
#[test]
fn title_bar_falls_back_to_build_version_only_without_a_folder() {
    assert_eq!(title(None, "1.2.3"), "Locust 1.2.3");
    assert_eq!(title(Some(""), "1.2.3"), "Locust 1.2.3");
    assert_eq!(title(None, ""), "Locust");
}

#[test]
fn light_rail_flyout_paints_both_electron_menu_shadow_layers() {
    let rt = capture(state(), |s, _| el().w_full().h_full().children(flyout(s, &Palette::new(false), 80.0)));
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let light = tokens.split_once(":root[data-theme='light'] {").unwrap().1;
    let shadow = light.split_once("--lc-shadow-menu: ").unwrap().1.split(';').next().unwrap();
    let (drop, ring) = shadow.split_once("), ").unwrap();
    let colour = |layer: &str| {
        let rgba = &layer[layer.find("rgba(").unwrap()..];
        crate::look::parse_color(&format!("{})", rgba.trim_end_matches(')'))).unwrap().premul(1.0)
    };
    let [x, y, w, h] = element(&rt, "rail-flyout").rect;
    // Both edges are drawn on whole pixels.
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    assert!(rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_SHADOW && i.fill == colour(drop)));
    assert!(rt.instances.iter().any(|i| i.border == colour(ring)
        && i.rect.into_iter().zip([x - 1.0, y - 1.0, w + 2.0, h + 2.0]).all(|(a, b)| near(a, b))),
        "no ring {:?} round {:?}: {:?}", colour(ring), [x, y, w, h],
        rt.instances.iter().filter(|i| i.border[3] > 0.0).map(|i| (i.border, i.rect)).collect::<Vec<_>>());
}

// RailFlyout.tsx:95–107 (3f8b2e0b2): an outside press unpins,
// except the rail slots whose press owns switching the pinned flyout.
#[test]
fn job207_a_pinned_flyout_does_not_eat_another_rail_seat_or_the_composer_press() {
    let mut s = state();
    s.browser.initialized = true;
    s.rail_open = None;
    let mut second = teammate(Some("codex"), Some("account-default"));
    second.id = "tm_sage".into(); second.name = "Sage".into();
    s.teammates.push(second);
    for mate in &s.teammates { s.conversations.insert(mate.id.clone(), Default::default()); }
    let mut rt = capture(s, crate::view);
    rt.on_key = Some(crate::on_key);
    let press = |rt: &mut Runtime<State>, key: &str| {
        let (x,y) = rt.find(key).expect(key);
        rt.pointer_down(x,y); rt.pointer_up(x,y);
        for _ in 0..10 { rt.frame(0.05); }
    };
    press(&mut rt,"rail-tm_wren");
    assert_eq!(element(&rt,"rail-flyout").label.as_deref(), Some("Wren's conversations"));
    press(&mut rt,"rail-tm_sage");
    assert_eq!(element(&rt,"rail-flyout").label.as_deref(), Some("Sage's conversations"),
        "the same press switches to the second face, without dismissing it first");
    press(&mut rt,"composer");
    assert!(rt.find("rail-flyout").is_none(), "the outside press closes the flyout");
    assert!(element(&rt,"composer").focused, "that same press reaches the composer");
}

// Sidebar.tsx:1496–1503 deliberately omits the native title in the compact
// rail because it covers the flyout. The same name belongs to accessibility.
#[inline(never)]
fn job259_rail_for_tooltip() -> Box<Runtime<State>> {
    let mut s = state();
    s.rail_open = None;
    s.browser.initialized = true;
    s.conversations.insert("tm_wren".into(), Default::default());
    let mut rt = Box::new(capture(s, crate::view));
    rt.on_key = Some(crate::on_key);
    rt
}

#[test]
fn job259_the_compact_face_does_not_cover_its_own_flyout_with_a_tooltip() {
    let mut rt = job259_rail_for_tooltip();
    let face = "rail-tm_wren";
    let (x, y) = rt.find(face).expect("the real compact face");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Advance only the fake frame clock; no sleeping or real network.
    for _ in 0..40 { rt.frame(0.05); }
    assert!(rt.state.rail_pinned);
    assert_eq!(element(&rt, "rail-flyout").label.as_deref(), Some("Wren's conversations"));
    let name = element(&rt, face).label.expect("the compact face keeps its spoken name");
    assert!(name.contains("Message Wren"), "{name}");
    let tree = rt.accessibility_tree();
    let (_, ax) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some(face)).expect("the face is in AX");
    assert!(ax.description().is_some_and(|d| !d.is_empty()), "its state is still spoken");
    assert!(rt.help_tooltip().is_none(),
        "the flyout itself says the name, role and route; a native hover bubble must not cover it: {:?}", rt.help_tooltip());
    let (x, y) = rt.find("composer").expect("the real composer");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..12 { rt.frame(0.05); }
    assert!(rt.find("rail-flyout").is_none());
    assert!(element(&rt, "composer").focused);
}
