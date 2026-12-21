//! Save the record dialog (`apps/desktop/src/renderer/src/components/SaveRecordDialog.tsx`).

use std::path::PathBuf;

use locust_core::mission_export;
use rune::{El, FileDialogOptions, Tx, col, el, row, text};
use rune_kit::Checkbox;

use crate::look::controls::{Look, ghost_button, primary_button};
use crate::look::icons;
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
}

pub(super) fn open(s: &mut State, mission_id: impl Into<String>) {
    s.save_record = Panel {
        open: true,
        mission_id: mission_id.into(),
        include_raw: false,
        busy: false,
        said: None,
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

fn start_save(s: &mut State, tx: &mut Tx) {
    if s.save_record.busy {
        return;
    }
    let mission_id = s.save_record.mission_id.clone();
    let store = s.data.clone();
    let prepared = match mission_export::prepare_record_for_mission(
        &mission_id,
        store.as_ref(),
        LOCUST_VERSION,
        chrono::Local::now(),
    ) {
        Ok(prepared) => prepared,
        Err(why) => {
            s.save_record.said = Some(why);
            return;
        }
    };

    s.save_record.busy = true;
    s.save_record.said = None;

    let options = FileDialogOptions {
        title: "Save the record".into(),
        directory: downloads_dir(),
        file_name: Some(prepared.suggested_file_name.clone()),
        ..Default::default()
    }
    .filter("Markdown", &["md"]);

    let include_raw = s.save_record.include_raw;
    tx.save_file(options, move |s: &mut State, answer, _tx| {
        s.save_record.busy = false;
        match answer {
            Ok(None) => {
                // Cancelled in the save dialog: nothing was written and the dialog stays open.
                s.save_record.said = None;
            }
            Err(_) => {
                s.save_record.said =
                    Some("The record could not be saved. Nothing was written.".into());
            }
            Ok(Some(path)) => match mission_export::write_record_files(
                &path,
                &prepared,
                include_raw,
                LOCUST_VERSION,
                store.as_ref(),
            ) {
                Ok((md_path, Some(raw_path))) => {
                    s.save_record.said = Some(format!(
                        "Saved to {}, and the raw record beside it at {}.",
                        md_path.display(),
                        raw_path.display()
                    ));
                }
                Ok((md_path, None)) => {
                    s.save_record.said = Some(format!("Saved to {}.", md_path.display()));
                }
                Err(why) => {
                    s.save_record.said = Some(if why.contains("Electron") || why.contains("Codex") {
                        format!("{why}. Nothing was written.")
                    } else {
                        "The record could not be saved. Nothing was written.".into()
                    });
                }
            },
        }
    });
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = Look::new(p.dark);
    // Electron keeps this name during the save and only disables the button (SaveRecordDialog.tsx:73–75).
    let save_label = "Save the record…";
    let mut submit = primary_button(&l, save_label, s.save_record.busy).key("save-record-submit");
    if !s.save_record.busy {
        submit = submit.on_press_tx(|s: &mut State, tx: &mut Tx| start_save(s, tx));
    }

    // Never taller than the window: the head and the buttons keep their size and what is between them scrolls
    // (`.lc-dialog`, `__head`, `__body` and `__foot`, shell.css:10705-10717,10719-10735,10785-10794,11262-11270). The
    // three parts divide the card's own padding of 20 and gap of 14 between them, so nothing moves while it fits.
    let card = col()
        .w_full().max_w(440.0)
        .shrink().min_h(0.0)
        .fill(p.raised)
        .border(1.0, p.hairline)
        .radius(crate::look::shape::SAVE_RECORD_DIALOG)
        .key("save-record-dialog")
        .child(
            row()
                .key("save-record-head")
                .w_full()
                .px(20.0).pt(20.0).pb(7.0)
                .center_y()
                .child(
                    text("Save the record")
                        .font(type_::TITLE)
                        .color(p.text)
                        .grow(1.0),
                )
                // The x (`lc-dialog__close`, aria-label Close): a button the keyboard reaches, named Close.
                .child(
                    crate::look::controls::head_icon(&icons::CLOSE, "Close", "Close")
                        .on_press(|s: &mut State| close(s))
                        .build(l.k)
                        .key("save-record-x"),
                ),
        );
    let mut body = col()
        .key("save-record-body")
        .w_full()
        .shrink().min_h(0.0)
        .px(20.0).py(7.0)
        .gap(14.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(
            text(RECORD_CLAIM)
                .font(type_::BODY)
                .color(p.secondary)
                .wrap()
                .key("save-record-claim"),
        )
        .child(
            Checkbox::new(s.save_record.include_raw)
                .label("Include the raw record (JSON, not scrubbed)")
                .on_toggle(|s: &mut State| {
                    s.save_record.include_raw = !s.save_record.include_raw;
                })
                .build(l.k)
                .key("save-record-include-raw"),
        );

    if let Some(said) = &s.save_record.said {
        body = body.child(
            text(said.clone())
                .font(type_::LABEL)
                // SaveRecordDialog.tsx:63–66; shell.css:23497–23500 uses the same secondary ink for either receipt.
                .color(l.c("text-secondary"))
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .wrap()
                .key("save-record-status"),
        );
    }

    crate::window_glass::frosted_surface(s, p.dark, card).child(body).child(
        row()
            .key("save-record-foot")
            .w_full()
            .gap(8.0)
            // The gap's other 7, and the 4 the row always had above it.
            .px(20.0).pt(11.0).pb(20.0)
            .child(el().grow(1.0))
            .child(
                ghost_button(&l, "Close")
                    .key("save-record-close")
                    .on_press(|s: &mut State| close(s)),
            )
            .child(submit),
    )
}

#[cfg(test)]
#[path = "save_record_persistence_tests.rs"]
mod save_record_persistence_tests;
