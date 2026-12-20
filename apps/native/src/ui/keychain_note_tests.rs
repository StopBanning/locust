//! the-window-says-when-macos-may-ask.test.tsx (2 cases). The note is drawn only while macOS may be asking, as an
//! alert that names the box and the answer. Electron's second case (the window waits for its listener before asking the
//! host) is Electron's bridge order; Rust's window reads the one flag itself, so the case is carried as that flag alone
//! drawing the note.
use super::*;
use rune::{Env, Runtime};

fn window(asking: bool) -> Runtime<State> {
    let mut s = State::default();
    s.keychain_asking = asking;
    let mut rt = Runtime::new(s, crate::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// case: is drawn only while macOS may be asking, and names the box and the answer
#[test]
fn drawn_only_while_macos_may_ask_and_names_the_box_and_the_answer() {
    assert!(window(false).elements().into_iter().all(|e| e.key.as_deref() != Some("keychain-note")));
    let rt = window(true);
    let note = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("keychain-note")).expect("the note");
    assert_eq!(note.role, "alert");
    let said = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
    assert!(said.contains("“@teammate/desktop Safe Storage”"), "{said}");
    assert!(said.contains("choose Always Allow"));
    assert!(said.contains("behind this window"));
}

// case: the window takes the host’s word, and asks for it only once its listener is in place
#[test]
fn the_window_draws_the_note_from_the_one_flag() {
    let mut rt = window(false);
    rt.update(|s, _| s.keychain_asking = true);
    rt.frame(0.0);
    assert!(rt.elements().into_iter().any(|e| e.key.as_deref() == Some("keychain-note")));
    rt.update(|s, _| s.keychain_asking = false);
    rt.frame(0.0);
    assert!(!rt.elements().into_iter().any(|e| e.key.as_deref() == Some("keychain-note") && !e.exiting));
}

fn mounted(dark: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::thread_attachment_scene(&mut s);
    s.appearance = Some(dark);
    let mut rt = Runtime::new(s, crate::view, (1219.0, 800.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt.frame(0.1);
    rt
}

fn find(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    let mut matching = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key));
    let first = matching.next().unwrap_or_else(|| panic!("missing {key}"));
    assert!(matching.next().is_none(), "duplicate {key}");
    first
}

fn check_main_column(rt: &Runtime<State>, content: &str, title: [f32; 4], sidebar: [f32; 4], box_before: [f32; 4]) {
    let panes = find(rt, "app-panes");
    let note = find(rt, "keychain-note");
    let composer = find(rt, "composer-box");
    let above = find(rt, content);
    assert_eq!(find(rt, "titlebar").rect, title, "the warning does not move the title bar");
    assert_eq!(find(rt, "sidebar").rect, sidebar, "the warning does not move the sidebar");
    assert!(note.path.starts_with(&format!("{}/", panes.path)), "diagnostic belongs in the main pane: {}", note.path);
    assert_eq!(note.rect[0], panes.rect[0]);
    assert_eq!(note.rect[2], panes.rect[2], "not narrowed to the composer/message measure");
    assert!(note.rect[1] >= above.rect[1] + above.rect[3] - 0.5, "after main content");
    assert!(note.rect[1] + note.rect[3] <= composer.rect[1] + 0.5, "before the composer");
    assert_eq!(composer.rect, box_before, "the notice takes its space from the scrollable content");
}

// case: the macOS keychain diagnostic follows the thread and leaves the title, sidebar and composer in place
// App.tsx:10733–10764,10837–10838 at 3f8b2e0b2.
#[test]
fn keychain_note_is_inside_the_workrooms_main_column_after_the_thread() {
    for dark in [true, false] {
        let mut rt = mounted(dark);
        let [title, sidebar, composer] = ["titlebar", "sidebar", "composer-box"].map(|k| find(&rt, k).rect);
        rt.update(|s, _| s.keychain_asking = true);
        rt.frame(0.2);
        rt.frame(0.5);
        check_main_column(&rt, "messages", title, sidebar, composer);
    }
}

// case: the macOS keychain diagnostic follows Home and precedes its composer
// App.tsx:10088–10143,10758,10837–10838 at 3f8b2e0b2.
#[test]
fn keychain_note_stays_in_the_main_column_when_home_opens() {
    let mut rt = mounted(true);
    let [x,y,w,h] = find(&rt, "sidebar-home-button").rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.3);
    rt.frame(0.6);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
    let [title, sidebar, composer] = ["titlebar", "sidebar", "composer-box"].map(|k| find(&rt, k).rect);
    rt.update(|s, _| s.keychain_asking = true);
    rt.frame(0.7);
    rt.frame(1.0);
    check_main_column(&rt, "home-pane", title, sidebar, composer);
}

// case: the diagnostic stays in the main pane even when that screen has no composer
// App.tsx:10758 is outside the workroom-only Composer conditional at 10837–10838 (3f8b2e0b2).
#[test]
fn keychain_note_does_not_move_the_title_bar_on_settings() {
    let mut rt = mounted(true);
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
    rt.frame(0.2);
    rt.frame(0.4);
    let title = find(&rt, "titlebar").rect;
    rt.update(|s, _| s.keychain_asking = true);
    rt.frame(0.5);
    rt.frame(0.8);
    let note = find(&rt, "keychain-note");
    assert_eq!(find(&rt, "titlebar").rect, title);
    assert!(note.path.starts_with(&format!("{}/", find(&rt, "app-panes").path)));
    assert!(note.rect[1] + note.rect[3] <= 800.0 + 0.5, "{:?}", note.rect);
}
