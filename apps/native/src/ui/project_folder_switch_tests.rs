//! The successful/rejected workspace-picker paths in Electron App.tsx:7268–7283.
//! Electron has no renderer test for the switch: drive the actual Rust picker and cloud buttons.
use super::*;
use rune::{Cx, Env, Runtime, text_input};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const STAMP: &str = "2026-12-06T12:00:00.000Z";
const OLD_MISSION: &str = "m_old_project";
const OLD_WORDS: &str = "This reply belongs to the old project";

struct Profile(PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Profile {
    fn create() -> (Self, State) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "locust-project-switch-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        for dir in ["electron", "native", "before", "after"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let before = root.join("before");
        native::set_open_folder(&store, &before).unwrap();
        let mut s = State {
            demo: true,
            data: Some(store),
            teammates: vec![teammate(Some(&before))],
            ..State::default()
        };
        s.home.folder_path = Some(before.to_string_lossy().into_owned());
        s.home.folder_invented = true;
        (Self(root), s)
    }

    fn after(&self) -> PathBuf {
        self.0.join("after")
    }
}

fn teammate(path: Option<&Path>) -> Teammate {
    Teammate {
        id: "tm_project".into(), name: "Wren".into(), role: "Code".into(),
        runtime: Some("claude".into()), model: None, account: None, busy: false,
        runs_in: "ask".into(), folder: path.map(|path| path.to_string_lossy().into_owned()),
    }
}

