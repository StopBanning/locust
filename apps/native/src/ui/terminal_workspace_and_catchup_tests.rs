use super::*;
use std::{fs, path::PathBuf, process::Command, sync::{Arc, mpsc}, time::Duration};

struct TestFolder(PathBuf);
impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Job 33: the window must read a real creation row, not just its first two kilobytes.
#[test]
fn terminal_keeps_the_conversations_folder_when_its_first_message_is_long() {
    const TEST_ENV: &str = "LOCUST_TERMINAL_LONG_FIRST_MESSAGE_TEST";
    let Some(root) = std::env::var_os(TEST_ENV).map(PathBuf::from) else {
        let temp = TestFolder(std::env::temp_dir().join(format!("locust-long-first-message-{}", locust_core::invariants::unique_nanos())));
        fs::create_dir_all(&temp.0).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", concat!(module_path!(), "::terminal_keeps_the_conversations_folder_when_its_first_message_is_long").split_once("::").unwrap().1])
            .env(TEST_ENV, &temp.0)
            .env("LOCUST_NATIVE_DATA", temp.0.join("native"))
            .env("APPDATA", temp.0.join("appdata"))
            .env("XDG_CONFIG_HOME", temp.0.join("config"))
            .env("HOME", temp.0.join("home"))
            .output()
            .unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    };
    let store = native::store().unwrap();
    let project = root.join("other-project");
    let selected = root.join("selected-conversations-folder");
    for dir in [&project, &selected] { fs::create_dir_all(dir).unwrap(); }
    native::set_open_folder(&store, &project).unwrap();
    locust_core::folders::learn(&store, &[("ws_selected".into(), selected.to_string_lossy().into_owned())]).unwrap();
    let id = "mission_long_first_message";
    let record = serde_json::json!({
        "schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1,
        "metadata": {"missionId": id, "prompt": "x".repeat(4096), "workspaceId": "ws_selected"}
    });
    fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
    fs::write(store.write_path(id).unwrap(), format!("{record}\n")).unwrap();
    let mut state = showing(Some(id));
    state.ledger.as_mut().unwrap().snapshot.tip = id.into();
    state.data = Some(store);
    assert_eq!(folder(&state), Some(selected.canonicalize().unwrap()),
        "the Terminal button still resolves the selected conversation, not the other open project");
}

fn showing(id: Option<&str>) -> State {
    let mut state = State::default();
    state.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: String::new(),
            runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None },
        conversation: Conversation { conversation_id: id.map(str::to_owned), turns: vec![] },
        items: vec![], dir: PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot::default(),
        due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.,
    });
    state
}

fn bring_back(state: &mut State, by_hand: bool, from: Option<&str>) {
    let (landed, ready) = mpsc::channel();
    state.terminal.asked_by_hand = by_hand;
    state.terminal.catchup_from = from.map(str::to_owned);
    state.terminal.catchup.set_waker(Arc::new(move || { let _ = landed.send(()); }));
    state.terminal.catchup.request((), |()| Ok(2));
    // Latest wakes after the result is available to poll. No wall-clock sleeps or repeat polling.
    ready.recv_timeout(Duration::from_secs(3)).expect("terminal catch-up result reached the window");
    assert!(poll(state));
}

#[test]
fn manual_terminal_catch_up_confirms_import_without_refreshing_the_open_thread() {
    let mut state = showing(Some("mission_shown"));
    bring_back(&mut state, true, Some("mission_shown"));
    assert_eq!(state.composer_note.as_deref(), Some("Brought back 2 terminal turns."));
    assert_eq!(state.ledger.as_ref().unwrap().due, f64::INFINITY,
        "the receipt answers the button without an automatic ledger refresh");
}

#[test]
fn terminal_catch_up_does_not_put_the_previous_conversations_receipt_in_this_one() {
    let mut state = showing(Some("mission_new_selection"));
    bring_back(&mut state, false, Some("mission_previous_selection"));
    assert_eq!(state.composer_note, None, "an automatic import must not speak into another thread");
    assert_eq!(state.ledger.as_ref().unwrap().due, f64::INFINITY);

    // Positive control: the same import on the conversation that still owns it should show and refresh.
    bring_back(&mut state, false, Some("mission_new_selection"));
    assert_eq!(state.composer_note.as_deref(), Some("Brought back 2 terminal turns."));
    assert_eq!(state.ledger.as_ref().unwrap().due, 0.);
}
