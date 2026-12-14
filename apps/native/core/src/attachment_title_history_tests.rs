use super::*;
use crate::attachments::with_attachments;
use serde_json::json;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Scratch {
    let path = std::env::temp_dir().join(format!(
        "locust-attachment-title-{}-{}",
        std::process::id(),
        crate::invariants::unique_nanos(),
    ));
    fs::create_dir_all(&path).unwrap();
    Scratch(path)
}

fn write_finished_turn(dir: &Path, words: &str) {
    let created = "2026-12-10T13:00:00.000Z";
    let mut records = vec![json!({
        "schemaVersion": 27, "recordType": "mission.created",
        "ledgerSequence": 1, "occurredAt": created,
        "metadata": {
            "missionId": "mission_attachment_title", "runId": "run_attached",
            "prompt": words, "runtime": "codex", "model": "account-default",
            "requestedRouteId": "codex", "resolvedRouteId": "codex-account:default",
            "cliVersion": "test", "workspaceId": "ws_test", "sandbox": "read-only",
            "executionPolicyVersion": 1, "createdAt": created,
        }
    })];
    for (seq, kind, payload) in [
        (1, "run.started", json!({})),
        (2, "message.delta", json!({"itemId": "answer", "operation": "append", "text": "Done.", "final": true})),
        (3, "run.completed", json!({})),
    ] {
        let at = format!("2026-12-10T13:00:0{seq}.000Z");
        records.push(json!({
            "schemaVersion": 27, "recordType": "mission.event",
            "ledgerSequence": seq + 1, "occurredAt": at,
            "event": {
                "id": format!("event_attached_{seq}"), "missionId": "mission_attachment_title", "runId": "run_attached",
                "occurredAt": at, "sequence": seq, "sourceAdapter": "codex", "type": kind, "payload": payload,
            }
        }));
    }
    let jsonl = records.into_iter().map(|record| format!("{record}\n")).collect::<String>();
    fs::write(dir.join("mission_attachment_title.jsonl"), jsonl).unwrap();
}

fn assert_finished_title(scratch: &Scratch, sent: &str, expected: &str) {
    write_finished_turn(&scratch.0, sent);
    // The normal UI uses the cache, not the direct ledger listing. Assert the first
    // disk read and the next cache hit, without asking the current clock.
    let cache = HistoryCache::new();
    for pass in 0..2 {
        let (rows, reread, damage) = cache.read_history_at(&scratch.0, 16, UNIX_EPOCH).unwrap();
        assert_eq!(reread.len(), usize::from(pass == 0), "only the first pass reads this file");
        assert_eq!(damage.unreadable, 0);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].event_count, 3);
        assert_eq!(rows[0].summary.run_end, Some(ledger::RunEnd::Completed));
        assert_eq!(rows[0].summary.words, sent, "the stored runtime prompt has not been rewritten");
        assert_eq!(rows[0].summary.title, expected, "what the window's history says on pass {pass}");
    }
}

// apps/desktop/src/renderer/src/App.tsx:794–814,8308–8314; components/Sidebar.tsx:1027;
// shell.css:19998–20005 clips the rendered title, not the history value.
// case: an attached text file plus a brief uses the first typed line for the saved conversation title
#[test]
fn an_attached_text_file_plus_a_brief_is_titled_by_the_first_typed_line() {
    let scratch = scratch();
    let sent = with_attachments(
        "Check the window against the brief.\nList differences under it.",
        &["notes/home-look-2-paste.txt".into()],
    );
    assert_finished_title(&scratch, &sent, "Check the window against the brief.");
}

// apps/desktop/src/renderer/src/App.tsx:794–814,8308–8314;
// components/Composer.tsx:1249–1258 does not start a fresh send from the tile alone.
// case: a saved attachment-only turn does not invent a typed title
#[test]
fn a_saved_attachment_only_turn_gets_no_file_name_or_instruction_as_its_title() {
    let scratch = scratch();
    let sent = with_attachments("", &[".locust/attachments/home-look-2-paste.txt".into()]);
    assert_finished_title(&scratch, &sent, "");
}

// apps/desktop/src/renderer/src/App.tsx:794–814,8308–8314;
// components/Composer.tsx:1442–1448 attaches clipboard files, not plain text.
// case: a long paste supplied as a text file does not eclipse the full typed title
#[test]
fn a_long_paste_supplied_as_a_file_keeps_the_full_typed_title() {
    let scratch = scratch();
    let path = ".locust/attachments/home-look-2-paste.txt";
    fs::create_dir_all(scratch.0.join(".locust/attachments")).unwrap();
    fs::write(scratch.0.join(path), "Long clipboard material.\n".repeat(8_192)).unwrap();
    let first = "Check each of the light and dark window screenshots against the attached design transcript, preserving the exact section order.";
    let sent = with_attachments(&format!("{first}\nExplain any departure."), &[path.into()]);
    assert_finished_title(&scratch, &sent, first);
    assert_finished_title(&scratch, &with_attachments("", &[path.into()]), "");
}