fn show_old_turn(s: &mut State) {
    let mut header = s.teammates[0].clone();
    header.id = crate::LEDGER_TARGET.into(); // an unassigned conversation, like Home starts
    s.ledger = Some(LedgerPane {
        header,
        conversation: Conversation { conversation_id: Some(OLD_MISSION.into()), turns: Vec::new() },
        items: vec![ledger::Item::User(OLD_WORDS.into())],
        worker: None,
        dir: s.data.as_ref().unwrap().root().to_owned(),
        snapshot: ledger::Snapshot::default(),
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    crate::sync_draft_key(s);
    // Closing that unassigned ledger must not show the previously selected teammate's old conversation either.
    s.conversations.insert(s.teammates[0].id.clone(), Conversation {
        conversation_id: Some("m_fallback_in_the_old_project".into()),
        turns: vec![("You".into(), OLD_WORDS.into())],
    });
    s.carry_offer = Some(("codex".into(), Some("gpt".into()), None));
    s.draft.replace_text("An unfinished message in the old conversation");
}

fn panel(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(true);
    let main = col().grow(1.0).h_full()
        .child(text_input(&s.draft, type_::BODY).key("old-conversation-field")
            .on_edit(|s: &mut State| &mut s.draft))
        // An overlay invokes the chooser without taking focus from the composer.
        .child(text("Choose folder").key("fixture-choose-folder").focusable(false)
            .preserve_focus_on_press(true).on_press_tx(|_: &mut State, tx| crate::home_panel::choose_folder(tx)))
        .children(crate::folder_confirmation::view(s, &p))
        .children(
            (is(s, Page::Conversation)).then(|| {
                crate::selected_conversation(s)
                    .and_then(|(_, conversation)| conversation.conversation_id.as_ref())
                    .map(|id| text(id.clone()).key("shown-conversation"))
            }).flatten()
        );
    row().w_full().h_full().child(main).children(crate::claude_cloud_panel::beside(s, &p))
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, panel, (1215., 800.), Env::new(true, 1.));
    rt.frame(0.);
    rt
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

fn pick(rt: &mut Runtime<State>, answer: Option<PathBuf>) {
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(answer).unwrap();
    rt.frame(0.);
}

// Electron has no case for this renderer path; measured against App.tsx:7275–7280 and index.ts:2089–2097.
#[test]
fn a_successful_project_pick_leaves_the_old_conversation_and_focus_but_keeps_its_draft() {
    let (profile, mut s) = Profile::create();
    show_old_turn(&mut s);
    let mut rt = window(s);
    assert!(rt.find("shown-conversation").is_some());
    press(&mut rt, "old-conversation-field");
    assert!(rt.has_focus());
    press(&mut rt, "fixture-choose-folder");
    pick(&mut rt, Some(profile.after()));

    assert!(is(&rt.state, Page::Home));
    assert!(rt.find("shown-conversation").is_none());
    assert!(!rt.has_focus(), "the old composer lost keyboard focus");
    assert!(rt.state.ledger.is_none(), "the reader cannot still be the current conversation");
    assert_eq!(rt.state.parked_ledgers.len(), 1, "it may stay in memory, not on screen");
    assert_eq!(
        rt.state.drafts.get(OLD_MISSION),
        Some("An unfinished message in the old conversation"),
    );
    assert!(rt.state.carry_offer.is_none(), "the last conversation's carry offer cannot follow the folder");
    assert!(!rt.state.home.folder_invented);
    assert_eq!(rt.state.home.folder_path.as_deref(), profile.after().to_str());
    let kept: serde_json::Value = serde_json::from_slice(
        &std::fs::read(profile.0.join("native/workspace.json")).unwrap()
    ).unwrap();
    assert_eq!(kept["path"], profile.after().to_string_lossy().as_ref());
}

#[test]
fn a_folder_pick_under_settings_keeps_settings_open_and_never_reveals_the_old_thread() {
    let (profile, mut s) = Profile::create();
    show_old_turn(&mut s);
    show(&mut s, Page::Settings);
    let mut rt = window(s);
    press(&mut rt, "fixture-choose-folder");
    pick(&mut rt, Some(profile.after()));
    assert!(is(&rt.state, Page::Settings), "changing projects did not navigate away from Settings");
    rt.update(|s, _| show(s, Page::Conversation));
    rt.frame(0.);
    assert!(rt.find("shown-conversation").is_none(), "closing Settings did not put the old conversation back");
}

// Electron App.tsx:7281–7289: a cancelled picker does not acknowledge a folder caution.
#[test]
fn choose_another_folder_keeps_the_question_on_cancel_and_clears_it_on_success() {
    let (profile, mut s) = Profile::create();
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap();
    s.home.folder_path = Some(home.clone());
    s.conversations.insert(s.teammates[0].id.clone(), Conversation::default());
    assert!(crate::folder_confirmation::hold_send(&mut s), "the fixture's home folder needs permission");
    let mut rt = window(s);
    press(&mut rt, "folder-question-choose");
    pick(&mut rt, None);
    assert_eq!(rt.state.home.folder_path.as_deref(), Some(home.as_str()));
    assert!(rt.find("folder-question").is_some());
    press(&mut rt, "folder-question-choose");
    pick(&mut rt, Some(profile.after()));
    assert!(rt.state.folder_question.is_none());
    assert!(rt.find("folder-question").is_none());
}

#[test]
fn a_refused_workspace_write_leaves_the_conversation_and_folder_as_they_were() {
    let (profile, mut s) = Profile::create();
    show_old_turn(&mut s);
    let path = s.data.as_ref().unwrap().root().join("workspace.json");
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(open_project_folder(&mut s, &profile.after(), STAMP, &mut Tx::default()).is_err());
    assert!(is(&s, Page::Conversation));
    assert_eq!(s.home.folder_path.as_deref(), profile.0.join("before").to_str());
    assert!(s.ledger.is_some());
    assert!(s.carry_offer.is_some());
}

#[test]
fn a_local_picker_refuses_a_save_gate_another_program_keeps_and_switches_nothing() {
    for gate_name in ["folders.json", "workspace.json"] {
        local_picker_with_held_gate(gate_name);
    }
}

/// Home looks for restored folders on the press that opens the chooser, and that reader holds the folder list for a
/// moment: the person's choice waits for it.
#[test]
fn a_choice_that_meets_a_save_of_our_own_is_still_taken() {
    for gate_name in ["folders.json", "workspace.json"] {
        let (profile, store, _, mut rt) = local_picker_boxed();
        rt.frame(0.);
        press(&mut rt, "fixture-choose-folder");
        let lock = std::fs::OpenOptions::new().read(true).write(true)
            .open(store.root().join(format!("{gate_name}.lock"))).unwrap();
        lock.try_lock().unwrap();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            lock.unlock().unwrap();
        });
        pick(&mut rt, Some(profile.after()));
        reader.join().unwrap();
        assert_eq!(rt.state.workspace_notice, None, "{gate_name}");
        assert_eq!(rt.state.home.folder_path.as_deref(), profile.after().to_str());
    }
}

