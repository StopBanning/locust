use super::*;

/// Keeps where the reply's viewport was last laid out; the window builds again when that moved.
fn note_reply_box(s: &mut State, r: [f32; 4], tx: &mut Tx) {
    let changed = (0..4).any(|i| (s.prompt_rail.viewport_rect[i] - r[i]).abs() > 0.5);
    // SelectionAsk.tsx:74 hides its floating offer on window resize.
    // Even a height-only resize may leave the selected reply's own rect unchanged.
    if (2..4).any(|i| (s.prompt_rail.viewport_rect[i] - r[i]).abs() > 0.5)
        && s.prompt_rail.viewport_rect[2] > 0.0 {
        s.selection_ask = None;
        s.selection_ask_rect = None;
    }
    s.prompt_rail.viewport_rect = r;
    if !changed {
        tx.only_arrived();
        tx.live_only();
    }
}

/// Whether this commit gives the reply another width than it was last drawn at.
pub(super) fn reply_rewraps(s: &State, width: Option<f32>) -> bool {
    let was = s.prompt_rail.viewport_rect[2];
    was > 0.0 && width.is_some_and(|now| (now - was).abs() > 0.5)
}

/// The open conversation's reply is being written: its words land several times a second.
fn words_arriving(s: &State) -> bool {
    s.ledger.as_ref().is_some_and(|pane| pane.snapshot.running
        && pane.snapshot.live.as_ref().is_some_and(|live| live.register == "writing"))
}

/// Arriving words land where they belong at once, as Electron's do. Rune glides a box that grows, at the screen's own
/// refresh; words ten times a second kept that glide going for the whole reply, 240 drawings a second on a fast screen.
fn landing(at_once: bool, page: El) -> El {
    if at_once { page.instant_changes() } else { page }
}

fn account_on_route<'a>(s: &'a State, target: &ComposerTarget<'a>, runtime: &str, picked: Option<&'a TurnPick>) -> Option<&'a str> {
    let teammate = target.teammate;
    if let Some(explicit) = picked.and_then(|p| p.account.as_ref()) {
        return explicit.as_deref();
    }
    if let Some(meta) = target.ledger
        .and_then(|pane| pane.snapshot.turn_metas.iter().find(|m| m.mission_id == pane.snapshot.tip))
        .filter(|meta| meta.runtime == runtime)
    {
        return locust_core::agent_accounts::account_from_route(&meta.resolved_route_id);
    }
    if teammate.runtime.as_deref() == Some(runtime) && teammate.account.is_some() {
        return teammate.account.as_deref();
    }
    if target.conversation_id().is_none() {
        return s.agent_accounts.accounts.iter()
            .find(|a| a.agent.as_str() == runtime && s.agent_accounts.for_new.contains(&a.id))
            .map(|a| a.id.as_str());
    }
    None
}

struct ComposerRoute<'a> {
    runtime: &'a str,
    model: &'a str,
    picked: Option<&'a TurnPick>,
    fresh_model: Option<&'a str>,
    account: Option<&'a str>,
    effort: Option<&'a str>,
    shown_effort: Option<String>,
    family: Option<locust_core::models::ChipFamily>,
    reading: Option<locust_core::models::ChipFamily>,
}

// App.tsx:6187–6202: Resume uses the route on the composer, including its
// effort and account. Share the chip's resolution, not the source turn's route.
fn composer_route<'a>(s: &'a State, target: &ComposerTarget<'a>) -> ComposerRoute<'a> {
    let teammate = target.teammate;
    let id = teammate.id.clone();
    let pane = target.ledger;
    let tip = pane.and_then(|pane| pane.snapshot.turn_metas.iter().find(|m| m.mission_id == pane.snapshot.tip));
    let running = pane.is_some_and(|pane| pane.snapshot.running);
    // A chat in Codex Cloud keeps the model it began with; another agent picked there is a hand-off to this computer.
    let picked = (!running).then(|| target.pick(s)).flatten().filter(|pick| !crate::cloud_tasks::keeps_its_model(s, pick));
    let agents = s.models.get(&id);
    // Composer.tsx names the running route, the next pick, or the opened conversation’s route.
    let runtime = picked.and_then(|p| p.runtime.as_deref())
        .or_else(|| tip.map(|m| m.runtime.as_str()).filter(|r| !r.is_empty()))
        .or(teammate.runtime.as_deref())
        .unwrap_or_else(|| default_composer_runtime(s));
    let current = agents.and_then(|agents| agents.iter().find(|a| a.runtime == runtime));
    let fresh_model = target.fresh_account_default(runtime);
    let model = picked.map(|p| p.model.as_str())
        .or(fresh_model)
        .or_else(|| tip.map(|m| m.model.as_str()).filter(|m| !m.is_empty()))
        .or_else(|| pane.map(|_| teammate.model.as_deref().unwrap_or(locust_core::models::ACCOUNT_DEFAULT)))
        .or(teammate.model.as_deref())
        .or_else(|| current.and_then(|a| a.model.as_deref()))
        .filter(|m| !m.is_empty())
        .unwrap_or(locust_core::models::ACCOUNT_DEFAULT);
    let saved_effort = || match s.people_panel.team["teammates"].as_array().into_iter().flatten()
        .find(|entry| entry["teammateId"] == id && entry["route"]["runtime"] == runtime)
    {
        Some(entry) => entry["route"]["effort"].as_str(),
        None => current.and_then(|a| a.effort.as_deref()),
    };
    let recorded = tip.filter(|m| m.runtime == runtime);
    // Electron opens from history before readTurnsOf (App.tsx:7619–7626 at 3f8b2e0b2).
    // The summary already has this run's route; use its effort until the native reader lands too.
    // A waiting follow-up must not borrow its parent's summary. A parked or fully read pane wins.
    let listed_effort = pane
        .and_then(|pane| opening_summary(s, pane))
        .filter(|summary| summary.runtime == runtime && summary.model == model)
        .and_then(|summary| summary.effort.as_deref());
    let effort = match picked {
        Some(p) => p.effort.as_deref(),
        None if running && recorded.is_some() => recorded.and_then(|m| m.effort.as_deref()),
        // Native follow-ups retain the effort from their record. Electron headers
        // without that field fall back to the owner’s saved route (App.tsx followRouteOf).
        None if fresh_model.is_some() => None,
        None => recorded.and_then(|m| m.effort.as_deref()).or(listed_effort).or_else(saved_effort),
    };
    // The all-agent door listing has names only. A model-specific reply can
    // actually list no levels; that is not the same as not having a reply.
    let chip_row = current.and_then(|a| a.models.iter().find(|m| m.id == model));
    let listed_levels = chip_row.map(|m| m.efforts.as_slice())
        .filter(|levels| !levels.is_empty() || current.is_some_and(|a| a.teammate.is_some()));
    let family = locust_core::models::chip_family_as_read(runtime, model);
    let reading = locust_core::models::chip_levels(listed_levels, family.clone());
    let levels = reading.as_ref().map_or(&[][..], |r| r.levels.as_slice());
    let default = reading.as_ref().and_then(|r| r.default_effort.as_deref());
    let shown_effort = locust_core::run_effort::run_effort(runtime, model, levels, default, effort);
    let active_account = account_on_route(s, &target, runtime, picked);
    ComposerRoute { runtime, model, picked, fresh_model, account: active_account, effort, shown_effort, family, reading }
}

/// The agent, model, account and effort the chip under the box names for its next message. Everything that asks what
/// the box would run on asks this, so the chip, Send and "Use current" never name different agents.
pub(super) fn route_on_the_chip(s: &State, target: &ComposerTarget<'_>) -> (String, String, Option<String>, Option<String>) {
    let route = composer_route(s, target);
    (route.runtime.to_owned(), route.model.to_owned(), route.account.map(str::to_owned), route.effort.map(str::to_owned))
}

/// The level the chip shows: what a send is given, so the run is never on another one than the person was shown.
pub(super) fn level_on_the_chip(s: &State, target: &ComposerTarget<'_>) -> Option<String> {
    composer_route(s, target).shown_effort
}

pub(super) fn resume_route(s: &State, mission: String) -> Option<native::ResumeRequest> {
    let target = composer_target(s)?;
    let route = composer_route(s, &target);
    let folder = target.teammate.folder.as_ref().or(s.home.folder_path.as_ref())
        .map(std::path::PathBuf::from).unwrap_or_default();
    Some(native::ResumeRequest {
        mission, runtime: route.runtime.to_owned(), mode: target.mode(s, route.runtime),
        model: (route.model != locust_core::models::ACCOUNT_DEFAULT).then(|| route.model.to_owned()),
        effort: route.shown_effort, account: route.account.map(str::to_owned), folder,
    })
}

// The account default is the runtime alone until a run names the model.
fn composer_model_name(
    runtime: &str,
    model: &str,
    family: Option<&locust_core::models::ChipFamily>,
    listed: &str,
    resolved: Option<&str>,
    default_name: Option<&str>,
    effort: Option<&str>,
    added_account: bool,
) -> (String, bool) {
    if model == locust_core::models::ACCOUNT_DEFAULT {
        let runtime = locust_core::teammate_tooltip::short_runtime_name(runtime);
        return (match default_name.filter(|_| !added_account) {
            Some(name) => format!("{runtime} / {name}"),
            None => runtime.to_owned(),
        }, false);
    }
    let name = locust_core::models::chip_model_name(runtime, model, family, Some(listed), resolved, effort);
    let (name, free) = locust_core::route_rows::free_tag_of(&name);
    (name.to_owned(), free)
}

/// The model's name as the box's chip gives it, without the account's.
pub(super) fn model_on_the_chip(s: &State, target: &ComposerTarget) -> String {
    let ComposerRoute { runtime, model, account, shown_effort, family, .. } = composer_route(s, target);
    let current = s.models.get(&target.teammate.id).and_then(|agents| agents.iter().find(|agent| agent.runtime == runtime));
    let resolved = s.resolved_model_names.get(&format!("{runtime}:{model}")).map(String::as_str);
    composer_model_name(runtime, model, family.as_ref(), model_chip_name(model, current), resolved, None,
        shown_effort.as_deref(), account.is_some()).0
}

/// The person's words of a follow-up this window sent in the conversation on screen, until its record has the turn:
/// from the press (`flight.message` with the conversation's id, main.rs `send`) until the send is accepted, and from then
/// (`begin_ledger` reopens the pane titled with them and waiting on the tip it had, `after_tip`) until the record moves
/// past that tip (or shows the turn running). Electron's press makes the same `starting` run for a follow-up as for a first send (App.tsx:5871-5885
/// at 3f8b2e0b2, `withNewRun` and `setShownKey`), so the words are under the thread at once.
pub(crate) fn follow_up_on_screen(s: &State, teammate_id: &str) -> Option<String> {
    let pane = s.ledger.as_ref().filter(|pane| pane.header.id == teammate_id && !pane.loading && !pane.items.is_empty())?;
    let flight = s.flight.as_ref().filter(|f| {
        f.teammate_id == teammate_id && f.conversation_id.is_some() && f.conversation_id == pane.conversation.conversation_id
    })?;
    // Only while the record is where the press left it: once it moves on, or shows the turn running, it draws the turn.
    if pane.snapshot.running {
        return None;
    }
    let words = match &flight.message {
        Some(words) if flight.after_tip.as_deref() == Some(pane.snapshot.tip.as_str()) => words.clone(),
        Some(_) => return None,
        None if pane.after_tip.is_some() => {
            pane.conversation.turns.iter().rev().find(|(who, _)| who == "You").map(|(_, words)| words.clone())?
        }
        None => return None,
    };
    (!words.trim().is_empty()).then_some(words)
}

/// What the thread says while an opened conversation's record is read (main.rs `begin_ledger` sets the same status).
const LOADING_CONVERSATION: &str = "Loading conversation\u{2026}";

/// The person's words of a first send this window has made in the conversation on screen, while nothing of that turn
/// has been read back yet: from the press (`flight.message`, main.rs `send`) until the send is accepted, and from then
/// (the loading pane `begin_ledger` opens with them as its title) until its record is read. Electron draws them at the
/// press and never goes back to the welcome for that turn (App.tsx:5871-5879 at 3f8b2e0b2, `liveRun` set, so
/// App.tsx:9952 draws the thread and not IdleTeammate); here the welcome stayed, with `canStart` false, so its line read
/// "Connect a runtime to start a mission." (IdleTeammate.tsx:190) until the first event.
fn first_send_on_screen(s: &State, teammate: &Teammate, conversation: &Conversation) -> Option<String> {
    let flight = s.flight.as_ref().filter(|f| f.teammate_id == teammate.id)?;
    let words = match &s.ledger {
        None if conversation.turns.is_empty() && flight.conversation_id == conversation.conversation_id => flight.message.clone(),
        Some(pane)
            if pane.loading
                && pane.items.is_empty()
                && pane.after_tip.is_none()
                && pane.header.id == teammate.id
                && pane.conversation.conversation_id.is_some()
                && pane.conversation.conversation_id == flight.conversation_id =>
        {
            pane.conversation.turns.iter().rev().find(|(who, _)| who == "You").map(|(_, words)| words.clone())
        }
        _ => None,
    }?;
    (!words.trim().is_empty()).then_some(words)
}

#[cfg(test)]
pub(super) fn thread_view(s: &State, p: &Palette) -> El {
    thread_view_with_layout(s, p, None)
}

/// The idle teammate's start screen is showing: a conversation picked with nothing in it yet and no ledger open
/// (the same test `thread_view_with_layout` draws `idle_teammate::view` by).
fn start_screen_shown(s: &State) -> bool {
    s.load_error.is_none()
        // App.tsx:9954,10159–10161: a starting run also owns its workroom
        // header, before its ledger or the first recorded turn is available.
        && !terminal_panel::has_shown_run(s)
        && !crate::home_panel::workroom_home(s)
        && selected_conversation(s).is_some_and(|(_, c)| c.turns.is_empty())
}

/// Runs one part of a big view in a stack frame of its own. An unoptimised build gives every temporary `El` of a
/// function its own room for as long as the function runs, so one long builder took 608 KB, all of it held while the
/// transcript under it was built, of the 2 MB a test's thread has.
#[inline(never)]
pub(super) fn apart<T>(part: impl FnOnce() -> T) -> T {
    part()
}

