use super::*;
use locust_core::{ledger_write::LedgerWriter, native, store::Store};
use rune::{Env, Runtime};
use serde_json::json;
use std::fs;
use std::path::Path;

struct Fixture {
    dir: PathBuf,
    store: Store,
}
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "locust-export-card-{}-{}",
            std::process::id(),
            locust_core::invariants::unique_nanos()
        ));
        fs::create_dir_all(dir.join("chosen")).unwrap();
        let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
        Self { dir, store }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn window(store: &Store) -> Runtime<State> {
    let mut state = State::default();
    state.data = Some(store.clone());
    open(&mut state, "mission_one");
    let mut window = Runtime::new(state, crate::view, (1100., 780.), Env::new(true, 1.));
    settle(&mut window);
    window
}

fn settle(window: &mut Runtime<State>) {
    for _ in 0..20 {
        window.frame(0.05);
    }
}

pub(crate) fn until(window: &mut Runtime<State>, ready: impl Fn(&Runtime<State>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !ready(window) {
        assert!(std::time::Instant::now() < deadline, "record worker did not land");
        window.update_if(|s, tx| super::poll(s, tx));
        window.frame(0.02);
        std::thread::yield_now();
    }
}

fn press(window: &mut Runtime<State>, key: &str) {
    let (x, y) = window.find(key).unwrap_or_else(|| panic!("missing {key}"));
    window.pointer_down(x, y);
    window.pointer_up(x, y);
    settle(window);
}

fn recorded_turn(store: &Store) -> PathBuf {
    let stamp = |min: u8, sec: u8| format!("2026-10-02T09:{min:02}:{sec:02}.000Z");
    let mut turn = LedgerWriter::create_runtime(
        store,
        "mission_one",
        "Tidy the build folder.",
        "account-default",
        "codex",
        "codex",
        &[],
        None,
    )
    .unwrap();
    let mut append = |id, command, answer, by, words: Option<&str>, asked_at, answered_at| {
        let mut approval = json!({
            "approvalId": id, "kind": "command", "asked": format!("Run a command\n{command}"),
            "answer": answer, "by": by, "askedAt": asked_at, "occurredAt": answered_at,
        });
        if let Some(words) = words {
            approval["words"] = json!(words);
        }
        turn.append_approval(&approval).unwrap();
    };
    append(
        "ap_1",
        "npm test",
        "allowed",
        "card",
        None,
        stamp(0, 59),
        stamp(1, 0),
    );
    append(
        "ap_2",
        "rm -rf build",
        "denied",
        "card",
        Some("use the build script instead"),
        stamp(1, 10),
        stamp(1, 12),
    );
    append(
        "ap_3",
        "git push origin main",
        "denied",
        "saved-rule",
        Some("never run git push for Wren in this folder."),
        stamp(1, 20),
        stamp(1, 21),
    );
    append(
        "ap_4",
        "npm run lint",
        "allowed",
        "earlier-always",
        Some("The Always given earlier in this run allows every command it runs."),
        stamp(1, 30),
        stamp(1, 30),
    );
    turn.path.clone()
}

fn save(window: &mut Runtime<State>, target: &Path) {
    press(window, "save-record-submit");
    until(window, |rt| rt.file_dialog().is_some());
    let (kind, options) = window.file_dialog().expect("opens the native save dialog");
    assert_eq!(kind, rune::FileDialogKind::Save);
    assert_eq!(options.title, "Save the record");
    assert!(
        !target.exists(),
        "no file is written until the chooser returns a path"
    );
    window
        .resolve_file_dialog(Some(target.to_path_buf()))
        .unwrap();
    until(window, |rt| !rt.state.save_record.busy);
    settle(window);
    let status = format!("Saved to {}.", target.canonicalize().unwrap().display());
    assert!(
        window
            .elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(&status)),
        "{status}"
    );
}

