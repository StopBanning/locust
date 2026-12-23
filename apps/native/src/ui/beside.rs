//! Beside conversation panel — port of `BesideConversation.tsx`.

use super::*;

/// Words copied from Electron `BesideConversation.tsx`.
pub const BESIDE_OPEN_HERE: &str = "Open it here";
/// Electron `title` on the open-here control (its tooltip, BesideConversation.tsx:70).
pub const BESIDE_OPEN_HERE_TITLE: &str = "Open it here, to answer it";
pub const BESIDE_CLOSE: &str = "Close";
pub const BESIDE_FALLBACK_NAME: &str = "Conversation";

pub fn beside_aria_label(title: &str) -> String {
    format!("Beside: {title}")
}

/// Whether the conversation beside is drawn (App.tsx `besideRun`): the file panel holds one thing, and an open file wins
/// it; and the conversation already in the middle is never drawn a second time, whichever of its turns is open there.
pub(super) fn beside_shown(s: &State) -> bool {
    let Some(beside) = s.beside.as_ref() else { return false };
    if s.file_view.is_some() {
        return false;
    }
    let middle = selected_conversation(s)
        .and_then(|(_, c)| c.conversation_id.clone())
        .or_else(|| s.ledger.as_ref().map(|p| p.snapshot.tip.clone()));
    let Some(middle) = middle else { return true };
    let members: Vec<String> = sidebar::recent_as_missions(s)
        .into_iter()
        .find(|m| m.mission_id == beside.mission_id || m.member_ids.contains(&beside.mission_id))
        .map(|m| m.member_ids)
        .unwrap_or_default();
    middle != beside.mission_id && !members.contains(&middle)
}

/// The phases a run is still going in (BesideConversation.tsx:41 `GOING`, App's LiveRunPhase): the face works while
/// the conversation's row is in one of them.
const GOING: [&str; 3] = ["starting", "running", "cancelling"];

pub(super) fn beside_panel(s: &State, p: &Palette) -> Option<El> {
    if !beside_shown(s) {
        return None;
    }
    let beside = s.beside.as_ref()?;
    let l = crate::look::controls::Look::of(p);
    // App.tsx:11350 passes a looked-up teammate, not the run’s stored label.
    let owner = beside.owner_name.as_ref().and_then(|n| s.teammates.iter().find(|t| &t.name == n));
    let name = owner.map_or_else(|| BESIDE_FALLBACK_NAME.into(), |t| t.name.clone());
    let title = beside.title.clone();
    let aria = beside_aria_label(&title);

    // `.lc-viewer__head` (shell.css:21152 at 3f8b2e0b2; BesideConversation.tsx:63-76): the owner's face at
    // `BOT_SIZE.besideHead` (botSizes.ts:53), working while the run goes; who over what (`.lc-beside__who`, 20917: a
    // column 1 apart), the name as `.lc-viewer__name` and the title as `.lc-beside__title` (20924: 11.5 in the window's
    // face, muted, one line cut short); a spacer; then the maximize and × icon buttons.
    let mut head = crate::browser_panel::viewer_head(&l, "beside-head");
    if let Some(owner) = owner {
        let running = s.recent.iter().any(|r| r.id == beside.mission_id && GOING.contains(&r.state.as_str()));
        let activity = if running { locust_core::bot_rig::FaceActivity::Working } else { locust_core::bot_rig::FaceActivity::Idle };
        head = head.child(
            el().key("beside-face").child(crate::look::faces::bot_face(
                s,
                &format!("beside-{}", owner.id),
                &owner.id,
                locust_core::bot_spec::bot_size::BESIDE_HEAD,
                crate::look::faces::BotFaceOpts { activity, ..Default::default() },
                &l,
            )),
        );
    }
    let caption = l.t.px("text-mono-caption");
    head = head
        .child(
            col()
                .key("beside-who")
                .min_w(0.0)
                .shrink()
                .gap(1.0)
                .child(crate::browser_panel::viewer_name(&l, name).key("beside-name"))
                .child(
                    text(title.clone())
                        .key("beside-title")
                        .font(rune::TextStyle { size: caption, ..type_::BODY }.lh(caption * type_::LEADING))
                        .color(l.c("text-muted"))
                        .truncate(),
                ),
        )
        .child(rune::spacer())
        .child(
            crate::browser_panel::viewer_action(&l, &crate::look::icons::MAXIMIZE, "beside-open-here", BESIDE_OPEN_HERE, BESIDE_OPEN_HERE_TITLE, false)
                .on_press_tx(|s: &mut State, tx| open_beside_here(s, tx)),
        )
        .child(
            crate::browser_panel::viewer_action(&l, &crate::look::icons::CLOSE, "beside-close", BESIDE_CLOSE, BESIDE_CLOSE, false)
                .on_press(|s: &mut State| s.beside = None),
        );

    // `.lc-viewer.lc-beside` (shell.css:20883-20903, 20913): the viewer's width, a hairline on its left, on
    // `--lc-bg-chrome`. The accessible name is the `aria-label` alone, never a drawn line (BesideConversation.tsx:62).
    Some(
        crate::browser_panel::viewer_pane(&l, s.layout_compact.get())
            .key("beside-panel")
            .role("complementary")
            .label(aria)
            .child(head)
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    // As the middle's thread: opened at its newest words, and it follows them while it is left there.
                    .scroll(ScrollSpec {
                        stick_bottom: true,
                    })
                    .child(beside_thread(s, beside, owner, p)),
            ),
    )
}

