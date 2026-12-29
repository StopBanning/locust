//! TurnUndo.tsx (0.674, 0.840): the way back from what one finished turn changed, drawn under its files card. Asked
//! first, in words, because it changes files; afterwards it says what it did and names each file it left alone. A turn
//! with no way back (it changed nothing, it shared its folder with another run, it has no record) draws nothing.
use super::*;
use locust_core::checkpoints::{self, UndoState};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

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
    let l = crate::look::controls::Look::of(p);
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
    asking: HashSet<String>,
    pub(super) resume_attempt: Option<crate::recovery_card::Attempt>,
    /// The one-time pick a Resume took, until it is accepted: whose it was, and the pick.
    pub(super) resume_pick: Option<(String, TurnPick)>,
    pub(super) resume_unknown: std::sync::Arc<std::sync::Mutex<HashSet<String>>>,
    undoing: bool,
    refusal: Option<(PathBuf, String, String)>,
    asked: Option<ReadScope>,
    retries: HashMap<String, ReadRetry>,
}

#[derive(Clone, Default)]
struct ReadRetry {
    tries: u32,
    due: Option<f64>,
}

#[derive(Clone, PartialEq)]
pub(super) struct ReadScope {
    folder: PathBuf,
    turns: Vec<String>,
    running: bool,
}

pub(super) enum Answer {
    States(ReadScope, Vec<(String, UndoState)>),
    Undo(PathBuf, String, Result<serde_json::Value, String>),
}

fn folder(s: &State) -> Option<PathBuf> {
    selected_conversation(s)?;
    crate::thread_view::conversation_folder(s)
}

fn turns(s: &State) -> Vec<String> {
    // A follow-up is one turn, not the whole conversation. The last record
    // remains a finished card while a new send is still being admitted.
    let Some(pane) = s.ledger.as_ref() else { return Vec::new() };
    let active = pane.snapshot.running.then(|| pane.snapshot.tip.as_str()).filter(|id| !id.is_empty());
    pane.snapshot.turn_metas.iter()
        .filter(|meta| active != Some(meta.mission_id.as_str()))
        .map(|meta| meta.mission_id.clone()).collect()
}

