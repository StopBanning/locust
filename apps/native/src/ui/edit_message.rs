//! Edit an earlier message, optionally putting files back (Electron 0.498, 0.502, 0.512: Thread.tsx's Edit, Composer.tsx's
//! line over the box, App.tsx's `rewinding`). Each message the person typed carries Edit; its words go back in the box
//! under a line that says what sending will do, with Cancel. Sending starts again from the turn before it (the engine's
//! `Rewind`), and the new turn says above it that it started again. What the box offers is read in a job: the folder is
//! never read while drawing.
use super::*;
use locust_core::edit_earlier::{self, PutBackNote, TurnLink, Versions};
use rune_kit::Checkbox;
use std::sync::{Arc, Mutex};

/// What putting back the files the set-aside replies changed would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Offer {
    pub files: Vec<String>,
    pub cannot: Vec<(String, String)>,
}

impl Offer {
    /// Files that can all go back: the tick is offered. One that cannot holds the rest (all of them or none).
    fn tickable(&self) -> bool {
        !self.files.is_empty() && self.cannot.is_empty()
    }
}

/// An earlier message being edited: which conversation on screen, its newest turn, the turn before the edited one (absent
/// for the first message) and the turns the edit sets aside.
pub(super) struct Editing {
    pub conversation: String,
    pub tip: String,
    pub turn: String,
    pub before: Option<String>,
    pub set_aside: Vec<String>,
    pub folder: Option<std::path::PathBuf>,
    /// None until the job has read the records (or when they could not be read): files stay as they are.
    pub offer: Option<Offer>,
    pub put_back: bool,
    /// The box the edit took over, and the words and files being written there: put back when the edit ends.
    pub key: Option<String>,
    pub kept: (String, Vec<String>),
}

/// The conversation this window started again, and what putting back came to for the turn that began it.
pub(super) struct Rewound {
    pub conversation: String,
    pub put_back: Option<PutBackNote>,
}

pub(super) type OfferAnswer = (String, Option<Offer>);

#[derive(Default)]
pub(super) struct Panel {
    pub editing: Option<Editing>,
    pub rewound: Option<Rewound>,
    /// The send that is out carries the edit. Any other message leaves the turn it was of no longer the newest.
    pub sending: bool,
    /// What the send job's put-back came to, left for the poll that sees the send land.
    pub receipt: Arc<Mutex<Option<PutBackNote>>>,
    pub offer_job: Latest<OfferAnswer>,
    /// The other version of each turn an edit touched, from the recent list (never from the disk).
    pub versions: std::collections::HashMap<String, Versions>,
    versions_key: Option<(usize, usize, String, usize)>,
}

/// The turns that wear a bubble, in order: a check-fix turn is the host's own and has none.
fn bubbled(pane: &LedgerPane) -> Vec<&ledger::Metadata> {
    pane.snapshot.turn_metas.iter().filter(|m| m.check_fix.is_none()).collect()
}

/// The turn the `ui`th bubble belongs to, when it offers Edit: one the person typed, not while a turn runs (or a send is
/// in flight), and not one the host or another app started.
pub(super) fn editable_turn(s: &State, ui: usize) -> Option<String> {
    if s.demo || s.engine != Some(Kind::Native) || turn_running(s) || s.sending.is_pending() {
        return None;
    }
    let pane = s.ledger.as_ref()?;
    let meta = *bubbled(pane).get(ui)?;
    let typed = meta.started_by_kind.is_none() && !meta.side && meta.carried_on_for.is_none() && meta.continues_reason.as_deref() != Some("route-switch");
    typed.then(|| meta.mission_id.clone())
}

