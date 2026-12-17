//! Live and saved voice call pieces, placed among the turns of a conversation.

use super::*;
use crate::look::{controls::Look, icons};
use locust_core::call_log::{self, Piece, Place};
use locust_core::store::Store;

#[derive(Default)]
pub(super) struct ThreadCalls {
    pub(super) saved: Vec<serde_json::Value>,
    open: std::collections::HashSet<String>,
}

pub(super) fn read(store: &Store, metas: &[ledger::Metadata]) -> Vec<serde_json::Value> {
    let ids: Vec<_> = metas.iter().map(|meta| meta.mission_id.as_str()).collect();
    if ids.is_empty() {
        return Vec::new();
    }
    call_log::list(store, &ids)
}

fn length(call: &serde_json::Value) -> String {
    let start = call["startedAt"].as_f64().unwrap_or_default();
    let stop = call["endedAt"]
        .as_f64()
        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis() as f64);
    let seconds = ((stop - start) / 1000.0).round().max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub(super) fn pieces(s: &State) -> std::collections::BTreeMap<Place<'_>, Vec<Piece<'_>>> {
    let ids: Vec<_> = s
        .ledger
        .as_ref()
        .into_iter()
        .flat_map(|pane| &pane.snapshot.turn_metas)
        .map(|meta| meta.mission_id.as_str())
        .collect();
    let mut calls = call_log::placements(&s.calls.saved, &ids);
    if let Some(live) = crate::voice_panel::live_thread_call(s) {
        for (place, pieces) in call_log::placements(std::slice::from_ref(live), &ids) {
            calls.entry(place).or_default().extend(pieces);
        }
    }
    calls
}

pub(super) fn draw(s: &State, p: &Palette, place: &Place<'_>, pieces: &[Piece<'_>]) -> Vec<El> {
    draw_with_live(s, p, place, pieces, crate::voice_panel::live_thread_call(s))
}

fn draw_with_live(s: &State, p: &Palette, place: &Place<'_>, pieces: &[Piece<'_>], active: Option<&serde_json::Value>) -> Vec<El> {
    pieces
        .iter()
        .filter_map(|piece| {
            let call = piece.call;
            let id = call["callId"].as_str()?;
            let name = call["name"].as_str()?;
            // Disk data cannot impersonate the active call or offer its approval controls.
            let live = active.is_some_and(|active| std::ptr::eq(active, call));
            let open = live || s.calls.open.contains(id);
            let mut view = col().key(format!("call-{id}-{place:?}")).w_full().gap(crate::look::tokens(p.dark).px("space-5"));
            let duration = length(call);
            let l = Look::new(p.dark);
            if piece.first {
                view = view.child(call_head(s, &l, call, id, name, &duration, live, open));
            }
            if open {
                for (index, line) in piece.lines.iter().enumerate() {
                    let words = line["text"].as_str().unwrap_or_default();
                    view = view.child(said_line(s, &l, call, line["role"] == "you", words, false)
                        .key(format!("call-said-{id}-{place:?}-{index}")));
                }
                if live && piece.last {
                    for role in ["you", "voice"] {
                        if let Some(words) = call["partial"][role].as_str().map(str::trim).filter(|words| !words.is_empty()) {
                            view = view.child(said_line(s, &l, call, role == "you", words, true)
                                .key(format!("call-partial-{id}-{role}")));
                        }
                    }
                    view = view.children(crate::voice_panel::connector_cards(s, p, Some(name)));
                } else if piece.last {
                    // The final label rule in shell.css:25914-25953 resets the old mono thread marker.
                    view = view.child(row().key(format!("call-ended-{id}")).w_full().justify_center()
                        .child(text(format!("Call ended · {duration}")).font(call_label()).color(l.c("text-secondary"))));
                }
            }
            if !live && piece.last
                && let Some(summary) = handed_summary(s, call, p)
            {
                view = view.child(summary);
            }
            Some(view)
        })
        .collect()
}