// case: lists each card answered: what it asked, the answer, and who gave it
#[test]
fn save_record_exports_retained_cards_from_the_disk_to_the_chosen_file() {
    let fixture = Fixture::new();
    let ledger = recorded_turn(&fixture.store);
    let before = fs::read(&ledger).unwrap();
    let _hooks = native::hooks::install(fixture.store.clone(), None);
    let mut window = window(&fixture.store);
    let target = fixture.dir.join("chosen/receipt.md");
    save(&mut window, &target);
    let report = fs::read_to_string(&target).unwrap();
    let mut after = 0;
    for receipt in [
        "- **Allowed** by the person, on the card · command · asked 2026-10-02T09:00:59.000Z · answered 2026-10-02T09:01:00.000Z",
        "> The card asked: Run a command\n> npm test",
        "- **Denied** by the person, on the card · command",
        "> Said with the answer: use the build script instead",
        "- **Denied** by a rule the person saved, before the card reached them · command",
        "> Said with the answer: never run git push for Wren in this folder.",
        "- **Allowed** by the person’s Always on an earlier card of this run, with no card of its own · command",
        "> Said with the answer: The Always given earlier in this run allows every command it runs.",
    ] {
        after += report[after..]
            .find(receipt)
            .unwrap_or_else(|| panic!("missing or out of order: {receipt}\n{report}"))
            + receipt.len();
    }
    assert_eq!(
        fs::read(&ledger).unwrap(),
        before,
        "saving is read-only on the mission"
    );
    assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 1);
}

// case: has a dialog that says what the file holds once, and offers the raw record as a tick that starts unticked
#[test]
fn save_record_dialog_names_raw_json_but_does_not_save_it_by_default() {
    let fixture = Fixture::new();
    recorded_turn(&fixture.store);
    let _hooks = native::hooks::install(fixture.store.clone(), None);
    let mut window = window(&fixture.store);
    let all: Vec<_> = window
        .elements()
        .into_iter()
        .filter_map(|el| el.text)
        .collect();
    let warnings = all
        .iter()
        .filter(|t| {
            t.as_str() == "This file contains the conversation. Read it before you send it."
        })
        .count();
    assert_eq!(warnings, 1);
    assert!(
        all.iter()
            .any(|t| t == "Include the raw record (JSON, not scrubbed)")
    );
    assert!(all.iter().any(|t| t == "Save the record…"));
    let target = fixture.dir.join("chosen/only-markdown.md");
    save(&mut window, &target);
    assert!(
        !target.with_extension("json").exists(),
        "raw JSON requires a tick"
    );
}

// case: says "record incomplete" and lists each problem when a ledger file was torn
#[test]
fn save_record_reports_the_torn_tail_but_keeps_the_readable_card() {
    use std::io::Write as _;
    let fixture = Fixture::new();
    let ledger = recorded_turn(&fixture.store);
    fs::OpenOptions::new()
        .append(true)
        .open(&ledger)
        .unwrap()
        .write_all(br#"{"recordType":"mission.event","event":"#)
        .unwrap();
    let before = fs::read(&ledger).unwrap();
    let _hooks = native::hooks::install(fixture.store.clone(), None);
    let mut window = window(&fixture.store);
    let target = fixture.dir.join("chosen/torn.md");
    save(&mut window, &target);
    let report = fs::read_to_string(&target).unwrap();
    assert!(
        report.contains(
            "**record incomplete.** 1 problem was found reading this conversation's ledger"
        ),
        "{report}"
    );
    assert!(report.contains(
        "`truncated-tail`: An incomplete final ledger record was ignored after recovery. (mission_one)"
    ));
    assert!(!report.contains("**record readable.**"));
    assert!(report.contains("> The card asked: Run a command\n> npm test"));
    assert_eq!(fs::read(&ledger).unwrap(), before);
}

fn export_a11y<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|child| export_a11y(child, key))
}