/// Edit on a sent message: its words back in the box, and the next send branches from before it.
pub(super) fn start(s: &mut State, turn: String, words: String) {
    if turn_running(s) || s.sending.is_pending() {
        return;
    }
    let key = conversation_draft_key(s);
    let Some(pane) = s.ledger.as_ref() else { return };
    let metas = &pane.snapshot.turn_metas;
    let Some(at) = metas.iter().position(|m| m.mission_id == turn) else { return };
    let Some(conversation) = pane.conversation.conversation_id.clone() else { return };
    let editing = Editing {
        conversation,
        tip: pane.snapshot.tip.clone(),
        before: at.checked_sub(1).map(|i| metas[i].mission_id.clone()),
        set_aside: metas[at..].iter().map(|m| m.mission_id.clone()).collect(),
        folder: pane.header.folder.as_ref().map(std::path::PathBuf::from),
        turn: turn.clone(),
        offer: None,
        put_back: false,
        key,
        // A second pencil press keeps what the first one set aside, not the first edit's own words.
        kept: s.edit.editing.take().map_or_else(|| (s.draft.text.clone(), s.attached.clone()), |open| open.kept),
    };
    let (folder, set_aside, store) = (editing.folder.clone(), editing.set_aside.clone(), native::store());
    s.edit.editing = Some(editing);
    s.edit.rewound = None;
    s.edit.offer_job.cancel();
    if let (Some(folder), Some(store)) = (folder, store) {
        s.edit.offer_job.request((turn, folder, set_aside, store), |(turn, folder, set_aside, store)| {
            let offer = checkpoints::plan_put_back(&store, &folder, &set_aside).ok().map(|plan| Offer { files: plan.files, cannot: plan.cannot });
            (turn, offer)
        });
    }
    s.attached.clear();
    s.recall_at = -1;
    s.draft.replace_text(words);
}

/// Cancel: the edit is let go and the box is as it was before the pencil.
pub(super) fn cancel(s: &mut State) {
    let (words, files) = s.edit.editing.take().map(|open| open.kept).unwrap_or_default();
    s.edit.offer_job.cancel();
    s.recall_at = -1;
    s.draft.replace_text(words);
    s.attached = files;
}

/// The edit ends without Cancel: what it set aside goes back before whatever its box holds now.
fn put_aside_back(s: &mut State, open: Editing, why: Option<&str>) {
    let (words, files) = open.kept;
    match open.key {
        Some(key) if s.drafts.current().as_deref() != Some(key.as_str()) => s.drafts.return_to(&key, &words, &files, why),
        _ => {
            if !words.is_empty() {
                let together = composer::Drafts::restored_text(&words, &s.draft.text);
                s.draft.replace_text(together);
            }
            composer::drafts::add_unique_files(&mut s.attached, files);
            if let Some(why) = why { s.draft_return_note = Some(why.to_owned()); }
        }
    }
}

/// The edit ends as its words go off as a message of their own: only what it had set aside goes back.
pub(super) fn leave(s: &mut State, open: Editing) {
    s.edit.offer_job.cancel();
    put_aside_back(s, open, None);
}

const LET_GO: &str = "You left while editing an earlier message, so the edit was let go. These words will go as a new message.";

/// The conversation the edit was in is no longer on screen: the edit is let go, and its box says so.
pub(super) fn let_go(s: &mut State) {
    let Some(open) = s.edit.editing.take() else { return };
    s.edit.offer_job.cancel();
    // Already sent, its words are not in the box: only what was set aside goes back.
    let why = (!std::mem::take(&mut s.edit.sending)).then_some(LET_GO);
    put_aside_back(s, open, why);
}

/// What a send should do for the edit open on this conversation: the engine's `Rewind`, and the files to put back first
/// (only when the tick is on and every one can go back).
pub(super) struct ForSend {
    pub rewind: native::Rewind,
    pub put_back: Option<(std::path::PathBuf, Vec<String>)>,
}

/// A new cloud chat edits nothing: the files of the conversation it leaves stay as they are.
pub(super) fn for_send(s: &State) -> Option<ForSend> {
    if crate::cloud_tasks::starts_its_own_chat(s) { return None; }
    let editing = s.edit.editing.as_ref()?;
    let here = s.ledger.as_ref()?.conversation.conversation_id.as_deref();
    if here != Some(editing.conversation.as_str()) {
        return None;
    }
    let put_back = match (&editing.offer, &editing.folder) {
        (Some(offer), Some(folder)) if editing.put_back && offer.tickable() => Some((folder.clone(), editing.set_aside.clone())),
        _ => None,
    };
    Some(ForSend {
        rewind: native::Rewind { tip: editing.tip.clone(), before: editing.before.clone(), set_aside: editing.set_aside.clone() },
        put_back,
    })
}

/// Why the edit was not sent. It starts "Not sent" either way: this is not an unconfirmed send.
pub(super) fn put_back_failed(why: &str) -> String {
    if send_away::unconfirmed(why) || why.starts_with("Undo was started but its answer was not confirmed") {
        format!("Not sent. Locust could not confirm whether the files were put back, so look at them before you send this again. ({why})")
    } else {
        format!("Not sent: the files could not be put back, so nothing was changed. Untick it to send the edit on its own. ({why})")
    }
}