/// The conversation itself, as far as it has come (BesideConversation.tsx:77-103 draws the same `Thread` as the middle):
/// what was asked, the teammate's replies as formatted text under its face, each run of steps as its one line, and what
/// it is doing now. It is read only: a request, a question or a file is opened in the middle, so nothing here is given
/// the middle conversation's folder or its controls.
fn beside_thread(s: &State, beside: &BesideState, owner: Option<&Teammate>, p: &Palette) -> El {
    use locust_core::steps_fold::{Piece, thread_pieces};
    let l = crate::look::controls::Look::of(p);
    let scope = format!("beside/{}", beside.mission_id);
    let items = beside.items.as_slice();
    // `.lc-beside__thread .lc-thread` (shell.css:21086): 16 above and below, 12 at the right. The left is the narrow
    // middle's own margin, so the face that hangs beside the words is whole.
    let mut thread = col().key("beside-thread").w_full().gap(crate::messages::COLUMN_GAP)
        .pt(l.t.px("space-6")).pb(l.t.px("space-6")).pr(l.t.px("space-5")).pl(l.t.px("space-7"));
    let budget = beside.earlier_rows.unwrap_or(locust_core::thread_view::EARLIER_ROWS_SHOWN);
    let (first, hidden) = locust_core::thread_view::newest_turn_window(items, budget);
    if hidden > 0 {
        thread = thread.child(
            text(format!("Show {hidden} earlier turn{}", if hidden == 1 { "" } else { "s" }))
                .key("beside-earlier").font(type_::LABEL).color(p.secondary).role("button")
                .on_press(move |s: &mut State| if let Some(beside) = s.beside.as_mut() {
                    beside.earlier_rows = Some(budget.saturating_add(locust_core::thread_view::EARLIER_ROWS_SHOWN));
                }),
        );
    }
    let said = |i: usize| matches!(&items[i], ledger::Item::Assistant { text, .. } if !locust_core::protocol_tags::shown_text_shared(text).is_empty());
    let face = |index: usize| {
        let owner = owner.filter(|_| !locust_core::speech_runs::continues_speech(items, index, said))?;
        // One slot for every reply of this owner here, apart from the middle's.
        Some(crate::look::faces::worn_face(s, &format!("beside-said-{}", owner.id), &owner.id, "", s.looks.get(&owner.id), 24.0, &l)
            .key(format!("beside-said-face-{index}")))
    };
    let mut asked = hidden;
    for piece in thread_pieces(items, beside.running) {
        let (index, item) = match piece {
            Piece::Item(at) => (at, &items[at]),
            Piece::Steps { run, group } => {
                if run >= first {
                    let steps: Vec<ledger::Item> = group.items.iter().map(|&at| items[at].clone()).collect();
                    thread = thread.child(crate::messages::agentline(None, crate::activity_drawers::steps_said(&steps, &scope, p)));
                }
                continue;
            }
        };
        if index < first {
            continue;
        }
        let drawn = match item {
            ledger::Item::User(words) => {
                let meta = crate::messages::person_turn_at(&beside.metas, asked).and_then(|at| beside.metas.get(at));
                asked += 1;
                if meta.is_some_and(|m| locust_core::conversation_turns::turn_line(m).is_none()) {
                    continue;
                }
                let kind = meta.and_then(|m| m.started_by_kind.as_deref());
                let words = if kind.is_none() { locust_core::conversation_turns::tagged_words(words) } else { words };
                let (words, _) = locust_core::attachments::split_attachments(words);
                let (words, _) = locust_core::diff_notes::split_diff_notes(&words);
                if words.trim().is_empty() {
                    continue;
                }
                let size = locust_core::workspace_settings::ask_sizes(&s.settings_panel.settings.reply_size).said;
                row().w_full().justify_end().child(row().w_frac(crate::messages::BUBBLE_MAX).justify_end().child(
                    pull_request_chip::linked_words(&words, type_::said(size), p)
                        .key(format!("beside-asked-{index}")).py(12.0).px(16.0)
                        .radius(crate::look::shape::MESSAGES_MESSAGE_COLUMN_CORNER).fill(p.your_bubble),
                ))
            }
            ledger::Item::SaidMidTurn { text: said, from, app } => crate::messages::said_mid_turn(said, from, app.as_deref(), s, p),
            ledger::Item::Assistant { text: body, r#final, .. } => {
                let shown = locust_core::protocol_tags::shown_text_shared(body);
                if shown.trim().is_empty() {
                    continue;
                }
                let live = locust_core::thread_view::streaming(*r#final, beside.running);
                crate::messages::agentline(face(index), reply_words(s, &shown, live, p).key(format!("beside-reply-{index}")))
            }
            ledger::Item::Plan { steps, .. } => match crate::activity_drawers::plan_answer(steps, &scope, p) {
                Some(list) => crate::messages::agentline(None, list),
                None => continue,
            },
            ledger::Item::Handoff { from, to } => match handoff_divider::view(Some(from), to, p) {
                Some(line) => line,
                None => continue,
            },
            ledger::Item::Note { level, text: body } if !level.is_empty() => crate::failed_turn_cards::diagnostic(level, body, p),
            ledger::Item::Note { text: body, .. } | ledger::Item::Limit { text: body, .. } => crate::messages::thread_note(body, p),
            _ => continue,
        };
        thread = thread.child(drawn);
    }
    if let Some(live) = beside.live.as_ref().filter(|_| beside.running) {
        let doing = live.action.clone().unwrap_or_else(|| locust_core::thread_view::sweep_text(&live.label));
        thread = thread.child(crate::messages::agentline(None,
            text(doing).key("beside-live").font(type_::BODY).color(l.c("text-muted")).truncate().min_w(0.0)));
    }
    let problem = beside.problem.as_deref().filter(|error| !locust_core::thread_view::error_already_shown(items, error));
    thread.children(problem.map(|error| {
        text(error.to_owned()).key("beside-problem").font(l.ty.body).color(l.c("red-text")).role("alert").wrap_anywhere()
    }))
}

/// A reply's words, drawn as the thread draws them. A file it names is shown and not pressed: the press would look for
/// it in the middle conversation's folder (`column_answer` in compare_view.rs keeps the same rule).
fn reply_words(s: &State, shown: &str, live: bool, p: &Palette) -> El {
    let (dark, secondary) = (p.dark, p.secondary);
    let style = crate::reply_actions::reply_style(p, &s.settings_panel.settings.reply_size);
    col().w_full().min_w(0.0).child(
        rune_kit::Markdown::new(shown)
            .prose_lines().prose_paragraph_gaps()
            .streaming(live).selectable(true)
            .passive_links(move |url, base| crate::reply_actions::file_label(url, base, secondary))
            .on_link(|s: &mut State, url| {
                if url.starts_with("https://") || url.starts_with("http://") {
                    crate::published_cards::open_web_link(s, url);
                }
            })
            .link_help(crate::markdown_prep::link_host)
            .link_note(crate::markdown_prep::link_host_note)
            .link_style(move |url| crate::markdown_prep::reply_link_look(url, dark))
            .highlight(move |language, code| crate::reply_actions::highlight_reply_code(live, language, code))
            .omit_unavailable_images().render(&style),
    )
}

/// How often a conversation still going is read again: the middle's own pace (main.rs, `pane.due`).
const READ_AGAIN: f64 = 0.25;
const COULD_NOT_READ: &str = "Local conversation could not be read.";

/// One read of the conversation beside, off the window's thread; its reader comes back with it.
pub(super) type BesideAnswer = Result<Box<(ledger::Session, ledger::Snapshot)>, Box<ledger::Session>>;

/// Follow the conversation beside, as the middle follows its own: read at once when it opens, four times a second while
/// it goes, and a second after its record changes on disk once it has stopped. Nothing is read while it is not drawn,
/// and a finished one asks for no wake of its own.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(answer) = s.beside_job.take()
        && let Some(beside) = s.beside.as_mut()
    {
        let (session, snapshot) = match answer {
            Ok(read) => { let (session, snapshot) = *read; (session, Some(snapshot)) }
            Err(session) => (*session, None),
        };
        // The answer of a panel closed since, or opened on another conversation, is dropped with its reader.
        if session.anchor() == beside.mission_id {
            changed = true;
            beside.reader = Some(session);
            match snapshot {
                Some(snapshot) => {
                    beside.problem = match &snapshot.run_end {
                        Some(ledger::RunEnd::Failed { message, .. }) if !message.is_empty() => Some(locust_core::secrets::redact_secrets(message)),
                        _ => None,
                    };
                    beside.items = snapshot.items;
                    beside.metas = snapshot.turn_metas;
                    beside.live = snapshot.live;
                    beside.running = snapshot.running;
                    (beside.read, beside.wait) = (true, READ_AGAIN);
                }
                None => {
                    beside.problem = Some(COULD_NOT_READ.into());
                    // Read again after 2 s, 4 s, 8 s, up to 30 s.
                    (beside.read, beside.wait) = (false, (beside.wait * 2.0).clamp(2.0, 30.0));
                }
            }
            beside.due = now + beside.wait;
            beside.disk_check_at = now + 1.0;
        }
    }
    if !beside_shown(s) {
        return changed;
    }
    let State { beside: Some(beside), beside_job, recent, .. } = s else { return changed };
    let Some(reader) = beside.reader.as_ref() else { return changed };
    let going = beside.running || recent.iter().any(|r| r.id == beside.mission_id && GOING.contains(&r.state.as_str()));
    if beside.read && !going {
        if now < beside.disk_check_at {
            return changed;
        }
        beside.disk_check_at = now + 1.0;
        if !reader.changed_on_disk() {
            return changed;
        }
        beside.due = now;
    }
    if now < beside.due {
        tx.wake_after(std::time::Duration::from_secs_f64(beside.due - now));
        return changed;
    }
    if let Some(mut reader) = beside.reader.take() {
        beside_job.request((), move |()| match reader.poll() {
            Ok(snapshot) => Ok(Box::new((reader, snapshot))),
            Err(_) => Err(Box::new(reader)),
        });
    }
    changed
}

