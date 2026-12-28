//! Electron's `main/a-cursor-run-leaves-cursor-as-it-was.test.ts`, one Rust test per case, with its values. Every test
//! uses a temp folder, never the real `~/.cursor`.
use super::*;
use serde_json::json;
use std::path::Path;

fn grok() -> Value {
    json!({
        "model": {"modelId": "grok-4.7", "displayName": "Grok 4.7 256K Medium", "maxMode": false},
        "selectedModel": {"modelId": "grok-4.7", "parameters": [{"id": "context", "value": "256k"}, {"id": "reasoning_effort", "value": "medium"}]},
        "modelSelectionHistory": ["grok-4.7", "claude-opus-5"]
    })
}
fn composer() -> Value {
    json!({
        "model": {"modelId": "composer-2.5", "displayName": "Composer 2.5", "maxMode": false},
        "selectedModel": {"modelId": "composer-2.5", "parameters": [{"id": "fast", "value": "false"}]},
        "modelSelectionHistory": ["composer-2.5", "grok-4.7", "claude-opus-5"]
    })
}
fn sign_in() -> Value {
    json!({"authInfo": {"accessToken": "not-a-real-token-7f3a", "email": "person@example.com"}, "permissions": {"allow": ["Shell(ls)"]}})
}
fn merged(parts: &[Value], version: Option<i64>) -> Value {
    let mut m = Map::new();
    for p in parts {
        for (k, v) in p.as_object().unwrap() {
            m.insert(k.clone(), v.clone());
        }
    }
    if let Some(v) = version {
        m.insert("version".into(), json!(v));
    }
    Value::Object(m)
}

struct Fixture {
    dir: PathBuf,
    file: PathBuf,
    kept: PathBuf,
}
impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("locust-cursor-default-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self { file: dir.join("cli-config.json"), kept: dir.join("cursor-default-model.json"), dir }
    }
    fn write(&self, v: &Value) {
        fs::write(&self.file, serde_json::to_string_pretty(v).unwrap()).unwrap();
    }
    fn config(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(&self.file).unwrap()).unwrap()
    }
    fn guard(&self) -> CursorDefaultModel {
        CursorDefaultModel::new(self.file.clone(), self.kept.clone())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(Path::new(&self.dir));
    }
}

#[test]
fn is_put_back_when_the_run_ends_and_everything_else_in_the_file_comes_back_exactly_the_sign_in_included() {
    let f = Fixture::new("putback");
    f.write(&merged(&[sign_in(), grok()], Some(1)));
    let g = f.guard();
    g.before("composer-2.5");
    f.write(&merged(&[sign_in(), composer()], Some(1)));
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], Some(1)));
    assert!(fs::read_to_string(&f.file).unwrap().starts_with("{\n  \"authInfo\""));
    assert!(fs::read_to_string(&f.kept).is_err());
}

#[cfg(unix)]
#[test]
fn a_private_file_stays_private_and_a_link_stays_a_link() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new("private");
    let real = f.dir.join("elsewhere.json");
    fs::write(&real, "{}").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&real, &f.file).unwrap();
    f.write(&merged(&[sign_in(), grok()], Some(1)));
    let g = f.guard();
    g.before("composer-2.5");
    f.write(&merged(&[sign_in(), composer()], Some(1)));
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], Some(1)));
    assert!(fs::symlink_metadata(&f.file).unwrap().file_type().is_symlink());
    assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn never_keeps_the_sign_in_anywhere_of_its_own_even_mid_run() {
    let f = Fixture::new("signin");
    f.write(&merged(&[sign_in(), grok()], None));
    let g = f.guard();
    g.before("composer-2.5");
    let kept = fs::read_to_string(&f.kept).unwrap();
    assert!(!kept.contains("not-a-real-token"));
    assert!(!kept.contains("person@example.com"));
    assert!(kept.contains("grok-4.7"));
}

