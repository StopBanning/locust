//! Electron's `a-change-can-be-copied.test.tsx` through the thread's file rows (`activity_item` over an edit's patch):
//! the opened change's Copy (`review_changes::file_diff`, which reads `changes::File::after`) and the changed file's
//! row's Copy, each pressed and read off the clipboard request. Diffs and expected words are Electron's, written out.
use super::*;

const EDIT: &str = "--- a/src/cart.js\n+++ b/src/cart.js\n@@ -1,3 +1,3 @@\n function total(items) {\n-  return sum(items) * 2\n+  return sum(items)\n }\n@@ -10,2 +10,3 @@\n export { total }\n+export { sum }\n // end";
const CREATED: &str = "--- /dev/null\n+++ b/notes.md\n@@ -0,0 +1,2 @@\n+# Notes\n+First line";
const DELETED: &str = "--- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n";

thread_local! {
    /// What this test's thread draws: an edit's item, or one file's change.
    static DRAWN_ITEM: std::cell::RefCell<Option<ledger::Item>> = const { std::cell::RefCell::new(None) };
    static DRAWN_FILE: std::cell::RefCell<Option<locust_core::changes::File>> = const { std::cell::RefCell::new(None) };
}

fn draw_item(s: &State, _: &mut rune::Cx<State>) -> El {
    DRAWN_ITEM.with(|item| item.borrow().as_ref().map(|item| crate::activity_drawers::activity_item_for_thread(item, &Palette::new(true), s, "conv", Some("m_edit"))).unwrap_or_else(col))
}

fn draw_file(s: &State, _: &mut rune::Cx<State>) -> El {
    DRAWN_FILE.with(|file| file.borrow().as_ref().map(|file| crate::review_changes::file_diff(s, None, false, file, false, &Palette::new(true))).unwrap_or_else(col))
}

