use super::*;

fn response() -> Value {
    json!({
        "running": ["turn_a", "turn_b"], "mid_turn": ["turn_a"],
        "running_checks": [["turn_a", "check_a"], ["turn_b", "check_b"]],
        "waiting": [
            {"approvalId": "card_a", "missionId": "turn_a", "runtime": "claude", "kind": "file-change", "detail": "x".repeat(300_000)},
            {"approvalId": "card_b", "missionId": "turn_b", "runtime": "claude", "kind": "file-change", "detail": "short"},
        ],
    })
}

#[test]
fn reading_the_running_count_does_not_copy_large_waiting_cards() {
    let client = Client::new(PathBuf::new());
    let (reads, _) = reads_from(&response());
    assert_eq!(reads.waiting[0].detail.len(), 300_000);
    *crate::invariants::lock(&client.inner.reads) = Some(reads.into());
    WHOLE_READ_COPIES.with(|n| n.set(0));
    // This is the same EngineApi call made by the window's keep-awake poll.
    let api: &dyn EngineApi = &client;
    for _ in 0..10 {
        assert_eq!(api.running(), ["turn_a", "turn_b"], "running names come from the cached running field");
        assert_eq!(api.running_checks().len(), 2);
        assert_eq!(api.taking_mid_turn(), ["turn_a"]);
        assert!(api.owns("turn_b"));
    }
    assert_eq!(WHOLE_READ_COPIES.with(|n| n.get()), 0, "unrelated field reads must not clone any waiting cards");
    assert_eq!(api.waiting()[0].detail.len(), 300_000);
}

#[test]
fn the_read_change_key_keeps_content_duplicates_and_ignores_list_order() {
    let first = response();
    let key = |v: &Value| reads_from(v).0.fingerprint;
    let mut second = first.clone();
    for field in ["running", "running_checks", "waiting"] {
        second[field].as_array_mut().unwrap().reverse();
    }
    second["mid_turn"] = json!(["turn_b"]);
    second["room_notices"] = json!([{"roomId": "room_a", "roomName":"Room", "message":"A notice"}]);
    assert_eq!(key(&first), key(&second), "order, mid-turn and notices are not part of the ordinary change key");
    for (field, replacement) in [
        ("running", json!(["turn_a", "turn_b", "turn_b"])),
        ("running_checks", json!([["turn_a", "new_check"], ["turn_b", "check_b"]])),
        ("waiting", json!([{"approvalId": "card_a", "missionId": "turn_a", "runtime": "claude", "kind": "file-change", "detail": "edited"}])),
    ] {
        let mut second = first.clone();
        second[field] = replacement;
        assert_ne!(key(&first), key(&second), "notice a changed {field} list");
    }
}

#[test]
fn the_reader_wakes_for_content_or_a_notice_but_not_reordering() {
    let client = Client::new(PathBuf::new());
    let mut first = response();
    let (reads, _) = reads_from(&first);
    *crate::invariants::lock(&client.inner.reads) = Some(reads.into());
    let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&wakes);
    *crate::invariants::lock(&client.inner.wake) = Some(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    first["waiting"].as_array_mut().unwrap().reverse();
    client.inner.accept_reads(0, &first);
    assert_eq!(wakes.load(Ordering::Relaxed), 0, "reordering the same approvals does not wake");
    first["waiting"][0]["detail"] = json!("edited while waiting");
    client.inner.accept_reads(0, &first);
    assert_eq!(wakes.load(Ordering::Relaxed), 1, "a changed approval wakes the window");
    assert_eq!(client.waiting()[0].detail, "edited while waiting");

    first["room_notices"] = json!([{"roomId": "room_a", "roomName": "Room", "message": "A notice"}]);
    client.inner.accept_reads(0, &first);
    assert_eq!(wakes.load(Ordering::Relaxed), 2, "a room notice still wakes the window");
    assert_eq!(client.room_notices()[0].message, "A notice");
    assert!(client.room_notices().is_empty());
}

#[test]
fn the_end_attention_state_changes_the_read_key_before_any_other_read_changes() {
    let mut first = response();
    first["end_unsaid"] = json!(["turn_a"]);
    first["end_carried"] = json!([]);
    let before = reads_from(&first).0.fingerprint;
    first["end_unsaid"] = json!([]);
    first["end_carried"] = json!(["turn_a"]);
    assert_ne!(before, reads_from(&first).0.fingerprint, "a carried turn must wake the window even without another running-list change");
}

#[test]
fn an_engine_memory_update_wakes_the_window_once_even_on_a_stale_read() {
    let client = Client::new(PathBuf::new());
    let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&wakes);
    *crate::invariants::lock(&client.inner.wake) = Some(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    client.inner.changes.store(1, Ordering::Relaxed);
    let mut said = response();
    let memory = crate::people::MemoryChanged {
        by: "fixture".into(), kept: vec!["fact".into()], proposed: vec!["proposal".into()],
        forgotten: vec!["forgotten".into()], rewritten: vec!["rewritten".into()],
        proposed_changes: vec!["changed".into()], proposed_forgets: vec!["forget".into()],
        proposed_tidy: 2, tidy_refused: vec!["refused".into()], about_you_suggested: vec!["about".into()],
    };
    said["memory_changes"] = memory_changes_json(&[memory.clone()]);
    client.inner.accept_reads(0, &said);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    assert_eq!(client.memory_changes(), vec![memory]);
    assert!(client.memory_changes().is_empty());
    assert!(crate::invariants::lock(&client.inner.reads).is_none(), "stale snapshot is not retained");
}

