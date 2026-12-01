//! Each runtime's own slash commands in the `/` menu (Electron 0.426, `slashCommands.ts` `runtimeSlashCommands`), and
//! Compact now from the context ring (0.797, `compactNow.ts`, `ContextRing.tsx`).
//!
//! The lists are kept by the engine as each runtime tells them (`locust_core::runtime_commands`); the window reads them
//! in a job at start and again whenever a turn ends, never while drawing.

use super::*;
use locust_core::compact_now::{self, CompactOffer, OfferInput};
use locust_core::runtime_commands::CommandInfo;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Commands {
    pub by_runtime: BTreeMap<String, Vec<CommandInfo>>,
    pub asked: bool,
    pub was_running: bool,
    /// The context ring's menu is open.
    pub ring_open: bool,
    /// Claude Code's own `/context` estimate for the conversation's last finished turn (0.806), read when the menu
    /// opens; nothing for another agent, while a turn runs, or when it could not be read.
    pub breakdown: Option<locust_core::claude_context::ClaudeContextBreakdown>,
    /// The conversation the breakdown is read for, while the menu is open on a finished Claude turn.
    pub breakdown_for: Option<String>,
    /// The read for `breakdown_for`. The one guard against a stale answer: every change of `breakdown_for` asks again
    /// or cancels, and `Latest` drops whatever an older ask answers, landed or not.
    pub breakdown_job: Latest<Option<locust_core::claude_context::ClaudeContextBreakdown>>,
}

/// Read the lists at start and after every turn ends.
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if let Some(lists) = s.runtime_commands_job.take() {
        s.runtime_commands.by_runtime = lists;
        changed = true;
    }
    let running = turn_running(s);
    let ended = s.runtime_commands.was_running && !running;
    s.runtime_commands.was_running = running;
    if (!s.runtime_commands.asked || ended) && !s.runtime_commands_job.is_pending()
        && let Some(store) = s.data.clone()
    {
        s.runtime_commands.asked = true;
        s.runtime_commands_job.request(store, |store| locust_core::runtime_commands::for_store(&store).list());
    }
    changed |= read_breakdown(s, running);
    changed
}

/// Composer.tsx's breakdown effect: read when the menu opens on a Claude conversation whose turn has ended, and
/// dropped whenever that stops being so; read off the window's thread, as the engine runs `/context` to answer.
fn read_breakdown(s: &mut State, running: bool) -> bool {
    let wanted = if s.runtime_commands.ring_open && !running && conversation_runtime(s).as_deref() == Some("claude") {
        selected_conversation(s).and_then(|(_, c)| c.conversation_id.clone())
    } else {
        None
    };
    let mut changed = false;
    if wanted != s.runtime_commands.breakdown_for {
        changed = s.runtime_commands.breakdown.take().is_some();
        s.runtime_commands.breakdown_for = wanted.clone();
        match wanted {
            Some(id) => s.runtime_commands.breakdown_job.request(id, |id| locust_core::native::read_claude_context(&id)),
            None => s.runtime_commands.breakdown_job.cancel(),
        }
    }
    if let Some(read) = s.runtime_commands.breakdown_job.take() {
        s.runtime_commands.breakdown = read;
        changed = true;
    }
    changed
}

/// The conversation's runtime: the one its last turn ran on, else the teammate's.
fn conversation_runtime(s: &State) -> Option<String> {
    selected_conversation(s).and_then(|(t, _)| t.runtime.clone())
}

fn runtime_name(runtime: &str) -> &'static str {
    crate::compare_view::runtime_display_name(runtime)
}

/// The menu rows for the conversation's runtime's own commands.
pub(super) fn menu_rows(s: &State) -> Vec<composer::SlashCommand> {
    let Some(runtime) = conversation_runtime(s) else { return Vec::new() };
    let Some(rows) = s.runtime_commands.by_runtime.get(&runtime) else { return Vec::new() };
    let rows: Vec<(String, String, String)> = rows.iter().map(|c| (c.name.clone(), c.description.clone(), c.argument_hint.clone())).collect();
    composer::runtime_slash_commands(runtime_name(&runtime), &rows)
}

/// Writing a runtime command's arguments (`/name ` and what follows): the menu stays shut so Enter sends.
pub(super) fn writing_arguments(s: &State) -> bool {
    let text = s.draft.text.trim_start();
    let Some(rest) = text.strip_prefix('/') else { return false };
    let name: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    rest.len() > name.len() && menu_rows(s).iter().any(|c| c.name.eq_ignore_ascii_case(&name))
}