pub(super) fn open_beside_here(s: &mut State, tx: &mut Tx) {
    let Some(beside) = s.beside.take() else {
        return;
    };
    if let Some(item) = s.recent.iter().find(|r| r.id == beside.mission_id).cloned() {
        open_recent(s, item, tx);
    }
}

#[derive(Default)]
pub struct BesideState {
    pub mission_id: String,
    pub title: String,
    pub owner_name: Option<String>,
    /// The conversation as it was last read.
    pub items: Vec<ledger::Item>,
    pub metas: Vec<ledger::Metadata>,
    pub live: Option<locust_core::thread_view::LiveLine>,
    pub running: bool,
    /// Why its last turn failed, or why it could not be read.
    pub problem: Option<String>,
    /// How many rows of earlier turns were asked for, past the newest ones.
    pub earlier_rows: Option<usize>,
    /// Its reader, away while a read of it is under way.
    pub reader: Option<ledger::Session>,
    pub(super) read: bool,
    pub(super) due: f64,
    pub(super) wait: f64,
    pub(super) disk_check_at: f64,
}

/// Never draw the conversation already in the middle a second time (Electron App.tsx).
pub fn beside_allowed(middle_mission_id: Option<&str>, beside_mission_id: &str) -> bool {
    middle_mission_id != Some(beside_mission_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    // a-conversation-opens-beside-another.test.tsx (words + guards)
    #[test]
    fn a_conversation_opens_beside_another_words() {
        assert_eq!(
            beside_aria_label("Count from 1 to 150."),
            "Beside: Count from 1 to 150."
        );
        assert_eq!(BESIDE_OPEN_HERE, "Open it here");
        assert_eq!(BESIDE_OPEN_HERE_TITLE, "Open it here, to answer it");
        assert_eq!(BESIDE_CLOSE, "Close");
        assert_eq!(BESIDE_FALLBACK_NAME, "Conversation");
        assert!(!beside_allowed(Some("mission_sable"), "mission_sable"));
        assert!(beside_allowed(Some("other"), "mission_sable"));
        assert!(beside_allowed(None, "mission_sable"));
    }
}

#[cfg(test)]
#[path = "beside_drawn_tests.rs"]
mod beside_drawn_tests;

#[cfg(test)]
#[path = "beside_port_tests.rs"]
mod beside_port_tests;

#[cfg(test)]
#[path = "beside_live_tests.rs"]
mod beside_live_tests;