pub(super) fn thread_view_with_layout(s: &State, p: &Palette, cx: Option<&Cx<State>>) -> El {
    // Local history remains readable even when the MCP engine is unavailable.
    let target = composer_target(s);
    let error = s.load_error.as_ref().filter(|_| target.as_ref().and_then(|target| target.ledger).is_none());

    let keychain_note = || crate::keychain_note::view(s.keychain_asking, p.dark);

    if let Some(error) = error {
        col()
            .grow(1.0)
            .shrink()
            .h_full()
            .center()
            .padding(32.0)
            .gap(18.0)
            .child(
                text(error.clone())
                    .font(type_::BODY)
                    .color(p.red)
                    .align(Align::Center)
                    .w_full()
                    .wrap_anywhere()
                    .selectable(true),
            )
            .child(
                el().key("retry")
                    .h(40.0)
                    .px(18.0)
                    .center()
                    .radius(crate::look::shape::THREAD_VIEW_THREAD_VIEW_WITH_LAYOUT_RETRY)
                    .fill(p.raised)
                    .border(1.0, p.hairline)
                    .child(text("Try again").font(type_::LABEL).color(p.text))
                    .on_press(load_team),
            )
            .children(keychain_note())
    } else if let Some(target) = target {
        let teammate = target.teammate;
        let fresh = Conversation::default();
        let conversation = target.conversation.unwrap_or(&fresh);
        let fallback;
        let sent;
        let items = if let Some(words) = first_send_on_screen(s, teammate, conversation) {
            // App.tsx:5871-5879 (3f8b2e0b2): the press puts a `starting` run holding the person's prompt on screen at once
            // (`withNewRun`, `setShownKey`), so the welcome is gone before the runtime says anything.
            sent = vec![ledger::Item::User(words)];
            &sent
        } else if let Some(pane) = &s.ledger {
            match follow_up_on_screen(s, &teammate.id) {
                Some(words) => {
                    sent = pane.items.iter().cloned().chain([ledger::Item::User(words)]).collect();
                    &sent
                }
                None => &pane.items,
            }
        } else {
            fallback = conversation
                .turns
                .iter()
                .enumerate()
                .map(|(i, (who, body))| {
                    if who == "You" {
                        ledger::Item::User(body.clone())
                    } else {
                        ledger::Item::Assistant {
                            item_id: format!("legacy-{i}"),
                            text: body.clone(),
                            r#final: true,
                        }
                    }
                })
                .collect::<Vec<_>>();
            &fallback
        };

        // The CSS percentage is relative to the whole window, not the pane left by the sidebar.
        let width = cx.and_then(|cx| {
            let compact = s.layout_compact.get();
            cx.layout_with("app-body", move |r| thread_width(r[2], compact))
        })
            .unwrap_or(THREAD_MAX - 48.0);
        let transcript = if items.is_empty() && s.ledger.is_none() {
            // The greeting has its own measure, even with the sidebar in rail mode.
            let greeting_width = cx.and_then(|cx| cx.layout_with("app-body", |r| thread_width(r[2], false)))
                .unwrap_or(THREAD_MAX - 48.0);
            apart(|| crate::idle_teammate::view(s, teammate, p, greeting_width)
                .children(crate::failed_turn_cards::persistence_card(s, p)).children(crate::approval_card::cards(s, p)))
        } else if items.is_empty() { apart(|| {
            let title = if let Some(pane) = &s.ledger {
                if pane.loading {
                    LOADING_CONVERSATION.into()
                } else {
                    "No transcript items.".into()
                }
            } else {
                format!("Ask {} anything", teammate.name)
            };
            let mut empty = col()
                .key("messages")
                .on_layout_tx(note_reply_box)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .padding(24.0)
                .gap(10.0)
                .child(
                    text(title)
                        .font(type_::TITLE)
                        .color(p.text)
                        .w_full()
                        .align(Align::Center)
                        .wrap(),
                );
            if s.ledger.is_none() {
                empty = empty.child(
                    text(format!(
                        "{} · runs in {}",
                        agent(teammate),
                        mode_word(&teammate.runs_in),
                    ))
                    .font(type_::LABEL)
                    .color(p.muted)
                    .w_full()
                    .align(Align::Center)
                    .wrap_anywhere(),
                );
            }
            empty.children(crate::failed_turn_cards::persistence_card(s, p)).children(crate::approval_card::cards(s, p))
        }) } else {
            let column = apart(|| message_column_mounted(items, &teammate.name, p, s, width));
            apart(|| rune_kit::ScrollBar::scroll_bar_styled(
                col()
                    .key("messages")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec { stick_bottom: true })
                    .wheel_soft_stop()
                    .on_at_bottom(|s: &mut State, at| {
                        s.thread_away = !at;
                    })
                    .on_layout_tx(note_reply_box)
                    .child(
                        landing(words_arriving(s), row().w_full().justify_center()).child(
                            searched(s, p, col()
                                .w_full()
                                .items_center()
                                .child(column)
                                .children(crate::free_offer::view(s, p, width))
                                .children(crate::busy_continue::view(s, p, width))
                                .children(crate::failure_offers::view(s, p, width))),
                        ),
                    ),
                // shell.css:18185–18211 at 3f8b2e0b2 ("The scroller, everywhere"): 4px thumb in --lc-scroll-thumb.
                crate::look::content_scrollbar(p.dark),
            ))
        };
        // Keyed: a row that comes or goes above it (an exchange strip, a kept comparison) would otherwise
        // make this a new scroller, and a reader scrolled up would land back at the bottom.
        let mut transcript_box = col()
            .key("thread-transcript")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .child(transcript);
        if !items.is_empty() {
            if let Some(rail) = prompt_rail::view(s, items, p) {
                transcript_box = transcript_box.child(rail);
            }
            if let Some(jump) = jump_to_bottom::offered(s, p) {
                transcript_box = transcript_box.child(jump_to_bottom::in_thread(jump, p));
            }
        }
        if let Some(ask_chip) = side_chat::selection_ask_chip(s, p) {
            transcript_box = transcript_box.child(ask_chip);
        }

        // App.tsx:3030,9954,10159–10161: only the run held for this shown key
        // mounts the workroom actions (even after it settles); history or a run
        // owned by another conversation does not. Terminal and Browser are
        // title-bar controls instead while no run is held (App.tsx:9379–9380).
        let stacked_header = cx.is_some_and(|cx| cx.view_zoom()>1.0
            && cx.layout_with("thread-header", |r| r[2]<380.0).unwrap_or(false));
        let actions = (crate::pages::is(s, crate::pages::Page::Conversation)
            && terminal_panel::has_shown_run(s)).then(|| {
            // App.tsx:10341–10454; shell.css:15847–15862: gaps only between
            // present controls. Review and Changes share the same glyph/slot.
            let head_icon_box = |icon: El| icon.w(30.0).h(30.0);
            row()
                .key("thread-header-actions")
                .gap(6.0)
                .center_y()
                .children(crate::issue_list::header_chip(s, p))
                .child(pull_request_chip::control(s, p))
                .child(commit_panel::control(s, p, header_is_narrow(cx) || crate::workroom_wide_viewer(s)))
                .children(inspector_panel::control(s, p).map(head_icon_box))
                .child(terminal_panel::toggle(s, p))
                .children(review_changes::control(s, p).map(head_icon_box))
                .children(changes_panel::control(s, p, cx.and_then(|cx| cx.layout_with("app-window", |r| r[2]))))
                .child(head_icon_box(browser_panel::toggle(s, p)))
                .children(crate::header_menu::folder_control(s, p).map(head_icon_box))
                .child(crate::header_menu::control(p))
        });
        // Electron has no row above the box at rest; a real status or the activity dot may still use it.
        let status = composer_status(s, p);

        // The context ring is in the box's foot, beside the model chip (Composer.tsx `lc-composer__context`).
        let queued_front = queue_front(s);
        let has_queued = queued_front.is_some();
        let placeholder = if own_command::bang(&s.draft.text).is_some() {
            "Type a command".to_owned()
        } else {
            placeholder_for_target(s, Some(&target))
        };
        let composer_disabled = composer_running(s) && has_queued;
        // Rune's focus reconciliation also honors a mounted input's own
        // TextEdit::focused request. A disabled textarea cannot retain that
        // request from the last frame, even with its accessor removed.
        let disabled_edit = composer_disabled.then(|| {
            let mut edit = s.draft.clone();
            edit.focused = false;
            edit
        });
        let field = apart(|| text_input(disabled_edit.as_ref().unwrap_or(&s.draft), type_::COMPOSER_INPUT)
            .key("composer")
            .label("Message")
            .tab_index(1)
            .disabled(composer_disabled)
            .placeholder(placeholder, p.muted)
            // shell.css:8765 `field-sizing: content`: a hint that wraps in a narrow box is shown whole.
            .fits_placeholder()
            .color(p.text)
            .w_full()
            // One line is as tall as the send circle (Electron: a 16-point line and 12 above and below, the send's 40).
            .py(12.0)
            .on_submit(|s: &mut State, tx: &mut Tx| submit_composer(s, tx, false))
            .on_input_key(|s: &mut State, event, tx| {
                let text_key = event.mods == rune::Mods::default()
                    && (matches!(&event.key, Key::Text(words) if !words.is_empty() && !words.chars().any(char::is_control))
                        || matches!(event.key, Key::Backspace | Key::Delete));
                let handled = composer_input_key(s, event, tx);
                // Composer.tsx:831–833 and useDismissOnOutsidePress.ts:36–38,66:
                // Escape dismisses the open menu without blurring
                // the draft. Leave the existing command, slash, mention, and
                // Stop handling above it; Rune gives IME Escape first refusal.
                if !handled && event.key == Key::Escape && escape_closes_a_menu(s) {
                    return true;
                }
                if text_key && !handled {
                    // The declined ordinary key only notes typing for the
                    // listening face. The column memo excludes living faces.
                    tx.allow_ordinary_text_edit();
                }
                handled
            })
            .on_input_paste(|s: &mut State, content, _| {
                // Composer.tsx:1431–1437 leaves a paste alone while this
                // turn runs. Return false so the field still receives text
                // in the clipboard (without copying or attaching a file).
                if composer_running(s) { return false; }
                let files = content.files();
                if !files.is_empty() {
                    crate::composer_wiring::attach_pasted_paths(s, files);
                }
                if let Some(image) = content.image()
                    && let Some(path) = save_pasted_image(s, image.png())
                {
                    // Electron main/index.ts:7147–7168 puts clipboard
                    // images in the project just as it does clipboard files.
                    // The temporary input is not preview authority.
                    crate::composer_wiring::attach_pasted_paths(s, &[std::path::PathBuf::from(path)]);
                    return true;
                }
                // An oversized clipboard file was handled even when not attached.
                !files.is_empty()
            }));
        // Composer.tsx:2242 disables the textarea while a run has a queued
        // message. Rune's can_focus also checks an input's editable accessor:
        // the disabled text field must not publish one.
        let field = if composer_disabled { field } else {
            field.on_edit_field(|s: &mut State| &mut s.draft)
        };
        // Composer.tsx:715–719: editing a recalled message leaves the history.
        // Keep the ordinary typing path's certified memo edit unchanged while
        // there is no recall; the callback observes actual edits (including
        // paste/undo) only while the person is walking the history.
        let field = if s.recall_at >= 0 || s.off_the_queue {
            field.on_input_change(|s: &mut State, _| {
                s.recall_at = -1;
                // Composer.tsx:700–702: once emptied, it is just the box again.
                if s.draft.text.trim().is_empty() { s.off_the_queue = false; }
            })
        } else { field };
        let l = crate::look::controls::Look::of(p);
        let composer = apart(|| rune::auto_grow(
            field,
            composer::COMPOSER_MIN_LINES,
            composer::COMPOSER_MAX_LINES,
        )
        .max_h(composer::COMPOSER_MAX_HEIGHT_PX)
        .grow(1.0)
        .shrink()
        .on_drop_files(|s: &mut State, files, _| attach_dropped_paths(s, files)));

        let queueing = can_queue(s);
        let stopping = target.conversation.is_some()
            && (stop_press_ui::offered(s) || demo_own_turn_running(s))
            && !queueing
            && own_command::bang(&s.draft.text).is_none();
        let cancelling = stop_press_ui::cancelling(s);
        let blocked = send_blocked_now(s);
        let send_enabled =
            (own_command::bang(&s.draft.text).is_some() || can_send(s) || queueing || stopping)
                && !(stopping && cancelling)
                && (stopping || !crate::reference_chips::pending_here(s))
                && !crate::cloud_window::pending_here(s)
                && !crate::claude_cloud_panel::pending_here(s);
        // Choose the action and its spoken name together. Queue is a deferral, not a solid Send.
        use crate::look::controls::SendState;
        let (send_state, button_label) = if stopping {
            (SendState::Stop, "Stop the running reply")
        } else if queueing && send_enabled {
            (SendState::Queue, composer::QUEUE_SEND_TITLE)
        } else if send_enabled {
            (SendState::Ready, "Send")
        } else {
            (SendState::Idle, "Send")
        };
        let button = apart(|| {
        let mut button = crate::look::controls::send_circle(&l, send_state, button_label)
            .key("send").disabled(!send_enabled);
        if stopping && cancelling {
            button = button.opacity(crate::look::controls::SEND_DISABLED_OPACITY);
        }
        if !stopping {
            button = button.help(if queueing { composer::QUEUE_SEND_TITLE }
                else { blocked.unwrap_or(composer::SEND_LIVE_TITLE) });
        }
        if send_enabled {
            button = if stopping {
                button.on_press(press_composer_stop)
            } else {
                button.on_press_tx(|s: &mut State, tx: &mut Tx| submit_composer(s, tx, false))
            };
        } else {
            // A disabled button keeps its press from the box behind it (Composer.tsx:1403, `closest('button')`).
            button = button.hit();
        }
        if stopping {
            let mode = crate::look::stop_beam::mode(cancelling, s.reduced_motion.get());
            button = crate::look::stop_beam::wrap(button, mode, p.dark);
        } else if send_state == SendState::Idle && !composer_running(s) && s.settings_panel.settings.metal != "off" {
            // A running turn without a local Stop action keeps the plain disabled disc.
            button = with_send_metal(s, button, false, p.dark);
        } else if send_state == SendState::Ready {
            // Composer.tsx wraps Send in MetalSend whether or not there is something to send; Stop and Queue stay plain.
            button = with_send_metal(s, button, true, p.dark);
        } else {
            crate::look::send_metal::forget();
            if send_state == SendState::Idle {
                button = crate::look::controls::plain_disabled_send_inset(&l, button);
            }
        }
        button
        });

        let id = teammate.id.clone();
        let ComposerRoute { runtime, model, picked, fresh_model, account: active_account, effort, shown_effort, family, reading } = composer_route(s, &target);
        let current = s.models.get(&id).and_then(|agents| agents.iter().find(|a| a.runtime == runtime));
        let resolved_id = s.resolved_model_names.get(&format!("{runtime}:{model}")).map(String::as_str);
        let default_model_name = (model == locust_core::models::ACCOUNT_DEFAULT)
            .then_some(resolved_id)
            .flatten()
            .map(|id| locust_core::teammate_tooltip::route_model_name(runtime, id));
        let (model_name, chip_is_free) = composer_model_name(
            runtime, model, family.as_ref(), model_chip_name(model, current), resolved_id,
            default_model_name.as_deref(), shown_effort.as_deref(), active_account.is_some(),
        );
        let account_name = active_account.filter(|_| s.settings_panel.settings.account_on_chip)
            .map(|acc| s.agent_accounts.accounts.iter().find(|a| a.id == acc)
                .map_or("Removed account", |a| a.name.as_str()));
        let base_name = if let Some(n) = account_name {
            format!("{model_name} · {n}")
        } else {
            model_name
        };
        let effort_text = match reading {
            Some(r) if r.levels.is_empty() => Some("Fixed".to_owned()),
            Some(_) => shown_effort.as_deref().map(locust_core::effort_levels::effort_phrase),
            None => None,
        };
        let label = locust_core::effort_levels::route_chip_reading(&base_name, effort_text.as_deref());
        let chip_id = id.clone();
        let handoff = crate::live_handoff::availability(s);
        // The runtime's mark where the ready dot was, greyed when it cannot take work; a dot for a model of the
        // person's own; "No AI agent" when nothing can take work (chip_mark.rs).
        let found = crate::chip_mark::found_agents(s);
        let chip_mark = crate::chip_mark::chip_mark(runtime, model, found.as_deref());
        let mark = crate::chip_mark::chip_mark_el(&l, runtime, &chip_mark);
        let no_agent = chip_mark == crate::chip_mark::ChipMark::NoAgent;
        let label = if no_agent { "No AI agent".to_owned() } else { label };
        // Electron's container is the box and its footer, not the whole window or the transcript's maximum.
        // shell.css:8944–8946,25228–25251 at 3f8b2e0b2: the under-box group
        // takes its cue from the actual box when Terminal (or another pane)
        // leaves less room. A wide window can still hold a narrow composer.
        let narrow = cx.and_then(|cx| cx.layout_with("composer-box", |r| r[2] <= 480.0)).unwrap_or(false);
        // Narrower than any pane leaves it at full size: only a window zoomed in gets here.
        let tight = narrow && cx.and_then(|cx| cx.layout_with("composer-box", |r| r[2] <= 320.0)).unwrap_or(false);
        let shown = if no_agent { "No AI agent" } else { base_name.as_str() };
        let (runtime_word, model_word) = if model == locust_core::models::ACCOUNT_DEFAULT && active_account.is_none() {
            shown.split_once(" / ").map_or((None, shown), |(runtime, model)| (Some(runtime), model))
        } else {
            (None, shown)
        };
        // Composer.tsx:3024,3041: a comparison's models speak for the route chip, with no mark, level or usage of one.
        let asking = crate::compare_view::asking_label(s);
        let chip_account = active_account;
        let chip = apart(|| {
        let mut chip = match &asking {
            Some(asking) => crate::look::controls::composer_route_chip(
                &l, None, asking, None, asking, false, None, narrow, s.chip_hover, true),
            None => crate::look::controls::composer_route_chip(
                &l, mark, &label, runtime_word, model_word, chip_is_free && !no_agent,
                effort_text.as_deref().filter(|_| !no_agent), narrow, s.chip_hover,
                no_agent || (model == locust_core::models::ACCOUNT_DEFAULT && runtime_word.is_none()),
            ),
        }
            .key("model-chip")
            .focusable(!handoff.locked())
            .expanded(s.model_menu.as_deref() == Some(id.as_str()) || crate::compare_view::checklist_open(s))
            .on_hover_change(|s: &mut State, over, _| {
                s.chip_hover = over;
                if over {
                    crate::agent_card_ui::request(s);
                }
            })
            .on_press(move |s: &mut State| {
                // Composer.tsx:2925–2966: while Compare is on, this chip's list ticks the models to compare.
                if crate::compare_view::ticks_models(s) {
                    crate::compare_view::toggle_checklist(s);
                } else {
                    crate::live_handoff::model_chip_pressed(s, chip_id.clone());
                }
            });
        if handoff.locked() { chip = chip.disabled(true); }
        if let Some(reason) = handoff.title() { chip = chip.help(reason); }
        // Its usage on hover (Composer.tsx, 2026-10-30): the agent's card above the chip, aligned to its right.
        // From 80% the chip wears an amber dot after its chevron, and its usage is read aloud as its description
        // (`.lc-control.is-pressing::after`, `aria-description`).
        let chip_reading = s.usage_readings.get(&locust_core::agent_accounts::usage_key(runtime, chip_account)).map(String::as_str)
            .filter(|_| asking.is_none());
        let now = chrono::Utc::now();
        if locust_core::agent_card::chip_is_pressing(chip_reading, now) {
            chip = chip.child(el().key("model-chip-dot").size(5.0, 5.0).radius(crate::look::shape::THREAD_VIEW_THREAD_VIEW_WITH_LAYOUT_MODEL_CHIP_DOT).fill(l.c("amber")).a11y_hidden());
        }
        if let Some(said) = locust_core::agent_card::chip_usage_sentence(chip_reading, now) {
            chip = chip.description(said);
        }
        if asking.is_none() && let Some(card) = crate::agent_card_ui::chip_card(s, &l, runtime, chip_account) {
            chip = chip.child(card);
        }
        // Composer.tsx:2991–2996 keeps the route's own reading first and adds the handoff reason beneath it.
        let exact = if let Some(asking) = asking {
            Some(("compare-route", asking))
        } else if no_agent && handoff.title().is_some() {
            Some(("model-chip-tip", "No AI agent on this machine can start yet.".to_owned()))
        } else if model == locust_core::models::ACCOUNT_DEFAULT {
            Some(("model-chip-tip", format!(
                "{} / its own default model{}",
                locust_core::failure_words::runtime_display_name(runtime),
                default_model_name
                    .as_deref()
                    .filter(|_| active_account.is_none())
                    .map(|n| format!(", {n} on its last run"))
                    .unwrap_or_default()
            )))
        } else if no_agent {
            Some(("model-chip-tip", "No AI agent on this machine can start yet.".to_owned()))
        } else if model != "Choose model" {
            // Composer.tsx `exactRoute`: the chip drops repetition, so the exact string to type elsewhere is one hover
            // away, the agent first: "OpenCode / own-a1b2c3d0/acme-70b".
            Some(("model-chip-tip", format!("{} / {model}", locust_core::failure_words::runtime_display_name(runtime))))
        } else {
            None
        };
        match (exact, handoff.title()) {
            (Some((_, exact)), Some(reason)) => chip = crate::hover::tip(s, &l, "model-chip-tip", &format!("{exact}\n{reason}"), el().child(chip)),
            (Some(("compare-route", asking)), None) => chip = crate::hover::tip(s, &l, "compare-route", &asking, chip),
            (Some((id, exact)), None) => chip = crate::hover::tip(s, &l, id, &exact, el().child(chip)),
            (None, Some(reason)) => chip = crate::hover::tip(s, &l, "model-chip-tip", reason, el().child(chip)),
            (None, None) => {}
        }
        chip
        });
        let picker = col().w_full().px(24.0);
        // The footer's menus, each over its own chip as Electron's open (`.lc-menu`, `.lc-picker`, the gooey +): out of
        // the flow, drawn after the message box so they lie over it, and the thread never moves for them.
        let mut overlays: Vec<El> = Vec::new();
        if s.model_menu.as_ref() == Some(&id) && !handoff.locked() {
            let menu = model_picker(s, &l, &id, teammate, current, model, effort, false);
            let menu = if matches!(handoff, crate::live_handoff::Availability::Available(_)) {
                col().child(text("This is running. Choosing another AI agent stops it here and hands the work over with a summary of what was done — it cannot be undone.")
                    .key("live-handoff-notice").font(type_::BODY).color(l.c("text-muted")).wrap()).child(menu)
            } else { menu };
            overlays.push(
                menu.key("model-picker")
                    .anchored("model-chip", rune::Side::Top, rune::Align::End, PICKER_GAP),
            );
        }

        // shell.css:8624–8625 and tokens.css:577–578: keep the clear 12px above the
        // composer as well as the 16px under the chip row.
        let mut composer_stack = col().key("composer-column").w_full().gap(COMPOSER_ROW_GAP).px(COMPOSER_GUTTER).pt(12.0).pb(16.0);

        composer_stack = composer_stack.children(crate::voice_panel::call_notices(s, p));
        composer_stack = composer_stack.children(crate::home_panel::workspace_notice_view(s,p));
        if let Some(question) = crate::folder_confirmation::view(s, p) {
            composer_stack = composer_stack.child(question);
        }

        // Slash / @ popups
        // `.lc-slash` is one of the frosted floats (shell.css:25494): its unpicked rows let the glass through.
        let slash = slash_choices_now(s);
        let at = at_choices_now(s);
        if !slash.is_empty() { composer_stack = apart(|| {
            let mut menu = completion_menu(p, "slash-menu").role("listbox").label("Commands");
            for (index, command) in slash.iter().enumerate() {
                if command.group.as_ref().is_some_and(|g| {
                    slash
                        .get(index.wrapping_sub(1))
                        .and_then(|c| c.group.as_ref())
                        != Some(g)
                }) && let Some(group) = &command.group
                {
                    menu = menu.child(completion_group(p, group.clone()));
                }
                let active = index == s.slash_at.min(slash.len().saturating_sub(1));
                let name = if let Some(hint) = &command.hint {
                    format!("/{} {hint}", command.name)
                } else {
                    format!("/{}", command.name)
                };
                let detail = command.detail.clone();
                let cmd = command.clone();
                menu = menu.child(
                    completion_row(p, format!("/{}", command.name), command.hint.as_deref(), detail.clone(), active, command.weighted)
                        .key(crate::composer_wiring::slash_row_key(index))
                        .help(format!("{name} — {detail}"))
                        .role("option").label(name).focus_selected(active)
                        .on_hover(move |s: &mut State| s.slash_at = index)
                        // Composer.tsx:1006–1011: a runtime's command leaves the actual
                        // text field focused, so the next words become its arguments.
                        .on_press_tx(move |s: &mut State, tx| {
                            run_slash_command(s, &cmd);
                            if matches!(cmd.action, composer::SlashAction::Runtime) {
                                tx.focus_key("composer");
                            }
                        }),
                );
            }
            composer_stack.child(crate::window_glass::frosted_surface(s, p.dark, menu))
        }); } else if !at.is_empty()
            || (composer::at_query(&s.draft.text).is_some_and(|q| !q.is_empty())
                && s.files_partial
                && s.at_dismissed.as_deref() != Some(s.draft.text.as_str()))
        { composer_stack = apart(|| {
            let mut menu = completion_menu(p, "at-menu").role("listbox").label("Files");
            let mut saw_file = false;
            let mut saw_mate = false;
            if at.is_empty() && s.files_partial {
                let heading = if s.files_partial {
                    format!(
                        "Files in this folder, the first {} found",
                        s.project_files.len()
                    )
                } else {
                    composer::FILES_HEADING.into()
                };
                menu = menu
                    .child(completion_group(p, heading))
                    .child(
                        text(composer::NO_MATCH_PARTIAL).font(type_::BODY.lh(type_::BODY.size * 1.4))
                            .color(p.muted).w_full().px(10.0).pt(2.0).pb(8.0).wrap(),
                    );
            }
            for (index, choice) in at.iter().enumerate() {
                let active = index == s.at_at.min(at.len().saturating_sub(1));
                match choice {
                    AtChoice::Teammate { id, name, role } => {
                        if !saw_mate {
                            saw_mate = true;
                            menu = menu.child(
                                completion_group(p, composer::TEAMMATES_HEADING),
                            );
                        }
                        let title = format!("@{name}");
                        let detail = composer::teammate_detail(role);
                        let tag_title = format!("Tag {name}: they are sent this message too");
                        let picked = choice.clone();
                        menu = menu.child(
                            completion_row(p, title, None, detail.clone(), active, false)
                                .key(format!("tag-choice-{id}"))
                                .role("option").label(format!("@{name}: {detail}")).focusable(true).focus_selected(active)
                                .help(tag_title).on_hover(move |s: &mut State| s.at_at = index)
                                // Composer.tsx:949–954,963–980: the clicked completion closes
                                // and the next typing belongs to the message field.
                                .on_press_tx(move |s: &mut State, tx| {
                                    pick_at_choice(s, picked.clone());
                                    tx.focus_key("composer");
                                }),
                        );
                    }
                    AtChoice::File { path } => {
                        if !saw_file {
                            saw_file = true;
                            menu = menu.child(
                                completion_group(p, if s.files_partial {
                                    format!(
                                        "Files in this folder, the first {} found",
                                        s.project_files.len()
                                    )
                                } else {
                                    composer::FILES_HEADING.into()
                                }),
                            );
                        }
                        let cut = path.rfind('/').map(|i| i as isize).unwrap_or(-1);
                        let base = if cut < 0 {
                            path.clone()
                        } else {
                            path[cut as usize + 1..].to_owned()
                        };
                        let detail = if cut < 0 {
                            "the folder itself".into()
                        } else {
                            path[..cut as usize].to_owned()
                        };
                        let picked = choice.clone();
                        menu = menu.child(
                            completion_row(p, base, None, detail, active, false)
                                .key(format!("file-completion-{index}"))
                                .role("option").label(path.clone()).focusable(true).focus_selected(active)
                                .help(path.clone()).on_hover(move |s: &mut State| s.at_at = index)
                                // Composer.tsx:949–954,963–980: the clicked completion closes
                                // and the next typing belongs to the message field.
                                .on_press_tx(move |s: &mut State, tx| {
                                    pick_at_choice(s, picked.clone());
                                    tx.focus_key("composer");
                                }),
                        );
                    }
                }
            }
            composer_stack.child(crate::window_glass::frosted_surface(s, p.dark, menu))
        }); }

        // Queued follow-up strip
        if let Some(front) = queued_front { composer_stack = apart(|| {
            let key = front.key.clone();
            let queued_id = front.id.clone();
            // Only the ones that really go together: one with files, or from an app, goes on its own after them.
            let own: Vec<_> = composer::queued_in(&s.queue_rows, Some(&key)).into_iter().cloned().collect();
            let count = (own.len() + 1).saturating_sub(composer::queue::combine_queued(&own).len());
            let (waiting_run, verdict) = queue_verdict_for(s, &front);
            let note = composer::queue_note(&verdict, &working_name(s), count);
            // Composer.tsx:1918–1977 and shell.css:17869–17952.
            let held = matches!(verdict, composer::QueuedVerdict::Held { .. });
            let strip = queued_strip(p, "queued".into(), front.text.clone());
            let mut actions = queued_meta(p, note, held);
            // Where the run takes it at its next step, Send now gives it there without stopping it, first; Stop and
            // send now stays beside it (Composer.tsx@3dd0bca:1949-1961).
            if queue_on_screen_running(s) && !s.steering.is_pending() && steerable_now(s).is_some() {
                let look = crate::look::controls::Look::of(p);
                let steer_key=key.clone();let steer_id=queued_id.clone();
                let send_now = queued_action(p, composer::SEND_NOW_LABEL)
                    .key("queued-steer-now")
                    .on_press(move |s: &mut State| {
                        if queue_front(s).is_some_and(|held|held.key==steer_key&&held.id==steer_id){steer_queued_now(s);}
                    });
                actions = actions.child(super::hover::tip(
                    s,
                    &look,
                    "queued-steer-now-tip",
                    &composer::steer_now_title(&working_name(s)),
                    send_now,
                ));
            }
            let send_key = key.clone();
            let send_id = queued_id.clone();
            if queue_on_screen_running(s) {
                actions = actions.child(
                    queued_action(p, composer::STOP_AND_SEND_NOW_LABEL)
                        .key("queued-stop-and-send")
                        .role("button").label(composer::STOP_AND_SEND_NOW_LABEL).focusable(true)
                        .help(format!("Stops {} and sends this now ({} while typing)", working_name(s), crate::sidebar::window_keys("Ctrl+Enter")))
                        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                            press_queue_send(s, tx, &send_key, &send_id, true);
                        }),
                );
            } else if !waiting_run {
                let label = composer::SEND_NOW_LABEL;
                actions = actions.child(
                    queued_action(p, label)
                        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                            press_queue_send(s, tx, &send_key, &send_id, false);
                        }),
                );
            }
            let edit_key=key.clone();let edit_id=queued_id.clone();
            actions = actions
                .child(
                    queued_action(p, composer::EDIT_LABEL)
                        .key("queued-edit").role("button").label(composer::EDIT_LABEL).focusable(true)
                        .on_press(move |s: &mut State| {
                            if queue_front(s).is_some_and(|held| held.key==edit_key&&held.id==edit_id){unqueue(s, true);}
                        }),
                )
                .child(
                    queued_action(p, composer::DISCARD_LABEL)
                        .key("queued-discard")
                        .role("button").focusable(true).label("Discard the queued message")
                        .on_press(move |s: &mut State| {
                            if queue_front(s).is_some_and(|held| held.key == key && held.id == queued_id) {
                                unqueue(s, false);
                            }
                        }),
                );
            composer_stack.child(strip.child(actions))
        }); }
        // An app's message (app_queue.rs): it goes on its own when the turn finishes; the person may drop it
        // (Composer.tsx@3dd0bca:1997-2015).
        for queued in app_queued_here(s) {
            let id = queued.id.clone();
            let note = composer::app_queued_note(None, queued.held.as_deref(), &working_name(s));
            composer_stack = apart(|| composer_stack.child(
                queued_strip(p, format!("app-queued-{}", queued.id), queued.text.clone())
                    .child(queued_meta(p, note, queued.held.is_some()).child(
                        queued_action(p, composer::DISCARD_LABEL).key(format!("app-queued-discard-{}", queued.id))
                            .label(composer::DISCARD_APP_QUEUED_LABEL)
                            .on_press(move |s: &mut State| { discard_app_queued(s, &id); }),
                    )),
            ));
        }
        if !has_queued && s.off_the_queue {
            let note = if composer_running(s) {
                format!(
                    "Off the queue while you edit — Enter queues it again for when {} finishes",
                    working_name(s)
                )
            } else {
                "Off the queue — Enter sends it".into()
            };
            composer_stack = composer_stack.child(
                el().w_full()
                    .padding(8.0)
                    .radius(crate::look::shape::THREAD_VIEW_COMPOSER_NOTE)
                    .fill(p.raised)
                    .child(text(note).font(type_::LABEL).color(p.muted)),
            );
        }
        if let Some(error) = &s.queue_error {
            composer_stack = composer_stack.child(
                text(error.clone())
                    .font(type_::LABEL)
                    .color(p.amber)
                    .w_full()
                    .wrap(),
            );
        }
        if let Some(phase) = crate::cloud_window::phase_words(s) {
            composer_stack = composer_stack.child(status_line(&phase, p.muted).key("cloud-send-phase"));
        }
        if let Some(held) = crate::cloud_window::uncertain_here(s) {
            // Never restore an unconfirmed transport answer as a new send.
            composer_stack = composer_stack.child(col().key("cloud-send-uncertain").w_full()
                .child(text("Your cloud computer did not answer. Your message may already have been sent. Check the conversation before pressing Send again.")
                    .font(type_::LABEL).color(p.amber).wrap())
                .child(text(held.words.clone()).font(type_::BODY).color(p.text).wrap())
                .children((!held.files.is_empty()).then(|| text(composer::attachment_label(held.files.len())).font(type_::LABEL).color(p.muted)))
                .children(crate::cloud_window::restore_handle(s).map(|handle|
                    apart(|| crate::look::controls::ghost_button(&l, "Put back in the box")
                        .key("cloud-send-restore").on_press_tx(move |s: &mut State, tx| crate::cloud_window::restore_uncertain_here(s, tx, handle))))));
        }
        if let Some((held,handle)) = crate::named_project_send::unknown_here(s) {
            composer_stack=composer_stack.child(col().key("named-project-send-uncertain").w_full()
                .child(text("Your message may already have been sent. Check the conversation before pressing Send again.").font(type_::LABEL).color(p.amber).wrap())
                .child(text(held.words.clone()).font(type_::BODY).color(p.text).wrap())
                .children((!held.files.is_empty()).then(||text(composer::attachment_label(held.files.len())).font(type_::LABEL).color(p.muted)))
                .child(apart(||crate::look::controls::ghost_button(&l,"Put back in the box").key("named-project-send-restore")
                    .on_press_tx(move |s:&mut State,tx|crate::named_project_send::restore(s,tx,handle)))));
        }
        if let Some((held, handle)) = crate::send_away::unanswered_here(s) {
            let files = held.files.as_ref().map_or(0, Vec::len);
            composer_stack = composer_stack.child(col().key("send-unanswered").w_full()
                .child(text("Your message may already have been sent. Check the conversation before pressing Send again.").font(type_::LABEL).color(p.amber).wrap())
                .child(text(held.words.clone()).font(type_::BODY).color(p.text).wrap())
                .children((files > 0).then(|| text(composer::attachment_label(files)).font(type_::LABEL).color(p.muted)))
                .child(row().center_y()
                    .child(apart(|| crate::look::controls::ghost_button(&l, "Put back in the box").key("send-unanswered-restore")
                        .on_press_tx(move |s: &mut State, tx| crate::send_away::put_back_unanswered(s, tx, handle))))
                    .child(apart(|| crate::look::controls::ghost_button(&l, "Discard").key("send-unanswered-discard")
                        .on_press(move |s: &mut State| { crate::send_away::forget_unanswered(s, handle); })))));
        }
        if let Some(held) = apart(|| crate::compare_view::held_launch_panel(s,p)) {
            composer_stack = composer_stack.child(held);
        }
        if let Some(note) = crate::claude_cloud_panel::pending_note(s) {
            composer_stack = composer_stack.child(apart(|| composer_notice(p, "claude-cloud-start-note", note, &crate::look::icons::FILE, false)));
        }
        let missing_model = crate::failure_offers::missing_composer_model(s);
        let refused=crate::send_away::refusal(s);
        let note=refused.or(s.draft_return_note.as_ref()).or(s.composer_note.as_ref());
        if let Some(note)=note && !crate::failed_turn_cards::persistence_start_here(s) {
            // A known send refusal speaks as a failure. A draft transfer or a
            // plain host note is a fact, not an unsuccessful send.
            let retry = crate::send_away::first_retry(s);
            let failure=refused.is_some() || retry.is_some() || note.starts_with("Not sent:") || s.send_refusal.as_ref() == Some(note) || s.refused_notes.contains(note);
            let icon=if failure {&crate::look::icons::SHIELD}else{&crate::look::icons::FILE};
            composer_stack = composer_stack.child(apart(|| {
                composer_notice(p, "composer-refusal", note, icon, failure).children(retry.map(|receipt| {
                    crate::rerun_note::press(&l, Some(&crate::look::icons::PLAY), "Send again", false)
                        .key("first-send-again")
                        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                            if crate::send_away::first_retry(s).as_ref() == Some(&receipt) {
                                submit_composer(s, tx, false);
                            }
                        })
                }))
            }));
        }
        let effective_runtime = picked
            .and_then(|p| p.runtime.as_deref())
            .unwrap_or(runtime);
        let effective_model = picked
            .map(|p| p.model.as_str())
            .or(fresh_model)
            .or(teammate.model.as_deref())
            .or_else(|| current.and_then(|a| a.model.as_deref()));
        if note.is_none() && effective_runtime == "claude"
            && id != LEDGER_TARGET
            && s.teammate_connectors.get(&id).is_none_or(Vec::is_empty)
            && !s.connector_names.is_empty()
            && !s.draft.text.trim().is_empty()
            && let Some(named) =
                locust_core::connectors_off::connector_mentioned(&s.draft.text, &s.connector_names)
        {
            composer_stack = composer_stack.child(composer_notice(
                p,"connectors-off-hint",
                &locust_core::connectors_off::connectors_off_hint(&teammate.name,&named),
                &crate::look::icons::PLUG,false,
            ));
        }
        let oc_models = s
            .models
            .get(&id)
            .or_else(|| s.models.get(CARRY_TARGET))
            .and_then(|agents| agents.iter().find(|a| a.runtime == "opencode"))
            .map(|a| a.models.as_slice())
            .unwrap_or(&[]);
        if note.is_none() && let Some(dropped_id) = effective_model
            && locust_core::connectors_off::dropped_free_model(
                effective_runtime,
                Some(dropped_id),
                oc_models,
            )
            && crate::free_offer::limit_replacement(s, chrono::Utc::now().timestamp_millis()).is_none()
            && let Some(next_id) = locust_core::connectors_off::free_start_model(
                effective_runtime,
                oc_models,
                &free_models_answered_here(s),
                &std::collections::HashSet::new(),
            )
        {
            // The saved teammate, not this conversation's header, which names its last run's model: the switch writes
            // the teammate's own route.
            let on_teammate = id != LEDGER_TARGET && s.teammates.iter().find(|mate| mate.id == id).is_some_and(|mate|
                mate.runtime.as_deref() == Some(effective_runtime) && mate.model.as_deref() == Some(dropped_id));
            let next_display = locust_core::connectors_off::opencode_model_display_name(&next_id);
            let banner_text = s
                .dropped_problem
                .as_ref()
                .filter(|(m, _)| m == dropped_id)
                .map(|(_, t)| t.clone())
                .unwrap_or_else(|| {
                    format!(
                        "OpenCode no longer offers {}.",
                        locust_core::connectors_off::opencode_model_display_name(dropped_id)
                    )
                });
            let button_label = if on_teammate {
                format!("Switch {} to {next_display}", teammate.name)
            } else {
                format!("Switch to {next_display}")
            };
            let switch_id = id.clone();
            let switch_box = conversation_draft_key(s);
            let switch_visit = s.page_visit;
            let dropped_key = dropped_id.to_owned();
            let next_model = next_id;
            composer_stack = apart(|| composer_stack.child(
                row()
                    // Composer.tsx:1815–1819, shell.css:8640–8651,8662–8681.
                    // The composer stack already supplies the notice's eight-point
                    // bottom margin; keep the visible card itself a CSS border box.
                    .key("model-dropped-offer").role("status").live_region(rune::LiveRegion::Polite)
                    .w_full().flex_wrap()
                    .gap(l.t.px("space-4"))
                    .px(l.t.px("space-5")).py(l.t.px("space-4"))
                    .radius(l.t.px("radius-button")).border(1.0, l.c("border-card")).border_layout()
                    .center_y()
                    .child(crate::look::controls::glyph(&l, &crate::look::icons::ROUTE, 13.0, Some(l.c("text-muted"))).key("model-dropped-mark"))
                    .child(
                        text(banner_text).key("model-dropped-words")
                            .font(type_::BODY)
                            .color(l.c("text-muted"))
                            .grow(1.0).flex_basis(type_::BODY.size * 16.0).min_w(0.0)
                            .wrap(),
                    )
                    .child(
                        crate::look::controls::button(&l,&button_label,crate::look::controls::Tone::Neutral,false)
                            .h(28.0).shrink_weight(0.0)
                            .key("model-dropped-switch")
                            .on_press(move |s: &mut State| {
                                if s.page_visit != switch_visit || conversation_draft_key(s) != switch_box {
                                    return;
                                }
                                s.dropped_problem = None;
                                if !on_teammate {
                                    pick_composer_model(
                                        s,
                                        &switch_id,
                                        TurnPick {
                                            runtime: Some("opencode".into()),
                                            model: next_model.clone(),
                                            effort: None,
                                            account: None,
                                        },
                                    );
                                    return;
                                }
                                let saved = s
                                    .data
                                    .as_ref()
                                    .ok_or_else(|| {
                                        "Native data folder could not be determined.".to_owned()
                                    })
                                    .and_then(|store| people::change_teammate(store, &switch_id, "That teammate is not in Locust any more.",
                                        |entry| entry["route"]["model"] = serde_json::json!(next_model)));
                                match saved {
                                    Ok(()) => {
                                        // The conversation's recorded route remains the old model.
                                        // Like App.tsx:6514–6516, after saving the teammate
                                        // switch the actual next-send route as well.
                                        pick_composer_model(s, &switch_id, TurnPick {
                                            runtime: Some("opencode".into()),
                                            model: next_model.clone(),
                                            effort: None,
                                            account: None,
                                        });
                                        if let Some(mate) =
                                            s.teammates.iter_mut().find(|t| t.id == switch_id)
                                        {
                                            mate.model = Some(next_model.clone());
                                        }
                                    }
                                    Err(problem) => {
                                        s.dropped_problem = Some((dropped_key.clone(), problem));
                                    }
                                }
                            }),
                    ),
            ));
        } else if let Some(why) = missing_model {
            let source = (conversation_draft_key(s), s.page_visit, id.clone());
            composer_stack = composer_stack.child(apart(|| {
                composer_notice(p, "missing-model-offer", &why, &crate::look::icons::ROUTE, false)
                    .child(crate::look::controls::button(&l, "Choose another model", crate::look::controls::Tone::Neutral, false)
                        .key("missing-model-picker")
                        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                            if conversation_draft_key(s) == source.0 && s.page_visit == source.1
                                && crate::failure_offers::missing_composer_model(s).as_deref() == Some(why.as_str())
                            {
                                crate::failure_offers::choose_model(s, tx, source.2.clone());
                            }
                        }))
            }));
        }
        if blocked.is_some() && s.scene_popup == ComposerScenePopup::Blocked {
            composer_stack = composer_stack.child(
                text(blocked.unwrap_or("").to_owned())
                    .font(type_::LABEL)
                    .color(p.amber)
                    .w_full()
                    .wrap(),
            );
        }

        if let Some(banner) = pull_request_chip::news_banner(s, p) {
            composer_stack = composer_stack.child(banner);
        }


        // The box, then the chips under it: the mode and the folder on the left, the model on the right (Electron's
        // `.lc-composer__box` and its footer row).
        let mode_runtime = runtime;
        let mode_now = target.mode(s, mode_runtime);
        // Your own agent's chip says the mode it was set to from its own (Composer.tsx:2624 says the mode in force).
        let own_mode = own_mode_chosen(mode_runtime);
        // While models are being picked the chip is the comparison's (Composer.tsx:2647-2657).
        let compare_mode = crate::compare_view::comparison_mode_words(s);
        // A chat in Codex Cloud has no mode of Locust's: the chip says where it works, and nothing is picked there.
        let in_cloud = compare_mode.is_none() && crate::cloud_tasks::in_codex_cloud(s);
        let mode_word = compare_mode.as_ref().map(|(word, _)| *word)
            .or(in_cloud.then_some(crate::cloud_tasks::CHIP))
            .unwrap_or_else(|| own_mode.as_deref().unwrap_or(locust_core::mode_facts::fact(&mode_now).chip));
        let has_connectors = s.connectors.connectors.as_ref().is_some_and(|c| !c.is_empty());
        let mode_tip = compare_mode.as_ref().map(|(_, said)| said.clone())
            .or_else(|| in_cloud.then(|| crate::cloud_tasks::CHIP_TIP.to_owned()))
            .or_else(|| locust_core::mode_facts::connectors_note(mode_runtime, &mode_now, has_connectors))
            .unwrap_or_else(|| "Permission mode".to_owned());
        // Where the turn runs: the conversation's own folder once it has one (native::resolve_run_folder), else where
        // native::folder_for starts a new one: the teammate's own folder, else the one Locust has open.
        let (recorded_folder, for_new) = conversation_folders(s, Some(teammate));
        let chosen = if target.conversation.is_some() { recorded_folder } else { for_new.clone() };
        let (run_folder, refusal) = chip_folder(&chosen);
        let folder = run_folder.as_deref();
        // KNOWN-DIFFERENCES (Big Brother, 2 Dec): when the conversation runs elsewhere than a new one would start, the
        // hover names both; Electron's chip names only the window's folder.
        let new_folder = chip_folder(&for_new).0.filter(|new| Some(new.as_str()) != folder);
        let home = locust_core::home_folder::text();
        let system = std::env::var("SystemRoot").ok();
        // Composer.tsx:2618 `disabled={running || ...}`: no mode is chosen while a turn runs; it keeps the muted ink
        // (`.lc-control:disabled`, shell.css:9153-9156).
        // The mode of a comparison on screen is that comparison's, and fixed (Composer.tsx:1142-1147).
        let mode_locked = in_cloud || composer_running(s) || crate::compare_view::asked(s).is_some();
        let slots = crate::compare_view::composer_slots(s, &l, narrow);
        let footer = apart(|| {
        let mut mode_btn = crate::look::controls::composer_footer_chip(&l, None, mode_word, !in_cloud, 6.0, s.mode_chip_hover && !mode_locked)
            .key("mode-chip")
            .focusable(!mode_locked)
            .expanded(s.mode_menu)
            .on_hover_change(|s: &mut State, over, _| s.mode_chip_hover = over)
            .role("button")
            .label(format!("Mode: {}", compare_mode.as_ref().map(|(word, _)| *word)
                .or(in_cloud.then_some(crate::cloud_tasks::CHIP))
                .unwrap_or_else(|| own_mode.as_deref().unwrap_or(locust_core::mode_facts::fact(&mode_now).name))))
            .disabled(mode_locked);
        if !mode_locked {
            mode_btn = mode_btn.on_press(|s: &mut State| {
                let open = !s.mode_menu;
                close_composer_menus(s);
                s.mode_menu = open;
            });
        }
        // A chip per model in the route chip's place while a comparison is set up (Composer.tsx:2790). Then this group
        // gives way too, and the folder is its icon alone (shell.css:25226,25230–25243).
        let comparing_slots = slots.is_some();
        let mut right = row().center_y().min_w(0.0).gap(2.0)
            // ContextRing.tsx: how full the model's context is, a ring just before the model chip.
            .children(context_ring::control(s, p).map(|ring| row().pr(l.t.px("space-2")).child(ring)))
            .child(slots.unwrap_or(chip));
        if comparing_slots {
            right = right.shrink();
        }
        let mut under = row().key("composer-footer").w_full().center_y().justify_between().gap(8.0).px(8.0);
        // Cmd and + in a small window leave a box where the two groups do not fit side by side. The second one then goes
        // under the first, still at the right (as shell.css:9014-9037 has it for the buttons in the box), and never over it.
        let stack_footer = tight && !comparing_slots && cx.is_some_and(|cx|cx.view_zoom()>1.0);
        if tight && !comparing_slots {
            under = under.flex_wrap();
            right = if stack_footer {right.w_full().justify_end()} else {right.grow_from_content(1.0).justify_end()};
        }
        // shell.css:25125–25140: the under-box row has 8px side insets and two groups with 2px between controls.
        let left = row().center_y().min_w(0.0).shrink().gap(2.0);
        let left = if stack_footer { left.w_full().flex_wrap() } else { left };
        under
            .child(left
                .child(crate::compare_view::composer_mode_chip(s, &l))
                .child(crate::hover::tip(s, &l, "mode-chip-tip", &mode_tip, el().child(mode_btn)))
                .child(
                    // shell.css:13375–13387: the anchor gives ground, but
                    // leaves the folder icon its seat even when its words go.
                    row().key("composer-folder-anchor").center_y().shrink().min_w(30.0)
                        .motion(rune::Spring::NONE).child(
                        folder_chip(&l, folder, home.as_deref(), cfg!(windows), system.as_deref(), refusal.as_deref(),
                            new_folder.as_deref(), s.folder_chip_hover, narrow || comparing_slots)
                            .expanded(s.reference_menu)
                            .focusable(true)
                            .on_hover_change(|s: &mut State, over, _| s.folder_chip_hover = over)
                            .on_press(|s: &mut State| {
                                let open = s.reference_menu;
                                close_composer_menus(s);
                                s.reference_menu = open;
                                crate::reference_chips::toggle_folder_menu(s);
                            }),
                    ),
                ))
            .child(right)
        });
        if let Some(note) = crate::link_open::note(s, &l) {
            composer_stack = composer_stack.child(note);
        }
        if let Some(list) = crate::issue_list::view(s, p) {
            composer_stack = composer_stack.child(list);
        }
        if let Some(form) = crate::claude_cloud_panel::start_form(s, p) {
            composer_stack = composer_stack.child(form);
        }
        composer_stack = apart(|| composer_stack
            .children(crate::update_banner::view(s, p))
            .children(crate::handoff_divider::composer_omissions(s, teammate, p))
            .children(target.ledger.and_then(|_| crate::edit_message::line(s, p))));
        // Composer.tsx:2142–2224; the reference, tagged and page-point rows
        // precede the one wrapping attached row. Give back the surrounding
        // composer's 8pt gap: these trays have their own CSS margins.
        if let Some(chips) = crate::reference_chips::view(s, &l, teammate) {
            composer_stack = composer_stack.child(chips.mb(-COMPOSER_ROW_GAP));
        }
        if !s.tagged.is_empty() { composer_stack = apart(|| {
            // Composer.tsx:2144–2165; shell.css:13789–13814.
            let mut tags = row().key("composer-tagged").w_full().gap(l.t.px("space-2")).px(12.0).pt(8.0).mb(-COMPOSER_ROW_GAP)
                .flex_wrap().center_y().role("group").label("Tagged");
            for id in &s.tagged {
                let name = s
                    .teammates
                    .iter()
                    .find(|t| t.id == *id)
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "Someone".to_owned());
                let tid = id.clone();
                let drawn_target = conversation_draft_key(s);
                let untag = format!("Untag {name}");
                tags = tags.child(
                    el().py(3.0).px(8.0)
                        .radius(crate::look::shape::COMPOSER_TAGGED_CHIP)
                        .fill(l.c("bg-raised-2")).border(1.0, l.c("border-strong")).border_layout()
                        .hover_border(l.c("lime-border-strong")).focus_ring(2.0, 2.0, l.c("lime-border-strong"))
                        .role("button").focusable(true).label(untag.clone()).help(untag)
                        .key(format!("untag-{id}"))
                        .child(text(format!("@{name} ×")).font(type_::BODY.mono()).color(l.c("text-primary")))
                        .on_press(move |s: &mut State| {
                            if conversation_draft_key(s) == drawn_target {
                                s.tagged.retain(|t| t != &tid);
                            }
                        }),
                );
            }
            let note = if crate::pages::is(s, crate::pages::Page::Home) {
                "this goes to them"
            } else {
                "they are sent this too, each in a conversation of their own"
            };
            composer_stack.child(tags.child(text(note).font(type_::BODY).color(l.c("text-muted")).wrap()))
        }); }

        if let Some(points) = crate::page_points_ui::chips(s, p) {
            composer_stack = composer_stack.child(points.mb(l.t.px("space-2") - COMPOSER_ROW_GAP));
        }
        // Composer.tsx:2175,2190–2218; shell.css:13816–13914. Each
        // attachment wraps within the row and its own path yields before the
        // action. Unlike Electron, as Claude and ChatGPT do (Big Brother, 26 Dec: yes): a press on
        // the file opens it, a checked press of its own; only the x takes it out of the message. The x is pressed
        // anywhere in the tile's last 24 points, as tall as the tile, and lights up alone.
        if !s.attached.is_empty() || !s.diff_notes.waiting.is_empty() { composer_stack = apart(|| {
            let mut chips = row().gap(l.t.px("space-2")).flex_wrap().w_full()
                .px(l.t.px("space-2")).mb(l.t.px("space-2") - COMPOSER_ROW_GAP).key("composer-attachments").role("group")
                .label(if s.attached.is_empty() { "Notes on changes attached".to_owned() }
                    else { format!("{} attached", composer::attachment_label(s.attached.len())) })
                .children(crate::diff_notes_ui::tile(s, p));
            for (at, path) in s.attached.iter().enumerate() {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                let picked=path.clone();
                let drawn_target=conversation_draft_key(s);
                let drawn_workspace=crate::composer_wiring::attachment_workspace(s);
                let picture_workspace=crate::activity_drawers::foot_workspace(s).map(std::path::PathBuf::from);
                let thumbnail=(locust_core::image_files::is_image_path(path) && picture_workspace==drawn_workspace)
                    .then(|| crate::step_pictures::thread_picture(s,path)).flatten()
                    .and_then(|image| {
                        let [w,h]=image.size()?;
                        let (w,h)=(w.max(1) as f32,h.max(1) as f32);
                        let scale=(40.0/w).max(40.0/h);
                        let (w,h)=(w*scale,h*scale);
                        let radius=crate::look::shape::THREAD_VIEW_ATTACHMENT_CHIP;
                        Some(el().key(format!("attachment-image-{path}")).size(40.0,40.0).shrink_weight(0.0)
                            .radius(radius).clip_rounded(radius)
                            .child(el().absolute((40.0-w)/2.0,(40.0-h)/2.0).size(w,h).pixels(image.pixels())))
                    });
                let has_thumb=thumbnail.is_some();
                let face=if crate::pdf::is_pdf_path(path) {
                    crate::pdf_pages_ui::card(s,path,p)
                } else {
                    row().gap(l.t.px("space-2")).center_y().min_w(0.0).shrink()
                        .child(thumbnail.unwrap_or_else(||crate::look::controls::glyph(&l,&crate::look::icons::FILE,13.0,Some(l.c("text-secondary")))))
                        .child(text(name).font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-secondary"))
                            .group_color(l.c("text-primary")).min_w(0.0).shrink().truncate())
                };
                let opening=path.clone();
                let open_target=drawn_target.clone();
                let open_workspace=drawn_workspace.clone();
                // Composer.tsx:2191–2217; shell.css:13844–13866.
                // A completed copy receipt, not the path's spelling, owns the fact.
                let copied=drawn_target.as_deref().zip(drawn_workspace.as_deref())
                    .is_some_and(|(key,folder)|s.drafts.copied_in(key,folder,path));
                let why=if copied {format!("{path} — copied into {} so your teammate can read it.",locust_core::attachments::ATTACHMENT_DIR)}
                    else {path.clone()};
                let fact=copied.then(||row().key(format!("attachment-copied-{path}")).center_y().gap(4.0)
                    .ml(2.0).pl(l.t.px("space-2")).shrink_weight(0.0)
                    .border_sides([0.0,0.0,0.0,1.0],l.c("border-control")).border_layout()
                    .child(crate::look::controls::glyph(&l,&crate::look::icons::COPY,10.0,Some(l.c("text-muted"))))
                    .child(text("copied in").font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted")).single_line()));
                let show=move |s:&mut State,_:&mut Tx| {
                    if conversation_draft_key(s)==open_target && s.attached.contains(&opening)
                        && crate::composer_wiring::attachment_workspace(s)==open_workspace {
                        crate::reply_actions::open_file_in(s,crate::reply_actions::FileTarget{path:opening.clone(),start:0,end:0},open_workspace.as_deref());
                    }
                };
                let open=row().key(format!("open-attachment-{path}")).shrink().min_w(0.0).center_y().py(4.0)
                    .gap(l.t.px("space-2")).hover_group()
                    .role("button").label(format!("Open {path}")).help(why.clone()).focusable(true)
                    .child(face).children(fact)
                    .on_key(sidebar::enter_on_conversation_button(show.clone())).on_press_tx(show);
                // Where the keyboard goes when this one is taken off: the file after it, else the one before, else the words.
                let then=s.attached.get(at+1).or_else(||at.checked_sub(1).and_then(|before|s.attached.get(before)))
                    .map_or_else(||"composer".to_owned(),|other|format!("remove-attachment-{other}"));
                let take_off=move |s:&mut State,tx:&mut Tx| {
                    if conversation_draft_key(s)==drawn_target && s.attached.contains(&picked) {
                        s.attached.retain(|held|held!=&picked);
                        if let Some(key)=&drawn_target{s.drafts.forget_copy(key,&picked);}
                        tx.focus_key(then.clone());
                    }
                };
                let remove=row().key(format!("remove-attachment-{path}")).center_y().w(ATTACHMENT_REMOVE_WIDTH).min_h(24.0).pl(2.5)
                    .shrink_weight(0.0).hover_group()
                    .role("button").focusable(true)
                    .label(if copied {format!("Remove {path}, copied into the workspace")}else{format!("Remove {path}")})
                    .help(if copied {format!("{why} Click to remove.")}else{format!("{path} — click to remove")})
                    .child(crate::look::controls::glyph(&l,&crate::look::icons::CLOSE,11.0,Some(l.c("text-muted"))).group_color(l.c("text-primary")))
                    .on_key(sidebar::enter_on_conversation_button(take_off.clone())).on_press_tx(take_off);
                chips=chips.child(row().key(format!("attachment-tile-{path}")).max_w(260.0).min_w(0.0).shrink()
                    .gap(l.t.px("space-2")).items_stretch().pl(if has_thumb {4.0}else{8.0})
                    .radius(l.t.px("radius-control")).fill(l.c("bg-raised-2")).border(1.0,l.c("border-control")).border_layout()
                    .hover_border(l.c("border-strong")).child(open).child(remove));
            }
            composer_stack.child(chips)
        }); }

        composer_stack = apart(|| composer_stack
            .child(
                // shell.css:25131: four pixels from the box to the row of quiet controls.
                col().key("composer-form-layout").w_full().gap(4.0).child(crate::window_glass::liquid_composer(s, p.dark, crate::look::controls::composer_box(&l)).key("composer-box")
                    // Composer.tsx:1387–1396: a press on the box itself (its
                    // text field and actionable children own their own presses)
                    // focuses the field at the end, unless typing is disabled.
                    .on_press_tx(|s: &mut State, tx| {
                        if !(composer_running(s) && queue_front(s).is_some()) {
                            let end = s.draft.text.len();
                            s.draft.set_selection(end, end);
                            tx.focus_key("composer");
                        }
                    }).role("group").cursor(rune::Cursor::Text) // shell.css:8707
                    // The + in a slot as tall as the send, so on the last line both share the line's centre.
                    .child(row().h(crate::look::controls::SEND_SIZE).center_y().child(plus_seat(s, &l)))
                    .child(composer)
                    .child(
                        row().key("composer-voice-send").gap(12.0).center_y()
                            .children(crate::voice_panel::controls(s, p))
                            // Composer.tsx:2315–2346,2375–2410 swaps these branches,
                            // with no presence transition between Stop, Queue and Send.
                            .child(button.transition(rune::Transition::none()).instant_changes()),
                    ))
                    .child(footer),
            ));
        overlays.extend(crate::voice_panel::mic_notice(s, p));
        overlays.extend(crate::reference_chips::folder_menu(s, &l));
        overlays.extend(crate::compare_view::comparison_effort_menu(s, &l));
        if let Some(menu) = crate::compare_view::composer_picks_row(s, &l) {
            // `.lc-picker { bottom: calc(100% + 10px); right: 0 }`, over the slots or the route chip (Composer.tsx:2800,2925).
            let over = if crate::compare_view::checklist_open(s) { "model-chip" } else { "compare-slots" };
            overlays.push(menu.key("compare-model-picker").anchored(over, rune::Side::Top, rune::Align::End, PICKER_GAP));
        }
        if s.mode_menu && !in_cloud {
            // Composer.tsx:2544,2577: one or the other, over the same chip.
            overlays.push(if crate::compare_view::comparing(s) {
                let _ = s.mode_digit_menu.replace(Some(ModeDigitMenu::Comparison));
                crate::compare_view::comparison_mode_menu(s, &l)
            } else {
                mode_menu(s, &l, teammate, &mode_now)
            });
        }
        if let Some(menu) = context_ring::menu(s, p) {
            // Composer.tsx:2721–2751 nests this under the ring's anchor. shell.css:13369–13373,
            // 13389–13400,18270–18275: right edges meet, with space-4 above the ring, out of flow.
            composer_stack = composer_stack.child(
                menu.anchored_fit("context-ring", rune::Side::Top, rune::Align::End, l.t.px("space-4")),
            );
        }
        if let Some(cmenu) = crate::compare_view::composer_mode_menu(s, &l) {
            overlays.push(cmenu);
        }
        if plus_is_open(s) {
            overlays.push(plus_menu(s, &l, teammate));
        }

        // Home sits above the message box, which stays at the window's foot (Electron: FirstLaunch in App's thread
        // column, the composer under it). Drawing Home in place of the whole column left no message box (live hour).
        let above = if crate::home_panel::workroom_home(s) {
            Some(crate::home_panel::home_view(s, p))
        } else {
            crate::compare_view::on_screen(s).map(|_| crate::compare_view::view(s, p))
        };
        if let Some(above) = above {
            return col()
                .grow(1.0)
                .shrink()
                .h_full()
                .child(menus_press_away(s))
                .child(above)
                // App.tsx:10758,10837–10838: full main-column diagnostic, then the composer.
                .children(keychain_note())
                .child(column(picker, width))
                .child(column(composer_stack, width))
                .children(overlays);
        }
        col()
            .grow(1.0)
            .shrink()
            .h_full()
            .child(menus_press_away(s))
            // App.tsx:10088-10144: the start screen takes the whole workroom, with no header; its browser and
            // terminal buttons move to the title bar (main.rs, TitleBar.tsx:36-38).
            .children((!start_screen_shown(s)).then(|| {
                let owner = shown_header_owner(s, teammate);
                // Workroom header box: Electron shell.css:569–579; --lc-space-5 is 12px (tokens.css:577).
                let identity = row()
                    .w_full()
                    .h(60.0)
                    .px(20.0)
                    .gap(12.0)
                    .fill(l.c("bg-chrome"))
                    .center_y()
                    .window_drag()
                    .border_sides([0.0, 0.0, 1.0, 0.0], p.hairline)
                    .child(if let Some(owner) = owner {
                        // App.tsx:10166–10188: the owner hears the composer; their
                        // face and presence dot both use the shown run’s status,
                        // not the status of a different run by the same teammate.
                        let status = crate::teammate_faces::workroom_owner_view(s, owner);
                        crate::look::faces::bot_face(s, "thread-header-face", &owner.id, 40.0,
                            crate::look::faces::BotFaceOpts {
                                // TeammateBot.tsx:369 receives hopsWhenDone=false here.
                                activity: if status.activity == locust_core::bot_rig::FaceActivity::Done {
                                    locust_core::bot_rig::FaceActivity::Idle
                                } else {
                                    status.activity
                                },
                                presence: crate::teammate_faces::presence_dot(&status),
                                hears: true,
                                ..Default::default()
                            }, &l)
                            .key("thread-header-face")
                    } else {
                        // A conversation no teammate owns wears the plain chat's pearl ghost, 32 (App.tsx
                        // `<AgentAvatar size={32} />`), as its replies do: never a face made up from its id.
                        let plain = crate::messages::plain_chat_look();
                        crate::look::faces::face(s.image_cache.as_deref(), LEDGER_TARGET, "", Some(&plain), 32.0, s.settings_panel.settings.terminal_faces, &l)
                            .key("thread-header-plain-face")
                    })
                    .child(conversation_header_identity(s, teammate, owner, &l, cx));
                if stacked_header && actions.is_some() {
                    col().key("thread-header").w_full()
                        .child(identity)
                        .children(actions.map(|a|a.w_full().scroll_x().px(20.0)))
                } else {
                    identity.key("thread-header").children(actions)
                }
            }))
            .children(crate::exchange_strip::view_in(s, p, cx))
            .children(compare_view::kept_in_conversation(s, p))
            .child(transcript_box)
            .child(if let Some(cap)=cx.filter(|cx|cx.view_zoom()>1.0)
                .and_then(|cx|Some((cx.layout_with("app-panes",|r|r[3])?
                    -cx.layout_with("thread-header",|r|r[3]).unwrap_or(0.0)
                    -cx.layout_with("composer-column",|r|r[3])?-40.0).max(24.0))) {
                terminal_panel::commands_with_cap(s,p,Some(cap))
            } else {terminal_panel::commands(s,p)})
            .child(commit_panel::view(s, p).map_or_else(row, |panel| row().w_full().px(24.0).pb(8.0).child(panel)))
            .children(crate::row_notices::view(s, p))
            .children(keychain_note())
            .child(column(picker, width))
            .child(column(composer_with_status(composer_stack, status, has_queued), width).key("thread-composer-layout"))
            .children(overlays)
    } else {
        col()
            .grow(1.0)
            .shrink()
            .h_full()
            .center()
            .padding(32.0)
            .child(
                text(s.status.clone())
                    .font(type_::BODY)
                    .color(p.status(s.status_tone))
                    .w_full()
                    .wrap(),
            )
            .children(crate::row_notices::view(s, p))
            .children(keychain_note())
    }
}