/// What Compact now offers for this conversation, or nothing (the ring then stays a ring).
pub(super) fn offer(s: &State) -> Option<(CompactOffer, &'static str)> {
    let runtime = conversation_runtime(s)?;
    let name = runtime_name(&runtime);
    // The route chip's runtime for the next message: another agent picked for this turn, else the conversation's.
    let teammate = selected_conversation(s).map(|(t, _)| t.id.clone())?;
    let next = s.picks.get(&teammate).and_then(|p| p.runtime.clone()).unwrap_or_else(|| runtime.clone());
    let offer = compact_now::compact_offer(&OfferInput {
        runtime: Some(&runtime),
        next_runtime: &next,
        runtime_name: name,
        commands: &s.runtime_commands.by_runtime,
        running: turn_running(s),
        queued: crate::composer_wiring::queue_front(s).is_some(),
        elsewhere: s.compare.composer_mode != crate::compare_view::CompareComposerMode::Direct || s.edit.editing.is_some(),
    })?;
    Some((offer, name))
}

/// Compact now: `/compact` as the conversation's next message, exactly what typing it would send, with whatever is in
/// the box kept; while a turn runs it waits in line instead.
pub(super) fn compact(s: &mut State, tx: &mut Tx) {
    let Some((offer, _)) = offer(s) else { return };
    if matches!(&offer, CompactOffer::Refused(_)) {
        return;
    }
    s.runtime_commands.ring_open = false;
    let kept = s.draft.text.clone();
    match offer {
        CompactOffer::Refused(_) => {}
        CompactOffer::AfterTurn => {
            crate::composer_wiring::enqueue_follow_up(s, "/compact".into(), Vec::new());
        }
        CompactOffer::Ready => {
            s.draft.replace_text("/compact");
            crate::send(s, tx);
            if !kept.is_empty() {
                s.draft.replace_text(kept);
            }
        }
    }
}

/// The ring's menu: what it says, and Compact now beneath (`ContextRing.tsx`).
pub(super) fn menu(s: &State, p: &Palette) -> Option<El> {
    if !s.runtime_commands.ring_open {
        return None;
    }
    let (offer, name) = offer(s)?;
    let l = crate::look::controls::Look::new(p.dark);
    let reading = s.ledger.as_ref()?.snapshot.context.as_ref()?;
    let refused = matches!(offer, CompactOffer::Refused(_));
    // ContextRing.tsx:114–143 and shell.css:13402–13453. The icon sits 2px down,
    // alongside the action name; the muted consequence stays legible when disabled.
    let item_name = compact_now::item_name(&offer);
    let mut item = row().key("compact-now").w_full().px(12.0).py(10.0).gap(l.t.px("space-4"))
        .role("menuitem").label(item_name).disabled(refused).focusable(!refused)
        .child(crate::look::controls::glyph(&l, &crate::look::icons::COLLAPSE, 14.0, Some(l.c("text-secondary")))
            .key("compact-icon").mt(2.0).a11y_hidden())
        .child(col().grow(1.0).shrink().min_w(0.0).gap(2.0)
            .child(text(item_name).key("compact-name").font(l.ty.control.lh(l.t.px("text-control") * type_::LEADING))
                .color(if refused { l.c("text-muted") } else { l.c("text-primary") }).wrap())
            .child(text(compact_now::item_detail(&offer, name)).key("compact-detail")
                .font(type_::BODY.lh(l.t.px("text-description") * 1.4)).color(l.c("text-muted")).wrap()));
    if !refused {
        item = item.hover(l.c("hover-surface-strong")).on_press_tx(compact);
    }
    let mut head = col().key("context-menu-head").w_full().px(l.t.px("space-5")).py(l.t.px("space-4")).gap(2.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(text(reading.sentence()).key("context-menu-reading")
            .font(l.ty.control.lh(l.t.px("text-control") * type_::LEADING).features("'tnum' 1"))
            .color(l.c("text-primary")).wrap());
    // ContextRing.tsx:117: cost and reading share a heading, when there is a reported cost.
    if let Some(total) = s.ledger.as_ref().and_then(|pane| locust_core::benchmark::cost_total(&[pane.snapshot.cost.clone()])) {
        head = head.child(text(format!("This conversation: {}", total.line)).key("context-menu-cost")
            .font(type_::BODY.features("'tnum' 1")).color(l.c("text-muted")).wrap());
    }
    // The later .lc-menu--right rule at shell.css:18270–18275 wins over the earlier 300px declaration.
    let mut menu = col().key("context-ring-menu").w(268.0).max_h(420.0)
        .radius(11.0).clip_rounded(11.0).fill(l.c("bg-raised-2"))
        .border(1.0, l.c("border-strong")).border_layout()
        .role("menu").label("Context")
        .child(col().w_full().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(head)
            .children(crate::context_ring::breakdown(s, &l))
            .child(item));
    for shadow in l.t.shadows("shadow-menu") {
        menu = menu.box_shadow(shadow);
    }
    Some(menu)
}
