//! Save the record dialog (`apps/desktop/src/renderer/src/components/SaveRecordDialog.tsx`).

use std::path::PathBuf;
use std::sync::Arc;
use rune::Latest;

use locust_core::mission_export;
use rune::{El, FileDialogOptions, Tx, col, row, text};

use crate::look::controls::{self, primary_button, Tone};
#[cfg(test)] use crate::look::controls::Look;
use crate::{Palette, State, type_};

const LOCUST_VERSION: &str = env!("CARGO_PKG_VERSION");
const RECORD_CLAIM: &str = "This file contains the conversation. Read it before you send it.";

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub mission_id: String,
    pub include_raw: bool,
    pub busy: bool,
    pub said: Option<String>,
    identity: Arc<()>,
    requested_raw: bool,
    preparation: Latest<Result<mission_export::PreparedRecord, String>>,

}

pub(super) fn open(s: &mut State, mission_id: impl Into<String>) {
    s.save_record = Panel {
        open: true,
        mission_id: mission_id.into(),
        include_raw: false,
        busy: false,
        preparation: s.waiting.sibling(),
        ..Panel::default()
    };
}

fn close(s: &mut State) {
    s.save_record.open = false;
}

fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join("Downloads"))
        .filter(|p| p.is_dir())
}

fn start_save(s: &mut State, _tx: &mut Tx) {
    if s.save_record.busy { return; }
    s.save_record.busy = true;
    s.save_record.said = None;
    s.save_record.requested_raw = s.save_record.include_raw;
    let mission = s.save_record.mission_id.clone();
    let store = s.data.clone();
    s.save_record.preparation.request((mission, store), |(mission, store)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mission_export::prepare_record_for_mission(
            &mission, store.as_ref(), LOCUST_VERSION, chrono::Local::now(),
        ))).unwrap_or_else(|_| Err(FAILED.into()))
    });
}

const FAILED: &str = "The record could not be saved. Nothing was written.";
pub(super) type RecordWrite = (Arc<()>, Latest<String>);

pub(super) fn set_waker(s: &mut State, wake: rune::Waker) {
    s.save_record.preparation.set_waker(wake.clone());
    for (_, job) in &s.record_writes { job.set_waker(wake.clone()); }
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    // Preparation belongs to this particular dialog. Closing it drops the pending
    // chooser, while a write already accepted at the chooser still runs to completion.
    if let Some(answer) = s.save_record.preparation.take() {
        changed = true;
        if s.save_record.open {
            match answer {
                Ok(prepared) => choose_destination(s, tx, prepared),
                Err(why) => { s.save_record.busy = false; s.save_record.said = Some(why); }
            }
        } else { s.save_record.busy = false; }
    }
    let mut at = 0;
    while at < s.record_writes.len() {
        let (id, job) = &s.record_writes[at];
        let Some(said) = job.take() else { at += 1; continue };
        if s.save_record.open && Arc::ptr_eq(id, &s.save_record.identity) {
            s.save_record.said = Some(said);
            s.save_record.busy = false;
            changed = true;
        }
        s.record_writes.swap_remove(at);
    }
    changed
}

fn choose_destination(s: &mut State, tx: &mut Tx, prepared: mission_export::PreparedRecord) {
    let options = FileDialogOptions {
        title: "Save the record".into(),
        directory: downloads_dir(),
        file_name: Some(prepared.suggested_file_name.clone()),
        ..Default::default()
    }.filter("Markdown", &["md"]);
    let include_raw = s.save_record.requested_raw;
    let store = s.data.clone();
    let identity = s.save_record.identity.clone();
    tx.save_file(options, move |s: &mut State, answer, _tx| {
        if !Arc::ptr_eq(&identity, &s.save_record.identity) { return; }
        match answer {
            Ok(None) => { s.save_record.busy = false; s.save_record.said = None; }
            Err(_) => { s.save_record.busy = false; s.save_record.said = Some(FAILED.into()); }
            Ok(Some(path)) => {
                let job = s.waiting.sibling();
                #[cfg(test)]
                let test_write = TEST_WRITER.with(|hook| hook.borrow().clone());
                job.request((path, prepared, include_raw, store), move |(path, prepared, include_raw, store)| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        #[cfg(test)]
                        if let Some(write) = test_write { return write(&path); }
                        record_receipt(&path, &prepared, include_raw, store.as_ref())
                    })).unwrap_or_else(|_| FAILED.into())
                });
                s.record_writes.push((identity, job));
            }
        }
    });
}

fn record_receipt(path: &std::path::Path, prepared: &mission_export::PreparedRecord, include_raw: bool,
    store: Option<&locust_core::store::Store>) -> String {
    match mission_export::write_record_files(path, prepared, include_raw, LOCUST_VERSION, store) {
        Ok((md_path, Some(raw_path))) => format!("Saved to {}, and the raw record beside it at {}.", md_path.display(), raw_path.display()),
        Ok((md_path, None)) => format!("Saved to {}.", md_path.display()),
        Err(why) if why.contains("Electron") || why.contains("Codex") => format!("{why}. Nothing was written."),
        Err(_) => FAILED.into(),
    }
}

#[cfg(test)]
type TestWriter = Arc<dyn Fn(&std::path::Path) -> String + Send + Sync>;
#[cfg(test)]
thread_local! { static TEST_WRITER: std::cell::RefCell<Option<TestWriter>> = const { std::cell::RefCell::new(None) }; }

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = crate::window_glass::dialog_look(s, p.dark);
    // Electron keeps this name during the save and only disables the button (SaveRecordDialog.tsx:73–75).
    let save_label = "Save the record…";
    let mut submit = primary_button(&l, save_label, s.save_record.busy).key("save-record-submit");
    if !s.save_record.busy {
        submit = submit.on_press_tx(|s: &mut State, tx: &mut Tx| start_save(s, tx));
    }

    // SaveRecordDialog.tsx:49–76 uses the shared dialog frame; its only
    // overrides are 460 wide and an 8px body gap (shell.css:23372–23398).
    let raw_caption = "Include the raw record (JSON, not scrubbed)";
    let mut body = col().w_full().gap(8.0)
        .child(text(RECORD_CLAIM).font(type_::BODY).color(l.c("text-muted"))
            .pretty_lines().key("save-record-claim"))
        .child(controls::form_checkbox(&l, "save-record-include-raw", raw_caption, s.save_record.include_raw,
            text(raw_caption).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
                .color(l.c("text-primary")).wrap())
            .on_press(|s: &mut State| { s.save_record.include_raw = !s.save_record.include_raw; }));

    if let Some(said) = &s.save_record.said {
        body = body.child(
            text(said.clone())
                .font(type_::BODY)
                // SaveRecordDialog.tsx:63–66; shell.css:23497–23500 uses the same secondary ink for either receipt.
                .color(l.c("text-secondary"))
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .wrap()
                .key("save-record-status"),
        );
    }

    let foot = row().w_full().center_y().gap(10.0)
        .child(controls::button(&l, "Close", Tone::Neutral, false).border_layout().key("save-record-close")
            .on_press(|s: &mut State| close(s)))
        .child(submit);
    crate::window_glass::frosted_surface(s, p.dark,
        controls::dialog(&l, "Save the record", None, body, foot, |x| x.key("save-record-x").on_press(close)))
        .max_w(460.0).key("save-record-dialog")

}

#[cfg(test)]
#[path = "save_record_persistence_tests.rs"]
pub(crate) mod save_record_persistence_tests;