/// RoutePicker.tsx:684–696; shell.css:14189–14232. The fold is a full-width quiet
/// button, with a two-edged chevron and tabular mono count on its own tracks.
fn older_versions_fold(l: &crate::look::controls::Look, runtime: &str, suffix: &str, count: usize, open: bool) -> El {
    // .lc-picker__foldmark: the 1.5px right and bottom edges of a 5px border-box.
    static MARK: rune::Icon = rune::Icon {
        name: "picker-fold-edges",
        view: 5.0,
        body: r#"<path fill="currentColor" d="M3.5 0H5V5H0V3.5H3.5Z"/>"#,
    };
    let muted = l.c("text-muted");
    let hover = l.c("text-primary");
    let tween = crate::look::press::ease(crate::look::motion::PICKER_FOLD_HOVER_SECONDS);
    let count_font = type_::PICKER_FOLD_COUNT.tracking(
        l.t.raw("tracking-label-wide").trim_end_matches("em").parse::<f32>().unwrap_or_default()
            * type_::PICKER_FOLD_COUNT.size);
    row()
        .key(format!("picker-fold-{runtime}{suffix}"))
        .role("button")
        .label(format!("Older versions {count}"))
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .cursor(rune::Cursor::Pointer)
        .w_full()
        .gap(8.0)
        .pl(30.0)
        .pr(9.0)
        .py(6.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .hover_group()
        .hover(l.c("bg-selected"))
        .hover_motion(tween, tween)
        .child(crate::look::controls::glyph(l, &MARK, MARK.view, Some(muted))
            .key(format!("picker-fold-mark-{runtime}{suffix}"))
            .group_color(hover)
            .rotate(if open { std::f32::consts::FRAC_PI_4 } else { -std::f32::consts::FRAC_PI_4 })
            .rotate_motion(tween))
        .child(text("Older versions").key(format!("picker-fold-label-{runtime}{suffix}"))
            .font(type_::BODY).color(muted).group_color(hover))
        .child(text(count.to_string()).key(format!("picker-fold-count-{runtime}{suffix}"))
            .font(count_font).color(muted).group_color(hover))
        .on_press(toggle_older_versions)
        // RoutePicker.tsx:684–693 uses a browser button. Rune gives plain
        // buttons Space, but reserves Return for defaults unless handled here.
        .on_key(|s: &mut State, ev, tx| {
            if ev.key != rune::Key::Enter || ev.mods != rune::Mods::default() { return false; }
            if !tx.key_repeat() { toggle_older_versions(s); }
            true
        })
}

fn toggle_older_versions(s: &mut State) { s.older_models_open = !s.older_models_open; }

/// RoutePicker.tsx (`.lc-picker`): 420 wide on the raised fill with a strong edge and a menu shadow. Each agent's models
/// under its mark and name, one row per model (a dot, its name, the levels it takes, ACTIVE on the one in use), and the
/// level for the turn chosen at the foot, apart from the model, as Electron chose it ("effort being separate").
pub(super) fn model_picker(
    s: &State,
    l: &crate::look::controls::Look,
    id: &str,
    teammate: &Teammate,
    current: Option<&engine::Models>,
    model: &str,
    effort: Option<&str>,
    for_team: bool,
) -> El {
    let agents = s.models.get(id).map(Vec::as_slice).unwrap_or_default();
    model_picker_for(s, l, id, teammate, current, model, effort, agents, if for_team { PickerFor::Team } else { PickerFor::Turn })
}

/// What a row of the model picker does when it is pressed (RoutePicker.tsx `onSelect`, `compare`, `slot`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PickerFor {
    /// The route of the message box's next turn.
    Turn,
    /// The route the people panel starts teammates on.
    Team,
    /// A model of the comparison being set up.
    Compare(crate::compare_view::PickPlace),
}

