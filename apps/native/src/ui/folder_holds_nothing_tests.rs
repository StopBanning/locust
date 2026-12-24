//! Where Electron uses `holdsNothingYet` (`index.ts` `workspaceEmpty`, IdleTeammate's `folderEmpty`): a teammate whose
//! folder holds nothing but dot-files offers to make something; the first real file there brings its own starters back.
//! Drawn headless, through the conversation view the person sees.
use super::*;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wren(folder: &std::path::Path) -> State {
    let mut s = State::default();
    s.demo = true;
    s.teammates = vec![Teammate {
        id: "tm_wren".into(),
        name: "Wren".into(),
        role: "Code & Migrations".into(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: "accept-edits".into(),
        folder: None,
    }];
    s.selected = 0;
    s.conversations.insert("tm_wren".into(), Conversation::default());
    s.people_panel.team = serde_json::json!({"teammates":[{"teammateId":"tm_wren","name":"Wren","role":"Code & Migrations"}]});
    s.home.folder_path = Some(folder.to_string_lossy().into_owned());
    s
}
fn mounted(s: State) -> Box<rune::Runtime<State>> {
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(true)), (1200.0, 1800.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}
fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}
pub(super) fn land(rt: &mut rune::Runtime<State>) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.folder_empty_read.job.is_pending() {
        assert!(std::time::Instant::now() < until, "folder read did not answer");
        std::thread::yield_now();
    }
    rt.update(|s, _| { crate::idle_teammate::poll_folder(s); });
    rt.frame(0.05);
}
fn shown(s: State) -> String {
    let mut rt = mounted(s);
    land(&mut rt);
    words(&rt)
}

#[test]
fn an_idle_teammate_in_a_folder_of_only_dot_files_offers_to_make_something_until_a_real_file_arrives() {
    let n = std::process::id();
    let folder = std::env::temp_dir().join(format!("locust-idle-empty-{n}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join(".locust")).unwrap();
    let _t = Temp(folder.clone());
    std::fs::write(folder.join(".locust").join("memory.md"), "nothing yet").unwrap();
    std::fs::write(folder.join(".DS_Store"), "").unwrap();
    let fresh = "Make a small web page here that shows today's date and a quote, and tell me how to open it.";
    let own = "Read this project and tell me what it does, in one paragraph.";
    let empty = shown(wren(&folder));
    assert!(empty.contains(fresh) && !empty.contains(own), "{empty}");
    std::fs::write(folder.join("index.html"), "<h1>Crumb</h1>").unwrap();
    let held = shown(wren(&folder));
    assert!(held.contains(own) && !held.contains(fresh), "{held}");
    // No folder at all is not an empty one.
    let mut none = wren(&folder);
    none.home.folder_path = None;
    assert!(shown(none).contains(own));
}


#[test]
fn job217_idle_starters_keep_the_known_folder_while_held_unknown_and_drop_another_folders_answer() {
    use std::sync::{Arc, mpsc};
    let folder = std::env::temp_dir().join(format!("locust-idle-held-{}", std::process::id()));
    let _t = Temp(folder.clone());
    let other = folder.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let (asks, heard) = mpsc::channel();
    let current_thread = std::thread::current().id();
    let mut s = wren(&folder);
    s.folder_empty_read.read = Some(Arc::new(move |path| {
        assert_ne!(std::thread::current().id(), current_thread, "a directory walk cannot hold the mounted window");
        let (say, answer) = mpsc::channel();
        asks.send((path.to_path_buf(), say)).unwrap();
        answer.recv_timeout(Duration::from_secs(30)).unwrap()
    }));
    let wake_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let woke = wake_count.clone();
    s.folder_empty_read.job.set_waker(Arc::new(move || { woke.fetch_add(1, std::sync::atomic::Ordering::SeqCst); }));
    let mut rt = mounted(s);
    let (asked, answer) = heard.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(asked, folder);
    let normal = "Read this project and tell me what it does, in one paragraph.";
    let fresh = "Make a small web page here that shows today's date and a quote, and tell me how to open it.";
    assert!(words(&rt).contains(normal) && !words(&rt).contains(fresh), "unknown is not empty");
    for _ in 0..20 { rt.frame(0.016); }
    assert!(heard.try_recv().is_err(), "repainting does not ask a second reader");
    answer.send(Some(true)).unwrap();
    land(&mut rt);
    assert!(words(&rt).contains(fresh));
    // Expiry does not throw away a proven empty result while the worker is held.
    rt.update(|s, _| crate::idle_teammate::folder_due_for_test(s));
    rt.frame(0.05);
    let (_, answer) = heard.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(words(&rt).contains(fresh));
    answer.send(None).unwrap();
    land(&mut rt);
    assert!(words(&rt).contains(fresh), "failed refresh retains the prior empty reading");
    // Start another refresh, then switch folders before its answer.
    rt.update(|s, _| crate::idle_teammate::folder_due_for_test(s));
    rt.frame(0.05);
    let (asked, answer) = heard.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(asked, folder);
    rt.update(|s, _| s.home.folder_path = Some(other.to_string_lossy().into_owned()));
    rt.frame(0.05);
    assert!(words(&rt).contains(normal) && !words(&rt).contains(fresh));
    answer.send(Some(true)).unwrap();
    let (asked, answer) = heard.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(asked, other);
    answer.send(None).unwrap();
    land(&mut rt);
    assert!(words(&rt).contains(normal) && !words(&rt).contains(fresh), "unknown new folder never inherits the old one's empty answer");
    assert!(wake_count.load(std::sync::atomic::Ordering::SeqCst) >= 3, "real reader wakes the window");
}
