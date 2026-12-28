use super::*;
use crate::carry_on::CarryOnAlso;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

fn run_in_child(env_key: &str, test_name: &str) -> bool {
    if std::env::var_os(env_key).is_some() {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test_name, "--nocapture"])
        .env(env_key, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{stderr}"
    );
    false
}

fn write_stopped_missions(t: &Temp, count: usize) -> Vec<String> {
    let store = t.store();
    let work = t.0.join("work");
    fs::create_dir_all(&work).unwrap();
    let mut owners = serde_json::Map::new();
    let mut ids = Vec::with_capacity(count);
    for i in 0..count {
        let id = format!("mission_carry_{i:04}");
        let mut w = LedgerWriter::create_runtime_with(
            &store,
            &id,
            "Fix it",
            "m",
            "codex",
            "codex",
            &[],
            None,
            &json!({"mode": "ask", "sandbox": "read-only"}),
        )
        .unwrap();
        w.append("run.started", json!({}), None).unwrap();
        drop(w);
        owners.insert(id.clone(), json!("tm_carry"));
        ids.push(id);
    }
    store
        .save_json(
            "teammates.json",
            &json!({
                "schemaVersion": 1,
                "teammates": [{
                    "teammateId": "tm_carry",
                    "name": "Carry",
                    "role": "Custom",
                    "hue": "lime",
                    "createdAt": "2026-11-12T00:00:00.000Z",
                    "folder": work.to_string_lossy(),
                    "route": {"runtime": "claude", "model": "haiku", "mode": "ask"}
                }],
                "missionOwners": owners,
                "settings": {"planRunsOut": null}
            }),
        )
        .unwrap();
    ids
}