// case: SaveRecordDialog.tsx:35–46,73–75 — the pending chooser disables the same named save button.
#[test]
fn save_record_pending_chooser_keeps_the_name_and_disables_save() {
    let fixture = Fixture::new();
    recorded_turn(&fixture.store);
    let _hooks = native::hooks::install(fixture.store.clone(), None);
    let mut rt = window(&fixture.store);
    for pending in [false, true] {
        let tree = rt.accessibility_json();
        let save = export_a11y(&tree, "save-record-submit").expect("Save is still shown");
        assert_eq!(save["name"], "Save the record…");
        let disabled = save["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "disabled"));
        assert_eq!(disabled, pending, "only the pending chooser holds Save");
        assert_eq!(rt.file_dialog().is_some(), pending);
        if pending {
            rt.resolve_file_dialog(None).unwrap();
            settle(&mut rt);
            assert!(rt.state.save_record.said.is_none(), "cancellation does not say it wrote a file");
        } else {
            press(&mut rt, "save-record-submit");
            until(&mut rt, |rt| rt.file_dialog().is_some());
        }
    }
    let tree = rt.accessibility_json();
    let save = export_a11y(&tree, "save-record-submit").expect("cancelling leaves the button");
    assert_eq!(save["name"], "Save the record…");
    assert!(!save["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "disabled")));
    assert_eq!(fs::read_dir(fixture.dir.join("chosen")).unwrap().count(), 0);
}

// case: SaveRecordDialog.tsx:63–66; shell.css:23497–23500 — each receipt is a polite status in secondary ink.
#[test]
fn save_record_announces_success_and_failure_as_the_same_secondary_status() {
    let fixture = Fixture::new();
    recorded_turn(&fixture.store);
    let _hooks = native::hooks::install(fixture.store.clone(), None);
    let mut rt = window(&fixture.store);
    let target = fixture.dir.join("chosen/receipt.md");
    save(&mut rt, &target);
    let saved = format!("Saved to {}.", target.canonicalize().unwrap().display());
    for expected in [saved.as_str(), "The record could not be saved. Nothing was written."] {
        let tree = rt.accessibility_json();
        let status = export_a11y(&tree, "save-record-status").expect("the exact receipt appears in the accessibility tree");
        assert_eq!(status["role"], "status");
        assert_eq!(status["name"], expected);
        assert!(status["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "live-polite")));
        let receipt = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("save-record-status")).unwrap();
        assert_eq!(receipt.text.as_deref(), Some(expected));
        assert_eq!(receipt.text_color.unwrap().hex(), Look::new(true).c("text-secondary").hex());

        if expected == saved.as_str() {
            // Selecting a new file in a missing directory produces the native writer's refusal.
            press(&mut rt, "save-record-submit");
            until(&mut rt, |rt| rt.file_dialog().is_some());
            assert!(rt.file_dialog().is_some());
            rt.resolve_file_dialog(Some(fixture.dir.join("missing/failure.md"))).unwrap();
            until(&mut rt, |rt| !rt.state.save_record.busy);
            settle(&mut rt);
        }
    }
    assert!(!fixture.dir.join("missing/failure.md").exists());
}

// case: SaveRecordDialog.tsx:35–46,73–75 — a pending save does not accept another activation.
#[test]
fn the_pending_record_save_refuses_a_retained_button_action_and_writes_only_once() {
    use rune::accesskit::Action;

    let fixture = Fixture::new();
    let ledger = recorded_turn(&fixture.store);
    let original = fs::read(&ledger).unwrap();
    let _hooks = native::hooks::install(fixture.store.clone(), None);
    let mut rt = window(&fixture.store);
    let key = "save-record-submit";
    let target = fixture.dir.join("chosen/first-save.md");

    // An assistive client retains the actionable key from before pressing Save.
    assert!(rt.accessibility_action(key, Action::Click, None), "the enabled Save dispatches");
    settle(&mut rt);
    until(&mut rt, |rt| rt.file_dialog().is_some());
    let (kind, options) = rt.file_dialog().expect("the first Save reached the file chooser");
    assert_eq!(kind, rune::FileDialogKind::Save);
    let first_title = options.title.clone();
    let first_filename = options.file_name.clone();
    assert!(rt.state.save_record.busy);
    assert!(!target.exists());

    let tree = rt.accessibility_json();
    let held = export_a11y(&tree, key).expect("the same Save is shown while pending");
    assert_eq!(held["name"], "Save the record…");
    assert!(held["states"].as_array().unwrap().iter().any(|state| state == "disabled"));
    // Exercise the real action queue, not just the disabled flag. Rune can accept a retained
    // Click for a disabled element if its press handler was accidentally left installed.
    let stale_queued = rt.accessibility_action(key, Action::Click, None);
    settle(&mut rt);
    assert!(!stale_queued, "pending Save must not queue a second press on the retained key");
    let (kind, options) = rt.file_dialog().expect("the first chooser still owns the pending Save");
    assert_eq!(kind, rune::FileDialogKind::Save);
    assert_eq!(options.title, first_title);
    assert_eq!(options.file_name, first_filename);
    assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 0);

    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    until(&mut rt, |rt| !rt.state.save_record.busy);
    settle(&mut rt);
    assert!(rt.file_dialog().is_none(), "there is no second chooser after the first write");
    assert!(!rt.state.save_record.busy);
    let receipt = format!("Saved to {}.", target.canonicalize().unwrap().display());
    assert_eq!(rt.state.save_record.said.as_deref(), Some(receipt.as_str()));
    assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 1, "only the first chooser wrote its file");
    assert_eq!(fs::read(ledger).unwrap(), original, "the original conversation remains unchanged");
}


// SaveRecordDialog.tsx:35–46, 73–75: Save holds until the write answers;
// closing the dialog does not put an old receipt in a new dialog.
#[test]
fn job211_record_writer_does_not_hold_the_window_and_wakes_its_receipt() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let fixture = Fixture::new();
    recorded_turn(&fixture.store);
    let _hooks = native::hooks::install(fixture.store.clone(), None);
    let here = std::thread::current().id();
    let (started, observed) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    TEST_WRITER.with(|slot| *slot.borrow_mut() = Some(Arc::new(move |path| {
        let thread = std::thread::current().id();
        started.send((path.to_owned(), thread)).unwrap();
        if thread == here { return FAILED.into(); }
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        fs::write(path, b"fixture").unwrap();
        format!("Saved to {}.", path.display())
    })));
    struct Reset;
    impl Drop for Reset { fn drop(&mut self) { TEST_WRITER.with(|slot| slot.borrow_mut().take()); } }
    let _reset = Reset;
    let (wake, woke) = mpsc::channel();
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    s.data = Some(fixture.store.clone());
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    open(&mut s, "mission_one");
    let mut rt = Runtime::new(s, |s, _| {
        col().w_full().children(s.save_record.open.then(|| view(s, &Palette::new(true))))
            .child(rune::text_input(&s.draft, type_::BODY).key("held-record-draft").w(320.0).on_edit(|s: &mut State| &mut s.draft))
    }, (1000.0, 760.0), Env::new(true, 1.0));
    settle(&mut rt);
    press(&mut rt, "save-record-submit");
    until(&mut rt, |rt| rt.file_dialog().is_some());
    let target = fixture.dir.join("chosen/held.md");
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    settle(&mut rt);
    let (path, worker) = observed.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(path, target);
    assert_ne!(worker, here, "the real chooser must not write on the window");
    let tree = rt.accessibility_json();
    let save = export_a11y(&tree, "save-record-submit").unwrap();
    assert!(save["states"].as_array().unwrap().iter().any(|state| state == "disabled"));
    press(&mut rt, "save-record-submit");
    assert!(rt.file_dialog().is_none());
    assert!(observed.try_recv().is_err());
    press(&mut rt, "held-record-draft");
    rt.key(rune::Key::Text("still typing".into()).into());
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "still typing");
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the write wakes this window");
    rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
    rt.frame(0.02);
    assert_eq!(fs::read(&target).unwrap(), b"fixture");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("save-record-status") && e.text.as_deref() == Some(format!("Saved to {}.", target.display()).as_str())));
    assert!(!rt.state.save_record.busy);
}

