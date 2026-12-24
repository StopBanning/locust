use super::*;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
fn setup() -> (Temp, State) {
    let dir = Temp(std::env::temp_dir().join(format!("locust-sheet-fold-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    let teammate = &mut s.teammates[s.selected];
    teammate.folder = Some(dir.0.to_string_lossy().into_owned());
    teammate.runtime = Some("opencode".into());
    (dir, s)
}
fn edit(path: &str, name: &str, status: &str, patch: Option<&str>) -> ledger::Item {
    ledger::Item::Tool {
        name: name.into(), summary: path.into(), status: ledger::Status::Done,
        detail: Box::new(ledger::ToolDetail {
            id: path.into(), finished: true, runtime_status: status.into(),
            observed_edit: status.contains("on disk"),
            patch: patch.map(|text| locust_core::activity_entries::Patch { text: text.into(), ..Default::default() }),
            ..Default::default()
        }),
    }
}
fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

// case: previews a new CSV as its first rows
#[test]
fn previews_a_new_csv_as_its_first_rows() {
    let (_dir, s) = setup();
    const PATCH: &str = "--- /dev/null\n+++ b/budget.csv\n@@ -0,0 +1,3 @@\n+Category,Budgeted\n+Rent,\"1,400\"\n+Food,500";
    let mut rt = rune::Runtime::new(s, |s, _| {
        let item = edit("budget.csv", "edit", "", Some(PATCH));
        activity_item(&item, &Palette::new(false), s, "fold")
    },
        (1000.0, 1200.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(rt.find("activity-sheet-preview").is_some());
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.role == "cell" && e.key.as_deref() == Some("sheet-number/1") && e.text.as_deref() == Some("1,400")));
    assert!(elements.iter().any(|e| e.label.as_deref() == Some("Open budget.csv")));
    assert!(!words(&rt).contains("Rent,\"1,400\""));
}

// case: names a workbook a command made as a changed file, and opens it
#[test]
fn names_a_workbook_a_command_made_as_a_changed_file_and_opens_it() {
    let (dir, s) = setup();
    const PATH: &str = "monthly_budget.xlsx";
    std::fs::write(dir.0.join(PATH), include_bytes!("../../../desktop/test/workbooks/budget-openpyxl.xlsx")).unwrap();
    let turn = vec![edit(PATH, "observed_edit", "observed on disk", None)];
    assert_eq!(locust_core::activity_entries::changed_paths(&turn), [PATH.to_owned()]);
    let mut rt = rune::Runtime::new(s, |s, _| {
        if let Some(viewer) = crate::reply_actions::viewer_on(s, &Palette::new(false), "darwin", &[]) {
            viewer
        } else {
            let turn = [edit(PATH, "observed_edit", "observed on disk", None)];
            turn_foot_card(&turn, &Palette::new(false), s, "fold", None).unwrap()
        }
    }, (1200.0, 1800.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(words(&rt).contains("changed · seen on disk"));
    assert!(!words(&rt).contains("did not report"));
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.label.as_deref() == Some("Open monthly_budget.xlsx")));
    let (x, y) = rt.find("fold/seen/monthly_budget.xlsx/view").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert!(rt.state.file_view.as_ref().is_some_and(|(target, body)| target.path == PATH && body.is_ok()));
    assert!(rt.find("sheet/grid").is_some());

    // "And the Artifacts tab lists it" (:104-105): the host's own record of the change, by its whole path, read back.
    let (record, s) = turn_that_changed("/work/monthly_budget.xlsx", "/work");
    let mut tab = rune::Runtime::new(s, |s, _| crate::inspector_panel::panel(s, &Palette::new(false)).expect("open inspector"),
        (500.0, 700.0), rune::Env::new(false, 1.0));
    tab.frame(0.0);
    let listed = words(&tab);
    assert!(listed.lines().any(|line| line == PATH), "{listed}");
    assert!(!listed.contains("No changed files were reported"), "{listed}");
    drop(record);
}

/// A finished turn in `folder` whose one change the host saw on disk, its record written as the app writes it, with
/// the inspector open on Artifacts.
fn turn_that_changed(path: &str, folder: &str) -> (crate::tests::TempDir, State) {
    const AT: &str = "2026-12-21T10:00:00.000Z";
    let record = crate::tests::TempDir::new();
    let mut events = vec![serde_json::json!({"id": "opened", "sequence": 1, "type": "run.started", "sourceAdapter": "opencode",
        "occurredAt": AT, "payload": {}}), serde_json::json!({"id": "ended", "sequence": 2, "type": "run.completed",
        "sourceAdapter": "opencode", "occurredAt": AT, "payload": {}})];
    events.extend(locust_core::disk_observation::observed_edit_events("run_sheet", "m_sheet", "opencode", 3,
        &[path.to_owned()], AT, &Default::default(), &Default::default()));
    let mut records = vec![serde_json::json!({"schemaVersion": 24, "recordType": "mission.created", "occurredAt": AT,
        "metadata": {"missionId": "m_sheet", "runId": "run_sheet", "prompt": "Make the budget", "runtime": "opencode",
            "model": "synthetic-model", "createdAt": AT, "sandbox": "workspace-write"}})];
    records.extend(events.into_iter().map(|event| serde_json::json!({"schemaVersion": 24, "recordType": "mission.event",
        "occurredAt": AT, "event": event})));
    record.write("m_sheet", &records);
    let mut worker = ledger::Session::new(record.0.clone(), "m_sheet".into());
    let snapshot = worker.poll().unwrap();
    let mut s = State::default();
    crate::team_scene(&mut s);
    let mut header = s.teammates[0].clone();
    header.folder = Some(folder.into());
    s.inspector_open = true;
    s.inspector_tab = crate::inspector_panel::Tab::Artifacts;
    s.ledger = Some(LedgerPane {
        header, conversation: Conversation { conversation_id: Some("m_sheet".into()), turns: vec![] },
        items: snapshot.items.clone(), dir: record.0.clone(), worker: Some(worker), snapshot,
        cold_tip: None, due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    (record, s)
}

// case: keeps the teammate's own word on a changed file the host could not read (0.597)
#[test]
fn keeps_the_teammates_own_word_when_the_host_cannot_read_the_changed_file() {
    let (_dir, s) = setup();
    let mut rt = rune::Runtime::new(s, |s, _| {
        let turn = [
            edit("report.md", "write_to_file", "reported by the runtime, changed on disk", None),
            edit("NOTES.md", "file_change", "reported by the runtime, changed on disk", None),
        ];
        turn_foot_card(&turn, &Palette::new(false), s, "fold", None).unwrap()
    },
        (1000.0, 1000.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    let said = words(&rt);
    assert!(said.contains("report.md\nWrite\nchanged · seen on disk"), "{said}");
    assert!(said.contains("NOTES.md\nchanged · seen on disk"), "{said}");
    assert!(!said.lines().any(|line| line == "changed") && !said.contains("did not report"), "{said}");
}

// case: still says a runtime did not report a change it did not see on disk
#[test]
fn still_says_a_runtime_did_not_report_a_change_it_did_not_see_on_disk() {
    let (_dir, s) = setup();
    let mut rt = rune::Runtime::new(s, |s, _| {
        let item = edit("notes.md", "edit", "", None);
        activity_item(&item, &Palette::new(false), s, "fold")
    },
        (900.0, 900.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(words(&rt).contains("OpenCode did not report the change"));
}

// Electron ActivityCard.tsx:923–932 sends the file row's exact path;
// App.tsx:2268–2274,2326–2335,11180–11190 preserves it across the read and mount.
fn job181_a35_open_worktree_file(path: &str, file: &[u8], other: &[u8]) -> (Temp, rune::Runtime<State>) {
    let (dir, mut s) = setup();
    let root = dir.0.canonicalize().unwrap();
    let shown = root.join("shown-conversation");
    let worktree = root.join("recorded-copy");
    std::fs::create_dir(&shown).unwrap();
    std::fs::create_dir(&worktree).unwrap();
    std::fs::write(shown.join(path), other).unwrap();
    std::fs::write(worktree.join(path), file).unwrap();
    let store = locust_core::store::Store::new(dir.0.join("data"), dir.0.join("electron")).unwrap();
    let copy = locust_core::folders::use_folder(&store, &worktree, "2026-12-18T00:00:00Z").unwrap();
    crate::scenes::thread_rich_scene(&mut s);
    s.data = Some(store);
    let pane = s.ledger.as_mut().expect("the mounted conversation");
    pane.header.folder = Some(shown.to_string_lossy().into_owned());
    pane.snapshot.turn_metas = vec![ledger::Metadata {
        mission_id: "worktree-file".into(), workspace_id: Some(copy.id), ..Default::default()
    }];
    let path = path.to_owned();
    let recorded = worktree.join(&path).to_string_lossy().into_owned();
    pane.items = vec![edit(&recorded, "observed_edit", "observed on disk", None)];
    let mut rt = rune::Runtime::with_text(s, |s, _| {
        let p = Palette::new(true);
        if let Some(viewer) = crate::reply_actions::viewer_on(s, &p, "darwin", &[]) {
            viewer
        } else {
            turn_foot_card(&s.ledger.as_ref().unwrap().items, &p, s, "worktree", None).unwrap()
        }
    }, (1219.0, 800.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
    rt.frame(0.0);
    let key = format!("worktree/seen/{}/view", worktree.join(&path).display());
    let point = rt.find(&key).unwrap_or_else(|| panic!("no mounted Open: {key}"));
    rt.pointer_down(point.0, point.1);
    rt.pointer_up(point.0, point.1);
    rt.frame(0.25);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert_eq!(rt.state.file_view_folder.as_deref(), Some(worktree.as_path()), "the viewer owns the recorded copy (App.tsx:2330,11184–11185)");
    (dir, rt)
}

// case: FileViewer.tsx:356–358 — Open shows the parsed document at the file row's absolute path.
#[test]
fn job181_a35_a_document_opened_from_a_worktree_keeps_its_structured_words() {
    let (_dir, rt) = job181_a35_open_worktree_file("report.docx",
        include_bytes!("../../../desktop/test/documents/report-python-docx.docx"), b"not the document");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.role == "heading"
        && e.text.as_deref() == Some("Quarterly Report")), "worktree document: {}", words(&rt));
    assert!(rt.find("file-reader/code").is_none());
}

// case: FileViewer.tsx:353–355 — Open shows the workbook from the recorded path, not the selected folder.
#[test]
fn job181_a35_a_worktree_spreadsheet_keeps_its_own_cells() {
    let (_dir, rt) = job181_a35_open_worktree_file("budget.csv", b"Category,Value\nWorktree,560\n", b"Category,Value\nWrong folder,500\n");
    assert!(rt.find("sheet/grid").is_some(), "worktree workbook grid");
    let visible = words(&rt);
    assert!(visible.contains("Worktree") && visible.contains("560") && !visible.contains("Wrong folder"), "{visible}");
}

// case: App.tsx:2268–2274,11184–11185; FileViewer.tsx:350–352 — page data belongs to the opened path.
// Feed the read response directly: PDFKit's actual extraction is Mac-only.
#[test]
fn job181_a35_the_file_viewer_uses_the_opened_pdf_page_record() {
    let (dir, mut s) = setup();
    let worktree = dir.0.join("copy");
    std::fs::create_dir(&worktree).unwrap();
    // A synthetic decoded page, not a PDFKit dependency.
    const PNG: &[u8] = &[137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,4,0,0,0,2,8,6,0,0,0,127,168,125,99,0,0,0,18,73,68,65,84,120,156,99,56,161,161,241,31,25,51,160,11,0,0,25,213,16,185,253,47,204,55,0,0,0,0,73,69,78,68,174,66,96,130];
    std::fs::write(worktree.join("fixture-page.png"), PNG).unwrap();
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    let path = "report.pdf";
    let reading = |pages| crate::pdf::ReadablePdf {
        pdf: path.into(), text: None, pictures: vec!["fixture-page.png".into()], pages
    };
    crate::pdf_pages_ui::keep(&dir.0, path, reading(1));
    crate::pdf_pages_ui::keep(&worktree, path, reading(2));
    crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget {
        path: path.into(), start: 0, end: 0,
    }, Ok("extracted from the copy".into()), Some(&worktree));
    let mut rt = rune::Runtime::new(s, |s, _| {
        crate::reply_actions::viewer_on(s, &Palette::new(true), "darwin", &[]).unwrap()
    }, (1219.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let visible = words(&rt);
    assert!(visible.contains("1 of 2") && !visible.contains("1 of 1"), "{visible}");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.role == "image"
        && e.label.as_deref() == Some("report.pdf, page 1")), "the opened worktree owns the page pixels too");
}

// case: Desktop workspace text is a confined read (main/index.ts WORKSPACE_TEXT_CHANNEL).
// The Office decoder gets only an admitted local file, just as the text decoder does.
#[test]
fn job181_a35_the_office_viewer_does_not_replace_folder_authority_with_a_whole_path() {
    let (dir, mut s) = setup();
    let outside = Temp(dir.0.with_extension("elsewhere"));
    std::fs::create_dir(&outside.0).unwrap();
    let path = outside.0.join("report.docx");
    std::fs::write(&path, include_bytes!("../../../desktop/test/documents/report-python-docx.docx")).unwrap();
    crate::reply_actions::open_file(&mut s, crate::reply_actions::FileTarget {
        path: path.to_string_lossy().into_owned(), start: 0, end: 0,
    });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::new(s, |s, _| {
        crate::reply_actions::viewer_on(s, &Palette::new(true), "darwin", &[]).unwrap()
    }, (1219.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let visible = words(&rt);
    assert!(visible.contains("This file is outside the conversation's folder.") && !visible.contains("Quarterly Report"), "{visible}");
}