// shell.css:25914-25953 is later than the uppercased mono rules; all three labels now use UI.
fn call_label() -> rune::TextStyle {
    rune::TextStyle { weight: 600.0, ..type_::LABEL }
}

// CallWords.tsx:149-165 and shell.css:23704-23727,23745-23775 at Electron 3f8b2e0b2.
fn call_head(s: &State, l: &Look, call: &serde_json::Value, id: &str, name: &str, duration: &str, live: bool, open: bool) -> El {
    let id = id.to_owned();
    let origin = conversation_draft_key(s);
    if !open {
        let n = call["lines"].as_array().map_or(0, Vec::len);
        let turns = call["turns"].as_array().map_or(0, Vec::len);
        let mut summary = format!("{n} {} said", if n == 1 { "line" } else { "lines" });
        if turns > 0 {
            summary.push_str(&format!(" · asked {name} {turns} {}", if turns == 1 { "time" } else { "times" }));
        }
        return row().key(format!("call-words-{id}")).role("button").expanded(false).focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .w_full().center_y().gap(l.t.px("space-5")).px(14.0).py(10.0)
            .radius(l.t.px("radius-card")).fill(l.c("bg-terminal"))
            .border(1.0, l.c("border-card")).border_layout().hover_border(l.c("hover-border"))
            .child(row().key(format!("call-wave-mark-{id}")).w(30.0).h(30.0).min_w(30.0)
                .radius(crate::look::shape::CALL_WORDS_CALL_HEAD_CALL_WAVE_MARK).border(1.0, l.c("border-control")).center()
                .child(rune::icon(&icons::WAVEFORM, 14.0).color(l.c("text-secondary")).a11y_hidden()))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(format!("Call with {name} · {duration}")).font(rune::TextStyle {
                    weight: 500.0, ..type_::BODY_INHERITED
                }).color(l.c("text-primary")))
                .child(text(summary).font(type_::BODY).color(l.c("text-muted"))))
            .child(text("Show what was said").font(type_::BODY).color(l.c("text-secondary")))
            .on_press(move |s: &mut State| {
                if conversation_draft_key(s) == origin {
                    s.calls.open.insert(id.clone());
                }
            });
    }

    let at = call["startedAt"].as_f64().and_then(|ms| chrono::DateTime::from_timestamp_millis(ms as i64))
        .map(|at| locust_core::time_marker::clock(&at.with_timezone(&chrono::Local), false));
    let title = at.map_or_else(|| format!("Call with {name}"), |at| format!("Call with {name} · {at}"));
    let font = call_label();
    let rule = || row().grow(1.0).h(1.0).fill(l.c("border-hairline"));
    let mut who = row().center_y().gap(7.0);
    if live {
        who = who.child(row().key(format!("call-live-dot-{id}")).w(6.0).h(6.0).radius(crate::look::shape::CALL_WORDS_CALL_HEAD_CALL_LIVE_DOT)
            .fill(l.c("lime")).a11y_hidden());
    }
    who = who.child(text(title).key(format!("call-title-{id}"))
        .font(font).color(l.c("text-secondary")));
    let mut divider = row().key(format!("call-divider-{id}")).w_full()
        .gap(l.t.px("space-4")).center_y().child(rule()).child(who);
    if !live {
        divider = divider.child(text("Hide").key(format!("call-hide-{id}")).role("button").expanded(true)
            .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).radius(crate::look::shape::CALL_WORDS_CALL_HEAD_CALL_HIDE)
            .font(font).hover_group().color(l.c("text-secondary")).group_color(l.c("text-primary"))
            .on_press(move |s: &mut State| {
                if conversation_draft_key(s) == origin {
                    s.calls.open.remove(&id);
                }
            }));
    }
    divider.child(rule())
}