/// An edit's file rows drawn, the first opened, in a conversation whose turn ran in `folder`.
fn edited(patch: &str, folder: Option<&str>) -> rune::Runtime<State> {
    let item = ledger::Item::Tool {
        name: "edit".into(),
        summary: String::new(),
        detail: Box::new(ledger::ToolDetail {
            id: "c1".into(),
            patch: Some(locust_core::activity_entries::Patch { text: patch.into(), added: 0, removed: 0, truncated: false }),
            ..Default::default()
        }),
        status: ledger::Status::Done,
    };
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: folder.map(str::to_owned) });
    s.conversations.insert("tm".into(), Default::default());
    s.activity_open.insert("conv/c1/file/0".into(), true);
    let mut pane = crate::messages::a_page_runs_tests::pane(&s, "m_edit", Vec::new());
    pane.snapshot.turn_metas[0].cwd = folder.map(str::to_owned);
    s.ledger = Some(pane);
    DRAWN_ITEM.with(|drawn| *drawn.borrow_mut() = Some(item));
    let mut rt = rune::Runtime::new(s, draw_item, (900.0, 1200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn offered<T>(rt: &rune::Runtime<T>, label: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some(label)).and_then(|e| e.key)
}

/// The control labelled `label` pressed: what it asked the clipboard to hold.
fn pressed_copy<T>(rt: &mut rune::Runtime<T>, label: &str) -> Option<String> {
    let key = offered(rt, label).unwrap_or_else(|| panic!("{label} is offered"));
    let (x, y) = rt.find(&key).expect("drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.copy_request.take().as_deref().map(str::to_owned)
}

// case: gives the code as it reads after an edit: no signs, no removed lines, parts apart
#[test]
fn copying_an_edit_gives_the_code_after_it_with_parts_apart() {
    let mut rt = edited(EDIT, None);
    assert_eq!(
        pressed_copy(&mut rt, "Copy the new code in src/cart.js").as_deref(),
        Some(["function total(items) {", "  return sum(items)", "}", "", "export { total }", "export { sum }", "// end"].join("\n").as_str())
    );
}

// case: gives a new file whole, and nothing for a deleted one
#[test]
fn copying_a_new_file_gives_it_whole_and_a_deleted_one_offers_nothing() {
    // A new Markdown file's row opens as its document; its change, drawn, is where the new code's Copy is.
    let file = locust_core::changes::parse(CREATED).remove(0);
    DRAWN_FILE.with(|drawn| *drawn.borrow_mut() = Some(file));
    let mut rt = rune::Runtime::new(State::default(), draw_file, (900.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(pressed_copy(&mut rt, "Copy the new code in notes.md").as_deref(), Some("# Notes\nFirst line"));
    let rt = edited(DELETED, None);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("old.txt")), "the deleted file's change is open");
    assert_eq!(offered(&rt, "Copy the new code in old.txt"), None);
    assert_eq!(offered(&rt, "Copy old.txt"), None, "no file to copy either");
}

// case: offers Copy at the foot of an opened change
#[test]
fn an_opened_change_offers_copy_at_its_foot() {
    let rt = edited(EDIT, None);
    let els = rt.elements();
    let copy = els.iter().find(|e| e.label.as_deref() == Some("Copy the new code in src/cart.js")).expect("Copy at the foot");
    let last_row = els.iter().filter(|e| e.text.as_deref().is_some_and(|t| t == "// end")).map(|e| e.rect[1]).fold(f32::MIN, f32::max);
    assert!(copy.rect[1] > last_row, "below the change's last line");
}

// case: offers Copy on a changed file's row, beside Open and Show
#[test]
fn a_changed_files_row_offers_copy_of_the_whole_file() {
    let dir = std::env::temp_dir().join(format!("locust-change-copied-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/cart.js"), "function total(items) {\n  return sum(items)\n}\n").unwrap();
    let folder = dir.canonicalize().unwrap().to_string_lossy().into_owned();
    let mut rt = edited(EDIT, Some(&folder));
    // The whole file as it is now, read when asked, not the change's lines.
    assert_eq!(pressed_copy(&mut rt, "Copy src/cart.js").as_deref(), Some("function total(items) {\n  return sum(items)\n}\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Both projects have a src/cart.js. The turn changed the first one's; the teammate works in the second one now.
#[test]
fn a_changed_files_copy_is_the_file_of_the_project_its_turn_ran_in() {
    let base = std::env::temp_dir().join(format!("locust-copy-project-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    for (project, words) in [("first", "the first project's\n"), ("second", "the second project's\n")] {
        std::fs::create_dir_all(base.join(project).join("src")).unwrap();
        std::fs::write(base.join(project).join("src/cart.js"), words).unwrap();
    }
    let at = |project: &str| base.canonicalize().unwrap().join(project).to_string_lossy().into_owned();
    let mut rt = edited(EDIT, Some(&at("first")));
    let second = at("second");
    rt.update(move |s, _| s.teammates[0].folder = Some(second));
    rt.frame(0.016);
    assert_eq!(pressed_copy(&mut rt, "Copy src/cart.js").as_deref(), Some("the first project's\n"));
    // A turn that recorded no folder: nothing is guessed.
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas[0].cwd = None);
    rt.frame(0.016);
    assert_eq!(pressed_copy(&mut rt, "Copy src/cart.js"), None);
    let _ = std::fs::remove_dir_all(&base);
}

// ActivityCard.tsx:65–75,630–633 and CopyButton.tsx:31–50. The
// opened change's whole-file row must show its own receipt, not
// silently copy or place a read error in a distant status bar.
#[test]
fn job244_a_changed_file_row_confirms_its_own_write_and_refusal() {
    let dir = std::env::temp_dir().join(format!("locust-copy-receipt-{}-{}",
        std::process::id(), locust_core::invariants::unique_nanos()));
    struct Clean(std::path::PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _clean = Clean(dir.clone());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let file = dir.join("src/cart.js");
    let words = "Whole current file, not changed lines.\n";
    std::fs::write(&file, words).unwrap();
    let folder = dir.canonicalize().unwrap().to_string_lossy().into_owned();
    let mut rt = edited(EDIT, Some(&folder));
    let board = rune::clipboard::memory();
    board.set_text(words);
    board.fail_writes(Some("fixture: clipboard refused"));
    rt.use_clipboard(&board);
    let key = offered(&rt, "Copy src/cart.js").unwrap();
    let press = |rt: &mut rune::Runtime<State>| {
        let (x, y) = rt.find(&key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 { rt.frame(0.016); }
    };
    let detail = |rt: &rune::Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).unwrap();
    press(&mut rt);
    assert_eq!(detail(&rt).help.as_deref(), Some(crate::reply_actions::CLIPBOARD_REFUSED));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Not copied") && e.path.starts_with(&format!("{}/", detail(&rt).path))));
    board.fail_writes(None);
    press(&mut rt);
    assert_eq!(board.text().as_deref().map(String::as_str), Some(words));
    assert_eq!(detail(&rt).label.as_deref(), Some("Copied src/cart.js"));
    assert_eq!(detail(&rt).help.as_deref(), Some("Copied"));
    std::fs::remove_file(&file).unwrap();
    press(&mut rt);
    assert_eq!(detail(&rt).label.as_deref(), Some("Copy src/cart.js"));
    assert_eq!(detail(&rt).help.as_deref(), Some(locust_core::text_files::NOT_THERE));
    assert_eq!(board.text().as_deref().map(String::as_str), Some(words));
}

// A name in the folder that leads out of it is not read: the button says so, and what was copied before stays.
#[cfg(unix)]
#[test]
fn a_changed_file_that_leads_out_of_its_folder_is_refused_in_words() {
    let dir = std::env::temp_dir().join(format!("locust-copy-outside-{}-{}",
        std::process::id(), locust_core::invariants::unique_nanos()));
    struct Clean(std::path::PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _clean = Clean(dir.clone());
    std::fs::create_dir_all(dir.join("project/src")).unwrap();
    std::fs::write(dir.join("elsewhere.js"), "Not this project's.\n").unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere.js"), dir.join("project/src/cart.js")).unwrap();
    let folder = dir.join("project").canonicalize().unwrap().to_string_lossy().into_owned();
    let mut rt = edited(EDIT, Some(&folder));
    let board = rune::clipboard::memory();
    board.set_text("copied before");
    rt.use_clipboard(&board);
    let key = offered(&rt, "Copy src/cart.js").unwrap();
    let (x, y) = rt.find(&key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..10 { rt.frame(0.016); }
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).unwrap();
    assert_eq!(button.help.as_deref(), Some(super::UNREACHABLE_FILE));
    assert_eq!(board.text().as_deref().map(String::as_str), Some("copied before"));
}

// ActivityCard.tsx:1026, shell.css:2209–2214: a refused Show
// remains beside the exact file row, in ordinary muted ink.
#[inline(never)]
fn reveal_notice_fixture() -> State {
    let item = ledger::Item::Tool {
        name: "edit".into(), summary: String::new(),
        detail: Box::new(ledger::ToolDetail {
            id: "c1".into(),
            patch: Some(locust_core::activity_entries::Patch {
                text: EDIT.into(), added: 0, removed: 0, truncated: false,
            }),
            ..Default::default()
        }),
        status: ledger::Status::Done,
    };
    let mut s = State::default();
    // A relative path with no conversation folder, so the real Show must
    // refuse before asking the desktop to open a file.
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(),
        role: String::new(), runtime: None, model: None, account: None,
        busy: false, runs_in: "ask".into(), folder: None });
    s.conversations.insert("tm".into(), Default::default());
    s.appearance = Some(false);
    s.ledger = Some(crate::messages::a_page_runs_tests::pane(&s, "m_edit", Vec::new()));
    DRAWN_ITEM.with(|drawn| *drawn.borrow_mut() = Some(item));
    s
}

fn draw_light_reveal(s: &State, _: &mut rune::Cx<State>) -> El {
    let p = Palette::new(false);
    col().w_full().h_full().fill(p.bg).padding(20.0).child(
        DRAWN_ITEM.with(|i| crate::activity_drawers::activity_item_for_thread(
            i.borrow().as_ref().unwrap(), &p, s, "conv", Some("m_edit"))))
}

#[inline(never)]
fn light_reveal_window() -> Box<rune::Runtime<State>> {
    let mut rt=Box::new(rune::Runtime::with_text(reveal_notice_fixture(),
        draw_light_reveal,(900.0,500.0),rune::Env::new(false,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    rt
}

#[test]
fn a_refused_activity_file_reveal_paints_readable_light_words() {
    let mut rt=light_reveal_window();
    let key=offered(&rt,"Show src/cart.js in the file manager").expect("real file row Show");
    assert!(!rt.elements().iter().any(|e|e.key.as_deref()==Some("conv/c1/file/0/notice")));
    let _no_desktop=crate::handed_files::test_file_action(None,std::sync::Arc::new(|_| panic!("must refuse before desktop reveal")));
    let (x,y)=rt.find(&key).expect("visible Show");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    rt.update(crate::handed_files::wait_for_file_actions_test);
    for _ in 0..24 {rt.frame(0.016);}
    let notice=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("conv/c1/file/0/notice"))
        .expect("the exact pressed row owns the visible refusal");
    assert_eq!(notice.text.as_deref(),Some("Locust could not reach that file. Nothing was changed."));
    assert_eq!(rt.state.handed_file_refusal.as_ref().map(|(k,_)|k.as_str()),Some("conv/c1/file/0"));
    let (w,h)=(900u32,500u32);
    let gpu=rune::render::Gpu::try_new(rune::render::Gpu::instance(),None).unwrap();
    let format=if rt.srgb_blend(){rune::render::OFFSCREEN_FORMAT.remove_srgb_suffix()}else{rune::render::OFFSCREEN_FORMAT};
    let mut painter=rune::render::Renderer::new(&gpu.device,format);
    painter.set_srgb_blend(rt.srgb_blend());
    let target=rune::render::Offscreen::with_format(&gpu.device,w,h,format);
    painter.upload_images(&gpu.device,&gpu.queue,&mut rt.images);
    painter.prepare(&gpu.device,&gpu.queue,&mut rt.text.atlas,&rt.instances,(w,h));
    let mut encoder=gpu.device.create_command_encoder(&Default::default());
    painter.draw(&mut encoder,&target.view,rt.clear_color());
    target.copy(&mut encoder);
    painter.submit(&gpu.queue,encoder);
    let pixels=target.read(&gpu.device);
    let [x,y,bw,bh]=notice.rect;
    let mut colors=std::collections::HashMap::<[u8;3],usize>::new();
    let (l,t,r,b)=(x.ceil().max(0.0) as usize,y.ceil().max(0.0) as usize,
        (x+bw).floor().min(w as f32) as usize,(y+bh).floor().min(h as f32) as usize);
    assert!(r>l&&b>t);
    for yy in t..b {for xx in l..r {
        let at=(yy*w as usize+xx)*4;
        *colors.entry([pixels[at],pixels[at+1],pixels[at+2]]).or_default()+=1;
    }}
    let lum=|rgb:[u8;3]|{let d=rgb.map(|v|{let v=f64::from(v)/255.;if v<=0.04045 {v/12.92}else{((v+0.055)/1.055).powf(2.4)}});
        0.2126*d[0]+0.7152*d[1]+0.0722*d[2]};
    let bg=*colors.iter().max_by_key(|(_,n)|**n).unwrap().0;
    let fg=*colors.keys().min_by(|a,b|lum(**a).total_cmp(&lum(**b))).unwrap();
    let contrast=(lum(bg)+0.05)/(lum(fg)+0.05);
    assert!(contrast>=4.5&&fg.iter().zip([95,101,99]).all(|(&a,b)|a.abs_diff(b)<=12),
        "actual file reveal refusal {fg:?} against {bg:?}: {contrast:.3}:1, must be readable muted text");
}