#[inline(never)]
fn local_picker_boxed() -> (Profile, store::Store, PathBuf, Box<Runtime<State>>) {
    let (profile, mut s) = Profile::create();
    show_old_turn(&mut s);
    let store = s.data.as_ref().unwrap().clone();
    let before = profile.0.join("before");
    locust_core::folders::use_folder(&store, &before, STAMP).unwrap();
    (profile, store, before, Box::new(Runtime::new(s, panel, (1215., 800.), Env::new(true, 1.))))
}
#[inline(never)]
fn local_picker_with_held_gate(gate_name: &str) {
    let (profile, store, before, mut rt) = local_picker_boxed();
    rt.frame(0.);
    let registry = std::fs::read(store.root().join("folders.json")).unwrap();
    let workspace = std::fs::read(store.root().join("workspace.json")).unwrap();
    let receipt = native::open_folder_receipt(&store).unwrap();
    press(&mut rt, "fixture-choose-folder");
    let lock = std::fs::OpenOptions::new().read(true).write(true)
        .open(store.root().join(format!("{gate_name}.lock"))).unwrap();
    lock.try_lock().unwrap();
    pick(&mut rt, Some(profile.after()));
    // Core's held-gate test proves the nonwaiting road without a timing
    // assertion. This mounted test proves the real chooser's outcome once
    // its short wait is over.
    assert_eq!(rt.state.workspace_notice.as_deref(),
        Some("Another Locust is saving this data. Nothing was changed; please try again."));
    assert!(is(&rt.state, Page::Conversation));
    assert!(rt.state.ledger.is_some());
    assert_eq!(rt.state.home.folder_path.as_deref(), before.to_str());
    lock.unlock().unwrap();
    assert_eq!(std::fs::read(store.root().join("folders.json")).unwrap(), registry);
    assert_eq!(std::fs::read(store.root().join("workspace.json")).unwrap(), workspace);
    assert!(native::open_folder_receipt(&store).unwrap() == receipt);
    press(&mut rt, "fixture-choose-folder");
    pick(&mut rt, Some(profile.after()));
    assert!(is(&rt.state, Page::Home));
    assert_eq!(rt.state.home.folder_path.as_deref(), profile.after().to_str());
    assert!(locust_core::folders::list(&store).unwrap().iter()
        .any(|row| row.path == profile.after().to_string_lossy()));
    assert_eq!(rt.state.workspace_notice, None);
}

#[test]
#[inline(never)]
fn job256_f1708_actual_folder_pick_learns_its_origin_on_the_worker() {
    let (profile, store, _, mut rt) = local_picker_boxed();
    rt.frame(0.0);
    let path = profile.after();
    std::fs::create_dir_all(path.join(".git")).unwrap();
    let remote = "https://example.invalid/team/fixture.git";
    std::fs::write(path.join(".git/config"), format!("[remote \"origin\"]\nurl = {remote}\n")).unwrap();
    press(&mut rt, "fixture-choose-folder");
    pick(&mut rt, Some(path.clone()));
    assert_eq!(rt.state.home.folder_path.as_deref(), path.to_str());
    let id = locust_core::people::workspace_id(&path);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.folder_remote_jobs.get(&id).is_some_and(|job| job.is_pending()) {
        assert!(std::time::Instant::now() < until, "origin worker did not settle");
        std::thread::yield_now();
    }
    let row = locust_core::folders::list(&store).unwrap().into_iter().find(|row| row.id == id).unwrap();
    assert_eq!(row.remote.as_deref(), Some(remote), "the real pick gave its origin to the saved folder");
    rt.update(|s, _| poll_folder_remotes(s));
    assert!(rt.state.folder_remote_jobs.is_empty(), "finished workers do not accumulate");
}

fn cloud_state(profile: &Profile, s: &mut State) -> crate::claude_cloud_panel::CloudFolder {
    show_old_turn(s);
    s.cloud.open = true;
    crate::claude_cloud_panel::CloudFolder {
        id: "ws_after".into(), name: "After".into(), repo: "fixture/after".into(),
        path: profile.after().to_string_lossy().into_owned(), environment_ready: true,
    }
}

// Electron App.tsx:11351–11353 and :7562–7571, CloudTasks.tsx uses the same workspace-selection callback.
#[test]
fn the_cloud_projects_open_press_changes_the_window_folder() {
    let (profile, mut s) = Profile::create();
    let folder = cloud_state(&profile, &mut s);
    s.cloud.panel.place = Some(crate::claude_cloud_panel::CloudWhere::default());
    s.cloud.panel.folders = Some(vec![folder]);
    let mut rt = window(s);
    press(&mut rt, "cloud-tasks-open-ws_after");
    assert_eq!(rt.state.home.folder_path.as_deref(), profile.after().to_str());
    assert!(rt.state.ledger.is_none());
}

