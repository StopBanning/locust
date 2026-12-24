use super::*;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("locust-viewer-chrome-{}-{}",
            std::process::id(), locust_core::invariants::unique_nanos()));
        std::fs::create_dir(&p).unwrap();
        std::fs::write(p.join("plan.md"), "# Plan\n\nKeep the original read route.\n").unwrap();
        Self(p)
    }
}
impl Drop for Folder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn real_window(dark: bool, alternate: bool, width: f32) -> (Folder, Folder, rune::Runtime<State>) {
    let thread = Folder::new();
    let changed_file = Folder::new();
    let mut s = State::default();
    if dark { crate::scenes::thread_rich_scene(&mut s); }
    else { crate::scenes::thread_rich_light_scene(&mut s); }
    s.ledger.as_mut().unwrap().header.folder = Some(thread.0.to_string_lossy().into_owned());
    if alternate {
        // The file-card route may have a different established folder than
        // the shown teammate. Exercise its distinct install_view call.
        crate::activity_drawers::open_in_folder(&mut s, changed_file.0.to_str(), "plan.md", "fixture");
    } else {
        open_file(&mut s, FileTarget { path: "plan.md".into(), start: 0, end: 0 });
    }
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::with_text(s, crate::view, (width, 800.0), rune::Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
    for _ in 0..6 { rt.frame(0.016); }
    (thread, changed_file, rt)
}

fn nearly(a: f32, b: f32) {
    assert!((a - b).abs() < 0.35, "actual {a} vs Electron {b}");
}

fn pick(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no mounted {key}"))
}

// case: FileViewer.tsx:145–155,186–206, shell.css:20896–20903,21152–21190,
// tokens.css:655, from both routes which hand the file to the actual viewer.
#[test]
fn both_real_file_opens_draw_the_wide_viewer_and_icon_only_head() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    assert!(css.contains("width: var(--lc-viewer-width);"));
    let clamp = tokens.split_once("--lc-viewer-width: clamp(").unwrap().1.split_once(");").unwrap().0;
    let limits: Vec<_> = clamp.split(", ").map(|s| s.trim_end_matches("px").trim_end_matches("vw").parse::<f32>().unwrap()).collect();
    for (dark, alternate) in [(true, false), (false, true)] {
        let (thread, changed, mut rt) = real_window(dark, alternate, 1219.0);
        let pane = pick(&rt, "file-reader");
        let head = pick(&rt, "file-reader/head");
        let file = pick(&rt, "file-reader/name");
        let title_icon = pick(&rt, "file-reader/icon");
        nearly(pane.rect[2], (1219.0 * limits[1] * 0.01).clamp(limits[0], limits[2]));
        nearly(pane.rect[0] + pane.rect[2], 1219.0);
        assert_eq!(pane.fill, crate::look::tokens(dark).color("bg-chrome"));
        assert_eq!(file.text.as_deref(), Some("plan.md"));
        let folder = if alternate { &changed.0 } else { &thread.0 };
        assert_eq!(file.help.as_deref(), Some(folder.join("plan.md").to_string_lossy().as_ref()));
        assert!(title_icon.rect[0] < file.rect[0]);
        let rules = css.split_once(".lc-viewer__action,\n.lc-viewer__close {").unwrap().1.split_once('}').unwrap().0;
        let inset: f32 = rules.split_once("padding: ").unwrap().1.split_once("px;").unwrap().0.parse().unwrap();
        let tsx = include_str!("../../../desktop/src/renderer/src/components/FileViewer.tsx");
        let glyph_px: f32 = tsx.split_once("<Icon name=\"folder\" size={").unwrap().1.split_once('}').unwrap().0.parse().unwrap();
        for (key, label) in [("file-reader/reveal", "Show it in the file manager"),
            ("file-reader/save", "Save a copy…"), ("file-reader/close", "Close the file")] {
            let button = pick(&rt, key);
            nearly(button.rect[2], glyph_px + inset * 2.0);
            nearly(button.rect[3], glyph_px + inset * 2.0);
            assert_eq!(button.label.as_deref(), Some(label));
            assert!(button.rect[1] >= head.rect[1] && button.rect[1] + button.rect[3] <= head.rect[1] + head.rect[3]);
        }
        assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("file-reader/menu/"))));
        assert!(rt.find("file-reader/prose").is_some(), "the real read still reaches the viewer");
        // FileViewer.tsx:153: secondary-click, then copy the original opened
        // path. The other route must not copy the same filename under thread.
        let (x, y) = rt.find("file-reader/name").unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.25);
        let (x, y) = rt.find("row-menu-item-copy-path").expect("the shared file menu");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.25);
        assert_eq!(rt.copy_request.as_deref(), Some(folder.join("plan.md").to_string_lossy().as_ref()));

        let (x, y) = rt.find("file-reader/close").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.25);
        assert!(rt.state.file_view.is_none());
    }
}

