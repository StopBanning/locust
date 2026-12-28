//! Suggested tasks under a reply (`NextSteps.tsx`).
//! Drawn only once the message is finished, with Put away (×), Do it here, Start and Start all.

use super::*;
use locust_core::protocol_tags::{self, NextStep};

/// The card's words inherit the reply's `--lc-text-body` (tokens.css, 13.5) on `--lc-leading-prose` (1.55): the count,
/// the title and the ×. Only the buttons set their own size (`.lc-button`'s `--lc-text-description`).
/// That is `type_::REPLY_LIST`: the body's `--lc-text-body` on `--lc-leading-prose`, as a reply's list items keep it.
const WORDS: rune::TextStyle = type_::REPLY_LIST;
/// The brief under a suggested task's title: the inherited 13.5 on Electron's 1.45 lines (`.lc-nextstep__brief`).
const BRIEF: rune::TextStyle = WORDS.lh(type_::REPLY_BASE_PX * 1.45).prose();
/// Lines of it shown before "…" (`-webkit-line-clamp: 2`).
const BRIEF_LINES: usize = 2;
/// `.lc-nextstep__title { font-weight: 500 }` (shell.css:7001) on the body's type.
const TITLE: rune::TextStyle = rune::TextStyle { weight: 500.0, ..WORDS }.prose();
/// `.lc-nextsteps { max-width: 560px; margin-top: 10px }` (shell.css:6961).
const BOX_MAX_W: f32 = 560.0;
const BOX_MARGIN_TOP: f32 = 10.0;
/// `.lc-nextsteps__head { padding: 9px 14px }` (shell.css:6972).
const HEAD_PAD_Y: f32 = 9.0;
const HEAD_PAD_X: f32 = 14.0;
/// `.lc-nextstep { gap: 8px 10px; padding: 11px 14px 12px }` (shell.css:6984).
const GRID_ROW_GAP: f32 = 8.0;
const GRID_COL_GAP: f32 = 10.0;
const TASK_PAD_TOP: f32 = 11.0;
const TASK_PAD_X: f32 = 14.0;
const TASK_PAD_BOTTOM: f32 = 12.0;
/// `.lc-nextstep__words { gap: 3px }` (shell.css:6995).
const WORDS_GAP: f32 = 3.0;
/// `.lc-iconbutton { width: 28px; height: 28px }` (shell.css:17683-17688 at 3f8b2e0b2).
const AWAY_SIZE: f32 = 28.0;
/// `.lc-nextstep__actions { gap: 6px }` (shell.css:7019).
const ACTIONS_GAP: f32 = 6.0;

fn gone_key(scope: &str, step: &NextStep) -> String {
    format!("{scope}::{}", step.title)
}

/// The card cannot use a different send path to bypass a refusal or queue itself behind a running turn.
fn may_start(s: &State) -> bool {
    !turn_running(s)
        && !s.sending.is_pending()
        && !s.next_steps_starting
        && s.pending_approvals.is_empty()
        && s.own_commands.ask.is_none()
        && !s.terminal.catchup.is_pending()
        && !s.demo
        && !s.team.is_pending()
        && s.ledger.as_ref().is_none_or(|pane| !pane.loading)
        && s.route_can_run
        && !s.nothing_installed
        && !native_blocked(s)
        && composer_wiring::selected_ready_now(s)
        && s.compare.composer_mode == compare_view::CompareComposerMode::Direct
        && selected_conversation(s).is_some()
}

/// Use the same scope the thread assigned the card, and re-read its current suggestions at the press.
fn current_card(s: &State, scope: &str) -> Option<Vec<NextStep>> {
    let pane = s.ledger.as_ref()?;
    let conversation = pane.conversation.conversation_id.as_deref().unwrap_or("preview");
    pane.items.iter().enumerate().find_map(|(index, item)| match item {
        ledger::Item::Assistant { item_id, text, .. } if scope == format!("{conversation}-{index}-{item_id}") => {
            Some(protocol_tags::parse_next_steps(text).into_iter()
                .filter(|step| !s.next_steps_gone.contains(&gone_key(scope, step))).collect())
        }
        _ => None,
    })
}

/// Send a suggested task by the message box's road, leaving what the person has in the box. Its card goes once the task
/// has, as a turn, a background turn or a cloud task alike.
fn send_task(s: &mut State, tx: &mut Tx, step: &NextStep, gone: &str) {
    match send_beside_the_box(s, tx, protocol_tags::next_step_prompt(step)) {
        None => { s.next_steps_gone.insert(gone.to_owned()); }
        // Held or refused: it waits in an empty box, where a folder question's Start here finds it.
        Some(words) if s.draft.text.is_empty() && s.attached.is_empty() => s.draft.replace_text(words),
        Some(_) => {}
    }
}