// Electron main/index.ts:6399–6406 refuses a folder that vanished under a previously shown Open.
#[test]
fn a_cloud_folder_that_disappeared_after_draw_does_not_close_the_conversation() {
    let (profile, mut s) = Profile::create();
    let folder = cloud_state(&profile, &mut s);
    s.cloud.panel.place = Some(crate::claude_cloud_panel::CloudWhere::default());
    s.cloud.panel.folders = Some(vec![folder]);
    let mut rt = window(s);
    std::fs::remove_dir(profile.after()).unwrap();
    press(&mut rt, "cloud-tasks-open-ws_after");
    assert_eq!(rt.state.home.folder_path.as_deref(), profile.0.join("before").to_str());
    assert!(rt.state.ledger.is_some());
    assert_eq!(rt.state.status, format!("{} is not there any more.", profile.after().display()));
}

#[test]
fn the_codex_environment_open_press_changes_the_window_folder() {
    let (profile, mut s) = Profile::create();
    let folder = cloud_state(&profile, &mut s);
    s.ledger.as_mut().unwrap().header.runtime = Some("codex".into());
    s.cloud.codex.place = Some(crate::claude_cloud_panel::CloudWhere {
        repo: Some("fixture/before".into()), ..Default::default()
    });
    s.cloud.codex.environment = Some(locust_core::cloud_tasks::CloudEnvironment::Missing);
    s.cloud.codex.folders = Some(vec![folder]);
    let mut rt = window(s);
    press(&mut rt, "codex-cloud-env-open-ws_after");
    assert_eq!(rt.state.home.folder_path.as_deref(), profile.after().to_str());
    assert!(rt.state.ledger.is_none());
}

// Electron index.ts:10306 uses the existing workspace switch for a project named in a message.
#[test]
fn the_home_starter_folder_route_also_leaves_the_old_conversation() {
    let (profile, mut s) = Profile::create();
    show_old_turn(&mut s);
    s.home.folder_path = Some(s.data.as_ref().unwrap().root().to_string_lossy().into_owned());
    std::fs::create_dir(profile.after().join(".git")).unwrap();
    let text = format!("Check `{}`", profile.after().display());
    crate::home_panel::maybe_switch_named_folder(&mut s, &text, &mut Tx::default());
    assert_eq!(s.home.folder_path.as_deref(), profile.after().to_str());
    assert!(s.ledger.is_none());
}

// case: App.tsx:7256 `refreshForFolder()` — a successful pick reads the new folder's history.
#[test]
fn a_successful_project_pick_reads_the_new_folders_history() {
    // The history read uses the process's one engine store: give it its own test process.
    const CHILD: &str = "LOCUST_TEST_PROJECT_PICK_HISTORY_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::a_successful_project_pick_reads_the_new_folders_history");
        let name = name.split_once("::").map_or(name, |(_, rest)| rest);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    let (profile, mut s) = Profile::create();
    let _engine = native::hooks::install(s.data.clone().unwrap(), None);
    s.demo = false;
    let mut rt = window(s);
    assert!(!rt.state.recents.is_pending());
    press(&mut rt, "fixture-choose-folder");
    pick(&mut rt, Some(profile.after()));
    assert_eq!(rt.state.home.folder_path.as_deref(), profile.after().to_str());
    assert!(rt.state.recents.is_pending() || rt.state.recents.take().is_some(),
        "the new folder's history was not read");
}

#[test]
fn job233_real_picker_failure_keeps_workspace_and_its_contextual_retry() {
    let (profile,mut s)=Profile::create();
    show_old_turn(&mut s);
    s.home.folder_path=None;
    let original=s.draft.text.clone();
    let mut rt=Box::new(Runtime::new(s,crate::view,(1219.0,800.0),Env::new(true,1.0)));
    rt.frame(0.016);
    rt.frame(0.016);
    press(&mut rt,"plus");
    for _ in 0..30 {rt.frame(0.016);}
    press(&mut rt,"plus-folder");
    assert_eq!(rt.file_dialog().unwrap().0,rune::FileDialogKind::Folder);
    rt.resolve_file_dialog_failure("made-up picker failure").unwrap();
    rt.frame(0.016);
    let notice=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("workspace-picker-notice")).expect("the chooser answer is visible");
    assert_eq!(notice.role,"alert");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("The folder could not be chosen. The workspace is unchanged.")));
    assert_eq!(rt.state.home.folder_path,None);
    assert_eq!(rt.state.draft.text,original);
    for _ in 0..30 {rt.frame(0.016);}
    press(&mut rt,"workspace-picker-retry");
    assert_eq!(rt.file_dialog().unwrap().0,rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(Some(profile.after())).unwrap();
    rt.frame(0.016);
    assert!(rt.state.workspace_notice.is_none());
    assert!(rt.find("workspace-picker-notice").is_none());
}
