//! Electron shell.css (.lc-button, .lc-prchip, .lc-prwatch) and real header button presses.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const URL: &str = "https://github.com/acme/notes/pull/42";
const OTHER_URL: &str = "https://github.com/acme/notes/pull/43";
const WATCH_HELP: &str = "Watch it: Locust looks every few minutes and says when a check fails, a review lands or it conflicts.";
const WATCHING_HELP: &str = "Watching: Locust looks every few minutes and says when a check fails, a review lands or it conflicts. Press to stop.";

pub(super) fn chip_state() -> State {
    let mut state = State::default();
    state.teammates = vec![Teammate {
        id: "tm_pr".into(), name: "Wren".into(), role: "Code".into(), runtime: None, model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: Some("/fixture/notes".into()),
    }];
    state.selected = 0;
    state.conversations.insert("tm_pr".into(), Conversation { conversation_id: Some("m-pr".into()), ..Default::default() });
    crate::pages::show(&mut state, crate::pages::Page::Conversation);
    state.pr.current = Some((PathBuf::from("/fixture/notes"), Some(FolderPullRequest {
        number: 42, title: "Update the notes".into(), url: URL.into(), state: PullRequestState::Open,
        checks: PullRequestChecks::Pending, check_count: 2, not_passed: 1, review: None,
        conflicts: false, updated_at: None,
    })));
    state.pr.record_opened_urls = true;
    state.pr.watch = Arc::new(PullRequestWatch::new(|| None, |_| {}));
    state
}

fn draw(state: State) -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::new(state, |s, _| col().child(control(s, &Palette::new(true))),
        (500.0, 80.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

/// Whether the chip and its Watch are drawn. A frame of its own: a test that looks at several windows would hold every
/// one of them on its stack at once.
#[inline(never)]
fn drawn_after(change: impl FnOnce(&mut State)) -> (bool, bool) {
    let mut state = Box::new(chip_state());
    change(&mut state);
    let rt = draw(*state);
    (rt.find("pr-chip").is_some(), rt.find("pr-watch-toggle").is_some())
}

fn el(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|n| !n.exiting && n.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not drawn"))
}

fn edge_gap(left: &ElementInfo, right: &ElementInfo) -> f32 {
    right.rect[0] - (left.rect[0] + left.rect[2])
}

fn press(rt: &mut Runtime<State>, key: &str, change_after_draw: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} not pressable"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.pressing(), "{key} did not capture the press");
    change_after_draw(&mut rt.state);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn a11y<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|n| a11y(n, key))
}

#[test]
fn the_header_draws_the_measured_electron_controls() {
    let rt = draw(chip_state());
    let look = crate::look::controls::Look::new(true);
    let chip = el(&rt, "pr-chip");
    let mark = el(&rt, "pr-chip-mark");
    let number = el(&rt, "pr-chip-number");
    let dot = el(&rt, "pr-chip-dot");
    let state = el(&rt, "pr-chip-state");
    let watch = el(&rt, "pr-watch-toggle");
    // No isolated Electron test pins the drawn width or spacing: shell.css:686–699,7849–7870,15847–15851.
    // The 1px border occupies layout: with 12px CSS padding, the first child starts 13px in.
    assert_eq!(chip.rect[3], 30.0);
    assert_eq!(watch.rect[3], 30.0);
    assert_eq!(mark.rect[0] - chip.rect[0], 13.0);
    assert_eq!(mark.rect[2], 13.0);
    assert_eq!(dot.rect[2..], [6.0, 6.0]);
    for (left, right) in [(&mark, &number), (&number, &dot), (&dot, &state), (&chip, &watch)] {
        assert!((edge_gap(left, right) - 6.0).abs() < 0.15, "{:?} to {:?}", left.key, right.key);
    }
    let recorded_mono = type_::BODY.mono().features("'tnum' 1");
    assert!((number.rect[2] - rune::text::measure("#42", &[], recorded_mono, None).0).abs() <= 1.0);
    assert_eq!(state.text.as_deref(), Some("Open"));
    assert_eq!(state.text_color, Some(look.c("text-secondary")));
    assert_eq!(dot.fill, look.c("amber-text")); // shell.css:7864,19019–19021.
    assert_eq!(chip.radius, 7.0);
}

#[test]
fn a_chip_press_only_opens_its_exact_github_address() {
    let mut rt = draw(chip_state());
    // PullRequestChip.tsx:96–98. Record requests rather than launching a browser.
    press(&mut rt, "pr-chip", |_| {});
    assert_eq!(rt.state.pr.opened_urls, [URL]);
    assert!(rt.state.pr.watched_urls.is_empty());
    assert_eq!(current_pr(&rt.state).unwrap().state, PullRequestState::Open);
}