fn wait_idle(id: &str) {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    while owns(id) {
        assert!(Instant::now() < deadline, "timed out waiting for {id}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn carried_stops_growing_at_electron_limit_and_keeps_newest() {
    if !run_in_child(
        "LOCUST_CARRIED_CAP_CHILD",
        "native::tests::carry_and_kilo_bounds_tests::carried_stops_growing_at_electron_limit_and_keeps_newest",
    ) {
        return;
    }
    let t = Temp::new();
    let _g = hooks::install(t.store(), Some((PathBuf::from("/bin/true"), Vec::new())));
    let ids = write_stopped_missions(&t, 510);
    let also = CarryOnAlso { cut_off: true, message: None, account: None };
    for id in &ids {
        let (started, _, _) = carry_with(id, "codex", None, &also).unwrap();
        wait_idle(&started);
    }

    let (_, carried) = end_attention_state();
    assert_eq!(carried.len(), 500, "CARRIED must stop growing at Electron's 500-entry limit");
    // Oldest 10 fell out; newest 500 are kept.
    assert_eq!(may_tell_of_end(&ids[0]), Some(true), "oldest carried id should have been shed");
    assert_eq!(may_tell_of_end(&ids[9]), Some(true), "10th oldest carried id should have been shed");
    assert_eq!(may_tell_of_end(&ids[10]), Some(false), "500th newest carried id must stay");
    assert_eq!(may_tell_of_end(&ids[509]), Some(false), "newest carried id must stay");
    assert_eq!(
        carry_with(&ids[509], "codex", None, &also).unwrap_err(),
        "This turn was already carried on."
    );
}

#[test]
fn a_still_running_carried_turn_is_not_forgotten_early() {
    if !run_in_child(
        "LOCUST_CARRIED_LIVE_CHILD",
        "native::tests::carry_and_kilo_bounds_tests::a_still_running_carried_turn_is_not_forgotten_early",
    ) {
        return;
    }
    let t = Temp::new();
    let _g = hooks::install(t.store(), fake("slow"));
    let ids = write_stopped_missions(&t, 1);
    let also = CarryOnAlso { cut_off: true, message: None, account: None };
    let (started, _, _) = carry_with(&ids[0], "codex", None, &also).unwrap();
    // While the carried turn is still running, a second carry-on press must be refused and end attention suppressed.
    assert!(owns(&started), "carried turn should still be running");
    assert_eq!(may_tell_of_end(&ids[0]), Some(false));
    assert_eq!(
        carry_with(&ids[0], "codex", None, &also).unwrap_err(),
        "This turn was already carried on."
    );
    let _ = stop(&started);
    finished(&started);
}

#[cfg(unix)]
fn write_fake_kilo(bin_dir: &Path) {
    fs::create_dir_all(bin_dir).unwrap();
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m4-kilo-acp.py");
    let script = format!(
        "#!/bin/sh\n\
         if [ -n \"$LOCUST_KILO_LOG\" ]; then printf '%s\\n' \"$KILO_CONFIG_DIR\" >> \"$LOCUST_KILO_LOG\"; fi\n\
         if [ -n \"$LOCUST_KILO_READY\" ] && [ -n \"$LOCUST_KILO_GO\" ]; then\n\
           printf 'alive\\n' > \"$KILO_CONFIG_DIR/during-run.txt\"\n\
           printf '%s\\n' \"$KILO_CONFIG_DIR\" > \"$LOCUST_KILO_READY.part\"\n\
           mv \"$LOCUST_KILO_READY.part\" \"$LOCUST_KILO_READY\"\n\
           while [ ! -f \"$LOCUST_KILO_GO\" ]; do sleep 0.02; done\n\
           [ -d \"$KILO_CONFIG_DIR\" ] && [ -f \"$KILO_CONFIG_DIR/during-run.txt\" ] || exit 9\n\
         fi\n\
         exec python3 '{fixture}' sessions \"$@\"\n"
    );
    let kilo = bin_dir.join("kilo");
    fs::write(&kilo, script).unwrap();
    let mut perms = fs::metadata(&kilo).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&kilo, perms).unwrap();
}

#[cfg(unix)]
fn kilo_teammate(work: &Path) -> Teammate {
    Teammate {
        id: "tm_kilo".into(),
        name: "Kilo".into(),
        role: "Custom".into(),
        runtime: Some("kilo".into()),
        model: Some("kilo/kilo-auto/free".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(work.to_string_lossy().into()),
    }
}

#[cfg(unix)]
#[test]
fn panel_kilo_run_removes_its_temp_folder_when_done() {
    if !run_in_child(
        "LOCUST_PANEL_KILO_CLEANUP_CHILD",
        "native::tests::carry_and_kilo_bounds_tests::panel_kilo_run_removes_its_temp_folder_when_done",
    ) {
        return;
    }
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let bin = t.0.join("bin");
    write_fake_kilo(&bin);
    let log = t.0.join("kilo-homes.log");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    unsafe {
        std::env::set_var("PATH", &path);
        std::env::set_var("LOCUST_KILO_LOG", &log);
    }

    let work = t.0.join("work");
    let teammate = kilo_teammate(&work);
    for _ in 0..3 {
        let answer = run_once(&teammate, &work, "Check.").unwrap();
        assert_eq!(answer, "Kilo answered.");
    }

    let logged: Vec<PathBuf> = fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(PathBuf::from)
        .collect();
    assert_eq!(logged.len(), 3, "expected 3 panel Kilo runs");
    let leaked: Vec<PathBuf> = logged.iter().filter(|p| p.exists()).cloned().collect();
    for dir in &leaked {
        let _ = fs::remove_dir_all(dir);
    }
    assert!(
        leaked.is_empty(),
        "panel Kilo runs must remove their locust-kilo temp folders when done; leaked: {leaked:?}"
    );
}

#[cfg(unix)]
#[test]
fn panel_kilo_run_keeps_its_temp_folder_alive_while_running() {
    if !run_in_child(
        "LOCUST_PANEL_KILO_ALIVE_CHILD",
        "native::tests::carry_and_kilo_bounds_tests::panel_kilo_run_keeps_its_temp_folder_alive_while_running",
    ) {
        return;
    }
    let t = Temp::new();
    let _g = hooks::install(t.store(), None);
    let bin = t.0.join("bin");
    write_fake_kilo(&bin);
    let ready = t.0.join("kilo-ready");
    let go = t.0.join("kilo-go");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    unsafe {
        std::env::set_var("PATH", &path);
        std::env::set_var("LOCUST_KILO_READY", &ready);
        std::env::set_var("LOCUST_KILO_GO", &go);
    }

    let work = t.0.join("work");
    let teammate = kilo_teammate(&work);
    let work_for_thread = work.clone();
    let handle = std::thread::spawn(move || run_once(&teammate, &work_for_thread, "Check while running."));

    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    while !ready.exists() {
        assert!(Instant::now() < deadline, "timed out waiting for fake Kilo to start");
        std::thread::sleep(Duration::from_millis(10));
    }
    let kilo_dir = PathBuf::from(fs::read_to_string(&ready).unwrap().trim());
    assert!(kilo_dir.is_dir(), "locust-kilo folder must exist while the panel run is running");
    assert!(kilo_dir.join("during-run.txt").is_file(), "files written by the live Kilo run must stay intact");

    fs::write(&go, "go\n").unwrap();
    let answer = handle.join().unwrap().unwrap();
    assert_eq!(answer, "Kilo answered.");
    if kilo_dir.exists() {
        let _ = fs::remove_dir_all(&kilo_dir);
    }
}