fn can_start_all(s: &State) -> bool {
    s.engine == Some(Kind::Native)
        && page_shown(s) == pages::Page::Conversation
        && may_start(s)
        && s.opening_teammate.is_none()
        && s.folder_question.is_none()
}

pub(super) struct StartAllAnswer {
    scope: String,
    owner: Teammate,
    accepted: Vec<(String, String, engine::Started)>,
    refused: Vec<String>,
}

type StartOne = Box<dyn FnMut(native::Send, native::Origin) -> Result<engine::Started, String> + Send>;

#[cfg(test)]
thread_local! {
    static START_ONE: std::cell::RefCell<Option<StartOne>> = const { std::cell::RefCell::new(None) };
}

fn start_one() -> StartOne {
    #[cfg(test)]
    if let Some(start) = START_ONE.with(|slot| slot.borrow_mut().take()) {
        return start;
    }
    Box::new(|job, origin| locust_core::engine_api::api().send(job, origin))
}

fn start_all(s: &mut State, scope: &str, drawn: &[NextStep]) {
    if !can_start_all(s) || current_card(s, scope).as_deref() != Some(drawn) || drawn.len() < 2 {
        return;
    }
    let Some((header, _)) = selected_conversation(s) else { return; };
    let Some(owner) = s.teammates.iter().find(|teammate| teammate.id == header.id).cloned() else {
        // App.tsx:10649–10653: a turn without a teammate becomes a fresh draft, not an automatic send.
        if let Some(last) = drawn.last() {
            // Only that one reaches the box, so the others stay on their cards.
            s.next_steps_gone.insert(gone_key(scope, last));
            fresh_conversation(s);
            let words = composer::Drafts::restored_text(&protocol_tags::next_step_prompt(last), &s.draft.text);
            s.draft.replace_text(words);
        }
        return;
    };
    if folder_confirmation::needs_fresh_answer(s, owner.folder.as_deref()) {
        // Do not start this batch around the first-send folder question. An individual Start can ask it.
        s.composer_note = Some("Send one message in this folder first, then start them all.".into());
        return;
    }
    let scope = scope.to_owned();
    let steps = drawn.to_vec();
    let mut start = start_one();
    s.next_steps_starting = true;
    s.next_steps_job.request((scope, steps, owner), move |(scope, steps, owner)| {
        let mut answer = StartAllAnswer { scope, owner, accepted: Vec::new(), refused: Vec::new() };
        for step in steps {
            let prompt = protocol_tags::next_step_prompt(&step);
            let job = native::Send {
                teammate: answer.owner.clone(),
                conversation: None,
                prompt: prompt.clone(),
                // A new conversation uses the owner's route, never the source conversation's one-turn pick.
                model: None,
                effort: None,
            };
            match start(job, native::Origin::default()) {
                Ok(started) => answer.accepted.push((gone_key(&answer.scope, &step), prompt, started)),
                Err(why) => answer.refused.push(why),
            }
        }
        answer
    });
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let Some(answer) = s.next_steps_job.take() else { return false; };
    s.next_steps_starting = false;
    let still_here = can_start_all(s)
        && current_card(s, &answer.scope).is_some()
        && selected_conversation(s).is_some_and(|(t, _)| t.id == answer.owner.id);
    for (key, _, _) in &answer.accepted {
        s.next_steps_gone.insert(key.clone());
    }
    if !answer.accepted.is_empty() {
        refresh_recent(s);
    }
    if still_here {
        if let Some((_, prompt, started)) = answer.accepted.into_iter().last() {
            select_teammate(s, &answer.owner.id, tx);
            begin_ledger(s, started.conversation_id, prompt, answer.owner, None, tx);
            sync_draft_key(s);
            tx.scroll_to_bottom("messages");
        }
        if let Some(why) = answer.refused.first() {
            s.composer_note = Some(why.clone());
        }
    }
    true
}