#[test]
fn the_old_chip_cannot_open_after_the_folder_or_address_changes() {
    let mut other_folder = draw(chip_state());
    press(&mut other_folder, "pr-chip", |s| {
        s.teammates[0].folder = Some("/fixture/elsewhere".into());
        s.pr.current.as_mut().unwrap().0 = PathBuf::from("/fixture/elsewhere");
    });
    assert!(other_folder.state.pr.opened_urls.is_empty(), "the same address in another folder is not the drawn control");
    let mut other_url = draw(chip_state());
    press(&mut other_url, "pr-chip", |s| {
        let pr = s.pr.current.as_mut().unwrap().1.as_mut().unwrap();
        pr.number = 43;
        pr.url = OTHER_URL.into();
    });
    assert!(other_url.state.pr.opened_urls.is_empty(), "neither the old address nor its replacement was requested");
}

#[test]
fn the_watch_control_has_both_tooltips_and_pressed_states_and_really_toggles() {
    let look = crate::look::controls::Look::new(true);
    let mut rt = draw(chip_state());
    let watch = el(&rt, "pr-watch-toggle");
    assert_eq!(watch.help.as_deref(), Some(WATCH_HELP));
    assert!(a11y(&rt.accessibility_json(), "pr-watch-toggle").unwrap()["states"].as_array().unwrap()
        .iter().any(|v| v == "unchecked"));
    press(&mut rt, "pr-watch-toggle", |_| {});
    let watching = el(&rt, "pr-watch-toggle");
    assert_eq!(watching.help.as_deref(), Some(WATCHING_HELP));
    let mut watched_state = chip_state();
    watched_state.pr.watched_urls.push(URL.into());
    let watched = el(&draw(watched_state), "pr-watch-toggle");
    assert_eq!(watched.fill, look.c("bg-control"));
    assert_eq!(watched.border, look.c("green-border"));
    assert!(a11y(&rt.accessibility_json(), "pr-watch-toggle").unwrap()["states"].as_array().unwrap()
        .iter().any(|v| v == "checked"));
    assert_eq!(rt.state.pr.watched_urls, [URL]);
    press(&mut rt, "pr-watch-toggle", |_| {});
    assert!(rt.state.pr.watched_urls.is_empty());
}

#[test]
fn an_old_watch_press_cannot_undo_a_watch_that_is_already_on() {
    let mut rt = draw(chip_state());
    assert_eq!(el(&rt, "pr-watch-toggle").label.as_deref(), Some("Watch"));
    press(&mut rt, "pr-watch-toggle", |s| s.pr.watched_urls = vec![OTHER_URL.into(), URL.into()]);
    assert_eq!(rt.state.pr.watched_urls, [OTHER_URL, URL], "the old Watch neither unwatches nor adds this URL again");
}

#[test]
fn a_closed_or_replaced_pull_request_never_receives_the_old_watch_press() {
    for closed in [true, false] {
        let mut rt = draw(chip_state());
        press(&mut rt, "pr-watch-toggle", |s| {
            let pr = s.pr.current.as_mut().unwrap().1.as_mut().unwrap();
            if closed {
                pr.state = PullRequestState::Merged;
            } else {
                pr.url = OTHER_URL.into();
                pr.number = 43;
            }
        });
        assert!(rt.state.pr.watched_urls.is_empty());
        assert_eq!(rt.find("pr-watch-toggle").is_none(), closed);
    }
}

// case: App.tsx:10330 — only a current turn with a workspace and no own worktree gets the header chip or Watch.
#[test]
fn the_cached_header_pr_requires_the_current_turn_its_workspace_and_no_own_worktree() {
    let no_turn = drawn_after(|state| state.conversations.get_mut("tm_pr").unwrap().conversation_id = None);
    assert_eq!(no_turn, (false, false), "a cached PR alone does not make a turn");

    let no_folder = drawn_after(|state| state.teammates[0].folder = None);
    assert_eq!(no_folder, (false, false), "a cached PR from the prior workspace cannot carry over");

    // Most teammates have no folder of their own: they work in the one Locust has open, whose PR this is.
    let open_folder = drawn_after(|state| state.home.folder_path = state.teammates[0].folder.take());
    assert_eq!(open_folder, (true, true), "the open folder's PR is shown for them");

    let elsewhere = drawn_after(|state| state.pr.current.as_mut().unwrap().0 = PathBuf::from("/fixture/other"));
    assert_eq!(elsewhere, (false, false), "a PR from another workspace is never shown");

    struct Clean(PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let root = Clean(std::env::temp_dir().join(format!("locust-pr-{}", native::uuid_v4().unwrap())));
    let store = store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let set_roster = |own: bool| store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1,
        "teammates": [{"teammateId":"tm_pr","worktree":own}]
    })).unwrap();
    let mut state = chip_state();
    state.data = Some(store.clone());
    set_roster(false);
    let mut rt = draw(state);
    assert_eq!(el(&rt, "pr-chip-number").text.as_deref(), Some("#42"));
    assert_eq!(el(&rt, "pr-watch-toggle").label.as_deref(), Some("Watch"));
    press(&mut rt, "pr-chip", |_| set_roster(true));
    assert!(rt.state.pr.opened_urls.is_empty(), "a held press does not open after own copy is enabled");
    assert!(rt.find("pr-chip").is_none() && rt.find("pr-watch-toggle").is_none(), "an own-worktree turn suppresses both controls");
}