#[test]
fn the_window_uses_the_engines_carried_and_undecided_missions() {
    let client = Client::new(PathBuf::new());
    let mut said = response();
    said["end_unsaid"] = json!(["turn_a"]);
    said["end_carried"] = json!(["turn_b"]);
    client.inner.accept_reads(0, &said);
    assert_eq!(client.may_tell_of_end("turn_a"), None);
    assert_eq!(client.may_tell_of_end("turn_b"), Some(false));
    assert_eq!(client.may_tell_of_end("turn_c"), Some(true));
    said["end_unsaid"] = json!([]);
    client.inner.accept_reads(0, &said);
    assert_eq!(client.may_tell_of_end("turn_a"), Some(true));
}

#[test]
fn checkpoint_changes_are_never_retried_after_an_unknown_reply() {
    for op in ["undo-checkpoint", "put-back-checkpoint"] {
        assert!(!only_reads(&json!({"op": op})));
    }
}

// Electron startPhase.ts:13–45 routes the phase to a run before it has a
// mission id, and carries it when that id arrives. The existing read bundle
// carries the owner's phases, and a changed phase alone wakes the window.
#[test]
fn a_start_phase_is_kept_in_the_cached_read_bundle_by_its_exact_send() {
    use crate::start_timing::{Clock, Phase};

    // The real bundled answer also drains room notices; isolate it from
    // other native tests in this process, rather than draining their mail.
    const CHILD: &str = "LOCUST_TEST_START_PHASE_READS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "engine_process::cached_fields_tests::a_start_phase_is_kept_in_the_cached_read_bundle_by_its_exact_send", "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        let output = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success() && output.contains("1 passed"), "{output}\n{}", String::from_utf8_lossy(&child.stderr));
        return;
    }
    let root = std::env::temp_dir().join(format!("locust-start-phase-{}", crate::invariants::unique_nanos()));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let folder = Cleanup(root.clone());
    let store = crate::store::Store::new(folder.0.join("native"), folder.0.join("electron")).unwrap();
    let _hooks = native::hooks::install(store, None);

    let key = |kind| format!("phase_{kind}_{}", crate::invariants::unique_nanos());
    let (one, two, mission) = (key("one"), key("two"), key("mission"));
    let first = Clock::sent();
    first.track(Some(&one), "codex");
    first.mark(Phase::Looking);
    let second = Clock::sent();
    second.track(Some(&two), "claude");
    second.mark(Phase::Briefing);
    let client = Client::new(PathBuf::new());
    let snapshot = || answer_chat_loopback(&json!({"op":"reads"}))["ok"].clone();
    let first_response = snapshot();
    client.inner.accept_reads(0, &first_response);
    assert_eq!(client.start_label(&one).as_deref(), Some("Looking for Codex"));
    assert_eq!(client.start_label(&two).as_deref(), Some("Briefing"));

    let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = wakes.clone();
    *crate::invariants::lock(&client.inner.wake) = Some(Arc::new(move || {
        seen.fetch_add(1, Ordering::Relaxed);
    }));
    second.mark(Phase::ReadingFolder);
    first.admitted(&mission);
    client.inner.accept_reads(0, &snapshot());
    assert_eq!(client.start_label(&two).as_deref(), Some("Reading the folder"));
    assert_eq!(client.start_label(&mission).as_deref(), Some("Looking for Codex"));
    assert_eq!(client.start_label(&one).as_deref(), Some("Looking for Codex"));
    assert_eq!(wakes.load(Ordering::Relaxed), 1, "phase-only changes are enough to wake the window");

    first.mark(Phase::StartingRuntime);
    first.began();
    client.inner.accept_reads(0, &snapshot());
    assert_eq!(client.start_label(&one), None);
    assert_eq!(client.start_label(&mission), None);
    assert_eq!(client.start_label(&two).as_deref(), Some("Reading the folder"));
    drop(second);
    client.inner.accept_reads(0, &snapshot());
    assert_eq!(client.start_label(&two), None, "a refused or abandoned start leaves no phase behind");
    client.inner.accept_reads(0, &json!({}));
    assert_eq!(client.start_label(&one), None, "an older engine leaves the renderer's generic fallback");

    // In the window's own process nothing reads a bundle: the start itself wakes the window, once for each new phase and
    // once when the runtime speaks. The wake is put in place directly, without the look at Electron's folder that
    // `on_change` begins.
    let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let heard = told.clone();
    *crate::invariants::lock(&crate::engine_api::ON_CHANGE) = Some(Arc::new(move || {
        heard.fetch_add(1, Ordering::Relaxed);
    }));
    let third = Clock::sent();
    third.track(Some(&key("three")), "codex");
    let count = |what: &str, expected| assert_eq!(told.load(Ordering::Relaxed), expected, "{what}");
    third.mark(Phase::Looking);
    count("the first phase wakes the window", 1);
    third.mark(Phase::Looking);
    count("the same phase again changes nothing on screen", 1);
    third.mark(Phase::Briefing);
    count("the next phase wakes it again", 2);
    third.began();
    count("the runtime's first word takes the starting line away", 3);
    third.began();
    count("and only once", 3);
    *crate::invariants::lock(&crate::engine_api::ON_CHANGE) = None;
}
