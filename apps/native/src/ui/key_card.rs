//! A KEY IS ASKED FOR ON A CARD (Electron `KeyCard.tsx`, 0.833). Under the teammate's last answer that asked for keys
//! (`locust-key` blocks): each key's name, what it is for, a box that never shows what is typed, and Keep; once kept,
//! only that the teammate has it. A name no key may take is refused there, and an agent that cannot pass keys says so
//! instead of offering a box. The teammate's edit form lists its keys by name with Remove, and adds one masked
//! (`TeammateKeysField`).
//!
//! The names are read, and keys kept or removed, off the window's thread (the keychain may take a moment); the window
//! draws only what came back. A key's value goes from the box straight to the keychain and the box is emptied.

use super::*;
use locust_core::teammate_keys::{self, KEYS_REACH_SAID, KeyRequest, key_name_refusal, key_requests_in};
use std::collections::HashMap;
use crate::look::controls::{self, Look, Tone};

// KeyCard.tsx:84,124, kept distinct from a refusal returned by the store.
const KEEP_REJECTED: &str = "The key could not be kept. Nothing changed.";
const FIELD_REJECTED: &str = "The keys could not be changed. They are unchanged.";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Receipt {
    Request(String),
    Add,
    Remove,
}

#[derive(Clone, PartialEq, Eq)]
struct RequestScope {
    profile: Option<std::path::PathBuf>,
    visit: u64,
    teammate: String,
    turn: (Option<String>, usize),
    requests: Vec<KeyRequest>,
}

#[derive(Default)]
pub(super) struct Keys {
    /// Each teammate's key names, as last read.
    pub names: HashMap<String, Vec<String>>,
    /// The box for each key asked for, by teammate and key name.
    pub drafts: HashMap<(String, String), TextEdit>,
    draft_scope: Option<RequestScope>,
    discarded_edit: TextEdit,
    pending_scope: Option<RequestScope>,
    /// The edit form's masked draft is scoped to the teammate whose form is open.
    fields: HashMap<String, (TextEdit, TextEdit)>,
    /// One reply per request; the edit form shares Add and Remove's receipt.
    problems: HashMap<(String, Receipt), String>,
    /// Do not let another press overtake a result not yet applied by poll.
    pending: Option<Receipt>,
    #[cfg(test)]
    test_secrets: Option<std::sync::Arc<dyn locust_core::own_models::SecretBox>>,
}

/// A change's answer: for whom, and the names after it (or why it did not happen).
pub(super) type Answer = (String, teammate_keys::Changed);

enum Change {
    Read,
    Keep(String, TextEdit),
    Remove(String),
}

fn store(s: &State) -> Option<teammate_keys::TeammateKeys> {
    let data = s.data.as_ref()?;
    #[cfg(test)]
    if let Some(secrets) = &s.keys.test_secrets {
        return Some(teammate_keys::TeammateKeys::new(data.root(), secrets.clone()));
    }
    // The window's tests never reach the real keychain: without a stand-in of their own, nothing keeps a key.
    if cfg!(test) && !locust_core::own_models::has_stand_in() {
        return Some(teammate_keys::TeammateKeys::new(data.root(), std::sync::Arc::new(locust_core::own_models::NoBox)));
    }
    Some(teammate_keys::for_store(data))
}

fn busy(s: &State) -> bool {
    s.keys.pending.is_some() || s.keys_job.is_pending()
}

fn clear_problem(s: &mut State, teammate: &str, target: &Receipt) {
    s.keys.problems.remove(&(teammate.to_owned(), target.clone()));
    if !matches!(target, Receipt::Request(_)) {
        s.keys.problems.remove(&(teammate.to_owned(), Receipt::Add));
        s.keys.problems.remove(&(teammate.to_owned(), Receipt::Remove));
    }
}

fn change(s: &mut State, teammate: String, target: Option<Receipt>, what: Change) {
    if busy(s) {
        return;
    }
    let Some(keys) = store(s) else { return };
    if let Some(target) = &target {
        clear_problem(s, &teammate, target);
    }
    s.keys.pending_scope = if matches!(&target, Some(Receipt::Request(_))) { request_scope(s) } else { None };
    s.keys.pending = target.clone();
    s.keys_job.request((keys, teammate, what, target), |(keys, teammate, what, target)| {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let answer = catch_unwind(AssertUnwindSafe(|| match what {
            Change::Read => Ok(keys.names(&teammate)),
            Change::Keep(name, mut value) => {
                let answer = keys.set(&teammate, &name, &value.text);
                value.replace_text("");
                answer
            }
            Change::Remove(name) => keys.remove(&teammate, &name),
        })).unwrap_or_else(|_| {
            let words = if matches!(target, Some(Receipt::Request(_))) { KEEP_REJECTED } else { FIELD_REJECTED };
            Err((words.to_owned(), keys.names(&teammate)))
        });
        (teammate, answer)
    });
}

