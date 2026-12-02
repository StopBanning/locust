//! TurnUndo.tsx (0.674, 0.840): the way back from what one finished turn changed, drawn under its files card. Asked
//! first, in words, because it changes files; afterwards it says what it did and names each file it left alone. A turn
//! with no way back (it changed nothing, it shared its folder with another run, it has no record) draws nothing.
use super::*;
use locust_core::checkpoints::{self, UndoState};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// `.lc-turnundo` (shell.css:23419 at 3f8b2e0b2): its words at `--lc-text-description` on the body's prose leading.
fn words_style() -> rune::TextStyle {
    type_::BODY
}

/// Which of TurnUndo's three buttons: `.lc-turnundo__ask`, `__go` or `__cancel` (shell.css:23427-23467).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ask,
    Go,
    Cancel,
}

/// TurnUndo's buttons: 3 6 padding, `--lc-radius-control`, muted words at the line's size; the ask and Keep them gain
/// the control fill and secondary words on hover, Undo wears the control fill in primary and an outline on hover, and
/// a working Undo or Keep them fades to 0.6 and takes no focus (a press still reaches the guards that refuse it).
fn button(label: &str, kind: Kind, disabled: bool, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let ink = l.c(if kind == Kind::Go { "text-primary" } else { "text-muted" });
    let mut words = text(label.to_owned()).font(words_style()).color(ink).no_wrap();
    let mut b = row()
        .py(3.0)
        .px(6.0)
        .radius(l.t.px("radius-control"))
        .role("button")
        .label(label.to_owned())
        .disabled(disabled);
    if kind == Kind::Go {
        b = b.fill(l.c("bg-control"));
    }
    if kind == Kind::Ask {
        b = b.ml(-6.0);
    }
    if disabled {
        b = b.opacity(0.6);
    } else {
        b = b.focusable(true).hover_group();
        if kind == Kind::Go {
            b = b.hover_outline(1.0, l.c("border-strong")).focus_ring(1.0, 2.0, l.c("border-strong"));
        } else {
            b = b.hover(l.c("bg-control")).focus_ring(2.0, 2.0, l.c("focus-ring"));
            words = words.group_color(l.c("text-secondary"));
        }
    }
    b.child(words)
}

/// What each turn of the open conversation may offer, by mission id, and which one is being asked about.
#[derive(Default)]
pub(super) struct Panel {
    pub(super) states: HashMap<String, UndoState>,
    pub(super) asking: Option<String>,
    pub(super) resume_attempt: Option<crate::recovery_card::Attempt>,
    undoing: bool,
    refusal: Option<(PathBuf, String, String)>,
    asked: Option<(PathBuf, Vec<String>, bool)>,
    tries: u32,
    last_ask: Option<Instant>,
}

pub(super) enum Answer {
    States(PathBuf, Vec<(String, UndoState)>),
    Undo(PathBuf, String, Result<serde_json::Value, String>),
}

fn folder(s: &State) -> Option<PathBuf> {
    selected_conversation(s).and_then(|(t, _)| t.folder.as_deref()).map(PathBuf::from)
}

fn turns(s: &State) -> Vec<String> {
    s.ledger.as_ref().map(|pane| pane.snapshot.turn_metas.iter().map(|m| m.mission_id.clone()).collect()).unwrap_or_default()
}

fn ask(s: &mut State, folder: PathBuf, ids: Vec<String>) {
    s.turn_undo.last_ask = Some(Instant::now());
    // setup gives the pet redraws the same window waker the other jobs use.
    if let Some(wake) = s.pet_faces.waker.borrow().clone() {
        s.turn_undo_job.set_waker(wake);
    }
    let store = locust_core::native::store();
    s.turn_undo_job.request((folder, ids, store), |(folder, ids, store)| {
        let states = ids
            .into_iter()
            .map(|id| {
                let state = store.as_ref().map_or(UndoState::None, |store| checkpoints::undo_state(store, &folder, &id));
                (id, state)
            })
            .collect();
        Answer::States(folder, states)
    });
}

