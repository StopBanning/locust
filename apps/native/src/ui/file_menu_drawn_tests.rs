//! shared/file-menu.test.ts through the window: a file opened in the viewer beside the conversation (`viewer_on`, on
//! each system with its installed editors), the choices it draws, and what Copy path and Copy relative path put on the
//! clipboard when pressed. Labels and paths are Electron's, written out.
use super::*;
use rune::{Env, Runtime};

const FOLDER: &str = "C:/work/locust";

thread_local! {
    /// The system and the installed editors the viewer is drawn for, in this test's thread.
    static ON: std::cell::Cell<(&'static str, &'static [&'static str])> = const { std::cell::Cell::new(("linux", &[])) };
}

/// The viewer open on `path` in a conversation whose folder is `folder`, drawn on `platform` with `editors`.
fn viewer_open(path: &str, folder: &str, platform: &'static str, editors: &'static [&'static str]) -> Runtime<State> {
    ON.with(|on| on.set((platform, editors)));
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: Some(folder.into()) });
    s.conversations.insert("tm".into(), Default::default());
    s.file_view = Some((FileTarget { path: path.into(), start: 1, end: 1 }, Ok("notes\n".into())));
    let mut rt = Runtime::new(
        s,
        |s, _| {
            let (platform, editors) = ON.with(|on| on.get());
            let p = Palette::new(true);
            col().w_full().h_full().child(viewer_on(s, &p, platform, editors).unwrap())
                .children(crate::context_menu::view(s, &p, (2400.0, 900.0), None))
        },
        (2400.0, 900.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    // FileViewer.tsx:153 mounts the same file menu on contextmenu of the name.
    assert!(choices(&rt).is_empty(), "the old always-visible menu is gone");
    let (x, y) = rt.find("file-reader/name").expect("the mounted file name");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt
}

fn choices<T>(rt: &Runtime<T>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.role == "menuitem").filter_map(|e| e.label).collect()
}

fn ids(rt: &Runtime<State>) -> Vec<String> {
    rt.state.row_menu.as_ref().into_iter().flat_map(|menu| menu.items.iter())
        .map(|item| item.action.clone()).collect()
}

/// The choice labelled `label` pressed; what it put on the clipboard.
fn copied<T>(rt: &mut Runtime<T>, label: &str) -> String {
    let key = rt.elements().into_iter().find(|e| e.label.as_deref() == Some(label) && e.role == "menuitem").and_then(|e| e.key).unwrap_or_else(|| panic!("{label} is offered"));
    let (x, y) = rt.find(&key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.copy_request.take().as_deref().map(str::to_owned).unwrap_or_else(|| panic!("{label} copied nothing"))
}

// case: offers the editors that are installed, and the default app only for a file it shows rather than runs
#[test]
fn offers_the_editors_that_are_installed_and_the_default_app_only_for_a_file_it_shows_rather_than_runs() {
    let rt = viewer_open("C:/work/locust/docs/plan.md", FOLDER, "win32", &["vscode"]);
    assert_eq!(choices(&rt), [
        "Add to my next message",
        "Open in VS Code",
        "Open in the default app",
        "Show in Explorer",
        "Copy path",
        "Copy relative path",
        "Copy file name",
    ]);
    let script = viewer_open("C:/work/locust/tools/run.ps1", FOLDER, "win32", &["cursor"]);
    assert!(!ids(&script).contains(&"inline-file:default".to_owned()), "{:?}", ids(&script));
    assert!(ids(&script).contains(&"inline-file:cursor".to_owned()), "{:?}", ids(&script));
    // A list of what may open, not of what may not: each of these runs when its default app opens it.
    for name in ["app.ts", "page.hta", "link.lnk", "tool.jar", "keys.reg", "site.url", "panel.cpl", "run.py", "run.sh", "run.command", "app.desktop", "NOEXT"] {
        let rt = viewer_open(&format!("C:/work/locust/{name}"), FOLDER, "win32", &[]);
        assert!(!choices(&rt).iter().any(|c| c == "Open in the default app"), "{name}: {:?}", choices(&rt));
    }
    for name in ["notes.md", "shot.PNG", "report.pdf", "index.html", "clip.mp4"] {
        let rt = viewer_open(&format!("C:/work/locust/{name}"), FOLDER, "win32", &[]);
        assert!(choices(&rt).iter().any(|c| c == "Open in the default app"), "{name}: {:?}", choices(&rt));
    }
}

// case: offers Copy only when the path is outside the conversation folder
#[test]
fn offers_copy_only_when_the_path_is_outside_the_conversation_folder() {
    let copies = ["Copy path", "Copy relative path", "Copy file name"];
    assert_eq!(choices(&viewer_open("D:/other/notes.md", FOLDER, "win32", &["vscode", "cursor"])), copies);
    // A walk back up and out is outside, however it is written.
    assert_eq!(choices(&viewer_open("C:/work/locust/../secret.md", FOLDER, "win32", &["vscode"])), copies);
    let mut inside = viewer_open("C:/work/locust/src/app.ts", FOLDER, "win32", &[]);
    assert_eq!(copied(&mut inside, "Copy relative path"), "src\\app.ts");
    // A name the teammate gave relative to the folder is the folder's file.
    let mut named = viewer_open("README.md", FOLDER, "win32", &[]);
    assert!(choices(&named).iter().any(|c| c == "Add to my next message"), "{:?}", choices(&named));
    assert_eq!(copied(&mut named, "Copy path"), "C:\\work\\locust\\README.md");
    assert_eq!(choices(&viewer_open("../secret.md", FOLDER, "win32", &["vscode"])), copies);
}

// case: names the file manager for the system
#[test]
fn names_the_file_manager_for_the_system() {
    assert!(choices(&viewer_open("/work/locust/a.ts", "/work/locust", "darwin", &[])).iter().any(|c| c == "Show in Finder"));
    assert!(choices(&viewer_open("/work/locust/a.ts", "/work/locust", "linux", &[])).iter().any(|c| c == "Show in the file manager"));
}

// case: is written with the system separator, never a mix of both on Windows
#[test]
fn is_written_with_the_system_separator_never_a_mix_of_both_on_windows() {
    let mut rooted = viewer_open("src/signup.ts", "C:\\work\\app", "win32", &[]);
    assert_eq!(copied(&mut rooted, "Copy path"), "C:\\work\\app\\src\\signup.ts");
    let mut relative = viewer_open("C:/work/app/src/signup.ts", "C:/work/app", "win32", &[]);
    assert_eq!(copied(&mut relative, "Copy relative path"), "src\\signup.ts");
    let mut linux = viewer_open("/work/app/src/signup.ts", "/work/app", "linux", &[]);
    assert_eq!(copied(&mut linux, "Copy path"), "/work/app/src/signup.ts");
}

#[cfg(unix)]
#[test]
fn job249_a_queued_inline_file_open_rechecks_the_same_root_before_the_opener() {
    use std::sync::{Arc, Mutex, mpsc, atomic::{AtomicU64, Ordering}};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Cleanup(PathBuf);
    use std::path::PathBuf;
    impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let base = std::env::temp_dir().join(format!("queued-file-open-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _cleanup = Cleanup(base.clone());
    let root = base.join("project");
    std::fs::create_dir_all(&root).unwrap();
    let safe = root.join("original.md");
    let outside = base.join("outside.md");
    let alias = root.join("visible.md");
    std::fs::write(&safe, "inside").unwrap();
    std::fs::write(&outside, "outside").unwrap();
    // D2: no reply-controlled link is tried, even one that leads inside.
    // Begin with an ordinary allowed file so the original held-worker
    // witness still exercises the later substitution, not initial refusal.
    std::fs::write(&alias, "inside").unwrap();
    let platform = if cfg!(target_os = "macos") { "darwin" } else { "linux" };
    let mut rt = Box::new(viewer_open(alias.to_str().unwrap(), root.to_str().unwrap(), platform, &[]));
    let opened = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let seen = opened.clone();
    super::inline_file_menu::TEST_INLINE_OPEN.with(|slot| {
        *slot.borrow_mut() = Some(Arc::new(move |path| { seen.lock().unwrap().push(path.to_owned()); Ok(()) }));
    });
    let (woke,wakes) = mpsc::channel();
    crate::desktop_open_ui::setup(&rt.state, Arc::new(move || { let _ = woke.send(()); }));
    let (entered, enters) = mpsc::channel();
    let (release, held) = mpsc::channel();
    crate::desktop_open_ui::request(&mut rt.state, move || {
        entered.send(()).unwrap(); held.recv().unwrap(); Ok(())
    }, |_, _| {});
    enters.recv_timeout(Duration::from_secs(8)).unwrap();
    // Press the actual mounted default-app menu item; its first check
    // still sees the ordinary inside file, then it queues behind the held job.
    let key = rt.elements().iter().find(|e| e.role == "menuitem" && e.label.as_deref() == Some("Open in the default app"))
        .and_then(|e| e.key.clone()).expect("default app offered");
    let (x,y) = rt.find(&key).unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.032);
    assert!(rt.state.composer_note.is_none());
    assert!(opened.lock().unwrap().is_empty());
    // No change to the original inside file. Only retarget the spelling
    // from the drawn menu while its opener is queued.
    std::fs::remove_file(&alias).unwrap();
    std::os::unix::fs::symlink(&outside, &alias).unwrap();
    release.send(()).unwrap();
    for _ in 0..2 {
        loop {
            if crate::desktop_open_ui::poll(&mut rt.state) { break; }
            wakes.recv_timeout(Duration::from_secs(8)).unwrap();
        }
    }
    assert!(opened.lock().unwrap().is_empty(), "the worker must refuse rather than use either the stale path or the outside target");
    assert!(rt.state.composer_note.as_deref().is_some_and(|why| why.contains("outside the folders")));
    assert_eq!(std::fs::read_to_string(&safe).unwrap(), "inside");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside");
    super::inline_file_menu::TEST_INLINE_OPEN.with(|slot| { slot.borrow_mut().take(); });
}

#[cfg(unix)]
#[test]
fn job250_inline_menu_refuses_a_reply_link_before_the_opener_is_asked(){
    use std::{path::PathBuf,sync::{Arc,Mutex,atomic::{AtomicU64,Ordering}}};
    static NEXT:AtomicU64=AtomicU64::new(0);
    struct Cleanup(PathBuf);
    impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    let root=std::env::temp_dir().join(format!("inline-link-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let _cleanup=Cleanup(root.clone());
    std::fs::create_dir_all(root.join("real")).unwrap();
    std::fs::write(root.join("real/notes.md"),"inside").unwrap();
    std::os::unix::fs::symlink(root.join("real"),root.join("alias")).unwrap();
    let asked=root.join("alias/notes.md");
    let platform=if cfg!(target_os="macos"){"darwin"}else{"linux"};
    #[inline(never)]
    fn mounted(path:&str,root:&str,platform:&'static str)->Box<Runtime<State>>{Box::new(viewer_open(path,root,platform,&[]))}
    let mut rt=mounted(asked.to_str().unwrap(),root.to_str().unwrap(),platform);
    let opened=Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let seen=opened.clone();
    let (woke,wakes)=std::sync::mpsc::channel();
    super::inline_file_menu::TEST_INLINE_OPEN.with(|slot|*slot.borrow_mut()=Some(Arc::new(move|path|{seen.lock().unwrap().push(path.to_owned());Ok(())})));
    struct Reset;
    impl Drop for Reset{fn drop(&mut self){super::inline_file_menu::TEST_INLINE_OPEN.with(|slot|{slot.borrow_mut().take();});}}
    let _reset=Reset;
    crate::desktop_open_ui::setup(&rt.state,Arc::new(move||{let _=woke.send(());}));
    let key=rt.elements().into_iter().find(|e|e.role=="menuitem"&&e.label.as_deref()==Some("Open in the default app"))
        .and_then(|e|e.key).expect("actual default-app menu item");
    let (x,y)=rt.find(&key).unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    // A mutation that follows the local stand-in link reaches the fake
    // opener instead, so it cannot pass merely by returning another error.
    if rt.state.composer_note.is_none(){
        if !crate::desktop_open_ui::poll(&mut rt.state){
            wakes.recv_timeout(std::time::Duration::from_secs(8)).unwrap();
            assert!(crate::desktop_open_ui::poll(&mut rt.state));
        }
    }
    assert!(rt.state.composer_note.as_deref().is_some_and(|why|why.contains("outside the folders")));
    assert!(opened.lock().unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(root.join("real/notes.md")).unwrap(),"inside");
}
