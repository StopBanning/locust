use super::*;

struct Remove(std::path::PathBuf);
impl Drop for Remove {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn historical_cloud_thread(status: &str, problem: Option<&str>) -> (rune::Runtime<State>, Remove) {
    let root = std::env::temp_dir().join(format!("locust-cloud-words-{}", locust_core::invariants::unique_nanos()));
    let _ = std::fs::create_dir_all(&root);
    let remove = Remove(root.clone());
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    std::fs::write(store.electron().join("cloud-turns.json"), serde_json::json!({
        "tasks": {
            "t_ab12cd34ef56": {
                "taskId":"t_ab12cd34ef56", "codespace":"locust-hearth-x7q9",
                "repo":"acme/hearth", "branch":"main",
            }
        },
        "turns":{"mission_1":{"missionId":"mission_1", "taskId":"t_ab12cd34ef56", "state":status, "problem":problem}}
    }).to_string()).unwrap();

    let mut state = super::tests_live_state();
    state.data = Some(store);
    let pane = state.ledger.as_mut().unwrap();
    pane.snapshot.tip = "mission_2".into();
    pane.snapshot.turn_metas = vec![
        ledger::Metadata { mission_id: "mission_1".into(), ..Default::default() },
        ledger::Metadata { mission_id: "mission_2".into(), ..Default::default() },
    ];
    pane.items = vec![
        ledger::Item::User("First question".into()),
        ledger::Item::Assistant {item_id: "a1".into(), text: "First work".into(), r#final: true},
        ledger::Item::User("Second question".into()),
        ledger::Item::Assistant {item_id: "a2".into(), text: "Second work".into(), r#final: true},
    ];
    let mut rt = rune::Runtime::new(state, |s, _| message_column(
        &s.ledger.as_ref().unwrap().items, "Wren", &Palette::new(true), s
    ), (1000.0, 1800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    (rt, remove)
}

#[test]
// case: says where it ran, between the words and the work
fn messages_place_the_cloud_marker_after_the_right_turns_words() {
    let (rt, _remove) = historical_cloud_thread("working", None);
    let el = rt.elements();
    let y = |wanted| el.iter().find(|e| e.text.as_deref() == Some(wanted))
        .unwrap_or_else(|| panic!("missing {wanted}")).rect[1];
    assert_eq!(el.iter().filter(|e| e.text.as_deref() == Some("On your cloud computer")).count(), 1);
    assert!(y("First question") < y("On your cloud computer"));
    assert!(y("On your cloud computer") < y("First work"));
    assert!(y("First work") < y("Second question"));
    y("hearth · main · 2 CPUs, 8 GB");
}


#[test]
// case: says so when nothing changed there, or when what changed could not be read
fn messages_put_the_cloud_readout_after_the_turn_it_describes() {
    for (state, problem, expected) in [
        ("none", None, "No files changed on your cloud computer"),
        ("failed", Some("GitHub did not answer."), "What it changed on your cloud computer could not be read. GitHub did not answer."),
    ] {
        let (mut rt, _remove) = historical_cloud_thread(state, problem);
        let el = rt.elements();
        let row = |wanted| el.iter().find(|e| e.text.as_deref() == Some(wanted)).unwrap().rect[1];
        assert!(row("First work") < row(expected));
        assert!(row(expected) < row("Second question"));

        // The same durable result is shown after the last turn too, not while its ledger still runs.
        rt.update(|s, _| {
            let pane = s.ledger.as_mut().unwrap();
            pane.snapshot.tip = "mission_1".into();
            pane.snapshot.turn_metas.truncate(1);
            pane.items.truncate(2);
            pane.snapshot.running = false;
        });
        rt.frame(0.1);
        let el = rt.elements();
        let row = |wanted| el.iter().find(|e| !e.exiting && e.text.as_deref() == Some(wanted)).unwrap().rect[1];
        assert!(row("First work") < row(expected));
        rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = true);
        rt.frame(0.2);
        assert!(!rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(expected)));
    }
}

#[test]
// case: reads a path in the task's copy there as this folder's own
fn messages_cloud_copy_paths_read_relative_to_the_original_folder() {
    let folder = Some(r"C:\work\hearth");
    assert_eq!(locust_core::path_words::relative_path("/workspaces/.locust/t_ab12cd34ef56/src/dates.ts", folder), "src/dates.ts");
    assert_eq!(locust_core::path_words::relative_path("/workspaces/.locust/t_ab12cd34ef56", folder), ".");
}

const CLOUD_PATH: &str = "/workspaces/.locust/t_ab12cd34ef56/greeting.txt";
const NOT_HERE: &str = "On your cloud computer, not in this folder yet";

fn cloud_file_receipt(state: Option<&str>, outcome: Option<&str>) -> serde_json::Value {
    serde_json::json!({
        "tasks": {"t_ab12cd34ef56": {
            "taskId": "t_ab12cd34ef56", "codespace": "locust-hearth-x7q9", "repo": "acme/hearth", "branch": "main"
        }},
        "turns": state.map(|state| serde_json::json!({
            "m_1": {"missionId": "m_1", "taskId": "t_ab12cd34ef56", "state":state, "outcome":outcome}
        })).unwrap_or_else(|| serde_json::json!({}))
    })
}

fn file_thread(state: Option<&str>, outcome: Option<&str>, with_diff: bool) -> (rune::Runtime<State>, Remove) {
    use serde_json::json;
    let root = std::env::temp_dir().join(format!("locust-cloud-files-{}", locust_core::invariants::unique_nanos()));
    let remove = Remove(root.clone());
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    std::fs::write(store.electron().join("cloud-turns.json"), cloud_file_receipt(state, outcome).to_string()).unwrap();
    let mut s = super::tests_live_state();
    let pane = s.ledger.as_mut().unwrap();
    pane.header.runtime = Some("opencode".into());
    pane.header.folder = Some(root.to_string_lossy().into_owned());
    pane.snapshot.running = false;
    pane.snapshot.tip = "m_1".into();
    let mut tool = json!({"itemId":"written", "toolKind":"file_change", "name":"Write", "command":CLOUD_PATH, "phase":"started"});
    let started = tool.clone();
    tool["phase"] = json!("completed");
    if with_diff {
        tool["patch"] = json!({"text":format!("diff --git a/{CLOUD_PATH} b/{CLOUD_PATH}\nnew file mode 100644\n--- /dev/null\n+++ b/{CLOUD_PATH}\n@@ -0,0 +1 @@\n+hello from the cloud\n"),"truncated":false,"added":1,"removed":0});
    }
    let mut transcript = ledger::Transcript::default();
    transcript.apply([("run.started", json!({})), ("tool.started", started), ("tool.completed", tool), ("run.completed", json!({"process":{"exitCode":0}}))]
        .into_iter().enumerate().map(|(sequence, (kind, payload))|
            json!({"recordType":"mission.event", "event":{"type":kind,"sequence":sequence+1,"sourceAdapter":"opencode","occurredAt":"2026-09-30T05:00:00Z","payload":payload}}))
        .collect());
    pane.items = std::iter::once(ledger::Item::User("Write a greeting".into())).chain(transcript.items).collect();
    s.data = Some(store);
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Wren", &Palette::new(true), s),
        (1000.0, 1800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.02);
    (rt, remove)
}

fn file_card(rt: &rune::Runtime<State>) -> Vec<rune::ElementInfo> {
    let all = rt.elements();
    let card = all.iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/turn-foot"))).expect("recorded file card");
    let path = format!("{}/", card.path);
    all.into_iter().filter(|e| !e.exiting && e.path.starts_with(&path)).collect()
}

fn disk_icon_counts(rows: &[rune::ElementInfo]) -> [usize; 3] {
    ["/view", "/copy", "/reveal"].map(|suffix| rows.iter()
        .filter(|e| e.role == "button" && e.key.as_deref().is_some_and(|k| k.ends_with(suffix))).count())
}

// Electron a-cloud-turn-says-where-it-ran.test.tsx:113–118; ActivityCard.tsx:609–646.
// case: offers Open, Copy and Show for a turn that ran here
#[test]
fn a_local_turns_real_files_card_keeps_all_three_disk_actions() {
    let (rt, _remove) = file_thread(None, None, true);
    let rows = file_card(&rt);
    assert_eq!(disk_icon_counts(&rows), [1, 1, 1], "the local turn offers Open, Copy and Show");
    assert!(rows.iter().any(|e| e.text.as_deref() == Some("greeting.txt")));
}

// Electron a-cloud-turn-says-where-it-ran.test.tsx:120–127; ActivityCard.tsx:429–431, 572, 609–646.
// case: offers none of them while the change is on the cloud computer, and says where it is
#[test]
fn a_cloud_turns_files_card_discloses_the_patch_but_never_offers_local_disk_actions() {
    let (mut rt, _remove) = file_thread(Some("there"), None, true);
    let rows = file_card(&rt);
    let row = rows.iter().find(|e| e.role == "button" && e.label.as_deref() == Some("greeting.txt")).expect("recorded patch disclosure");
    assert_eq!(disk_icon_counts(&rows), [0, 0, 0], "remote file has no local actions");
    assert!(row.help.as_deref().is_some_and(|tip| tip.ends_with(&format!("\n{NOT_HERE}"))), "remote row explains where the file is");
    let [x, y, w, h] = row.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.04);
    rt.frame(0.2);
    assert!(file_card(&rt).iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("hello from the cloud"))), "the disclosure still renders the recorded patch");
}