// CallWords.tsx:28-52 and shell.css:23729-23743. The voice line uses the thread's installed prose face and scale.
fn said_line(s: &State, l: &Look, call: &serde_json::Value, person: bool, words: &str, partial: bool) -> El {
    let color = l.c(if partial { "text-muted" } else { "text-primary" });
    let mark = || row().center_y().gap(5.0)
        .child(rune::icon(&icons::MIC, 11.0).color(l.c("text-muted")).a11y_hidden())
        .child(text("Said").font(type_::BODY).color(l.c("text-muted")));
    let reply = &s.settings_panel.settings.reply_size;
    if person {
        let said = locust_core::workspace_settings::ask_sizes(reply).said;
        // CSS caps the intrinsic width; it does not force even a one-word bubble to 78%.
        let mut bubble = col().self_end().max_w_frac(0.78).gap(4.0)
            .child(col().key("call-bubble").self_end().px(l.t.px("space-5")).py(l.t.px("space-4"))
                .radius(l.t.px("radius-card")).fill(l.c("bg-bubble-user"))
                .child(text(words.to_owned()).font(type_::said(said)).color(color).pretty_lines().selectable(!partial)));
        if !partial {
            bubble = bubble.child(mark().self_end());
        }
        return bubble;
    }

    let mut gutter = col().key("call-face-gutter").w(24.0).min_w(24.0).pt(2.0);
    if let Some(teammate) = call["teammateId"].as_str()
        .and_then(|id| s.teammates.iter().find(|t| t.id == id))
    {
        let look = s.looks.get(&teammate.id);
        gutter = gutter.child(crate::look::faces::face(s.image_cache.as_deref(), &teammate.id, "",
            look, 20.0, s.settings_panel.settings.terminal_faces, l).key("call-face").self_center());
    }
    let size = type_::prose_px(reply);
    let mut body = col().min_w(0.0).grow(1.0).gap(4.0)
        .child(text(words.to_owned()).key("call-voice-text").font(type_::prose(reply).lh(size * 1.6))
            .color(color).wrap_anywhere().selectable(!partial));
    if !partial {
        body = body.child(mark());
    }
    row().w_full().gap(l.t.px("space-4")).child(gutter).child(body)
}

fn todo_status(waiting: bool, live: Option<&str>, record: Option<&str>) -> &'static str {
    if waiting { return "Needs you"; }
    match live.or(record) {
        Some("completed") => "Done",
        Some("failed") => "Failed",
        Some("cancelled" | "interrupted") => "Stopped",
        Some("running" | "cancelling") => "Working",
        _ => "Starting",
    }
}

fn turn_on_screen(s: &State, id: &str) -> bool {
    s.ledger.as_ref().is_some_and(|pane| pane.snapshot.turn_metas.iter().any(|meta| meta.mission_id == id))
}

// shell.css:8235-8263,8314-8317 and callTodos.ts:14-21: the text and the tint travel together.
pub(super) fn todo_pill(l: &Look, status: &str) -> El {
    let tone = match status {
        "Needs you" => Some("amber"),
        "Working" => Some("blue"),
        "Failed" => Some("red"),
        "Done" => Some("green"),
        _ => None,
    };
    let (ink, fill, border) = tone.map_or_else(
        || (l.c("text-muted"), rune::Color::TRANSPARENT, l.c("border-hairline")),
        |tone| (l.c(&format!("{tone}-text")), l.c(&format!("{tone}-tint")), l.c(&format!("{tone}-border"))),
    );
    row().px(8.0).py(1.0).radius(crate::look::shape::CALL_WORDS_TODO_PILL_PILL).fill(fill).border(1.0, border).border_layout()
        .child(text(status.to_owned()).font(type_::BODY.lh(type_::BODY.size * 1.5)).color(ink))
}

