//! Electron Thread.tsx:1485–1557 and shell.css:1126–1168 at 3f8b2e0b2: a user message sent with
//! attached files shows only the person's words in the bubble (never the preamble), and each
//! attached file sits right-aligned underneath as a `.lc-sentfile` pill.
use super::*;
use rune::{Env, Runtime};

fn rendered(prompt: &str, kind: Option<&str>) -> Vec<rune::ElementInfo> {
    window(prompt, kind).elements()
}

fn window(prompt: &str, kind: Option<&str>) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::thread_attachment_scene(&mut s);
    s.demo = false;
    s.engine = Some(Kind::Native);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items[0] = ledger::Item::User(prompt.into());
        pane.snapshot.items = pane.items.clone();
        if let Some(meta) = pane.snapshot.turn_metas.first_mut() {
            meta.prompt = prompt.into();
            meta.started_by_kind = kind.map(str::to_owned);
        }
    }
    draw(s)
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

// case: splits a single attachment cleanly from the prompt
#[test]
fn thread_strips_attachment_preamble_from_bubble_and_draws_sent_file_pill() {
    // Baseline: an editable message without attachments offers the Edit button.
    let plain = rendered("Summarize it.", None);
    assert!(plain.iter().any(|e| !e.exiting && e.label.as_deref() == Some("Edit this message")));

    let prompt = "Read this file in the workspace before you answer:\n- .locust/attachments/notes.txt\n\nSummarize it.";
    let elements = rendered(prompt, None);
    let words: Vec<&str> = elements.iter().filter(|e| !e.exiting).filter_map(|e| e.text.as_deref()).collect();
    assert!(words.contains(&"Summarize it."), "bubble shows only the user's words: {words:?}");
    assert!(!words.iter().any(|w| w.contains("Read this file in the workspace")), "preamble must not appear in bubble: {words:?}");
    let l = crate::look::controls::Look::new(true);
    let pill = elements.iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sent-file-0")))
        .expect("a .lc-sentfile pill under the bubble");
    assert_eq!(pill.role, "button");
    assert_eq!(pill.label.as_deref(), Some(".locust/attachments/notes.txt"));
    assert_eq!(pill.help.as_deref(), Some("Show .locust/attachments/notes.txt in the file manager"));
    assert!((pill.radius - 999.0).abs() < 0.5, "pill radius: {}", pill.radius);
    assert_eq!(pill.border, l.c("border-control"));
    let path_el = elements.iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(".locust/attachments/notes.txt"))
        .expect("the pill names the attached path");
    assert_eq!(path_el.text_color, Some(l.c("text-muted")));
    // Thread.tsx:1495: a message with attachments offers no inline Edit button.
    assert!(!elements.iter().any(|e| !e.exiting && e.label.as_deref() == Some("Edit this message")),
        "an attached message never offers an inline edit");
}

