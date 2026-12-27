use super::*;
use crate::tests::TempDir;
use rune::{Env, Runtime};
use serde_json::json;

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn receipt_names_the_machine_and_the_selected_turns_recorded_folder() {
    let ledger_dir = TempDir::new();
    let at = "2026-11-23T10:00:00.000Z";
    for (id, parent, cwd) in [
        ("m_origin", None, None),
        ("m_review", Some("m_origin"), Some("/workspace/reviewed/")),
    ] {
        let mut created = json!({
            "schemaVersion": 24,
            "recordType": "mission.created",
            "occurredAt": at,
            "metadata": {
                "missionId": id, "runId": format!("run_{id}"), "prompt": "Review",
                "runtime": "codex", "model": "synthetic-model", "createdAt": at
            }
        });
        if let Some(parent) = parent {
            created["metadata"]["continuesFrom"] =
                json!({"missionId": parent, "reason": "follow-up"});
        }
        if let Some(cwd) = cwd {
            created["metadata"]["command"] = json!({"cwd": cwd});
        }
        ledger_dir.write(
            id,
            &[
                created,
                json!({
                    "schemaVersion": 24,
                    "recordType": "mission.event",
                    "occurredAt": at,
                    "event": {
                        "id": format!("end_{id}"), "sequence": 1, "type": "run.completed",
                        "sourceAdapter": "codex", "occurredAt": at, "payload": {}
                    }
                }),
            ],
        );
    }
    let mut worker = ledger::Session::new(ledger_dir.0.clone(), "m_origin".into());
    let snapshot = worker.poll().unwrap();
    let mut state = State::default();
    team_scene(&mut state);
    let mut header = state.teammates[0].clone();
    header.folder = Some("/workspace/todays-folder".into());
    state.inspector_open = true;
    state.ledger = Some(LedgerPane {
        header,
        conversation: Conversation {
            conversation_id: Some("m_origin".into()),
            turns: vec![],
        },
        items: snapshot.items.clone(),
        dir: ledger_dir.0.clone(),
        worker: Some(worker),
        snapshot,
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = Runtime::new(
        state,
        |s, _| panel(s, &Palette::new(true)).expect("open inspector"),
        (500.0, 600.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    click(&mut rt, "inspector-tab-receipt");
    click(&mut rt, "inspector-turn-1");

    let platform = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    let elements = rt.elements();
    let expected = format!("{platform} · reviewed");
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("Ran on")));
    assert!(
        elements
            .iter()
            .any(|e| e.text.as_deref() == Some(expected.as_str()))
    );

    click(&mut rt, "inspector-turn-0");
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.text.as_deref() == Some(platform)));
    assert!(!elements.iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|said| said.contains("todays-folder") || said == expected)
    }));
}

