//! TerminalPanel.tsx at 3f8b2e0b2, drawn: the panel the window builds (`terminal_panel::view_in`, and through the whole
//! window's view where the window decides), read back from what it lays out and paints. Electron has no test of the
//! panel's look, so each test measures what TerminalPanel.tsx and its rules in shell.css decide. The repository's
//! shell.css has moved since 3f8b2e0b2, so each value is that commit's, written beside its line.
use super::*;
use serde_json::Value;

fn look(dark: bool) -> crate::look::controls::Look {
    crate::look::controls::Look::new(dark)
}

fn hex(c: &str) -> Color {
    color(c)
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

thread_local! {
    /// The window's width and appearance for `drawn`.
    static WINDOW: std::cell::Cell<(f32, bool)> = const { std::cell::Cell::new((1600.0, true)) };
}

fn drawn(s: &State, _: &mut rune::Cx<State>) -> El {
    let (w, dark) = WINDOW.with(|c| c.get());
    row().w_full().h_full().child(el().key("left-of-panel").grow(1.).h_full()).child(crate::terminal_panel::view_in(s, &Palette::new(dark), Some(w)))
}

/// The panel alone at the right of a window `w` wide, after `prep`.
fn panel(w: f32, dark: bool, prep: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    let mut s = State::default();
    s.terminal.open = true;
    prep(&mut s);
    WINDOW.with(|c| c.set((w, dark)));
    let mut rt = rune::Runtime::new(s, drawn, (w, 700.0), rune::Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn info(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn has(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|c| node(c, key))
}

fn states(n: &Value) -> Vec<String> {
    n["states"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

/// A preview screen of `rows` x `cols` holding `bytes`, as a tab's screen.
fn preview(bytes: &[u8]) -> vt100::Parser {
    let mut p = terminal::parser(6, 40);
    p.process(bytes);
    p
}

/// A Chinese letter or an emoji takes two cells of the screen and is one letter of the words copied.
#[test]
fn wide_letters_are_copied_without_a_space_after_each() {
    let p = preview("日本🙂a\r\nb".as_bytes());
    assert_eq!(selected_words(p.screen(), 0, 6), "日本🙂a");
    assert_eq!(selected_words(p.screen(), 7, 0), "日本🙂a ", "an empty cell is still a space");
    assert!(selected_words(p.screen(), 0, 40).ends_with("\nb"));
}

/// A real shell in a fresh folder running `script`.
fn shell(script: &str) -> (terminal::Terminal, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("locust-terminal-port-{}", native::uuid_v4().unwrap()));
    std::fs::create_dir_all(&dir).unwrap();
    let t = terminal::Terminal::open(&dir, std::path::Path::new("/bin/sh"), &["-c", script]).expect("a terminal");
    (t, dir)
}

fn wait_for(screen: &std::sync::Arc<std::sync::Mutex<terminal::LiveParser>>, words: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !crate::invariants::lock(screen).screen().contents().contains(words) {
        assert!(std::time::Instant::now() < deadline, "never saw {words:?}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// App.tsx:2095-2109 `toggleTerminal`: the browser closes, the screen goes back to the workroom, and Changes, the
/// inspector, Review changes, the conversation beside, the file viewer, the side chat, the cloud panel and the
/// background panel all close. Pressed through the window's own key handler (Ctrl+`), both to open and to hide.
#[test]
fn opening_or_hiding_the_terminal_returns_to_the_workroom_and_closes_every_competing_pane() {
    locust_core::org_policy::use_policy_on_this_thread(None);
    for opening in [true, false] {
        let mut s = State::default();
        s.terminal.open = !opening;
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        crate::pages::show(&mut s, crate::pages::Page::Changes);
        s.inspector_open = true;
        s.cloud.open = true;
        s.background_runs.open = true;
        crate::invariants::lock(&s.browser.host).open = true;
        let mut rt = rune::Runtime::new(s, crate::view, (1400.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(crate::on_key(&mut rt.state, &KeyEvent { key: Key::Command('`'), mods: rune::Mods { ctrl: true, cmd: true, ..Default::default() } }, &mut Tx::default()));
        rt.frame(0.016);
        let s = &rt.state;
        assert_eq!(s.terminal.open, opening);
        assert!(!crate::pages::is(&s, crate::pages::Page::Settings) && !crate::pages::is(&s, crate::pages::Page::Changes), "the workroom is back (opening: {opening})");
        assert!(!s.inspector_open && !s.cloud.open && !s.background_runs.open, "the panes beside close (opening: {opening})");
        assert!(s.review.is_none() && s.beside.is_none() && s.file_view.is_none() && s.side_chat.is_none());
        assert!(!crate::invariants::lock(&s.browser.host).open, "the browser panel closes (opening: {opening})");
    }
}

/// `.lc-shell.has-changes { --lc-viewer-width: clamp(520px, 42vw, 900px) }` (shell.css:7885-7887) on `.lc-viewer`'s
/// `width: var(--lc-viewer-width)` (shell.css:20898): 520 in a narrow window, 42% of a wide one, never past 900.
#[test]
fn the_panel_is_forty_two_percent_of_the_window_between_520_and_900() {
    for (window, want) in [(1000.0, 520.0), (1600.0, 1600.0 * 0.42), (2400.0, 900.0)] {
        let rt = panel(window, true, |_| {});
        let r = info(&rt, "terminal-panel").rect;
        assert!((r[2] - want).abs() < 0.5, "window {window}: {} wide, Electron's {want}", r[2]);
    }
}

/// `.lc-viewer { border-left: 1px solid var(--lc-border-hairline) }` (shell.css:20901): one hairline, and no drag
/// handle beside it -- TerminalPanel.tsx has no resize control.
#[test]
fn the_panel_has_a_hairline_on_its_left_and_no_drag_handle() {
    let rt = panel(1600.0, true, |_| {});
    let panel = info(&rt, "terminal-panel");
    let left = info(&rt, "left-of-panel");
    assert!((left.rect[0] + left.rect[2] - panel.rect[0]).abs() < 0.5, "nothing between the page and the panel");
    assert!((panel.border_width - 1.0).abs() < 1e-3, "a 1-point edge: {}", panel.border_width);
    assert!(same(panel.border, look(true).c("border-hairline")));
    assert!(!rt.elements().iter().any(|e| (e.rect[2] - 5.0).abs() < 0.01 && (e.rect[0] - panel.rect[0]).abs() < 6.0), "no 5-point handle");
}

/// `.lc-viewer { background: var(--lc-bg-chrome) }` (shell.css:20902; tokens.css:222 `#16191a`, :820 `#efeeea`), and
/// xterm's `background: --lc-bg-chrome` (TerminalPanel.tsx:15) under every empty cell.
#[test]
fn the_panel_and_its_empty_cells_are_on_the_chrome_ground() {
    for (dark, want) in [(true, "#16191a"), (false, "#efeeea")] {
        let rt = panel(1600.0, dark, |s| s.terminal.preview = Some(preview(b"")));
        assert!(same(info(&rt, "terminal-panel").fill, hex(want)), "dark {dark}: {:?}", info(&rt, "terminal-panel").fill);
        let screen = info(&rt, "terminal-screen").rect;
        let cell = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(" ") && e.rect[0] >= screen[0] && e.rect[1] >= screen[1] && e.rect[0] > screen[0] + 20.0).expect("an empty cell");
        assert!(same(cell.fill, hex(want)), "dark {dark}: an empty cell is {:?}", cell.fill);
    }
}

/// TerminalPanel.tsx:73-84 and `.lc-viewer__head` (shell.css:21152-21159): the name on the left, a spacer, New terminal
/// and Hide at the right; 6 between (`--lc-space-3`, tokens.css:575), 8 by 12 of padding (tokens.css:576-577), a
/// hairline under it; the name in primary ink at the body's 13.5 (shell.css:21161-21167, tokens.css:500).
#[test]
fn the_head_reads_name_spacer_new_and_hide_spaced_as_electron() {
    let rt = panel(1600.0, true, |_| {});
    let p = info(&rt, "terminal-panel").rect;
    let new = info(&rt, "terminal-new").rect;
    let hide = info(&rt, "terminal-hide").rect;
    let name = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Terminal")).expect("the name");
    assert!((name.rect[0] - (p[0] + 1.0 + 12.0)).abs() < 0.5, "12 of padding before the name, after the 1-point edge: {:?} in {p:?}", name.rect);
    assert!((hide[0] + hide[2] - (p[0] + p[2] - 12.0)).abs() < 0.5, "Hide sits 12 from the right");
    assert!((hide[0] - (new[0] + new[2]) - 6.0).abs() < 0.5, "6 between New terminal and Hide");
    assert!(new[0] > name.rect[0] + name.rect[2] + 100.0, "a spacer between the name and the actions");
    assert!((new[1] - (p[1] + 8.0)).abs() < 3.0, "8 of padding above the actions");
    assert!(same(name.text_color.expect("ink"), hex("#f2efe9")), "primary ink (tokens.css:255)");
    assert_eq!(type_::BODY_INHERITED.size, 13.5, "tokens.css:500 --lc-text-body");
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("Hide terminal") && e.text.as_deref() != Some("+")), "glyphs, not words");
}

/// `.lc-viewer__action` (shell.css:21173-21190): a 13 glyph in 3 of padding (19 square), the control radius (7,
/// tokens.css:583), transparent at rest; under the pointer the control fill (tokens.css:231 `#1d2122`, :829 `#f2f1ed`).
#[test]
fn new_terminal_and_hide_are_nineteen_square_and_take_the_control_fill_under_the_pointer() {
    for (dark, want) in [(true, "#1d2122"), (false, "#f2f1ed")] {
        let mut rt = panel(1600.0, dark, |_| {});
        for key in ["terminal-new", "terminal-hide"] {
            let e = info(&rt, key);
            assert!((e.rect[2] - 19.0).abs() < 0.5 && (e.rect[3] - 19.0).abs() < 0.5, "{key} is {:?}", e.rect);
            assert!((e.radius - 7.0).abs() < 1e-3, "{key} radius {}", e.radius);
            assert!(e.fill.a < 1e-3, "{key} is transparent at rest");
            rt.pointer_move(e.rect[0] + 9.0, e.rect[1] + 9.0);
            for _ in 0..20 {
                rt.frame(1.0 / 60.0);
            }
            let lit = rt.instances.iter().find(|i| (0..4).all(|k| (i.rect[k] - e.rect[k]).abs() < 0.75) && i.fill[3] > 0.0).map(|i| i.fill);
            let c = hex(want);
            let lit = lit.unwrap_or_else(|| panic!("{key} paints nothing under the pointer"));
            assert!((lit[0] - c.r).abs() < 3e-3 && (lit[1] - c.g).abs() < 3e-3 && (lit[2] - c.b).abs() < 3e-3, "dark {dark} {key}: {lit:?}, Electron's {want}");
        }
    }
}

/// TerminalPanel.tsx:76-83: names and hovers. New terminal says its first shell; Hide says shells keep running.
#[test]
fn the_head_buttons_carry_electrons_names_and_hovers() {
    let rt = panel(1600.0, true, |s| s.terminal.shells = vec![crate::terminal_panel::Shell { id: "login".into(), name: "zsh".into(), file: "/bin/zsh".into(), args: vec!["-l".into()] }]);
    let new = info(&rt, "terminal-new");
    assert_eq!(new.label.as_deref(), Some("New terminal"));
    assert_eq!(new.help.as_deref(), Some("New terminal (zsh)"));
    let hide = info(&rt, "terminal-hide");
    assert_eq!(hide.label.as_deref(), Some("Hide terminal"));
    assert_eq!(hide.help.as_deref(), Some("Hide terminal (shells keep running)"));
    assert!(!has(&rt, "terminal-shells"), "one shell, no chooser (TerminalPanel.tsx:77 `shells.length > 1`)");
}

/// TerminalPanel.tsx:77-82 with more than one shell: the arrow says "Choose a shell" and opens a menu of the shells'
/// names (`.lc-terminal__menu`, shell.css:7926-7940: at least 190 wide, 4 of padding, the raised ground).
#[test]
fn with_more_than_one_shell_the_arrow_opens_a_menu_of_their_names() {
    let two = vec![
        crate::terminal_panel::Shell { id: "pwsh".into(), name: "PowerShell 7".into(), file: "/x/pwsh".into(), args: vec![] },
        crate::terminal_panel::Shell { id: "cmd".into(), name: "Command Prompt".into(), file: "/x/cmd".into(), args: vec![] },
    ];
    let mut rt = panel(1600.0, true, move |s| s.terminal.shells = two);
    let arrow = info(&rt, "terminal-shells");
    assert_eq!(arrow.label.as_deref(), Some("New terminal with a shell"));
    assert_eq!(arrow.help.as_deref(), Some("Choose a shell"));
    assert_eq!(arrow.expanded, Some(false));
    rt.pointer_move(arrow.rect[0] + 5.0, arrow.rect[1] + 5.0);
    rt.pointer_down(arrow.rect[0] + 5.0, arrow.rect[1] + 5.0);
    rt.pointer_up(arrow.rect[0] + 5.0, arrow.rect[1] + 5.0);
    rt.frame(0.016);
    let menu = info(&rt, "terminal-shell-menu");
    assert_eq!(menu.role, "menu");
    assert!(menu.rect[2] >= 190.0 - 0.5, "at least 190 wide: {}", menu.rect[2]);
    assert!(same(menu.fill, look(true).c("bg-raised")));
    let items: Vec<String> = rt.elements().into_iter().filter(|e| e.role == "menuitem").filter_map(|e| e.label).collect();
    assert_eq!(items, ["PowerShell 7", "Command Prompt"]);
    // A press anywhere else puts it away, and so do Escape and the arrow itself.
    let press = |rt: &mut rune::Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    };
    press(&mut rt, "left-of-panel");
    assert!(!rt.state.terminal.menu);
    press(&mut rt, "terminal-shells");
    assert!(rt.state.terminal.menu);
    rt.update(|s, tx| assert!(on_key(s, &KeyEvent::from(Key::Escape), tx)));
    rt.frame(0.016);
    assert!(!rt.state.terminal.menu && rt.state.terminal.open);
    press(&mut rt, "terminal-shells");
    press(&mut rt, "terminal-shells");
    assert!(!rt.state.terminal.menu);
    // Hidden with the menu open, the panel comes back without it.
    press(&mut rt, "terminal-shells");
    press(&mut rt, "terminal-hide");
    assert!(!rt.state.terminal.menu && !rt.state.terminal.open);
}

/// TerminalPanel.tsx:76 `disabled={opening || tabs.length >= 8}`: at eight tabs New terminal is disabled, and says
/// nothing of its own (Electron has no words for it).
#[test]
fn at_eight_tabs_new_terminal_is_disabled() {
    let mut dirs = vec![];
    let mut rt = panel(1600.0, true, |s| {
        for _ in 0..8 {
            let (t, dir) = shell("sleep 30");
            s.terminal.tabs.push(t.into());
            dirs.push(dir);
        }
    });
    let tree = rt.accessibility_json();
    assert!(states(node(&tree, "terminal-new").expect("New terminal")).iter().any(|s| s == "disabled"), "disabled at eight");
    let e = info(&rt, "terminal-new");
    rt.pointer_down(e.rect[0] + 5.0, e.rect[1] + 5.0);
    rt.pointer_up(e.rect[0] + 5.0, e.rect[1] + 5.0);
    rt.frame(0.016);
    assert_eq!(rt.state.terminal.tabs.len(), 8);
    assert_eq!(rt.state.terminal.error, None);
    rt.state.terminal.tabs.clear();
    for dir in dirs {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A tab that closed after the strip was drawn moves the rest along; the press still opens the tab it was on.
#[test]
fn a_press_opens_the_tab_it_was_on_after_one_before_it_closed() {
    let mut dirs = vec![];
    let mut rt = panel(1600.0, true, |s| {
        for _ in 0..3 {
            let (t, dir) = shell("sleep 30");
            s.terminal.tabs.push(t.into());
            dirs.push(dir);
        }
    });
    let middle = rt.state.terminal.tabs[1].screen.clone();
    let (x, y) = rt.find("terminal-tab-1").expect("the middle tab");
    rt.state.terminal.tabs.remove(0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // A press is acted on by the frame after it.
    rt.frame(0.0);
    let open = &rt.state.terminal.tabs[rt.state.terminal.active];
    assert!(std::sync::Arc::ptr_eq(&open.screen, &middle));
    rt.state.terminal.tabs.clear();
    for dir in dirs {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// TerminalPanel.tsx:85-96: each tab reads "[shell] · [folder's last name]", hovers the shell and the whole folder; its
/// close is a 12 glyph named "Close [shell] terminal" that hovers "Close terminal and end its shell". The strip is a
/// tablist named Terminals, the open tab is selected, and the screen is its tabpanel.
#[test]
fn a_tab_says_its_shell_and_folder_and_its_close_names_the_shell() {
    let (t, dir) = shell("sleep 30");
    let leaf = dir.file_name().unwrap().to_string_lossy().into_owned();
    let full = t.folder.to_string_lossy().into_owned();
    let mut rt = panel(1600.0, true, move |s| {
        s.terminal.tabs.push(t.into());
        s.terminal.meta = vec![crate::terminal_panel::TabMeta { shell: "zsh".into(), exit_written: false }];
    });
    let tab = info(&rt, "terminal-tab-0");
    assert_eq!(tab.role, "tab");
    assert_eq!(tab.label.as_deref(), Some(format!("zsh · {leaf}").as_str()));
    assert_eq!(tab.help.as_deref(), Some(format!("zsh · {full}").as_str()));
    let close = info(&rt, "terminal-close-0");
    assert_eq!(close.label.as_deref(), Some("Close zsh terminal"));
    assert_eq!(close.help.as_deref(), Some("Close terminal and end its shell"));
    let strip = info(&rt, "terminal-tabs");
    assert_eq!((strip.role, strip.label.as_deref()), ("tablist", Some("Terminals")));
    let tree = rt.accessibility_json();
    assert!(states(node(&tree, "terminal-tab-0").unwrap()).iter().any(|s| s == "selected"), "{:?}", node(&tree, "terminal-tab-0"));
    let screen = info(&rt, "terminal-screen");
    assert_eq!(screen.role, "tabpanel");
    assert_eq!(screen.label.as_deref(), Some(format!("zsh · {leaf}").as_str()));
    rt.state.terminal.tabs.clear();
    let _ = std::fs::remove_dir_all(dir);
}

/// `.lc-terminal__tab button { padding: 8px }`, `[role='tab'] { max-width: 220px }` and `[aria-selected='true'] {
/// background: var(--lc-bg-selected); color: var(--lc-text-primary) }` (shell.css:24664-24666; tokens.css:226
/// `#1e2223`); the others muted (tokens.css:260 `#8b9190`); a hairline under the strip (shell.css:24662).
#[test]
fn the_open_tab_is_on_the_selected_ground_and_the_others_muted() {
    let (a, d1) = shell("sleep 30");
    let (b, d2) = shell("sleep 30");
    let mut rt = panel(1600.0, true, move |s| {
        s.terminal.tabs.push(a.into());
        s.terminal.tabs.push(b.into());
        s.terminal.active = 1;
    });
    let open = info(&rt, "terminal-tab-1");
    let other = info(&rt, "terminal-tab-0");
    assert!(same(open.fill, hex("#1e2223")), "{:?}", open.fill);
    assert!(other.fill.a < 1e-3);
    assert!(open.rect[2] <= 220.0 + 0.5);
    let ink = |rt: &rune::Runtime<State>, tab: &rune::ElementInfo| {
        rt.elements().into_iter().find(|e| e.text.is_some() && e.rect[0] >= tab.rect[0] && e.rect[0] < tab.rect[0] + tab.rect[2] && e.rect[1] >= tab.rect[1] && e.rect[1] < tab.rect[1] + tab.rect[3]).and_then(|e| e.text_color).unwrap()
    };
    assert!(same(ink(&rt, &open), hex("#f2efe9")));
    assert!(same(ink(&rt, &other), hex("#8b9190")));
    let words = rt.elements().into_iter().find(|e| e.text.is_some() && e.rect[1] >= open.rect[1] && e.rect[0] >= open.rect[0] && e.rect[0] < open.rect[0] + open.rect[2]).unwrap();
    assert!((words.rect[0] - open.rect[0] - 8.0).abs() < 0.5, "8 of padding");
    let strip = info(&rt, "terminal-tabs");
    assert!((strip.border_width - 1.0).abs() < 1e-3 || rt.instances.iter().any(|i| (i.rect[1] - (strip.rect[1] + strip.rect[3] - 1.0)).abs() < 0.75 && (i.rect[3] - 1.0).abs() < 0.1), "a hairline under the strip");
    rt.state.terminal.tabs.clear();
    for d in [d1, d2] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// TerminalPanel.tsx:86-94: closing the open tab opens the last one left (`next.at(-1)`); closing one before the open
/// tab keeps the same tab open.
#[test]
fn closing_the_open_tab_opens_the_last_and_closing_another_keeps_the_open_one() {
    let mut s = State::default();
    let mut dirs = vec![];
    for name in ["a", "b", "c", "d"] {
        let (t, dir) = shell("sleep 30");
        s.terminal.tabs.push(t.into());
        s.terminal.meta.push(crate::terminal_panel::TabMeta { shell: name.into(), exit_written: false });
        dirs.push(dir);
    }
    s.terminal.active = 2;
    crate::terminal_panel::close_tab(&mut s, 0);
    super::wait_closed(&mut s);
    assert_eq!(s.terminal.meta[s.terminal.active].shell, "c", "the same tab stays open");
    let open = s.terminal.active;
    crate::terminal_panel::close_tab(&mut s, open);
    super::wait_closed(&mut s);
    assert_eq!(s.terminal.meta[s.terminal.active].shell, "d", "the last tab left opens");
    s.terminal.active = 0;
    crate::terminal_panel::close_tab(&mut s, 0);
    super::wait_closed(&mut s);
    assert_eq!(s.terminal.meta[s.terminal.active].shell, "d");
    s.terminal.tabs.clear();
    for d in dirs {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// `.lc-terminal__message` (shell.css:24668): 12 of padding, 13 in secondary ink (tokens.css:259 `#c7c3bc`); an error is
/// an alert (TerminalPanel.tsx:97).
#[test]
fn the_message_and_an_error_are_secondary_at_thirteen_with_twelve_of_padding() {
    let rt = panel(1600.0, true, |s| s.terminal.error = Some("Choose a project folder first. Your terminals are unchanged.".into()));
    let error = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Choose a project folder first. Your terminals are unchanged.")).expect("the error");
    assert_eq!(error.role, "alert");
    assert!(same(error.text_color.unwrap(), hex("#c7c3bc")));
    assert_eq!(type_::BODY.size, 13.0);
    let empty = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Open a terminal with +. New tabs use the conversation’s folder.")).expect("the empty words");
    assert!(same(empty.text_color.unwrap(), hex("#c7c3bc")));
    let p = info(&rt, "terminal-panel").rect;
    assert!((empty.rect[0] - (p[0] + 1.0 + 12.0)).abs() < 0.5, "12 of padding: {:?}", empty.rect);
}

/// TerminalPanel.tsx:146: a shell's end is written into its own screen as `[Shell exited: N]`, not drawn below it.
#[test]
fn a_shell_that_ends_says_so_in_its_own_screen() {
    let (t, dir) = shell("exit 3");
    let mut s = State::default();
    s.terminal.tabs.push(t.into());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.terminal.tabs[0].exit.is_none() || !s.terminal.meta.first().is_some_and(|m| m.exit_written) {
        crate::terminal_panel::poll(&mut s);
        assert!(std::time::Instant::now() < deadline, "the shell never ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let words = crate::invariants::lock(&s.terminal.tabs[0].screen).screen().contents();
    assert!(words.contains("[Shell exited: 3]"), "{words:?}");
    crate::terminal_panel::poll(&mut s);
    let again = crate::invariants::lock(&s.terminal.tabs[0].screen).screen().contents();
    assert_eq!(again.matches("[Shell exited: 3]").count(), 1, "once");
    let rt = panel(1600.0, true, move |st| st.terminal.tabs = std::mem::take(&mut s.terminal.tabs));
    assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Process exited"))));
    let _ = std::fs::remove_dir_all(dir);
}

/// TerminalPanel.tsx:115 `fontSize: 13`, `fontFamily: --lc-font-mono`; `.lc-terminal__screen { padding: 8px }`
/// (shell.css:24667): the first cell sits 8 inside the screen.
#[test]
fn the_screen_is_the_code_font_at_thirteen_eight_inside_its_edges() {
    assert_eq!(type_::TERMINAL_SCREEN.size, 13.0);
    assert_eq!(type_::TERMINAL_SCREEN.family, rune::Family::Mono);
    let rt = panel(1600.0, true, |s| s.terminal.preview = Some(preview(b"hello")));
    let screen = info(&rt, "terminal-screen").rect;
    let h = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("h")).expect("the first cell");
    assert!((h.rect[0] - screen[0] - 8.0).abs() < 0.5 && (h.rect[1] - screen[1] - 8.0).abs() < 0.5, "{:?} in {:?}", h.rect, screen);
}

/// TerminalPanel.tsx:16-19: the sixteen base colours from the theme, painted as cell grounds (SGR 40-47, 100-107).
/// tokens.css dark: bg-app #0b0d0e (:205), red #e4685d (:309), green #7fc97f (:290), amber #e9b949 (:300), blue
/// #6ea8fe (:295), violet #ba96f0 (:314), text-secondary #c7c3bc (:259), muted #8b9190 (:260), primary #f2efe9 (:255).
#[test]
fn the_sixteen_terminal_colours_are_the_themes() {
    let want = [
        "#0b0d0e", "#e4685d", "#7fc97f", "#e9b949", "#6ea8fe", "#ba96f0", "#6ea8fe", "#c7c3bc",
        "#8b9190", "#e4685d", "#7fc97f", "#e9b949", "#6ea8fe", "#ba96f0", "#6ea8fe", "#f2efe9",
    ];
    let mut bytes = Vec::new();
    for n in 0..16u8 {
        let sgr = if n < 8 { 40 + n as u32 } else { 100 + n as u32 - 8 };
        bytes.extend(format!("\x1b[{sgr}m{}", (b'a' + n) as char).into_bytes());
    }
    bytes.extend(b"\x1b[0m\x1b[?25l");
    let rt = panel(1600.0, true, move |s| s.terminal.preview = Some(preview(&bytes)));
    for (n, want) in want.iter().enumerate() {
        let letter = ((b'a' + n as u8) as char).to_string();
        let cell = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(letter.as_str())).unwrap();
        assert!(same(cell.fill, hex(want)), "colour {n}: {:?}, Electron's {want}", cell.fill);
    }
}

/// TerminalPanel.tsx:15: the cursor is primary (tokens.css:255 `#f2efe9`), its letter on the chrome ground; a selection
/// is the selected ground (tokens.css:226 `#1e2223`) with primary letters.
#[test]
fn the_cursor_is_primary_and_a_selection_has_primary_letters() {
    let rt = panel(1600.0, true, |s| s.terminal.preview = Some(preview(b"\x1b[31mab")));
    let cursor = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(" ") && same(e.fill, hex("#f2efe9"))).expect("the cursor cell");
    assert!(same(cursor.fill, hex("#f2efe9")));
    let (t, dir) = shell("printf 'xy'; sleep 30");
    wait_for(&t.screen, "xy");
    let rt = panel(1600.0, true, move |s| {
        s.terminal.tabs.push(t.into());
        s.terminal.selection = Some((0, 1));
    });
    let x = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("x")).unwrap();
    assert!(same(x.fill, hex("#1e2223")), "{:?}", x.fill);
    assert!(same(x.text_color.unwrap(), hex("#f2efe9")));
    let _ = std::fs::remove_dir_all(dir);
}

/// TerminalPanel.tsx:118-125: an HTTP(S) address in the screen is a link; any other kind is refused in Electron's words.
#[test]
fn links_in_the_screen_are_found_and_only_http_opens() {
    let line: Vec<String> = "see https://example.com/a. ok".chars().map(|c| if c == ' ' { String::new() } else { c.to_string() }).collect();
    assert_eq!(crate::terminal_panel::links_in(&line), vec![(4, 24, "https://example.com/a".to_owned())]);
    let mut s = State::default();
    crate::terminal_panel::open_link(&mut s, "file:///etc/passwd", &mut Tx::default());
    assert_eq!(s.terminal.error.as_deref(), Some("Only HTTP and HTTPS links can open from a terminal. Your shell is unchanged."));
}

/// TerminalPanel.tsx:130-143: Copy is taken only while something is selected; with nothing selected, Ctrl+C reaches the
/// shell as its interrupt character.
#[test]
fn ctrl_c_with_nothing_selected_goes_to_the_shell() {
    let (t, dir) = shell("stty raw -echo; printf ready; head -c 1 | od -An -tx1 > got");
    wait_for(&t.screen, "ready");
    let mut s = State::default();
    s.terminal.open = true;
    s.terminal.tabs.push(t.into());
    let mut rt = rune::Runtime::new(s, |s, _| crate::terminal_panel::view(s, &Palette::new(true)), (1200.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("terminal-screen").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let board = rune::clipboard::memory();
    board.set_text("before");
    rt.use_clipboard(&board);
    rt.key(KeyEvent { key: Key::Command('c'), mods: rune::Mods { ctrl: true, cmd: true, ..Default::default() } });
    rt.frame(0.032);
    let got = dir.join("got");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::fs::read_to_string(&got).map(|s| s.trim().is_empty()).unwrap_or(true) {
        assert!(std::time::Instant::now() < deadline, "the shell never got the key");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(std::fs::read_to_string(&got).unwrap().trim(), "03", "the interrupt character");
    assert_eq!(board.text().map(|t| t.to_string()), Some("before".to_owned()), "nothing was copied");
    rt.state.terminal.tabs.clear();
    let _ = std::fs::remove_dir_all(dir);
}

/// xterm scrolls its scrollback under the wheel (TerminalPanel.tsx:115 `scrollback: 10_000`); the screen takes the
/// wheel and moves back through it.
#[test]
fn the_wheel_moves_through_the_scrollback() {
    let (t, dir) = shell("seq 1 300; printf done; sleep 30");
    wait_for(&t.screen, "done");
    let screen = t.screen.clone();
    let mut rt = panel(1600.0, true, move |s| s.terminal.tabs.push(t.into()));
    let e = info(&rt, "terminal-screen");
    rt.pointer_move(e.rect[0] + 40.0, e.rect[1] + 40.0);
    rt.wheel_xy(e.rect[0] + 40.0, e.rect[1] + 40.0, 0.0, 200.0);
    rt.frame(0.016);
    assert!(crate::invariants::lock(&screen).screen().scrollback() > 0, "the wheel went back through the scrollback");
    rt.state.terminal.tabs.clear();
    let _ = std::fs::remove_dir_all(dir);
}

/// shell.css:9834-9841 (`.lc-shell.is-compact.has-viewer .lc-viewer`): in the compact layout the panel floats over the
/// right edge, top to bottom, with the drawer's shadow (tokens.css:594 `-18px 0 40px`).
#[test]
fn in_the_compact_layout_the_panel_floats_on_the_right_with_the_drawers_shadow() {
    let rt = panel(1100.0, true, |s| s.layout_compact.set(true));
    let p = info(&rt, "terminal-panel").rect;
    let left = info(&rt, "left-of-panel").rect;
    assert!((left[2] - 1100.0).abs() < 0.5, "out of the flow: the page keeps the whole width");
    assert!((p[0] + p[2] - 1100.0).abs() < 0.5 && p[1].abs() < 0.5 && (p[3] - 700.0).abs() < 0.5, "pinned right, top to bottom: {p:?}");
    let shadows = look(true).t.shadows("shadow-drawer");
    assert_eq!((shadows[0].x, shadows[0].y, shadows[0].blur), (-18.0, 0.0, 40.0));
}

#[cfg(unix)]
#[test]
fn job228_a_program_asks_and_the_real_terminal_cell_sends_its_mouse_edges() {
    // Complete status query, then enable SGR press/release and wait for a click
    // at cell 3,4. No external program except the shell's own stty and dd.
    let(t,dir)=shell("stty raw -echo; printf '\\033[5n'; r=$(dd bs=1 count=4 2>/dev/null); [ \"$r\" = \"$(printf '\\033[0n')\" ] || exit 4; printf '\\033[?1000;1006hREADY'; a=$(dd bs=1 count=9 2>/dev/null); b=$(dd bs=1 count=9 2>/dev/null); [ \"$a\" = \"$(printf '\\033[<0;3;4M')\" ] && [ \"$b\" = \"$(printf '\\033[<0;3;4m')\" ] && printf 'PRIMARY RECEIVED'; a=$(dd bs=1 count=9 2>/dev/null); b=$(dd bs=1 count=9 2>/dev/null); [ \"$a\" = \"$(printf '\\033[<2;3;4M')\" ] && [ \"$b\" = \"$(printf '\\033[<2;3;4m')\" ] && printf 'CLICK RECEIVED'");
    let screen=t.screen.clone();
    wait_for(&screen,"READY");
    let mut rt=Box::new(panel(1219.0,true,|s|s.terminal.tabs.push(t.into())));
    for _ in 0..4{rt.frame(0.016);}
    let (cw,ch)=cell_size();
    let [x,y]=rt.state.terminal.origin;
    let point=(x+2.5*cw,y+3.5*ch);
    rt.pointer_down(point.0,point.1);rt.frame(0.016);
    rt.pointer_up(point.0,point.1);rt.frame(0.016);
    wait_for(&screen,"PRIMARY RECEIVED");
    rt.secondary_down(point.0,point.1);rt.frame(0.016);
    rt.secondary_up(point.0,point.1);rt.frame(0.016);
    wait_for(&screen,"CLICK RECEIVED");
    assert!(rt.state.terminal.selection.is_none());
    drop(rt);let _=std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn job228_reporting_off_or_platform_selection_modifier_does_not_send_mouse_input() {
    for enabled in [false,true] {
        let script=if enabled{"stty raw -echo; printf '\\033[?1002;1006hREADY'; r=$(dd bs=1 count=1 2>/dev/null); [ \"$r\" = x ] && printf 'ONLY KEY'"}else{"stty raw -echo; printf READY; r=$(dd bs=1 count=1 2>/dev/null); [ \"$r\" = x ] && printf 'ONLY KEY'"};
        let(t,dir)=shell(script);
        let screen=t.screen.clone();wait_for(&screen,"READY");
        let mut rt=Box::new(panel(1219.0,true,|s|s.terminal.tabs.push(t.into())));
        for _ in 0..4{rt.frame(0.016);}
        let (cw,ch)=cell_size();let[x,y]=rt.state.terminal.origin;
        if enabled{
            // Native host uses the same modifier receipt as a pointer event.
            rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods{shift:!cfg!(target_os="macos"),alt:cfg!(target_os="macos"),..Default::default()}));rt.frame(0.016);
        }
        rt.pointer_down(x+0.5*cw,y+0.5*ch);rt.frame(0.016);
        rt.pointer_move(x+3.5*cw,y+0.5*ch);rt.frame(0.016);
        rt.pointer_up(x+3.5*cw,y+0.5*ch);rt.frame(0.016);
        assert!(rt.state.terminal.selection.is_some(),"drag selected words instead of reporting");
        rt.physical_input(rune::PhysicalInput::Modifiers(Default::default()));rt.frame(0.016);
        rt.key(Key::Text("x".into()).into());rt.frame(0.016);
        wait_for(&screen,"ONLY KEY");
        drop(rt);let _=std::fs::remove_dir_all(dir);
    }
}

#[cfg(unix)]
#[test]
fn job228_osc_reports_the_actual_drawn_theme_after_a_theme_change() {
    fn report(dark:bool,n:u8)->String{
        let l=look(dark);
        let named=if n==11{"bg-chrome"}else{"text-primary"};
        let hex=l.c(named).hex();
        let[r,g,b]=[&hex[1..3],&hex[3..5],&hex[5..7]];
        format!("\\033]{n};rgb:{r}{r}/{g}{g}/{b}{b}\\033\\\\")
    }
    let mut script="stty raw -echo; printf READY; ".to_owned();
    for dark in [true,false]{
        script.push_str("r=$(dd bs=1 count=1 2>/dev/null); [ \"$r\" = x ] || exit 4; printf '\\033]10;?;?;?\\007'; ");
        for n in [10,11,12]{
            script.push_str(&format!("r=$(dd bs=1 count=25 2>/dev/null); [ \"$r\" = \"$(printf '{}')\" ] || exit 5; ",report(dark,n)));
        }
        script.push_str(if dark{"printf DARK; "}else{"printf LIGHT; "});
    }
    let(t,dir)=shell(&script);
    let screen=t.screen.clone();wait_for(&screen,"READY");
    let mut rt=Box::new(panel(1219.,true,|s|s.terminal.tabs.push(t.into())));
    for _ in 0..4{rt.frame(0.016);}
    rt.key(Key::Text("x".into()).into());rt.frame(0.016);
    wait_for(&screen,"DARK");
    WINDOW.with(|c|c.set((1219.,false)));
    rt.update(|_,_|{});rt.frame(0.016);
    rt.key(Key::Text("x".into()).into());rt.frame(0.016);
    wait_for(&screen,"LIGHT");
    drop(rt);let _=std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn job228_reporting_drag_and_wheel_go_to_the_program_not_local_scrollback() {
    let(t,dir)=shell("stty raw -echo; printf '\\033[?1002;1006hREADY'; a=$(dd bs=1 count=9 2>/dev/null); b=$(dd bs=1 count=10 2>/dev/null); c=$(dd bs=1 count=9 2>/dev/null); d=$(dd bs=1 count=10 2>/dev/null); [ \"$a\" = \"$(printf '\\033[<0;3;4M')\" ] && [ \"$b\" = \"$(printf '\\033[<32;4;4M')\" ] && [ \"$c\" = \"$(printf '\\033[<0;4;4m')\" ] && [ \"$d\" = \"$(printf '\\033[<64;4;4M')\" ] && printf 'DRAG AND WHEEL'");
    let screen=t.screen.clone();wait_for(&screen,"READY");
    let mut rt=Box::new(panel(1219.,true,|s|s.terminal.tabs.push(t.into())));
    for _ in 0..4{rt.frame(0.016);}
    let (cw,ch)=cell_size();let[x,y]=rt.state.terminal.origin;
    let point=(x+2.5*cw,y+3.5*ch);let next=(x+3.5*cw,y+3.5*ch);
    rt.pointer_down(point.0,point.1);rt.frame(0.016);
    rt.pointer_move(next.0,next.1);rt.frame(0.016);
    rt.pointer_up(next.0,next.1);rt.frame(0.016);
    rt.wheel_xy(next.0,next.1,0.,ch*2.);rt.frame(0.016);
    wait_for(&screen,"DRAG AND WHEEL");
    assert!(rt.state.terminal.selection.is_none());
    assert_eq!(crate::invariants::lock(&screen).screen().scrollback(),0);
    drop(rt);let _=std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn job228_mouse_release_outside_the_grid_reaches_the_program_at_the_clamped_corner() {
    let(t,dir)=shell("stty raw -echo; printf '\\033[?1000;1006hREADY'; a=$(dd bs=1 count=9 2>/dev/null); b=$(dd bs=1 count=9 2>/dev/null); [ \"$a\" = \"$(printf '\\033[<0;3;4M')\" ] && [ \"$b\" = \"$(printf '\\033[<0;1;1m')\" ] && printf 'OUTSIDE RELEASE'");
    let screen=t.screen.clone();wait_for(&screen,"READY");
    let mut rt=Box::new(panel(1219.,true,|s|s.terminal.tabs.push(t.into())));
    for _ in 0..4{rt.frame(0.016);}
    let(cw,ch)=cell_size();let[x,y]=rt.state.terminal.origin;
    rt.pointer_down(x+2.5*cw,y+3.5*ch);rt.frame(0.016);
    rt.pointer_move(x-20.,y-20.);rt.frame(0.016);
    rt.pointer_up(x-20.,y-20.);rt.frame(0.016);
    wait_for(&screen,"OUTSIDE RELEASE");
    assert!(rt.state.terminal.selection.is_none());
    drop(rt);let _=std::fs::remove_dir_all(dir);
}

/// MouseService.ts:29-40 holds both far edges too: a release past the right and bottom is the last cell, not one the
/// program does not have.
#[cfg(unix)]
#[test]
fn a_mouse_release_past_the_far_corner_reaches_the_program_as_the_last_cell() {
    let (t, dir) = shell("stty raw -echo; printf '\\033[?1000;1006hREADY'; dd bs=1 count=9 >/dev/null 2>&1; r=; while :; do c=$(dd bs=1 count=1 2>/dev/null); r=$r$c; [ \"$c\" = m ] && break; done; printf '\\033[2J\\033[HGOT %s END' \"${r#?}\"");
    let screen = t.screen.clone();
    wait_for(&screen, "READY");
    let mut rt = Box::new(panel(1219., true, |s| s.terminal.tabs.push(t.into())));
    for _ in 0..4 { rt.frame(0.016); }
    let (cw, ch) = cell_size();
    let [x, y] = rt.state.terminal.origin;
    let (rows, cols) = { let p = crate::invariants::lock(&screen); let (r, c) = p.screen().size(); (r.get(), c.get()) };
    let past = (x + f32::from(cols) * cw + 40., y + f32::from(rows) * ch + 40.);
    rt.pointer_down(x + 2.5 * cw, y + 3.5 * ch);
    rt.frame(0.016);
    rt.pointer_move(past.0, past.1);
    rt.frame(0.016);
    rt.pointer_up(past.0, past.1);
    rt.frame(0.016);
    wait_for(&screen, "END");
    let got = crate::invariants::lock(&screen).screen().contents();
    assert!(got.contains(&format!("GOT [<0;{cols};{rows}m END")), "{got}");
    drop(rt);
    let _ = std::fs::remove_dir_all(dir);
}

/// A button held in one terminal while another comes to the front: the one now shown never hears it let go.
#[cfg(unix)]
#[test]
fn a_mouse_release_is_never_sent_to_another_terminal() {
    let (first, first_dir) = shell("stty raw -echo; printf '\\033[?1000;1006hREADY'; sleep 30");
    let (second, second_dir) = shell("stty raw -echo; printf '\\033[?1000;1006hREADY'; r=$(dd bs=1 count=1 2>/dev/null); [ \"$r\" = x ] && printf 'ONLY KEY' || printf 'SOMETHING ELSE'; sleep 30");
    let (one, two) = (first.screen.clone(), second.screen.clone());
    wait_for(&one, "READY");
    wait_for(&two, "READY");
    let mut rt = Box::new(panel(1219., true, |s| {
        for t in [first, second] {
            s.terminal.tabs.push(t.into());
            s.terminal.meta.push(crate::terminal_panel::TabMeta { shell: "sh".into(), exit_written: false });
        }
        s.terminal.active = 0;
    }));
    for _ in 0..4 { rt.frame(0.016); }
    let (cw, ch) = cell_size();
    let [x, y] = rt.state.terminal.origin;
    rt.pointer_down(x + 2.5 * cw, y + 3.5 * ch);
    rt.frame(0.016);
    assert!(rt.state.terminal.mouse_capture.is_some(), "the first terminal has the button");
    rt.update(|s, _| s.terminal.active = 1);
    rt.frame(0.016);
    rt.pointer_up(x + 2.5 * cw, y + 3.5 * ch);
    rt.frame(0.016);
    assert!(rt.state.terminal.mouse_capture.is_none(), "and it is let go");
    rt.state.terminal.tabs[1].term.as_mut().unwrap().input(b"x").unwrap();
    wait_for(&two, "ONLY KEY");
    rt.state.terminal.tabs.clear();
    drop(rt);
    for dir in [first_dir, second_dir] { let _ = std::fs::remove_dir_all(dir); }
}

/// A click on an address belongs to the program while it reads the mouse, and opens the address otherwise.
#[cfg(unix)]
#[test]
fn a_link_opens_only_where_the_program_is_not_reading_the_mouse() {
    for reporting in [false, true] {
        let mouse = if reporting { "\\033[?1000;1006h" } else { "" };
        let (t, dir) = shell(&format!("stty raw -echo; printf '{mouse}https://example.com/a READY'; sleep 30"));
        let screen = t.screen.clone();
        wait_for(&screen, "READY");
        let mut rt = Box::new(panel(1219.0, true, |s| s.terminal.tabs.push(t.into())));
        for _ in 0..4 { rt.frame(0.016); }
        let ((cw, ch), [x, y]) = (cell_size(), rt.state.terminal.origin);
        rt.pointer_down(x + 4.5 * cw, y + 0.5 * ch);
        rt.frame(0.016);
        rt.pointer_up(x + 4.5 * cw, y + 0.5 * ch);
        rt.frame(0.016);
        let opened: &[&str] = if reporting { &[] } else { &["https://example.com/a"] };
        assert_eq!(rt.take_url_requests(), opened, "reporting {reporting}");
        drop(rt);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The same, where the press has to move the open tab: the third tab is open, the first closes, and a press on the
/// middle one opens the middle one. Gone by its number, it would stay on the third (F3208).
#[test]
fn a_press_moves_to_the_tab_it_was_on_after_one_before_it_closed() {
    let mut dirs = vec![];
    let mut rt = panel(1600.0, true, |s| {
        for _ in 0..3 {
            let (t, dir) = shell("sleep 30");
            s.terminal.tabs.push(t.into());
            dirs.push(dir);
        }
        s.terminal.active = 2;
    });
    let middle = rt.state.terminal.tabs[1].screen.clone();
    let (x, y) = rt.find("terminal-tab-1").expect("the middle tab");
    rt.state.terminal.tabs.remove(0);
    rt.state.terminal.active = 1;
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let open = &rt.state.terminal.tabs[rt.state.terminal.active];
    assert!(std::sync::Arc::ptr_eq(&open.screen, &middle), "the press opened the tab it was on");
    rt.state.terminal.tabs.clear();
    for dir in dirs {
        let _ = std::fs::remove_dir_all(dir);
    }
}
