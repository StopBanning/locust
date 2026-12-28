//! Electron codex-mission.ts:2874 and cloud-turns.ts:606–623: the actual
//! message's placed files arrive in its fresh copy before the agent starts.
use super::*;

#[test]
fn job215_d4_fresh_cloud_carries_only_this_messages_files_before_launch() {
    let Ok(scenario) = std::env::var("LOCUST_TEST_CLOUD_CONTINUOUS") else {
        for scenario in ["attached", "none", "absolute-before-cloud", "pasted-list", "own-folder", "off-copy", "late-pick"] {
            child(&format!("{}::job215_d4_fresh_cloud_carries_only_this_messages_files_before_launch",
                module_path!().split_once("::").unwrap().1), scenario);
        }
        return;
    };
    let mut w = world("codex", true);
    let attached = scenario == "attached";
    let first = ".locust/attachments/report.txt";
    let second = ".locust/attachments/figure.bin";
    let first_source = w.store.root().join("report.txt");
    let second_source = w.store.root().join("figure.bin");
    let other_source = w.store.root().join("unpicked.txt");
    fs::write(&first_source, b"fixture report\n").unwrap();
    fs::write(&second_source, [0_u8, 1, 2, 255]).unwrap();
    fs::write(&other_source, b"other packet").unwrap();
    // An earlier message has an attachment, but this message did not pick it.
    assert_eq!(locust_core::attachments_for_run::take_text_attachment(&w.folder, &other_source, true).unwrap(),
        ".locust/attachments/unpicked.txt");
    if scenario == "late-pick" {
        choose(&mut w.rt);
        // Capture precisely what the native file picker callback captures,
        // then change the real chat-kind menu before the file answer arrives.
        let mut origin = None;
        w.rt.update(|s, _| origin = crate::composer_wiring::attachment_origin(s));
        press(&mut w.rt, "compare-mode-chip");
        press(&mut w.rt, "compare-mode-direct");
        w.rt.update(|s, _| crate::composer_wiring::attach_paths_at(s, &[second_source.clone()], false, origin.take().unwrap()));
        pump(&mut w.rt, "the original picker answers", |rt| !rt.state.attaching);
        assert_eq!(w.rt.state.attached, [second], "a late answer keeps the route of the draft that asked for it");
        assert_eq!(fs::read(w.folder.join(second)).unwrap(), [0_u8, 1, 2, 255]);
        assert!(w.fixture.protocol().is_empty());
        return;
    }
    if scenario == "off-copy" {
        // The switch-off attachment path stays the ordinary local one even
        // if a previously selected cloud choice remains in window memory.
        choose(&mut w.rt);
        w.rt.update(|s, _| s.cloud_computer.switch = false);
        press(&mut w.rt, "composer");
        w.rt.update(|s, _| crate::composer_wiring::attach_dropped_paths(s, &[second_source.clone()]));
        assert_eq!(w.rt.state.attached, [second_source.to_string_lossy().into_owned()]);
        assert!(!w.folder.join(second).exists());
        assert!(w.fixture.protocol().is_empty());
        return;
    }
    if scenario == "pasted-list" {
        // Words that only LOOK like the composer's own list of files. The
        // person picked nothing, so that file is never read or sent.
        let absolute = second_source.to_string_lossy().into_owned();
        let typed = locust_core::attachments::with_attachments("Do work with the file", std::slice::from_ref(&absolute));
        choose(&mut w.rt);
        press(&mut w.rt, "composer");
        w.rt.paste(&typed);
        settle(&mut w.rt);
        press(&mut w.rt, "send");
        pump(&mut w.rt, "the admission answers", |rt| rt.state.send_origin.is_none());
        assert!(words(&w.rt).contains("Attach it again with Cloud computer chosen."),
            "the absolutely named file was not refused before prepare: {}", words(&w.rt));
        assert_eq!(w.rt.state.draft.text, typed);
        assert!(!w.folder.join(second).exists());
        assert!(!w.fixture.log().iter().any(|op| op == "bring" || op == "carry"));
        assert!(w.fixture.protocol().is_empty());
        assert_eq!(fs::read_dir(w.store.ledger_dir().unwrap()).map(|entries| entries.count()).unwrap_or(0), 0);
        return;
    }
    let project = w.store.root().join("open-project");
    if scenario == "own-folder" {
        // The open project is not the folder this teammate works in: the pick
        // lands in the project, and the run's own folder needs it as well.
        fs::create_dir_all(&project).unwrap();
        native::set_open_folder(&w.store, &project).unwrap();
        w.rt.update(|s, _| s.home.folder_path = Some(project.to_string_lossy().into_owned()));
    }
    let absolute = second_source.to_string_lossy().into_owned();
    let only_second = matches!(scenario.as_str(), "absolute-before-cloud" | "own-folder");
    if only_second {
        // Picked BEFORE the cloud choice, through the ordinary non-text
        // intake, so the box still names it where it is on this computer.
        press(&mut w.rt, "composer");
        w.rt.update(|s, _| crate::composer_wiring::attach_dropped_paths(s, &[second_source.clone()]));
        assert_eq!(w.rt.state.attached, [absolute.clone()]);
    }
    choose(&mut w.rt);
    if attached {
        // Exercise the actual file-paste intake, copy worker, and its
        // resulting project-relative paths, not a hand-filled prompt.
        press(&mut w.rt, "composer");
        w.rt.update(|s, _| crate::composer_wiring::attach_pasted_paths(s, &[first_source, second_source]));
        pump(&mut w.rt, "the attachment copy worker answers", |rt| !rt.state.attaching);
        assert_eq!(w.rt.state.attached, [first, second], "both of the actual picks are placed before Send");
    }
    let id = send_and_card(&mut w, "Read the report and make the fixture change");
    assert!(fs::read_to_string(w.folder.join(".git/info/exclude")).unwrap().contains(".locust/"));
    if only_second {
        assert_eq!(fs::read(w.folder.join(second)).unwrap(), [0_u8, 1, 2, 255]);
        assert_eq!(project.join(second).exists(), scenario == "own-folder", "the project keeps the pick, as Electron does");
        assert!(w.rt.state.attached.is_empty());
    }
    // The scratch-index commit really sent by bring contains none of the
    // attachment directory. The only route for these bytes is carry.
    let receipts: Value = serde_json::from_slice(&fs::read(w.store.root().join("cloud-turns.json")).unwrap()).unwrap();
    let task = receipts["turns"][&id]["taskId"].as_str().unwrap();
    let base = receipts["tasks"][task]["base"].as_str().unwrap();
    let tree = std::process::Command::new("git").current_dir(&w.folder)
        .args(["ls-tree", "-r", "--name-only", base]).output().unwrap();
    assert!(tree.status.success());
    let tree = String::from_utf8(tree.stdout).unwrap();
    assert!(tree.lines().any(|name| name == "hello.txt"));
    assert!(!tree.lines().any(|name| name.starts_with(".locust/attachments/")));
    let scripts = w.fixture.carried_scripts();
    assert_eq!(scripts.len(), usize::from(attached || only_second));
    let protocol: Vec<Value> = w.fixture.protocol().lines()
        .map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(protocol.first().unwrap()["launch"], true);
    assert_eq!(protocol.first().unwrap()["carried"], attached || only_second,
        "the guarded agent must not launch ahead of the attachment carry");
    let operations = w.fixture.log();
    let brought = operations.iter().position(|op| op == "bring").unwrap();
    if attached || only_second {
        let script = String::from_utf8(scripts[0].clone()).unwrap();
        assert_eq!(script.contains("base64 -d > '.locust/attachments/report.txt' <<'LOCUST_FILE'\nZml4dHVyZSByZXBvcnQK\nLOCUST_FILE\n"), attached, "{script}");
        assert!(script.contains("base64 -d > '.locust/attachments/figure.bin' <<'LOCUST_FILE'\nAAEC/w==\nLOCUST_FILE\n"), "{script}");
        assert!(!script.contains("unpicked.txt"), "another message's attachment was carried");
        assert!(brought < operations.iter().position(|op| op == "carry").unwrap());
    } else {
        assert!(!operations.iter().any(|op| op == "carry"));
    }
    let sent = protocol.iter().find(|line| line["method"] == "turn/start").unwrap()["params"]["input"][0]["text"].as_str().unwrap();
    assert_eq!(sent.contains(first), attached);
    assert_eq!(sent.contains(second), attached || only_second);
    assert!(!sent.contains(&absolute), "a place on this computer means nothing there");
    assert!(!sent.contains("unpicked.txt"));
    assert!(!sent.contains(w.folder.to_str().unwrap()), "the brief uses the cloud copy, not this computer's folder");
    let ledger = fs::read_to_string(w.store.write_path(&id).unwrap()).unwrap();
    assert_eq!(ledger.contains(first), attached);
    assert_eq!(ledger.contains(second), attached || only_second);
    assert!(!ledger.contains(&absolute), "the record names the project's copy, as Electron's does");
}