pub(super) fn view(
    s: &State,
    steps: &[NextStep],
    scope: &str,
    can_here: bool,
    p: &Palette,
) -> Option<El> {
    let shown: Vec<&NextStep> = steps
        .iter()
        .filter(|step| !s.next_steps_gone.contains(&gone_key(scope, step)))
        .collect();
    if shown.is_empty() {
        return None;
    }

    let l = crate::look::controls::Look::of(p);
    // Match `Start all` below (`s.demo || can_start_all(s)`): the demo/picture scene renders enabled buttons at full
    // opacity as Electron does, while `on_press_tx` still guards clicks with `may_start(s)`.
    let disabled = !s.demo && !may_start(s);
    let count_label = if shown.len() == 1 {
        "1 suggested task".to_owned()
    } else {
        format!("{} suggested tasks", shown.len())
    };

    // `.lc-nextsteps__head` (shell.css:6972): the count, a 9/14 padding and a card line under it.
    let mut head = row()
        .w_full()
        .center_y()
        .justify_between()
        .px(HEAD_PAD_X)
        .py(HEAD_PAD_Y)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-card"))
        .border_layout()
        .child(
            // Electron: `.lc-nextsteps__count { color: var(--lc-text-secondary) }`, plain sans at the body's size.
            text(count_label).font(WORDS).color(l.c("text-secondary")),
        );
    // NextSteps.tsx:30–40: show the link only when more than one visible suggestion can be started.
    // shell.css:4029–4037: inherited type, lime underline, no padding, border or fill.
    if shown.len() > 1 && (s.demo || can_start_all(s)) {
        let scope = scope.to_owned();
        let drawn = shown.iter().map(|step| (**step).clone()).collect::<Vec<_>>();
        let ink = l.c("lime");
        head = head.child(
            text("Start all").key("next-steps-start-all").font(WORDS).color(ink)
                .spans(vec![rune::Span::new(0, "Start all".len()).underline(ink)])
                .role("button").label("Start all").focusable(true)
                .on_press(move |s: &mut State| start_all(s, &scope, &drawn)),
        );
    }
    // `.lc-nextsteps` (shell.css:6961): ONE box, at most 560 wide, the head and every task inside it, gap 0.
    let mut box_col = col()
        .key(format!("next-steps-{scope}"))
        .role("region")
        .label("Suggested tasks")
        .w_full()
        .max_w(BOX_MAX_W)
        .mt(BOX_MARGIN_TOP)
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card"))
        // CSS's border is inside the box and the head and tasks sit within it (box-sizing: border-box).
        .border_layout()
        .child(head);

    for (idx, step) in shown.iter().enumerate() {
        let gkey = gone_key(scope, step);
        let away_key = gkey.clone();
        let away_by_key = away_key.clone();
        let here_key = gkey.clone();
        let start_key = gkey;

        // `.lc-nextstep__words` (shell.css:6995): title over brief, 3 apart.
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(WORDS_GAP)
            .child(
                // `.lc-nextstep__title`: primary, weight 500.
                text(step.title.clone()).key(format!("next-step-title-{scope}-{idx}"))
                    .font(TITLE)
                    .color(l.c("text-primary"))
                    .wrap(),
            )
            .child(
                // Electron's `.lc-nextstep__brief`: plain sans, secondary colour, 1.45 lines, cut at two (shell.css:7006).
                text(step.brief.clone())
                    .help(step.brief.clone())
                    .font(BRIEF)
                    .color(l.c("text-secondary"))
                    .max_lines(BRIEF_LINES),
            );

        // `.lc-iconbutton` (shell.css:17683-17693 at 3f8b2e0b2): 28 square, no border, muted ×; under the pointer the
        // strong hover surface and the × in `--lc-text-primary` (:17695-17699), held down it shrinks to 0.94 (`:active`,
        // :267-269);
        // `.lc-nextstep__away { align-self: start }`. Its hover words are NextSteps.tsx:49's `title="Put it away"`.
        let away_btn = crate::look::press::css_icon_button(row()
            .key(format!("next-step-away-{scope}-{idx}"))
            .w(AWAY_SIZE)
            .h(AWAY_SIZE)
            .center()
            .radius(l.t.px("radius-button"))
            .hover(l.c("hover-surface-strong"))
            .hover_group())
            .role("button")
            .focusable(true)
            .label(format!("Put away: {}", step.title))
            .help("Put it away")
            .child(text("×").key(format!("next-step-away-mark-{scope}-{idx}")).font(WORDS).color(l.c("text-muted")).group_color(l.c("text-primary")))
            .on_key(move |s: &mut State, event, tx| {
                if event.key != Key::Enter || event.mods != rune::Mods::default() { return false; }
                if !tx.key_repeat() { s.next_steps_gone.insert(away_by_key.clone()); }
                true
            })
            .on_press(move |s: &mut State| {
                s.next_steps_gone.insert(away_key.clone());
            });

        // `.lc-nextstep`'s grid: words | ×, 10 apart; the actions on a row of their own 8 below.
        // The × shares the title's line. Electron's start-aligned grid (shell.css:7006–7008) drew it lower: the row
        // starts that much higher, in the task's own padding, and the words stay where Electron has them.
        let lift = (AWAY_SIZE - TITLE.line_px()) / 2.0;
        let top_row = row().w_full().items_start().gap(GRID_COL_GAP).mt(-lift).child(words.pt(lift)).child(away_btn);

        // `.lc-nextstep__actions` (shell.css:7019): at the right, 6 apart.
        let mut actions = row().w_full().justify_end().gap(ACTIONS_GAP);
        if can_here {
            let st = (*step).clone();
            actions = actions.child(
                // `.lc-nextstep__here` (shell.css:7026): an `.lc-button` (shell.css:686-699 at 3f8b2e0b2: `padding: 0
                // var(--lc-space-5); border: 1px solid`) with border in layout and its border and fill transparent.
                crate::look::controls::button(&l, "Do it here", crate::look::controls::Tone::Neutral, disabled)
                    .border_layout()
                    .fill(rune::Color::TRANSPARENT)
                    .border(1.0, rune::Color::TRANSPARENT)
                    .key(format!("next-step-here-{scope}-{idx}"))
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        if !may_start(s) {
                            return;
                        }
                        send_task(s, tx, &st, &here_key);
                    }),
            );
        }
        let st = (*step).clone();
        actions = actions.child(
            // `.lc-button` (shell.css:686-699 at 3f8b2e0b2): `border: 1px solid` sits in layout (`box-sizing:
            // border-box`), adding 2px to an auto-width button while keeping height 30px.
            crate::look::controls::button(&l, "Start", crate::look::controls::Tone::Neutral, disabled)
                .border_layout()
                .key(format!("next-step-start-{scope}-{idx}"))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    if !may_start(s) {
                        return;
                    }
                    // App.tsx:10647–10656: an unowned source only fills a
                    // new draft; it cannot start as the selected teammate.
                    let has_owner = selected_conversation(s).is_some_and(|(header, _)|
                        s.teammates.iter().any(|teammate| teammate.id == header.id));
                    fresh_conversation(s);
                    if !has_owner {
                        if s.draft.text.is_empty() && s.attached.is_empty() {
                            s.draft.replace_text(protocol_tags::next_step_prompt(&st));
                            s.next_steps_gone.insert(start_key.clone());
                        } else {
                            s.composer_note = Some("That was not sent. Your own message is still in the box.".into());
                        }
                        return;
                    }
                    send_task(s, tx, &st, &start_key);
                }),
        );

        // `.lc-nextstep` (shell.css:6984): 11/14/12 padding, rows 8 apart; `.lc-nextstep + .lc-nextstep` (6991): a
        // card line above every task after the first. No box of its own.
        let mut task = col()
            .key(format!("next-step-{scope}-{idx}"))
            .w_full()
            .gap(GRID_ROW_GAP)
            .pt(TASK_PAD_TOP)
            .px(TASK_PAD_X)
            .pb(TASK_PAD_BOTTOM)
            .child(top_row)
            .child(actions);
        if idx > 0 {
            task = task.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-card")).border_layout();
        }
        box_col = box_col.child(task);
    }

    Some(box_col)
}

