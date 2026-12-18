use super::*;
use serde_json::{Value, json};

struct LedgerFolder(std::path::PathBuf);
impl LedgerFolder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "locust-other-app-thread-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, id: &str, ask: &str, mode: Option<&str>, origin: Value, previous: Option<&str>) {
        let mut meta = json!({
            "missionId": id, "prompt": ask, "runtime": "codex", "model": "account-default",
            "createdAt": if previous.is_none() { "2026-10-07T00:00:00Z" } else { "2026-10-07T00:01:00Z" },
            "sandbox": "read-only", "startedBy": origin,
        });
        if let Some(mode) = mode {
            meta["mode"] = json!(mode);
        }
        if let Some(id) = previous {
            meta["continuesFrom"] = json!({"missionId": id, "reason": "follow-up"});
        }
        let record = json!({"schemaVersion": 28, "recordType": "mission.created", "metadata": meta});
        std::fs::write(self.0.join(format!("{id}.jsonl")), format!("{record}\n")).unwrap();
    }

    fn reopen(&self, id: &str, dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
        let snapshot = ledger::Session::new(self.0.clone(), id.into()).poll().unwrap();
        let mut state = tests_live_state();
        let pane = state.ledger.as_mut().unwrap();
        pane.conversation.conversation_id = Some(id.into());
        pane.items = snapshot.items.clone();
        pane.snapshot = snapshot;
        crate::pages::show(&mut state, crate::pages::Page::Conversation);
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut rt = rune::Runtime::with_text(state, |s, cx| {
            crate::thread_view::thread_view_with_layout(s, &Palette::new(cx.env().system_dark), Some(cx))
        }, (1215.0, 1000.0), rune::Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }
}

impl Drop for LedgerFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn words(elements: &[rune::ElementInfo], key: &str) -> Option<rune::ElementInfo> {
    let key = format!("{key}-words");
    elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&key)).cloned()
}

// Electron: apps/desktop/src/main/an-other-app-origin-survives-a-restart.test.ts:40–45.
// case: makes the external origin visible in the thread and keeps the actual ask as a message
#[test]
fn sweep_thread_marks_its_actual_external_start_without_swallowing_the_ask() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let folder = LedgerFolder::new();
    folder.write("mission_1", "Review this", Some("ask"), json!({"kind":"mcp"}), None);
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let rt = folder.reopen("mission_1", dark, smoothing);
            let elements = rt.elements();
            let marker = words(&elements, "started-from-another-app").expect("the real thread draws its other-app marker");
            let label = "Started from another app · Ask mode (read only)";
            assert_eq!(marker.text.as_deref(), Some(label), "uses the recorded Ask wording");
            // Electron App.tsx:10194 also titles an unowned workroom with the first line of its
            // prompt. Thread.tsx:1705–1716 puts the origin above the message, not above that title.
            let ask = elements.iter().find(|e| !e.exiting && e.path.contains("/messages-scroll-area/")
                && e.text.as_deref() == Some("Review this")).expect("keeps the ask as its own bubble");
            assert!(marker.rect[1] + marker.rect[3] <= ask.rect[1], "the origin is above the actual ask");
            // shell.css:940–947,25928,25961–25966: centered 12px/600 UI text, secondary.
            let face = type_::FACT_LABEL;
            assert_eq!((face.size, face.weight, face.family), (12.0, 600.0, rune::Family::Sans));
            let (wide, high) = rune::text::measure(label, &[], face.lh(12.0 * 1.55), None);
            assert!((marker.rect[2] - wide).abs() <= 1.0 && (marker.rect[3] - high).abs() <= 1.0, "the origin uses Electron's measured text face");
            let row = elements.iter().find(|e| e.key.as_deref() == Some("started-from-another-app")).unwrap();
            let middle = |r: [f32; 4]| r[0] + r[2] / 2.0;
            assert!((middle(row.rect) - middle(marker.rect)).abs() <= 0.5, "the origin is centered");
            assert_eq!(marker.text_color, Some(crate::look::controls::Look::new(dark).c("text-secondary")));
        }
    }

    let folder = LedgerFolder::new();
    folder.write("mission_1", "Written here", Some("ask"), Value::Null, None);
    folder.write("mission_2", "Review this", Some("ask"), json!({"kind":"mcp"}), Some("mission_1"));
    let rt = folder.reopen("mission_2", true, rune::FontSmoothing::Off);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Written here")));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Review this")));
    assert!(words(&rt.elements(), "started-from-another-app").is_none(), "a later app turn does not replace the first turn's origin");
}

#[test]
fn the_reopened_thread_names_voice_and_the_shown_runs_own_mode() {
    // Electron Thread.tsx:877–881,1362,1718–1724; App.tsx:10608 passes the shown run's mode.
    let folder = LedgerFolder::new();
    folder.write("mission_1", "From the call", Some("ask"), json!({"kind":"mcp","via":"voice"}), None);
    folder.write("mission_2", "Change it", Some("auto"), Value::Null, Some("mission_1"));
    let rt = folder.reopen("mission_2", true, rune::FontSmoothing::Off);
    let marker = words(&rt.elements(), "started-from-a-voice-call").expect("voice survives reopening the first turn");
    assert_eq!(marker.text.as_deref(), Some("Started from a voice call · Auto"), "names the shown run's mode, with no task scope");

    folder.write("mission_3", "Unknown mode", None, Value::Null, Some("mission_2"));
    let rt = folder.reopen("mission_3", true, rune::FontSmoothing::Off);
    let marker = words(&rt.elements(), "started-from-a-voice-call").expect("keeps the voice origin");
    assert_eq!(marker.text.as_deref(), Some("Started from a voice call"), "does not claim an unknown mode");
}