// Electron a-cloud-turn-says-where-it-ran.test.tsx:133–144; ActivityCard.tsx:1003–1012.
// case: says an edit reported without its diff changed on the cloud computer, not that the runtime failed to say
#[test]
fn a_cloud_edit_without_a_patch_says_where_it_changed() {
    for (state, expected, forbidden) in [
        (Some("home"), "changed on your cloud computer", "OpenCode did not report the change"),
        (Some("there"), "changed on your cloud computer", "OpenCode did not report the change"),
        (None, "OpenCode did not report the change", "changed on your cloud computer"),
    ] {
        let (rt, _remove) = file_thread(state, None, false);
        let rows = file_card(&rt);
        assert!(rows.iter().any(|e| e.text.as_deref() == Some(expected)), "the unreported edit says {expected}");
        assert!(!rows.iter().any(|e| e.text.as_deref() == Some(forbidden)));
    }
}

// Electron a-cloud-turn-says-where-it-ran.test.tsx:146–155; shared/cloud-computer.ts:74–76.
// case: knows when they are here: a turn that ran here, a change brought home, or one carried into a change that was
#[test]
fn the_file_card_uses_only_this_turns_saved_cloud_outcome_for_disk_actions() {
    for (state, outcome, here) in [
        (None, None, true),
        (Some("home"), None, true),
        (Some("none"), None, true),
        (Some("there"), None, false),
        (Some("working"), None, false),
        (Some("pr"), None, false),
        (Some("carried"), None, false),
        (Some("carried"), Some("home"), true),
        (Some("carried"), Some("pr"), false),
    ] {
        let (rt, _remove) = file_thread(state, outcome, true);
        let rows = file_card(&rt);
        assert_eq!(disk_icon_counts(&rows), [if here { 1 } else { 0 }; 3], "disk action outcome {state:?} {outcome:?}");
    }
}