// case: a relay turn never parses attached files from its prompt
#[test]
fn relay_turn_does_not_draw_sent_file_pills() {
    let prompt = "Read this file in the workspace before you answer:\n- .locust/attachments/notes.txt\n\nSummarize it.";
    let elements = rendered(prompt, Some("relay"));
    assert!(!elements.iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sent-files"))));
}

// case: pressing a sent file asks to show it in the file manager (Thread.tsx:1544-1551 onClick revealFile)
#[test]
fn pressing_a_sent_file_asks_to_show_it_and_a_file_no_teammate_named_is_refused() {
    // A path outside every folder that no teammate named is refused rather than opened, so the press is seen
    // without a file manager: the refusal is the reveal's own answer (handed_files::reveal_handed_file).
    let never = "/home/someone/.locust-never-named/notes.txt";
    let prompt = format!("Read this file in the workspace before you answer:\n- {never}\n\nSummarize it.");
    let mut rt = window(&prompt, None);
    assert_eq!(rt.state.handed_file_refusal, None);
    let key = rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sent-file-0")))
        .and_then(|e| e.key)
        .expect("the sent file's pill");
    let (x, y) = rt.find(&key).expect("the pill is on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    let (_, said) = rt.state.handed_file_refusal.clone().expect("the press asked to show the file");
    assert!(said.contains("so Locust will not open it."), "{said}");
}

// case: a sent PDF shows its page card, not a file pill (Thread.tsx:1520 isPdf -> the PDF card)
#[test]
fn a_sent_pdf_shows_its_page_card_not_a_file_pill() {
    let prompt = "Read this file in the workspace before you answer:\n- .locust/attachments/report.pdf\n\nSummarize it.";
    let elements = rendered(prompt, None);
    assert!(elements.iter().any(|e| !e.exiting && e.key.as_deref() == Some("pdf-card/.locust/attachments/report.pdf")),
        "the PDF's card");
    assert!(!elements.iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sent-file-0"))),
        "no plain pill for a PDF");
}

// Electron: apps/desktop/src/renderer/src/missionView.test.ts:2879–2883, missionView.ts:5959–5973.
// case: shows what was typed, not what was sent
#[test]
fn the_typed_words_are_the_whole_bubble_and_both_files_follow_in_recorded_order() {
    let prompt = locust_core::attachments::with_attachments(
        "What is the passphrase?",
        &["NOTES.md".into(), "src/keys.ts".into()],
    );
    // Reopen the runtime's full, recorded input. Do not seed an already-clean bubble.
    struct RecordDir(std::path::PathBuf);
    impl Drop for RecordDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let path = std::env::temp_dir().join(format!("locust-typed-not-sent-{}", std::process::id()));
    locust_core::test_isolation::require_temporary(&path);
    std::fs::create_dir(&path).unwrap();
    let dir = RecordDir(path);
    let id = "typed-not-sent";
    let record = serde_json::json!({
        "schemaVersion": 28, "recordType": "mission.created",
        "metadata": {
            "missionId": id, "prompt": prompt, "runtime": "codex",
            "model": "gpt-6.1-sol", "createdAt": "2026-11-08T21:24:00.000Z",
        },
    });
    let path = dir.0.join(format!("{id}.jsonl"));
    std::fs::write(&path, format!("{record}\n")).unwrap();
    let snapshot = ledger::Session::new(dir.0.clone(), id.into()).poll().unwrap();
    assert_eq!(snapshot.turn_metas[0].prompt, prompt, "the ledger keeps the actual input");
    let mut s = State::default();
    crate::scenes::thread_attachment_scene(&mut s);
    s.demo = false;
    s.engine = Some(Kind::Native);
    let pane = s.ledger.as_mut().unwrap();
    pane.conversation.conversation_id = Some(id.into());
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    let elements = draw(s).elements();
    assert_eq!(std::fs::read_to_string(path).unwrap(), format!("{record}\n"));
    let bubble_color = Palette::new(true).your_bubble;
    let bubble = elements.iter()
        .find(|e| !e.exiting && e.fill == bubble_color && e.text.is_some())
        .expect("the actual person bubble");
    assert_eq!(bubble.text.as_deref(), Some("What is the passphrase?"), "only the words typed reach the bubble");
    assert!(!elements.iter().filter(|e| !e.exiting).any(|e| {
        e.text.as_deref().is_some_and(|words| words.contains("Read these 2 files in the workspace before you answer:"))
    }), "the runtime's preamble never reads as the person's words");
    let files: Vec<_> = elements.iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| {
        key.split_once("-sent-file-").is_some_and(|(_, slot)| slot.parse::<usize>().is_ok())
    })).collect();
    assert_eq!(files.iter().map(|e| (e.role, e.label.as_deref())).collect::<Vec<_>>(), [
        ("button", Some("NOTES.md")), ("button", Some("src/keys.ts")),
    ], "the two file buttons retain the recorded path order");
    for file in files {
        assert!(file.rect[1] >= bubble.rect[1] + bubble.rect[3] - 1.0,
            "each attachment belongs below the bubble, not inside it");
    }
    assert!(!elements.iter().any(|e| !e.exiting && e.label.as_deref() == Some("Edit this message")),
        "an attached message never offers an inline edit");
}