/// The teammate and key requests under the last finished answer of the shown conversation, if it asked for any.
fn asked(s: &State) -> Option<(Teammate, Vec<KeyRequest>)> {
    if turn_running(s) || s.flight.is_some() || s.sending.is_pending() {
        return None;
    }
    let (teammate, conversation) = selected_conversation(s)?;
    if teammate.id == LEDGER_TARGET || teammate.name.trim().is_empty() {
        return None;
    }
    let last: &str = match &s.ledger {
        Some(pane) => {
            if pane.loading || pane.snapshot.running {
                return None;
            }
            let start = pane.items.iter().rposition(|i| matches!(i, ledger::Item::User(_))).map_or(0, |i| i + 1);
            pane.items[start..].iter().rev().find_map(|i| match i {
                ledger::Item::Assistant { text, r#final: true, .. } => Some(text.as_str()),
                _ => None,
            })?
        }
        // A conversation read from Electron's list, before its record opens: its last turn, when it is the teammate's.
        None => conversation.turns.last().filter(|(who, _)| who != "You").map(|(_, body)| body.as_str())?,
    };
    let requests = key_requests_in(last);
    (!requests.is_empty()).then(|| (teammate.clone(), requests))
}

fn request_scope(s: &State) -> Option<RequestScope> {
    if !crate::pages::is(s, crate::pages::Page::Conversation) { return None; }
    let (teammate, requests) = asked(s)?;
    Some(RequestScope { profile:s.data.as_ref().map(|store|store.root().to_owned()),
        visit:s.page_visit, teammate:teammate.id, turn:current_turn(s)?, requests })
}

fn sync_request_drafts(s: &mut State) -> bool {
    let scope = request_scope(s);
    if s.keys.draft_scope == scope { return false; }
    for edit in s.keys.drafts.values_mut() { edit.replace_text(""); }
    s.keys.drafts.clear();
    s.keys.problems.retain(|(_, receipt),_|!matches!(receipt,Receipt::Request(_)));
    s.keys.draft_scope = scope;
    true
}

/// Read the names a card or the edit form needs and does not have yet; and take a change's answer when it lands.
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = sync_request_drafts(s);
    s.keys.discarded_edit.replace_text("");
    if let Some((teammate, answer)) = s.keys_job.take() {
        let target = s.keys.pending.take();
        let same_request = s.keys.pending_scope.take() == s.keys.draft_scope;
        match answer {
            Ok(names) => {
                match target {
                    Some(Receipt::Request(name)) if same_request => {
                        if let Some(mut draft) = s.keys.drafts.remove(&(teammate.clone(), name)) {
                            draft.replace_text("");
                        }
                    }
                    Some(Receipt::Add) => { s.keys.fields.remove(&teammate); }
                    _ => {}
                }
                s.keys.names.insert(teammate, names);
            }
            Err((why, names)) => {
                s.keys.names.insert(teammate.clone(), names);
                if let Some(target) = target
                    && (!matches!(&target, Receipt::Request(_)) || same_request) {
                    s.keys.problems.insert((teammate, target), why);
                }
            }
        }
        changed = true;
    }
    let editing = s.people_panel.form_open.then_some(s.people_panel.editing.as_deref()).flatten();
    s.keys.fields.retain(|teammate, _| Some(teammate.as_str()) == editing);
    let wanted = asked(s).map(|(t, _)| t.id).or_else(|| editing.map(str::to_owned));
    if let Some(teammate) = wanted
        && !s.keys.names.contains_key(&teammate)
        && !busy(s)
    {
        change(s, teammate, None, Change::Read);
    }
    changed
}

fn description(l: &Look) -> rune::TextStyle {
    l.ty.body.lh(l.ty.body.size * type_::LEADING)
}

fn note(l: &Look, words: String) -> El {
    text(words).font(description(l)).color(l.c("text-muted")).pretty_lines()
}

fn problem(l: &Look, why: &str, key: String) -> El {
    text(why.to_owned()).font(description(l)).color(l.c("red-text")).pretty_lines()
        .key(key).role("alert").live_region(rune::LiveRegion::Assertive)
}

// shell.css:10821–10830,10846–10862,10606–10607. Both entries are one-line,
// 34px boxes in the mono face; their flex basis is not their minimum width.
fn input(l: &Look, edit: &TextEdit, key: String, label: String, placeholder: &str, disabled: bool) -> El {
    let style = l.ty.control.mono().lh(l.ty.control.size * type_::LEADING);
    text_input(edit, style)
        .key(key).single_line().label(label).disabled(disabled).focusable(!disabled)
        .placeholder(placeholder, rune::color::hex("#757575").unwrap())
        .grow(1.0).flex_basis(160.0).shrink().min_w(0.0)
        .h(34.0).px(11.0).py((34.0 - style.line_px()) * 0.5 - 1.0)
        .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).border_layout()
        .fill(l.c("bg-raised")).color(l.c("text-primary"))
        .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
        .focus_within_glow(3.0, l.c("focus-glow"))
}

fn entry(l: &Look, key: String) -> El {
    row().key(key).flex_wrap().w_full().max_w(520.0).gap(l.t.px("space-4")).center_y()
}

fn ask_words(l: &Look, name: &str, request: &KeyRequest, why: &str) -> El {
    let prefix = format!("{name} asks for a key: ");
    let span = rune::Span::new(prefix.len(), prefix.len() + request.name.len()).mono();
    rune::rich(format!("{prefix}{}{why}", request.name), vec![span])
        .key(format!("key-card-ask-{}", request.name))
        .font(description(l)).color(l.c("text-muted")).pretty_lines()
}