/// A file that is on the cloud computer never gets this folder's root: the menu may copy its name, and it opens nothing.
#[test]
fn the_menu_on_a_cloud_turns_file_carries_no_folder_of_this_computer() {
    let target = |state: Option<&str>| {
        let (mut rt, remove) = file_thread(state, None, true);
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
        rt.frame(0.02);
        let row = file_card(&rt).into_iter().find(|e| e.role == "button" && e.label.as_deref() == Some("greeting.txt")).expect("the file's row");
        let [x, y, w, h] = row.rect;
        rt.secondary_down(x + w / 2.0, y + h / 2.0);
        rt.secondary_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.04);
        let menu = rt.state.row_menu.as_ref().expect("the file's menu");
        assert_eq!(menu.title, "greeting.txt");
        (menu.target.contains(remove.0.to_str().unwrap()), menu.items.iter().map(|i| i.label.clone()).collect::<Vec<_>>())
    };
    let (rooted, here) = target(None);
    assert!(rooted, "a file made here is this folder's: {here:?}");
    let (rooted, there) = target(Some("there"));
    assert!(!rooted, "a file made there is not: {there:?}");
}

/// A right-click lands on the row that was drawn: when the conversation's folder changed since, it opens no menu.
#[test]
fn a_file_row_drawn_for_another_folder_opens_no_menu() {
    for stale in [true, false] {
        let (mut rt, _remove) = file_thread(None, None, true);
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
        rt.frame(0.02);
        let [x, y, w, h] = file_card(&rt).into_iter().find(|e| e.role == "button" && e.label.as_deref() == Some("greeting.txt")).expect("the file's row").rect;
        if stale { rt.state.ledger.as_mut().unwrap().header.folder = Some(std::env::temp_dir().to_string_lossy().into_owned()); }
        rt.secondary_down(x + w / 2.0, y + h / 2.0);
        rt.secondary_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.04);
        assert_eq!(rt.state.row_menu.is_none(), stale);
    }
}
