//! Cloud is explicitly addressed at the native start boundary. The shared
//! local gate refuses it safely until the remote driver is attached.
use super::*;
use crate::cloud_turn_dispatch::CloudDispatchError;
use std::fs;

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-native-cloud-start-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        fs::create_dir(root.join("work")).unwrap();
        Self { root }
    }

    fn store(&self) -> Store {
        Store::new(self.root.join("native"), self.root.join("electron")).unwrap()
    }

    fn send(&self) -> Send {
        Send {
            teammate: Teammate {
                id: "tm_fixture".into(), name: "Fixture".into(), role: String::new(),
                runtime: Some("codex".into()), model: Some("synthetic-model".into()), account: None,
                busy: false, runs_in: "ask".into(), folder: Some(self.root.join("work").to_string_lossy().into()),
            },
            conversation: None, prompt: "Do work on the cloud computer".into(), model: Some("synthetic-model".into()),
            effort: None,
        }
    }

    fn no_local_launch(&self, store: &Store) {
        assert_eq!(fs::read_dir(store.ledger_dir().unwrap()).map(|d| d.count()).unwrap_or(0), 0);
        assert!(!self.root.join("called").exists());
        assert!(!self.root.join("native/cloud-turns.json").exists());
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
}

struct Policy;
impl Policy {
    fn with(value: Value) -> Self {
        crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
            path: "fixture-policy.json".into(), present: true,
            policy: crate::org_policy::parse_policy(&value, &mut |_| {}).unwrap(), error: None,
        }));
        Self
    }
}
impl Drop for Policy {
    fn drop(&mut self) { crate::org_policy::use_policy_on_this_thread(None); }
}

fn refusal(result: Result<Started, CloudDispatchError>) -> String {
    match result {
        Err(CloudDispatchError::RuntimeStartFailed { message }) => message,
        Err(other) => panic!("unexpected cloud refusal {other:?}"),
        Ok(_) => panic!("unattached cloud sent a turn"),
    }
}

#[cfg(unix)]
#[test]
fn a_cloud_send_checks_the_real_native_gates_and_never_falls_through_to_local() {
    const CHILD: &str = "LOCUST_TEST_NATIVE_CLOUD_ADMISSION";
    if let Some(which) = std::env::var_os(CHILD) {
        let f = Fixture::new();
        let store = f.store();
        // An accidental local fallback can only start this fixture, never an
        // installed provider. The marker and ledger would make the test red.
        let fake = Some((PathBuf::from("/bin/sh"), vec![
            "-c".into(), "printf fixture > \"$1\"".into(), "fixture".into(),
            f.root.join("called").to_string_lossy().into(),
        ]));
        let _installed = hooks::install(store.clone(), fake);
        let _free_routes = crate::model_lists::hold_free_routes_for_test(false);
        let _policy = Policy::with(json!({}));
        if which == "off" {
            assert_eq!(refusal(send_cloud(f.send(), Origin::default())), crate::cloud_service::OFF_REASON);
            f.no_local_launch(&store);
            return;
        }
        // Main/index.ts:10094–10095: resolved route and cloud flag cross policy
        // before any prepare; a cloud refusal must not start a local turn.
        {
            let _managed = Policy::with(json!({"cloud": false}));
            let said = refusal(send_cloud(f.send(), Origin::default()));
            assert!(said.contains("Cloud computers and cloud tasks are off.") && said.contains("(cloud in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        {
            let _managed = Policy::with(json!({"allowedAgents": ["claude"]}));
            let said = refusal(send_cloud(f.send(), Origin::default()));
            assert!(said.contains("(allowedAgents in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        {
            let _managed = Policy::with(json!({"highestMode": "ask"}));
            let said = refusal(send_cloud(f.send(), Origin { mode: Some(Mode::AcceptEdits), ..Default::default() }));
            assert!(said.contains("(highestMode in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        {
            let _managed = Policy::with(json!({"monthlyLimitUsd": 10}));
            let at = chrono::Local::now().to_rfc3339();
            let lines = [
                json!({"recordType":"mission.created","metadata":{"missionId":"mission_fixture","runtime":"opencode","model":"provider/model","createdAt":at}}),
                json!({"recordType":"event","event":{"type":"run.completed","occurredAt":at,"sourceAdapter":"opencode","payload":{"usage":{"usd":10.0}}}}),
            ];
            fs::write(f.root.join("electron/mission-ledger/mission_fixture.jsonl"), lines.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
            let said = refusal(send_cloud(f.send(), Origin::default()));
            assert!(said.contains("10.00 USD") && said.contains("(monthlyLimitUsd in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        // Remove the fixture policy override to open the same common route.
        let _open = Policy::with(json!({}));
        // codex-mission.ts:1952–1962: these routes cannot use this computer.
        let mut wrong_runtime = f.send();
        wrong_runtime.teammate.runtime = Some("cursor".into());
        assert!(refusal(send_cloud(wrong_runtime, Origin::default())).contains("runs OpenCode, Claude Code and Codex teammates for now."));
        assert_eq!(refusal(send_cloud(f.send(), Origin {
            started_by: Some(json!({"kind":"side","of":"mission_fixture","question":1})), ..Default::default()
        })), "A question on the side is asked on this computer, not on your cloud computer.");
        let mut own_model = f.send();
        own_model.model = Some("own-fixture".into());
        assert_eq!(refusal(send_cloud(own_model, Origin::default())), "A model of your own answers from this computer, so it cannot go to your cloud computer. Pick an OpenCode model, or turn Cloud off.");
        // Codex-mission.ts:1954–1956, the transport is not attached yet.
        assert_eq!(refusal(send_cloud(f.send(), Origin::default())), "Cloud is not available in this window.");
        f.no_local_launch(&store);
        return;
    }
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::a_cloud_send_checks_the_real_native_gates_and_never_falls_through_to_local");
    for enabled in [false, true] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", &test]).env(CHILD, if enabled { "on" } else { "off" }).env_remove("LOCUST_NATIVE_CLOUD");
        if enabled { child.env("LOCUST_NATIVE_CLOUD", "1"); }
        let output = child.output().unwrap();
        let printed = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && printed.contains("1 passed"), "{printed}\n{}", String::from_utf8_lossy(&output.stderr));
    }
}