pub(super) fn todo_status_for(s: &State, id: &str) -> &'static str {
    let live = s.ledger.as_ref().filter(|pane| pane.snapshot.tip == id && pane.snapshot.running)
        .map(|_| if s.stopping.is_pending() { "cancelling" } else { "running" })
        .or_else(|| s.flight.as_ref().filter(|flight| flight.conversation_id.as_deref() == Some(id)).map(|_| "starting"));
    let record = s.recent.iter().find(|row| row.id == id).map(|row| row.state.as_str())
        .or_else(|| s.ledger_summaries.get(id).map(|row| {
            if row.running { "running" }
            else if row.cancelled { "cancelled" }
            else if row.failed { "failed" }
            else { "completed" }
        }));
    todo_status(s.home.waiting_for.contains_key(id), live, record)
}

fn handed_summary(s: &State, call: &serde_json::Value, p: &Palette) -> Option<El> {
    let handed = call["handed"]
        .as_array()
        .filter(|handed| !handed.is_empty())?;
    if handed.len() == 1 && handed[0]["missionId"].as_str().is_some_and(|id| turn_on_screen(s, id)) {
        return None;
    }
    let l = Look::new(p.dark);
    let call_id = call["callId"].as_str()?;
    let count = handed.len();
    let title = format!(
        "From the call · {count} to-do{}",
        if count == 1 { "" } else { "s" }
    );
    // The list has its own four-point gaps; in a thread it also has the terminal card surround (shell.css:23783-23790).
    let mut items = col().gap(4.0).w_full();
    let origin = conversation_draft_key(s);
    for hand in handed {
        let (Some(id), Some(name), Some(task)) = (
            hand["missionId"].as_str(),
            hand["name"].as_str(),
            hand["task"].as_str(),
        ) else {
            continue;
        };
        let status = todo_status_for(s, id);
        let mut row = row().key(format!("call-todo-{id}")).w_full().min_h(26.0).center_y().gap(8.0)
            .child(text(name.to_owned()).font(rune::TextStyle { weight: 600.0, ..type_::LABEL }).color(l.c("text-primary")))
            .child(text(task.to_owned()).key(format!("call-task-{id}")).grow(1.0).shrink().min_w(0.0)
                .font(type_::BODY.lh(type_::BODY.size * 1.45)).color(l.c("text-secondary"))
                .truncate().help(task.to_owned()))
            .child(todo_pill(&l, status).key(format!("call-status-{id}")));
        if !turn_on_screen(s, id) {
            let label = format!("Open {name}’s conversation: {task}");
            let id = id.to_owned();
            let call_id = call_id.to_owned();
            let origin = origin.clone();
            row = row.child(
                todo_open_control(&l).key(format!("call-todo-open-{id}")).role("button").label(label)
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        if conversation_draft_key(s) != origin || turn_on_screen(s, &id)
                            || crate::voice_panel::live_thread_call(s).is_some()
                            || !s.calls.saved.iter().any(|call| call["callId"] == call_id
                                && call["handed"].as_array().is_some_and(|todos| {
                                    todos.iter().any(|todo| todo["missionId"] == id)
                                }))
                        {
                            return;
                        }
                        peer_thread::open_mission_by_id(s, id.clone(), tx)
                    }),
            );
        }
        items = items.child(row);
    }
    Some(col().key(format!("call-handoffs-{call_id}")).role("group").label(title.clone()).w_full()
        .gap(6.0).px(14.0).py(10.0).radius(l.t.px("radius-card")).fill(l.c("bg-terminal"))
        .border(1.0, l.c("border-card")).border_layout()
        .child(text(title).font(call_label()).color(l.c("text-secondary")))
        .child(items))
}

fn todo_open_control(l: &Look) -> El {
    row().py(1.0).px(l.t.px("space-3")).radius(l.t.px("radius-control")).fill(l.c("bg-control"))
        .border(1.0, l.c("border-control")).border_layout()
        .hover(l.c("hover-surface")).hover_border(l.c("border-hover"))
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text("Open").font(type_::BODY).color(l.c("text-secondary")))
}

#[cfg(test)]
#[path = "call_words_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "call_words_port_tests.rs"]
mod port_tests;