fn undo(s: &mut State, folder: PathBuf, run: String) {
    if s.turn_undo.undoing || s.undo_job.is_pending() {
        return;
    }
    s.turn_undo.undoing = true;
    s.turn_undo.refusal = None;
    let store = locust_core::native::store();
    #[cfg(test)]
    let store = s.data.clone().or(store);
    s.turn_undo_job.request((folder, run, store), |(folder, run, store)| {
        let answer = store.ok_or_else(|| "No native store".to_owned()).and_then(|store| {
            checkpoints::undo(&store, &folder, &run).map_err(|e| e.to_string())
        });
        Answer::Undo(folder, run, answer)
    });
}

/// Ask again whenever the folder, the turns or whether one is running change. A turn reads as over a moment before
/// its record is written, so the latest turn is asked again every 750 ms, up to 20 times, while it offers nothing.
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    match s.turn_undo_job.take() {
        Some(Answer::States(folder, states)) if s.turn_undo.asked.as_ref().is_some_and(|(f, _, _)| *f == folder) => {
            s.turn_undo.tries += 1;
            s.turn_undo.states.extend(states);
            changed = true;
        }
        Some(Answer::Undo(folder, run, answer)) => {
            s.turn_undo.undoing = false;
            match answer {
                Ok(receipt) => heard(s, &run, &receipt),
                Err(why) => s.turn_undo.refusal = Some((folder, run, why)),
            }
            changed = true;
        }
        _ => {}
    }
    if s.turn_undo.undoing {
        return changed;
    }
    let Some(folder) = folder(s) else { return changed };
    let ids = turns(s);
    let running = turn_running(s);
    let key = (folder.clone(), ids.clone(), running);
    if s.turn_undo.asked.as_ref() != Some(&key) {
        s.turn_undo.asked = Some(key);
        s.turn_undo.tries = 0;
        if !ids.is_empty() {
            ask(s, folder, ids);
        }
        return changed;
    }
    let latest_offers_nothing = ids.last().is_some_and(|id| matches!(s.turn_undo.states.get(id), None | Some(UndoState::None)));
    let due = s.turn_undo.last_ask.is_none_or(|at| at.elapsed() >= Duration::from_millis(750));
    if !running && latest_offers_nothing && s.turn_undo.tries < 20 && due && !s.turn_undo_job.is_pending() {
        ask(s, folder, ids.last().cloned().into_iter().collect());
    }
    changed
}

/// Undo answered: the turn now says what it did, and no longer asks.
pub(super) fn heard(s: &mut State, run: &str, receipt: &serde_json::Value) {
    s.turn_undo.states.insert(run.to_owned(), UndoState::from_receipt(receipt));
    if s.turn_undo.asking.as_deref() == Some(run) {
        s.turn_undo.asking = None;
    }
}

/// Whether Undo put this turn's files back, for the card's heading ("· undone").
pub(super) fn put_back(s: &State, mission: &str) -> bool {
    s.turn_undo.states.get(mission).is_some_and(UndoState::put_back)
}

