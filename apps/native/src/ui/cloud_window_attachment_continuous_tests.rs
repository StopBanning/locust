//! Electron codex-mission.ts:2874 and cloud-turns.ts:606–623: the actual
//! message's placed files arrive in its fresh copy before the agent starts.
use super::*;

#[test]
fn job215_d4_fresh_cloud_carries_only_this_messages_files_before_launch() {
    let Ok(scenario) = std::env::var("LOCUST_TEST_CLOUD_CONTINUOUS") else {
        for scenario in ["attached", "none"] {
            child(&format!("{}::job215_d4_fresh_cloud_carries_only_this_messages_files_before_launch",
                module_path!().split_once("::").unwrap().1), scenario);
        }
        return;
    };
    let mut w = world("codex", true);
    let attached = scenario == "attached";
    let first = ".locust/attachments/report.txt";
    let second = ".locust/attachments/figure.bin";
    fs::create_dir_all(w.folder.join(".locust/attachments")).unwrap();
    fs::write(w.folder.join(first), b"fixture report\n").unwrap();
    fs::write(w.folder.join(second), [0_u8, 1, 2, 255]).unwrap();
    // This file belongs to another message. No provider request may carry it.
    fs::write(w.folder.join(".locust/attachments/unpicked.txt"), b"other packet").unwrap();
    choose(&mut w.rt);
    if attached {
        w.rt.update(|s, _| s.attached = vec![first.into(), second.into()]);
    }
    let id = send_and_card(&mut w, "Read the report and make the fixture change");
    let scripts = w.fixture.carried_scripts();
    assert_eq!(scripts.len(), usize::from(attached));
    let protocol: Vec<Value> = w.fixture.protocol().lines()
        .map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(protocol.first().unwrap()["launch"], true);
    assert_eq!(protocol.first().unwrap()["carried"], attached,
        "the guarded agent must not launch ahead of the attachment carry");
    let operations = w.fixture.log();
    let brought = operations.iter().position(|op| op == "bring").unwrap();
    if attached {
        let script = String::from_utf8(scripts[0].clone()).unwrap();
        assert!(script.contains("base64 -d > '.locust/attachments/report.txt' <<'LOCUST_FILE'\nZml4dHVyZSByZXBvcnQK\nLOCUST_FILE\n"), "{script}");
        assert!(script.contains("base64 -d > '.locust/attachments/figure.bin' <<'LOCUST_FILE'\nAAEC/w==\nLOCUST_FILE\n"), "{script}");
        assert!(!script.contains("unpicked.txt"), "another message's attachment was carried");
        assert!(brought < operations.iter().position(|op| op == "carry").unwrap());
    } else {
        assert!(!operations.iter().any(|op| op == "carry"));
    }
    let sent = protocol.iter().find(|line| line["method"] == "turn/start").unwrap()["params"]["input"][0]["text"].as_str().unwrap();
    assert_eq!(sent.contains(first), attached);
    assert_eq!(sent.contains(second), attached);
    assert!(!sent.contains("unpicked.txt"));
    assert!(!sent.contains(w.folder.to_str().unwrap()), "the brief uses the cloud copy, not this computer's folder");
    let ledger = fs::read_to_string(w.store.write_path(&id).unwrap()).unwrap();
    assert_eq!(ledger.contains(first), attached);
    assert_eq!(ledger.contains(second), attached);
}