/// How one row stands: its route in use, two lines or one, and, in a comparison, whether it can be picked and is.
struct RowLook {
    active: bool,
    plain: bool,
    can: bool,
    /// The checklist's box, ticked or not; `None` in every other list.
    ticked: Option<bool>,
}

pub(super) fn model_picker_for(
    s: &State,
    l: &crate::look::controls::Look,
    id: &str,
    teammate: &Teammate,
    current: Option<&engine::Models>,
    model: &str,
    effort: Option<&str>,
    agents: &[engine::Models],
    purpose: PickerFor,
) -> El {
    let for_team = purpose == PickerFor::Team;
    let comparing = match purpose { PickerFor::Compare(place) => Some(place), _ => None };
    let checklist = comparing == Some(crate::compare_view::PickPlace::Checklist);
    // .lc-picker__list (shell.css:14160–14164) with the shared thin auto scrollbar
    // (18077–18085). The track does not take the fold's width until the list overflows.
    let mut list = col().key("model-menu").w_full().max_h(330.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .auto_scrollbar_lane(crate::look::content_scrollbar(l.dark).strip())
        .padding(l.t.px("space-3"));
    if agents.is_empty() {
        let reading = picker_card(l, list.child(text("Reading the models…").font(l.ty.body).color(l.c("text-muted")).padding(10.0)), None);
        return crate::window_glass::frosted_surface(s, l.dark, reading);
    }
    let row_of = |label: String, detail: String, look: RowLook| -> El {
        let RowLook { active, plain, can, ticked } = look;
        let plain = plain && detail.is_empty();
        let dot = row().w(7.0).h(7.0).radius(crate::look::shape::THREAD_VIEW_MODEL_PICKER_MODEL_MENU).fill(l.c(if active { "lime-text" } else { "green-text" }));
        let mut r = row()
            .w_full()
            .gap(10.0)
            // `.lc-picker__row { padding: var(--lc-space-4) 9px }` (shell.css:14235).
            .py(l.t.px(if plain { "space-2" } else { "space-4" }))
            .px(PICKER_ROW_PAD_X)
            .center_y()
            .radius(l.t.px("radius-control"))
            // RoutePicker.tsx:603: `.lc-picker__check`, before the dot.
            .children(ticked.map(|ticked| crate::compare_view::pick_check(l, ticked)))
            .child(dot);
        // .lc-picker__text and .lc-picker__label (shell.css:14276–14294):
        // the name has at most 60% of the text seat, not of the window or
        // the row including its dot and tag. Keep the full name for the
        // row's own tooltip/choice; only its drawing gives way to detail.
        let mut words = row().grow(1.0).min_w(0.0).gap(10.0).center_y()
            .child(text(label).font(l.ty.control).color(l.c("text-primary"))
                .max_w_frac(0.6).truncate().shrink_weight(0.0));
        let spare = col().grow(1.0);
        if plain {
            r = r.min_h(PICKER_PLAIN_ROW_MIN_H);
            words = words.child(spare);
        } else {
            // .lc-picker__detail (shell.css:14296–14304) shrinks and ellipsizes; the tag stays in the row.
            words = words.child(spare.shrink().min_w(0.0).child(text(detail).font(l.ty.body)
                .color(l.c("text-muted")).shrink().truncate()));
        }
        r = r.child(words);
        if active {
            // Picking what to compare, the route in use is only named (RoutePicker.tsx:523 `!comparing`).
            if ticked.is_none() {
                r = r.fill(l.c("lime-tint")).border(1.0, l.c("lime-border"));
            }
            r = r.child(text("ACTIVE").font(l.ty.mono).color(l.c("lime-text")));
        }
        // `.lc-picker__row:disabled { opacity: 0.75 }`, and no hover (shell.css:14250–14262).
        r = if can { r.hover(l.c("bg-selected")) } else { r.opacity(0.75).disabled(true) };
        r.role("button").focusable(can)
    };
    // Presses of the rows a search leaves: Enter takes the one model left (RoutePicker.tsx:505–518).
    let presses: std::cell::RefCell<Vec<std::rc::Rc<dyn Fn(&mut State)>>> = Default::default();
    // Every row that can be pressed, Recent's too, top to bottom: a digit presses one (RoutePicker.tsx:456–471).
    let digit_rows: std::cell::RefCell<Vec<std::rc::Rc<dyn Fn(&mut State)>>> = Default::default();
    // Capture the source with the drawn rows. A later press from this menu cannot act on a reopened menu's new run.
    let handoff_source = (purpose == PickerFor::Turn && s.model_menu.as_deref() == Some(id)).then_some(s.handoff_menu.as_ref()).flatten();
    let effort = handoff_source.and(s.handoff_effort.as_deref()).or(effort);
    // RoutePicker.tsx lists the routes and nothing before them: the teammate's own model is its row in its group.
    let picked = (purpose == PickerFor::Turn && handoff_source.is_none()).then(|| composer_pick_for(s, id)).flatten();
    let needle = route_search_text(&s.model_query.text);
    let searching = !needle.is_empty();
    let policy = locust_core::org_policy::current();
    // With nothing picked, the box is on its conversation's last agent, which is not always the teammate's own.
    let on_the_chip = (purpose == PickerFor::Turn).then(|| composer_target(s)).flatten()
        .filter(|target| target.teammate.id == id)
        .map(|target| composer_route(s, &target).runtime);
    let active_runtime = handoff_source.map(|source| source.runtime.as_str())
        .or_else(|| picked.and_then(|p| p.runtime.as_deref()))
        .or(on_the_chip)
        .or(teammate.runtime.as_deref())
        .unwrap_or_else(|| default_composer_runtime(s));
    let active_account: Option<&str> = if let Some(source) = handoff_source {
        source.account.as_deref()
    } else {
        match picked.and_then(|p| p.account.as_ref()) {
            Some(explicit) => explicit.as_deref(),
            None => teammate.account.as_deref(),
        }
    };
    // A conversation nobody owns goes on with its own agent; one not started yet may start on any.
    let every_agent = for_team || comparing.is_some() || handoff_source.is_some()
        || composer_target(s).is_some_and(|target| target.ledger.is_none());
    // A route nobody chose marks no row; a compared model is always one that was.
    let marked = for_team || comparing.is_some() || picked.is_some() || active_account.is_some();
    // The record is news where models are ticked, and nowhere else (RoutePicker.tsx:535, App.tsx:4916).
    let record = if checklist { locust_core::compare::compare_record(&s.compare.compares) } else { Default::default() };
    // A model the person added runs on OpenCode and is listed as theirs (RoutePicker.tsx:236).
    let split: Vec<engine::Models> = agents.iter().flat_map(|agent| {
        let (own, offered): (Vec<_>, Vec<_>) = agent.models.iter().cloned().partition(|m| locust_core::own_models::is_own_route_model(&m.id));
        if own.is_empty() { return vec![agent.clone()]; }
        [offered, own].into_iter().filter(|models| !models.is_empty()).map(|models| engine::Models { models, ..agent.clone() }).collect()
    }).collect();
    let is_own_group = |agent: &engine::Models| agent.models.first().is_some_and(|m| locust_core::own_models::is_own_route_model(&m.id));
    let missing = |runtime: &str| s.settings_panel.agents.iter().flatten().any(|a| a.id == runtime && !a.installed && !a.checking);
    let mut groups: Vec<(&engine::Models, Option<&locust_core::agent_accounts::Account>)> = split
        .iter()
        .filter(|a| every_agent || id != LEDGER_TARGET || teammate.runtime.as_deref() == Some(a.runtime.as_str()))
        .map(|a| (a, None))
        .collect();
    if locust_core::org_policy::feature_refusal(Some(&policy), "accounts").is_none() {
        for acc in &s.agent_accounts.accounts {
            if let Some(agent) = agents
                .iter()
                .filter(|a| every_agent || id != LEDGER_TARGET || teammate.runtime.as_deref() == Some(a.runtime.as_str()))
                .find(|a| a.runtime == acc.agent.as_str())
            {
                groups.push((agent, Some(acc)));
            }
        }
    }
    let offered: Vec<String> = agents.iter()
        .filter(|a| every_agent || id != LEDGER_TARGET || teammate.runtime.as_deref() == Some(a.runtime.as_str()))
        .flat_map(|a| a.models.iter().filter(|m| locust_core::org_policy::model_allowed(Some(&policy), &a.runtime, Some(&m.id))).map(|m| format!("{}:{}", a.runtime, m.id)))
        .collect();
    let shortcuts = locust_core::recent_routes::shortcut_keys(&offered, &s.recent_route_keys);
    let needs_sign_in = |runtime: &str, account: Option<&locust_core::agent_accounts::Account>| {
        use locust_core::agents::{Auth, Probe};
        match account {
            Some(a) => a.state != locust_core::agent_accounts::AccountState::Ready,
            None => s.settings_panel.agents.iter().flatten().any(|a|
                a.id == runtime && (a.auth == Auth::Unauthenticated || a.status == Probe::AuthRequired)),
        }
    };
    let mut recent_header = false;
    for key in shortcuts {
        let Some((agent, m)) = agents.iter().find_map(|a| a.models.iter().find(|m| format!("{}:{}",a.runtime,m.id)==key).map(|m|(a,m))) else { continue };
        let label = format!("{} · {}", m.name, locust_core::carry_on::display_name(&agent.runtime));
        if searching && !route_search_text(&label).contains(&needle) { continue; }
        if !recent_header {
            list = list.child(text("Recent").font(l.ty.body).color(l.c("text-muted")).px(9.0).pt(12.0).pb(4.0));
            recent_header = true;
        }
        let detail = if s.limited_runtimes.contains_key(&agent.runtime) { "AT LIMIT".to_owned() } else { s.resolved_model_names.get(&key).cloned().unwrap_or_default() };
        let active = active_runtime == agent.runtime && active_account.is_none() && (picked.is_some() || comparing.is_some()) && model == m.id;
        let (target, choice, levels) = (id.to_owned(),m.id.clone(),m.efforts.clone());
        let runtime = Some(agent.runtime.clone());
        let keep = effort.map(str::to_owned);
        let runtime_default = agent.effort.clone();
        let drawn_source = handoff_source.cloned();
        if let Some(place) = comparing {
            // RoutePicker.tsx:521–533: a shortcut follows every rule its own row does.
            let route = crate::compare_view::ComparePick {
                runtime: agent.runtime.clone(), model: m.id.clone(), account: None, effort: None,
                label: Some(locust_core::route_rows::picker_row_label(&agent.runtime, &m.id, &m.name,
                    s.resolved_model_names.get(&key).map(String::as_str))),
            };
            let refused = crate::compare_view::pick_refusal(s, place, &route);
            let row_key = format!("compare-recent-{key}");
            let signed_out = needs_sign_in(&agent.runtime, None);
            let not_here = missing(&agent.runtime);
            let can = refused.is_none() && !signed_out && !not_here;
            let tag = if not_here { Some("not installed") } else if signed_out { Some("sign in") } else { s.limited_runtimes.contains_key(&agent.runtime).then_some("at limit") };
            let look = RowLook { active, plain: false, can, ticked: crate::compare_view::ticked(s, place, &route) };
            let said = compared_row_label(&label, active && !checklist, tag, refused.as_deref());
            let mut drawn = row_of(label.clone(), detail, look).key(row_key.clone()).label(said);
            if let Some(ticked) = crate::compare_view::ticked(s, place, &route) { drawn = drawn.checked(ticked); }
            if can {
                let press: std::rc::Rc<dyn Fn(&mut State)> = std::rc::Rc::new(move |s: &mut State| crate::compare_view::choose_model(s, place, route.clone()));
                digit_rows.borrow_mut().push(press.clone());
                drawn = drawn.on_press(move |s: &mut State| press(s));
            }
            list = list.child(crate::hover::row_tip(s, l, &format!("{row_key}-tip"), refused.as_deref().unwrap_or(&label), drawn));
            continue;
        }
        // status.ts:1230: a shortcut is its row copied whole, so a signed-out agent's is not a button either.
        let can = !needs_sign_in(&agent.runtime, None) && !missing(&agent.runtime);
        let look = RowLook { active, plain: false, can, ticked: None };
        let said = compared_row_label(&label, active, if missing(&agent.runtime) { Some("not installed") } else if !can { Some("sign in") } else { s.limited_runtimes.contains_key(&agent.runtime).then_some("at limit") }, None);
        let drawn = row_of(label,detail,look).key(format!("recent-model-{}-{}",agent.runtime,m.id)).label(said);
        if !can {
            list = list.child(drawn);
            continue;
        }
        let press: std::rc::Rc<dyn Fn(&mut State)> = std::rc::Rc::new(move |s:&mut State| {
            let effort = locust_core::effort_levels::effort_after_route_change(keep.as_deref(), &levels, runtime_default.as_deref());
            apply_model_pick(s, &target, TurnPick {model:choice.clone(),effort,runtime:runtime.clone(),account:Some(None)}, for_team, drawn_source.as_ref());
            s.model_menu=None;
        });
        digit_rows.borrow_mut().push(press.clone());
        list = list.child(drawn.on_press(move |s: &mut State| press(s)));
    }
    // orderRouteRows: groups by what can run, alphabetical inside a band; inside a group the route in use, then what was
    // used, the flagships, the rest.
    let group_name_of = |agent: &engine::Models, acc: Option<&locust_core::agent_accounts::Account>| {
        let base = locust_core::carry_on::display_name(&agent.runtime);
        match acc {
            Some(a) => format!("{base} · {}", a.name),
            None if is_own_group(agent) => locust_core::route_rows::OWN_MODELS_GROUP.to_owned(),
            None => own_group_name(&agent.runtime, base),
        }
    };
    let mut route_rows: Vec<locust_core::route_rows::RouteRow> = Vec::new();
    for (agent, acc) in &groups {
        let acc_id = acc.map(|a| a.id.as_str());
        let tag = if needs_sign_in(&agent.runtime, *acc) {
            "SIGN IN"
        } else if s.limited_runtimes.contains_key(&locust_core::agent_accounts::usage_key(&agent.runtime, acc_id)) {
            "AT LIMIT"
        } else {
            "READY"
        };
        let is_active_group = active_runtime == agent.runtime && active_account == acc_id;
        for m in &agent.models {
            let active = is_active_group && marked && m.id == model;
            route_rows.push(locust_core::route_rows::RouteRow {
                key: format!("{}:{}", agent.runtime, m.id),
                group: group_name_of(agent, *acc),
                model: Some(m.id.clone()),
                tag: Some(if active { "ACTIVE".to_owned() } else { tag.to_owned() }),
            });
        }
    }
    let ordered = locust_core::route_rows::order_route_rows(&route_rows, &s.recent_route_keys);
    // Each row's place and each group's first place, read once.
    let mut places: HashMap<(&str, &str), usize> = HashMap::new();
    let mut group_first: HashMap<&str, usize> = HashMap::new();
    for (place, &i) in ordered.iter().enumerate() {
        places.insert((route_rows[i].group.as_str(), route_rows[i].key.as_str()), place);
        group_first.entry(route_rows[i].group.as_str()).or_insert(place);
    }
    let place_of = |group: &str, key: &str| places.get(&(group, key)).copied().unwrap_or(usize::MAX);
    groups.sort_by_cached_key(|(agent, acc)| group_first.get(group_name_of(agent, *acc).as_str()).copied().unwrap_or(usize::MAX));
    let mut any = false;
    for (agent, acc) in groups {
        let group_name = group_name_of(agent, acc);
        let own_group = is_own_group(agent);
        let mut matched: Vec<&engine::Model> = agent
            .models
            .iter()
            .filter(|m| locust_core::org_policy::model_allowed(Some(&policy), &agent.runtime, Some(&m.id)))
            .filter(|m| !searching || route_search_text(&format!("{group_name} {}", m.name)).contains(&needle))
            .collect();
        matched.sort_by_key(|m| place_of(&group_name, &format!("{}:{}", agent.runtime, m.id)));
        // Claude Code's older fixed versions, folded under its group (RoutePicker's fold): searched, they are rows.
        let older: Vec<(String, String, Vec<String>)> = if agent.runtime == "claude" && !agent.models.is_empty() {
            let now: Vec<String> = agent.models.iter().map(|m| m.name.clone()).collect();
            locust_core::models::claude_older_offered(&now)
                .into_iter()
                .filter(|(id, _, _)| locust_core::org_policy::model_allowed(Some(&policy), &agent.runtime, Some(id)))
                .collect()
        } else {
            Vec::new()
        };
        let older_models: Vec<engine::Model> = older.iter().map(|(id, name, efforts)| engine::Model { id: id.clone(), name: name.clone(), efforts: efforts.clone() }).collect();
        let (mut older_shown, mut older_folded): (Vec<&engine::Model>, Vec<&engine::Model>) = older_models
            .iter()
            .filter(|m| !searching || route_search_text(&format!("{group_name} {}", m.name)).contains(&needle))
            .partition(|m| searching || (active_runtime == agent.runtime && active_account == acc.map(|a| a.id.as_str()) && m.id == model));
        // RoutePicker.tsx:275–295 first orders the group's models (status.ts
        // orderRouteRows), then puts its older versions after the current ones.
        // Reuse the same ordering for the supplied rows; do not change the catalogue.
        let order_older = |rows: &mut Vec<&engine::Model>| {
            let features: Vec<_> = rows.iter().map(|m| locust_core::route_rows::RouteRow {
                key: format!("{}:{}", agent.runtime, m.id),
                group: group_name.clone(),
                model: Some(m.id.clone()),
                tag: None,
            }).collect();
            *rows = locust_core::route_rows::order_route_rows(&features, &s.recent_route_keys)
                .into_iter().map(|i| rows[i]).collect();
        };
        order_older(&mut older_shown);
        if s.older_models_open {
            order_older(&mut older_folded);
        }
        matched.extend(older_shown);
        if matched.is_empty() && older_folded.is_empty() {
            continue;
        }
        any = true;
        let acc_id = acc.map(|a| a.id.as_str());
        let is_active_group = active_runtime == agent.runtime && active_account == acc_id;
        let active_at = matched.iter().position(|m| is_active_group && marked && m.id == model);
        let (shown, hidden) = cap_rows(matched.len(), active_at, if searching { ROUTE_GROUP_LIMIT * 2 } else { ROUTE_GROUP_LIMIT });
        // A row says the model's name, spelled out when the catalogue's name is only its id (RoutePicker).
        let runtime_now = agent.runtime.clone();
        let earned_names = s.resolved_model_names.clone();
        let label_of = move |m: &locust_core::engine::Model| {
            let earned = earned_names.get(&format!("{runtime_now}:{}", m.id)).map(String::as_str);
            locust_core::route_rows::picker_row_label(&runtime_now, &m.id, &m.name, earned)
        };
        // `.lc-picker__group { padding: var(--lc-space-5) var(--lc-space-4) var(--lc-space-2); font-size:
        // var(--lc-text-mono-caption); font-weight: 600 }` (shell.css:14168).
        let mut group = row().gap(6.0).px(l.t.px("space-4")).pt(l.t.px("space-5")).pb(l.t.px("space-2")).center_y();
        // RoutePicker.tsx:661–664: no agent's mark on the person's own models.
        if !own_group && let Some(mark) = crate::look::controls::agent_mark(l, &agent.runtime, 12.0, l.c("text-muted")) {
            group = group.child(mark.key(format!("picker-group-mark-{}", agent.runtime)));
        }
        let group_type = rune::TextStyle { size: l.t.px("text-mono-caption"), weight: PICKER_GROUP_WEIGHT, line_height: 0.0, ..l.ty.body };
        list = list.child(group.child(text(group_name.clone()).key(if own_group { "picker-group-own".to_owned() } else { format!("picker-group-{}", agent.runtime) }).font(group_type).color(l.c("text-muted"))));
        let usage_key = locust_core::agent_accounts::usage_key(&agent.runtime, acc_id);
        let limit = s.limited_runtimes.get(&usage_key);
        let group_auth_required = needs_sign_in(&agent.runtime, acc);
        let group_missing = missing(&agent.runtime);
        // RoutePicker.tsx:521–565,669,696. Opened versions are ordinary
        // rows, with the same route label, account, detail, refusal indicator and hover.
        let draw_row = |m: &engine::Model| {
            let active = is_active_group && marked && m.id == model;
            // RoutePicker.tsx:535–540,580–585: a reset and own endpoint add information; a tag is separate.
            let own = s.own_models.models.iter().find(|own|
                locust_core::own_models::own_route_model(&own.own_id, &own.model) == m.id);
            let description = own.and_then(|own| {
                url::Url::parse(&own.base_url).ok().and_then(|endpoint| {
                    let host = endpoint.host_str()?;
                    let host = endpoint.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
                    Some(if own.chat_only { format!("Your model · {host} · chat only") } else { format!("Your model · {host}") })
                })
            }).or_else(|| locust_core::models::catalogue_description(&agent.runtime, &m.id));
            let resolved = s.resolved_model_names.get(&format!("{}:{}", agent.runtime, m.id)).map(String::as_str);
            let past = record.get(&format!("{}:{}", agent.runtime, m.id));
            let raw = limit.cloned().unwrap_or_else(|| locust_core::route_rows::row_detail(description.as_deref(), resolved, &m.efforts));
            let detail = match past {
                // RoutePicker.tsx:535–540: a model's own record, in place of what the catalogue says.
                Some((kept, compared)) => format!("kept {kept} of {compared}"),
                None if locust_core::route_rows::row_detail_repeats_heading(&raw, &group_name) => String::new(),
                None => raw,
            };
            let title = locust_core::route_rows::row_title(&m.name, description.as_deref(), resolved, &m.efforts);
            let (key, choice, levels) = (id.to_owned(), m.id.clone(), m.efforts.clone());
            let keep = effort.map(str::to_owned);
            let runtime_default = agent.effort.clone();
            // Always named, the teammate's own agent too: unnamed, the reply goes on with the conversation's last one.
            let runtime = Some(agent.runtime.clone());
            let account_pick = Some(acc.map(|a| a.id.clone()));
            let (row_label, row_key) = match acc {
                Some(a) => (format!("{} · {}", label_of(m), a.name), format!("model-{}-{}:{}", agent.runtime, m.id, a.id)),
                None => (label_of(m), format!("model-{}-{}", agent.runtime, m.id)),
            };
            let drawn_source = handoff_source.cloned();
            // In a comparison a row says why its model cannot join, and is not a button then (RoutePicker.tsx:526–553).
            let compared = comparing.map(|place| {
                let route = crate::compare_view::ComparePick {
                    runtime: agent.runtime.clone(), model: m.id.clone(), account: acc.map(|a| a.id.clone()), effort: None,
                    // App.tsx names a ticked account's model with its account; Composer.tsx:2809 names a chip's without.
                    label: Some(if checklist { row_label.clone() } else { label_of(m) }),
                };
                (place, crate::compare_view::pick_refusal(s, place, &route), route)
            });
            let refused = compared.as_ref().and_then(|(_, refused, _)| refused.clone());
            // status.ts:241–246, RoutePicker.tsx:550: an agent that is not signed in is listed and cannot be picked, in any
            // picker; an added account's rows can (RoutePicker.tsx:436).
            let can = refused.is_none() && !group_missing && !(group_auth_required && acc.is_none());
            let ticked = compared.as_ref().and_then(|(place, _, route)| crate::compare_view::ticked(s, *place, route));
            let row_key = match &compared {
                Some(_) => match acc {
                    Some(a) => format!("compare-slot-choice-{}:{}:{}", agent.runtime, m.id, a.id),
                    None => format!("compare-slot-choice-{}:{}", agent.runtime, m.id),
                },
                None => row_key,
            };
            let tip_key = format!("{row_key}-tip");
            // RoutePicker.tsx:547–555: an ordinary route is a named button
            // just as a compared route is. The name and state are said once.
            let said = compared_row_label(&row_label, active && !checklist,
                if group_missing { Some("not installed") } else if group_auth_required { Some("sign in") } else if limit.is_some() { Some("at limit") } else { None }, refused.as_deref());
            let mut drawn = row_of(row_label, detail, RowLook { active, plain: true, can, ticked }).key(row_key).label(said);
            if let Some(ticked) = ticked { drawn = drawn.checked(ticked); }
            if group_missing {
                drawn = drawn.child(text("NOT INSTALLED").font(l.ty.mono).color(l.c("text-muted")));
            } else if group_auth_required {
                drawn = drawn.child(text("SIGN IN").font(l.ty.mono).color(l.c("red-text")));
            } else if limit.is_some() {
                drawn = drawn.child(text("AT LIMIT").font(l.ty.mono).color(l.c("amber-text")));
            }
            let press: std::rc::Rc<dyn Fn(&mut State)> = match compared {
                Some((place, _, route)) => std::rc::Rc::new(move |s: &mut State| crate::compare_view::choose_model(s, place, route.clone())),
                None => std::rc::Rc::new(move |s: &mut State| {
                    // The level stays with the turn when the new model takes it; otherwise that model's default
                    // (effortAfterRouteChange), never nothing while it lists levels.
                    let effort = locust_core::effort_levels::effort_after_route_change(keep.as_deref(), &levels, runtime_default.as_deref());
                    apply_model_pick(s, &key, TurnPick { model: choice.clone(), effort, runtime: runtime.clone(), account: account_pick.clone() }, for_team, drawn_source.as_ref());
                    s.model_menu = None;
                }),
            };
            if can {
                presses.borrow_mut().push(press.clone());
                digit_rows.borrow_mut().push(press.clone());
                drawn = drawn.on_press(move |s: &mut State| press(s));
            }
            crate::hover::row_tip(s, l, &tip_key, refused.as_deref().unwrap_or(&title), drawn)
        };
        for m in shown.into_iter().map(|i| matched[i]) {
            list = list.child(draw_row(m));
        }
        // RoutePicker.tsx:679–696 puts the capped count before the fold.
        // Nothing dropped silently: a capped group says how many it holds back.
        if hidden > 0 {
            let said = format!(
                "{hidden} more {} {}",
                if hidden == 1 { "model" } else { "models" },
                if searching { "match · keep typing" } else { "· type to search them" }
            );
            list = list.child(text(said).font(l.ty.mono).color(l.c("text-muted")).pl(30.0).py(2.0));
        }
        // The fold: how many older versions it holds, and them when it is open.
        if !older_folded.is_empty() {
            let open = s.older_models_open;
            // Keyed as the group's rows are: a Claude account's group has its own fold.
            let suffix = acc.map(|a| format!(":{}", a.id)).unwrap_or_default();
            list = list.child(older_versions_fold(l, &agent.runtime, &suffix, older_folded.len(), open));
            if open {
                for m in older_folded {
                    list = list.child(draw_row(m));
                }
            }
        }
    }
    if !any && searching {
        list = list.child(text("Nothing matches that.").font(l.ty.body).color(l.c("text-muted")).padding(10.0));
    }
    // The levels the chosen model takes, at the foot.
    let levels: Vec<String> = agents
        .iter()
        .filter(|a| a.runtime == active_runtime)
        .flat_map(|a| a.models.iter())
        .find(|m| m.id == model)
        .map(|m| m.efforts.clone())
        .or_else(|| current.filter(|a| a.runtime == active_runtime)
            .and_then(|a| a.models.iter().find(|m| Some(m.id.as_str()) == a.model.as_deref()))
            .map(|m| m.efforts.clone()))
        .unwrap_or_default();
    // RoutePicker.tsx:740–744, shell.css:14311–14329. The margin belongs to the
    // slider, not to an empty row on routes without effort.
    let mut foot = col().w_full().gap(l.t.px("space-4"));
    if !levels.is_empty() && purpose == PickerFor::Turn {
        let (key, pick_model) = (id.to_owned(), model.to_owned());
        let pick_runtime = Some(active_runtime.to_owned());
        let pick_account = picked.and_then(|p| p.account.clone());
        let drawn_source = handoff_source.cloned();
        let pick: crate::effort_slider::PickLevel = std::rc::Rc::new(move |s: &mut State, level: String| {
            if let Some(drawn) = drawn_source.as_ref() {
                // Composer.tsx:2943–2963: changing the effort prepares the choice without starting the handoff.
                if s.model_menu.as_deref() == Some(key.as_str()) && s.handoff_menu.as_ref() == Some(drawn) {
                    s.handoff_effort = Some(level);
                }
            } else {
                apply_model_pick(s, &key, TurnPick { model: pick_model.clone(), effort: Some(level), runtime: pick_runtime.clone(), account: pick_account.clone() }, for_team, None);
            }
        });
        let shown_runtime = active_runtime;
        let shown_effort = locust_core::run_effort::run_effort(shown_runtime, model, &levels, None, effort);
        // The fixed standalone slider leaves nearly half the 420-point picker unused.
        // The footer has one point of card border and its own horizontal padding on each side.
        let effort_width = PICKER_W - 2.0 - 2.0 * l.t.px("space-5");
        foot = foot.child(crate::effort_slider::effort_panel_wide(s, l, &levels, shown_effort.as_deref(), shown_runtime, pick, effort_width));
    }
    let foot = comparing.and_then(|place| crate::compare_view::picker_foot(s, l, place)).unwrap_or_else(||
        foot.child(text("Privacy and permissions live in Settings.").font(type_::BODY).color(l.c("text-muted"))));
    let only_left = match presses.into_inner() {
        mut left if searching && left.len() == 1 => left.pop(),
        _ => None,
    };
    // `.lc-picker__head` (shell.css:14093–14122): a mono slash, then the search;
    // the bottom border takes one point before the list's own padding starts.
    let head_rule = l.c(if s.model_query.focused { "border-hover" } else { "border-card" });
    let slash_type = type_::BODY_INHERITED.mono().lh(type_::BODY_INHERITED.size * type_::LEADING);
    let head = row()
        .w_full()
        .gap(9.0)
        .py(10.0)
        .px(l.t.px("space-5"))
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], head_rule).border_layout()
        .child(text("/").font(slash_type).color(l.c("text-faint")))
        .child(
            text_input(&s.model_query, l.ty.control.lh(l.ty.control.size * type_::LEADING))
                .key("model-search")
                .label("Search runtimes and models")
                .grow(1.0)
                .color(l.c("text-primary"))
                .placeholder("Search runtimes and models", l.c("text-muted"))
                .on_edit(|s: &mut State| &mut s.model_query)
                // The search holds the focus while the picker is open, so Escape reaches it first: it puts the picker
                // away, as Electron's does (Big Brother's side-by-side drive, 29 Nov).
                .on_input_key(move |s: &mut State, event: &KeyEvent, _: &mut Tx| {
                    if event.key == Key::Escape {
                        s.model_menu = None;
                        s.compare.model_menu = None;
                        s.model_query.clear();
                        true
                    } else if event.key == Key::Enter && let Some(take) = &only_left {
                        take(s);
                        true
                    } else {
                        false
                    }
                }),
        );
    // menuDigit.ts via RoutePicker.tsx:456–471: 1-9 press that row. A digit typed in the search is the search's: the field
    // keeps its keys, as `isTypingTarget` leaves them. A press anywhere else in the picker gives it the keys, as a press
    // off the field leaves Electron's focus on the page.
    let digit_rows = digit_rows.into_inner();
    let card = picker_card_with(l, Some(head), list, Some(foot))
        .label("Choose runtime and model").focusable(true).no_focus_ring().on_key(move |s: &mut State, event: &KeyEvent, _: &mut Tx| {
        use crate::look::select_keys::{Held, menu_row_from_digit};
        let Key::Text(typed) = &event.key else { return false };
        let held = Held { ctrl: event.mods.ctrl, meta: event.mods.cmd, alt: event.mods.alt, shift: event.mods.shift };
        let Some(press) = menu_row_from_digit(typed, held, false).and_then(|nth| digit_rows.get(nth)) else { return false };
        press(s);
        true
    });
    crate::window_glass::frosted_surface(s, l.dark, card)
}