/// TurnUndo's view for one finished turn, keyed under `scope`.
pub(super) fn view(s: &State, mission: &str, scope: &str, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::new(p.dark);
    match s.turn_undo.states.get(mission)? {
        UndoState::None | UndoState::Shared => None,
        UndoState::Undone { restored, left_alone } => {
            let said = match restored.len() {
                0 => "Nothing was put back.".to_owned(),
                1 => "Undone: 1 file put back as it was before this turn.".to_owned(),
                n => format!("Undone: {n} files put back as they were before this turn."),
            };
            let muted = l.c("text-muted");
            let mut done = col()
                .w_full()
                .gap(l.t.px("space-2"))
                .key(format!("{scope}/undo"))
                .role("status")
                .child(text(said).key(format!("{scope}/undo-said")).font(words_style()).color(muted).w_full().wrap());
            if !left_alone.is_empty() {
                // `.lc-turnundo__left` (shell.css:23469): the files on their own line, indented `--lc-space-4`, each one
                // sentence: the path in the mono face, then why it was left (TurnUndo.tsx:64-68).
                let mut list = col().key(format!("{scope}/undo-left")).w_full().pl(l.t.px("space-4"));
                for (path, why) in left_alone {
                    let line = format!("{path} left as it is: {why}");
                    list = list.child(
                        text(line)
                            .key(format!("{scope}/undo-left/{path}"))
                            .font(words_style())
                            .color(muted)
                            .spans(vec![rune::text::Span::new(0, path.len()).mono()])
                            .w_full()
                            .wrap(),
                    );
                }
                done = done.child(list);
            }
            Some(done)
        }
        UndoState::Ready { files, not_kept } => {
            let run = mission.to_owned();
            if s.turn_undo.asking.as_deref() != Some(mission) {
                return Some(
                    row().w_full().key(format!("{scope}/undo")).child(
                        button("Undo these changes", Kind::Ask, false, p)
                            .key(format!("{scope}/undo-ask"))
                            .on_press(move |s: &mut State| s.turn_undo.asking = Some(run.clone())),
                    ),
                );
            }
            let files = if *files == 1 { "1 file".to_owned() } else { format!("{files} files") };
            let too_large = if not_kept.is_empty() { String::new() } else { format!(" Too large to have been kept: {}.", not_kept.join(", ")) };
            let working = s.turn_undo.undoing || s.undo_job.is_pending();
            let folder = folder(s);
            let refusal = s.turn_undo.refusal.as_ref().filter(|(asked_folder, id, _)| {
                id == mission && folder.as_ref() == Some(asked_folder)
            });
            // The presses stay on while working, as they always were: the guards inside them are what keep a second
            // Undo from starting and Keep them from closing the ask under a running one.
            let go = button(if working { "Undoing\u{2026}" } else { "Undo" }, Kind::Go, working, p).key(format!("{scope}/undo-go")).on_press(move |s: &mut State| {
                if let Some(folder) = folder.clone() {
                    undo(s, folder, run.clone());
                }
            });
            let keep = button("Keep them", Kind::Cancel, working, p).key(format!("{scope}/undo-keep")).on_press(|s: &mut State| {
                if !s.turn_undo.undoing {
                    s.turn_undo.asking = None;
                    s.turn_undo.refusal = None;
                }
            });
            // `.lc-turnundo.is-asking` (shell.css:23419, :23448, :23451): the question and its two buttons flow on one
            // wrapping line, 4 between lines and 6 across, the words secondary; centred, which for words of one size
            // and leading is the baseline Electron aligns them on.
            let mut card = col()
                .w_full()
                .gap(l.t.px("space-2"))
                .key(format!("{scope}/undo"))
                .role("group")
                .label("Undo this turn's changes")
                .child(
                    row()
                        .key(format!("{scope}/undo-line"))
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gaps(l.t.px("space-2"), l.t.px("space-3"))
                        .child(
                            text(format!("Put back the {files} this turn changed, as they were before it? A file changed since is left as it is.{too_large}"))
                                .key(format!("{scope}/undo-question"))
                                .font(words_style())
                                .color(l.c("text-secondary"))
                                .shrink()
                                .wrap(),
                        )
                        .child(row().key(format!("{scope}/undo-actions")).gap(l.t.px("space-2")).child(go).child(keep)),
                );
            if let Some((_, _, why)) = refusal {
                card = card.child(text(format!("Undo could not finish: {why}")).key(format!("{scope}/undo-refusal")).role("alert").color(p.text).w_full().wrap());
            }
            Some(card)
        }
    }
}

#[cfg(test)]
#[path = "turn_undo_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "turn_undo_port_tests.rs"]
mod turn_undo_port_tests;