// case: App.tsx:10330 — the header can draw on a live turn before the record arrives.
#[test]
fn the_header_pr_can_draw_while_the_first_turn_is_still_being_opened() {
    let mut state = chip_state();
    state.conversations.get_mut("tm_pr").unwrap().conversation_id = None;
    state.opening_teammate = Some("tm_pr".into());
    let rt = draw(state);
    assert_eq!(el(&rt, "pr-chip-number").text.as_deref(), Some("#42"));
    assert!(rt.find("pr-watch-toggle").is_some());
}

#[test]
fn job223_watch_restart_keeps_bound_and_old_rows_without_using_the_current_desktop_folder() {
    let root=std::env::temp_dir().join(format!("locust-pr-watch-{}",locust_core::invariants::unique_nanos()));
    let store=locust_core::store::Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    let bound=root.join("original");
    let old=root.join("old");
    let current=root.join("current");
    store.save_json(WATCHED_FILE,&serde_json::json!([{"url":URL,"folder":bound},OTHER_URL])).unwrap();
    let mut s=Box::new(State::default());
    s.data=Some(store.clone());
    s.home.folder_path=Some(current.to_string_lossy().into_owned());
    // Nonexistent fixture folders cannot reach gh; the first read is
    // deliberately unknown, while the saved watch still remains armed.
    assert!(!bound.exists()&&!current.exists()&&!old.exists());
    load_watched_if_needed(&mut s);
    assert_eq!(s.pr.watched_urls,[URL,OTHER_URL]);
    assert_eq!(s.pr.watch_target.lock().unwrap().folders.get(URL),Some(&bound));
    assert!(s.pr.watch.watching(URL));
    assert!(!s.pr.watch.watching(OTHER_URL),"legacy unbound row waits until its own URL is shown");
    assert!(s.pr.watch.timer_armed());
    assert!(set_watched(&mut s,&current,URL,false).is_err());
    assert!(s.pr.watch.watching(URL));
    set_watched(&mut s,&bound,URL,false).unwrap();
    assert_eq!(locust_core::desk_reads::profile_json(&store,WATCHED_FILE).unwrap(),Some(serde_json::json!([OTHER_URL])));
    assert!(!s.pr.watch.timer_armed());
    // Replacing the profile with an unreadable watch list never accepts an
    // empty list or reuses the old watch's generation.
    let bad=locust_core::store::Store::with_codex(root.join("bad"),root.join("electron2"),vec![]).unwrap();
    bad.save_json(WATCHED_FILE,&serde_json::json!({"damaged":true})).unwrap();
    std::fs::create_dir_all(&bound).unwrap();
    s.data=Some(bad.clone());
    load_watched_if_needed(&mut s);
    assert!(set_watched(&mut s,&bound,URL,true).is_err());
    assert_eq!(locust_core::desk_reads::profile_json(&bad,WATCHED_FILE).unwrap(),Some(serde_json::json!({"damaged":true})));
    let _=std::fs::remove_dir_all(root);
}