/// The same request may recur later, or in another thread for the same teammate.
fn current_turn(s: &State) -> Option<(Option<String>, usize)> {
    let (_, conversation) = selected_conversation(s)?;
    let at = s.ledger.as_ref().map_or(Some(conversation.turns.len()), |pane|
        pane.items.iter().rposition(|i| matches!(i, ledger::Item::Assistant { r#final: true, .. })))?;
    Some((conversation.conversation_id.clone(), at))
}

fn can_keep_request(s: &State, who: &str, request: &KeyRequest, turn: &(Option<String>, usize)) -> bool {
    !busy(s) && s.data.is_some() && current_turn(s).as_ref() == Some(turn)
        && !s.keys.names.get(who).is_some_and(|names| names.contains(&request.name))
        && asked(s).is_some_and(|(teammate, requests)| teammate.id == who
            && teammate.runtime.as_deref().is_some_and(teammate_keys::reaches)
            && requests.contains(request))
}

fn keep_request(s: &mut State, at: &(String, String), request: &KeyRequest, turn: &(Option<String>, usize)) {
    if s.keys.draft_scope != request_scope(s) || s.keys.draft_scope.is_none()
        || !can_keep_request(s, &at.0, request, turn) {
        return;
    }
    let Some(draft) = s.keys.drafts.get(at).filter(|edit| !edit.text.trim().is_empty()) else { return };
    let masked_input = draft.clone().secure();
    change(s, at.0.clone(), Some(Receipt::Request(at.1.clone())), Change::Keep(at.1.clone(), masked_input));
}

/// The card under the answer that asked (KeyCard.tsx:28–36; shell.css:10601–10616).
pub(super) fn card(s: &State, p: &Palette) -> Option<El> {
    let (teammate, requests) = asked(s)?;
    let turn = current_turn(s)?;
    let scope = request_scope(s);
    let l = Look::of(p);
    let name = teammate.name.clone();
    let ink = l.c("text-muted");
    // In Chromium an alert adds normal flow height in the same layout, not on a spring.
    let frame = row().key("key-card").role("group").label(format!("Keys {name} asked for")).instant_changes()
        .w_full().pl(2.0 + l.t.px("space-4")).gap(l.t.px("space-4")).items_start()
        .child(el().w(2.0).pin(Some(0.0), Some(0.0), None, Some(0.0)).fill(l.c("border-card")).key("key-card-rule"))
        .child(rune::icon(&crate::look::icons::SHIELD, 12.0).color(ink).key("key-card-shield"));
    let mut body = col().key("key-card-body").grow(1.0).shrink().min_w(0.0).gap(l.t.px("space-2"));
    if !teammate.runtime.as_deref().is_some_and(teammate_keys::reaches) {
        return Some(frame.child(body.child(note(&l, format!("{name} asked for a key, but Locust does not give keys to its agent yet, so it could not use one. Keys reach {KEYS_REACH_SAID} teammates for now: give {name} one of those in its settings to use a key.")))));
    }
    let kept = s.keys.names.get(&teammate.id);
    for request in requests {
        let why = if request.why.is_empty() { String::new() } else { format!(" — {}", request.why) };
        // .lc-keycard__row is a column even in the kept state (the icon precedes its anonymous text item).
        let line = col().w_full().items_start().gap(l.t.px("space-3")).key(format!("key-card-row-{}", request.name));
        if let Some(refused) = key_name_refusal(&request.name) {
            body = body.child(line.child(note(&l, format!("{name} asked for a key named {}{why}. {refused} Ask {name} for it under another name.", request.name))));
            continue;
        }
        if kept.is_some_and(|k| k.contains(&request.name)) {
            body = body.child(line.role("status").live_region(rune::LiveRegion::Polite)
                .child(rune::icon(&crate::look::icons::CHECK, 12.0).color(ink).key(format!("key-card-check-{}", request.name)))
                .child(note(&l, format!("{name} has {}. It can use it from its next turn; remove it any time in {name}\u{2019}s settings.", request.name)).key(format!("key-card-has-{}", request.name))));
            continue;
        }
        let at = (teammate.id.clone(), request.name.clone());
        let empty = TextEdit::default().secure();
        let draft = if scope.is_some() && s.keys.draft_scope == scope {
            s.keys.drafts.get(&at).unwrap_or(&empty)
        } else { &empty };
        let edit_scope = scope.clone();
        let filled = !draft.text.trim().is_empty();
        let disabled = busy(s);
        let (pick_at, clear_at, enter_at, keep_at) = (at.clone(), at.clone(), at.clone(), at.clone());
        let (enter_request, enter_turn, keep_turn) = (request.clone(), turn.clone(), turn.clone());
        let receipt = Receipt::Request(request.name.clone());
        let mut line = line.child(ask_words(&l, &name, &request, &why))
            .child(entry(&l, format!("key-card-entry-{}", request.name))
                .child(input(&l, draft, format!("key-card-value-{}", request.name), format!("The key {} for {name}", request.name), "Paste the key", disabled)
                    .secure()
                    .on_edit(move |s: &mut State| {
                        // An input queued for the departing request must not
                        // write into the card which replaced it.
                        if edit_scope.is_none() || request_scope(s) != edit_scope {
                            s.keys.discarded_edit = TextEdit::default().secure();
                            return &mut s.keys.discarded_edit;
                        }
                        sync_request_drafts(s);
                        s.keys.drafts.entry(pick_at.clone()).or_insert_with(|| TextEdit::default().secure())
                    })
                    .on_input_change(move |s: &mut State, _| clear_problem(s, &clear_at.0, &Receipt::Request(clear_at.1.clone())))
                    .on_submit(move |s: &mut State, _| keep_request(s, &enter_at, &enter_request, &enter_turn)))
                .child(controls::button(&l, &format!("Keep for {name}"), Tone::Neutral, !filled || disabled)
                    .border_layout().key(format!("key-card-keep-{}", request.name))
                    .on_press(move |s: &mut State| keep_request(s, &keep_at, &request, &keep_turn))))
            .child(note(&l, format!("Kept encrypted on this computer, for {name} alone. Its runs get it as {}, and Locust takes the value out of anything it records or shows.", at.1)));
        if let Some(why) = s.keys.problems.get(&(teammate.id.clone(), receipt)) {
            line = line.child(problem(&l, why, format!("key-card-problem-{}", at.1)));
        }
        body = body.child(line);
    }
    Some(frame.child(body))
}

fn editing(s: &State, teammate: &str) -> bool {
    s.people_panel.form_open && s.people_panel.editing.as_deref() == Some(teammate)
}

fn normalize_name(text: &str) -> String {
    // KeyCard.tsx:151 uses the non-u JS regexp: an astral scalar uses two underscores (two UTF-16 units).
    text.to_uppercase().encode_utf16().map(|unit| match unit {
        65..=90 | 48..=57 | 95 => char::from_u32(unit as u32).unwrap(),
        _ => '_',
    }).collect()
}

fn normalize_edit(edit: &mut TextEdit) {
    let normalized = normalize_name(&edit.text);
    if normalized != edit.text {
        let anchor = edit.text.get(..edit.anchor).map_or(normalized.len(), |before| normalize_name(before).len());
        let caret = edit.text.get(..edit.focus).map_or(normalized.len(), |before| normalize_name(before).len());
        edit.replace_text(normalized);
        edit.set_selection(anchor, caret);
    }
}

// .lc-ghostbutton in shell.css:11272–11288. The settings field only uses it for Remove.
fn remove_button(l: &Look, disabled: bool) -> El {
    let button = row().h(32.0).px(15.0).center_y()
        .radius(l.t.px("radius-control")).border(1.0, l.c("border-strong")).border_layout()
        .key("team-key-remove").role("button").label("Remove").disabled(disabled).focusable(!disabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text("Remove").font(l.ty.control).color(l.c("text-secondary")));
    if disabled { return button; }
    let ease = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    button.hover(l.c("hover-surface-strong")).hover_border(l.c("hover-border")).hover_motion(ease, ease)
}

fn field_draft<'a>(s: &'a mut State, id: &str) -> &'a mut (TextEdit, TextEdit) {
    s.keys.fields.entry(id.to_owned()).or_insert_with(|| (TextEdit::default(), TextEdit::default().secure()))
}

fn add_key(s: &mut State, id: &str) {
    if !editing(s, id) || busy(s) {
        return;
    }
    let Some((name, value)) = s.keys.fields.get(id) else { return };
    if name.text.is_empty() || value.text.trim().is_empty() {
        return;
    }
    let what = Change::Keep(name.text.clone(), value.clone().secure());
    change(s, id.to_owned(), Some(Receipt::Add), what);
}

fn remove_key(s: &mut State, id: &str, key: &str) {
    if editing(s, id) && !busy(s) && s.keys.names.get(id).is_some_and(|names| names.iter().any(|n| n == key)) {
        change(s, id.to_owned(), Some(Receipt::Remove), Change::Remove(key.to_owned()));
    }
}

/// Keys, in a teammate's edit form: its keys by name with Remove, and a new one added masked.
pub(super) fn field(s: &State, p: &Palette, teammate: &str, name: &str) -> El {
    let l = Look::of(p);
    let disabled = busy(s);
    // KeyCard.tsx:137–147; shell.css:10815–10819,25073–25076.
    let mut out = col().key("team-keys").instant_changes().w_full().mt(l.t.px("space-5")).gap(l.t.px("space-3"))
        .child(text("Keys").key("team-key-heading").font(rune::TextStyle { weight: 600.0, ..description(&l) }).color(l.c("text-secondary")));
    if let Some(kept) = s.keys.names.get(teammate).filter(|kept| !kept.is_empty()) {
        let mut list = col().w_full().gap(l.t.px("space-2")).key("team-key-list").role("list").label(format!("Keys for {name}"));
        for one in kept {
            let (id, key_name) = (teammate.to_owned(), one.clone());
            list = list.child(
                row().w_full().key(format!("team-key-kept-{one}")).role("listitem")
                    .px(l.t.px("space-3")).py(l.t.px("space-2")).gap(l.t.px("space-3")).center_y()
                    .radius(l.t.px("radius-control")).border(1.0, l.c("border-hairline")).border_layout().fill(l.c("bg-raised"))
                    .child(text(one.clone()).font(l.ty.control.mono().lh(l.ty.control.size * 1.5)).color(l.c("text-primary")).grow(1.0).shrink().min_w(0.0).wrap_anywhere())
                    .child(remove_button(&l, disabled).key(format!("team-key-remove-{one}"))
                        .on_press(move |s: &mut State| remove_key(s, &id, &key_name))),
            );
        }
        out = out.child(list);
    }
    let empty = (TextEdit::default(), TextEdit::default().secure());
    let (name_edit, value_edit) = s.keys.fields.get(teammate).unwrap_or(&empty);
    let filled = !name_edit.text.is_empty() && !value_edit.text.trim().is_empty();
    let (name_id, name_binding, value_id, value_binding, add_id) =
        (teammate.to_owned(), teammate.to_owned(), teammate.to_owned(), teammate.to_owned(), teammate.to_owned());
    out = out.child(entry(&l, "team-key-entry".into())
        .child(input(&l, name_edit, "team-key-name".into(), "The key’s name".into(), "STRIPE_KEY", disabled)
            .on_edit(move |s: &mut State| &mut field_draft(s, &name_binding).0)
            .on_input_change(move |s: &mut State, _| {
                normalize_edit(&mut field_draft(s, &name_id).0);
                clear_problem(s, &name_id, &Receipt::Add);
            }))
        .child(input(&l, value_edit, "team-key-value".into(), "The key".into(), "Paste the key", disabled)
            .secure().on_edit(move |s: &mut State| &mut field_draft(s, &value_binding).1)
            .on_input_change(move |s: &mut State, _| clear_problem(s, &value_id, &Receipt::Add)))
        .child(controls::button(&l, "Add", Tone::Neutral, !filled || disabled).border_layout().key("team-key-add")
            .on_press(move |s: &mut State| add_key(s, &add_id))));
    if let Some(why) = [Receipt::Add, Receipt::Remove].into_iter().find_map(|target| s.keys.problems.get(&(teammate.to_owned(), target))) {
        out = out.child(problem(&l, why, "team-key-problem".into()));
    }
    out.child(note(&l, format!("Kept encrypted on this computer, for {name} alone. Its runs get each as an environment variable of that name; its brief names them, and Locust takes their values out of anything it records or shows. Keys reach {KEYS_REACH_SAID} teammates for now.")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{ElementInfo, Env, FontSmoothing, Runtime};
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}, mpsc};
    use std::time::Duration;

    const MIRA: &str = "tm_mira";
    const REQUESTS: &str = "I need two keys.\n\n<locust-key name=\"STRIPE_KEY\">To make test charges</locust-key>\n<locust-key name=\"BILLING_TOKEN\">To read invoices</locust-key>\n";
    const SAMPLE: &str = "synthetic-a1:lower-case"; // Public fixture, never a credential.
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    struct Seal {
        attempts: Arc<AtomicUsize>,
        rejects: bool,
    }
    impl locust_core::own_models::SecretBox for Seal {
        fn available(&self) -> bool { true }
        fn seal(&self, text: &str) -> Result<String, String> {
            self.attempts.fetch_add(1, Ordering::Relaxed);
            assert!(text == SAMPLE, "the actual fake key arrived unchanged");
            assert!(!self.rejects, "fixture rejects the host call");
            Ok("only-an-opaque-fixture-handle".into())
        }
        fn open(&self, _: &str) -> Result<String, String> { Err("no opening needed".into()) }
    }

    fn fixture(rejects: bool) -> (Fixture, State, Arc<AtomicUsize>, mpsc::Receiver<()>) {
        let path = loop {
            let slot = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("key-card-95-{slot}-{}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => break path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("key fixture's directory: {error}"),
            }
        };
        let attempts = Arc::new(AtomicUsize::new(0));
        let (wake, done) = mpsc::sync_channel(1);
        let mut s = state();
        s.data = Some(store::Store::new(path.join("native"), path.join("electron")).unwrap());
        s.keys.test_secrets = Some(Arc::new(Seal { attempts: attempts.clone(), rejects }));
        s.keys_job.set_waker(Arc::new(move || { let _ = wake.try_send(()); }));
        (Fixture(path), s, attempts, done)
    }

    fn state() -> State {
        let mut s = State::default();
        s.teammates = vec![Teammate {
            id: MIRA.into(), name: "Mira".into(), role: "Code".into(), runtime: Some("claude".into()),
            model: None, account: None, busy: false, runs_in: "ask".into(), folder: None,
        }];
        s.selected = 0;
        s.conversations.entry(MIRA.into()).or_default().turns = vec![
            ("You".into(), "Read the test invoices".into()),
            ("Mira".into(), REQUESTS.into()),
        ];
        s.keys.names.insert(MIRA.into(), Vec::new());
        s.people_panel.form_open = true;
        s.people_panel.editing = Some(MIRA.into());
        s
    }

    fn conversation_view(s: &State, cx: &mut rune::Cx<State>) -> El {
        col().w_full().child(card(s, &Palette::new(cx.system_dark())).unwrap_or_else(col))
    }

    fn form_view(s: &State, cx: &mut rune::Cx<State>) -> El {
        col().w_full().child(field(s, &Palette::new(cx.system_dark()), MIRA, "Mira"))
    }

    fn window(s: State, width: f32, dark: bool, smooth: FontSmoothing,
        view: fn(&State, &mut rune::Cx<State>) -> El,
    ) -> Runtime<State> {
        let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smooth);
        let mut rt = Runtime::with_text(s, view, (width, 560.0), Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }

    fn part(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
    }

    fn exact(a: f32, b: f32) {
        assert!((a-b).abs() < 0.5, "expected {b} points, got {a}");
    }

    fn press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no press target {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }

    fn paste(rt: &mut Runtime<State>, key: &str, text: &str) {
        press(rt, key);
        rt.paste(text);
        rt.frame(0.016);
    }

    fn complete(rt: &mut Runtime<State>, done: &mpsc::Receiver<()>) {
        done.recv_timeout(Duration::from_secs(10)).expect("the key job must wake the UI");
        rt.update(|s, _| { assert!(poll(s)); });
        rt.frame(0.016);
    }

    fn themes(mut check: impl FnMut(bool, FontSmoothing)) {
        for dark in [true, false] {
            for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
                check(dark, smoothing);
            }
        }
    }

    #[test]
    fn the_key_card_uses_a_shield_and_a_full_height_left_rule_not_a_box() {
        // case: KeyCard.tsx:29–35 and shell.css:10601–10616,19031–19033 — the diagnostic line.
        themes(|dark, smooth| {
            let rt = window(state(), 720.0, dark, smooth, conversation_view);
            let l = Look::new(dark);
            let root = part(&rt, "key-card");
            let rule = part(&rt, "key-card-rule");
            let shield = part(&rt, "key-card-shield");
            assert_eq!(root.label.as_deref(), Some("Keys Mira asked for"));
            assert_eq!(root.role, "group");
            assert_eq!(root.fill, rune::Color::TRANSPARENT);
            assert_eq!(root.border_width, 0.0);
            assert_eq!(rule.fill, l.c("border-card"));
            exact(rule.rect[2], 2.0);
            exact(rule.rect[3], root.rect[3]);
            exact(shield.rect[0] - root.rect[0], 10.0);
            exact(shield.rect[2], 12.0);
            exact(part(&rt, "key-card-body").rect[0] - shield.rect[0], 20.0);
        });
    }

    #[test]
    fn it_offers_a_masked_box_and_keep_for_each_key_asked_for() {
        // apps/desktop/src/renderer/src/a-key-is-asked-for-on-a-card.test.tsx:14
        // case: offers a masked box and Keep for each key asked for
        // KeyCard.tsx:87–93; shell.css:10603–10607,10821–10862. CSS also pins the box and wrapping.
        themes(|dark, smooth| {
            let mut rt = window(state(), 720.0, dark, smooth, conversation_view);
            let l = Look::new(dark);
            let words = part(&rt, "key-card-ask-STRIPE_KEY");
            let entry = part(&rt, "key-card-entry-STRIPE_KEY");
            let input = part(&rt, "key-card-value-STRIPE_KEY");
            assert_eq!(words.text.as_deref(), Some("Mira asks for a key: STRIPE_KEY — To make test charges"));
            assert_eq!(words.text_color, Some(l.c("text-muted")));
            exact(words.rect[3], 13.0 * 1.55);
            assert_eq!(input.label.as_deref(), Some("The key STRIPE_KEY for Mira"));
            assert!(rt.element_is_secure(&input.path), "the actual field is secure before any paste");
            assert!(rt.elements().iter().any(|e| e.text.as_deref()
                .is_some_and(|t| t.starts_with("Kept encrypted on this computer, for Mira alone."))));
            exact(input.rect[3], 34.0);
            exact(input.radius, l.t.px("radius-button"));
            assert_eq!(input.border, l.c("border-card"));
            assert_eq!(input.fill, l.c("bg-raised"));
            assert_eq!(part(&rt, "key-card-keep-STRIPE_KEY").label.as_deref(), Some("Keep for Mira"));
            exact(entry.rect[2], 520.0);
            paste(&mut rt, "key-card-value-STRIPE_KEY", SAMPLE);
            assert!(part(&rt, "key-card-value-STRIPE_KEY").text.is_none(), "password never enters the element text");
            let narrow = window(state(), 238.0, dark, smooth, conversation_view);
            let value = part(&narrow, "key-card-value-STRIPE_KEY");
            let keep = part(&narrow, "key-card-keep-STRIPE_KEY");
            assert!(keep.rect[1] >= value.rect[1] + value.rect[3], "Keep wraps below its input: {:?} vs {:?}", keep.rect, value.rect);
        });
    }

    #[test]
    fn it_says_a_key_is_kept_refuses_a_reserved_name_and_explains_an_unsupported_agent() {
        // apps/desktop/src/renderer/src/a-key-is-asked-for-on-a-card.test.tsx:23
        // case: says a key is kept, refuses a name no key may take, and says when the agent cannot use one
        themes(|dark, smooth| {
            let mut s = state();
            s.conversations.get_mut(MIRA).unwrap().turns[1].1 += "<locust-key name=\"OPENAI_API_KEY\">not available</locust-key>";
            s.keys.names.get_mut(MIRA).unwrap().push("STRIPE_KEY".into());
            let mut rt = window(s, 680.0, dark, smooth, conversation_view);
            let kept = part(&rt, "key-card-row-STRIPE_KEY");
            assert_eq!(kept.role, "status");
            exact(part(&rt, "key-card-check-STRIPE_KEY").rect[2], 12.0);
            assert!(part(&rt, "key-card-has-STRIPE_KEY").text.unwrap().starts_with("Mira has STRIPE_KEY."));
            assert!(rt.find("key-card-value-STRIPE_KEY").is_none());
            assert!(rt.find("key-card-value-OPENAI_API_KEY").is_none());
            assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("an agent or this computer reads for itself"))));
            rt.update(|s, _| s.teammates[0].runtime = Some("codex".into()));
            rt.frame(0.0);
            assert!(rt.find("key-card-value-BILLING_TOKEN").is_none());
            assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t|
                t.contains("Locust does not give keys to its agent yet")
                    && t.contains("Keys reach Claude Code, Cursor and OpenCode teammates for now"))));
        });
    }

    #[test]
    fn two_key_requests_have_four_points_between_rows_and_six_inside() {
        // case: shell.css:10602–10607 — 4px between requests; 6px inside.
        themes(|dark, smooth| {
            let rt = window(state(), 720.0, dark, smooth, conversation_view);
            let first = part(&rt, "key-card-row-STRIPE_KEY").rect;
            let next = part(&rt, "key-card-row-BILLING_TOKEN").rect;
            let words = part(&rt, "key-card-ask-STRIPE_KEY").rect;
            let entry = part(&rt, "key-card-entry-STRIPE_KEY").rect;
            exact(next[1] - (first[1] + first[3]), 4.0);
            exact(entry[1] - (words[1] + words[3]), 6.0);
        });
    }

    #[test]
    fn it_lists_the_teammates_key_names_with_remove_and_adds_one_masked() {
        // apps/desktop/src/renderer/src/a-key-is-asked-for-on-a-card.test.tsx:36
        // case: lists a teammate’s keys by name in its settings, with Remove, and adds one masked
        // KeyCard.tsx:137–158; shell.css:10815–10819,11272–11287,25073–25076.
        themes(|dark, smooth| {
            let l = Look::new(dark);
            let mut s = state();
            s.keys.names.get_mut(MIRA).unwrap().extend(["STRIPE_KEY".into(), "WEBHOOK_URL".into()]);
            let rt = window(s, 680.0, dark, smooth, form_view);
            assert_eq!(part(&rt, "team-key-list").label.as_deref(), Some("Keys for Mira"));
            assert_eq!(part(&rt, "team-key-heading").text_color, Some(l.c("text-secondary")));
            exact(part(&rt, "team-key-heading").rect[3], 13.0 * 1.55);
            let first = part(&rt, "team-key-kept-STRIPE_KEY");
            let second = part(&rt, "team-key-kept-WEBHOOK_URL");
            let remove = part(&rt, "team-key-remove-STRIPE_KEY");
            assert_eq!(first.role, "listitem");
            assert_eq!(first.fill, l.c("bg-raised"));
            assert_eq!(first.border, l.c("border-hairline"));
            assert_eq!(remove.fill, rune::Color::TRANSPARENT);
            assert_eq!(remove.border, l.c("border-strong"));
            assert_eq!(remove.label.as_deref(), Some("Remove"));
            exact(remove.rect[3], 32.0);
            exact(second.rect[1] - (first.rect[1] + first.rect[3]), 4.0);
            let value = part(&rt, "team-key-value");
            assert_eq!(value.label.as_deref(), Some("The key"));
            assert!(rt.element_is_secure(&value.path));
            let remove_second = part(&rt, "team-key-remove-WEBHOOK_URL");
            assert_eq!(remove_second.label.as_deref(), Some("Remove"));
            assert_ne!(remove_second.path, remove.path);
            assert!(rt.elements().iter().any(|e| e.text.as_deref()
                .is_some_and(|t| t.ends_with("Keys reach Claude Code, Cursor and OpenCode teammates for now."))));
        });
    }

    #[test]
    fn a_real_keep_refusal_is_red_inside_its_own_request_and_keeps_no_key() {
        // case: KeyCard.tsx:75–94 — a rejected Keep shows only under its own request, red/alert.
        let (_fixture, s, attempts, done) = fixture(true);
        let mut rt = window(s, 720.0, true, FontSmoothing::Off, conversation_view);
        paste(&mut rt, "key-card-value-STRIPE_KEY", SAMPLE);
        press(&mut rt, "key-card-keep-STRIPE_KEY");
        assert_eq!(rt.state.keys.pending, Some(Receipt::Request("STRIPE_KEY".into())), "the pressed control dispatches its own key request");
        complete(&mut rt, &done);
        let problem = part(&rt, "key-card-problem-STRIPE_KEY");
        let row = part(&rt, "key-card-row-STRIPE_KEY");
        let next = part(&rt, "key-card-row-BILLING_TOKEN");
        assert_eq!(attempts.load(Ordering::Relaxed), 1, "only the pressed row reached the host");
        assert_eq!(problem.text.as_deref(), Some("The key could not be kept. Nothing changed."));
        assert_eq!(problem.role, "alert");
        assert_eq!(problem.text_color, Some(Look::new(true).c("red-text")));
        assert!(problem.rect[1] >= row.rect[1] && problem.rect[1] + problem.rect[3] < next.rect[1],
            "even the first alert frame must stay in its own row: alert {:?}, row {:?}, next {:?}", problem.rect, row.rect, next.rect);
        exact(row.rect[1] + row.rect[3], problem.rect[1] + problem.rect[3]);
        exact(next.rect[1] - (row.rect[1] + row.rect[3]), 4.0);
        assert!(rt.find("key-card-problem-BILLING_TOKEN").is_none());
        assert!(rt.state.keys.names[MIRA].is_empty());
        paste(&mut rt, "key-card-value-STRIPE_KEY", "x");
        assert!(rt.find("key-card-problem-STRIPE_KEY").is_none(), "an edit clears its own refusal");
    }

    #[test]
    fn add_normalizes_only_the_name_and_a_real_host_refusal_reads_like_electron() {
        // case: KeyCard.tsx:118–125,149–158 — name-normalization is not password-normalization; a rejected Add is an alert.
        let (_fixture, s, attempts, done) = fixture(true);
        let mut rt = window(s, 680.0, false, FontSmoothing::On, form_view);
        paste(&mut rt, "team-key-name", "sample-🧪ß");
        paste(&mut rt, "team-key-value", SAMPLE);
        assert_eq!(rt.state.keys.fields[MIRA].0.text, "SAMPLE___SS");
        assert!(part(&rt, "team-key-value").text.is_none());
        assert!(rt.state.keys.fields[MIRA].1.text == SAMPLE, "normalization cannot change the masked value");
        press(&mut rt, "team-key-add");
        assert_eq!(rt.state.keys.pending, Some(Receipt::Add), "the pressed control dispatches its own key request");
        complete(&mut rt, &done);
        let failure = part(&rt, "team-key-problem");
        assert_eq!(attempts.load(Ordering::Relaxed), 1, "the Add press reached the host");
        assert_eq!(failure.text.as_deref(), Some("The keys could not be changed. They are unchanged."));
        assert_eq!(failure.role, "alert");
        assert_eq!(failure.text_color, Some(Look::new(false).c("red-text")));
        assert!(rt.state.keys.names[MIRA].is_empty());
    }

    #[test]
    fn job253_an_unsubmitted_secret_does_not_arm_keep_in_another_request() {
        let (_fixture, s, attempts, _done) = fixture(false);
        let mut rt = window(s, 680.0, true, FontSmoothing::Off, conversation_view);
        paste(&mut rt, "key-card-value-STRIPE_KEY", SAMPLE);
        assert_eq!(attempts.load(Ordering::Relaxed), 0);
        // A different conversation with no key request unmounts the entire card.
        rt.update(|s, _| {
            let c = s.conversations.get_mut(MIRA).unwrap();
            c.conversation_id = Some("second-conversation".into());
            c.turns = vec![("You".into(), "A second job".into()), ("Mira".into(), "Ready".into())];
            poll(s);
        });
        rt.frame(0.016);
        assert!(rt.find("key-card-value-STRIPE_KEY").is_none());
        rt.update(|s, _| {
            let c = s.conversations.get_mut(MIRA).unwrap();
            c.turns.push(("You".into(), "Continue the second job".into()));
            c.turns.push(("Mira".into(), REQUESTS.into()));
            poll(s);
        });
        rt.frame(0.016);
        // A click on an empty new request must not hand the other conversation's
        // unsaved secret to the key store.
        press(&mut rt, "key-card-keep-STRIPE_KEY");
        assert!(rt.state.keys.pending.is_none(), "a new request submitted an older request's secret");
        assert_eq!(attempts.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_stale_keep_cannot_save_a_key_already_recorded_after_pointer_down() {
        // case: KeyCard.tsx:57–63,75–92 — a kept request no longer has a working Keep press.
        let (_fixture, s, attempts, _done) = fixture(false);
        let mut rt = window(s, 680.0, true, FontSmoothing::Off, conversation_view);
        paste(&mut rt, "key-card-value-STRIPE_KEY", SAMPLE);
        let at = rt.find("key-card-keep-STRIPE_KEY").unwrap();
        rt.pointer_down(at.0, at.1);
        rt.update(|s, _| s.keys.names.get_mut(MIRA).unwrap().push("STRIPE_KEY".into()));
        rt.pointer_up(at.0, at.1);
        rt.frame(0.016);
        assert!(!busy(&rt.state), "the stale Keep press must not start a write");
        assert_eq!(attempts.load(Ordering::Relaxed), 0);
        assert!(rt.find("key-card-has-STRIPE_KEY").is_some());
    }

    #[test]
    fn remove_from_the_saved_list_uses_the_real_store_and_keeps_other_rows() {
        // case: KeyCard.tsx:140–145 — Remove acts on this saved key only.
        let (_fixture, mut s, _attempts, done) = fixture(false);
        let keys = store(&s).unwrap();
        keys.set(MIRA, "STRIPE_KEY", SAMPLE).unwrap();
        s.keys.names.insert(MIRA.into(), keys.set(MIRA, "WEBHOOK_URL", SAMPLE).unwrap());
        let mut rt = window(s, 680.0, true, FontSmoothing::Off, form_view);
        press(&mut rt, "team-key-remove-STRIPE_KEY");
        assert_eq!(rt.state.keys.pending, Some(Receipt::Remove), "the real Remove calls the store");
        complete(&mut rt, &done);
        assert_eq!(keys.names(MIRA), ["WEBHOOK_URL"]);
        assert!(rt.find("team-key-remove-WEBHOOK_URL").is_some());
        assert!(rt.find("team-key-remove-STRIPE_KEY").is_none());
    }

    #[test]
    fn typing_a_key_name_clears_a_refused_remove_too() {
        // case: KeyCard.tsx:111,121–124,151 — the field keeps one problem for Add and Remove, and an edit clears it.
        let mut s = state();
        s.keys.names.get_mut(MIRA).unwrap().push("STRIPE_KEY".into());
        s.keys.problems.insert((MIRA.into(), Receipt::Remove), FIELD_REJECTED.into());
        let mut rt = window(s, 680.0, true, FontSmoothing::Off, form_view);
        assert_eq!(part(&rt, "team-key-problem").text.as_deref(), Some(FIELD_REJECTED), "the refused Remove is said under the field");
        paste(&mut rt, "team-key-name", "X");
        assert!(rt.find("team-key-problem").is_none(), "typing a name clears the Remove's refusal as well as an Add's");
    }

    #[test]
    fn remove_hover_settles_and_requests_no_more_frames() {
        // case: shell.css:11272–11288 — the ghost button animates background only and sits still at rest.
        themes(|dark, smooth| {
            let mut s = state();
            s.keys.names.get_mut(MIRA).unwrap().push("STRIPE_KEY".into());
            let mut rt = window(s, 680.0, dark, smooth, form_view);
            let key = "team-key-remove-STRIPE_KEY";
            let at = rt.find(key).unwrap();
            assert_eq!(part(&rt, key).hover, 0.0);
            rt.pointer_move(at.0, at.1);
            rt.frame(0.0);
            rt.frame(f64::from(crate::look::motion::CONTROL_HOVER_SECONDS) / 2.0);
            let midway = part(&rt, key).hover;
            assert!(midway > 0.0 && midway < 1.0, "expected a real intermediate hover, got {midway}");
            for _ in 0..20 { rt.frame(0.02); }
            assert_eq!(part(&rt, key).hover, 1.0);
            assert!(!rt.frame(0.02), "finished hover asks for no frames");
            rt.pointer_move(2.0, 558.0);
            for _ in 0..20 { rt.frame(0.02); }
            assert_eq!(part(&rt, key).hover, 0.0);
            assert!(!rt.frame(0.02), "settled removal button asks for no frames");
        });
    }
}