#[test]
fn leaves_it_alone_when_the_person_chose_another_model_themselves_during_the_run() {
    let f = Fixture::new("theirs");
    f.write(&merged(&[sign_in(), grok()], None));
    let g = f.guard();
    g.before("composer-2.5");
    let theirs = json!({"model": {"modelId": "gpt-6-sol"}, "selectedModel": {"modelId": "gpt-6-sol"}, "modelSelectionHistory": ["gpt-6-sol"]});
    f.write(&merged(&[sign_in(), theirs.clone()], None));
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), theirs], None));
}

#[test]
fn with_runs_overlapping_puts_back_the_state_before_the_first_when_the_last_ends() {
    let f = Fixture::new("overlap");
    f.write(&merged(&[sign_in(), grok()], None));
    let g = f.guard();
    g.before("composer-2.5");
    f.write(&merged(&[sign_in(), composer()], None));
    g.before("composer-2.5[fast=true]");
    g.after();
    assert_eq!(f.config()["model"], composer()["model"]);
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], None));
}

#[test]
fn is_put_back_on_the_next_start_when_locust_quit_mid_run() {
    let f = Fixture::new("recover");
    f.write(&merged(&[sign_in(), grok()], None));
    f.guard().before("composer-2.5");
    f.write(&merged(&[sign_in(), composer()], None));
    f.guard().recover();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], None));
    assert!(fs::read_to_string(&f.kept).is_err());
}

#[test]
fn does_nothing_when_there_is_no_cursor_config_or_the_run_changed_nothing() {
    let f = Fixture::new("nothing");
    let g = f.guard();
    g.before("composer-2.5");
    g.after();
    assert!(fs::read_to_string(&f.file).is_err());
    f.write(&merged(&[sign_in(), grok()], None));
    let text = fs::read_to_string(&f.file).unwrap();
    g.before("grok-4.7");
    g.after();
    assert_eq!(fs::read_to_string(&f.file).unwrap(), text);
}

#[test]
fn is_put_back_when_the_run_named_a_list_id_cursor_saves_as_its_base_id_composer_2_5_fast_is_composer_2_5() {
    let f = Fixture::new("base");
    f.write(&merged(&[sign_in(), grok()], None));
    let g = f.guard();
    g.before("composer-2.5-fast");
    let mut c = merged(&[sign_in(), composer()], None);
    c["selectedModel"] = json!({"modelId": "composer-2.5", "parameters": [{"id": "fast", "value": "true"}]});
    f.write(&c);
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], None));
}

#[test]
fn matches_a_model_to_the_id_it_is_saved_under_and_nothing_else() {
    assert!(named_model("composer-2.5-fast", Some("composer-2.5")));
    assert!(named_model("grok-4.7-256k-medium", Some("grok-4.7")));
    assert!(named_model("composer-2.5[fast=true]", Some("composer-2.5")));
    assert!(named_model("composer-2.5", Some("composer-2.5")));
    assert!(!named_model("composer-2.5", Some("gpt-6-sol")));
    assert!(!named_model("grok-4.7", Some("grok-4.6")));
    assert!(named_model("gpt-6", Some("gpt-6-sol")));
    assert!(!named_model("composer-2.5", None));
}

#[test]
fn reads_a_model_with_bracketed_options_as_its_plain_id() {
    assert_eq!(base_model_id("composer-2.5[fast=true]"), "composer-2.5");
    assert_eq!(base_model_id("grok-4.7"), "grok-4.7");
}

/// codex-mission.ts adds Cursor's connector rules only for `runtime === 'cursor' && effectiveSandbox === 'workspace-write'`.
#[test]
fn adds_connector_rules_only_for_a_cursor_edit_run() {
    use crate::approval::Mode;
    assert!(adds_connector_rules("cursor", Mode::AcceptEdits));
    assert!(adds_connector_rules("cursor", Mode::ApproveEach));
    assert!(!adds_connector_rules("cursor", Mode::Auto));
    assert!(!adds_connector_rules("cursor", Mode::Ask));
    assert!(!adds_connector_rules("cursor", Mode::Plan));
    assert!(!adds_connector_rules("codex", Mode::AcceptEdits));
}