// SaveRecordDialog.tsx:49–76 and shell.css:10705–10795,11262–11270,
// 23372–23398: the actual dialog shares the frame, checkbox and buttons.
#[test]
fn job232_save_record_uses_the_shared_460_frame_and_checkbox(){
    let fixture=Fixture::new(); recorded_turn(&fixture.store);
    let _hooks=native::hooks::install(fixture.store.clone(),None);
    let mut rt=Box::new(window(&fixture.store));
    let l=Look::new(true);
    let all=rt.elements();
    let get=|key:&str|all.iter().find(|e|!e.exiting && e.key.as_deref()==Some(key)).unwrap();
    let frame=get("save-record-dialog");
    assert!((frame.rect[2]-460.).abs()<0.75);
    assert_eq!(frame.fill,l.c("bg-raised-2"));
    assert_eq!(frame.border,l.c("dialog-edge"));
    assert_eq!(frame.radius,14.);
    assert!((get("dialog-head").rect[3]-56.).abs()<0.75);
    assert_eq!(get("dialog-title").text_style.unwrap().size,15.);
    assert_eq!(get("save-record-claim").text_color,Some(l.c("text-muted")));
    assert!((get("save-record-include-raw-box").rect[2]-13.).abs()<0.5);
    assert_eq!(get("dialog-foot").fill,l.c("bg-raised"));
    assert!((get("save-record-close").rect[0]-get("dialog-foot").rect[0]-20.).abs()<1.5);
    press(&mut rt,"save-record-include-raw");
    assert!(rt.state.save_record.include_raw);
    press(&mut rt,"save-record-x");
    assert!(!rt.state.save_record.open);
}