/// RoutePicker.tsx:546: a compared row's name, then its state, then why it cannot be picked, and nothing twice.
fn compared_row_label(label: &str, in_use: bool, tag: Option<&str>, refused: Option<&str>) -> String {
    let state = if in_use { Some("in use") } else { tag };
    format!("{label}{}{}", state.map(|state| format!(", {state}")).unwrap_or_default(),
        refused.map(|why| format!(". {why}")).unwrap_or_default())
}

fn apply_model_pick(s: &mut State, target: &str, pick: TurnPick, for_team: bool, drawn: Option<&crate::live_handoff::Source>) {
    if for_team {
        crate::people_panel::pick_model(s, pick);
    } else if !crate::live_handoff::model_picked(s, target, &pick, drawn) {
        pick_composer_model(s, target, pick);
    }
}

/// status.ts ROUTE_GROUP_LIMIT: rows a group shows until the person searches (twice that while searching).
const ROUTE_GROUP_LIMIT: usize = locust_core::recent_routes::ROUTE_GROUP_LIMIT;

/// status.ts routeSearchText: lower case, separators as spaces.
fn route_search_text(text: &str) -> String {
    let spaced: String = text.to_lowercase().chars().map(|c| if matches!(c, '-' | '_' | '/' | '.' | ':') { ' ' } else { c }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// capRouteRows for one group: the first `limit` rows, the active one kept by taking the last kept place, and how
/// many are held back.
fn cap_rows(len: usize, active: Option<usize>, limit: usize) -> (Vec<usize>, usize) {
    let mut kept: Vec<usize> = (0..len.min(limit)).collect();
    if let Some(a) = active
        && a >= limit
        && let Some(last) = kept.last_mut()
    {
        *last = a;
    }
    (kept, len.saturating_sub(limit))
}

fn picker_card(l: &crate::look::controls::Look, list: El, foot: Option<El>) -> El {
    picker_card_with(l, None, list, foot)
}

fn picker_card_with(l: &crate::look::controls::Look, head: Option<El>, list: El, foot: Option<El>) -> El {
    // `.lc-picker` (shell.css:14080): 420 wide, 11 round and clipped, as `.lc-menu` is.
    let mut card = col()
        .w(PICKER_W)
        .radius(MENU_RADIUS)
        .clip_rounded(MENU_RADIUS)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("border-strong"))
        .border_layout();
    for shadow in l.t.shadows("shadow-menu") {
        card = card.box_shadow(shadow);
    }
    if let Some(head) = head {
        card = card.child(head);
    }
    card = card.child(list);
    if let Some(foot) = foot {
        card = card.child(row().w_full().py(10.0).px(l.t.px("space-5"))
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
            .child(foot));
    }
    card
}

#[cfg(test)]
#[path = "picker_empty_tests.rs"]
mod picker_empty_tests;

#[cfg(test)]
#[path = "run_folder_tests.rs"]
mod run_folder_tests;

#[cfg(test)]
#[path = "status_case_tests.rs"]
mod status_case_tests;

#[cfg(test)]
#[path = "own_agent_mode_menu_tests.rs"]
mod own_agent_mode_menu_tests;

#[cfg(test)]
mod picker_tests {
    use super::*;

    #[test]
    fn a_group_shows_six_says_how_many_more_and_never_hides_the_one_in_use() {
        assert_eq!(cap_rows(4, None, 6), (vec![0, 1, 2, 3], 0));
        assert_eq!(cap_rows(56, None, 6), (vec![0, 1, 2, 3, 4, 5], 50));
        assert_eq!(cap_rows(56, Some(30), 6), (vec![0, 1, 2, 3, 4, 30], 50));
        assert_eq!(route_search_text("Claude-Opus 5.5"), "claude opus 5 5");
        assert!(route_search_text("Cursor Agent GPT-5.5 Extra High").contains(&route_search_text("gpt 5.5")));
    }

    /// the-runtimes-wear-their-marks.test.tsx: "the picker's runtime groups carry their marks".
    #[test]
    fn the_pickers_runtime_groups_carry_their_marks() {
        let agent = |runtime: &str| engine::Models {
            teammate: None,
            runtime: runtime.into(),
            model: None,
            effort: None,
            models: vec![engine::Model { id: format!("{runtime}-model"), name: format!("{runtime} model"), efforts: vec![] }],
        };
        let mut s = State::default();
        s.models.insert("tm_pick".into(), vec![agent("claude"), agent("cursor")]);
        let mut rt = rune::Runtime::new(
            s,
            |s, _| {
                let teammate = Teammate {
                    id: "tm_pick".into(),
                    name: "Pick".into(),
                    role: "Custom".into(),
                    runtime: Some("claude".into()),
                    model: None,
                    account: None,
                    busy: false,
                    runs_in: String::new(),
                    folder: None,
                };
                model_picker(s, &crate::look::controls::Look::new(true), "tm_pick", &teammate, None, "claude-model", None, true)
            },
            (500.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
        for runtime in ["claude", "cursor"] {
            assert!(keys.iter().any(|k| k == &format!("picker-group-mark-{runtime}")), "{runtime}: {keys:?}");
        }
    }
}

/// `.lc-menu { bottom: calc(100% + var(--lc-space-4)); left: 0; width: 306px; border-radius: 11px; overflow: hidden }`
/// (shell.css:13389): over its chip by space-4, from the chip's left edge, on the raised fill with a strong edge.
pub(crate) const MENU_W: f32 = 306.0;
pub(crate) const MENU_RADIUS: f32 = crate::look::shape::COMPOSER_POPUP_MENU;
/// `.lc-menu--folders { width: 360px }` (shell.css:20452): the folder chip's menu, wider for its paths.
pub(crate) const FOLDER_MENU_W: f32 = 360.0;
/// `.lc-menu__item { gap: var(--lc-space-4); padding: 10px 12px }` (shell.css:13402).
const MENU_ITEM_PAD_Y: f32 = 10.0;
const MENU_ITEM_PAD_X: f32 = 12.0;
/// `.lc-menu__text { gap: 2px }` (shell.css:13436).
const MENU_TEXT_GAP: f32 = 2.0;
/// `.lc-menu__desc { font-size: var(--lc-text-description); line-height: 1.4 }` (shell.css:13449).
const MENU_DESC_LEADING: f32 = 1.4;
/// `.lc-menu__item > svg` (Composer.tsx `<Icon name="check" size={13} />`): the chosen row's tick.
const MENU_CHECK: f32 = 13.0;
/// `.lc-picker { bottom: calc(100% + 10px); right: 0; width: 420px }` (shell.css:14080): over the model chip, from its
/// right edge.
pub(crate) const PICKER_GAP: f32 = 10.0;
pub(crate) const PICKER_W: f32 = 420.0;
/// `.lc-picker__row { padding: var(--lc-space-4) 9px }` (shell.css:14235).
const PICKER_ROW_PAD_X: f32 = 9.0;
/// `.lc-picker__row.is-plain { min-height: 32px }` (shell.css:14265–14269).
const PICKER_PLAIN_ROW_MIN_H: f32 = 32.0;
/// `.lc-picker__group { font-weight: 600 }` (shell.css:14168).
const PICKER_GROUP_WEIGHT: f32 = 600.0;

/// RoutePicker.tsx's group for a runtime on the person's own sign-in: `<name> · your account`, but the free starter,
/// Kilo and Apple's on-device model, which have no account to name.
pub(crate) fn own_group_name(runtime: &str, name: &str) -> String {
    if runtime == locust_core::connectors_off::FREE_START_RUNTIME || runtime == "kilo" || runtime == "apple" {
        name.to_owned()
    } else {
        format!("{name} · your account")
    }
}

/// One `.lc-menu`, `width` wide, open over the chip keyed `chip`.
pub(crate) fn menu_card(l: &crate::look::controls::Look, key: &str, width: f32, chip: &str) -> El {
    menu_card_overflow_visible(l, key, width, chip).clip_rounded(MENU_RADIUS)
}

/// The same shell, without an overflow mask where a later Electron rule
/// explicitly sets `overflow: visible` (the standalone effort menu, 18302).
pub(crate) fn menu_card_overflow_visible(l: &crate::look::controls::Look, key: &str, width: f32, chip: &str) -> El {
    let mut card = col()
        .key(key.to_owned())
        .w(width)
        .radius(MENU_RADIUS)
        .fill(l.c("bg-raised-2"))
        .border(1.0, l.c("border-strong"))
        // CSS's border box: the edge takes its pixel, and the items start inside it.
        .border_layout()
        .role("menu");
    for shadow in l.t.shadows("shadow-menu") {
        card = card.box_shadow(shadow);
    }
    card.anchored(chip.to_owned(), rune::Side::Top, rune::Align::Start, l.t.px("space-4"))
}

/// One `.lc-menu__item`: its name over what it does (`.lc-menu__name`, `.lc-menu__desc`, in `tone`), the chosen one's
/// tick at the right; one that cannot be chosen keeps its line, its name dims and it takes no hover.
pub(crate) fn menu_item(l: &crate::look::controls::Look, key: &str, name: &str, desc: Option<(&str, Color)>, chosen: bool, can: bool) -> El {
    // `l.ty.body` is --lc-text-description.
    let desc_style = l.ty.body.lh(l.ty.body.size * MENU_DESC_LEADING);
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(MENU_TEXT_GAP)
        .child(text(name.to_owned()).font(l.ty.control).color(l.c(if can { "text-primary" } else { "text-muted" })))
        .children(desc.map(|(said, tone)| text(said.to_owned()).font(desc_style).color(tone).w_full().wrap()));
    let mut item = row()
        .key(key.to_owned())
        .w_full()
        .items_start()
        .gap(l.t.px("space-4"))
        .py(MENU_ITEM_PAD_Y)
        .px(MENU_ITEM_PAD_X)
        .child(words)
        .children(chosen.then(|| crate::look::controls::glyph(l, &crate::look::icons::CHECK, MENU_CHECK, Some(l.c("text-secondary")))))
        .label(name.to_owned());
    if can {
        item = item.hover(l.c("hover-surface-strong"));
    }
    item
}

#[derive(Clone)]
pub(super) enum ModeDigitRow {
    Own { id: String, read_only: bool },
    OwnDefault,
    Ordinary(&'static str),
}

/// The input map for this particular drawing of the menu. The mode store can
/// change independently while the window is displaying the old offering.
pub(super) enum ModeDigitMenu {
    Comparison,
    Local {
        page: pages::Page,
        teammate: String,
        conversation: Option<String>,
        runtime: String,
        rows: Vec<ModeDigitRow>,
    },
}

fn remember_mode_digits(s: &State, teammate: &Teammate, runtime: String, rows: Vec<ModeDigitRow>) {
    let conversation = composer_target(s).and_then(|t| t.conversation)
        .and_then(|c| c.conversation_id.clone());
    let _ = s.mode_digit_menu.replace(Some(ModeDigitMenu::Local {
        page: page_shown(s), teammate: teammate.id.clone(), conversation, runtime, rows,
    }));
}

/// Electron's mode menu ("Permission mode", Composer.tsx `.lc-menu`): the five modes, each with what it does; one the
/// agent cannot run is greyed with why. Choosing Auto is what turns Auto on, as in Electron, rather than a trip to
/// Settings first.
fn mode_menu(s: &State, l: &crate::look::controls::Look, teammate: &Teammate, current: &str) -> El {
    let runtime = mode_menu_runtime(s, teammate);
    let mut menu = crate::window_glass::frosted_surface(s, l.dark, menu_card(l, "mode-menu", MENU_W, "mode-chip")).label("Permission mode");
    // Your own agent's modes in its own words, in place of Locust's five, once it has offered some at a session
    // (session/new `modes.availableModes`); the pick is set with session/set_mode at its next turn (row 50).
    let (offered, chosen, problem) = if runtime == "acp" {
        locust_core::runtime::acp_modes::menu_snapshot(&runtime)
    } else { Default::default() };
    let own = locust_core::mode_facts::own_modes_from(&offered);
    if let Some(problem) = problem {
        menu = menu.child(text(problem)
            .font(type_::BODY).color(l.c("text-muted")).wrap().px(l.t.px("space-5")));
        if own.is_empty() {
            // The agent offered nothing: only an explicit default press
            // releases the choice. The checked writer re-reads the offering.
            remember_mode_digits(s, teammate, runtime, vec![ModeDigitRow::OwnDefault]);
            return menu.child(menu_item(l, "mode-own-default", "Use the agent's default", None, false, true)
                .role("menuitemradio").checked(false).on_press(|s: &mut State| choose_own_default(s)));
        }
    }
    let mut digits = Vec::new();
    if !own.is_empty() {
        for mode in own {
            let said = mode.description.clone().unwrap_or_default();
            let desc = (!said.is_empty()).then(|| (said.as_str(), l.c("text-muted")));
            let id = mode.id.clone();
            let read_only = mode.read_only;
            digits.push(ModeDigitRow::Own { id: id.clone(), read_only });
            let item = menu_item(l, &format!("mode-own-{}", mode.id), &mode.label, desc,
                problem.is_none() && chosen.as_deref() == Some(mode.id.as_str()), true)
                .role("menuitemradio").checked(problem.is_none() && chosen.as_deref() == Some(mode.id.as_str()))
                .on_press(move |s: &mut State| choose_own_mode(s, &id, read_only));
            menu = menu.child(item);
        }
        remember_mode_digits(s, teammate, runtime, digits);
        return menu;
    }
    let policy = locust_core::org_policy::current();
    for fact in locust_core::mode_facts::MODE_FACTS {
        if !locust_core::org_policy::mode_allowed(Some(&policy), fact.mode) {
            continue;
        }
        let unavailable = locust_core::mode_facts::unavailable_reason(fact.mode, &runtime);
        let said = unavailable.clone().unwrap_or_else(|| fact.consequence.to_owned());
        // `lc-menu__desc lc-tone-amber` on Auto's line when it can be chosen.
        let tone = if unavailable.is_none() && fact.mode == "auto" { l.c("amber-text") } else { l.c("text-muted") };
        let mut item = menu_item(l, &format!("mode-{}", fact.mode), fact.name, Some((&said, tone)), fact.mode == current, unavailable.is_none())
            .role("menuitemradio").checked(fact.mode == current);
        if let Some(reason) = unavailable {
            // Composer.tsx:2549–2550: disabled, with the refusal in the title.
            item = item.disabled(true).help(reason.clone()).description(reason);
        } else {
            let mode = fact.mode;
            digits.push(ModeDigitRow::Ordinary(mode));
            item = item.on_press(move |s: &mut State| choose_mode(s, mode));
        }
        menu = menu.child(item);
    }
    // Composer.tsx:2597–2599, shell.css:18148–18154: the current mode's connector
    // explanation is a ruled footer, not only a hover word on the launcher.
    let has_connectors = s.connectors.connectors.as_ref().is_some_and(|c| !c.is_empty());
    if let Some(note) = locust_core::mode_facts::connectors_note(&runtime, current, has_connectors) {
        menu = menu.child(col().w_full().key("mode-connectors-note").py(l.t.px("space-4")).px(l.t.px("space-5"))
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
            .child(text(note).font(type_::BODY).color(l.c("text-muted")).wrap()));
    }
    remember_mode_digits(s, teammate, runtime, digits);
    menu
}

/// The agent the mode menu reads its modes for: the one the chip names, which the message goes to.
fn mode_menu_runtime(s: &State, teammate: &Teammate) -> String {
    if let Some(target) = composer_target(s).filter(|target| target.teammate.id == teammate.id) {
        return composer_route(s, &target).runtime.to_owned();
    }
    composer_pick_for(s, &teammate.id)
        .and_then(|p| p.runtime.clone())
        .or_else(|| teammate.runtime.clone())
        .unwrap_or_else(|| default_composer_runtime(s).to_owned())
}

/// A mode chosen in the menu, by a press or by its digit.
fn choose_mode(s: &mut State, mode: &str) {
    if mode == "auto" {
        enable_auto_mode(s);
    }
    pick_composer_mode(s, mode.to_owned());
    s.mode_menu = false;
}

/// One of your own agent's modes chosen in the menu, by a press or by its digit: kept for its next turn, which sets it
/// with session/set_mode (core native.rs `with_agent_mode`). Locust's own mode for the run is left as it was.
fn choose_own_mode(s: &mut State, id: &str, read_only: bool) {
    if locust_core::runtime::acp_modes::choose_offered_mode("acp", id, read_only) {
        s.mode_menu = false;
    } else {
        s.status = "The agent's mode could not be saved. Choose an offered mode again.".into();
        s.status_tone = StatusTone::Red;
    }
}

fn choose_own_default(s: &mut State) {
    if locust_core::runtime::acp_modes::choose_for("acp", None) {
        s.mode_menu = false;
    } else {
        s.status = "The agent's mode could not be saved. Choose an offered mode again.".into();
        s.status_tone = StatusTone::Red;
    }
}

/// The name of the mode your own agent was set to from the menu, while it still offers it: what the chip says.
fn own_mode_chosen(runtime: &str) -> Option<String> {
    if runtime != "acp" { return None; }
    let (offered, chosen, problem) = locust_core::runtime::acp_modes::menu_snapshot(runtime);
    let chosen = chosen?;
    if problem.is_some() { return Some("Choose a mode again".into()); }
    Some(locust_core::mode_facts::own_modes_from(&offered).into_iter()
        .find(|mode| mode.id == chosen).map(|mode| mode.label).unwrap_or_else(|| "Choose a mode again".into()))
}

/// 1-9 in the open mode menu (Composer.tsx over `menuRowFromDigit`): the nth row that can be chosen, counting from the
/// top, as the menu draws them. The window only hears a digit no text field took, so the message box keeps its own.
pub(super) fn mode_menu_digit(s: &mut State, event: &KeyEvent) -> bool {
    use crate::look::select_keys::{Held, menu_row_from_digit};
    if !s.mode_menu || crate::cloud_tasks::in_codex_cloud(s) {
        return false;
    }
    let Key::Text(typed) = &event.key else { return false };
    let held = Held { ctrl: event.mods.ctrl, meta: event.mods.cmd, alt: event.mods.alt, shift: event.mods.shift };
    let Some(nth) = menu_row_from_digit(typed, held, false) else { return false };
    // Never index a newly read list. Use the row from the view, then check
    // that this is still the same menu and that its action is still allowed.
    let drawn = {
        let menu = s.mode_digit_menu.borrow();
        let Some(menu) = menu.as_ref() else { return false };
        match menu {
            ModeDigitMenu::Comparison => None,
            ModeDigitMenu::Local { page, teammate, conversation, runtime, rows } => {
                let Some(row) = rows.get(nth).cloned() else { return false };
                Some((*page, teammate.clone(), conversation.clone(), runtime.clone(), row))
            }
        }
    };
    let Some((page, owner, conversation, runtime, row)) = drawn else {
        return crate::compare_view::comparing(s) && crate::compare_view::comparison_mode_digit(s, nth);
    };
    let same_target = composer_target(s).is_some_and(|target| {
        target.page == page && target.teammate.id == owner
            && target.conversation.and_then(|c| c.conversation_id.as_ref()) == conversation.as_ref()
            && mode_menu_runtime(s, target.teammate) == runtime
    });
    if !same_target || crate::compare_view::comparing(s) {
        return true;
    }
    match row {
        ModeDigitRow::Own { id, read_only } => choose_own_mode(s, &id, read_only),
        ModeDigitRow::OwnDefault => choose_own_default(s),
        ModeDigitRow::Ordinary(mode) => {
            let policy = locust_core::org_policy::current();
            // A built-in ACP fallback row may have been replaced with the
            // agent's actual choices since this menu was drawn.
            let custom_now = runtime == "acp" && {
                let (offered, _, problem) = locust_core::runtime::acp_modes::menu_snapshot(&runtime);
                !offered.is_empty() || problem.is_some()
            };
            if !custom_now && locust_core::org_policy::mode_allowed(Some(&policy), mode)
                && locust_core::mode_facts::unavailable_reason(mode, &runtime).is_none()
            {
                choose_mode(s, mode);
            }
        }
    }
    true
}

/// Settings' Auto switch, turned on where the person chose Auto (Electron's onEnableAutoMode).
pub(super) fn enable_auto_mode(s: &mut State) {
    let Some(store) = s.data.clone() else { return };
    if crate::workspace_settings::load(&store).is_ok_and(|settings| !settings.auto_mode)
        && crate::workspace_settings::write_settings(&store, &serde_json::json!({"autoMode": true})).is_ok()
    {
        s.settings_panel.settings.auto_mode = true;
    }
}

/// A status of the window's own over the box: only words worth reading (an error, a refusal). Electron draws no row
/// there while a turn runs: its live line in the thread is the one that says "Working…" (missionView.ts `live-step`,
/// ThreadItems.tsx), so neither a pulsing dot nor the window's "Working…" is drawn here (Colin, 29 Nov: "random
/// working in the corner").
fn composer_status(s: &State, p: &Palette) -> Option<El> {
    if let Some(why) = send_away::failed_stop(s) {
        return Some(composer_notice(p,"composer-status",why,&crate::look::icons::SHIELD,true));
    }
    // App.tsx:5827–5843 / Thread.tsx:527–545 (3f8b2e0b2): the
    // provisional run speaks in the thread. Composer.tsx:1821–1828
    // reserves its notice for something the person needs to read.
    let status = s.status.as_str();
    let words = status.rsplit_once(": ").map_or(status, |(_, words)| words);
    if s.status_tone == StatusTone::Muted && matches!(words, "Sending…" | "Stopping…" | "Stop requested") {
        return None;
    }
    let working = locust_core::thread_view::sweep_text("working");
    // The engine's ordinary Green progress can be prefixed with the teammate's name.
    // The live row already speaks for that run. Preserve every error/refusal.
    if s.status_tone == StatusTone::Green && words == working { return None; }
    let said = (!s.status.trim().is_empty() && s.status != LOADING_CONVERSATION && s.status != "Ready" && s.status != working)
        .then_some(s.status.as_str())?;
    Some(if matches!(s.status_tone,StatusTone::Red) {
        composer_notice(p,"composer-status",said,&crate::look::icons::SHIELD,true)
    } else {status_line(said,p.status(s.status_tone))})
}

// Composer.tsx:2040–2123, shell.css:13937–14047,25932–25952.
// The same menu and row serve slash commands and @ completions.
fn completion_menu(p: &Palette, key: &str) -> El {
    let l = crate::look::controls::Look::of(p);
    let mut menu = col().key(key.to_owned()).shrink().min_h(0.0).self_stretch().ml(4.0).mr(4.0).max_h(384.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .corners([11.0, 11.0, 0.0, 0.0])
        .fill(l.c("bg-raised-2"))
        .border_sides([1.0, 1.0, 0.0, 1.0], l.c("border-strong")).border_layout();
    for shadow in l.t.shadows("shadow-menu") { menu = menu.box_shadow(shadow); }
    menu
}
fn completion_group(p: &Palette, group: impl Into<String>) -> El {
    text(group.into()).font(type_::GROUP_LABEL.lh(type_::GROUP_LABEL.size * type_::LEADING))
        .color(p.secondary).w_full().px(10.0).pt(8.0).pb(4.0)
}
fn completion_row(p: &Palette, name: String, hint: Option<&str>, detail: String, active: bool, weighted: bool) -> El {
    let l = crate::look::controls::Look::of(p);
    let mut words = row().items_baseline().gap(5.0).shrink().min_w(74.0).max_w_frac(0.55);
    if weighted {
        words = words.child(crate::look::controls::glyph(&l, &crate::look::icons::SHIELD, 11.0, Some(p.text)));
    }
    words = words.child(text(name).font(type_::COMPOSER_CHIP.mono().lh(type_::COMPOSER_CHIP.size * type_::LEADING))
        .color(p.text).truncate());
    if let Some(hint) = hint {
        words = words.child(text(format!(" {hint}")).font(type_::BODY.mono())
            .color(p.muted).shrink().min_w(0.0).truncate());
    }
    let mut item = row().w_full().items_baseline().gap(8.0).px(12.0).py(8.0)
        .fill(if active { l.c("hover-surface-strong") } else if weighted { l.c("amber-tint") } else { Color::TRANSPARENT })
        .child(words)
        .child(text(detail).font(type_::BODY.lh(type_::BODY.size * 1.4))
            .color(if weighted { l.c("amber-text") } else { p.muted }).grow(1.0).min_w(0.0).shrink().truncate());
    if weighted {
        item = item.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-strong")).border_layout();
    }
    item
}

/// A queue receipt retains all its words. Only the preview is clipped, and every
/// existing press still operates on the exact row and id it was drawn for.
fn queued_strip(p: &Palette, key: String, words: String) -> El {
    let l = crate::look::controls::Look::of(p);
    let style = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    col().key(key).w_full().items_end().gap(4.0).role("status")
        .live_region(rune::LiveRegion::Polite)
        .child(col().key("queued-bubble").max_w_frac(0.78).min_w(0.0)
            .px(12.0).py(6.0).radius(l.t.px("radius-card"))
            .border(1.0, l.c("border-strong")).border_dash(4.0, 3.0).border_layout()
            .child(text(words).font(style).color(p.secondary).pretty_lines().max_lines(3)))
}
fn queued_meta(p: &Palette, note: String, held: bool) -> El {
    let l = crate::look::controls::Look::of(p);
    row().key("queued-meta").max_w_frac(1.0).min_w(0.0).px(4.0).gap(6.0).center_y()
        .child(crate::look::controls::glyph(&l, &crate::look::icons::CLOCK, 12.0, Some(p.muted)))
        .child(text(note).font(type_::BODY).color(if held { l.c("amber-text") } else { p.muted })
            .mr(4.0).min_w(0.0).shrink().wrap())
}
fn queued_action(p: &Palette, words: &str) -> El {
    row().role("button").focusable(true).label(words.to_owned()).hover_group()
        .child(text(words.to_owned()).font(type_::BODY).color(p.secondary).group_color(p.text))
}

/// Composer.tsx:1794–1827; shell.css:8640–8664. A status announces the
/// complete words; the icon is the reason's own, never another reading.
fn composer_notice(p:&Palette,key:&str,said:&str,icon:&'static rune::Icon,failure:bool)->El {
    let l=crate::look::controls::Look::of(p);
    let ink=l.c(if failure {"red-text"}else{"text-muted"});
    row().key(key.to_owned()).role("status").live_region(rune::LiveRegion::Polite)
        .w_full().min_w(0.0).center_y().gap(l.t.px("space-4"))
        .px(l.t.px("space-5")).py(l.t.px("space-4"))
        .radius(l.t.px("radius-button"))
        .border(1.0,l.c(if failure {"red-border"}else{"border-card"})).border_layout()
        .fill(if failure {l.c("red-tint")}else{Color::TRANSPARENT})
        .child(crate::look::controls::glyph(&l,icon,13.0,Some(ink)).key(format!("{key}-icon")).shrink_weight(0.0).a11y_hidden())
        .child(text(said.to_owned()).font(type_::BODY).color(ink).grow(1.0).min_w(0.0).shrink().wrap_anywhere().selectable(true))
}

fn status_line(said: &str, color: Color) -> El {
    row().key("composer-status").role("status").live_region(rune::LiveRegion::Polite)
        .w_full().min_w(0.0).center_y().px(4.0).py(8.0)
        .child(text(said.to_owned()).font(type_::LABEL).color(color)
            .grow(1.0).min_w(0.0).shrink().wrap_anywhere().selectable(true))
}

/// The room between two rows over the message box. Electron's rows each bring their own margin instead
/// (shell.css:13789-13821), so a row with a smaller one gives the rest back.
const COMPOSER_ROW_GAP: f32 = 8.0;

// Composer.tsx:1822–1829 and shell.css:8624–8651 (c29efbfd1): the notice
// and message box share one centered, bounded composer column.
const COMPOSER_GUTTER: f32 = 24.0;
/// The x of an attached file: its press runs to the tile's right edge.
const ATTACHMENT_REMOVE_WIDTH: f32 = 24.0;
fn composer_with_status(composer: El, status: Option<El>, has_queued: bool) -> El {
    // Composer.tsx:1791–1828 keeps the same parent, and :1950–1978 mounts
    // queued Send now and Edit at once. Land the new bounds with the action:
    // the pre-queue height must not still govern hits on the new row.
    let frame = col().key("composer-with-status").w_full().min_w(0.0).shrink();
    let frame = if has_queued { frame.instant_changes() } else { frame };
    frame.children(status.map(|status| col().key("composer-status-lane").w_full().min_w(0.0)
            .px(COMPOSER_GUTTER).child(status)))
        .child(composer)
}

/// The CSS content width, before each column's 24-point gutters.
pub(super) fn thread_width(window: f32, compact: bool) -> f32 {
    if compact { (window * 0.84).clamp(700.0, 840.0) }
    else { (window * 0.68).clamp(760.0, 840.0) }
}

/// The ceiling for views without a measurement yet, including a headless preview.
pub(super) const THREAD_MAX: f32 = 840.0 + 48.0;

fn column(inner: El, width: f32) -> El {
    row().w_full().justify_center().child(inner.max_w(width + 48.0))
}

/// `@container lc-workhead (max-width: 560px)` (shell.css:672): one answer for the role, the name's room and Commit's word.
/// The CSS container is the workroom's content box (its 20px left and right padding is outside).
fn header_is_narrow(cx: Option<&Cx<State>>) -> bool {
    cx.and_then(|cx| cx.layout_with("thread-header", |r| r[2] - 40.0 <= 560.0)).unwrap_or(false)
}

/// The workroom's recorded runtime sits beside the name, its model below
/// (Electron App.tsx:10255–10358; shell.css:610–679).
fn conversation_header_identity(s: &State, teammate: &Teammate, owner: Option<&Teammate>, l: &crate::look::controls::Look, cx: Option<&Cx<State>>) -> El {
    let snapshot = s.ledger.as_ref().map(|pane| &pane.snapshot);
    let tip = snapshot.and_then(|snap| snap.turn_metas.last());
    let recorded = tip.filter(|meta| !meta.runtime.is_empty());
    let runtime = recorded.map(|meta| meta.runtime.as_str()).or(teammate.runtime.as_deref()).unwrap_or("codex");
    let model = match recorded {
        Some(meta) => Some(meta.model.as_str()),
        None => teammate.model.as_deref(),
    };
    let own = model.is_some_and(locust_core::teammate_tooltip::is_own_route);
    let phase = if turn_running(s) {
        tip.and_then(|run| crate::conversation_list::routine_step_phrase(
            run.started_by_kind.as_deref(), run.started_by_routine.as_deref(), run.started_by_step, &s.org.routines,
        )).unwrap_or_else(|| "running".into())
    } else if snapshot.is_some_and(|snap| snap.failed) {
        "failed".into()
    } else if snapshot.is_some_and(|snap| snap.interrupted) {
        "interrupted".into()
    } else if snapshot.is_some_and(|snap| matches!(snap.run_end, Some(ledger::RunEnd::Cancelled))) {
        "cancelled".into()
    } else {
        "completed".into()
    };
    let cost = locust_core::benchmark::header_cost_tail(snapshot.and_then(|s| s.cost.as_ref()), turn_running(s));
    let earned = model.and_then(|id| s.resolved_model_names.get(&format!("{runtime}:{id}"))).map(String::as_str);
    let model_line = match earned {
        Some(earned) => locust_core::mission_strip::mission_strip_earned(runtime, model, &phase, &cost, Some(earned)),
        None => locust_core::mission_strip::mission_strip(runtime, model, &phase, &cost),
    };
    let narrow = header_is_narrow(cx);
    let muted = l.c("text-muted");
    let name = text(header_name_from_owner(s, owner))
        .font(rune::TextStyle { weight: 500.0, ..type_::TEAMMATE_NAME }).color(l.c("text-name"))
        .min_w(0.0).max_w_frac(if narrow { 1.0 } else { 0.6 }).truncate().key("thread-header-name");
    let mut title = row().key("thread-header-titleline").w_full().items_baseline().gap(l.t.px("space-4")).child(name);
    if !narrow {
        // App.tsx:10191–10207 and shell.css:610–614: one `.lc-workroom__role` span, the role and separator, the runtime's mark inline
        // (RuntimeMark.tsx and shell.css:409-421: 12px and 0.42em on its right), then the runtime's name.
        let prefix = owner.map_or_else(String::new, |mate| format!("{} · ", mate.role));
        let words = if own { "Your model" } else if runtime == "acp" { "Your own agent" }
            else if runtime == "gemini" { "Gemini CLI" } else { locust_core::failure_words::runtime_display_name(runtime) };
        let mut line = text(format!("{prefix}{words}")).key("thread-header-role").font(type_::BODY).color(muted)
            .truncate().shrink().min_w(0.0);
        if !own && let Some(mark) = crate::look::controls::mark_drawn(runtime, false) {
            // Claude's mark keeps its own orange; every other mark takes the words' colour (controls::runtime_mark).
            let colour = if runtime == "claude" { l.c("mark-claude") } else { muted };
            line = line.inline_icon(prefix.len(),
                rune::InlineIcon::glyph(mark).size(12.0).gap(0.42 * type_::BODY.size).color(colour));
        }
        title = title.child(line);
    }
    col().key("thread-header-who").grow(1.0).min_w(0.0).shrink().child(title).child(
        row().key("thread-header-mission").w_full().children((!model_line.is_empty()).then(|| {
            // An empty div has no CSS line box (App.tsx:10339–10358);
            // an empty Rune text element would still take a line.
            text(model_line).key("thread-header-route").font(type_::BODY).color(muted).truncate().shrink()
        }))
    )
}

/// App.tsx:4367–4369, 8945–8950 (3f8b2e0b2): the shown run, not the composer selection, chooses the
/// owner, and the current roster supplies their face, name and role. Use the owner captured
/// on open/first send until the history batch can supply the owner of the shown tip.
fn shown_header_owner<'a>(s: &'a State, opened: &'a Teammate) -> Option<&'a Teammate> {
    let shown = shown_header_run(s);
    // A local start knows whom it started for before the saved owners arrive. In contrast,
    // poll's observational Flights simply mirror the pane header and confer no new ownership.
    let started_for = s.own_turn.as_ref()
        .filter(|turn| turn.tip.as_deref().is_some_and(|tip| Some(tip) == shown))
        .and_then(|turn| recent_run_owner(s, &turn.conversation));
    // App.tsx:7631–7637: the already named run that the sidebar opened
    // also supplied its owner. Only that exact run beats the held profile;
    // a follow-up's new tip still uses its own recorded owner.
    let captured = s.opened_live_owner.as_ref()
        .filter(|(mission,_)| Some(mission.as_str()) == shown)
        .map(|(_,owner)| owner.as_str());
    let id = started_for.or(captured).or_else(|| shown.and_then(|id| s.mission_owners.get(id).map(String::as_str)))
        .unwrap_or(opened.id.as_str());
    s.teammates.iter().find(|mate| mate.id == id)
}

fn shown_header_run(s: &State) -> Option<&str> {
    s.ledger.as_ref().map(|p| p.snapshot.tip.as_str()).filter(|id| !id.is_empty())
        .or_else(|| selected_conversation(s).and_then(|(_, conversation)| conversation.conversation_id.as_deref()))
}

/// App.tsx:8397–8398, 10193–10197 (3f8b2e0b2): owner, then the (possibly renamed) sidebar row, then
/// missionTitle(shownPrompt). The selected composer target is not an alternative owner or title.
#[cfg(test)]
pub(super) fn header_name(s: &State, opened: &Teammate) -> String {
    header_name_from_owner(s, shown_header_owner(s, opened))
}

fn header_name_from_owner(s: &State, owner: Option<&Teammate>) -> String {
    if let Some(owner) = owner {
        return owner.name.clone();
    }
    if let Some(title) = crate::conversation_list::conversation_title_for(&crate::sidebar::recent_missions(s), shown_header_run(s)) {
        return title.to_owned();
    }
    let prompt = s.ledger.as_ref().and_then(|pane| pane.snapshot.turn_metas.last())
        .filter(|meta| !meta.prompt.is_empty())
        .map(locust_core::conversation_turns::shown_prompt)
        .or_else(|| selected_conversation(s).and_then(|(_, conversation)| conversation.turns.first()).map(|(_, words)| words.as_str()))
        .unwrap_or_default();
    ledger::mission_title(prompt)
}

/// PlusMenu.tsx's SATELLITES: each droplet's corner from the +'s (`x`, `y`), Attach files up, Choose a folder up and
/// to the right.
const ATTACH_AT: (f32, f32) = (0.0, -64.0);
const FOLDER_AT: (f32, f32) = (54.0, -34.0);
/// `.lc-plusmenu__seat`, `.lc-plusmenu__button { width: 36px; height: 36px; border-radius: 50% }` (shell.css:21952,
/// 21979): the + and each satellite are one droplet of the liquid.
const DROPLET: f32 = 36.0;
/// PlusGlyph (ChatGlyphs.tsx) and the satellites' icons: 16 square.
const DROPLET_ICON: f32 = 16.0;
/// `.lc-plusmenu.is-open .lc-plusmenu__plus { transform: rotate(45deg) }` (shell.css:22055): open, the + is a ×.
const PLUS_OPEN_TURN: f32 = std::f32::consts::FRAC_PI_4;
/// `.lc-plusmenu__button:disabled { opacity: 0.4 }` (shell.css:21998).
const PLUS_DISABLED: f32 = 0.4;
/// shell.css:21968,22110–22120: the surface and main droplet dip 5px
/// at 30% of the closing anticipation, then settle in their original seat.
const PLUS_ANTICIPATION_DIP: f32 = 5.0;

enum DipPhase {
    NextFrame,
    Started(f64),
}

pub(super) struct PlusDip {
    phase: Option<DipPhase>,
    offset: rune::Live<[f32; 2]>,
}

impl Default for PlusDip {
    fn default() -> Self {
        Self { phase: None, offset: rune::Live::new([0.0, 0.0]) }
    }
}

impl PlusDip {
    fn clear(&mut self) {
        self.phase = None;
        self.offset.snap([0.0, 0.0]);
    }
}

// PlusMenu.tsx:124–134,153–155: a person's close (including an outside
// press, Escape or a satellite) plays anticipation; becoming disabled merely
// unmounts its menu. The keyed main droplet keeps its layout and moves only
// with its own Live transform, so the field and Send do not ride the dip.
pub(super) fn close_plus(s: &mut State) {
    if !std::mem::take(&mut s.plus_menu) {
        return;
    }
    s.plus_dip.clear();
    if !s.reduced_motion.get() && !plus_disabled(s) {
        s.plus_dip.phase = Some(DipPhase::NextFrame);
    }
}

pub(super) fn poll_plus_dip(s: &mut State, now: f64, tx: &mut Tx) {
    let Some(phase) = &s.plus_dip.phase else { return };
    let page = crate::page_shown(s);
    let visible = matches!(page, crate::pages::Page::Home | crate::pages::Page::Conversation)
        || page == crate::pages::Page::Compare && crate::compare_view::on_screen(s).is_some();
    if !visible || crate::composer_target(s).is_none() || s.reduced_motion.get()
        || (s.load_error.is_some() && s.ledger.is_none())
    {
        s.plus_dip.clear();
        return;
    }
    let began = match phase {
        DipPhase::NextFrame => {
            s.plus_dip.phase = Some(DipPhase::Started(now));
            now
        }
        DipPhase::Started(began) => *began,
    };
    let elapsed = (now - began).max(0.0);
    let total = crate::look::motion::PLUS_ANTICIPATION_SECONDS;
    if elapsed >= total {
        s.plus_dip.clear();
        return;
    }
    let fraction = (elapsed / total) as f32;
    let peak = crate::look::motion::PLUS_ANTICIPATION_PEAK;
    let easing = crate::look::motion::PLUS_ANTICIPATION_EASE;
    let amount = if fraction <= peak {
        easing.eval(fraction / peak)
    } else {
        1.0 - easing.eval((fraction - peak) / (1.0 - peak))
    };
    s.plus_dip.offset.snap([0.0, PLUS_ANTICIPATION_DIP * amount]);
    if tx.shown() {
        // Like the CSS animation: visual frames only, never another data poll
        // for the sake of an idle menu. Do not ask for a frame past the end.
        tx.paint_after(Duration::from_secs_f64((1.0 / 60.0_f64).min(total - elapsed)));
    }
}
/// `.lc-plusmenu { top: -104px }` (shell.css:21959): the liquid's room above the seat, where the satellites go.
const LIQUID_ABOVE: f32 = 104.0;
/// `.lc-plusmenu__label[data-satellite]` (shell.css:22082, 22087): each word's left and middle from the seat's corner
/// (`translateY(-50%)`), 8 clear of its droplet.
const ATTACH_WORDS_AT: (f32, f32) = (44.0, -46.0);
const FOLDER_WORDS_AT: (f32, f32) = (98.0, -16.0);
/// `.lc-plusmenu__label { padding: 5px 11px; border-radius: 9px; font-size: 13px; font-weight: 500 }` (shell.css:26194)
/// on `line-height: 1.35` (22063).
const WORDS_PAD_Y: f32 = 5.0;
const WORDS_PAD_X: f32 = 11.0;
const WORDS_RADIUS: f32 = crate::look::shape::ATTACHMENT_SATELLITE_LABEL;
/// 13: type_::BODY's size, which the words take.
const WORDS_SIZE: f32 = type_::BODY.size;
const WORDS_WEIGHT: f32 = 500.0;
const WORDS_LEADING: f32 = 1.35;
/// `inset 0 0 0 0.5px var(--lc-border-card)` after the liquid's shadow on each word (shell.css:26194).
const WORDS_EDGE: f32 = 0.5;

/// PlusMenu.tsx's file and folder icons (the page's "New file" and "New folder"), 16 square, 1.4 strokes.
static SATELLITE_FILE: rune::Icon = rune::Icon { name: "plusmenu-file", view: 16.0, body: r#"<path d="M9 1.5H4A1.5 1.5 0 0 0 2.5 3v10A1.5 1.5 0 0 0 4 14.5h8a1.5 1.5 0 0 0 1.5-1.5V6z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M9 1.5V6h4.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"# };
static SATELLITE_FOLDER: rune::Icon = rune::Icon { name: "plusmenu-folder", view: 16.0, body: r#"<path d="M14.5 12.5A1.5 1.5 0 0 1 13 14H3a1.5 1.5 0 0 1-1.5-1.5V3A1.5 1.5 0 0 1 3 1.5h3L7.5 4H13a1.5 1.5 0 0 1 1.5 1.5z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"# };
/// PlusGlyph: two strokes of 2 on a 24 view.
static PLUS_GLYPH: rune::Icon = rune::Icon { name: "plusmenu-plus", view: 24.0, body: r#"<path d="M12 5v14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M5 12h14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"# };

/// One droplet of the liquid: `--lc-plusmenu-fill` under `--lc-plusmenu-shadow`, round.
fn droplet(l: &crate::look::controls::Look) -> El {
    let mut drop = row().size(DROPLET, DROPLET).radius(crate::look::shape::disc_radius(DROPLET)).center().fill(l.c("plusmenu-fill"));
    for shadow in l.t.shadows("plusmenu-shadow") {
        drop = drop.box_shadow(shadow);
    }
    drop
}

/// Whether a menu over the message box is open: Escape is for it, and stops no run.
pub(super) fn a_menu_is_open(s: &State) -> bool {
    s.model_menu.is_some() || s.mode_menu || s.plus_menu || s.reference_menu
        || crate::compare_view::compare_menu_open(s) || crate::runtime_commands_ui::ring_menu_shown(s)
}

/// Composer.tsx:828–840, useDismissOnOutsidePress.ts:35–37: Escape puts the open menu away before it does anything else.
pub(super) fn escape_closes_a_menu(s: &mut State) -> bool {
    if !a_menu_is_open(s) {
        return false;
    }
    if crate::runtime_commands_ui::ring_menu_shown(s) {
        s.runtime_commands.ring_open = false;
    } else {
        close_composer_menus(s);
    }
    true
}

/// One menu over the box at a time: Electron's close on a press outside them (Composer.tsx:835-850
/// `useDismissOnOutsidePress`), which a press on another chip is.
pub(super) fn close_composer_menus(s: &mut State) {
    s.model_menu = None;
    s.mode_menu = false;
    close_plus(s);
    s.reference_menu = false;
    s.compare.mode_menu = false;
    s.compare.model_menu = None;
    s.compare.effort_menu = None;
    s.effort_held = None;
}

/// The menus over the box, by key. A press inside one is that menu's own (useDismissOnOutsidePress.ts:39-43).
const BOX_MENUS: [&str; 6] = ["model-picker", "compare-model-picker", "mode-menu", "comparison-mode-menu", "compare-mode-menu",
    "compare-effort-menu"];

/// A press on the workroom where nothing takes it puts the box's menus away (Composer.tsx:822-839,
/// useDismissOnOutsidePress.ts:29-70). It lies under everything else in the column, so a press on a control is still that
/// control's. It takes a press only while a menu is open, but it is always there: the page under it has no key, so a
/// child that came and went before it would make the page a new one each time, and it would fade out and slide in again.
/// A press on a menu's own padding reaches it too, since nothing there takes it, so it looks at what is drawn under the
/// pointer and leaves a press inside one of the menus alone.
fn menus_press_away(s: &State) -> El {
    // The + and folder menus close as they did.
    let open = s.model_menu.is_some() || s.mode_menu || crate::compare_view::compare_menu_open(s);
    let layer = el().key("composer-press-away").absolute(0.0, 0.0).w_full().h_full().role("presentation");
    if !open {
        return layer;
    }
    layer.cursor(rune::Cursor::Default).on_drag(|_: &mut State, drag: &mut rune::Drag, tx: &mut Tx| {
        if drag.phase != rune::Phase::Up || drag.cancelled() {
            return;
        }
        let [x, y] = drag.window_point();
        tx.element_at(x, y, |s: &mut State, picked, _| {
            let on_menu = picked.is_some_and(|at| at.path().split('/').any(|part| BOX_MENUS.contains(&part)));
            if !on_menu {
                close_composer_menus(s);
            }
        });
    })
}

fn plus_disabled(s: &State) -> bool {
    // Composer.tsx:2274: disabled={running || attaching}.
    turn_running(s) || s.attaching
}

fn plus_is_open(s: &State) -> bool {
    s.plus_menu && !plus_disabled(s)
}

fn toggle_plus(s: &mut State) {
    if plus_disabled(s) {
        return;
    }
    let open = !s.plus_menu;
    close_composer_menus(s);
    s.plus_menu = open;
}

/// PlusMenu.tsx:153–155,207–215; Composer.tsx:2281–2286. A running turn disables
/// both the trigger and its satellites, and closes the menu for the next idle turn.
fn plus_seat(s: &State, l: &crate::look::controls::Look) -> El {
    let disabled = plus_disabled(s);
    let open = plus_is_open(s);
    let glyph = crate::look::controls::glyph(l, &PLUS_GLYPH, DROPLET_ICON, Some(l.c("chip-text")))
        .key("plus-mark")
        .rotate(if open { PLUS_OPEN_TURN } else { 0.0 });
    let mut plus = droplet(l)
        .key("plus")
        .child(glyph)
        .role("button")
        .label(if open { "Close the menu" } else { "Attach files or choose a folder" })
        .expanded(open)
        .focusable(!disabled)
        // shell.css:21993–21996: both the main and satellite buttons have
        // the same keyboard-only ring, 2px wide and 2px clear of the circle.
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .disabled(disabled);
    if !s.reduced_motion.get() {
        plus = plus.live_offset(&s.plus_dip.offset);
    }
    if matches!(&s.plus_dip.phase, Some(DipPhase::NextFrame)) {
        // A close_composer_menus caller may have no Tx at hand (switching
        // mode, for example). When the main droplet is still mounted, ask
        // for the animation's first sample on the next paint frame.
        plus = plus.child(el().key("plus-anticipation-start")
            .absolute(0.0, 0.0).size(0.0, 0.0).a11y_hidden()
            .on_layout_tx(|s: &mut State, _, tx| {
                if matches!(&s.plus_dip.phase, Some(DipPhase::NextFrame)) {
                    tx.paint_after(Duration::ZERO);
                }
            }));
    }
    if disabled {
        // Off, it keeps its press from the box behind it (Composer.tsx:1403).
        plus = plus.opacity(PLUS_DISABLED).hit();
        if s.plus_menu {
            // This marker only mounts for the transition from open to disabled. It
            // clears the held state even though no satellites survive that draw.
            plus = plus.child(el().key("plus-close-for-run").absolute(0.0, 0.0).size(0.0, 0.0).a11y_hidden()
                .on_layout(|s: &mut State, _| {
                    if plus_disabled(s) {
                        s.plus_menu = false;
                    }
                }));
        }
    } else {
        if !open {
            plus = plus.help("Attach files, or choose the folder teammates work in");
        } else {
            // PlusMenu.tsx:137–150: close on outside pointer-down, but the
            // separately anchored satellites are part of the same seat.
            plus = plus.on_press_outside(|s: &mut State, target, _| {
                if !target.is_some_and(|path| path.split('/').any(|part| part == "plus-menu")) {
                    close_plus(s);
                }
            });
        }
        // Chromium's native button (PlusMenu.tsx:207–215) also activates on Return.
        // Rune reserves Return on a plain button for the window default; Space still uses on_press.
        plus = plus.on_press(toggle_plus).on_key(|s: &mut State, ev, tx| {
            if ev.key != rune::Key::Enter || ev.mods != rune::Mods::default() { return false; }
            if !tx.key_repeat() { toggle_plus(s); }
            true
        });
    }
    plus
}

/// The gooey +'s satellites, open (PlusMenu.tsx): Attach files (the system's picker, opening in the conversation's
/// folder; a file outside it is attached as the drop path attaches one) and Choose a folder (Home's folder dialog), each
/// a droplet with its words beside it on the liquid's own surface, outside the liquid.
fn plus_menu(s: &State, l: &crate::look::controls::Look, teammate: &Teammate) -> El {
    let folder = conversation_folder(s).map(|path| path.to_string_lossy().into_owned())
        .or_else(|| teammate.folder.clone()).or_else(|| s.home.folder_path.clone());
    let attach = {
        let folder = folder.clone();
        move |s: &mut State, tx: &mut rune::Tx| {
            if !plus_is_open(s) {
                return;
            }
            close_plus(s);
            let Some(origin) = crate::composer_wiring::attachment_origin(s) else { return };
            s.attaching = true;
            let options = rune::FileDialogOptions {
                title: "Attach a file".into(),
                directory: folder.clone().map(std::path::PathBuf::from),
                ..Default::default()
            };
            tx.open_file(options, move |s: &mut State, answer, _tx| {
                // Composer.tsx:1773 clears attaching on every answer.
                s.attaching = false;
                match answer {
                    Ok(Some(path)) => crate::composer_wiring::attach_paths_at(s, &[path], false, origin),
                    Ok(None) => {} // Cancelling the picker does not say that it failed.
                    // Composer.tsx:1772: the rejected picker leaves the message untouched.
                    Err(_) => s.composer_note = Some("Those files could not be attached. Your message is untouched.".into()),
                }
            });
        }
    };
    let choose = |s: &mut State, tx: &mut rune::Tx| {
        if !plus_is_open(s) {
            return;
        }
        close_plus(s);
        crate::restored_folders_card::choose_workspace(s, tx);
    };
    let size = WORDS_SIZE;
    let words_h = size * WORDS_LEADING + 2.0 * WORDS_PAD_Y;
    let words = |key: &str, said: &str, at: (f32, f32)| {
        let mut w = row()
            .key(key.to_owned())
            .px(WORDS_PAD_X)
            .py(WORDS_PAD_Y)
            .radius(WORDS_RADIUS)
            .fill(l.c("plusmenu-fill"))
            .child(text(said.to_owned()).font(rune::TextStyle { weight: WORDS_WEIGHT, ..type_::BODY }.lh(size * WORDS_LEADING)).color(l.c("chip-text")).no_wrap())
            .a11y_hidden()
            .absolute(at.0, LIQUID_ABOVE + at.1 - words_h / 2.0);
        for shadow in l.t.shadows("plusmenu-shadow") {
            w = w.box_shadow(shadow);
        }
        w.box_shadow(rune::Shadow { inset: true, spread: WORDS_EDGE, color: l.c("border-card"), ..Default::default() })
    };
    let satellite = |key: &str, icon: &'static rune::Icon, label: &str, at: (f32, f32)| {
        droplet(l)
            .key(key.to_owned())
            .child(crate::look::controls::glyph(l, icon, DROPLET_ICON, Some(l.c("chip-text"))))
            .hover(l.c("hover-surface"))
            // PlusMenu.tsx:186–195: each mounted droplet is its own button in Tab order.
            .role("button")
            .focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .label(label.to_owned())
            .absolute(at.0, LIQUID_ABOVE + at.1)
    };
    let folder_label = if folder.is_none() { "Choose a folder — none is chosen yet" } else { "Choose a folder" };
    let attach_words = attach.clone();
    el()
        .key("plus-menu")
        .size(0.0, LIQUID_ABOVE)
        .role("menu")
        .child(satellite("plus-attach", &SATELLITE_FILE, "Attach files", ATTACH_AT).help("Attach files").on_press_tx(attach))
        .child(satellite("plus-folder", &SATELLITE_FOLDER, folder_label, FOLDER_AT).help("Choose a folder").on_press_tx(choose))
        .child(words("plus-attach-words", "Attach files", ATTACH_WORDS_AT).on_press_tx(attach_words))
        .child(words("plus-folder-words", "Choose a folder", FOLDER_WORDS_AT).on_press_tx(choose))
        .anchored("plus", rune::Side::Top, rune::Align::Start, 0.0)
}

/// Where the open conversation's next turn runs, for the folder chip and the window title: the runner's own choice
/// (native::run_folder_choice), so neither names a folder the runner would not use. Before a conversation is open, or
/// with no data folder, where a new turn would run.
pub(crate) fn conversation_run_folder(s: &State, teammate: Option<&Teammate>) -> native::RunFolder {
    conversation_folders(s, teammate).0
}

/// The open conversation's run folder (as above) and, beside it, where a NEW conversation would start (the same choice
/// with no earlier turn), for the chip's hover when the two differ.
pub(crate) fn conversation_folders(s: &State, teammate: Option<&Teammate>) -> (native::RunFolder, native::RunFolder) {
    let recorded = recorded_workspace(s, teammate);
    let mate = teammate.or_else(|| s.ledger.as_ref().map(|pane| &pane.header));
    // Nothing to ask the runner (no data folder or no teammate): where a new turn would start. An empty path means
    // no folder is known at all; chip_folder names it as none (the chip's "No folder").
    let open = || {
        native::RunFolder::Here(
            mate.and_then(|t| t.folder.clone()).or_else(|| s.home.folder_path.clone()).map(std::path::PathBuf::from).unwrap_or_default(),
        )
    };
    let (Some(store), Some(mate)) = (s.data.as_ref(), mate) else {
        return (open(), open());
    };
    let turns = s.ledger.as_ref().map_or((0, false), |pane| (pane.snapshot.turn_metas.len(), pane.snapshot.running));
    let key = (store.root().to_path_buf(), mate.folder.clone(), s.home.folder_path.clone(), recorded.clone(), turns);
    if let Some(known) = RUN_FOLDERS.with(|m| m.borrow_mut().get(&key).cloned()) {
        return known;
    }
    let choose = |recorded: Option<&str>| native::run_folder_choice(store, store.electron(), mate, None, recorded).unwrap_or_else(|_| open());
    let chosen = (choose(recorded.as_deref()), choose(None));
    RUN_FOLDERS.with(|m| {
        m.borrow_mut().insert(key, chosen.clone());
    });
    chosen
}

/// The folder the open conversation's last turn recorded, by its id.
pub(crate) fn recorded_workspace(s: &State, teammate: Option<&Teammate>) -> Option<String> {
    s.ledger
        .as_ref()
        .filter(|pane| teammate.is_none_or(|t| pane.header.id == t.id))
        // The runner reads only the turn it continues (the last one: resolve_run_folder's turn_records), never an
        // earlier turn's folder.
        .and_then(|pane| match pane.snapshot.turn_metas.last() {
            Some(turn) => turn.workspace_id.clone(),
            // App.tsx:7551–7556 starts the folder change from the history row, not the later transcript.
            None => opening_summary(s, pane).and_then(|summary| summary.workspace_id.clone()),
        })
}

/// The folder everything beside the open conversation is about: Changes, the Folder button, its pull request, Undo and
/// the files its replies name. Electron has one folder for all of these because opening a conversation takes the window
/// to its folder (App.tsx:7618–7623, 0.458). This window keeps its own folder for new conversations
/// (KNOWN-DIFFERENCES, 2 Dec), so they read where the conversation ran, as the title and the folder chip do. None when
/// that folder is gone or unknown: another folder's changes are never shown as this conversation's.
pub(crate) fn conversation_folder(s: &State) -> Option<std::path::PathBuf> {
    // "native" is the placeholder of a record that names no folder (native::run_folder_choice).
    if s.data.is_some() && recorded_workspace(s, None).is_some_and(|id| id != "native") {
        return match conversation_run_folder(s, None) {
            native::RunFolder::Here(path) if !path.as_os_str().is_empty() => Some(path),
            _ => None,
        };
    }
    selected_conversation(s)
        .and_then(|(mate, _)| mate.folder.as_deref())
        .or(s.home.folder_path.as_deref())
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from)
        // Neither names one: the runner's own choice, which reads the saved folder (native::folder_for).
        .or_else(|| match conversation_run_folder(s, selected_conversation(s).map(|(mate, _)| mate)) {
            native::RunFolder::Here(path) if !path.as_os_str().is_empty() => Some(path),
            _ => None,
        })
}

type RunFolderKey = (std::path::PathBuf, Option<String>, Option<String>, Option<String>, (usize, bool));

/// Forgets the choices made so far: a folder deleted or added since is seen on the next frame. Called when the window
/// gains focus (main.rs on_window_focus) and when a send is refused; a turn that starts or ends changes the key itself.
pub(crate) fn forget_run_folders() {
    RUN_FOLDERS.with(|m| m.borrow_mut().clear());
}

thread_local! {
    /// Choices already made, so a frame reads no file: keyed by what the window holds that the choice reads (the
    /// files it reads are seen again on focus, when a send is refused, and when a turn starts or ends).
    static RUN_FOLDERS: std::cell::RefCell<locust_core::recent_cache::RecentCache<RunFolderKey, (native::RunFolder, native::RunFolder)>> =
        std::cell::RefCell::new(locust_core::recent_cache::RecentCache::new(64));
}

/// The chip's folder, and the runner's refusal when it would refuse (said on hover, the name in the warning tone).
pub(crate) fn chip_folder(choice: &native::RunFolder) -> (Option<String>, Option<String>) {
    let folder = match choice {
        native::RunFolder::Here(path) if !path.as_os_str().is_empty() => Some(path.to_string_lossy().into_owned()),
        native::RunFolder::Gone(path) => Some(path.clone()),
        _ => None,
    };
    (folder, choice.refusal())
}

/// The composer folder stays quiet; the hover description explains where the turn runs.
fn folder_chip(
    l: &crate::look::controls::Look,
    folder: Option<&str>,
    home: Option<&str>,
    windows: bool,
    system: Option<&str>,
    refusal: Option<&str>,
    new_folder: Option<&str>,
    hovered: bool,
    narrow: bool,
) -> El {
    let word = folder
        .map(locust_core::folders::folder_name)
        .unwrap_or_else(|| "No folder".into());
    // The chip keeps its grey whatever the folder (Composer.tsx:2700-2702, 0.803: no yellow on the folder chip); a
    // refused next turn is said in the hover and by the send itself.
    let help = match (refusal, new_folder) {
        (Some(refusal), _) => refusal.to_owned(),
        (None, Some(new_folder)) => locust_core::thread_view::conversation_folder_help(folder.unwrap_or_default(), new_folder),
        (None, None) => locust_core::thread_view::folder_help(folder, home, windows, system),
    };
    crate::look::controls::composer_folder_chip(
        l,
        crate::look::controls::glyph(l, &crate::look::icons::FOLDER, 13.0,
            Some(crate::look::controls::composer_footer_ink(l, hovered))),
        &word,
        // Composer.tsx:2693–2711 and shell.css:25233–25243 at 3f8b2e0b2:
        // "No folder" is information, not a chosen folder's expendable caption.
        narrow && folder.is_some(),
        hovered,
    )
    .key("folder-chip")
    .help(help)
}

#[cfg(test)]
#[path = "composer_footer_chip_tests.rs"]
mod composer_footer_chip_tests;

#[cfg(test)]
mod renderer_folder_chip_tests {
    use super::*;
    fn hover(path: &str) -> rune::Runtime<String> {
        let path = path.to_owned();
        let mut rt = rune::Runtime::new(
            path,
            |path, _| {
                col().padding(24.0).child(folder_chip(
                    &crate::look::controls::Look::new(true),
                    Some(path),
                    Some(r"C:\Users\person"),
                    true,
                    None,
                    None,
                    None,
                    false,
                    false,
                ))
            },
            (1000., 500.),
            rune::Env::new(true, 1.),
        );
        rt.frame(0.);
        let (x, y) = rt.find("folder-chip").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..100 {
            rt.frame(0.016);
        }
        rt
    }
    fn help_words(tree: &serde_json::Value) -> String {
        match tree {
            serde_json::Value::String(word) => word.clone(),
            serde_json::Value::Array(items) => items.iter().map(help_words).collect::<Vec<_>>().join("\n"),
            serde_json::Value::Object(items) => items.values().map(help_words).collect::<Vec<_>>().join("\n"),
            _ => String::new(),
        }
    }
    fn words(rt: &rune::Runtime<String>) -> String {
        help_words(&rt.accessibility_json())
    }
    #[cfg(windows)]
    #[test]
    fn job251_both_real_folder_chip_hovers_use_ordinary_words_without_changing_the_record() {
        let recorded=r"\\?\C:\fixture\old";
        let future=r"\\?\C:\fixture\new";
        let rt=hover(recorded);
        assert!(words(&rt).contains(r"New conversations work in C:\fixture\old"),"{}",words(&rt));
        assert_eq!(rt.state,recorded);
        let mut rt=rune::Runtime::new((recorded.to_owned(),future.to_owned()),|paths,_|{
            col().padding(24.0).child(folder_chip(
                &crate::look::controls::Look::new(true),Some(&paths.0),None,true,None,None,Some(&paths.1),false,false))
        },(1000.,500.),rune::Env::new(true,1.));
        rt.frame(0.);
        let (x,y)=rt.find("folder-chip").unwrap();
        rt.pointer_move(x,y);
        for _ in 0..100{rt.frame(0.016);}
        let shown=help_words(&rt.accessibility_json());
        assert!(shown.contains(r"This conversation works in C:\fixture\old. New conversations work in C:\fixture\new."),"{shown}");
        assert_eq!(rt.state,(recorded.to_owned(),future.to_owned()));
    }
    #[test]
    fn says_why_in_its_hover_for_a_folder_like_claude_in_the_chips_own_colour() {
        let rt = hover(r"C:\Users\person\.claude");
        assert!(words(&rt).contains("This is .claude, where the agents keep their own settings: a teammate here reads it as its project, sign-in files included."), "{}", words(&rt));
        assert!(!words(&rt).contains("Start this conversation"));
    }
    #[test]
    fn the_thread_attaches_the_warning_to_its_effective_folder_chip() {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap();
        let path = format!("{home}/.claude");
        let mut s = State::default();
        crate::team_scene(&mut s);
        for mate in &mut s.teammates {
            mate.folder = None;
        }
        s.home.folder_path = Some(path.clone());
        let mut rt = rune::Runtime::new(
            s,
            |s, _| thread_view(s, &Palette::new(true)),
            (1200., 900.),
            rune::Env::new(true, 1.),
        );
        rt.frame(0.);
        let (x, y) = rt.find("folder-chip").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..100 {
            rt.frame(0.016);
        }
        let words = help_words(&rt.accessibility_json());
        assert!(words.contains(&format!("New conversations work in {path}. This is .claude,")), "{words}");
    }
    #[test]
    fn stays_as_it_was_for_a_project_folder_control() {
        let rt = hover(r"C:\Users\person\Documents\shop");
        assert!(
            words(&rt).contains(r"New conversations work in C:\Users\person\Documents\shop"),
            "{}",
            words(&rt)
        );
        assert!(!words(&rt).contains("sign-in files"));
    }
}

/// `freeModelsThatAnswered` over the runs this window has listed: a free model that finished a run here is offered
/// before the catalogue's own order (a-free-model-that-answered-comes-first).
pub(super) fn free_models_answered_here(s: &State) -> Vec<String> {
    let runs: Vec<locust_core::connectors_off::RunSeen<'_>> = s
        .ledger_summaries
        .values()
        .map(|m| locust_core::connectors_off::RunSeen {
            runtime: &m.runtime,
            model: &m.model,
            phase: if m.running { "running" } else if m.failed { "failed" } else if m.cancelled { "cancelled" } else { "completed" },
            at: &m.updated,
        })
        .collect();
    locust_core::connectors_off::free_models_that_answered(&runs)
}

#[cfg(test)]
mod free_answered_tests {
    use super::*;

    fn summary(id: &str, model: &str, failed: bool, cancelled: bool, updated: &str) -> locust_core::ledger::Summary {
        locust_core::ledger::Summary { mission_id: id.into(), runtime: "opencode".into(), model: model.into(), failed, cancelled, updated: updated.into(), ..Default::default() }
    }

    /// The window feeds what it has listed into the rule: the newest finished free model first, a stopped one not at all.
    #[test]
    fn the_window_offers_the_free_model_that_finished_a_run_here_and_never_one_that_was_stopped() {
        let mut s = State::default();
        for m in [
            summary("m1", "opencode/muse-spark-1.3-contributor-free", false, false, "2026-09-29T10:00:00Z"),
            summary("m2", "opencode/mimo-v2.6-flash-free", false, false, "2026-09-30T10:00:00Z"),
            summary("m3", "opencode/ling-3.0-flash-fin-free", false, true, "2026-09-30T12:00:00Z"),
        ] {
            s.ledger_summaries.insert(m.mission_id.clone(), m);
        }
        assert_eq!(free_models_answered_here(&s), vec!["opencode/mimo-v2.6-flash-free".to_owned(), "opencode/muse-spark-1.3-contributor-free".to_owned()]);
    }
}

#[cfg(test)]
#[path = "composer_menus_tests.rs"]
mod composer_menus_tests;

#[cfg(test)]
#[path = "working_row_states_tests.rs"]
mod working_row_states_tests;

#[cfg(test)]
#[path = "plus_menu_words_tests.rs"]
mod plus_menu_words_tests;

#[cfg(test)]
#[path = "live2_engine_label_tests.rs"]
mod live2_engine_label_tests;

#[cfg(test)]
#[path = "stop_beam_ui_tests.rs"]
mod stop_beam_ui_tests;

#[cfg(test)]
#[path = "loading_said_once_tests.rs"]
mod loading_said_once_tests;

#[cfg(test)]
#[path = "the_box_foot_reads_like_electrons_tests.rs"]
mod the_box_foot_reads_like_electrons_tests;

#[cfg(test)]
#[path = "account_on_chip_tests.rs"]
mod account_on_chip_tests;

#[cfg(test)]
#[path = "first_send_drawn_tests.rs"]
mod first_send_drawn_tests;

#[cfg(test)]
#[path = "composer_box_layout_tests.rs"]
mod composer_box_layout_tests;

#[cfg(test)]
#[path = "composer_box_outline_tests.rs"]
mod composer_box_outline_tests;

#[cfg(test)]
#[path = "the_message_box_rim_fades_tests.rs"]
mod the_message_box_rim_fades_tests;

#[cfg(test)]
#[path = "the_header_icons_rest_alike_tests.rs"]
mod the_header_icons_rest_alike_tests;

#[cfg(test)]
#[path = "the_stop_ring_fits_a_narrow_window_tests.rs"]
mod the_stop_ring_fits_a_narrow_window_tests;

#[cfg(test)]
#[path = "each_motion_of_lane_4_ends_and_asks_for_no_frame_tests.rs"]
mod each_motion_of_lane_4_ends_and_asks_for_no_frame_tests;
#[cfg(test)]
#[path = "model_chip_layout_tests.rs"]
mod model_chip_layout_tests;

/// Whether a synthetic scene (`s.demo`) marks this window's own running turn at the open tip (`s.own_turn`),
/// so the composer draws Electron's Stop disc (`stopPress.ts:6-9, 37-39`, `App.tsx:463, 7176`,
/// `Composer.tsx:2315` `running && !canQueue`, including while `starting`/sending) while `can_stop`
/// stays false (keeping `setup`/`poll` off disk and demo presses harmless).
fn demo_own_turn_running(s: &State) -> bool {
    s.demo
        && s.flight.is_some()
        && s.own_turn.as_ref().is_some_and(|own| {
            selected_conversation(s)
                .is_some_and(|(_, c)| c.conversation_id.as_deref() == Some(own.conversation.as_str()))
                && s.ledger.as_ref().is_none_or(|p| {
                    p.snapshot.running && own.tip.as_deref() == Some(p.snapshot.tip.as_str())
                })
        })
}

/// Electron's `markedCancelling` (`App.tsx:757-759` at `3f8b2e0b2`): a Stop press clears any transient
/// composer error and cancels only while the turn is still stoppable. A press landing after the turn has
/// ended (state changed after the draw and before the next frame) must leave the state untouched.
fn press_composer_stop(s: &mut State) {
    if !stop_press_ui::offered(s) || s.stopping.is_pending() {
        return;
    }
    s.composer_note = None;
    stop(s);
}

#[cfg(test)]
#[path = "composer_send_controls_tests.rs"]
mod composer_send_controls_tests;

#[cfg(test)]
#[path = "running_thread_stop_tests.rs"]
mod running_thread_stop_tests;

#[cfg(test)]
#[path = "thread_header_geometry_tests.rs"]
mod thread_header_geometry_tests;

#[cfg(test)]
#[path = "composer_accessibility_tests.rs"]
mod composer_accessibility_tests;

/// The send button on its metal (`MetalSend`): metal-fx's own frames behind it (look/send_metal.rs), still at rest and
/// moving while the pointer or keyboard focus is on a Send that can be pressed, or always when Settings > Send button >
/// When it moves is "Always on"; "Off" leaves the button as it is. Empty, the frame's disc is the button's ground and the
/// button gives up its own fill. `ready`: the button keeps its solid fill over the whole disc, as Electron's
/// `.lc-send:not(:disabled)` rule wins over metal-fx's (Big Brother's render, 4 Dec): the ring is hidden, the halo shows.
fn with_send_metal(s: &State, button: El, ready: bool, dark: bool) -> El {
    let settings = &s.settings_panel.settings;
    let Some(metal) = crate::look::send_metal::ring(&settings.metal, &settings.metal_strength, dark, ready) else {
        crate::look::send_metal::forget();
        return button;
    };
    let size = crate::look::controls::SEND_SIZE;
    // The library clears the button's own disc whether or not there is something to send: its ground and ring show.
    let button = button.fill(rune::Color::TRANSPARENT).border(0.0, rune::Color::TRANSPARENT);
    // metal-fx 2.0.10's circle ground under the transparent button (dist/index.es.js:2392-2405; shell.css:26182-26189):
    // the baked frame covers it pixel for pixel, but it is the layer Electron's tree has there.
    let ground = if dark { rune::color::hex("#272727").expect("metal-fx dark ground") } else { rune::Color::WHITE };
    row().key("send-metal-host").w(size).h(size).radius(crate::look::shape::disc_radius(size)).fill(ground)
        .on_hover_change(|s: &mut State, inside: bool, _tx: &mut Tx| s.send_metal_awake = inside)
        .on_focus_change(|s: &mut State, within: bool, _tx: &mut Tx| s.send_metal_focused = within)
        .child(metal)
        .child(button)
}

#[cfg(test)]
#[path = "recorded_header_tests.rs"]
mod recorded_header_tests;

#[cfg(test)]
#[path = "agy_picker_effort_tests.rs"]
mod agy_picker_effort_tests;

#[cfg(test)]
#[path = "thread_scroll_thumb_tests.rs"]
mod thread_scroll_thumb_tests;

#[cfg(test)]
mod home_composer_tests {
    use super::*;

    // case: App.tsx composerRouteFor reads a fresh pick on Home independently of followRouteOf
    #[test]
    fn the_home_model_chip_reads_its_own_pick_and_no_teammates_saved_route() {
        let mut s = State::default();
        scenes::team_scene(&mut s);
        scenes::seed_picture_agents(&mut s);
        s.selected = 2;
        s.picks.insert("scout".into(), TurnPick {
            model: "gemini-4-neon".into(), effort: Some("medium".into()), runtime: Some("cursor".into()), account: None,
        });
        pages::show(&mut s, pages::Page::Home);
        const COMPOSER: &str = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");
        let invitation = COMPOSER.split_once("teammateName === undefined ? '").unwrap().1
            .split(char::from(39)).next().unwrap();
        assert_eq!(composer_placeholder(&s), invitation);
        let mut rt = rune::Runtime::new(s, view, (1215.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let chip = |rt: &rune::Runtime<State>| {
            rt.elements().into_iter().find(|el| el.key.as_deref() == Some("model-chip"))
                .and_then(|el| el.label).expect("model chip")
        };
        let saved = chip(&rt);
        assert!(!saved.contains("DeepSeek") && !saved.contains("Neon"), "Home is nobody's box: {saved}");
        rt.update(|s, _| pick_composer_model(s, LEDGER_TARGET, TurnPick {
            model: "gpt-6.1-sol".into(), effort: None, runtime: Some("codex".into()), account: None,
        }));
        rt.frame(0.0);
        let picked = chip(&rt);
        assert!(picked.contains("Sol") && !picked.contains("DeepSeek"), "{picked}");
        rt.update(|s, _| pages::show(s, pages::Page::Conversation));
        rt.frame(0.0);
        assert!(chip(&rt).contains("Neon"));
    }

}

#[cfg(test)]
#[path = "composer_turn_transition_tests.rs"]
mod composer_turn_transition_tests;

#[cfg(test)]
#[path = "thread_header_held_tools_tests.rs"]
mod thread_header_held_tools_tests;