/// The put-back's answer (`{"putBack", "leftAlone", "heldBack"}`) as the thread says it.
pub(super) fn note_of(answer: &serde_json::Value) -> PutBackNote {
    let words = |key: &str| -> Vec<String> { answer[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect() };
    PutBackNote {
        put_back: words("putBack"),
        left_alone: answer["leftAlone"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| (f["path"].as_str().unwrap_or_default().to_owned(), f["why"].as_str().unwrap_or_default().to_owned()))
            .collect(),
        held_back: answer["heldBack"].as_array().map_or(0, Vec::len),
    }
}

/// The send landed: the edit is done, and the new conversation says it started again. After any other message the edit
/// is let go, and its words stay in the box.
pub(super) fn sent(s: &mut State, started: &str) {
    let edited = std::mem::take(&mut s.edit.sending);
    let Some(open) = s.edit.editing.take() else { return };
    put_aside_back(s, open, None);
    if !edited {
        return;
    }
    let put_back = crate::invariants::lock(&s.edit.receipt).take();
    s.edit.rewound = Some(Rewound { conversation: started.to_owned(), put_back });
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if let Some((turn, offer)) = s.edit.offer_job.take() {
        if let Some(editing) = s.edit.editing.as_mut().filter(|e| e.turn == turn) {
            editing.offer = offer;
            changed = true;
        }
    }
    // Another conversation opened: the edit was of that one, and is let go.
    let here = s.ledger.as_ref().and_then(|p| p.conversation.conversation_id.clone());
    if s.edit.editing.as_ref().is_some_and(|e| here.as_deref() != Some(e.conversation.as_str())) {
        let_go(s);
        changed = true;
    }
    if refresh_versions(s) {
        changed = true;
    }
    changed
}

/// The other version of each turn on screen an edit touched, worked out from the recent list when it or the thread moves.
fn refresh_versions(s: &mut State) -> bool {
    let Some(pane) = s.ledger.as_ref() else {
        s.edit.versions_key = None;
        return !std::mem::take(&mut s.edit.versions).is_empty();
    };
    let key = (
        s.ledger_summaries.len(),
        pane.snapshot.turn_metas.len(),
        pane.snapshot.tip.clone(),
        s.ledger_summaries.values().filter(|m| m.edited).count(),
    );
    if s.edit.versions_key.as_ref() == Some(&key) {
        return false;
    }
    s.edit.versions_key = Some(key);
    let ids: Vec<&str> = pane.snapshot.turn_metas.iter().map(|m| m.mission_id.as_str()).collect();
    let links: Vec<TurnLink> = s
        .ledger_summaries
        .values()
        .map(|m| TurnLink {
            mission_id: m.mission_id.clone(),
            created_at: m.created_at.clone(),
            parent: m.parent.clone(),
            follow_up: m.continues_reason.as_deref() == Some("follow-up"),
            edited: m.edited,
        })
        .collect();
    let next = edit_earlier::turn_versions_of(&ids, &links);
    let changed = next != s.edit.versions;
    s.edit.versions = next;
    changed
}

// Thread.tsx:1520 and shell.css:987–990: a 13-point pencil, padded 6 points on each side.
const PENCIL_GLYPH: f32 = 13.0;
const PENCIL_PADDING: f32 = 6.0;
pub(super) const PENCIL_BOX: f32 = PENCIL_GLYPH + 2.0 * PENCIL_PADDING;

fn pencil(s: &State, ui: usize, words: &str, p: &Palette) -> Option<El> {
    let turn = editable_turn(s, ui)?;
    let l = crate::look::controls::Look::of(p);
    let words = words.to_owned();
    let id = turn.clone();
    Some(
        row().size(PENCIL_BOX, PENCIL_BOX).center()
            .radius(l.t.px("radius-control"))
            .child(crate::look::controls::glyph(&l, &crate::look::icons::PENCIL, PENCIL_GLYPH, Some(l.c("text-muted"))).group_color(l.c("text-primary")).group_opacity(0.0, 1.0))
            .hover(l.c("hover-surface"))
            .focus_ring(2.0, 0.0, l.c("border-strong"))
            .role("button").focusable(true)
            .label("Edit this message").help("Edit this message and start again from here")
            .on_press(move |s: &mut State| start(s, id.clone(), words.clone()))
            .key(format!("edit-message-{turn}")),
    )
}

/// Inside the row of a person's bubble, left of it: Edit, when this message offers it. Not on one with notes on a diff.
pub(super) fn edit_control(s: &State, ui: usize, words: &str, has_notes: bool, p: &Palette) -> Option<El> {
    if has_notes {
        return None;
    }
    pencil(s, ui, words, p)
}

/// Above a turn an edit touched: a turn this window started again says so (and what was put back), another says it was
/// edited, and each names the way to the other version.
pub(super) fn note_above(s: &State, meta: &ledger::Metadata, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::of(p);
    let pane = s.ledger.as_ref()?;
    let versions = s.edit.versions.get(&meta.mission_id);
    let ours = s
        .edit
        .rewound
        .as_ref()
        .filter(|r| meta.edited && pane.conversation.conversation_id.as_deref() == Some(r.conversation.as_str()) && pane.snapshot.tip == meta.mission_id);
    let words = match (ours, versions) {
        (Some(r), _) => edit_earlier::started_again_note(r.put_back.as_ref()),
        (None, Some(v)) => format!("{} ", edit_earlier::edited_note(v)?),
        (None, None) if meta.edited => format!("{} ", edit_earlier::STARTED_AGAIN),
        (None, None) => return None,
    };
    // Thread.tsx `versionLinks`: buttons that end the note's own sentence and wrap with it, `.lc-thread__versionlink`
    // (shell.css:1011-1027): the note's type a step brighter, underlined, a small space before each.
    let mut line = words.trim_end().to_owned();
    let mut links = Vec::new();
    for (label, side, target) in versions.into_iter().flat_map(|v| [("Show the version before", "before", &v.before), ("Show the edited version", "after", &v.after)]) {
        let Some(target) = target else { continue };
        line.push_str(" \u{2005}");
        let from = line.len();
        line.push_str(label);
        links.push((from..line.len(), format!("version-{side}-{}", meta.mission_id), target.clone()));
    }
    let mut said = text(line).font(l.ty.body).color(l.c("text-muted")).wrap()
        .spans(links.iter().map(|(at, ..)| rune::Span::new(at.start, at.end).color(l.c("text-secondary")).underline(l.c("border-strong"))).collect::<Vec<_>>());
    for (at, key, _) in &links {
        let ink = l.c("text-primary");
        said = said.link(rune::Link::new(at.clone(), key.clone()).role("button").hover(rune::LinkPaint::new().color(ink).underline(ink)));
    }
    if !links.is_empty() {
        said = said.on_link(move |s: &mut State, id, tx| {
            if let Some((.., target)) = links.iter().find(|(_, key, _)| key == id) { peer_thread::open_mission_by_id(s, target.clone(), tx); }
        });
    }
    Some(crate::messages::thread_note_of(said, p).key(format!("edit-note-{}", meta.mission_id)))
}

/// Over the box while an earlier message is edited: what sending will do, the tick for the files, and Cancel.
pub(super) fn line(s: &State, p: &Palette) -> Option<El> {
    let editing = s.edit.editing.as_ref()?;
    let l = crate::look::controls::Look::of(p);
    let (total, cannot) = match &editing.offer {
        Some(offer) => (offer.files.len() + offer.cannot.len(), offer.cannot.len()),
        None => (0, 0),
    };
    let mut strip = col()
        .key("edit-line")
        // Composer.tsx:1892–1901: this is an announced status, not an extra action.
        .role("status").live_region(rune::LiveRegion::Polite)
        .w_full()
        .gap(6.0)
        .padding(10.0)
        .radius(crate::look::shape::EDIT_MESSAGE_LINE_EDIT_LINE)
        .fill(p.raised)
        .border(1.0, p.hairline)
        .child(text(edit_earlier::editing_line(total, cannot)).font(type_::LABEL).color(p.muted).w_full().wrap());
    if let Some(offer) = editing.offer.as_ref().filter(|o| o.tickable()) {
        strip = strip.child(
            Checkbox::new(editing.put_back)
                .label(edit_earlier::put_back_label(offer.files.len()))
                .on_toggle(|s: &mut State| {
                    if let Some(e) = s.edit.editing.as_mut() {
                        e.put_back = !e.put_back;
                    }
                })
                .build(l.k)
                .key("edit-put-back"),
        );
    }
    Some(
        strip.child(
            row().gap(8.0).child(
                el().padding(6.0)
                    .child(text("Cancel").font(type_::LABEL).color(p.text))
                    .role("button")
                    .key("edit-cancel")
                    .on_press(|s: &mut State| cancel(s)),
            ),
        ),
    )
}
