use super::*;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-inline-file-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("workspace/docs")).unwrap();
        std::fs::write(root.join("workspace/docs/guide.md"), "Made-up guide.").unwrap();
        Self(root)
    }
    fn folder(&self) -> PathBuf { self.0.join("workspace") }
}
impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

const VIEW: (f32, f32) = (920.0, 640.0);
fn mount(root: &Path, body: &'static str) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::reviews_handed_scene(&mut s);
    s.ledger.as_mut().unwrap().header.folder = Some(root.to_string_lossy().into_owned());
    s.status = body.to_owned();
    let mut rt = rune::Runtime::new(s, |s, _| {
        let p = Palette::new(true);
        col().w_full().h_full().padding(30.0)
            .child(reply_markdown_for_tests(s, &s.status, &p))
            .children(crate::context_menu::view(s, &p, VIEW, None))
    }, VIEW, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn right_click(rt: &mut rune::Runtime<State>, words: &str) {
    let [x, y, w, h] = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().map(str::trim) == Some(words)).expect("inline Markdown is drawn").rect;
    // A one-span paragraph can have the column's whole width, so hit close to its leading glyph, not box centre.
    let (x, y) = (x + w.min(40.0) * 0.5, y + h * 0.5);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
}

fn pick(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect("the real shared menu offers the choice");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn choices(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.role == "menuitem").filter_map(|e| e.label).collect()
}

// case: apps/desktop/src/renderer/src/components/ThreadItems.tsx:282–290; App.tsx:2823–2864; shared/file-menu.ts:112–134.
#[test]
fn right_clicking_inline_markdown_code_opens_the_shared_file_menu_in_order() {
    let scratch = Scratch::new();
    let mut rt = mount(&scratch.folder(), "`docs/guide.md`");
    right_click(&mut rt, "docs/guide.md");
    assert!(rt.find("row-menu").is_some(), "right-clicking an inline path opens the shared file menu");
    let mut wanted = vec!["Add to my next message"];
    let editors = locust_core::installed_editors::installed_editors();
    if editors.iter().any(|e| e.id.as_str() == "vscode") { wanted.push("Open in VS Code"); }
    if editors.iter().any(|e| e.id.as_str() == "cursor") { wanted.push("Open in Cursor"); }
    wanted.extend(["Open in the default app",
        match locust_core::installed_editors::this_platform() {
            "darwin" => "Show in Finder", "linux" => "Show in the file manager", _ => "Show in Explorer",
        }, "Copy path", "Copy relative path", "Copy file name"]);
    assert_eq!(choices(&rt), wanted);
    pick(&mut rt, "row-menu-item-copy-relative-path");
    let expected = crate::file_menu::system_path("docs/guide.md", locust_core::installed_editors::this_platform());
    assert_eq!(rt.copy_request.take().as_deref(), Some(expected.as_str()), "Copy relative path copies the path under the captured folder");
    assert!(rt.state.row_menu.is_none());
}

// case: apps/desktop/src/renderer/src/components/ThreadItems.tsx:287; shared/file-menu.ts:100–134.
#[test]
fn prose_and_nonpath_code_do_not_open_the_menu_and_an_outside_path_is_copy_only() {
    let scratch = Scratch::new();
    let mut rt = mount(&scratch.folder(), "docs/guide.md\n\n`README.md`\n\n`../outside.md`");
    right_click(&mut rt, "docs/guide.md");
    assert!(rt.state.row_menu.is_none(), "plain prose is not an inline-code file control");
    right_click(&mut rt, "README.md");
    assert!(rt.state.row_menu.is_none(), "code without a path separator is not a file control");
    right_click(&mut rt, "../outside.md");
    assert_eq!(choices(&rt), ["Copy path", "Copy relative path", "Copy file name"], "outside paths have only Electron's copy choices");
}

// case: apps/desktop/src/renderer/src/App.tsx:2834–2837 and 2855–2858; the file attaches to the same conversation only.
#[test]
fn pressing_attach_uses_the_open_conversation_but_not_a_new_draft_after_the_menu_was_drawn() {
    let scratch = Scratch::new();
    let mut rt = mount(&scratch.folder(), "`docs/guide.md`");
    right_click(&mut rt, "docs/guide.md");
    pick(&mut rt, "row-menu-item-add-to-my-next-message");
    assert_eq!(rt.state.attached.len(), 1, "explicit menu press attached the selected file");
    assert!(Path::new(&rt.state.attached[0]).ends_with("docs/guide.md"));
    let mut stale = mount(&scratch.folder(), "`docs/guide.md`");
    right_click(&mut stale, "docs/guide.md");
    stale.update(|s, _| s.ledger.as_mut().unwrap().conversation.conversation_id = Some("other-conversation".into()));
    stale.frame(0.016);
    pick(&mut stale, "row-menu-item-add-to-my-next-message");
    assert!(stale.state.attached.is_empty(), "a stale menu may not write to the new conversation's draft");
}

// case: apps/desktop/src/renderer/src/App.tsx:2855–2858; file open must still honour the folder at press time.
#[cfg(unix)]
#[test]
fn an_inline_file_symlink_cannot_attach_a_file_outside_its_conversation() {
    let scratch = Scratch::new();
    let outside = scratch.0.join("outside.md");
    std::fs::write(&outside, "private to the fixture").unwrap();
    let mut rt = mount(&scratch.folder(), "`docs/guide.md`");
    right_click(&mut rt, "docs/guide.md");
    // The offered path was safe; the target changes before this exact menu row is pressed.
    let path = scratch.folder().join("docs/guide.md");
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(outside, path).unwrap();
    pick(&mut rt, "row-menu-item-add-to-my-next-message");
    assert!(rt.state.attached.is_empty(), "an escape symlink is refused at press time");
    assert_eq!(rt.state.composer_note.as_deref(), Some("That file is outside the folders your teammates work in, so Locust will not open it."));
}

// App.tsx:2833–2835 injects the chosen path into the visible box;
// Composer.tsx:1378–1382 both attaches it and refocuses that field.
#[test]
fn a_file_attached_from_the_reply_menu_returns_the_real_message_keyboard() {
    let scratch = Scratch::new();
    let mut s = State::default();
    crate::scenes::reviews_handed_scene(&mut s);
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    let pane = s.ledger.as_mut().unwrap();
    pane.header.folder = Some(scratch.folder().canonicalize().unwrap().to_string_lossy().into_owned());
    pane.items = vec![
        ledger::Item::User("Read the guide.".into()),
        ledger::Item::Assistant { item_id: "reply".into(), text: "`docs/guide.md`".into(), r#final: true },
    ];
    pane.snapshot.items = pane.items.clone();
    pane.snapshot.peer_links.clear();
    s.draft.replace_text("Keep ");
    let mut rt = rune::Runtime::new(s, crate::view, (1200., 1200.), rune::Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    for _ in 0..12 { rt.frame(0.05); }
    right_click(&mut rt, "docs/guide.md");
    pick(&mut rt, "row-menu-item-add-to-my-next-message");
    assert_eq!(rt.state.attached.len(), 1);
    assert!(Path::new(&rt.state.attached[0]).ends_with("docs/guide.md"));
    assert_eq!(rt.state.draft.text, "Keep ");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("composer") && e.focused));
    rt.key(KeyEvent::from(Key::Text("typing".into()))); rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "Keep typing");
}