// Inspector.tsx:239–255; main/index.ts:6574–6621: a file named by the
// selected recorded turn is shown in the file manager, or a refusal is
// shown beside its artifact list. A column's copy is not today's folder.
#[test]
fn job209_inspector_reveals_the_recorded_copy_and_refuses_gone_or_outside_files() {
    let temp = TempDir::new();
    let root = temp.0.canonicalize().unwrap();
    let native = root.join("native");
    let electron = root.join("electron");
    std::fs::create_dir_all(&native).unwrap();
    std::fs::create_dir_all(&electron).unwrap();
    let store = crate::store::Store::new(native, electron).unwrap();
    let compare_root = locust_core::compare_copies::compare_root(&store);
    assert!(compare_root.starts_with(&root), "the test compare folder must be temporary");
    let folder = compare_root.join("cmp_fixture-b");
    let current = root.join("current");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&current).unwrap();
    std::fs::write(folder.join("made.txt"), "column's file").unwrap();
    std::fs::create_dir(folder.join("a-folder")).unwrap();
    std::fs::write(current.join("made.txt"), "not the column's file").unwrap();
    let workspace = locust_core::people::workspace_id(&current);
    locust_core::folders::save(&store, &[locust_core::folders::KnownFolder {
        id: workspace.clone(), path: current.to_string_lossy().into_owned(), name: "current".into(),
        previous_path: None, remote: None, last_used_at: None,
    }]).unwrap();
    let outside_copy = compare_root.join("outside.txt");
    let outside_all = root.join("outside-all.txt");
    std::fs::write(&outside_copy, "outside the recorded folder").unwrap();
    std::fs::write(&outside_all, "outside every authorized folder").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(compare_root.join("outside.txt"), folder.join("linked.txt")).unwrap();

    let id = "m_inspector_show";
    let at = "2026-11-23T10:00:00.000Z";
    let event = |n: u64, kind: &str, payload: serde_json::Value| json!({
        "schemaVersion": 24, "recordType": "mission.event", "occurredAt": at,
        "event": {"id": format!("e{n}"), "sequence": n, "type": kind,
            "sourceAdapter":"codex", "occurredAt":at, "payload":payload}
    });
    let mut records = vec![json!({
        "schemaVersion":24, "recordType":"mission.created", "occurredAt":at,
        "metadata":{"missionId":id,"runId":"r_inspector_show","prompt":"Make files",
            "runtime":"codex","model":"synthetic","createdAt":at,"command":{"cwd":folder}}
    })];
    for (i, path) in ["made.txt".to_owned(), "missing.txt".to_owned(),
        "../outside.txt".to_owned(), "linked.txt".to_owned(),
        outside_copy.to_string_lossy().into_owned(), outside_all.to_string_lossy().into_owned(),
        "a-folder".to_owned(), "../never-made.txt".to_owned()]
        .into_iter().enumerate() {
        let item = format!("tool_{i}");
        let payload = json!({"itemId":item,"toolKind":"file_change","name":"edit","command":path});
        records.push(event(i as u64 * 2 + 1, "tool.started", payload.clone()));
        records.push(event(i as u64 * 2 + 2, "tool.completed", payload));
    }
    records.push(event(17, "run.completed", json!({})));
    temp.write(id, &records);
    // A normal older-format receipt with a workspace id but no cwd is
    // still resolvable from the stored folder. It is not a new selection.
    let later = "m_inspector_ordinary";
    temp.write(later, &[
        json!({"schemaVersion":24, "recordType":"mission.created", "occurredAt":at,
            "metadata":{"missionId":later,"runId":"r_ordinary","prompt":"Make another file",
                "runtime":"codex","model":"synthetic","createdAt":at,"workspaceId":workspace,
                "continuesFrom":{"missionId":id,"reason":"follow-up"}}}),
        event(1, "tool.started", json!({"itemId":"ordinary","toolKind":"file_change","name":"edit","command":"made.txt"})),
        event(2, "tool.completed", json!({"itemId":"ordinary","toolKind":"file_change","name":"edit","command":"made.txt"})),
        event(3, "run.completed", json!({})),
    ]);
    let mut worker = ledger::Session::new(root.clone(), id.into());
    let snapshot = worker.poll().unwrap();
    let mut state = State::default();
    team_scene(&mut state);
    let mut header = state.teammates[0].clone();
    header.folder = Some(current.to_string_lossy().into_owned());
    state.data = Some(store);
    state.inspector_open = true;
    state.ledger = Some(LedgerPane {
        header, conversation: Conversation { conversation_id: Some(id.into()), turns: vec![] },
        items: snapshot.items.clone(), dir: root, worker: Some(worker), snapshot, cold_tip: None,
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    let mut rt = Runtime::new(state, |s, _| panel(s, &Palette::new(true)).expect("open inspector"),
        (500.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    click(&mut rt, "inspector-tab-artifacts");
    let show = |rt: &mut Runtime<State>, path: &str| {
        let label = format!("Show {path} in the file manager");
        let key = rt.elements().into_iter().find(|e| !e.exiting && e.role == "button" && e.label.as_deref() == Some(label.as_str()))
            .and_then(|e| e.key).unwrap_or_else(|| panic!("missing {label}"));
        let (x, y) = rt.find(&key).expect("the drawn Show button");
        let picked = rt.element_at(x, y);
        assert!(picked.as_ref().is_some_and(|hit| hit.path().contains(&key)),
            "the rendered control {label} must be reachable, not covered: {picked:?} at ({x}, {y})");
        click(rt, &key);
        rt.frame(0.25);
    };
    // The existing fake file-manager result in activity_drawers returns
    // the exact reached path as a refusal. No actual file manager is started.
    let said = |rt: &Runtime<State>, why: &str| {
        let elements = rt.elements();
        assert!(elements.iter().any(|e| !e.exiting && e.text.as_deref() == Some(why)),
            "expected {why}; receipt {:?}; drawn {:?}",
            rt.state.inspector_artifact_refusal,
            elements.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>());
    };
    click(&mut rt, "inspector-turn-1");
    show(&mut rt, "made.txt");
    said(&rt, &current.join("made.txt").to_string_lossy());
    click(&mut rt, "inspector-turn-0");
    show(&mut rt, "made.txt");
    said(&rt, &folder.join("made.txt").to_string_lossy());
    show(&mut rt, "missing.txt");
    said(&rt, "That file is not there. The teammate named it but did not write it.");
    show(&mut rt, "../outside.txt");
    said(&rt, "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.");
    // The previously painted button must not reveal from a report that
    // has since changed. Keep the original notice on returning to it.
    rt.state.inspector_turn = Some(1);
    show(&mut rt, "made.txt");
    click(&mut rt, "inspector-turn-0");
    said(&rt, "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.");

    #[cfg(unix)]
    {
        show(&mut rt, "linked.txt");
        said(&rt, "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.");
        // An internal link is no safer to probe first: its target can be
        // exchanged for an external or network name. Refuse the link itself.
        std::fs::remove_file(folder.join("linked.txt")).unwrap();
        std::os::unix::fs::symlink(folder.join("made.txt"),folder.join("linked.txt")).unwrap();
        show(&mut rt, "linked.txt");
        said(&rt, "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.");
    }
    for outside in [outside_copy, outside_all] {
        show(&mut rt, &outside.to_string_lossy());
        said(&rt, "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.");
    }
    // A name that leads out of the folder is refused as that, whether or not anything is there to find.
    show(&mut rt, "../never-made.txt");
    said(&rt, "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.");
    show(&mut rt, "a-folder");
    said(&rt, "That file is not there. The teammate named it but did not write it.");

    // A turn whose changes stayed on the cloud computer: a file of the same name here is not the one it wrote.
    let electron = rt.state.data.as_ref().unwrap().electron().to_path_buf();
    std::fs::write(electron.join("cloud-turns.json"), json!({
        "tasks": {"t_ab12cd34ef56": {"taskId":"t_ab12cd34ef56", "codespace":"locust-hearth-x7q9",
            "repo":"acme/hearth", "branch":"main"}},
        "turns": {(id): {"missionId":id, "taskId":"t_ab12cd34ef56", "state":"working"}}
    }).to_string()).unwrap();
    show(&mut rt, "made.txt");
    said(&rt, "That file is not there. The teammate named it but did not write it.");
}