#[cfg(test)]
mod tests {
    //! Electron's `a-reply-suggests-tasks-as-cards.test.tsx`, the cards and the window's side of "the teammates", drawn
    //! in the window from a reply that ends in a `<locust-next>` block.
    use super::*;
    use rune::{Env, Runtime};

    const REPLY: &str = "Done: the update images are cleaned up after an install.\n\n<locust-next>\n\
        Clean the Linux cache too :: Do the same for the AppImage cache, keeping the one waiting to install.\n\
        - Tell people in What's new :: Add a line to the next changelog saying old updates no longer pile up.\n\
        </locust-next>";

    /// The thread with that reply as its last message: a turn `running` or not, the reply `whole` (final) or not.
    fn thread(running: bool, whole: bool) -> String {
        thread_with(running, whole, |_| {})
    }

    /// `thread`, with the window's state changed by `tweak` after the conversation is set up.
    fn thread_with(running: bool, whole: bool, tweak: impl FnOnce(&mut State)) -> String {
        let mut s = State::default();
        crate::scenes::ledger_scene(&mut s, false, false);
        let pane = s.ledger.as_mut().expect("a conversation");
        pane.items = vec![
            ledger::Item::User("Clean up the update images.".into()),
            ledger::Item::Assistant { item_id: "reply-next".into(), r#final: whole, text: REPLY.into() },
        ];
        pane.snapshot.running = running;
        pane.after_tip = None;
        s.flight = None;
        tweak(&mut s);
        let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.05);
        rt.elements().into_iter().filter(|e| !e.exiting).flat_map(|e| [e.text, e.label]).flatten().collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn offer_no_do_it_here_where_the_conversation_cannot_take_a_turn_now() {
        // case: offer no Do it here where the conversation cannot take a turn now
        let idle = thread(false, true);
        assert!(idle.contains("2 suggested tasks") && idle.contains("Do it here"), "{idle}");
        // An approval waiting for the person: the cards stay, each with its Start, and none offers Do it here.
        let busy = thread_with(false, true, |s| s.pending_approvals = vec![approval()]);
        assert!(busy.contains("2 suggested tasks") && busy.contains("Clean the Linux cache too"), "{busy}");
        assert!(busy.contains("Start") && !busy.contains("Do it here"), "{busy}");
        // A turn running: Thread.tsx:1853 passes no `nextSteps` and :436 draws nothing, so no card offers it either.
        let running = thread(true, true);
        assert!(!running.contains("suggested task") && !running.contains("Do it here"), "{running}");
    }

    #[test]
    fn the_window_draws_the_cards_only_once_the_reply_is_whole() {
        // Electron: `const suggested = message.final || !options.running ? parseNextSteps(message.text) : []`, and
        // Thread.tsx:1853 hands the cards nothing to draw while the turn runs (:436). A reply still arriving in a running
        // turn shows no cards and never its half-written tags; nor does a whole one while its turn goes on; a turn that
        // is over shows them.
        let arriving = thread(true, false);
        assert!(!arriving.contains("suggested task") && !arriving.contains("locust-next"), "{arriving}");
        let whole_running = thread(true, true);
        assert!(!whole_running.contains("suggested task") && !whole_running.contains("locust-next"), "{whole_running}");
        assert!(thread(false, true).contains("2 suggested tasks"));
        assert!(thread(false, false).contains("2 suggested tasks"), "a turn that is over shows them whatever final says");
    }

    #[test]
    fn offer_no_do_it_here_while_a_send_is_in_flight_or_a_card_waits_for_the_person() {
        // NextSteps.tsx: Do it here is this conversation's next turn, so it is not offered where the conversation cannot
        // take one now: a message already on its way, or an approval waiting for the person's answer. A message on its
        // way is the turn it starts (App.tsx:7176 `running = liveRunIsActive(liveRun)` from the send on), so Thread.tsx:1853
        // draws no cards at all then.
        let sending = thread_with(false, true, |s| {
            s.flight = Some(Flight { teammate_id: "tm_wren".into(), conversation_id: None, header: None, after_tip: None, message: Some("Go on.".into()) });
        });
        assert!(!sending.contains("suggested task") && !sending.contains("Do it here"), "{sending}");
        let waiting = thread_with(false, true, |s| s.pending_approvals = vec![approval()]);
        assert!(waiting.contains("2 suggested tasks") && waiting.contains("Start") && !waiting.contains("Do it here"), "{waiting}");
    }

    fn approval() -> locust_core::approval::Request {
        locust_core::approval::Request {
            approval_id: "ap_1".into(),
            mission_id: "m1".into(),
            runtime: "codex".into(),
            kind: locust_core::approval::Kind::Command,
            summary: "Run a command".into(),
            detail: String::new(),
            cwd: None,
            requested_at: String::new(),
            always_covers: None,
            always_key: None,
            data_sent_says: None,
            reversible_says: None,
            patch: None,
            claude_input: None,
            skippable: false,
            answer_in: None,
            questions: Vec::new(),
        }
    }

    // ---- Row 5 of notes/TYPE-NOTES.md: the card's words, as Electron's stylesheet sets them -----------------------

    const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

    /// The declarations of one rule of shell.css, from its selector to the closing brace.
    fn rule(selector: &str) -> &'static str {
        let at = SHELL_CSS.find(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
        let rest = &SHELL_CSS[at..];
        &rest[..rest.find('}').expect("a closed rule")]
    }

    const LONG: &str = "Go through every cache the updater keeps, the AppImage one, the one for the Mac and the one the Windows build \
        writes, and remove each that is older than the version now installed, keeping the one waiting to install, then \
        say in the changelog which folders were touched and how much space each one gave back.";

    /// The elements of the thread whose last reply carries two suggested tasks, the first with a one-line brief and the
    /// second with `LONG`, in a window `width` wide (dark).
    fn cards(width: f32) -> Vec<rune::ElementInfo> {
        let mut s = State::default();
        crate::scenes::ledger_scene(&mut s, false, false);
        let pane = s.ledger.as_mut().expect("a conversation");
        let reply = format!("Done.\n\n<locust-next>\nShort one :: A single line.\nLong one :: {LONG}\n</locust-next>");
        pane.items = vec![
            ledger::Item::User("Clean up.".into()),
            ledger::Item::Assistant { item_id: "reply-next".into(), r#final: true, text: reply },
        ];
        pane.snapshot.running = false;
        pane.after_tip = None;
        s.flight = None;
        let mut rt = Runtime::new(s, crate::view, (width, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.05);
        rt.elements().into_iter().filter(|e| !e.exiting).collect()
    }

    fn with_text<'a>(els: &'a [rune::ElementInfo], text: &str) -> &'a rune::ElementInfo {
        els.iter().find(|e| e.text.as_deref() == Some(text)).unwrap_or_else(|| panic!("no text {text:?} on screen"))
    }

    #[test]
    fn a_task_description_is_sans_on_1_45_lines_in_the_secondary_colour_cut_at_two_lines() {
        // shell.css: color text-secondary, line-height 1.45, -webkit-line-clamp 2.
        let brief = rule(".lc-nextstep__brief");
        assert!(brief.contains("color: var(--lc-text-secondary);") && brief.contains("line-height: 1.45;") && brief.contains("-webkit-line-clamp: 2;"), "{brief}");
        assert!(!brief.contains("font-family") && !brief.contains("letter-spacing") && !brief.contains("uppercase"), "plain sans: {brief}");
        let secondary = crate::look::tokens(true).color("text-secondary");
        let els = cards(560.0);
        let short = with_text(&els, "A single line.");
        assert_eq!(short.text_color, Some(secondary), "the secondary colour, not the mono label's muted one");
        // The reply's inherited 13.5 px (`--lc-text-body`) on 1.45 lines: one line here, two at most there.
        let line = type_::REPLY_BASE_PX * 1.45;
        assert!((short.rect[3] - line).abs() < 0.6, "one line is {line} px tall, got {}", short.rect[3]);
        let long = with_text(&els, LONG);
        assert!((long.rect[3] - 2.0 * line).abs() < 1.2, "cut at two lines of {line} px, got {} px for a {}-character brief", long.rect[3], LONG.len());
    }

    #[test]
    fn the_count_is_plain_secondary_text_not_the_spaced_mono_label() {
        // shell.css: `.lc-nextsteps__count { color: var(--lc-text-secondary) }`, no size, family or spacing of its own.
        let count = rule(".lc-nextsteps__count");
        assert!(count.contains("color: var(--lc-text-secondary);") && !count.contains("font-") && !count.contains("letter-spacing") && !count.contains("uppercase"), "{count}");
        let els = cards(560.0);
        let head = with_text(&els, "2 suggested tasks");
        assert_eq!(head.text_color, Some(crate::look::tokens(true).color("text-secondary")));
        // The reply's inherited 13.5 px (`--lc-text-body`) on the body's 1.55 lines: 20.925 px.
        assert!((head.rect[3] - type_::REPLY_BASE_PX * 1.55).abs() < 0.6, "got {} px", head.rect[3]);
    }
}

#[cfg(test)]
#[path = "next_steps_one_box_tests.rs"]
mod one_box_tests;

#[cfg(test)]
#[path = "next_steps_card_parity_tests.rs"]
mod card_parity_tests;

#[cfg(test)]
#[path = "next_steps_refusal_tests.rs"]
mod next_steps_refusal_tests;

#[cfg(test)]
#[path = "next_steps_disabled_buttons_tests.rs"]
mod next_steps_disabled_buttons_tests;

#[cfg(test)]
#[path = "next_steps_restore_draft_tests.rs"]
mod next_steps_restore_draft_tests;

#[cfg(test)]
#[path = "next_steps_press_tests.rs"]
mod next_steps_press_tests;

#[cfg(test)]
#[path = "next_steps_start_all_tests.rs"]
mod next_steps_start_all_tests;