#[test]
fn job223_watch_landing_rechecks_the_window_project_and_profile_generation() {
    let root=std::env::temp_dir().join(format!("locust-pr-landing-{}",locust_core::invariants::unique_nanos()));
    let store=locust_core::store::Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    let original=root.join("original");let replacement=root.join("replacement");
    std::fs::create_dir_all(&original).unwrap();std::fs::create_dir_all(&replacement).unwrap();
    let original=original.canonicalize().unwrap();let replacement=replacement.canonicalize().unwrap();
    let mut s=Box::new(State::default());
    s.data=Some(store.clone());
    s.home.folder_path=Some(original.to_string_lossy().into_owned());
    load_watched_if_needed(&mut s);
    let desk=crate::desk_reads::Shared::default();
    crate::desk_reads::publish(&s,&desk);
    let generation=crate::desk_reads::scope_stamp(&desk,&store).unwrap();
    let enqueue=|s:&State,stamp| {
        let (answer,received)=channel();
        s.pr.browser_watch.lock().unwrap().push(BrowserWatchCall{
            store:store.clone(),folder:original.clone(),chosen:original.clone(),generation:stamp,desk:desk.clone(),url:URL.into(),on:true,
            admitted:Arc::new(std::sync::atomic::AtomicU8::new(0)),answer});
        received
    };
    // The proof worker has already answered. A local project move before
    // its queued receipt lands has no authority to apply that old press.
    let received=enqueue(&s,generation);
    s.home.folder_path=Some(replacement.to_string_lossy().into_owned());
    assert!(!poll_browser_watch(&mut s));
    assert!(received.recv().unwrap().is_err());
    assert!(!s.pr.watch.watching(URL));
    // Returning to the same path is not the same generation.
    crate::desk_reads::publish(&s,&desk);
    s.home.folder_path=Some(original.to_string_lossy().into_owned());
    crate::desk_reads::publish(&s,&desk);
    let received=enqueue(&s,generation);
    assert!(!poll_browser_watch(&mut s));
    assert!(received.recv().unwrap().is_err());
    assert!(!s.pr.watch.watching(URL));
    #[cfg(unix)] {
        let current=crate::desk_reads::scope_stamp(&desk,&store).unwrap();
        let received=enqueue(&s,current);
        let moved=root.join("moved");
        std::fs::rename(&original,&moved).unwrap();
        std::os::unix::fs::symlink(&replacement,&original).unwrap();
        assert!(!poll_browser_watch(&mut s));
        assert!(received.recv().unwrap().is_err());
        assert!(!s.pr.watch.watching(URL));
    }
    let _=std::fs::remove_dir_all(root);
}

#[test]
fn job223_queued_old_watch_receipts_cannot_replace_a_new_subscription(){
    let root=std::env::temp_dir().join(format!("locust-pr-epoch-{}",locust_core::invariants::unique_nanos()));
    let folder=root.join("work");std::fs::create_dir_all(&folder).unwrap();
    let folder=folder.canonicalize().unwrap();
    let store=locust_core::store::Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    let mut s=Box::new(State::default());
    s.data=Some(store);
    load_watched_if_needed(&mut s);
    set_watched(&mut s,&folder,URL,true).unwrap();
    let old=s.pr.watch_epochs[URL];
    set_watched(&mut s,&folder,URL,false).unwrap();
    set_watched(&mut s,&folder,URL,true).unwrap();
    assert_ne!(s.pr.watch_epochs[URL],old);
    let (said,received)=channel();
    s.pr.watch_said=received;
    said.send(WatchSaid::News(old,PullRequestNews{url:URL.into(),number:42,said:"It was merged".into(),needs_work:false})).unwrap();
    said.send(WatchSaid::Read(old,FolderPullRequest{
        url:URL.into(),number:42,title:"Fixture".into(),state:PullRequestState::Merged,
        checks:PullRequestChecks::Passing,check_count:1,not_passed:0,review:None,conflicts:false,updated_at:None,
    })).unwrap();
    poll(&mut s,&mut Tx::default());
    assert!(s.pr.news.is_none());
    assert!(s.pr.watch.watching(URL));
    assert!(is_watched(&s,URL));
    let _=std::fs::remove_dir_all(root);
}