// The raw record never replaces a file and tries 99 names. With all of them taken nothing is saved, not half of it, and
// the window says so.
#[test]
fn job254_c405_a_raw_record_with_no_free_name_saves_nothing_and_says_so() {
    let fixture = Fixture::new();
    let ledger = recorded_turn(&fixture.store);
    let before = fs::read(ledger).unwrap();
    let _hooks = native::hooks::install(fixture.store.clone(),None);
    let target = fixture.dir.join("chosen/receipt.md");
    for attempt in 1..100 {
        let name = if attempt == 1 { "receipt.json".into() } else { format!("receipt ({attempt}).json") };
        fs::write(target.parent().unwrap().join(name), "an older local record").unwrap();
    }
    let mut rt = Box::new(window(&fixture.store));
    press(&mut rt,"save-record-include-raw");
    press(&mut rt,"save-record-submit");
    until(&mut rt,|rt| rt.file_dialog().is_some());
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    until(&mut rt,|rt| !rt.state.save_record.busy);
    settle(&mut rt);
    let receipt = rt.state.save_record.said.as_deref().expect("save receipt");
    assert_eq!(receipt, FAILED);
    assert!(rt.elements().iter().any(|e| e.key.as_deref()==Some("save-record-status") && e.text.as_deref()==Some(receipt)));
    assert!(!target.exists(), "half a record was left behind");
    for attempt in 1..100 {
        let name = if attempt == 1 { "receipt.json".into() } else { format!("receipt ({attempt}).json") };
        assert_eq!(fs::read_to_string(target.parent().unwrap().join(name)).unwrap(),"an older local record");
    }
    assert_eq!(fs::read(fixture.store.ledger_dir().unwrap().join("mission_one.jsonl")).unwrap(),before);
}