// case: shell.css:9816–9842 and tokens.css:655: in compact, reserve one
// right inset and place the viewer at the right edge without flexing it down.
#[test]
fn the_compact_file_viewer_uses_the_same_minimum_at_the_right_edge() {
    let viewport = 914.0;
    let (_thread, _changed, rt) = real_window(true, false, viewport);
    let css = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let minimum: f32 = css.split_once("--lc-viewer-width: clamp(").unwrap().1
        .split_once("px,").unwrap().0.parse().unwrap();
    let pane = pick(&rt, "file-reader");
    nearly(pane.rect[2], minimum);
    nearly(pane.rect[0] + pane.rect[2], viewport);
    assert!(rt.state.layout_compact.get());
}

// case: App.tsx:11180–11218,11398–11400: the FileViewer takes the side
// slot without altering the state of a panel it temporarily replaces.
#[test]
fn an_open_file_takes_the_shared_slot_until_it_is_closed() {
    let (_thread, _changed, mut rt) = real_window(true, false, 1219.0);
    rt.state.inspector_open = true;
    rt.state.background_runs.open = true;
    rt.invalidate();
    rt.frame(0.25);
    assert!(rt.find("file-reader").is_some());
    assert!(rt.find("inspector-panel").is_none());
    assert!(rt.find("background-runs-panel").is_none());

    let (x, y) = rt.find("file-reader/close").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.25);
    assert!(rt.find("file-reader").is_none());
    assert!(rt.find("background-runs-panel").is_some());
}

fn job182_a33_refusal_window(dark: bool) -> (Folder, rune::Runtime<State>) {
    let folder = Folder::new();
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    s.browser.initialized = true;
    s.ledger.as_mut().unwrap().header.folder = Some(folder.0.to_string_lossy().into_owned());
    s.appearance = Some(dark);
    open_file(&mut s, FileTarget { path: "notes/missing.md".into(), start: 0, end: 0 });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::with_text(s, crate::view, (1219.0, 800.0), rune::Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
    for _ in 0..6 { rt.frame(0.016); }
    (folder, rt)
}

fn job182_a33_has(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

// case: App.tsx:2344–2348,11168–11178; shell.css:21152–21190,21686–21695.
// The real refused read mounts one named status, not a document with file actions.
#[test]
fn job182_a33_refused_file_has_its_own_named_status_and_dismiss() {
    for dark in [true, false] {
        let (_folder, mut rt) = job182_a33_refusal_window(dark);
        let panel = pick(&rt, "file-reader/refused");
        assert_eq!(panel.role, "status");
        let name = pick(&rt, "file-reader/refused-name");
        assert_eq!(name.text.as_deref(), Some("Could not open missing.md"));
        let body = pick(&rt, "file-reader/refused-message");
        let tokens = crate::look::tokens(dark);
        let inset = tokens.px("space-5");
        nearly(body.rect[0] - panel.rect[0], inset + 1.0); // .lc-viewer border-left
        nearly(body.rect[1] - pick(&rt, "file-reader/head").rect[1] - pick(&rt, "file-reader/head").rect[3], inset);
        assert_eq!(body.text_color, Some(tokens.color("amber-text")));
        assert_eq!(body.text.as_deref(), Some(locust_core::text_files::NOT_THERE));
        for key in ["file-reader", "file-reader/reveal", "file-reader/save", "file-reader/register"] {
            assert!(!job182_a33_has(&rt, key), "{key} is only for a successful read");
        }
        let button = pick(&rt, "file-reader/dismiss");
        assert_eq!(button.label.as_deref(), Some("Dismiss"));
        let (x, y) = rt.find("file-reader/dismiss").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.25);
        assert!(!job182_a33_has(&rt, "file-reader/refused"));
        assert!(rt.state.file_view.is_none());
    }
}

// case: App.tsx:11168 only draws the refusal while neither competing panel is open.
#[test]
fn job182_a33_the_real_slot_hides_the_refusal_behind_browser_or_terminal() {
    let (_folder, mut rt) = job182_a33_refusal_window(true);
    assert!(job182_a33_has(&rt, "file-reader/refused"));
    for terminal in [true, false] {
        rt.update(|s, _| {
            s.terminal.open = terminal;
            crate::invariants::lock(&s.browser.host).open = !terminal;
        });
        rt.frame(0.25);
        assert!(!job182_a33_has(&rt, "file-reader/refused"), "terminal={terminal}");
        rt.update(|s, _| { s.terminal.open = false; crate::invariants::lock(&s.browser.host).open = false; });
        rt.frame(0.25);
        assert!(job182_a33_has(&rt, "file-reader/refused"), "the refusal remains until dismissed");
    }
}