/// Round 33 (Colin's ask 49, the window's first frame): the launch's Cursor lookup can wait on npm (a PATH miss asks
/// `npm config get prefix` for npm's bin folder, a second or more on some Macs), and the window's setup made it on its
/// own thread before the window existed. Counted by thread, never timed: the lookup and the warm-up each run once, and
/// neither on the thread that asked.
#[test]
fn the_launch_looks_for_cursor_and_warms_its_connectors_off_the_windows_thread() {
    use std::sync::{Arc, Mutex};
    let asking = std::thread::current().id();
    let lookups = Arc::new(Mutex::new(Vec::new()));
    let warms = Arc::new(Mutex::new(Vec::new()));
    let (l, w) = (lookups.clone(), warms.clone());
    let aside = warm_aside(
        move || {
            l.lock().unwrap().push(std::thread::current().id());
            true
        },
        move || w.lock().unwrap().push(std::thread::current().id()),
    );
    if let Some(aside) = aside {
        aside.join().unwrap();
    }
    let lookups = lookups.lock().unwrap().clone();
    let warms = warms.lock().unwrap().clone();
    assert_eq!(lookups.len(), 1, "the lookup runs once");
    assert_eq!(warms.len(), 1, "a Cursor CLI found warms its connector list once");
    assert_eq!(lookups.iter().filter(|id| **id == asking).count(), 0, "no lookup on the window's thread");
    assert_eq!(warms.iter().filter(|id| **id == asking).count(), 0, "no warm-up on the window's thread");
}

/// With no Cursor CLI on this computer nothing is warmed (recover_on_startup before round 33: `find_named` then `warm`
/// only when it is found).
#[test]
fn no_cursor_cli_no_warm_up() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let lookups = Arc::new(AtomicUsize::new(0));
    let warms = Arc::new(AtomicUsize::new(0));
    let (l, w) = (lookups.clone(), warms.clone());
    let aside = warm_aside(
        move || {
            l.fetch_add(1, Ordering::SeqCst);
            false
        },
        move || {
            w.fetch_add(1, Ordering::SeqCst);
        },
    );
    if let Some(aside) = aside {
        aside.join().unwrap();
    }
    assert_eq!(lookups.load(Ordering::SeqCst), 1);
    assert_eq!(warms.load(Ordering::SeqCst), 0);
}

#[test]
fn an_overlapping_run_whose_model_cursor_never_saved_does_not_hide_the_first_ones() {
    let f = Fixture::new("overlap-unsaved");
    f.write(&merged(&[sign_in(), grok()], None));
    let g = f.guard();
    g.before("composer-2.5");
    f.write(&merged(&[sign_in(), composer()], None));
    g.before("gpt-6-sol");
    g.after();
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], None));
}

#[test]
fn what_could_not_be_put_back_is_kept_and_not_taken_for_the_persons_choice() {
    let f = Fixture::new("unreadable");
    f.write(&merged(&[sign_in(), grok()], None));
    let g = f.guard();
    g.before("composer-2.5");
    fs::write(&f.file, "{ half a fi").unwrap();
    g.after();
    assert!(f.kept.exists(), "the person's own model is still written down");
    f.write(&merged(&[sign_in(), composer()], None));
    g.before("composer-2.5");
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], None));
    assert!(!f.kept.exists());
}

/// A settings file others on the computer may read is put back as it was, not made private.
#[cfg(unix)]
#[test]
fn a_file_put_back_keeps_the_permissions_it_had() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new("keeps-mode");
    f.write(&merged(&[sign_in(), grok()], Some(1)));
    fs::set_permissions(&f.file, fs::Permissions::from_mode(0o644)).unwrap();
    let g = f.guard();
    g.before("composer-2.5");
    f.write(&merged(&[sign_in(), composer()], Some(1)));
    g.after();
    assert_eq!(f.config(), merged(&[sign_in(), grok()], Some(1)));
    assert_eq!(fs::metadata(&f.file).unwrap().permissions().mode() & 0o777, 0o644);
}