fn ask(s: &mut State, scope: ReadScope, ids: Vec<String>) {
    // setup gives the pet redraws the same window waker the other jobs use.
    if let Some(wake) = s.pet_faces.waker.borrow().clone() {
        s.turn_undo_job.set_waker(wake);
    }
    let store = locust_core::native::store();
    s.turn_undo_job.request((scope, ids, store), |(scope, ids, store)| {
        let states = ids
            .into_iter()
            .map(|id| {
                let state = store.as_ref().map_or(UndoState::None, |store| checkpoints::undo_state(store, &scope.folder, &id));
                (id, state)
            })
            .collect();
        Answer::States(scope, states)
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

fn read_scope(s: &State) -> Option<ReadScope> {
    if !crate::pages::is(s, crate::pages::Page::Conversation) { return None; }
    Some(ReadScope { folder: folder(s)?, turns: turns(s), running: turn_running(s) })
}

#[cfg(test)]
fn awaiting_state(scope: &ReadScope, states: &HashMap<String, UndoState>) -> Vec<String> {
    scope.turns.iter().filter(|id| matches!(states.get(id.as_str()), None | Some(UndoState::None))).cloned().collect()
}

/// TurnUndo.tsx:31–56: each still-mounted unresolved card gets bounded rereads.
/// A shared worker batches the reads, but only the exact visible scope may accept a batch.
const RETRY_SECONDS: f64 = 0.75;

pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let current = read_scope(s);
    match s.turn_undo_job.take() {
        Some(Answer::States(scope, states)) if current.as_ref() == Some(&scope) => {
            // TurnUndo.tsx:43–48: each card has its own twentieth-answer
            // ceiling and its own 750ms deadline, counted from that answer.
            for (id, state) in states {
                let retry = s.turn_undo.retries.entry(id.clone()).or_default();
                retry.tries += 1;
                retry.due = ((matches!(state, UndoState::None)||matches!(&state,UndoState::Unknown(why) if why==checkpoints::CHECKPOINT_BUSY)) && retry.tries < 20)
                    .then_some(now + RETRY_SECONDS);
                // Asked up to twenty times while a record settles: the same answer again draws nothing new, and none at
                // all is drawn as no answer yet is.
                changed |= *s.turn_undo.states.get(&id).unwrap_or(&UndoState::None) != state;
                s.turn_undo.states.insert(id, state);
            }
        }
        Some(Answer::Undo(folder, run, answer)) => {
            s.turn_undo.undoing = false;
            match answer {
                Ok(receipt) => heard(s, &run, &receipt),
                Err(why) => {
                    #[cfg(windows)]
                    if current.as_ref().is_some_and(|scope|scope.folder==folder&&scope.turns.contains(&run)){
                        s.turn_undo.retries.insert(run.clone(),ReadRetry{tries:0,due:Some(now)});
                    }
                    s.turn_undo.refusal=Some((folder,run,why));
                },
            }
            changed = true;
        }
        _ => {}
    }
    if s.turn_undo.undoing {
        return changed;
    }
    let Some(scope) = current else {
        if s.turn_undo.asked.take().is_some() {
            s.turn_undo.retries.clear();
            s.turn_undo_job.cancel();
        }
        return changed;
    };
    if s.turn_undo.asked.as_ref() != Some(&scope) {
        // Only mounted cards retain their confirmations and their retry
        // clocks. Appending a follow-up must not restart an older card.
        s.turn_undo.asking.retain(|id| scope.turns.contains(id));
        if s.turn_undo.asked.as_ref().is_none_or(|old| old.folder != scope.folder) {
            s.turn_undo.retries.clear();
        }
        s.turn_undo.retries.retain(|id, _| scope.turns.contains(id));
        for id in &scope.turns {
            s.turn_undo.retries.entry(id.clone()).or_insert(ReadRetry { tries: 0, due: Some(now) });
        }
        s.turn_undo.asked = Some(scope.clone());
        // A late answer for the old visible set cannot be consumed here.
        // Read-only work may be superseded; its due cards remain due.
        s.turn_undo_job.cancel();
    }
    if !s.turn_undo_job.is_pending() {
        let due: Vec<_> = scope.turns.iter().filter(|id| {
            s.turn_undo.retries.get(*id).and_then(|retry| retry.due).is_some_and(|at| now >= at - 1e-6)
        }).cloned().collect();
        if due.is_empty() {
            if let Some(next) = s.turn_undo.retries.values().filter_map(|retry| retry.due).min_by(f64::total_cmp) {
                tx.wake_after(Duration::from_secs_f64((next - now).max(0.0)));
            }
        } else {
            ask(s, scope, due);
        }
    }
    changed
}

/// Undo answered: the turn now says what it did, and no longer asks.
pub(super) fn heard(s: &mut State, run: &str, receipt: &serde_json::Value) {
    s.turn_undo.states.insert(run.to_owned(), UndoState::from_receipt(receipt));
    s.turn_undo.asking.remove(run);
}

/// Whether Undo put this turn's files back, for the card's heading ("· undone").
pub(super) fn put_back(s: &State, mission: &str) -> bool {
    s.turn_undo.states.get(mission).is_some_and(UndoState::put_back)
}

/// TurnUndo's view for one finished turn, keyed under `scope`.
pub(super) fn view(s: &State, mission: &str, scope: &str, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::of(p);
    match s.turn_undo.states.get(mission)? {
        UndoState::None | UndoState::Shared => None,
        UndoState::Unknown(why)=>Some(
            text(why.clone()).key(format!("{scope}/undo")).role("status").font(words_style())
                .color(l.c("text-muted")).w_full().wrap()
        ),
        UndoState::Resume { path } => {
            let working=s.turn_undo.undoing||s.undo_job.is_pending();
            let run=mission.to_owned();
            let folder=folder(s);
            let refusal=s.turn_undo.refusal.as_ref().filter(|(asked_folder,id,_)|id==mission&&folder.as_ref()==Some(asked_folder));
            let mut card=col().w_full().gap(l.t.px("space-2")).key(format!("{scope}/undo")).role("group")
                .label("Finish interrupted Undo")
                .child(text(format!("Undo was interrupted while putting back {path}. Finish this file only?")).font(words_style()).color(l.c("text-secondary")).w_full().wrap())
                .child(button(if working{"Undoing…"}else{"Finish Undo"},Kind::Go,working,p)
                    .key(format!("{scope}/undo-resume")).on_press(move|s:&mut State|{
                        if let Some(folder)=folder.clone(){undo(s,folder,run.clone());}
                    }));
            if let Some((_,_,why))=refusal{
                card=card.child(text(format!("Undo could not finish: {why}")).role("alert").color(p.text).w_full().wrap());
            }
            Some(card)
        }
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
                let mut list = col().key(format!("{scope}/undo-left")).role("list").w_full().pl(l.t.px("space-4"));
                for (path, why) in left_alone {
                    let line = format!("{path} left as it is: {why}");
                    list = list.child(
                        // A real listitem contains the laid-out text (TurnUndo.tsx:64–68).
                        // Keep the same text node to preserve its word spans and measured size.
                        col().key(format!("{scope}/undo-left/{path}")).role("listitem").w_full()
                            .child(text(line)
                                .key("undo-left-words")
                                .font(words_style())
                                .color(muted)
                                .spans(vec![rune::text::Span::new(0, path.len()).mono()])
                                .w_full()
                                .wrap()),
                    );
                }
                done = done.child(list);
            }
            Some(done)
        }
        UndoState::Ready { files, not_kept, own_repositories } => {
            let run = mission.to_owned();
            if !s.turn_undo.asking.contains(mission) {
                return Some(
                    row().w_full().key(format!("{scope}/undo")).child(
                        button("Undo these changes", Kind::Ask, false, p)
                            .key(format!("{scope}/undo-ask"))
                            .on_press(move |s: &mut State| { s.turn_undo.asking.insert(run.clone()); }),
                    ),
                );
            }
            let files = if *files == 1 { "1 file".to_owned() } else { format!("{files} files") };
            let too_large = if not_kept.is_empty() { String::new() } else { format!(" Too large to have been kept: {}.", not_kept.join(", ")) };
            let not_covered = locust_core::checkpoints::not_covered_words(own_repositories);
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
            let keep_run = mission.to_owned();
            let keep = button("Keep them", Kind::Cancel, working, p).key(format!("{scope}/undo-keep")).on_press(move |s: &mut State| {
                if !s.turn_undo.undoing {
                    s.turn_undo.asking.remove(&keep_run);
                    if s.turn_undo.refusal.as_ref().is_some_and(|(_, id, _)| *id == keep_run) {
                        s.turn_undo.refusal = None;
                    }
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
                            text(format!("Put back the {files} this turn changed, as they were before it? A file changed since is left as it is.{too_large}{not_covered}"))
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