#[test]
fn job226_expired_browser_watch_backlog_refuses_the_next_real_request_at_16() {
    use locust_core::{desk_host::{DeskEvent, DeskValue},folder_commit::Network};
    use serde_json::json;
    use std::path::Path;
    struct Gh;
    impl Network for Gh {
        fn run(&self,program:&str,args:&[String],_:&Path)->Result<String,String>{
            assert_eq!(program,"gh");
            match args.first().map(String::as_str) {
                Some("auth")=>Ok("signed in".into()),
                Some("pr")=>Ok(json!({"isDraft":false,"number":42,"state":"OPEN","statusCheckRollup":[],"url":URL,"title":"Fixture"}).to_string()),
                _=>Err("unexpected stand-in call".into())
            }
        }
    }
    let root=std::env::temp_dir().join(format!("locust-pr-watch-backlog-{}",locust_core::invariants::unique_nanos()));
    let store=locust_core::store::Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    let project=root.join("work");std::fs::create_dir_all(&project).unwrap();
    let project=project.canonicalize().unwrap();
    let git=|args:&[&str]|{
        let output=std::process::Command::new("git").args(args).current_dir(&project).output().unwrap();
        assert!(output.status.success(),"{args:?}: {:?}",output.stderr);
    };
    git(&["init","-q","-b","main"]);
    git(&["config","user.email","fixture@example.invalid"]);
    git(&["config","user.name","Fixture"]);
    std::fs::write(project.join("notes"),"fixture").unwrap();
    git(&["add","."]);git(&["commit","-qm","fixture"]);
    git(&["remote","add","origin","https://github.com/acme/notes.git"]);
    git(&["checkout","-qb","feature"]);
    let mut s=Box::new(State::default());
    s.data=Some(store.clone());s.home.folder_path=Some(project.to_string_lossy().into_owned());
    s.home.folder_invented=false;
    s.pr.commits=Arc::new(FolderCommits::new(Box::new(Gh)));
    let desk=crate::desk_reads::Shared::default();crate::desk_reads::publish(&s,&desk);
    let generation=crate::desk_reads::scope_stamp(&desk,&store).unwrap();
    let lane=s.pr.browser_watch.clone();
    // DeskHost serializes these actions. However, each window receipt
    // which times out changes the admitted state from 0 to 2 and leaves
    // its entry for the window's next poll. Recreate sixteen expired
    // receipts rather than taking eight minutes to time them out.
    for _ in 0..16 {
        let (answer,receiver)=channel();drop(receiver);
        lane.lock().unwrap().push(BrowserWatchCall{store:store.clone(),folder:project.clone(),chosen:project.clone(),
            generation,desk:desk.clone(),url:URL.into(),on:true,
            admitted:Arc::new(std::sync::atomic::AtomicU8::new(2)),answer});
    }
    let (signal,received)=channel();
    #[derive(Debug)]
    enum Outcome { Enqueued, Answer(Result<DeskValue,String>) }
    let wake=signal.clone();
    let mut handlers=HashMap::new();
    register_desk_watch(&s,&mut handlers,store.clone(),desk,Some(Arc::new(move||{let _=wake.send(Outcome::Enqueued);})));
    let handler=handlers.remove(WATCH_CHANNEL).unwrap();
    let worker=std::thread::spawn(move||{
        let answer=handler(&DeskEvent{sender_id:1,sender_frame_id:1,process_id:1},
            &[DeskValue::Json(json!(URL)),DeskValue::Json(json!(true))]);
        signal.send(Outcome::Answer(answer)).unwrap();
    });
    let result=received.recv_timeout(Duration::from_secs(30)).unwrap();
    let queued=lane.lock().unwrap().len();
    // If a mutation incorrectly enqueues a seventeenth request, releasing
    // its sender ends the blocked worker without waiting for its timeout.
    lane.lock().unwrap().clear();
    worker.join().unwrap();
    let _=std::fs::remove_dir_all(root);
    assert!(matches!(result,Outcome::Answer(Err(ref why)) if why=="The watch could not be confirmed."),
        "the registered action must refuse a full backlog before waking the window");
    assert_eq!(queued,16);
}

/// Watching a pull request keeps the folder it was watched in, so the next start reads its news there; stopping lets it go.
#[test]
fn a_watched_pull_request_keeps_its_folder_across_a_restart_until_it_is_unwatched(){
    let root=std::env::temp_dir().join(format!("locust-pr-kept-{}",locust_core::invariants::unique_nanos()));
    let folder=root.join("work");std::fs::create_dir_all(&folder).unwrap();
    let folder=folder.canonicalize().unwrap();
    let store=locust_core::store::Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    let restarted=|store:&locust_core::store::Store|{
        let mut s=Box::new(State::default());
        s.data=Some(store.clone());
        load_watched_if_needed(&mut s);
        s
    };
    let mut s=restarted(&store);
    set_watched(&mut s,&folder,URL,true).unwrap();
    let again=restarted(&store);
    assert_eq!(again.pr.watched_urls,[URL]);
    assert_eq!(again.pr.watch_target.lock().unwrap().folders.get(URL),Some(&folder),"the watch is read in the folder it was watched in");
    assert!(again.pr.watch.watching(URL));
    set_watched(&mut s,&folder,URL,false).unwrap();
    let again=restarted(&store);
    assert!(again.pr.watched_urls.is_empty(),"an unwatched pull request is not watched after a restart");
    assert!(again.pr.watch_target.lock().unwrap().folders.get(URL).is_none());
    let _=std::fs::remove_dir_all(root);
}
