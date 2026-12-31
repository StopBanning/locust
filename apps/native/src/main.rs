use locust_core::{
    approval,
    approval_rule_store,
    approval_rules,
    away,
    browser,
    browser_tools,
    changes,
    checkpoints,
    commit_draft,
    context_usage,
    engine,
    folder_commit,
    folders,
    invariants,
    ledger,
    native,
    office,
    own_command,
    pdf,
    people,
    recovery,
    routines,
    run_cli,
    runtime,
    runtime_terminal,
    shell_path,
    store,
    terminal,
    usage,
    usage_ledger,
    workspace_settings,
};
#[cfg(test)]
use locust_core::ledger_write;
/// `startup_mark!("part")`: that step of the startup path is done, on `--startup-times`' clock (startup_times.rs).
/// Nothing at all in the build that ships.
macro_rules! startup_mark {
    ($name:expr) => {
        #[cfg(any(test, feature = "tooling"))]
        crate::startup_times::mark($name);
    };
}
#[cfg(any(test, feature = "tooling"))]
mod startup_times;
#[cfg(test)]
mod startup_times_tests;
mod look;
#[path = "ui/folder_confirmation.rs"]
mod folder_confirmation;
#[path = "ui/free_offer.rs"]
mod free_offer;
#[path = "ui/busy_continue.rs"]
mod busy_continue;
#[path = "ui/update_banner.rs"]
mod update_banner;
#[path = "ui/window_crash_notice.rs"]
mod window_crash_notice;
#[path = "ui/quit_to_install.rs"]
mod quit_to_install;
#[path = "ui/failure_offers.rs"]
mod failure_offers;
#[path = "ui/rerun_note.rs"]
mod rerun_note;
#[cfg(target_os = "macos")]
mod browser_mac;
#[path = "ui/browser_panel.rs"]
mod browser_panel;
#[path = "ui/context_ring.rs"]
mod context_ring;
#[path = "ui/stop_press_ui.rs"]
mod stop_press_ui;
#[path = "ui/live_handoff.rs"]
mod live_handoff;
#[path = "ui/recovery_card.rs"]
mod recovery_card;
#[path = "ui/reference_chips.rs"]
mod reference_chips;
#[path = "ui/attention_watch.rs"]
mod attention_watch;
#[path = "ui/background_runs.rs"]
mod background_runs;
#[path = "ui/pull_request_chip.rs"]
mod pull_request_chip;
#[path = "ui/rail.rs"]
mod rail;
mod notify;
#[path = "ui/keyboard_sheet.rs"]
mod keyboard_sheet;
#[path = "ui/save_record.rs"]
mod save_record;
#[path = "ui/agents_section.rs"]
mod agents_section;
#[path = "ui/backup_section.rs"]
mod backup_section;
#[path = "ui/restored_folders_card.rs"]
mod restored_folders_card;
#[path = "ui/claude_cloud_panel.rs"]
mod claude_cloud_panel;
#[path = "ui/cloud_tasks.rs"]
mod cloud_tasks;
#[path = "ui/cloud_hours.rs"]
mod cloud_hours;
#[path = "ui/cloud_setup.rs"]
mod cloud_setup;
#[path = "ui/cloud_window.rs"]
mod cloud_window;
#[path = "ui/own_copies.rs"]
mod own_copies;
#[path = "ui/import_dialog.rs"]
mod import_dialog;
#[path = "ui/feedback_dialog.rs"]
mod feedback_dialog;
#[path = "ui/group_settings_dialog.rs"]
mod group_settings_dialog;
#[path = "ui/quit_guard_dialog.rs"]
mod quit_guard_dialog;
mod keyboard_shortcuts;
mod keychain_note;
#[path = "ui/home_panel.rs"]
mod home_panel;
#[path = "ui/people_panel.rs"]
mod people_panel;
#[path = "ui/missions_screen.rs"]
mod missions_screen;
#[path = "ui/memory_card.rs"]
mod memory_card;
#[path = "ui/hover.rs"]
mod hover;
#[path = "ui/effort_slider.rs"]
mod effort_slider;
#[cfg(test)]
#[path = "ui/route_picker_tests.rs"]
mod route_picker_tests;
#[path = "ui/picker_limits.rs"]
mod picker_limits;
#[cfg(test)]
#[path = "ui/the_chip_is_the_run_tests.rs"]
mod the_chip_is_the_run_tests;
#[cfg(test)]
#[path = "ui/the_chip_names_the_route_tests.rs"]
mod the_chip_names_the_route_tests;
#[cfg(test)]
#[path = "ui/electron_composer_chip_tests.rs"]
mod electron_composer_chip_tests;
#[cfg(test)]
#[path = "ui/the_mode_chip_says_the_mode_tests.rs"]
mod the_mode_chip_says_the_mode_tests;
#[cfg(test)]
#[path = "ui/managed_controls_tests.rs"]
mod managed_controls_tests;
#[path = "ui/look_picker.rs"]
mod look_picker;
#[path = "ui/pet_picks.rs"]
mod pet_picks;
#[path = "ui/pet_faces.rs"]
mod pet_faces;
#[path = "ui/chip_mark.rs"]
mod chip_mark;
#[path = "ui/cover_watch.rs"]
mod cover_watch;
#[path = "ui/elsewhere_cover.rs"]
mod elsewhere_cover;
#[path = "ui/reply_actions.rs"]
mod reply_actions;
#[path = "ui/pdf_pages_ui.rs"]
mod pdf_pages_ui;
#[path = "ui/file_code_view.rs"]
mod file_code_view;
#[path = "ui/sheet_view.rs"]
mod sheet_view;
#[path = "ui/markdown_prep.rs"]
mod markdown_prep;
#[path = "ui/routines_panel.rs"]
mod routines_panel;
#[path = "ui/scenes.rs"]
mod scenes;
#[cfg(test)]
#[path = "ui/keychain_note_tests.rs"]
mod keychain_note_tests;
#[cfg(test)]
mod engine_default_tests;
#[cfg(test)]
mod cutover_flags_tests;
#[cfg(test)]
#[path = "ui/mac_frame_tests.rs"]
mod mac_frame_tests;
#[path = "ui/scout_cards.rs"]
mod scout_cards;
#[path = "ui/scout_setting.rs"]
mod scout_setting;
mod settings_pages;
#[path = "ui/settings_panel.rs"]
mod settings_panel;
#[cfg(any(test, feature = "tooling"))]
#[path = "ui/settings_reference_scenes.rs"]
mod settings_reference_scenes;
#[path = "ui/how_it_works.rs"]
mod how_it_works;
#[path = "ui/voice_settings.rs"]
mod voice_settings;
#[path = "ui/terminal_panel.rs"]
mod terminal_panel;
#[cfg(test)]
#[path = "ui/terminal_window_tests.rs"]
mod terminal_window_tests;
#[cfg(test)]
mod door_calls;
#[cfg(test)]
mod engine_calls;
#[path = "ui/usage_panel.rs"]
mod usage_panel;
use scenes::*;
#[path = "ui/composer_wiring.rs"]
mod composer_wiring;
use composer_wiring::*;
#[path = "ui/approval_card.rs"]
mod approval_card;
use approval_card::*;
#[path = "ui/decision_card.rs"]
mod decision_card;
#[path = "ui/edit_check_card.rs"]
mod edit_check_card;
#[path = "ui/handed_files.rs"]
mod handed_files;
#[path = "ui/next_steps.rs"]
mod next_steps;
#[path = "ui/activity_drawers.rs"]
mod activity_drawers;
#[path = "ui/file_icons.rs"]
mod file_icons;
#[path = "ui/step_pictures.rs"]
mod step_pictures;
use activity_drawers::*;
#[path = "ui/voice_panel.rs"]
mod voice_panel;
mod voice_hw;
mod voice_hw_play;
#[path = "ui/call_words.rs"]
mod call_words;
#[path = "ui/messages.rs"]
mod messages;
use messages::*;
#[path = "ui/handoff_divider.rs"]
mod handoff_divider;
#[path = "ui/terminal_divider.rs"]
mod terminal_divider;
#[path = "ui/tag_send.rs"]
mod tag_send;
#[path = "ui/handoff_glances.rs"]
mod handoff_glances;
#[path = "ui/live_list.rs"]
mod live_list;
#[path = "ui/teammate_faces.rs"]
mod teammate_faces;
#[path = "ui/edit_message.rs"]
mod edit_message;
#[path = "ui/peer_thread.rs"]
mod peer_thread;
#[path = "ui/handed_out.rs"]
mod handed_out;
#[path = "ui/exchange_strip.rs"]
mod exchange_strip;
#[path = "ui/prompt_rail.rs"]
mod prompt_rail;
#[path = "ui/jump_to_bottom.rs"]
mod jump_to_bottom;
#[path = "ui/time_marker.rs"]
mod time_marker;
#[path = "ui/auto_names.rs"]
mod auto_names;
#[path = "ui/conversation_list.rs"]
mod conversation_list;
#[path = "ui/view_memo.rs"]
mod view_memo;
#[path = "ui/conversation_search.rs"]
mod conversation_search;
#[path = "ui/settled.rs"]
mod settled;
#[path = "ui/thread_find.rs"]
mod thread_find;
#[path = "ui/thread_find_bar.rs"]
mod thread_find_bar;
use thread_find_bar::*;
#[path = "ui/command_palette.rs"]
mod command_palette;
#[path = "ui/org.rs"]
mod org;
use command_palette::*;
#[path = "ui/beside.rs"]
mod beside;
use beside::*;
#[path = "ui/sidebar.rs"]
mod sidebar;
#[path = "ui/window_glass.rs"]
mod window_glass;
#[path = "ui/working_shimmer.rs"]
mod working_shimmer;
#[path = "ui/working_spark.rs"]
mod working_spark;
#[path = "ui/context_menu.rs"]
mod context_menu;
use sidebar::*;
#[path = "ui/thread_view.rs"]
mod thread_view;
#[path = "ui/idle_teammate.rs"]
mod idle_teammate;
use thread_view::*;
#[path = "ui/app_state.rs"]
mod app_state;
#[path = "ui/window_fallback.rs"]
mod window_fallback;
use app_state::*;

mod boot_view;
mod changelog;
#[path = "ui/changes_panel.rs"]
mod changes_panel;
#[path = "ui/draw_cache.rs"]
mod draw_cache;
#[path = "ui/turn_undo.rs"]
mod turn_undo;
#[path = "ui/header_menu.rs"]
mod header_menu;
#[path = "ui/desktop_open_ui.rs"]
mod desktop_open_ui;
#[path = "ui/row_notices.rs"]
mod row_notices;
#[path = "ui/review_action.rs"]
mod review_action;
#[path = "ui/what_locust_can_stop_ui.rs"]
mod what_locust_can_stop_ui;
#[path = "ui/commit_panel.rs"]
mod commit_panel;
#[path = "ui/issue_list.rs"]
mod issue_list;
#[path = "ui/diff_notes_ui.rs"]
mod diff_notes_ui;
#[path = "ui/diff_view.rs"]
mod diff_view;
#[path = "ui/connectors_section.rs"]
mod connectors_section;
#[path = "ui/add_connector.rs"]
mod add_connector;
#[path = "ui/chat_apps_section.rs"]
mod chat_apps_section;
#[path = "ui/github_section.rs"]
mod github_section;
#[path = "ui/skills_from_github.rs"]
mod skills_from_github;
#[path = "ui/claude_app_card.rs"]
mod claude_app_card;
#[path = "ui/link_open.rs"]
mod link_open;
#[path = "ui/folder_line_pick.rs"]
mod folder_line_pick;
#[path = "ui/named_project_send.rs"]
mod named_project_send;
#[path = "ui/reply_figure.rs"]
mod reply_figure;
#[path = "ui/reply_page_ui.rs"]
mod reply_page_ui;
#[path = "ui/file_view_page.rs"]
mod file_view_page;
#[path = "ui/page_card_ui.rs"]
mod page_card_ui;
#[path = "ui/page_points_ui.rs"]
mod page_points_ui;
#[path = "ui/remote_control_card.rs"]
mod remote_control_card;
#[path = "ui/remote_mcp_card.rs"]
mod remote_mcp_card;
#[path = "ui/agent_accounts_card.rs"]
mod agent_accounts_card;
#[path = "ui/published_cards.rs"]
mod published_cards;
#[path = "ui/question_card.rs"]
mod question_card;
#[path = "ui/usage_line.rs"]
mod usage_line;
#[path = "ui/agent_card_ui.rs"]
mod agent_card_ui;
#[path = "ui/cancellation_card.rs"]
mod cancellation_card;
#[path = "ui/failed_turn_cards.rs"]
mod failed_turn_cards;
#[path = "ui/pages.rs"]
mod pages;
#[path = "ui/own_models_card.rs"]
mod own_models_card;
#[path = "ui/key_card.rs"]
mod key_card;
#[path = "ui/runtime_commands_ui.rs"]
mod runtime_commands_ui;
#[path = "ui/own_commands_ui.rs"]
mod own_commands_ui;
mod os_hosts;
// Not called yet: nothing keeps Locust running with its window closed, which is when the icon shows.
#[allow(dead_code)]
mod menu_bar;
#[path = "ui/review_changes.rs"]
mod review_changes;
#[path = "ui/inspector_panel.rs"]
mod inspector_panel;
#[path = "ui/instructions_card.rs"]
mod instructions_card;
#[path = "ui/setup_card.rs"]
mod setup_card;
#[path = "ui/tune_teammate.rs"]
mod tune_teammate;
#[path = "ui/benchmarks_panel.rs"]
mod benchmarks_panel;
#[path = "ui/compare_view.rs"]
mod compare_view;
#[path = "ui/compare_chart.rs"]
mod compare_chart;
#[path = "ui/trash_section.rs"]
mod trash_section;
#[path = "ui/phone_section.rs"]
mod phone_section;
#[path = "ui/desk_reads.rs"]
mod desk_reads;
#[path = "ui/desk_folder_switch.rs"]
mod desk_folder_switch;
#[path = "ui/desk_conversations.rs"]
mod desk_conversations;
#[path = "ui/desk_team_ui.rs"]
mod desk_team_ui;
#[path = "ui/desk_team_actions.rs"]
mod desk_team_actions;
#[path = "ui/desk_local_extras.rs"]
mod desk_local_extras;
#[path = "ui/desk_routines.rs"]
mod desk_routines;
#[path = "ui/your_account_section.rs"]
mod your_account_section;
#[path = "ui/side_chat.rs"]
mod side_chat;
#[path = "ui/room_screen.rs"]
mod room_screen;
mod diagram;
mod math_tex;
mod file_menu;
mod workspace_image;
mod composer;
mod conversation_board;
mod team_board;
mod quick;
mod buddy;
mod buddy_ascii;
mod buddy_desk;
mod buddy_dot;
mod buddy_float;
mod buddy_open;
mod buddy_pixel;
mod buddy_place;
mod buddy_view;
mod starters;

use engine::{ConversationRow, Engine, Reply, Started, Teammate};
use native::Kind;
use crate::look::type_;
use rune::{
    Align, App, AppSpec, Chrome, Color, Cx, Cycle, El, ImageCache, Key, KeyEvent, Latest,
    ScrollSpec, TextEdit, Tx, Waker, col, el, row, text, text_input,
};
use std::sync::Arc;
use rune_kit::{Markdown, MarkdownStyle};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LEDGER_TARGET: &str = "@ledger";

/// Who a message typed on Home goes to: nobody (App.tsx:740 `addressedTeammate`, "a plain conversation -- the same thing
/// the home screen sends"). It runs on the agent the box shows, and `native::nobody` is what its turn is sent as.
fn nobody() -> &'static Teammate {
    static NOBODY: std::sync::LazyLock<Teammate> =
        std::sync::LazyLock::new(|| Teammate { id: LEDGER_TARGET.into(), name: String::new(), ..native::nobody(None, None) });
    &NOBODY
}
const CARRY_TARGET: &str = "@carry-models";

mod ledger_warming;

struct RecentBatch {
    rows: Vec<ConversationRow>,
    summaries: HashMap<String, ledger::Summary>,
    workroom_messages: HashMap<String, locust_core::workroom::Message>,
    mission_owners: HashMap<String, String>,
    relay_hop_cap: u32,
    local: bool,
    /// The records' whole count, when more than are listed.
    total: Option<usize>,
    damage: native::ListDamage,
}

struct LedgerPane {
    header: Teammate,
    conversation: Conversation,
    items: Vec<ledger::Item>,
    dir: std::path::PathBuf,
    worker: Option<ledger::Session>,
    snapshot: ledger::Snapshot,
    /// The tip the thread shows, and whether that turn started cold (read once per tip, off the window's thread).
    cold_tip: Option<(String, bool)>,
    due: f64,
    loading: bool,
    // MCP returns the old root ID on follow-up; wait for its new child.
    after_tip: Option<String>,
    after_tip_deadline: Option<f64>,
    backoff: f64,
}

fn wake_ledger_pane(s: &mut State, now: f64, tx: &mut Tx) {
    if let Some(pane) = &mut s.ledger {
        pane.due = pane.due.min(now);
        tx.wake_after(Duration::ZERO);
    }
}

// Return the Session on both Ok and Err so transient errors never rebuild the Session.
type LedgerAnswer = Result<
    (ledger::Session, ledger::SnapshotUpdate, bool, Vec<serde_json::Value>),
    Box<(ledger::Session, String)>,
>;

// Electron's ledger folder (read-only); native's own folder when there is no Electron one. A Session also reads
// native's folder (`native::session`), so a conversation continues across both.
fn ledger_dir() -> Option<std::path::PathBuf> {
    native::electron_ledger_dir()
        .or_else(|| native::store().and_then(|store| store.ledger_dir().ok()))
}

// Check whether a request's (teammate_id, conversation_id) tag still matches the open view.
fn active_matches(s: &State, teammate_id: &str, conversation_id: Option<&str>) -> bool {
    if let Some(pane) = &s.ledger {
        pane.header.id == teammate_id
            && (conversation_id.is_none()
                || pane.conversation.conversation_id.as_deref() == conversation_id)
    } else {
        s.teammates.get(s.selected).map_or(LEDGER_TARGET, |t| t.id.as_str()) == teammate_id
            && (conversation_id.is_none()
                || s.conversations
                    .get(teammate_id)
                    .and_then(|c| c.conversation_id.as_deref())
                    == conversation_id)
    }
}

fn begin_ledger(
    s: &mut State,
    id: String,
    title: String,
    header: Teammate,
    after_tip: Option<String>,
    tx: &mut Tx,
) {
    // Opening a conversation swaps the whole thread at once, as React does: no fade of the one left behind under the
    // one opened, nor two model names in the message box mid-fade (Rune's `Tx::settle`, opening a session).
    tx.settle();
    // App.tsx: a run built from the saved record is `restored`; one this window is waiting on is live.
    s.ledger_restored = after_tip.is_none();
    s.opened_live_owner = None;
    let Some(dir) = ledger_dir() else {
        s.status = "Locust's data folder could not be found.".into();
        s.status_tone = StatusTone::Red;
        return;
    };
    people_panel::refresh_memories(s);
    s.ledger_job.cancel();
    s.ledger_disk_job.cancel();
    if s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_deref()) != Some(id.as_str()) {
        s.earlier_turn_budgets.clear();
        s.calls = call_words::ThreadCalls::default();
        // Scrolled up in the conversation left behind is not scrolled up in this one: the way back down waits for this
        // one's own scroll (JumpToBottom.tsx `away`, set by the thread it sits in), as leave_ledger clears it.
        s.thread_away = false;
    }
    let folder = header.folder.clone();
    // Preserve existing Session and transcript items when continuing the same ledger conversation.
    let mut reopened = false;
    let mut reread = false;
    let (mut items, mut worker, snapshot, cold_tip) = match s.ledger.take() {
        Some(mut prev) if prev.conversation.conversation_id.as_deref() == Some(id.as_str()) => {
            let worker = prev
                .worker
                .take()
                .unwrap_or_else(|| native::session_for(dir.clone(), id.clone(), folder.as_deref()));
            (prev.items, worker, prev.snapshot, prev.cold_tip)
        }
        other => {
            s.ledger = other;
            // The pane we are opening may itself be the eviction candidate.
            // Reserve it before parking the pane we are leaving.
            let kept = unpark_ledger(s, &id, folder.as_deref());
            park_ledger(s);
            match kept {
                Some(mut kept) => {
                    reopened = true;
                    // Kept as its reader left it: drawn at once. Changed since, or its reader lost to a poll in flight
                    // when it was left: the thread stays on screen and the first poll reads what changed.
                    let worker = match kept.worker.take() {
                        Some(worker) => worker,
                        None => {
                            reread = true;
                            native::session_for(dir.clone(), id.clone(), folder.as_deref())
                        }
                    };
                    (kept.items, worker, kept.snapshot, kept.cold_tip)
                }
                None => (
                    Vec::new(),
                    native::session_for(dir.clone(), id.clone(), folder.as_deref()),
                    ledger::Snapshot::default(),
                    None,
                ),
            }
        }
    };
    worker = bench_replay(worker, &id).with_history_projection();
    if after_tip.is_some() {
        items.retain(|item| !matches!(item, ledger::Item::CarryOn { .. }));
    }
    // The parked reader's step index is for its exact receipt. Filtering
    // CarryOn after a send can change those items; never reuse it then.
    s.ledger_history = worker.history_projection().filter(|_| items == snapshot.items)
        .map(|history| ((items.as_ptr() as usize, items.len()), history));
    let loading = items.is_empty() || reread;
    // App.tsx:7580–7616 shows an already read run immediately. A finished
    // parked Session needs only the first ordinary disk probe, not a stat
    // of every turn on this press or a new history read when unchanged.
    let parked_idle = reopened && !loading && !snapshot.running && after_tip.is_none();
    if parked_idle {
        s.ledger_disk_check_at = 0.0;
    }
    // A parked conversation says what it last said (the reader's next poll confirms it), not "Working…".
    let reopened_state = (reopened && !loading).then(|| (snapshot.running || after_tip.is_some(), snapshot.failed));
    s.ledger = Some(LedgerPane {
        header,
        conversation: Conversation {
            conversation_id: Some(id),
            turns: vec![("You".into(), title)],
        },
        items,
        worker: Some(worker),
        dir,
        snapshot,
        cold_tip,
        due: if parked_idle { f64::INFINITY } else { 0.0 },
        loading,
        after_tip,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    if let Some((active, failed)) = reopened_state {
        s.status = if active { "Working…" } else { "Ready" }.into();
        s.status_tone = if failed {
            StatusTone::Red
        } else if active {
            StatusTone::Green
        } else {
            StatusTone::Muted
        };
        tx.wake_after(Duration::ZERO);
        return;
    }
    s.status = if loading {
        "Loading conversation…"
    } else {
        "Working…"
    }
    .into();
    s.status_tone = if loading {
        StatusTone::Muted
    } else {
        StatusTone::Green
    };
    tx.wake_after(Duration::ZERO);
}

/// How many left conversations stay in memory: each holds its drawn thread and its reader's place in the files.
const PARKED_LEDGERS: usize = ledger_warming::COUNT;

/// Keep the shown conversation for a quick return (State::parked_ledgers). One with nothing read yet is dropped.
fn park_ledger(s: &mut State) {
    s.ledger_history = None;
    let Some(pane) = s.ledger.take() else {
        return;
    };
    let Some(id) = pane.conversation.conversation_id.clone() else {
        return;
    };
    if pane.items.is_empty() {
        return;
    }
    s.parked_ledgers
        .retain(|kept| kept.conversation.conversation_id.as_deref() != Some(id.as_str()));
    s.parked_ledgers.push(pane);
    if s.parked_ledgers.len() > PARKED_LEDGERS {
        let evicted = s.parked_ledgers.remove(0);
        if let Some(id) = evicted.conversation.conversation_id {
            // A warmed pane the cap pushed out is no longer the warmer's to keep track of.
            s.recents.forgot_pane(&id);
        }
    }
}

/// Take a parked conversation back out, when it was read for the same folder.
fn unpark_ledger(s: &mut State, id: &str, folder: Option<&str>) -> Option<LedgerPane> {
    let at = s
        .parked_ledgers
        .iter()
        .position(|kept| kept.conversation.conversation_id.as_deref() == Some(id))?;
    let kept = s.parked_ledgers.remove(at);
    s.recents.forgot_pane(id);
    (kept.header.folder.as_deref() == folder).then_some(kept)
}

/// `detach`, keeping the shown conversation's reader so a parked conversation picks up where it left off.
fn detach_keeping_reader(s: &mut State) {
    let reader = s.ledger.as_mut().and_then(|pane| pane.worker.take());
    detach(s);
    if let Some(pane) = s.ledger.as_mut() {
        pane.worker = reader;
    }
}

fn leave_ledger(s: &mut State) {
    s.ledger_job.cancel();
    s.picks.remove(LEDGER_TARGET);
    s.model_menu = None;
    // Leaving the ledger detaches observation, never a dispatched send awaiting the host.
    if s.ledger.is_some()
        || s.flight
            .as_ref()
            .is_some_and(|f| f.teammate_id == LEDGER_TARGET)
    {
        detach_keeping_reader(s);
    }
    park_ledger(s);
    s.calls = call_words::ThreadCalls::default();
    s.thread_away = false;
    s.prompt_rail.reset();
}

/// The folder @ lists: the one the message in the box would run in, else the open project.
fn mention_folder(s: &State) -> Option<std::path::PathBuf> {
    composer_target(s).and_then(|target| target.teammate.folder.clone())
        .or_else(|| s.home.folder_path.clone())
        .map(std::path::PathBuf::from)
}

fn select_teammate(s: &mut State, id: &str, tx: &mut Tx) {
    // Confirm the teammate exists before tearing down an open ledger or active flight.
    let Some(index) = s.teammates.iter().position(|t| t.id == id) else {
        return;
    };
    s.open_when_listed = None;
    let previous_key = conversation_draft_key(s);
    // A teammate's conversation replaces the screen at once, as begin_ledger does.
    tx.settle();
    leave_ledger(s);
    s.model_menu = None;
    // Picking a teammate picks their mode, as Electron's composer does.
    s.composer_mode = None;
    s.mode_menu = false;
    // Choosing a teammate opens their conversation, whatever screen was open (Electron's onSelectTeammate).
    crate::pages::show_without_draft(s, crate::pages::Page::Conversation);
    // Keep any dispatched send alive when switching teammates.
    if s.selected != index || s.flight.is_some() || s.opening_teammate.is_some() {
        detach(s);
    }
    s.selected = index;
    // Looking at a teammate clears their unseen finishes (App.tsx finishedUnseen).
    s.home.teammates_unseen.remove(id);
    s.at_dismissed = None;
    if s.ledger_available {
        let header = s.teammates.get(index).cloned();
        let conversation = s
            .conversations
            .get(id)
            .and_then(|c| c.conversation_id.clone());
        if let (Some(header), Some(conversation)) = (header, conversation) {
            begin_ledger(s, conversation, String::new(), header, None, tx);
            switch_recent_draft(s, previous_key);
            tx.scroll_to_bottom("messages");
            runtime_commands_ui::wake_model_retry_mount(s, tx);
            return;
        }
    }
    switch_recent_draft(s, previous_key);
    // Reset status when switching from a ledger to a teammate without a ledger.
    set_status(s, id, "Ready", StatusTone::Muted);
    tx.scroll_to_bottom("messages");
    runtime_commands_ui::wake_model_retry_mount(s, tx);
}

#[cfg(test)]
thread_local! {
    /// A window test's wall clock: this base plus the window's own clock, so a minute passes as the test steps it.
    pub(crate) static LABEL_WALL_BASE: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// How long after a minute begins the started label's wake comes: the window's clock and the wall's may drift apart a
/// little, and a wake a moment early would find the old minute and ask for nothing more.
const MINUTE_LATE: Duration = Duration::from_millis(50);

/// The wall clock in seconds, where a conversation's started label reads its minute.
fn label_wall_seconds(now: f64) -> f64 {
    #[cfg(test)]
    if let Some(base) = LABEL_WALL_BASE.with(std::cell::Cell::get) {
        return base + now;
    }
    let _ = now;
    if let Some(clock) = bench_now() {
        return clock.timestamp_millis() as f64 / 1000.0;
    }
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The startup owner is unresolved, or its selected kind has not yet
/// landed in this window. Neither condition authorizes a local Send or a
/// door fallback chosen by an uninitialised Kind.
pub(crate) fn startup_engine_waiting(s: &State) -> bool {
    locust_core::engine_api::awaiting_owner()
        || (locust_core::engine_api::startup_join_expected() && s.engine.is_none())
}

pub(crate) fn startup_running_unknown(s: &State) -> bool {
    locust_core::engine_api::startup_join_expected() && drawn_engine_presentation(s).is_none()
}

// Only these optional answers may be used to draw the engine's state.
// A missing answer cannot drive an ending or authorize an action.
fn read_engine_presentation(s: &mut State) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
    if s.engine_presentation_poll {
        return s.engine_presentation_known.then(|| s.engine_presentation.as_ref().expect("known presentation").clone());
    }
    let answer = locust_core::engine_api::api().presentation_snapshot();
    s.engine_presentation_known = answer.is_some();
    if let Some(known) = &answer {
        if let Some(failures) = &known.ledger_failures {
            s.ledger_failures.clone_from(failures);
        }
        s.engine_presentation = Some(known.clone());
    }
    answer
}

/// The engine answered before and does not now. Its next answer is a recovery, unlike the first one after launch, which
/// finds the list and the open conversation already being read.
fn engine_was_lost(s: &State) -> bool {
    s.engine_presentation.is_some() && !s.engine_presentation_known
}

fn drawn_engine_presentation(s: &State) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
    if s.engine_presentation_poll {
        s.engine_presentation.clone()
    } else if locust_core::engine_api::shared() {
        // Do not draw a newer generation before the same poll has applied it
        // to the cards, ledger and Board.
        s.engine_presentation.clone()
    } else {
        // The local owner also needs just one copy per data pass. A newly
        // constructed fixture can read its short memory register before setup.
        s.engine_presentation.clone().or_else(|| locust_core::engine_api::api().presentation_snapshot())
    }
}

fn ledger_tick(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    s.only_words_arrived = false;
    let mut only_words = false;
    let owner_waiting = startup_engine_waiting(s);
    let lost = engine_was_lost(s);
    let engine = read_engine_presentation(s);
    if lost && engine.is_some() && s.engine == Some(Kind::Native) {
        // A terminal ledger may have landed while the engine's answer was
        // unknown. Re-read once on recovery, even without another ledger write.
        if let Some(pane) = s.ledger.as_mut() { pane.due = now; }
    }
    if let Some(result) = s.ledger_job.take() {
        match result {
            Ok((worker, update, cold, calls)) => {
                if cloud_window::tracks_receipts(s) {
                    let markers: Vec<_> = worker.window_send_ids().map(str::to_owned).collect();
                    changed |= cloud_window::reconcile_uncertain(s, &markers);
                }
                // The ledger terminal event precedes native checkpoint/memory persistence.
                let was_live = s.ledger.as_ref().is_some_and(|pane|
                    pane.conversation.conversation_id.as_deref() == Some(worker.anchor()) && pane.snapshot.running);
                let recorded = match &update {
                    ledger::SnapshotUpdate::Full(snapshot) => snapshot.as_ref(),
                    _ => worker.snapshot().expect("an incremental read has a recorded snapshot"),
                };
                let held_live = engine.as_ref().map_or_else(
                    || was_live || s.engine_presentation.as_ref().is_some_and(|last| last.owns(worker.anchor()) || last.owns(&recorded.tip)),
                    |known| known.owns(worker.anchor()) || known.owns(&recorded.tip));
                let engine_running = (s.engine == Some(Kind::Native) || owner_waiting) && held_live;
                // Ignore a worker result if the open ledger changed while the job was running.
                let mut focus_decision = false;
                let mut completed_route = None;
                if let Some(pane) = s.ledger.as_mut()
                    && pane.conversation.conversation_id.as_deref() == Some(worker.anchor())
                {
                    let was_running = pane.snapshot.running;
                    let tip_changed = pane.snapshot.tip != recorded.tip;
                    let was_empty = pane.snapshot.tip.is_empty();
                    // The rows on screen may be another read's by now (the conversation opened again, a card hidden).
                    let moved = tip_changed || pane.items.len() != recorded.items.len()
                        || pane.snapshot.items.len() != recorded.items.len();
                    let update = match update {
                        ledger::SnapshotUpdate::Words(words) if moved || !words.fits(&pane.items) || !words.fits(&pane.snapshot.items) =>
                            worker.snapshot().expect("an incremental read has a recorded snapshot").clone().into(),
                        ledger::SnapshotUpdate::Unchanged if moved =>
                            worker.snapshot().expect("an incremental read has a recorded snapshot").clone().into(),
                        update => update,
                    };
                    let can_keep_rows = !changed && !pane.loading && pane.after_tip.is_none() && s.calls.saved == calls;
                    let (snapshot, words_update) = match update {
                        ledger::SnapshotUpdate::Full(snapshot) => {
                            let mut snapshot = *snapshot;
                            if engine_running {
                                snapshot.running = true;
                                if !snapshot.tip.is_empty() {
                                    snapshot.turn_edits.insert(snapshot.tip.clone(), None);
                                }
                            }
                            only_words = can_keep_rows && pane.snapshot.only_words_arrived(&pane.items, &snapshot);
                            changed |= pane.snapshot != snapshot;
                            if pane.items != snapshot.items {
                                pane.items = snapshot.items.clone();
                            }
                            (snapshot, false)
                        }
                        update => {
                            let recorded = worker.snapshot().expect("an incremental read has a recorded snapshot");
                            let mut snapshot = std::mem::take(&mut pane.snapshot);
                            snapshot.running = engine_running || recorded.running;
                            if was_running != snapshot.running {
                                changed = true;
                                if engine_running && !snapshot.tip.is_empty() {
                                    snapshot.turn_edits.insert(snapshot.tip.clone(), None);
                                } else if let Some(edits) = recorded.turn_edits.get(&snapshot.tip) {
                                    snapshot.turn_edits.insert(snapshot.tip.clone(), edits.clone());
                                } else {
                                    snapshot.turn_edits.remove(&snapshot.tip);
                                }
                            }
                            let words_update = if let ledger::SnapshotUpdate::Words(words) = update {
                                only_words = can_keep_rows && !changed && was_running && words.added_words();
                                words.apply_to_items(&mut pane.items);
                                words.apply_to(&mut snapshot);
                                changed = true;
                                true
                            } else {
                                false
                            };
                            (snapshot, words_update)
                        }
                    };
                    let stood = (s.own_turn.is_some(), s.stop_acknowledged.is_some(), s.carry_offer.clone());
                    changed |= pane.loading || s.calls.saved != calls;
                    s.calls.saved = calls;
                    let finished = was_running && !snapshot.running;
                    // A switch's first read finds the tip the list already lists: no new turn to read the list for (round 34).
                    let new_tip = tip_changed
                        && !(was_empty && s.recent.iter().any(|row| row.id == snapshot.tip));
                    let waiting_for_child = pane.after_tip.is_some();
                    if !snapshot.running && snapshot.run_end == Some(ledger::RunEnd::Completed)
                        && (finished || (tip_changed && s.flight.is_some()))
                        && let Some(meta) = snapshot.turn_metas.last().filter(|meta| meta.mission_id == snapshot.tip)
                    {
                        completed_route = Some((meta.runtime.clone(), meta.resolved_route_id.clone(), meta.cloud_computer));
                    }
                    if pane.after_tip.is_some() && pane.after_tip_deadline.is_none() {
                        pane.after_tip_deadline = Some(now + 30.0);
                    }
                    if pane
                        .after_tip
                        .as_ref()
                        .is_some_and(|tip| tip != &snapshot.tip || snapshot.running)
                    {
                        pane.after_tip = None;
                        pane.after_tip_deadline = None;
                    }
                    // Bound after_tip waiting to 30 s, then show "No new reply yet" and unlock Send.
                    let mut timed_out = false;
                    if pane.after_tip.is_some() && pane.after_tip_deadline.is_some_and(|d| now >= d)
                        && (!owner_waiting && (s.engine != Some(Kind::Native) || engine.is_some()))
                    {
                        pane.after_tip = None;
                        pane.after_tip_deadline = None;
                        timed_out = true;
                        changed = true;
                    }
                    let active = snapshot.running || pane.after_tip.is_some();
                    if !active && s.stop_acknowledged.as_ref().is_some_and(|id| {
                        id == &snapshot.tip || s.engine != Some(Kind::Native)
                            && pane.conversation.conversation_id.as_ref() == Some(id)
                    }) {
                        s.stop_acknowledged = None;
                    }
                    if let Some(own) = s.own_turn.as_mut()
                        && pane.conversation.conversation_id.as_deref()
                            == Some(own.conversation.as_str())
                    {
                        if !active || timed_out {
                            s.own_turn = None;
                        } else if own.tip.is_none() {
                            if waiting_for_child
                                && own.before.is_some()
                                && own.before.as_deref() != Some(snapshot.tip.as_str())
                                && !snapshot.tip.is_empty()
                            {
                                if snapshot.running {
                                    own.tip = Some(snapshot.tip.clone());
                                } else {
                                    s.own_turn = None;
                                }
                            } else if !waiting_for_child {
                                s.own_turn = None;
                            }
                        } else if !snapshot.tip.is_empty()
                            && own.tip.as_deref() != Some(snapshot.tip.as_str())
                            && pane.after_tip.is_none()
                        {
                            s.own_turn = None;
                        }
                    }
                    // The first read of an opened conversation replaces "Loading conversation…" in one frame: React
                    // swaps the thread's items with no transition, and Rune's default fade would show both at once.
                    if pane.loading {
                        tx.settle();
                    }
                    s.ledger_history = worker.history_projection()
                        .map(|history| ((pane.items.as_ptr() as usize, pane.items.len()), history));
                    if !words_update {
                        s.changes.invalidate_history_turns();
                        s.carry_offer = carry_offer_for(s, &snapshot);
                    }
                    only_words &= stood == (s.own_turn.is_some(), s.stop_acknowledged.is_some(), s.carry_offer.clone());
                    let pane = s.ledger.as_mut().expect("the pane being updated");
                    pane.loading = false;
                    pane.backoff = 0.0;
                    let check_running = !snapshot.tip.is_empty()
                        && s.running_checks.contains_key(&snapshot.tip);
                    // Stop scheduling wakeups once a conversation is finished and no longer waiting on after_tip or a check.
                    pane.due = if active || check_running {
                        now + 0.25
                    } else if pane.due.is_finite() {
                        now
                    } else {
                        f64::INFINITY
                    };
                    // Just read: the record is first checked for changes on disk a second from now.
                    s.ledger_disk_check_at = now + 1.0;
                    pane.worker = Some(worker);
                    pane.snapshot = snapshot;
                    pane.cold_tip = Some((pane.snapshot.tip.clone(), cold));

                    if timed_out {
                        s.status = "No new reply yet".into();
                        s.status_tone = StatusTone::Muted;
                    } else {
                        s.status = if active { "Working…" } else { "Ready" }.into();
                        s.status_tone = if pane.snapshot.failed {
                            StatusTone::Red
                        } else if active {
                            StatusTone::Green
                        } else {
                            StatusTone::Muted
                        };
                    }

                    if active {
                        s.flight = Some(Flight {
                            teammate_id: pane.header.id.clone(),
                            conversation_id: pane.conversation.conversation_id.clone(),
                            header: Some(pane.header.clone()),
                            after_tip: pane.after_tip.clone(),
                            message: None,
                        });
                    } else if s.flight.as_ref().is_some_and(|f| {
                        f.teammate_id == pane.header.id || f.teammate_id == LEDGER_TARGET
                    }) {
                        s.flight = None;
                    }
                    focus_decision = !active && finished && s.draft.text.trim().is_empty();

                    if let Some(id) = &pane.conversation.conversation_id {
                        for row in &mut s.recent {
                            if row.id == *id || row.id == pane.snapshot.tip {
                                row.state = if active {
                                    "running"
                                } else if pane.snapshot.failed {
                                    "failed"
                                } else {
                                    "completed"
                                }
                                .into();
                            }
                        }
                    }
                    // One that failed at once is first read when it is over.
                    if finished || (new_tip && !pane.snapshot.running) {
                        let tip = pane.snapshot.tip.clone();
                        picker_limits::turn_ended(s, &tip);
                    }
                    if finished || new_tip {
                        refresh_recent(s);
                    }
                    if !words_update {
                        reply_actions::history::refresh(s);
                    }
                    // stick_bottom follows new text while the listener stays at the bottom.
                }
                if let Some((runtime, route, cloud)) = completed_route {
                    changed |= agents_section::completed_turn(s, &runtime, &route, cloud);
                }
                if focus_decision && decision_card::active_decision(s).is_some() {
                    s.draft.focused = false;
                }
            }
            Err(error) => {
                let (worker, words) = *error;
                if let Some(pane) = s.ledger.as_mut()
                    && pane.conversation.conversation_id.as_deref() == Some(worker.anchor())
                {
                    changed = true;
                    s.status = words;
                    s.status_tone = StatusTone::Red;
                    // One read that failed does not end the turn: it is still there to stop.
                    if !pane.snapshot.running { s.flight = None; }
                    pane.loading = false;
                    // Keep the Session on transient errors and back off 2 s, 4 s, 8 s up to 30 s.
                    let delay = if pane.backoff <= 0.0 {
                        2.0
                    } else {
                        (pane.backoff * 2.0).min(30.0)
                    };
                    pane.backoff = delay;
                    pane.due = now + delay;
                    pane.worker = Some(worker);
                }
            }
        }
    }

    // The first read arms the same minute boundary as later polls, even after the ledger stops reading disk.
    if let Some(pane) = s.ledger.as_mut().filter(|pane| pane.snapshot.started_label.is_some()) {
        let wall = label_wall_seconds(now);
        let minute = (wall.floor() as i64).div_euclid(60);
        if pane.snapshot.started_label_minute != minute {
            // Format against the same wall clock that owns the minute wake.
            let local_now = chrono::DateTime::from_timestamp(wall.floor() as i64, 0)
                .map_or_else(chrono::Local::now, |now| now.with_timezone(&chrono::Local));
            let label = locust_core::time_marker::started_label(pane.snapshot.started_marker_at(), local_now.naive_local());
            let new_label = pane.snapshot.started_label != label;
            changed |= new_label;
            only_words &= !new_label;
            pane.snapshot.started_label = label;
            pane.snapshot.started_label_minute = minute;
        }
        if let Some(wake) = working_shimmer::next_grid_wake(wall, 1.0 / 60.0, &mut s.minute_wake) {
            tx.wake_after(wake + MINUTE_LATE);
        }
    }

    let mut check_just_finished = false;
    if let Some(answer) = &engine {
        let checks: HashMap<String, String> = answer.checks.iter().cloned().collect();
        check_just_finished = s.ledger.as_ref().is_some_and(|pane| {
            !pane.snapshot.tip.is_empty()
                && s.running_checks.contains_key(&pane.snapshot.tip)
                && !checks.contains_key(&pane.snapshot.tip)
        });
        if s.running_checks != checks {
            s.running_checks = checks;
            changed = true;
            only_words = false;
        }
    }

    if !s.sending.is_pending()
        && let Some(pane) = s.ledger.as_mut()
    {
        // An answer can land just after a take. Use the pending observation
        // first so a new cadence request cannot overwrite it.
        let disk_pending = s.ledger_disk_job.is_pending();
        if !disk_pending
            && let Some(probe) = s.ledger_disk_job.take()
            && pane.worker.as_ref().is_some_and(|worker| worker.holds_disk_probe(&probe))
        {
            pane.due = pane.due.min(now);
        }
        if check_just_finished {
            pane.due = now;
        }
        if pane.after_tip.is_some() && pane.after_tip_deadline.is_none() {
            pane.after_tip_deadline = Some(now + 30.0);
        }
        let check_running = !pane.snapshot.tip.is_empty()
            && s.running_checks.contains_key(&pane.snapshot.tip);
        let engine_owns = s.engine == Some(Kind::Native)
            && pane
                .conversation
                .conversation_id
                .as_deref()
                .is_some_and(|id| engine.as_ref().or(s.engine_presentation.as_ref()).is_some_and(|answer| answer.owns(id)));
        if engine_owns && pane.due == f64::INFINITY {
            pane.due = now;
        }
        let pollable = pane.loading
            || pane.snapshot.running
            || pane.after_tip.is_some()
            || pane.backoff > 0.0
            || check_running
            || check_just_finished
            || engine_owns
            || pane.due.is_finite();
        if pollable {
            if now >= pane.due {
                if let Some(mut worker) = pane.worker.take() {
                    // Any old stamp receipt is for the Session's previous
                    // read, not the one about to begin.
                    s.ledger_disk_job.cancel();
                    pane.due = f64::INFINITY;
                    // Whether the tip started cold is read once per tip: its first record says.
                    let known = pane.cold_tip.clone();
                    let call_store = s.data.clone();
                    // Sending again can hide a Carry on card before the reader catches up.
                    let full = pane.items.len() != pane.snapshot.items.len();
                    s.ledger_job.request((), move |()| match worker.poll_update(full) {
                        Ok(update) => {
                            let snapshot = worker.snapshot().expect("a successful poll has a snapshot");
                            let cold = match known {
                                Some((tip, cold)) if tip == snapshot.tip => cold,
                                _ => !snapshot.tip.is_empty() && native::turn_started_cold(&snapshot.tip),
                            };
                            let calls = call_store.as_ref().map_or_else(Vec::new, |store| {
                                call_words::read(store, &snapshot.turn_metas)
                            });
                            Ok((worker, update, cold, calls))
                        }
                        Err(_) => Err(Box::new((
                            worker,
                            "Local conversation could not be read.".to_owned(),
                        ))),
                    });
                }
            } else if pane.worker.is_some() {
                tx.wake_after(Duration::from_secs_f64((pane.due - now).max(0.0)));
            }
        } else if !disk_pending && now >= s.ledger_disk_check_at
            && let Some(worker) = pane.worker.as_ref()
        {
            // A finished conversation is read again when its record changes on disk, as Electron's ledger reader
            // re-reads a watched file: a relayed turn that started and ended between two polls, or a relay note
            // written after the last run let go, would otherwise never reach the open thread.
            // Keep the existing one-second cadence, with the real Session and
            // its last known snapshot still on the pane. A metadata-only
            // request wakes only on change; the ordinary reader then polls.
            s.ledger_disk_check_at = now + 1.0;
            #[cfg(test)]
            let read = s.ledger_disk_test.take();
            s.ledger_disk_job.request_opt(worker.disk_probe(), move |probe| {
                #[cfg(test)]
                let changed = read.map_or_else(|| probe.changed_on_disk(), |read| read(&probe));
                #[cfg(not(test))]
                let changed = probe.changed_on_disk();
                changed.then_some(probe)
            });
        }
    }
    s.only_words_arrived = only_words;
    changed
}

// Item 1: pick the engine. `LOCUST_NATIVE_ENGINE=1` forces native; otherwise the Electron door is used while it
// answers, and native takes over only when the door is unreachable (a door that answered and refused is not down).
fn door_roster() -> Result<Vec<Teammate>, String> {
    Engine::local().and_then(|engine| engine.teammates())
}

/// App.tsx:3915–3938 lands the roster and its profile together. The worker
/// owns the disk read for the native roster, its looks, and its saved instructions.
fn read_team(held: Option<Kind>, store: Option<store::Store>) -> Result<(Kind, Vec<Teammate>, Option<serde_json::Value>), String> {
    let store = store.or_else(native::store);
    let mut profile = None;
    let mut read_native = || {
        let Some(store) = &store else { return native::load_roster() };
        let raw = people::team(store)?;
        let roster = native::parse_roster(&raw.to_string())?;
        profile = Some(raw);
        Ok(roster)
    };
    let choose = held.is_none();
    let (kind, roster) = match held {
        Some(Kind::Native) => read_native().map(|team| (Kind::Native, team)),
        Some(Kind::Door) => door_roster().map(|team| (Kind::Door, team)),
        None => native::choose(native::forced(), door_roster, read_native),
    }?;
    if choose {
        if kind == Kind::Native {
            join_engine(true)?;
            open_door();
            open_phone();
        } else {
            locust_core::engine_api::choose_local_after_join();
        }
    }
    if kind == Kind::Door {
        profile = store.as_ref().and_then(|store| people::team(store).ok());
    }
    Ok((kind, roster, profile))
}

/// Plan E3: this process joins the one engine, starting it when none answers, so a turn begun in the window, Quick Ask,
/// `--ask` or the door shows its card and its Stop in every one. If it cannot, turns run in this process as before.
/// A headless run (`--bench-headless` replays and snapshots) never joins or starts one: it runs no turns, and an engine
/// it started outlived it (`--engine`, orphaned to launchd), one per capture, 29 Nov. With no engine it has nothing to
/// end, however the run stops (`exit` skips drops, and rune's own errors exit inside the vendored crate).
/// Resolve the sole owner's selection. The worker speaks to the real host;
/// tests supply a held answer at this same selection boundary. A definite
/// failure publishes Local before any fallback startup work is started.
#[cfg(any(not(windows),test))]
fn finish_engine_join(window: bool, answer: Result<Arc<dyn locust_core::engine_api::EngineApi>, String>,
    own: impl FnOnce() -> Result<(), String>) -> Result<(), NoEngine> {
    match answer {
        Ok(engine) => {
            if window { engine.watch_conversation_starts(); }
            locust_core::engine_api::install(engine).map_err(NoEngine::Elsewhere)
        }
        Err(why) => {
            if let Err(refused) = own() {
                let held = refused == locust_core::engine_process::ALREADY_RUNNING;
                return Err(NoEngine::Elsewhere(if held { ENGINE_ELSEWHERE.into() } else { refused }));
            }
            locust_core::engine_api::choose_local_after_join();
            Err(NoEngine::Here(why))
        }
    }
}

/// Why this process has not joined the one engine.
#[cfg(any(not(windows),test))]
#[derive(Debug, PartialEq, Eq)]
enum NoEngine {
    /// Turns run in this process, which holds the engine's lock from here on.
    Here(String),
    /// Another program holds the engine's lock and does not answer. Two would each run the same turns.
    Elsewhere(String),
}

#[cfg(any(not(windows),test))]
const ENGINE_ELSEWHERE: &str = "Locust's engine is still starting, or does not answer. Nothing was started here. Try again in a minute.";

/// The selection gate is also used with a stand-in transport in mounted
/// tests. A pending declaration must not skip the actual join.
#[cfg(any(not(windows),test))]
fn join_engine_with(window: bool, headless: bool,
    answer: impl FnOnce() -> Result<Arc<dyn locust_core::engine_api::EngineApi>, String>,
    own: impl FnOnce() -> Result<(), String>) -> Result<(), NoEngine> {
    use locust_core::engine_api as owner;
    if headless || owner::joined_shared()
        || (owner::startup_join_expected() && !owner::awaiting_owner())
    {
        return Ok(());
    }
    finish_engine_join(window, answer(), own)
}

// Windows has one local owner. Reserve this native profile before
// setup, restore, or a tooling Ask can open a local owner. Static ownership
// lasts through the final shutdown receipt.
#[cfg(all(windows, not(test)))]
static WINDOWS_OWNER: std::sync::LazyLock<locust_core::engine_process::LocalOwnerGate> =
    std::sync::LazyLock::new(Default::default);

#[cfg(all(windows, not(test)))]
fn claim_windows_owner() -> Result<(), String> {
    let store = native::store().ok_or("Native data folder could not be determined.")?;
    WINDOWS_OWNER.claim(&store)
}

#[cfg(all(windows, not(test)))]
fn refuse_second_window(why: &str) -> ! {
    // A Windows GUI launch may have no console. Say the same refusal as the
    // engine server, before opening a second window or touching its profile.
    #[link(name="user32")]
    unsafe extern "system" {
        fn MessageBoxW(window: *mut std::ffi::c_void, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    eprintln!("{why}");
    let text: Vec<u16> = why.encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = "Locust".encode_utf16().chain(Some(0)).collect();
    // SAFETY: both UTF-16 strings are terminated and live for the synchronous call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10); }
    std::process::exit(1);
}

#[cfg(any(windows,test))]
fn choose_windows_local_with(
    claim: impl FnOnce() -> Result<(),String>,
    choose: impl FnOnce(),
) -> Result<(),String> {
    claim()?;
    choose();
    Ok(())
}

#[cfg(all(windows,not(test)))]
pub(crate) fn join_engine(window: bool) -> Result<(),String> {
    if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) { return Ok(()); }
    use locust_core::engine_api as owner;
    // No attempt to join a second process on this platform. A tooling Ask
    // likewise must not become a local owner before taking the existing lease.
    owner::expect_join();
    choose_windows_local_with(claim_windows_owner, owner::choose_local_after_join)?;
    if window {
        static CHAT_STARTUP: std::sync::Once = std::sync::Once::new();
        CHAT_STARTUP.call_once(|| {
            let _ = std::thread::Builder::new().name("chat-local-startup".into())
                .spawn(|| owner::api().chat_startup());
        });
    }
    Ok(())
}

#[cfg(all(not(windows),not(test)))]
/// `window`: the window alone joins the engine's feed of admitted starts; Quick Ask (`--quick`) joins for its turns only.
pub(crate) fn join_engine(window: bool) -> Result<(), String> {
    let headless = HEADLESS.load(std::sync::atomic::Ordering::Relaxed);
    let joined = join_engine_with(window, headless, || match (native::store(), std::env::current_exe()) {
        (Some(store), Ok(exe)) => locust_core::engine_process::join_or_start(store.root(), &exe),
        _ => Err("Locust's engine could not be reached.".into()),
    }, || {
        static OWNER: std::sync::LazyLock<locust_core::engine_process::LocalOwnerGate> = std::sync::LazyLock::new(Default::default);
        OWNER.claim(&native::store().ok_or("Native data folder could not be determined.")?)
    });
    match joined {
        Ok(()) => Ok(()),
        Err(NoEngine::Elsewhere(why)) => Err(why),
        Err(NoEngine::Here(why)) => {
            eprintln!("{why} Turns run in this process instead.");
            if window && !locust_core::engine_api::shared() {
                let _ = std::thread::Builder::new().name("chat-local-startup".into())
                    .spawn(|| locust_core::engine_api::api().chat_startup());
            }
            Ok(())
        }
    }
}

/// Tests keep the engine in their own process, with its fakes.
#[cfg(test)]
pub(crate) fn join_engine(_window: bool) -> Result<(), String> { locust_core::engine_api::choose_local_after_join(); Ok(()) }

fn load_team(s: &mut State) {
    load_team_for(s, None);
}

fn load_team_for(s: &mut State, held_engine: Option<Kind>) {
    if s.demo || s.team.is_pending() || s.flight.is_some() {
        return;
    }
    s.load_error = None;
    s.status = "Loading teammates…".into();
    s.status_tone = StatusTone::Muted;
    #[cfg(test)]
    let hold = s.team_read_hold.take();
    s.team.request((held_engine, s.data.clone()), move |(kind, store)| {
        let answer = read_team(kind, store);
        #[cfg(test)]
        if let Some(hold) = hold { hold(); }
        answer
    });
    refresh_recent(s);
}

fn poll_team(s: &mut State) -> bool {
    if let Some(result) = s.team.take() {
        startup_mark!("team");
        match result {
            Ok((kind, team, profile)) => {
                let changed_engine = s.engine != Some(kind);
                s.engine = Some(kind);
                // An unreadable profile is not an empty roster's instructions.
                // Keep the previous raw answer; never reread the files on this poll.
                apply_team_inner(s, team, profile, false);
                // `read_team` joined the shared engine before this answer, so who is running can now be asked.
                if kind == Kind::Native {
                    compare_view::recover_after_join(s);
                }
                // The first list was asked before the engine was known; native reads its own folder too.
                if changed_engine && !list_read_holds(s) {
                    refresh_recent(s);
                }
            }
            Err(error) => {
                s.status = error.clone();
                s.status_tone = StatusTone::Red;
                s.load_error = Some(error);
            }
        }
        true
    } else { false }
}

fn setup(s: &mut State, waker: Waker) {
    startup_mark!("state");
    // The shared engine's client wakes the window when a card or a running turn changes (speed-1).
    locust_core::engine_api::on_change(waker.clone());
    #[cfg(any(test, target_os = "macos"))]
    let tray_waker = waker.clone();
    // The cloud computer: the switch read and the waker kept; nothing built before the first frame.
    cloud_window::setup(s, waker.clone());
    setup_presentation(s, waker, true);
    #[cfg(any(test, target_os = "macos"))]
    menu_bar::window::setup(s, tray_waker);
    startup_mark!(startup_times::SETUP);
}

/// Wire jobs and reread the profile. Recovering only the view must not repeat startup-only host work.
fn setup_presentation(s: &mut State, waker: Waker, startup: bool) {
    s.window_fallback.set_waker(waker.clone());
    attention_watch::set_waker(s, waker.clone());
    #[cfg(target_os = "macos")]
    notify::set_waker(waker.clone());
    home_panel::set_away_waker(s, waker.clone());
    remote_control_card::set_waker(s, waker.clone());
    remote_mcp_card::set_waker(s, waker.clone());
    backup_section::set_waker(s, waker.clone());
    settings_panel::set_io_waker(s, waker.clone());
    update_banner::set_waker(s, waker.clone());
    #[cfg(target_os = "macos")]
    {
        crate::invariants::lock(&s.browser.host).wake_first_tab = Some(waker.clone());
    }
    s.mac_glass = window_glass::marks_glass(std::env::consts::OS, HEADLESS.load(std::sync::atomic::Ordering::Relaxed));
    s.settings_panel.liquid_offered = window_glass::liquid_offered(
        std::env::consts::OS,
        HEADLESS.load(std::sync::atomic::Ordering::Relaxed),
        window_glass::mac_has_glass_view(),
    );
    s.changes_job.set_waker(waker.clone());
    s.tag_job.set_waker(waker.clone());
    s.next_steps_job.set_waker(waker.clone());
    s.review_job.set_waker(waker.clone());
    s.terminal.catchup.set_waker(waker.clone());
    s.github_job.set_waker(waker.clone());
    s.connectors_job.set_waker(waker.clone());
    s.connectors.add.set_waker(&waker);
    s.issues_job.set_waker(waker.clone());
    issue_list::set_waker(s, waker.clone());
    s.commit_read_job.set_waker(waker.clone());
    s.commit_job.set_waker(waker.clone());
    s.commit_draft_job.set_waker(waker.clone());
    s.walk_job.set_waker(waker.clone());
    s.changes_repo_job.set_waker(waker.clone());
    s.team.set_waker(waker.clone());
    s.live_faces.job.set_waker(waker.clone());
    compare_view::set_file_work_waker(s, waker.clone());
    s.sending.set_waker(waker.clone());
    named_project_send::set_waker(s,waker.clone());
    s.send_waker = Some(waker.clone());
    locust_core::antigravity_usage::set_late_usage_waker(waker.clone());
    s.queue_io.set_waker(waker.clone());
    s.app_queue_job.set_waker(waker.clone());
    s.waiting.set_waker(waker.clone());
    s.recents.set_waker(waker.clone());
    s.sidebar_search.set_waker(waker.clone());
    s.auto_names.set_waker(waker.clone());
    s.opening.set_waker(waker.clone());
    s.model_job.set_waker(waker.clone());
    s.picker_usage_job.set_waker(waker.clone());
    s.settings_panel.agents_job.set_waker(waker.clone());
    s.settings_panel.door_job.set_waker(waker.clone());
    s.claude_app_job.set_waker(waker.clone());
    s.own_models.set_waker(waker.clone());
    s.runtime_commands_job.set_waker(waker.clone());
    s.setup_card_job.set_waker(waker.clone());
    s.own_commands_job.set_waker(waker.clone());
    s.own_commands.set_settings_commands_waker(waker.clone());
    s.settings_panel.set_update_waker(waker.clone());
    s.agent_accounts.set_waker(waker.clone());
    s.own_commands_expand_job.set_waker(waker.clone());
    s.runtime_commands.breakdown_job.set_waker(waker.clone());
    s.runtime_commands.compact_choice_job.set_waker(waker.clone());
    s.settings_panel.agents_recheck.set_waker(waker.clone());
    s.agents_install.set_waker(waker.clone());
    s.agent_setup_notes.set_waker(waker.clone());
    s.agents_install_job.set_waker(waker.clone());
    s.files_job.set_waker(waker.clone());
    s.ledger_reveal.set_waker(waker.clone());
    s.stopping.set_waker(waker.clone());
    s.steering.set_waker(waker.clone());
    s.quit_guard.close_read.set_waker(waker.clone());
    s.exchange_stop_job.set_waker(waker.clone());
    s.conversation_delete.set_waker(waker.clone());
    s.restore_apply.set_waker(waker.clone());
    header_menu::set_folder_open_waker(s, waker.clone());
    save_record::set_waker(s, waker.clone());
    s.handoff_job.set_waker(waker.clone());
    s.handoff_preview_clock.set_waker(waker.clone());
    s.import_dialog.list_job.set_waker(waker.clone());
    s.import_dialog.import_job.set_waker(waker.clone());
    s.image_cache = Some(Arc::new(ImageCache::new(waker.clone())));
    step_pictures::set_waker(s, waker.clone());
    s.folder_empty_read.job.set_waker(waker.clone());
    pdf_pages_ui::set_waker(s, waker.clone());
    file_icons::wake_on_ready(waker.clone());
    s.ledger_job.set_waker(waker.clone());
    s.ledger_disk_job.set_waker(waker.clone());
    s.beside_job.set_waker(waker.clone());
    s.limits_job.set_waker(waker.clone());
    s.ended_turns_job.set_waker(waker.clone());
    s.agent_updates_job.set_waker(waker.clone());
    usage_panel::set_waker(s, waker.clone());
    s.pet_picks.thumbs_job.set_waker(waker.clone());
    s.pet_picks.list_job.set_waker(waker.clone());
    s.pet_picks.add_job.set_waker(waker.clone());
    s.pet_picks.remove_job.set_waker(waker.clone());
    *s.pet_faces.waker.borrow_mut() = Some(waker.clone());
    s.people_panel.month_job.set_waker(waker.clone());
    s.people_panel.lesson_job.set_waker(waker.clone());
    s.people_panel.skill_job.set_waker(waker.clone());
    s.routines.shelf_job.set_waker(waker.clone());
    s.routines.write_job.set_waker(waker.clone());
    s.routines.copy_open_job.set_waker(waker.clone());
    desktop_open_ui::setup(s, waker.clone());
    s.tune_ledger.set_waker(waker.clone());
    s.people_panel.share_card_job.set_waker(waker.clone());
    people_panel::set_voice_preview_waker(s, waker.clone());
    s.rooms.load_job.set_waker(waker.clone());
    scout_cards::setup_wakers(s, &waker);
    phone_section::setup(s, waker.clone());
    your_account_section::setup(s, waker.clone());
    s.rooms.change_job.set_waker(waker.clone());
    s.rooms.action_job.set_waker(waker);
    if !HEADLESS.load(std::sync::atomic::Ordering::Relaxed) && !s.demo && s.session_places.is_none() {
        s.session_places = locust_core::session_import::SessionPlaces::from_env();
        s.import_dialog.opencode_enabled = true;
    }
    startup_mark!("wakers");
    load_composer_store(s);
    startup_mark!("composer_store");
    if !s.demo {
        s.connector_names = read_claude_connector_names();
    }
    startup_mark!("connector_names");
    let mut look_for_folders = false;
    if !s.demo
        && let Some(store) = &s.data
    {
        if let Ok(settings) = locust_core::workspace_settings::load(store) {
            s.settings_panel.settings = settings;
        }
        startup_mark!("workspace_settings");
        if startup && s.last_restore.is_none() {
            s.last_restore = locust_core::profile_backup::take_last_restore(store.root());
            // After a restore, the folders it named that are not on this computer are looked for (App.tsx).
            look_for_folders = s.last_restore.is_some();
        }
        startup_mark!("last_restore");
        // Elsewhere the engine does it (engine_process.rs): the runs are its own.
        #[cfg(windows)]
        if startup {
            locust_core::cursor_config::recover_on_startup(store.root());
        }
        startup_mark!("cursor_config");
        background_runs::setup(s);
    }
    startup_mark!("settings");
    if look_for_folders {
        restored_folders_card::show(s);
    }
    let held_engine = if startup { None } else { s.engine };
    load_team_for(s, held_engine);
    startup_mark!("team_asked");
    // Discovery feeds the sidebar from launch, even before opening Home or Settings.
    if !s.demo && !HEADLESS.load(std::sync::atomic::Ordering::Relaxed) && s.settings_panel.agents.is_none() {
        agents_section::request(s);
    }
    // A teammate's own account is known from launch too, not only once Settings or Usage has been opened.
    if !s.demo && !HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        agent_accounts_card::reload(s);
    }
    startup_mark!("discovery_asked");
    if startup && !s.demo && !HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        home_panel::refresh_changelog(s);
    }
    sync_draft_key(s);
    // Home shows the folder Locust has open: --workspace, launch folder (unless unsafe), else remembered/default.
    // A `--scene` render draws only the scene's own made-up state: it never takes the shell's folder.
    if takes_startup_folder(s.demo, s.home.folder_path.is_some(), SCENE_RUN.load(std::sync::atomic::Ordering::Relaxed)) {
        open_startup_folder(s, |remembered| {
            if !startup || cfg!(test) {
                remembered.map(str::to_owned)
            } else {
                locust_core::workspace_launch::resolve_startup_workspace(remembered)
            }
        });
    }
    startup_mark!("startup_folder");
    if startup && !s.demo && !SCENE_RUN.load(std::sync::atomic::Ordering::Relaxed) {
        compare_view::recover_once_joined(s);
    }
    if startup && !cfg!(test) && !s.demo && !HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        // App.tsx:2350,2980: a window opens with nobody picked and no conversation on screen, which is Home.
        home_panel::show_home(s);
        home_panel::begin_startup_boot(s, std::env::args().any(|arg| arg == "--background"));
    }
    // No secrets stored in native yet → keeps_key false → note stays down. Never reads the keychain.
    // Scenes may force the note on for snaps; do not clear that.
    if !s.keychain_asking {
        s.keychain_asking =
            keychain_note::should_show_note(keychain_note::may_ask_on_this_os(), false, false);
    }
}

/// The folder the window opens at startup becomes the one Locust has open (LIVE2 #10): the engine and the door read
/// that from `workspace.json` (`native::open_folder`), so a launch folder or `--workspace` only the window knew left a
/// door turn running elsewhere while the folder chip named this one. Electron has one folder, held in one process.
/// Whether the window fills in the folder Locust has open at startup. Not for a demo, not when one is already set, and
/// never for a `--scene` render: a scene that turns the demo off (thread-stop, for its Stop) otherwise drew a Folder
/// button for whatever directory the render was started from, which Electron's made-up state does not have.
fn takes_startup_folder(demo: bool, has_folder: bool, scene_run: bool) -> bool {
    !demo && !has_folder && !scene_run
}

fn open_startup_folder(s: &mut State, resolve: impl FnOnce(Option<&str>) -> Option<String>) {
    let remembered = native::open_folder().map(|p| p.to_string_lossy().into_owned());
    let chosen = resolve(remembered.as_deref());
    if let (Some(store), Some(path)) = (&s.data, &chosen)
        && chosen != remembered
    {
        let _ = native::set_open_folder(store, std::path::Path::new(path));
    }
    s.home.folder_path = chosen;
}

#[cfg(test)]
#[path = "ui/startup_folder_tests.rs"]
mod startup_folder_tests;

/// window-chrome.ts `windowChrome('darwin')`: the frame kept, the title bar hidden and inset, the lights in the title
/// bar's left column at (14, 13), and only `.window_drag()` regions moving the window. Windows and Linux keep their
/// native frame and its controls (rune's Chrome is macOS-only), where Electron draws its own.
pub(crate) const WINDOW_CHROME: Chrome = Chrome { full_size_content: true, traffic_lights: Some((14.0, 13.0)), drag_regions: true };

fn selected_conversation(s: &State) -> Option<(&Teammate, &Conversation)> {
    if let Some(pane) = &s.ledger {
        return Some((&pane.header, &pane.conversation));
    }
    let Some(teammate) = s.teammates.get(s.selected) else {
        // A message sent from Home, on its way: nobody's, until its conversation has a name and opens as a ledger.
        let flight = s.flight.as_ref().filter(|f| f.teammate_id == LEDGER_TARGET)?;
        return Some((flight.header.as_ref()?, s.conversations.get(LEDGER_TARGET)?));
    };
    Some((teammate, s.conversations.get(&teammate.id)?))
}

/// App.tsx:7619–7626 opens the recovered history row before filling its transcript.
/// A parked snapshot or the pending follow-up to this record is not a cold open.
fn opening_summary<'a>(s: &'a State, pane: &LedgerPane) -> Option<&'a ledger::Summary> {
    if !pane.loading || !pane.snapshot.tip.is_empty() || pane.after_tip.is_some() {
        return None;
    }
    s.ledger_summaries.get(pane.conversation.conversation_id.as_deref()?)
}

struct ComposerTarget<'a> {
    teammate: &'a Teammate,
    conversation: Option<&'a Conversation>,
    ledger: Option<&'a LedgerPane>,
    page: pages::Page,
}

impl<'a> ComposerTarget<'a> {
    fn conversation_id(&self) -> Option<&'a str> {
        self.conversation.and_then(|conversation| conversation.conversation_id.as_deref())
    }

    fn pick(&self, s: &'a State) -> Option<&'a TurnPick> {
        composer_pick_for(s, &self.teammate.id)
    }

    fn picked_mode(&self, s: &'a State) -> Option<&'a str> {
        composer_mode_for(s, self.page)
    }

    // Home has no addressed teammate (App.tsx:740 and :10838). An ownership
    // fallback is not a choice of the first teammate's model or permission mode.
    fn fresh_home(&self) -> bool {
        self.page == pages::Page::Home
    }

    fn fresh_account_default(&self, runtime: &str) -> Option<&'static str> {
        // App.tsx:2414,2656–2687. Leave preferred named free routes alone.
        // A configured ACP route is itself the agent selector (runtime/acp.rs:81–88).
        (self.fresh_home() && !matches!(runtime, "opencode" | "kilo" | "acp"))
            .then_some(locust_core::models::ACCOUNT_DEFAULT)
    }

    fn mode(&self, s: &'a State, runtime: &str) -> String {
        let recorded = self.ledger
            .filter(|pane| pane.header.id == self.teammate.id)
            .and_then(|pane| match pane.snapshot.turn_metas.last() {
                Some(turn) => turn.mode.as_deref(),
                None => opening_summary(s, pane).and_then(|summary| summary.mode.as_deref()),
            });
        let default = if self.fresh_home() { locust_core::composer_mode::FIRST_MODE } else { &self.teammate.runs_in };
        locust_core::composer_mode::mode_shown(self.picked_mode(s), recorded, default, runtime)
    }
}

fn composer_target(s: &State) -> Option<ComposerTarget<'_>> {
    let page = page_shown(s);
    if page == pages::Page::Conversation {
        let (teammate, conversation) = selected_conversation(s)?;
        Some(ComposerTarget { teammate, conversation: Some(conversation), ledger: s.ledger.as_ref(), page })
    } else {
        // Electron draws the box on every workroom screen, picked teammate or not (App.tsx:10838 `screen ===
        // 'workroom'`). Going Home lets go of whoever was picked (App.tsx onHome), so its message is nobody's: it needs
        // no team at all, and never goes to whoever happens to be first in one. Nor does the box of a window with
        // nobody picked, which a conversation nobody owns leaves behind: its words are not the first teammate's draft.
        let teammate = match page {
            pages::Page::Home => nobody(),
            _ => s.teammates.get(s.selected).unwrap_or_else(|| nobody()),
        };
        Some(ComposerTarget { teammate, conversation: None, ledger: None, page })
    }
}

/// The unchosen composer route reads discovery rather than naming a hard-coded agent.
fn default_composer_runtime(s: &State) -> &str {
    locust_core::route_at_start::default_route_runtime(s.settings_panel.agents.as_deref().unwrap_or_default())
}

fn composer_pick_for<'a>(s: &'a State, teammate: &str) -> Option<&'a TurnPick> {
    if page_shown(s) == pages::Page::Conversation {
        s.picks.get(teammate)
    } else {
        s.page_picks.get(&(page_shown(s), teammate.to_owned()))
            .or_else(|| (page_shown(s) == pages::Page::Home).then_some(s.saved_home_setup.as_ref()).flatten()
                .map(|(pick, _)| pick))
    }
}

fn composer_mode_for(s: &State, page: pages::Page) -> Option<&str> {
    if page == pages::Page::Conversation {
        s.composer_mode.as_deref()
    } else {
        s.page_modes.get(&page).map(String::as_str)
            .or_else(|| (page == pages::Page::Home).then_some(s.saved_home_setup.as_ref()).flatten()
                .map(|(_, mode)| mode.as_str()))
    }
}

fn pick_composer_model(s: &mut State, teammate: &str, pick: TurnPick) {
    let page = page_shown(s);
    if composer_target(s).is_some_and(|target| target.teammate.id == teammate) && cloud_tasks::keeps_its_model(s, &pick) {
        // Back from another agent it is the chat's own model again; any other one, or another level, cannot be had there.
        if !cloud_tasks::began_with(s, &pick) { s.composer_note = Some(cloud_tasks::NO_MODEL_HERE.into()); }
        s.picks.remove(teammate);
        return;
    }
    if page == pages::Page::Conversation {
        s.picks.insert(teammate.to_owned(), pick);
    } else {
        s.page_picks.insert((page, teammate.to_owned()), pick);
    }
}

fn pick_composer_mode(s: &mut State, mode: String) {
    if cloud_tasks::in_codex_cloud(s) { return; }
    let page = page_shown(s);
    if page == pages::Page::Conversation {
        s.composer_mode = Some(mode);
    } else {
        s.page_modes.insert(page, mode);
    }
}

fn can_send(s: &State) -> bool {
    if startup_engine_waiting(s) || claude_cloud_panel::pending_here(s) || compare_view::packet_busy_here(s) { return false; }
    if recent_owner_waiting(s) || named_project_send::unknown_here(s).is_some() || named_project_send::switching(s) { return false; }
    if compare_view::asked(s).is_some() {
        return !s.demo && s.data.is_some() && !compare_view::file_work_busy(s)
            && (!s.draft.text.trim().is_empty() || !s.attached.is_empty() || !s.page_points.chips.is_empty());
    }
    if background_runs::pending(s) { return false; }
    if s.compare.composer_mode != compare_view::CompareComposerMode::Direct {
        return !compare_view::file_work_busy(s)
            && !s.demo
            && (s.load_error.is_none() || s.ledger.is_some())
            && !s.team.is_pending()
            && s.flight.is_none()
            && s.data.is_some()
            && !s.nothing_installed
            && s.compare.picks.len() >= locust_core::compare::MIN_COMPARE_SLOTS
            && !s.draft.text.trim().is_empty();
    }
    let Some(target) = composer_target(s) else { return false };
    !s.demo
        && (s.load_error.is_none() || target.ledger.is_some())
        && !s.team.is_pending()
        && (s.flight.is_none() || leaves_a_running_turn(s))
        && !send_away::blocks_send(s)
        && (target.conversation.is_none() || s.opening_teammate.is_none())
        && !target.ledger.is_some_and(|pane| pane.loading)
        && !native_blocked(s)
        && composer_wiring::selected_ready_now(s)
        && s.route_can_run
        && !s.nothing_installed
        && (!s.draft.text.trim().is_empty() || !s.attached.is_empty() || !s.diff_notes.waiting.is_empty() || !s.page_points.chips.is_empty())
}

/// A new cloud chat leaves the conversation on screen, and the turn running in it goes on: nothing waits for that.
fn leaves_a_running_turn(s: &State) -> bool {
    cloud_tasks::starts_its_own_chat(s) && !s.sending.is_pending() && s.flight.as_ref().is_some_and(|flight| flight.message.is_none())
}

fn can_queue(s: &State) -> bool {
    !startup_engine_waiting(s) && !recent_owner_waiting(s) && !background_runs::chosen(s) && !background_runs::pending(s) && compare_view::asked(s).is_none()
        && !cloud_tasks::starts_its_own_chat(s)
        && composer_wiring::composer_queue_waiting(s)
        && composer_target(s).is_some()
        && queue_front(s).is_none()
        && (!s.draft.text.trim().is_empty() || composer_wiring::carries_more(s))
}

/// On the native engine, a teammate that is not a Codex one runs in Locust for now: nothing is sent.
fn native_blocked(s: &State) -> bool {
    s.engine == Some(Kind::Native)
        && composer_target(s).is_some_and(|target| {
            if target.teammate.runtime.is_some() {
                !native::supported(target.teammate)
            } else {
                let mut teammate = target.teammate.clone();
                teammate.runtime = Some(default_composer_runtime(s).to_owned());
                !native::supported(&teammate)
            }
        })
}

fn set_status(s: &mut State, id: &str, message: &str, ink: StatusTone) {
    let name = if id == LEDGER_TARGET {
        s.ledger
            .as_ref()
            .map(|p| p.header.name.as_str())
            .unwrap_or("Locust")
    } else {
        s.teammates
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.name.as_str())
            .or_else(|| {
                s.ledger
                    .as_ref()
                    .filter(|p| p.header.id == id)
                    .map(|p| p.header.name.as_str())
            })
            .unwrap_or("Locust")
    };
    s.status = format!("{name}: {message}");
    s.status_tone = ink;
}

fn send(s: &mut State, tx: &mut Tx) {
    send_with_draft(s, tx, None);
}

fn send_with_draft(s: &mut State, _: &mut Tx, original: Option<composer::BoxDraft>) {
    if startup_engine_waiting(s) {
        s.scout.pending_send_card_id = None;
        if let Some(original) = original {
            s.draft.replace_text(original.words);
            s.attached = original.files;
        }
        s.composer_note = Some(locust_core::engine_api::OWNER_UNKNOWN.into());
        return;
    }
    // Every entry including starters and acknowledged queue sends must pass
    // the same dispatch boundary. No older/local engine receives a cloud send.
    let cloud = match cloud_window::admission(s) {
        Ok(cloud) => cloud,
        Err(why) => {
            s.scout.pending_send_card_id = None;
            if let Some(original) = original {
                s.draft.replace_text(original.words);
                s.attached = original.files;
            }
            s.composer_note = Some(why);
            return;
        }
    };
    if !can_send(s) {
        s.scout.pending_send_card_id = None;
        return;
    }
    if folder_confirmation::hold_send(s) {
        return;
    }
    if s.compare.composer_mode != compare_view::CompareComposerMode::Direct {
        s.scout.pending_send_card_id = None;
        // Its own launch holds the words and the files until it has started.
        compare_view::start_comparison(s, original);
        return;
    }
    let Some(target) = composer_target(s) else {
        s.scout.pending_send_card_id = None;
        return;
    };
    let issue = match s.queue_in_flight.as_ref() {
        Some(row) => row.issue.as_ref().and_then(locust_core::github_issues::StartedIssue::from_json),
        None => original.as_ref().and_then(|draft| issue_list::staged_for(s, &draft.words)),
    };
    // Only the box's own press is the one Cloud was turned on for.
    let codex_cloud = original.is_some() && cloud.is_none() && cloud_tasks::as_a_chat(s);
    let own_chat = codex_cloud && cloud_tasks::starts_its_own_chat(s);
    let draft_key = composer::draft_key(target.conversation_id().filter(|_| !own_chat), &target.teammate.id);
    let queue_key = queue_key_now(s);
    let mut header = target.teammate.clone();
    let teammate_id = header.id.clone();
    let conversation_id = target.conversation_id().filter(|_| !own_chat).map(str::to_owned);
    let after_tip = target.ledger.filter(|_| !own_chat).map(|p| p.snapshot.tip.clone()).filter(|tip| !tip.is_empty());
    let page = target.page;
    let from_page = page != pages::Page::Conversation;
    let crosses_runtimes = handoff_divider::crosses_runtimes(s);
    // Only the box's own press is the edit open in it. A queued row, a card or a starter sends words of its own.
    let edit = original.as_ref().and(target.ledger).and_then(|_| edit_message::for_send(s));
    if cloud.is_some() && edit.is_some() {
        s.scout.pending_send_card_id = None;
        if let Some(original) = original {
            s.draft.replace_text(original.words);
            s.attached = original.files;
        }
        s.composer_note = Some("Not sent: An earlier message cannot be edited on your cloud computer yet.".into());
        return;
    }
    let picked_mode = target.picked_mode(s).map(str::to_owned);
    // The pick this message carries, a queued one's too while a turn still runs. With nothing picked, a conversation goes
    // on with its last turn's agent, as the chip says, not its teammate's.
    let runtime = target.pick(s).and_then(|pick| pick.runtime.clone())
        .unwrap_or_else(|| thread_view::route_on_the_chip(s, &target).0);
    let runtime = runtime.as_str();
    let mode = locust_core::approval::Mode::parse(&target.mode(s, runtime));
    let fresh_model = target.fresh_account_default(runtime);
    // A queued message has the choices it was queued with, not what the chip says now.
    let shown_level = if s.queue_in_flight.is_none() { thread_view::level_on_the_chip(s, &target) } else { None };
    if from_page && teammate_id == LEDGER_TARGET {
        // Named by its agent, as Recent names a conversation nobody owns (`recent_header`).
        header.name = engine::runtime_name(runtime).into();
    }
    if header.runtime.is_none() {
        header.runtime = Some(runtime.to_owned());
    }
    s.edit.sending = edit.is_some();
    let picked_here = if from_page { s.page_picks.get(&(page, teammate_id.clone())) } else { s.picks.get(&teammate_id) }
        .map(|pick| (from_page.then_some(page), teammate_id.clone(), pick.clone()));
    let pick = if from_page {
        s.page_picks.remove(&(page, teammate_id.clone()))
            .or_else(|| (page == pages::Page::Home).then_some(s.saved_home_setup.as_ref()).flatten()
                .map(|(pick, _)| pick.clone()))
    } else if s.picks.get(&teammate_id).is_some_and(|pick| cloud_tasks::keeps_its_model(s, pick)) {
        // Picked in another of the teammate's conversations: the chip here never named it, and it waits for that one.
        None
    } else {
        take_turn_pick(s, &teammate_id)
    }.or_else(|| fresh_model.map(|model| TurnPick {
        // Send the sentinel, not None: None asks the host for the owner's
        // saved route, which is not the unaddressed route shown by Home.
        model: model.to_owned(), effort: None, runtime: None, account: None,
    }));
    if from_page && teammate_id == LEDGER_TARGET && let Some(pick) = &pick {
        // Nobody has no saved route to read while it starts: the chip goes on naming the model this went to.
        if pick.model != locust_core::models::ACCOUNT_DEFAULT { header.model = Some(pick.model.clone()); }
        if let Some(account) = &pick.account { header.account = account.clone(); }
    }
    // Sent as a new cloud chat, the edit is let go. What it had set aside goes back to its box once these words have gone.
    let left_edit = own_chat.then(|| s.edit.editing.take()).flatten();
    if from_page || own_chat {
        // The new flight will be observed in the workroom. Retire the old view before giving it the flight.
        detach(s);
        s.ledger = None;
        s.ledger_history = None;
        edit_message::let_go(s);
        s.picks.remove(&teammate_id);
        s.conversations.insert(teammate_id.clone(), Conversation::default());
        s.composer_mode = picked_mode.clone();
        if teammate_id == LEDGER_TARGET {
            s.selected = usize::MAX;
        }
    }
    // What is written while the task starts waits for it, not for the conversation left behind.
    let queue_key = if own_chat && !from_page { queue_key_now(s) } else { queue_key };
    if codex_cloud { s.cloud.codex.on = false; }
    let comment_card = s.scout.pending_send_card_id.take().or_else(|| {
        s.scout
            .composer_card
            .as_ref()
            .filter(|(_, tid, folder)| tid == &teammate_id && *folder == s.home.folder_path)
            .map(|(cid, _, _)| cid.clone())
    });
    s.scout.in_flight_comment_card =
        comment_card.map(|cid| (cid, teammate_id.clone(), conversation_id.clone()));
    let words = s.draft.text.clone();
    s.send_refusals.remove(&draft_key);
    s.draft_return_note = None;
    let (original_words, files) = original.map_or_else(
        || (words.clone(), None), |draft| (draft.words, Some(draft.files)),
    );
    let consumes_files = files.is_some();
    // The files a person picked for these words: the box's own, or the queued row's that is going now.
    let picked_files = if consumes_files { s.attached.clone() }
        else { s.queue_in_flight.as_ref().map(|row| row.attachments.clone()).unwrap_or_default() };
    let named_project = named_project_send::take_move(s);
    let references = reference_chips::ids(s, &draft_key);
    let carried = send_away::Carried {
        // Only the box's own press takes what waits in the box. A queued row has its notes in its words, and a card's
        // message is not the one they were written for.
        notes: if consumes_files { s.diff_notes.waiting.clone() } else { Vec::new() },
        notes_of: s.diff_notes.owner.clone(),
        points: std::mem::take(&mut s.page_points.going),
        pick: picked_here,
        left_out: s.left_out_by_you.clone(),
        references: references.clone().unwrap_or_default(),
        codex_cloud,
    };
    send_away::begin(s, send_away::Origin { draft_key, queue_key, words: original_words, files, carried });
    send_away::set_named_project(s,named_project.clone());
    send_away::set_cloud(s, cloud.clone());
    let message = if cloud.is_some() { words } else { terminal_panel::carry(s, words) };
    // The notes on the changes go with this message, as one block after the person's words.
    let message = if consumes_files { diff_notes_ui::take_into(s, message) } else { message };
    s.own_turn = None;
    // Keep the real teammate ID on ledger sends and capture this conversation's header and tip on the flight.
    s.flight = Some(Flight {
        teammate_id: teammate_id.clone(),
        conversation_id: conversation_id.clone(),
        header: Some(header),
        after_tip,
        message: Some(message.clone()),
    });

    let window_send_id = send_away::phase_id(s).map(str::to_owned);
    s.window_send_id = if (conversation_id.is_none() || cloud.is_some()) && s.engine == Some(Kind::Native) { window_send_id.clone() } else { None };

    // An idle ledger result must not clear a new send. Reopen after acceptance.
    if s.ledger.is_some() {
        s.ledger_job.cancel();
    }
    s.draft.clear();
    if consumes_files { s.attached.clear(); }
    if let Some(left) = left_edit { edit_message::leave(s, left); }
    if from_page {
        pages::show(s, pages::Page::Conversation);
    }
    set_status(s, &teammate_id, "Sending…", StatusTone::Muted);

    s.model_menu = None;
    let native_job = (s.engine == Some(Kind::Native)).then(|| flight_teammate(s, &teammate_id));
    // Only the presented flight header follows the named folder. The
    // actual engine job reaches it through its explicit Origin.folder,
    // not by rewriting the selected teammate's saved route.
    if let Some(moved)=&named_project && let Some(header)=s.flight.as_mut().and_then(|f|f.header.as_mut()) {
        header.folder=Some(moved.to.to_string_lossy().into_owned());
    }
    let left_out_by_you = std::mem::take(&mut s.left_out_by_you);
    let left_out_by_you = if crosses_runtimes { left_out_by_you } else { Vec::new() };
    // An earlier message being edited: the turn starts again from the one before it, after the files the person asked to
    // have put back are (off the window's thread, in this same job).
    let (rewind, put_back) = match edit {
        Some(edit_message::ForSend { rewind, put_back }) => (Some(rewind), put_back),
        None => (None, None),
    };
    s.stop_when_named = None;
    s.edit.receipt = Arc::default();
    let receipt = s.edit.receipt.clone();
    let cloud_queue = s.queue_in_flight.as_ref().is_some_and(|row| row.cloud_runtime.is_some());
    let cloud_after = s.queue_in_flight.as_ref().and_then(|row| row.cloud_after.clone());
    let named_wake=s.send_waker.clone();
    #[cfg(test)]
    let test_send = s.test_send.clone();
    #[cfg(test)]
    let test_admission = s.cloud_computer.test_admission.clone();
    s.sending.request(
        (teammate_id, conversation_id, message, pick, native_job),
        move |(id, conversation, message, pick, native_job)| {
            #[cfg(test)]
            if cloud.is_none() && let Some(send) = test_send {
                return if let Some(moved)=&named_project {
                    moved.run(named_wake.as_ref(),||send(conversation,message))
                } else {send(conversation,message)};
            }
            let model = pick.as_ref().map(|p| p.model.as_str());
            let effort = pick.as_ref().and_then(|p| p.effort.as_deref()).or(shown_level.as_deref());
            let runtime = pick.as_ref().and_then(|p| p.runtime.clone());
            let account = if cloud.is_some() { Some(None) } else { pick.as_ref().and_then(|p| p.account.clone()) };
            if let Some(teammate) = native_job {
                let teammate = teammate
                    .ok_or_else(|| "That teammate is no longer in the team.".to_string())?;
                // The window's own name for nobody is not an owner to record.
                let teammate = if teammate.id == LEDGER_TARGET {
                    let Teammate { runtime, model, account, folder, .. } = teammate;
                    Teammate { account, folder, ..native::nobody(runtime, model) }
                } else {
                    teammate
                };
                // Files first, so the teammate starts on the folder as it was (0.502). All of them or none; a refusal
                // is still an edit, and the note above the new turn says nothing was put back (0.512).
                if let Some((folder, turns)) = &put_back {
                    let store = native::store().ok_or("Native data folder could not be determined.")?;
                    let answer = checkpoints::put_back(&store, folder, turns)
                        .map_err(|e| edit_message::put_back_failed(&e.to_string()))?;
                    *invariants::lock(&receipt) = Some(edit_message::note_of(&answer));
                }
                let job = native::Send {
                        teammate,
                        conversation,
                        prompt: message,
                        model: model.map(str::to_owned),
                        effort: effort.map(str::to_owned),
                    };
                let origin = native::Origin {
                        // A direct send from this window, not a host, relay or routine origin.
                        as_runtime_command: true,
                        reference_ids: references,
                        issue,
                        window_send_id,
                        runtime,
                        account,
                        mode,
                        left_out_by_you,
                        rewind,
                        folder: cloud.as_ref().map(|c| c.folder()).or_else(||named_project.as_ref().map(|m|m.to.clone())),
                        named_project_from: named_project.as_ref().map(|m|m.from.clone()),
                        cloud_queue, cloud_after, picked_files, codex_cloud: own_chat,
                        ..Default::default()
                    };
                if let Some(cloud) = cloud {
                    #[cfg(test)]
                    if let Some(send) = test_admission {
                        return send(job, origin).map_err(|e| cloud.report(e));
                    }
                    return locust_core::engine_api::api().cloud_send(job, origin)
                        .map_err(|e| cloud.report(e));
                }
                return if let Some(moved)=&named_project {
                    moved.run(named_wake.as_ref(),||locust_core::engine_api::api().send(job,origin))
                } else {locust_core::engine_api::api().send(job,origin)};
            }
            let engine = Engine::local()?;
            match conversation {
                Some(id) => engine.send(&id, &message, model, effort),
                None => engine.start(&id, &message, model, effort),
            }
        },
    );
}

/// carryOnOffer for a stopped turn: the person's pick in Settings (`planRunsOut`) when it can run here, else the first
/// agent Locust suggests that can.
fn carry_offer_for(s: &State, snapshot: &ledger::Snapshot) -> Option<(String, Option<String>, Option<String>)> {
    let from = snapshot.items.iter().find_map(|item| match item {
        ledger::Item::CarryOn { from, .. } => Some(from.as_str()),
        _ => None,
    })?;
    let spent_account = snapshot.turn_metas.iter().find(|m| m.mission_id == snapshot.tip)
        .and_then(|m| locust_core::agent_accounts::account_from_route(&m.resolved_route_id));
    // App.tsx:6543–6568: use the held discovery and saved plan, never discover or read the roster on a ledger paint.
    let ready: Vec<String> = s.settings_panel.agents.as_deref().unwrap_or(&[]).iter()
        .filter(|found| locust_core::agents::connected(found)
            && locust_core::route_at_start::is_mission_runtime(&found.id)
            && (found.id != "antigravity" || found.through_cli))
        .map(|found| found.id.clone()).collect();
    carry_offer_route(s, from, spent_account, s.settings_panel.plan_runs_out.as_ref(), &ready)
}

/// Discovery, the added accounts and limit reads can land after the finished ledger. The same card then gets its
/// new offer; do not wait for a second ledger read or offer a route based on an older answer.
fn refresh_carry_offer(s: &mut State) -> bool {
    let Some(pane) = s.ledger.as_ref().filter(|pane| !pane.loading) else { return false };
    let offer = carry_offer_for(s, &pane.snapshot);
    if offer == s.carry_offer { return false }
    s.carry_offer = offer;
    true
}

/// App.tsx `carryOnReady` and `carryOnOffer`: an agent at its own limit is no one to hand work to, and another signed-in
/// account of the same agent comes before another agent whatever stopped the turn.
fn carry_offer_route(s: &State, from: &str, spent: Option<&str>, chosen: Option<&locust_core::carry_on::PlanRunsOut>, installed: &[String]) -> Option<(String, Option<String>, Option<String>)> {
    let ready: Vec<String> = installed.iter().filter(|runtime| !s.limited_runtimes.contains_key(*runtime)).cloned().collect();
    let offered = locust_core::carry_on::carry_on_offer(from, chosen, &ready);
    let chosen_is_offered = chosen.is_some_and(|c| c.runtime != from && ready.contains(&c.runtime));
    if !chosen_is_offered && s.engine == Some(Kind::Native)
        && let Some(account) = s.agent_accounts.accounts.iter().find(|a| {
            a.agent.as_str() == from && a.state == locust_core::agent_accounts::AccountState::Ready
                && Some(a.id.as_str()) != spent
                && !s.limited_runtimes.contains_key(&locust_core::agent_accounts::usage_key(from, Some(&a.id)))
        })
    {
        return Some((from.to_owned(), None, Some(account.id.clone())));
    }
    offered.map(|(runtime, model)| (runtime, model, None))
}

fn flight_teammate(s: &State, id: &str) -> Option<Teammate> {
    s.flight
        .as_ref()
        .and_then(|f| f.header.clone())
        .filter(|h| h.id == id)
        .or_else(|| s.teammates.iter().find(|t| t.id == id).cloned())
}

fn take_turn_pick(s: &mut State, teammate: &str) -> Option<TurnPick> {
    s.picks.remove(teammate)
}

/// A quota read from setup or an AI agents refresh, once the worker has finished.
fn take_limits(s: &mut State) -> bool {
    let Some(mut limited) = s.limits_job.take() else { return false };
    let now = chrono::Utc::now().timestamp_millis();
    limited.retain(|_, said| !locust_core::limits::limit_has_reset(said, now));
    s.limited_runtimes = limited;
    true
}

fn open_models(s: &mut State, id: String) {
    if s.demo {
        return;
    }
    s.handoff_menu = None;
    if s.model_menu.as_ref() == Some(&id) {
        s.model_menu = None;
        return;
    }
    if s.models.get(&id).is_some_and(Vec::is_empty) {
        s.models.remove(&id);
    }
    agent_accounts_card::reload(s);
    s.model_menu = Some(id.clone());
    // RoutePicker.tsx:418: mounting a new picker starts its fold closed.
    s.older_models_open = false;
    picker_limits::opened(s);
    s.model_query = TextEdit::default();
    // RoutePicker.tsx:421–430: it opens with its search focused.
    s.model_query.focused = true;
    model_request()(s, id);
}

// Warm the composer’s catalogue when discovery says its visible route is usable.
fn native_thread_models(s: &State) -> Option<String> {
    if s.demo || s.engine != Some(Kind::Native) || s.data.is_none()
        || !matches!(page_shown(s), pages::Page::Home | pages::Page::Conversation)
    {
        return None;
    }
    let teammate = composer_target(s)?.teammate;
    let runtime = teammate.runtime.as_deref().unwrap_or_else(|| default_composer_runtime(s));
    if s.models.contains_key(&teammate.id) {
        return None;
    }
    s.settings_panel.agents.as_deref()?.iter()
        .any(|agent| agent.id == runtime && agent.ready)
        .then(|| teammate.id.clone())
}

#[cfg(test)]
thread_local! {
    /// A test's stand-in for `request_models` in `poll` and `open_models`, which never starts a real read of this
    /// computer's models.
    static MODEL_REQUEST: std::cell::Cell<Option<fn(&mut State, String)>> = const { std::cell::Cell::new(None) };
}

/// The models read `poll` and `open_models` ask for: `request_models`, or a test's stand-in.
fn model_request() -> fn(&mut State, String) {
    #[cfg(test)]
    if let Some(stand_in) = MODEL_REQUEST.with(std::cell::Cell::get) {
        return stand_in;
    }
    request_models
}

// The request wakes this poll when it lands. Tests can supply a fixture at this seam.
fn request_native_thread_models(s: &mut State, request: impl FnOnce(&mut State, String)) -> bool {
    let Some(id) = native_thread_models(s) else { return false };
    request(s, id);
    true
}

/// The teammate whose own agent the models list starts with. None lists every agent here alike: for nobody, and for a
/// teammate with no agent yet, which has none of its own to list first.
fn models_start_with(s: &State, id: &str) -> Option<String> {
    let unset = s.teammates.iter().any(|t| t.id == id && t.runtime.is_none());
    (!unset && id != LEDGER_TARGET && id != CARRY_TARGET).then(|| id.to_owned())
}

fn request_models(s: &mut State, id: String) {
    // On the native engine the list is this computer's own (models.rs), in the door's words, read off the UI thread.
    let native_list = s.engine == Some(Kind::Native);
    runtime_commands_ui::model_retry_superseded(s);
    let own = models_start_with(s, &id);
    s.model_job.request(id, move |id| {
        let teammate = own.as_deref();
        let result = if native_list {
            // The teammate's own agent first (its saved model and level), then every other agent installed here, as
            // Electron's RoutePicker lists them: a model of another agent moves this reply there.
            locust_core::door::list_models_here(teammate).and_then(|text| engine::parse_models(&text)).map(|mut own| {
                if teammate.is_some()
                    && let Ok(all) = locust_core::door::list_models_here(None).and_then(|text| engine::parse_models(&text))
                {
                    let mine: Vec<String> = own.iter().map(|a| a.runtime.clone()).collect();
                    own.extend(all.into_iter().filter(|a| !mine.contains(&a.runtime)));
                }
                own
            })
        } else {
            Engine::local().and_then(|e| e.list_models(teammate))
        };
        (id, result)
    });
}

/// Native: the turn this window may stop, from the process's own registry. It survives leaving the view and
/// reopening the turn from Recent, because ownership is the registry and not `own_turn` (cleared on every view change).
fn native_stop_key(s: &State) -> Option<String> {
    if startup_engine_waiting(s) { return None; }
    if s.engine != Some(Kind::Native) { return None; }
    let known = drawn_engine_presentation(s)?;
    match &s.ledger {
        Some(p) if p.snapshot.running => [Some(p.snapshot.tip.as_str()), p.conversation.conversation_id.as_deref()]
            .into_iter().flatten().find(|id| !id.is_empty() && known.owns(id)).map(str::to_owned),
        Some(_) => None,
        None => selected_conversation(s)
            .and_then(|(_, c)| c.conversation_id.as_deref())
            .filter(|id| known.owns(id)).map(str::to_owned),
    }
}

pub(crate) fn active_record_mission_id(s: &State) -> Option<String> {
    if s.demo || s.home.splash_open || crate::pages::is(s, crate::pages::Page::Boot) || crate::pages::is(s, crate::pages::Page::Board) || crate::pages::is(s, crate::pages::Page::Home) {
        return None;
    }
    if let Some(pane) = &s.ledger
        && !pane.snapshot.tip.is_empty()
        && !pane.snapshot.tip.starts_with("pending:")
    {
        return Some(pane.snapshot.tip.clone());
    }
    selected_conversation(s)
        .and_then(|(_, conv)| conv.conversation_id.as_deref())
        .filter(|id| !id.is_empty() && !id.starts_with("pending:"))
        .map(ToOwned::to_owned)
}

fn can_stop(s: &State) -> bool {
    if s.demo || live_handoff::holds_open_turn(s) || s.sending.is_pending()
        || s.flight.is_none() || stop_press_ui::acknowledged_here(s)
    {
        return false;
    }
    if s.engine == Some(Kind::Native) {
        return native_stop_key(s).is_some();
    }
    let Some(own) = &s.own_turn else {
        return false;
    };
    let Some((_, c)) = selected_conversation(s) else {
        return false;
    };
    c.conversation_id.as_deref() == Some(own.conversation.as_str())
        && s.ledger.as_ref().is_none_or(|p| {
            p.snapshot.running && own.tip.as_deref() == Some(p.snapshot.tip.as_str())
        })
}

/// Stop for a turn neither this window nor Electron runs: Quick Ask or `--ask` ran it in their own process.
const STOP_ELSEWHERE: &str = "This turn runs in another Locust process (Quick Ask or --ask), and only that one can stop it.";

fn stop(s: &mut State) {
    if startup_engine_waiting(s) {
        s.status = locust_core::engine_api::OWNER_UNKNOWN.into();
        s.status_tone = StatusTone::Amber;
        s.composer_note = Some(s.status.clone());
        return;
    }
    if stop_press_ui::remembered(s) {
        return;
    }
    if !can_stop(s) || s.stopping.is_pending() || s.stopping_receipt_pending {
        return;
    }
    send_away::stop_pressed_again(s);
    let stop_turn = send_away::turn_to_stop(s);
    // Attribute this press to its own admitted mission, never the conversation
    // anchor (which survives many sends) or a provisional start.
    if let Some(turn) = &stop_turn { s.stopped_by_you.insert(turn.clone()); }
    s.stopping_person_turn = stop_turn.clone();
    if let Some(key) = native_stop_key(s) {
        s.stopping_turn = stop_turn.or_else(|| Some(key.clone()));
        s.stopping_receipt_pending = true;
        s.stopping.request(key, |id| {
            // The painted key is only an offer. The existing Stop road
            // makes a fresh ownership check and addresses that exact run.
            let result = stop_press_ui::stop_by_id(true, &id);
            (id, result)
        });
        return;
    }
    if let Some(own) = &s.own_turn {
        s.stopping_turn = stop_turn.or_else(|| Some(own.conversation.clone()));
        s.stopping_receipt_pending = true;
        s.stopping.request(own.conversation.clone(), |id| {
            let result = stop_press_ui::stop_by_id(false, &id);
            (id, result)
        });
    }
}

fn carry(s: &mut State, id: String, runtime: String, model: String) {
    carry_on_account(s, id, runtime, model, None);
}

fn carry_on_account(s: &mut State, id: String, runtime: String, model: String, account: Option<String>) {
    if startup_engine_waiting(s) {
        s.composer_note = Some(locust_core::engine_api::OWNER_UNKNOWN.into());
        return;
    }
    if s.flight.is_some() || s.sending.is_pending() {
        return;
    }
    let Some((header, c)) = selected_conversation(s) else {
        return;
    };
    let header_id = header.id.clone();
    let conversation_id = c.conversation_id.clone();
    let header = header.clone();
    let after_tip = s
        .ledger
        .as_ref()
        .map(|p| p.snapshot.tip.clone())
        .filter(|v| !v.is_empty());
    s.own_turn = None;
    s.picks.remove(&header_id);
    s.picks.remove(LEDGER_TARGET);
    if s.ledger.is_some() {
        s.ledger_job.cancel();
    }
    s.flight = Some(Flight {
        teammate_id: header_id.clone(),
        conversation_id,
        header: Some(header),
        after_tip,
        message: None,
    });
    s.model_menu = None;
    set_status(s, &header_id, "Sending…", StatusTone::Muted);
    // On the native engine the carried turn runs here, with the agent's own default model when none was picked.
    let native = s.engine == Some(Kind::Native);
    let refusals = s.carry_refusals.clone();
    locust_core::invariants::lock(&refusals).remove(&id);
    s.sending.request((id, runtime, model, account), move |(id, runtime, model, account)| {
        let answer = carry_on_asked(native, &id, &runtime, &model, account);
        // Kept with its turn: the person may be looking at another conversation when it comes.
        if let Err(why) = &answer {
            locust_core::invariants::lock(&refusals).insert(id, why.clone());
        }
        answer
    });
}

fn carry_on_asked(native: bool, id: &str, runtime: &str, model: &str, account: Option<String>) -> Result<engine::Started, String> {
    if !native {
        return Engine::local()?.carry_on(id, runtime, model);
    }
    let model = Some(model).filter(|m| !m.is_empty());
    let (turn, _, mode) = match account {
        None => locust_core::engine_api::api().carry(id, runtime, model),
        Some(account) => locust_core::engine_api::api().carry_with(
            id, runtime, model, &locust_core::carry_on::CarryOnAlso { account: Some(account), ..Default::default() },
        ),
    }?;
    Ok(engine::Started { conversation_id: id.to_owned(), mode, turn: Some(turn) })
}

/// Whether the list read still running answers as one asked now would, so it is kept rather than asked again.
/// `native::list_recent` answers differently for the native engine only while the native folder is not made yet, so
/// a read running over a folder that is there holds. Asked again, its answer would be dropped (`Latest`) and a second
/// cold read of every ledger would run beside it: at launch the first read, asked before the engine was known, was
/// thrown away this way when the team landed, and the list waited for the second (speed-2 row 2).
fn list_read_holds(s: &State) -> bool {
    s.recents.is_pending()
        && (s.engine != Some(Kind::Native)
            || native::store().and_then(|store| store.ledger_dir().ok()).is_some_and(|dir| dir.is_dir()))
}

type OwnerNames = (HashMap<String, String>, HashMap<String, String>);

fn recent_owner_answer(store: Option<&store::Store>, last: OwnerNames) -> (OwnerNames, bool) {
    match store.and_then(|store| people::presentation_owners(store).ok()) {
        Some(owners) => (owners, true),
        None => (last, false),
    }
}

fn refresh_recent(s: &mut State) {
    if s.demo {
        return;
    }
    room_screen::refresh(s);
    // The model chip's usage (its amber dot and its spoken description) reads the same ledger the list does.
    agent_card_ui::request(s);
    let on_native = s.engine == Some(Kind::Native);
    s.recents.cancel();
    // The window's first list is the newest screenful, and the whole list is read right behind it (ledger_warming.rs).
    // A refused profile read is not a known empty owner map. Capture the
    // last landed IDs and names with the request, just like the list itself.
    let last_owners = s.mission_owners.clone();
    let last_names = s.recent.iter().filter(|row| last_owners.contains_key(&row.id) && !row.teammate.is_empty())
        .map(|row| (row.id.clone(), row.teammate.clone())).collect::<HashMap<_, _>>();
    s.recents.request_staged((on_native, last_owners, last_names), |(on_native, last_owners, last_names), first| {
        // Electron's folder (read-only) and native's own, merged newest first; native rows are marked.
        let listed = if first { native::list_first(on_native) } else { native::list_recent(native::MAX_LISTED_MISSIONS, on_native) };
        if let Some(listed) = listed {
            // Every history read is checked against what this run deleted; one that came back is written down, by id.
            if let Some(store) = native::store() {
                locust_core::diagnostic_log::this_session().check_read(store.root(), listed.summaries.iter().map(|m| m.mission_id.as_str()));
            }
            // The teammate each conversation belongs to, by name, as Electron's list shows it; the agent when unknown.
            let store_opt = native::store();
            let ((mission_owners, owners), owner_read) = recent_owner_answer(store_opt.as_ref(), (last_owners, last_names));
            let workroom_messages = store_opt
                .as_ref()
                .map(|st| {
                    locust_core::workroom::Workroom::for_store(st)
                        .read()
                        .messages
                        .into_iter()
                        .map(|m| (m.message_id.clone(), m))
                        .collect()
                })
                .unwrap_or_default();
            let relay_hop_cap = store_opt
                .as_ref()
                .and_then(|st| locust_core::workspace_settings::load(st).ok())
                .map(|s| s.relay_hop_cap)
                .unwrap_or(locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP);
            let rows = listed
                .summaries
                .iter()
                .map(|m| ConversationRow {
                    id: m.mission_id.clone(),
                    teammate: owners.get(&m.mission_id).cloned().unwrap_or_else(|| engine::runtime_name(&m.runtime).into()),
                    title: m.title.clone(),
                    started_by: if listed.native.contains(&m.mission_id) {
                        "native"
                    } else {
                        "ledger"
                    }
                    .into(),
                    state: if m.running {
                        "running"
                    } else if m.failed {
                        "failed"
                    } else {
                        "completed"
                    }
                    .into(),
                    updated: m.updated.clone(),
                })
                .collect();
            return Ok((RecentBatch {
                rows,
                summaries: listed
                    .summaries
                    .into_iter()
                    .map(|m| (m.mission_id.clone(), m))
                    .collect(),
                workroom_messages,
                mission_owners,
                relay_hop_cap,
                local: true,
                total: listed.total,
                damage: listed.damage,
            }, owner_read));
        }
        if on_native {
            return Err("Local conversations could not be read.".to_string());
        }
        // An unreadable local folder falls back to MCP and its visibility rules.
        Ok((RecentBatch {
            rows: Engine::local()?.conversations()?,
            summaries: HashMap::new(),
            workroom_messages: HashMap::new(),
            mission_owners: last_owners,
            relay_hop_cap: locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
            local: false,
            total: None,
            damage: native::ListDamage::default(),
        }, false))
    });
}

// Detaching stops local observation, not a turn already running in Locust.
fn detach(s: &mut State) {
    close_find(s);
    side_chat::close(s);
    s.selection_ask = None;
    s.left_out_by_you.clear();
    send_away::park_stop(s);
    let awaiting_host = send_away::detach(s);
    if !awaiting_host { s.sending.cancel(); }
    s.window_send_id = None;
    s.waiting.cancel();
    s.opening.cancel();
    s.ledger_job.cancel();
    s.ledger_disk_job.cancel();
    // A dispatched send is unknown until the host answers. Only untracked, never-dispatched text can come back now.
    let flight = s.flight.take();
    if !awaiting_host && let Some(message) = flight.and_then(|f| f.message) {
        restore_failed_draft(s, message);
    }
    if s.own_turn.as_ref().is_some_and(|o| o.tip.is_none()) || s.ledger.is_none() {
        s.own_turn = None;
    }
    s.opening_teammate = None;
    s.opening_conversation = None;
    s.waiting_target = None;
    if let Some(pane) = s.ledger.as_mut() {
        pane.worker = None;
        pane.loading = false;
        pane.after_tip = None;
        pane.after_tip_deadline = None;
        pane.backoff = 0.0;
    }
}

fn tracking_error(s: &mut State, teammate_id: &str, message: &str) {
    detach(s);
    set_status(s, teammate_id, message, StatusTone::Red);
}

fn target_index(s: &mut State, teammate_id: &str) -> Option<usize> {
    match s.teammates.iter().position(|t| t.id == teammate_id) {
        Some(index) => Some(index),
        // A conversation started on Home is nobody's, and has nobody to have left the team.
        None if teammate_id == LEDGER_TARGET && s.ledger.is_none() => Some(usize::MAX),
        None => {
            // Fix: removal cancels all local tracking, including landed stale results.
            tracking_error(
                s,
                teammate_id,
                "Teammate is no longer in the team; stopped watching. The turn goes on in Locust",
            );
            None
        }
    }
}

fn request_reply(s: &mut State, teammate_id: &str, delay: Duration) {
    if target_index(s, teammate_id).is_none() {
        return;
    }
    let conversation_id = s
        .conversations
        .get(teammate_id)
        .and_then(|c| c.conversation_id.clone())
        .filter(|id| !id.is_empty());

    let Some(id) = conversation_id else {
        // Fix: missing IDs end the flight instead of leaving Send locked forever.
        tracking_error(
            s,
            teammate_id,
            "No active conversation ID; stopped watching",
        );
        return;
    };

    // Tag the waiting request with the conversation it belongs to.
    s.waiting_target = Some((teammate_id.to_owned(), id.clone()));
    // Fix: retain this handle's waker while choosing each request's debounce.
    s.waiting = std::mem::take(&mut s.waiting).debounce(delay);
    s.waiting.request(id, |id| Engine::local()?.reply(&id, 20));
}

fn read_claude_connector_names() -> Vec<String> {
    let Some(home) = locust_core::home_folder::path() else {
        return Vec::new();
    };
    let path = std::path::PathBuf::from(home).join(".claude.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    val["mcpServers"]
        .as_object()
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default()
}

fn sync_teammate_connectors(s: &mut State) {
    let Some(store) = &s.data else {
        return;
    };
    let Ok(team) = people::team(store) else {
        return;
    };
    take_team_connectors(s, team);
}

/// App.tsx:3880–3884 restores the unaddressed box's saved route; it is not a selection of its owner.
fn read_saved_home_setup(team: &serde_json::Value) -> Option<(TurnPick, String)> {
    let saved = &team["settings"]["newChatRoute"];
    let nonempty = |key: &str| saved[key].as_str().filter(|word| !word.trim().is_empty()).map(str::to_owned);
    Some((TurnPick {
        model: nonempty("model")?,
        runtime: Some(nonempty("runtime")?),
        effort: nonempty("effort"),
        account: Some(nonempty("account")),
    }, nonempty("mode")?))
}

fn take_team_connectors(s: &mut State, team: serde_json::Value) {
    s.saved_home_setup = read_saved_home_setup(&team);
    s.settings_panel.plan_runs_out =
        locust_core::carry_on::parse_plan_runs_out(&team["settings"]["planRunsOut"]);
    refresh_carry_offer(s);
    let mut map = HashMap::new();
    for entry in team["teammates"].as_array().into_iter().flatten() {
        if let Some(id) = entry["teammateId"].as_str() {
            let list: Vec<String> = entry["connectors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            map.insert(id.to_owned(), list);
        }
    }
    s.teammate_connectors = map;
    // Keep template starters and custom role titles ready before the Team screen opens.
    s.people_panel.team_revision = s.people_panel.team_revision.wrapping_add(1);
    s.people_panel.team = team;
}

fn apply_team(s: &mut State, team: Vec<Teammate>) {
    apply_team_inner(s, team, None, true);
}

/// A worker has already read the roster used for the reply; do not read it again on the window thread.
fn apply_team_loaded(s: &mut State, team: Vec<Teammate>, loaded: serde_json::Value) {
    apply_team_inner(s, team, Some(loaded), false);
}

fn apply_team_inner(s: &mut State, team: Vec<Teammate>, loaded: Option<serde_json::Value>, read_if_missing: bool) {
    let selected = s.teammates.get(s.selected).map(|t| t.id.clone());
    for old in &s.teammates {
        let same_runtime = team
            .iter()
            .find(|t| t.id == old.id)
            .is_some_and(|t| t.runtime == old.runtime);
        if !same_runtime {
            s.picks.remove(&old.id);
            s.models.remove(&old.id);
        }
    }
    for t in &team {
        s.conversations.entry(t.id.clone()).or_default();
    }
    s.teammates = team;
    if let Some(loaded) = loaded {
        s.looks = native::parse_looks(&loaded.to_string());
        take_team_connectors(s, loaded);
    } else if read_if_missing {
        sync_teammate_connectors(s);
        s.looks = native::load_looks();
    }
    // Roster refresh must never redirect a removed person's conversation.
    // MAX is the no-selection sentinel; retain the existing initial default.
    s.selected = match selected.as_deref() {
        Some(id) => s.teammates.iter().position(|t| t.id == id).unwrap_or(usize::MAX),
        None if s.selected == usize::MAX => usize::MAX,
        None => 0,
    };
    s.load_error = None;

    let active = s
        .flight
        .as_ref()
        .map(|f| f.teammate_id.clone())
        .or_else(|| s.opening_teammate.clone());
    if let Some(id) = active {
        if id != LEDGER_TARGET && (s.ledger.is_none() || s.sending.is_pending()) {
            let _ = target_index(s, &id);
        }
    } else if s.ledger.is_none() {
        s.status = if s.teammates.is_empty() {
            "No teammates yet. Add a teammate in Locust."
        } else {
            "Ready"
        }
        .into();
        s.status_tone = StatusTone::Muted;
    }
}

/// Both a sidebar open and a history warm use the recorded owner's folder and the conversation's route.
fn recent_header(s: &State, summary: &ledger::Summary, owner: Option<&str>) -> Teammate {
    let runtime = (!summary.runtime.is_empty()).then(|| summary.runtime.clone());
    let model = (!summary.model.is_empty()).then(|| summary.model.clone());
    let owner = owner.and_then(|id| s.teammates.iter().find(|t| t.id == id).cloned());
    match owner {
        Some(t) => Teammate {
            runtime: runtime.or(t.runtime.clone()), model: model.or(t.model.clone()), busy: summary.running, ..t
        },
        None => Teammate {
            id: LEDGER_TARGET.into(),
            name: engine::runtime_name(runtime.as_deref().unwrap_or("")).into(),
            role: "Conversation".into(),
            runtime, model, account: None, busy: summary.running, runs_in: String::new(), folder: None,
        },
    }
}

fn recent_run_owner<'a>(s: &'a State, mission_id: &str) -> Option<&'a str> {
    let flight = s.flight.as_ref().filter(|flight| flight.conversation_id.as_deref() == Some(mission_id))?;
    let id = flight.teammate_id.as_str();
    (id != LEDGER_TARGET && id != CARRY_TARGET).then_some(id)
}

fn open_recent(s: &mut State, mut row: ConversationRow, tx: &mut Tx) {
    s.pending_open_owner = None;
    s.open_when_listed = None;
    let previous_draft = conversation_draft_key(s);
    crate::pages::show_without_draft(s, crate::pages::Page::Conversation);
    home_panel::opened(s, &row.id);
    if let Some(title) =
        crate::conversation_list::conversation_title_for(&recent_as_missions(s), Some(&row.id))
    {
        row.title = title.to_owned();
    }
    if let Some(summary) = s.ledger_summaries.get(&row.id).cloned() {
        // status.ts:1077–1099, App.tsx:7631–7637: the shown run's owner is fresher than
        // the renderer's already held missionOwnersRef. Capture it before detaching
        // the observer, but never make a new blocking profile read on the press.
        let live_owner = recent_run_owner(s, &row.id).map(str::to_owned);
        let opened_live_owner = live_owner.as_ref().map(|owner| (row.id.clone(), owner.clone()));
        let owner = live_owner.or_else(|| sidebar::known_owner(s, &row.id).map(str::to_owned));
        let owner_unknown = owner.is_none() && !s.mission_owners_known && s.data.is_some();
        let pending_owner = owner_unknown.then(|| (row.id.clone(), !s.recents.is_pending()));
        let header = recent_header(s, &summary, owner.as_deref());
        detach_keeping_reader(s);
        s.own_turn = None;
        s.picks.remove(LEDGER_TARGET);
        s.model_menu = None;
        // A mode picked in the conversation left behind is not this one's (App.tsx `followRouteOf` replaces it).
        s.composer_mode = None;
        // Nor is its open mode menu, as select_teammate closes it.
        s.mode_menu = false;
        // The teammate selection, thread header and composer all come from this one owner.
        // An unowned conversation must not leave the previous teammate selected.
        s.selected = s.teammates.iter().position(|mate| mate.id == header.id).unwrap_or(usize::MAX);
        begin_ledger(s, row.id, row.title, header, None, tx);
        s.pending_open_owner = pending_owner;
        s.opened_live_owner = opened_live_owner;
        switch_recent_draft(s, previous_draft);
        return;
    }

    if s.team.is_pending() {
        switch_recent_draft(s, previous_draft);
        return;
    }
    let Some(index) = s
        .teammates
        .iter()
        .position(|t| t.name.eq_ignore_ascii_case(&row.teammate))
    else {
        switch_recent_draft(s, previous_draft);
        s.status = format!("{} is not in the current team.", row.teammate);
        s.status_tone = StatusTone::Muted;
        return;
    };
    let Some(id) = s.teammates.get(index).map(|t| t.id.clone()) else {
        return;
    };
    detach_keeping_reader(s);
    s.own_turn = None;
    s.picks.remove(LEDGER_TARGET);
    s.picks.remove(&id);
    s.model_menu = None;
    s.composer_mode = None;
    park_ledger(s);
    s.thread_away = false;
    s.prompt_rail.reset();
    s.selected = index;
    s.conversations.insert(
        id.clone(),
        Conversation {
            conversation_id: Some(row.id.clone()),
            turns: vec![("You".into(), row.title)],
        },
    );
    switch_recent_draft(s, previous_draft);
    set_status(s, &id, "Loading…", StatusTone::Muted);
    tx.scroll_to_bottom("messages");

    if !s.demo {
        // Tag the opening request with both the teammate ID and conversation ID.
        s.opening_teammate = Some(id);
        s.opening_conversation = Some(row.id.clone());
        s.opening
            .request(row.id, |id| Engine::local()?.reply(&id, 0));
    }
}

/// An unknown owner is not the same as a known unowned conversation.
fn recent_owner_waiting(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Conversation)
        && s.pending_open_owner.as_ref().is_some_and(|(id, _)| {
            s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.as_deref()) == Some(id.as_str())
        })
}

/// The ordinary history answer gives the owner to an open whose first frame
/// was made before that profile arrived. No second reader and no navigation.
fn land_pending_open_owner(s: &mut State) {
    if !s.mission_owners_known { return; }
    let Some((id, _)) = s.pending_open_owner.take() else { return };
    let Some(pane) = s.ledger.as_ref().filter(|pane| pane.conversation.conversation_id.as_deref() == Some(id.as_str())) else { return };
    let owner = recent_run_owner(s, &id).or_else(|| sidebar::known_owner(s, &id));
    let Some(index) = owner.and_then(|owner| s.teammates.iter().position(|mate| mate.id == owner)) else { return };
    let old = &pane.header;
    let mut owner = s.teammates[index].clone();
    owner.runtime = old.runtime.clone().or(owner.runtime);
    owner.model = old.model.clone().or(owner.model);
    owner.busy = old.busy;
    let folder_changed = old.folder != owner.folder;
    let pane = s.ledger.as_mut().unwrap();
    pane.header = owner.clone();
    s.selected = index;
    if let Some(flight) = s.flight.as_mut().filter(|flight|
        flight.conversation_id.as_deref() == Some(id.as_str()) && flight.teammate_id == LEDGER_TARGET)
    {
        flight.teammate_id = owner.id.clone();
        flight.header = Some(owner.clone());
    }
    if folder_changed {
        // The old Session was opened without this owner's folder. Keep the
        // drawn words until its correct workspace reader answers.
        s.ledger_job.cancel();
        s.ledger_disk_job.cancel();
        pane.worker = Some(bench_replay(native::session_for(pane.dir.clone(), id.clone(), owner.folder.as_deref()), &id).with_history_projection());
        pane.due = 0.0;
        pane.loading = true;
    }
}

fn switch_recent_draft(s: &mut State, previous: Option<String>) {
    let next = conversation_draft_key(s);
    switch_draft_box(s, previous, next);
}

fn fresh_conversation(s: &mut State) {
    // A pressed notification still waiting for its row does not take the person away from where they went since.
    s.open_when_listed = None;
    let previous = conversation_draft_key(s);
    // Close any open ledger on Cmd+N, and do not wipe a teammate's conversation when closing a Recent ledger.
    let ledger_owner = s.ledger.as_ref().map(|p| p.header.id.clone());
    detach_keeping_reader(s);
    s.own_turn = None;
    s.picks.remove(LEDGER_TARGET);
    s.model_menu = None;
    park_ledger(s);
    s.thread_away = false;
    s.prompt_rail.reset();
    let target_id = match ledger_owner.as_deref() {
        Some(LEDGER_TARGET) => s.teammates.get(s.selected).map(|t| t.id.clone()),
        Some(id) => Some(id.to_owned()),
        None => s.teammates.get(s.selected).map(|t| t.id.clone()),
    };
    if let Some(id) = target_id {
        if ledger_owner.as_deref() != Some(LEDGER_TARGET) {
            s.picks.remove(&id);
            s.conversations.insert(id.clone(), Conversation::default());
        }
        set_status(s, &id, "Ready", StatusTone::Muted);
    } else {
        s.status = "Ready".into();
        s.status_tone = StatusTone::Muted;
    }
    // With nobody picked and nothing on screen, the workroom is Home (App.tsx:10018-10078).
    let goes_home = s.teammates.get(s.selected).is_none() && pages::is(s, pages::Page::Conversation);
    if goes_home { pages::show_without_draft(s, pages::Page::Home); }
    // Once, from the conversation left to the box now on screen: again, and Home's own words go under that conversation.
    switch_recent_draft(s, previous);
    if goes_home { home_panel::show_home(s); }
    s.handed_file_refusal = None;
}

#[path = "ui/workroom_zoom.rs"]
mod workroom_zoom;

fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if workroom_zoom::key(s,event,tx) { return true; }
    // main.tsx:101–103 renders ElsewhereApp in place of App. The covered
    // computer does not receive the workroom's process-wide shortcuts.
    if s.elsewhere_cover.covered {
        return false;
    }
    if s.window_fallback.failed() {
        return false;
    }
    if quit_guard_dialog::handle_key(s, event, tx) {
        return true;
    }
    // SplashApp.tsx:66–79 has neither a workroom nor the workroom chords
    // behind the loading pane. Its only in-pane action is the BootScreen tap.
    if pages::is(s, pages::Page::Boot) {
        return false;
    }
    // The issue list, while open, takes arrows, Enter and Escape.
    if issue_list::key(s, event) {
        return true;
    }
    if file_view_page::escape(s, event) || page_points_ui::key(s, event, tx.key_repeat()) {
        return true;
    }
    if thread_view::mode_menu_digit(s, event) {
        return true;
    }
    if crate::pages::is(s, crate::pages::Page::Changes)
        && event.mods.shift && !event.mods.alt && event.is_command('y')
    {
        s.changes.files = !s.changes.files;
        return true;
    }
    if terminal_panel::is_toggle_key(event) {
        // App.tsx:2155–2162: an OS repeat of Control+backquote is not a toggle.
        // Keep the chord out of focused inputs, including the terminal itself.
        if !tx.key_repeat() {
            terminal_panel::toggle_open(s);
        }
        return true;
    }
    if event.key == Key::Escape {
        if voice_panel::cancel(s) { return true; }
        // SelectionAsk.tsx:67–70: Escape puts away an offer, not the
        // person's drafted words or the conversation behind it.
        if s.selection_ask.take().is_some() {
            s.selection_ask_rect = None;
            return true;
        }
        // The box's pickers float above everything else, so Escape puts them away first (Big Brother's side-by-side
        // drive, 29 Nov: the model picker stayed open over Home after Escape; Electron's closes).
        if thread_view::escape_closes_a_menu(s) {
            return true;
        }
        if s.terminal.open && s.terminal.menu {
            s.terminal.menu = false;
            return true;
        }
        if s.rail_open.is_some() {
            rail::close(s);
            return true;
        }
        if crate::pages::is(s, crate::pages::Page::Changes) {
            pages::show(s, pages::Page::Conversation);
            return true;
        }
        if home_panel::splash_shown(s) {
            home_panel::close_whats_new(s);
            return true;
        }
        if crate::pages::is(s, crate::pages::Page::Board) {
            pages::show(s, pages::Page::Conversation);
            return true;
        }
        if crate::pages::is(s, crate::pages::Page::Missions) {
            pages::show(s, pages::Page::Conversation);
            return true;
        }
        if crate::pages::is(s, crate::pages::Page::Home) {
            pages::show(s, pages::Page::Conversation);
            return true;
        }
        if crate::pages::is(s, crate::pages::Page::Settings) {
            pages::show(s, pages::Page::Conversation);
            return true;
        }
        if s.usage_panel.open {
            usage_panel::close(s);
            return true;
        }
        if s.keyboard_sheet.open {
            s.keyboard_sheet.open = false;
            return true;
        }
        if s.save_record.open {
            s.save_record.open = false;
            return true;
        }
        if s.quit_guard.open {
            s.quit_guard.open = false;
            return true;
        }
        if s.feedback_dialog.open {
            crate::feedback_dialog::close(s);
            return true;
        }
        if s.group_settings.open {
            crate::group_settings_dialog::close(s);
            return true;
        }
        if s.import_dialog.open {
            crate::import_dialog::close(s);
            return true;
        }
        if crate::pages::is(s, crate::pages::Page::Team) {
            pages::show(s, pages::Page::Conversation);
            return true;
        }
        if room_screen::handle_escape(s) {
            return true;
        }
        if s.palette_open {
            s.palette_open = false;
            return true;
        }
        if s.find_open {
            hide_find_with_focus(s, tx);
            return true;
        }
        if s.org_menu_id.is_some() {
            s.org_menu_id = None;
            return true;
        }
        if s.rename_id.is_some() {
            s.rename_id = None;
            s.rename_draft.clear();
            return true;
        }
        if !s.sidebar_query.text.is_empty() {
            sidebar::clear_search(s);
            return true;
        }
        // CommitChanges.tsx:88–90 closes the open Commit form, unless an
        // actual commit operation is in flight.
        if s.commit.open && crate::pages::is(s, crate::pages::Page::Conversation) && s.commit.working.is_none() {
            s.commit.open = false;
            return true;
        }
        if s.side_chat.is_some() {
            side_chat::close(s);
            return true;
        }
        if s.beside.is_some() {
            s.beside = None;
            return true;
        }
        if s.flight.is_some() || s.opening_teammate.is_some() {
            detach(s);
            s.status = if s.engine == Some(Kind::Native) {
                "Stopped watching; the turn goes on in this window"
            } else {
                "Stopped watching; the turn goes on in Locust"
            }
            .into();
            s.status_tone = StatusTone::Muted;
        } else {
            s.draft.clear();
        }
        return true;
    }
    if s.palette_open {
        let actions = palette_matches(&s.palette_actions, &s.palette_query.text);
        match event.key {
            Key::Down | Key::Up => {
                s.palette_index =
                    thread_find::step_hit(s.palette_index, actions.len(), event.key == Key::Up);
                return true;
            }
            Key::Enter => {
                if let Some(action) = actions.get(s.palette_index) {
                    run_palette_action(s, &action.id, tx);
                }
                return true;
            }
            _ => {}
        }
    }
    // ThreadFind.tsx:165-168: Enter in the bar's own field; anywhere else it is that place's Enter.
    if s.find_open && s.find_query.focused && event.key == Key::Enter {
        step_find(s, event.mods.shift, tx);
        return true;
    }
    if prompt_rail::handle_key(s, event, tx) {
        return true;
    }
    if question_card::handle_key(s, event, tx) {
        return true;
    }
    if decision_card::handle_key(s, event, tx) {
        return true;
    }
    #[cfg(target_os = "macos")]
    if event.mods.ctrl && !event.mods.shift && !event.mods.alt && event.is_command('f') {
        tx.toggle_full_screen();
        return true;
    }
    if !event.mods.shift && !event.mods.alt && event.is_command('w') {
        quit_guard_dialog::request_window_close(s, tx);
        return true;
    }
    if !event.mods.shift && !event.mods.alt && event.is_command('q') {
        quit_guard_dialog::request_close(s, tx);
        return true;
    }
    if sidebar::step_from_key(s, event, tx) { return true; }
    // Ctrl+Shift+M, I and E open the message box's own menus (App.tsx `setMenuChord`, Composer.tsx): Permission mode,
    // the model picker, and the model picker for its effort, which sits at the picker's foot. One menu at a time; a
    // chord opens its menu and never closes it.
    fn open_route_picker(s: &mut State) {
        let Some(id) = selected_conversation(s).map(|(t, _)| t.id.clone()) else { return };
        s.mode_menu = false;
        s.reference_menu = false;
        thread_view::close_plus(s);
        if s.model_menu.as_ref() != Some(&id) {
            live_handoff::model_chip_pressed(s, id);
        }
    }
    if event.mods.shift && !event.mods.alt && event.is_command('m') {
        if selected_conversation(s).is_some() && !cloud_tasks::in_codex_cloud(s) {
            thread_view::close_composer_menus(s);
            s.mode_menu = true;
        }
        return true;
    }
    if event.mods.shift && !event.mods.alt && event.is_command('i') {
        if compare_view::ticks_models(s) {
            compare_view::open_first_picker(s);
        } else {
            open_route_picker(s);
            if s.model_menu.is_some() {
                // RoutePicker.tsx:421–430: a model request goes back to the
                // search even when the picker was open for Effort.
                tx.focus_key("model-search");
            }
        }
        return true;
    }
    if event.mods.shift && !event.mods.alt && event.is_command('e') {
        // Composer.tsx:1140-1144: a comparison's first model has the effort then.
        if compare_view::slots_shown(s) {
            compare_view::open_first_effort(s);
        } else if compare_view::ticks_models(s) {
            compare_view::open_first_picker(s);
        } else {
            open_route_picker(s);
            if s.model_menu.is_some() {
                // RoutePicker.tsx:421–430 looks for a range first, falling
                // back to its search when the selected model has no effort.
                s.model_query.focused = true;
                tx.focus_key("effort-scale");
            }
        }
        return true;
    }
    if event.mods.shift || event.mods.alt {
        return false;
    }
    if event.is_command('f') {
        if !s.find_open {
            s.find_return_path = tx.focused_path().map(str::to_owned);
        }
        open_find(s);
        return true;
    }
    if event.is_command('k') {
        // App.tsx:4154–4157: the same chord dismisses an open palette,
        // just like Escape. Rune's modal returns focus to its opener.
        if s.palette_open {
            s.palette_open = false;
            return true;
        }
        let missions = sidebar_missions_now(s);
        s.palette_actions =
            default_palette_actions(&missions, can_stop(s), active_record_mission_id(s).is_some());
        command_palette::with_owner_names(s);
        s.palette_query.clear();
        s.draft.focused = false;
        s.find_query.focused = false;
        s.palette_query.focused = true;
        s.palette_index = 0;
        s.palette_open = true;
        return true;
    }
    if event.is_command('o') {
        settings_panel::toggle_transcript_view(s);
        return true;
    }
    // App.tsx:4167–4170: Ctrl+I only toggles Activity. It is not the
    // header press (:10373–10378) that also makes space for Activity.
    if event.is_command('i') {
        s.inspector_open = !s.inspector_open;
        return true;
    }
    // Ctrl+/ opens and closes the Keyboard shortcuts sheet (App.tsx `setShortcutsOpen`).
    if event.is_command('/') {
        s.keyboard_sheet.open = !s.keyboard_sheet.open;
        return true;
    }
    if event.is_command('n') {
        rail::new_conversation(s);
        tx.scroll_to_bottom("messages");
        return true;
    }
    // Ctrl 1 is the Conversations screen, as in Electron (App.tsx `setScreen('missions')`).
    if event.is_command('1') {
        missions_screen::open(s);
        return true;
    }
    // Ctrl 2-5 are Teammates, Settings, Rooms and Memory (App.tsx `setScreen`): one screen at a time, each opened as
    // its own button opens it.
    if event.is_command('2') {
        people_panel::open(s);
        s.people_panel.tab = 0;
        s.people_panel.memory_tab = false;
        return true;
    }
    if event.is_command('3') {
        settings_panel::open(s);
        return true;
    }
    if event.is_command('4') {
        room_screen::open_list(s);
        return true;
    }
    if event.is_command('5') {
        people_panel::open(s);
        s.people_panel.tab = 1;
        s.people_panel.memory_tab = true;
        return true;
    }
    for digit in '6'..='9' {
        if event.is_command(digit) {
            if let Some(id) = s
                .teammates
                .get((digit as u8 - b'1') as usize)
                .map(|t| t.id.clone())
            {
                select_teammate(s, &id, tx);
            }
            return true;
        }
    }
    false
}

// Locust supplies UTC ISO timestamps. Fractional seconds are irrelevant here.
fn parse_updated(value: &str) -> Option<(i64, usize, u32)> {
    let utc = value
        .strip_suffix('Z')
        .or_else(|| value.strip_suffix("+00:00"))?;
    let (base, fraction) = utc.split_once('.').unwrap_or((utc, ""));
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let b = base.as_bytes();
    if b.len() != 19
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let number = |start: usize, end: usize| -> Option<i64> {
        let bytes = b.get(start..end)?;
        if !bytes.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(bytes).ok()?.parse().ok()
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);

    if year < 1
        || !(1..=12).contains(&month)
        || !(0..24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
    {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let lengths = [
        31i64,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let month = month as usize;
    if !(1..=lengths[month - 1]).contains(&day) {
        return None;
    }
    let y = year - 1;
    let days = 365 * y + y / 4 - y / 100 + y / 400 + lengths[..month - 1].iter().sum::<i64>() + day
        - 1
        - 719_162;
    Some((
        days * 86_400 + hour * 3_600 + minute * 60 + second,
        month,
        day as u32,
    ))
}

fn when(updated: &str, now: i64) -> String {
    let Some((seconds, month, day)) = parse_updated(updated) else {
        return "unknown time".into();
    };
    let age = now.saturating_sub(seconds).max(0);
    if age < 60 {
        "just now".into()
    } else if age < 3_600 {
        format!("{} min ago", age / 60)
    } else if age < 86_400 {
        format!("{} h ago", age / 3_600)
    } else {
        let months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        format!("{} {day}", months[month - 1])
    }
}

fn clock_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or(0)
}

// Both opened recent threads and sent messages resolve their target when results land.
fn land_reply(s: &mut State, teammate_id: &str, result: Result<Reply, String>, tx: &mut Tx) {
    let Some(index) = target_index(s, teammate_id) else {
        return;
    };
    match result {
        Ok(Reply::Working(message)) => {
            let message = if message.is_empty() {
                "Working…".into()
            } else {
                message
            };
            set_status(s, teammate_id, &message, StatusTone::Green);
            request_reply(s, teammate_id, Duration::from_millis(500));
        }
        Ok(Reply::WaitingForYou(message)) => {
            set_status(s, teammate_id, &message, StatusTone::Amber);
            // Fix: approval cards return immediately; re-ask only after three seconds.
            request_reply(s, teammate_id, Duration::from_secs(3));
        }
        Ok(Reply::Answer(message)) => {
            let Some(who) = s.teammates.get(index).map(|t| t.name.clone()) else {
                return;
            };
            let Some(conversation) = s.conversations.get_mut(teammate_id) else {
                tracking_error(
                    s,
                    teammate_id,
                    "Conversation is no longer available; stopped watching",
                );
                return;
            };
            conversation.turns.push((who, message));
            if let Some(header) = s.flight.as_ref().and_then(|flight| flight.header.as_ref())
                .filter(|header| header.account.is_none())
                && let Some(runtime) = header.runtime.clone()
            {
                agents_section::completed_turn(s, &runtime, "", false);
            }
            set_status(s, teammate_id, "Ready", StatusTone::Muted);
            s.own_turn = None;
            s.flight = None;
            refresh_recent(s);
            drain_queue_after_turn(s, tx);
            if s.selected == index {
                tx.scroll_to_bottom("messages");
            }
        }
        Ok(Reply::Failed(error)) | Err(error) => {
            set_status(s, teammate_id, &error, StatusTone::Red);
            s.own_turn = None;
            s.flight = None;
            refresh_recent(s);
        }
    }
}

/// A pressed notification opens its conversation (main/attention.ts). Its row may not be in the list yet: the list is
/// read again and the open waits for it, for up to ten seconds.
fn open_pressed_notification(s: &mut State, tx: &mut Tx, clicked: Option<String>) -> bool {
    if let Some(id) = &clicked {
        #[cfg(any(test, target_os = "macos"))]
        menu_bar::window::bring_forward(s);
        // A notification without a conversation only brings the window forward.
        if id.is_empty() { return true; }
    }
    open_notification_target(s, tx, clicked)
}

// A Dock reopen owns its own show/focus receipt. Share just the choice and
// the ledger read; a notification's focus action must not consume that receipt.
fn open_notification_target(s: &mut State, tx: &mut Tx, clicked: Option<String>) -> bool {
    if let Some(id) = clicked {
        s.open_when_listed = Some((id, std::time::Instant::now() + Duration::from_secs(10)));
        refresh_recent(s);
    }
    let Some((id, until)) = s.open_when_listed.clone() else { return false };
    if send_away::open_row(s, &id, tx) {
        s.open_when_listed = None;
        return true;
    }
    let row = s.recent.iter().find(|r| r.id == id).cloned().or_else(|| {
        let tip = recent_as_missions(s).into_iter().find(|m| m.mission_id == id || m.member_ids.contains(&id))?;
        s.recent.iter().find(|r| r.id == tip.mission_id).cloned()
    });
    if let Some(row) = row {
        s.open_when_listed = None;
        open_recent(s, row, tx);
        return true;
    }
    if std::time::Instant::now() >= until {
        s.open_when_listed = None;
    }
    false
}

fn land_recent(s: &mut State, tx: &mut Tx, now: f64) -> bool {
    // The list shows the moment it is read; its newest records warm behind it (ledger_warming.rs).
    let landed = match s.recents.take_answer() {
        Some(Ok((mut batch, owner_read))) => {
            if owner_read {
                s.mission_owners_known = true;
            } else {
                // A read that was outstanding while an owner was assigned
                // must not put back the old snapshot it started with.
                batch.mission_owners = s.mission_owners.clone();
                if !s.mission_owners_known {
                    for (id, owner) in s.people_panel.team["missionOwners"].as_object().into_iter().flatten() {
                        if let Some(owner) = owner.as_str() {
                            batch.mission_owners.entry(id.clone()).or_insert_with(|| owner.to_owned());
                        }
                    }
                }
                for row in &mut batch.rows {
                    if let Some(name) = batch.mission_owners.get(&row.id)
                        .and_then(|id| s.teammates.iter().find(|t| &t.id == id)).map(|t| &t.name)
                    { row.teammate = name.clone(); }
                }
            }
            Some(Ok(ledger_warming::stage(s, batch)))
        }
        Some(Err(words)) => Some(Err(words)),
        None => None,
    };
    let warmed = ledger_warming::take(s);
    if let Some(result) = landed {
        if let Some((_, ask)) = &mut s.pending_open_owner { *ask = false; }
        // The core's first read of the data folder has reached the window (`--startup-times`' first poll).
        startup_mark!(startup_times::FIRST_POLL);
        match result {
            Ok(mut batch) => {
                if (s.engine == Some(Kind::Native) || startup_engine_waiting(s)) && !s.engine_presentation_known {
                    for row in &mut batch.rows {
                        if s.recent.iter().any(|old| old.id == row.id && old.state == "running") {
                            row.state = "running".into();
                        }
                    }
                }
                // A turn that says nothing for a quarter of an hour looks over from its record's age alone. The engine knows.
                if let Some(known) = s.engine_presentation.as_ref().filter(|_| s.engine_presentation_known) {
                    for row in batch.rows.iter_mut().filter(|row| row.state == "completed" && known.running.contains(&row.id)) {
                        if let Some(summary) = batch.summaries.get_mut(&row.id).filter(|summary| summary.run_end.is_none()) {
                            summary.running = true;
                            row.state = "running".into();
                        }
                    }
                }
                home_panel::record_finishes(s, &batch.rows);
                teammate_faces::note_finished(s, &batch.rows, &batch.mission_owners, now);
                picker_limits::note_ended(s, &batch.rows);
                if !s.sidebar_query.text.trim().is_empty() && s.recent != batch.rows {
                    s.sidebar_search.look_again();
                }
                s.recent = batch.rows;
                s.resolved_model_names = locust_core::model_alias::resolved_model_names(batch.summaries.values());
                s.recent_route_keys = locust_core::recent_routes::recently_used_routes(&batch.summaries.values().cloned().collect::<Vec<_>>());
                s.ledger_summaries = batch.summaries.into();
                cloud_window::reconcile_uncertain_read(s);
                s.agent_setup_notes.history = s.agent_setup_notes.history.wrapping_add(1);
                let model_runs: Vec<_> = s.ledger_summaries.values()
                    .filter_map(locust_core::connectors_off::RetiredMission::from_summary)
                    .collect();
                s.models.update_retired(locust_core::connectors_off::retired_free_models(&model_runs));
                s.workroom_messages = batch.workroom_messages;
                s.handoff_glances.read(&s.workroom_messages, now);
                for row in &mut s.recent {
                    if let Some(title) = s.ledger_summaries.get(&row.id).and_then(|summary| locust_core::relay_title::history_title(summary, &s.workroom_messages)) {
                        row.title = title.clone();
                        if let Some(summary) = s.ledger_summaries.get_mut(&row.id) { summary.title = title; }
                    }
                }
                s.mission_owners = batch.mission_owners;
                land_pending_open_owner(s);
                s.relay_hop_cap = batch.relay_hop_cap;
                s.ledger_available = batch.local;
                s.recent_total = batch.total;
                s.recent_damage = batch.damage;
                s.recent_error = None;
                if crate::pages::is(s, crate::pages::Page::Missions) {
                    missions_screen::refresh_running(s);
                }
                if let Some(id) = s.import_dialog.open_after_import.take()
                    && let Some(row) = s.recent.iter().find(|r| r.id == id).cloned()
                {
                    open_recent(s, row, tx);
                }
            }
            // A failed read is not an empty history: what the last read brought stays, and the words say the list could
            // not be read (App.tsx:1536–1541).
            Err(words) => {
                if s.recent.is_empty() { s.ledger_available = false; }
                s.recent_error = Some(words);
            }
        }
        return true;
    }
    // If no already-asked history result exists, this explicit open asks
    // the existing list reader once. A failed read is never an automatic retry.
    if !s.recents.is_pending() && recent_owner_waiting(s)
        && s.pending_open_owner.as_ref().is_some_and(|(_, ask)| *ask)
    {
        if let Some((_, ask)) = &mut s.pending_open_owner { *ask = false; }
        refresh_recent(s);
    }
    // Parked finished panes serve a later press, not the view. Home and
    // Missions can use a newly held live line, so retain that redraw.
    warmed && s.parked_ledgers.iter().any(|pane|pane.snapshot.running)
}

#[cfg(test)]
thread_local! {
    static DATA_POLLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Sample the visual clock on paint frames. Only real data wakes go through
/// the conversation/engine/store poll below; the band is still a Live glyph fill.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    workroom_zoom::sync(s,tx);
    let data = tx.poll_for_data();
    s.only_words_arrived = false;
    if s.window_fallback.failed() {
        s.sidebar_search.clear();
        return data && poll_data(s, now, tx);
    }
    let stood = s.frame_clock;
    #[cfg(not(test))]
    if !s.demo && s.engine == Some(Kind::Native) {
        locust_core::chat_host::window_away(!s.window_focused || !tx.shown());
    }
    s.frame_clock = working_shimmer::on_step(now);
    if tx.shown() {
        if let Some(wake) = look::orb::tick(s, now) { tx.paint_after(wake); }
        if let Some(wake) = look::send_metal::tick(s, now) { tx.paint_after(wake); }
    }
    poll_find(s, now, tx);
    let mut changed = home_panel::poll_cover(s, tx);
    changed |= rail::poll(s, now, tx);
    changed |= messages::poll_plan_peek(s, now, tx);
    changed |= activity_drawers::poll_shell_output_copies(s, now, tx);
    thread_view::poll_plus_dip(s, now, tx);
    changed |= row_notices::poll(s, now, tx);
    let mut words = false;
    if data {
        // Read the updated org (including Snooze and Bring back) before
        // choosing the next expiry.
        let told = poll_data(s, now, tx);
        words = told && std::mem::take(&mut s.only_words_arrived);
        changed |= told && !words;
        changed |= sidebar::poll_snoozes(s, now, tx);
        changed |= scout_cards::poll_watch(s, now, tx);
    }
    changed |= conversation_search::poll(s, tx.shown());
    changed |= home_panel::poll_startup_boot(s, tx);
    if s.demo {
        return changed || words;
    }
    changed |= window_crash_notice::poll(s, tx);
    changed |= cloud_window::poll(s, cloud_window::FRAME_DRAWN.load(std::sync::atomic::Ordering::Acquire));
    changed |= s.handoff_glances.expire(now);
    changed |= teammate_faces::tick(s, now);
    let (drawn, more) = visual_tail(s, now, stood, changed || words, tx);
    // The arriving words and the live line's clock are drawn outside every finished row.
    if drawn && !changed && !more { tx.only_arrived(); }
    drawn
}

#[cfg(test)]
fn poll_visual_tail(s: &mut State, now: f64, stood: f64, changed: bool, tx: &mut Tx) -> bool {
    visual_tail(s, now, stood, changed, tx).0
}

// The production visual work after the non-demo data poll. The mounted
// idle audit also exercises this exact road with synthetic fixture data,
// without installing or calling account, cloud or ledger readers.
/// Whether the window is to be built again, and whether more than the live line's clock asks for it here.
fn visual_tail(s: &mut State, now: f64, stood: f64, mut changed: bool, tx: &mut Tx) -> (bool, bool) {
    cover_watch::observe(s, now, rune::last_input());
    s.bot_stage.set_awake(cover_watch::awake_until(s, now));
    let band_moving = turn_motion_drawn(s, tx) && (sidebar::shimmering_as_built(s) || live_word_moving(s));
    let bots = s
        .bot_stage
        .poll_with_band(now, s.reduced_motion.get(), s.window_focused && tx.shown(), band_moving, tx);
    changed |= bots;
    if changed
        && turn_motion_drawn(s, tx)
        && s.bot_stage.active_count() == 0
        && (!s.seen_live.is_empty() || s.flight.is_some())
        && let Some(wake) = working_shimmer::next_beat_wake(now)
    {
        tx.paint_after(wake);
    }
    if band_moving {
        if let Some(wake) = working_shimmer::next_step_wake(now, &mut s.band_wake) {
            tx.paint_after(wake);
        }
        if s.frame_clock != stood {
            s.peaks.stand(s.frame_clock);
        }
    } else {
        s.band_wake = None;
    }
    // ThreadItems.tsx:1029–1042 (3f8b2e0b2) reads the event's own time; while the scroller
    // clips it, there is no caption to redraw. Keep the last shown value so
    // the first poll on re-entry catches it up to wall time.
    if tx.shown() && s.view_memo.live_register().1 && s.live_clock_on_screen
        && let Some((shown, next)) = messages::live_clock_second(s)
    {
        changed |= s.live_clock_shown.replace(shown).is_some_and(|was| was != shown);
        if s.live_clock_wake != Some(shown + 1) {
            s.live_clock_wake = Some(shown + 1);
            tx.paint_after(next);
        }
    } else {
        s.live_clock_wake = None;
    }
    (changed, bots)
}

fn live_word_moving(s: &State) -> bool {
    s.view_memo.live_register().0 && s.live_word_on_screen
        && !s.stopping.is_pending() && messages::live_sweeping(s)
}

fn poll_data(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let before_known = s.engine_presentation_known;
    let before = s.engine_presentation.clone();
    let lost = engine_was_lost(s);
    let answer = if !s.demo { read_engine_presentation(s) } else { None };
    let presentation_changed = before_known != s.engine_presentation_known;
    let visible_changed = answer.as_ref().is_some_and(|answer|
        before.as_ref().is_none_or(|before| !answer.same_presentation(before)));
    // All consumers of this data pass see exactly the same generation. A
    // reply arriving during it owns the next data wake, not half this frame.
    s.engine_presentation_poll = true;
    let changed = poll_data_in_generation(s, now, tx, lost && answer.is_some()) | presentation_changed | visible_changed;
    s.engine_presentation_poll = false;
    s.only_words_arrived &= !presentation_changed && !visible_changed;
    changed
}

fn poll_data_in_generation(s: &mut State, now: f64, tx: &mut Tx, engine_is_back: bool) -> bool {
    #[cfg(test)]
    DATA_POLLS.with(|count| count.set(count.get() + 1));
    let engine = read_engine_presentation(s);
    #[cfg(any(test, target_os = "macos"))]
    let tray_changed = menu_bar::window::poll(s, now, tx);
    #[cfg(not(any(test, target_os = "macos")))]
    let tray_changed = false;
    if s.window_fallback.failed() {
        return tray_changed;
    }
    // Busy until this returns: work that runs on too long is written down as the window not answering.
    let _answering = locust_core::diagnostic_log::answering();
    let rail_flash = prompt_rail::poll(s, now, tx);
    let exchange_stopped = exchange_strip::poll(s);
    let folder_opened = header_menu::poll_folder_open(s) | desktop_open_ui::poll(s);
    let terminal_resumed = terminal_panel::poll_resume(s, tx) | terminal_panel::poll_workers(s);
    let deleted = sidebar::poll_deleting(s);
    let closing = quit_guard_dialog::poll_close(s, tx);
    let copy_removed = own_copies::poll_remove(s);
    let folders_applied = restored_folders_card::poll_apply(s) | restored_folders_card::poll_scan(s,tx);
    let approval_answered = approval_card::poll_replies(s);
    let record_saved = save_record::poll(s, tx);
    let copies_saved = handed_files::poll_copies(s, tx);
    pages::poll_folder_remotes(s);
    let text_attached = composer_wiring::poll_text_attachments(s);
    let file_opened = reply_actions::poll_file_open(s);
    let team_imported = people_panel::poll_team_import(s);
    let seen = team_imported | idle_teammate::poll_folder(s) | home_panel::mark_seen_if_looking(s) | tray_changed | rail_flash | exchange_stopped | folder_opened | terminal_resumed | approval_answered | deleted | closing | copy_removed | folders_applied | record_saved | copies_saved | text_attached | file_opened;
    if s.demo {
        return seen;
    }
    let mut changed = routines_panel::poll(s) | seen;
    changed |= live_handoff::poll(s, tx);
    changed |= home_panel::poll_templates(s);
    // The shared engine had stopped and was started again (E5): said once, where the window says what it is doing.
    if let Some(words) = locust_core::engine_api::api().notice() {
        s.status = words;
        s.status_tone = StatusTone::Muted;
        changed = true;
    }
    changed |= reference_chips::poll(s);
    let agent_changed = agents_section::poll(s);
    changed |= agent_changed;
    changed |= github_section::poll(s);
    changed |= skills_from_github::poll(s);
    changed |= claude_app_card::poll(s);
    changed |= settings_panel::poll_door(s);
    changed |= link_open::poll(s);
    changed |= folder_line_pick::poll(s, tx);
    changed |= named_project_send::poll(s, tx);
    changed |= remote_control_card::poll(s, now, tx);
    changed |= remote_mcp_card::poll(s);
    changed |= phone_section::poll_window(s, now, tx);
    changed |= your_account_section::poll(s, now, tx);
    changed |= settings_panel::sync_code_font(s, tx);
    let account_changed = agent_accounts_card::poll(s);
    changed |= account_changed;
    changed |= home_panel::update_whats_new(s, tx);
    changed |= usage_line::poll(s);
    changed |= usage_panel::poll(s);
    changed |= backup_section::poll(s);
    changed |= agent_card_ui::poll(s);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let limit_changed = take_limits(s) | picker_limits::take_ended(s, now_ms) | picker_limits::poll(s, now_ms, tx);
    changed |= limit_changed;
    if agent_changed || account_changed || limit_changed {
        changed |= refresh_carry_offer(s);
    }
    changed |= people_panel::poll_form_write(s, tx);
    changed |= people_panel::poll(s);
    changed |= people_panel::poll_voice_preview(s, tx);
    changed |= own_models_card::poll(s);
    changed |= key_card::poll(s);
    changed |= runtime_commands_ui::poll(s);
    failed_turn_cards::note_live(s);
    changed |= own_commands_ui::poll(s, tx);
    // The Mac stays awake while a turn runs, or always when the person asked it to (powerSaveBlocker).
    // Preserve the last count across loss of the engine's read connection.
    os_hosts::keep_awake(s.engine_presentation.as_ref().map_or(0, |answer| answer.running.len()), s.settings_panel.stay_awake);
    changed |= connectors_section::poll(s);
    changed |= issue_list::poll(s);
    changed |= attention_watch::poll(s);
    changed |= home_panel::poll_away(s);
    changed |= scout_cards::poll(s);
    changed |= background_runs::poll(s, now, tx);
    changed |= claude_cloud_panel::poll(s, now, tx);
    changed |= tag_send::poll(s);
    changed |= next_steps::poll(s, tx);
    changed |= open_pressed_notification(s, tx, notify::take_clicked());
    bench_opened(s);
    changed |= browser_panel::poll(s, tx);
    changed |= page_points_ui::poll(s);
    changed |= file_view_page::poll(s, tx);
    changed |= page_card_ui::poll(s, tx);
    changed |= step_pictures::poll_changed(s, now);
    changed |= pdf_pages_ui::poll_changed(s, now);
    changed |= changes_panel::poll(s, tx);
    changed |= turn_undo::poll(s, now, tx);
    changed |= edit_message::poll(s);
    changed |= commit_panel::poll(s);
    changed |= pull_request_chip::poll(s, tx);
    attention_watch::wake_finish(s, tx);
    changed |= pet_picks::poll(s);
    changed |= pet_faces::poll(s, tx);
    changed |= terminal_panel::poll(s);
    terminal_panel::wake_for_endings(s, tx);
    changed |= side_chat::poll(s);
    changed |= beside::poll(s, now, tx);
    changed |= review_changes::poll(s, now, tx);
    changed |= compare_view::poll_file_work(s);
    changed |= compare_view::poll_kept_opening(s, tx);
    changed |= compare_view::poll_in_place(s);
    changed |= compare_view::poll(s);
    compare_view::wake_draft_deadline(s,tx);
    changed |= compare_view::poll_kept_sources(s);
    changed |= tune_teammate::poll(s);
    changed |= setup_card::poll(s);
    changed |= room_screen::poll(s, tx);
    settings_panel::launch_update_service(s, tx);
    changed |= update_banner::poll(s, tx);
    changed |= chat_apps_section::poll_copy(s, tx);
    changed |= chat_apps_section::poll(s, tx);
    if let Some(feedback) = &s.copy_feedback {
        let remain = feedback
            .until
            .saturating_duration_since(std::time::Instant::now());
        if remain.is_zero() {
            s.copy_feedback = None;
            changed = true;
        } else {
            tx.wake_after(remain);
        }
    }
    changed |= sync_approvals(s);
    changed |= home_panel::sync_board_asks(s);
    // A turn started or ended outside this window's own send (the door, a carry-on): read the list again.
    let live = engine.as_ref().map(|answer| {
        let mut live = answer.running.clone();
        live.extend(answer.waiting.iter().map(|card| card.mission_id.clone()));
        live.sort();
        live.dedup();
        live
    });
    let live_changed = live.as_ref().is_some_and(|live| live != &s.seen_live);
    let started = locust_core::engine_api::take_conversation_starts();
    if started || live_changed {
        if let Some(live) = live { s.seen_live = live; }
        refresh_recent(s);
        if live_changed || engine_is_back {
            wake_ledger_pane(s, now, tx);
            room_screen::refresh(s);
        }
        changed = true;
    } else if engine.is_some() && s.unlisted_runs.read_again(&s.seen_live, &s.mission_owners, s.recents.is_pending(), now) {
        refresh_recent(s);
        changed = true;
    }
    if let Some(answer) = &engine
        && crate::pages::is(s, crate::pages::Page::Missions)
    {
        let running: std::collections::HashSet<_> = answer.running.iter().cloned().collect();
        if s.missions.running != running { s.missions.running = running; changed = true; }
    }
    if engine_is_back {
        // Recovery can have the same names but a settled ledger or new check.
        if !started && !live_changed { refresh_recent(s); }
        wake_ledger_pane(s, now, tx);
        if crate::pages::is(s, crate::pages::Page::Missions) {
            missions_screen::refresh_running(s);
        }
    }
    let mut watched_ids: Vec<String> = s.seen_live.clone();
    if let Some(pane) = &s.ledger {
        if let Some(cid) = &pane.conversation.conversation_id
            && !watched_ids.contains(cid)
        {
            watched_ids.push(cid.clone());
        }
        if !pane.snapshot.tip.is_empty() && !watched_ids.contains(&pane.snapshot.tip) {
            watched_ids.push(pane.snapshot.tip.clone());
        }
        for m in &pane.snapshot.turn_metas {
            if !watched_ids.contains(&m.mission_id) {
                watched_ids.push(m.mission_id.clone());
            }
        }
    }
    let relay_now = locust_core::engine_api::api().relay_live_state(&watched_ids);
    if relay_now != s.relay_live {
        s.relay_live = relay_now;
        wake_ledger_pane(s, now, tx);
        changed = true;
    }
    let root = mention_folder(s);
    if root != s.files_root {
        s.files_job.cancel();
        s.project_files.clear();
        s.files_partial = false;
        s.files_asked = None;
        s.files_root = root.clone();
    }
    if composer::at_query(&s.draft.text).is_some()
        && s.files_asked
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
        && let Some(root) = root
    {
        s.files_asked = Some(std::time::Instant::now());
        s.files_job
            .request(root, |root| composer::workspace_files::list(&root));
    }
    changed |= failed_turn_cards::ledger_reveal_answered(s);
    if let Some((paths, partial)) = s.files_job.take() {
        s.project_files = paths;
        s.files_partial = partial;
        changed = true;
    }
    if let Some((id, result)) = s.model_job.take() {
        let retry = runtime_commands_ui::model_retry_answered(s, &id);
        match result {
            Ok(models) => {
                changed |= s.models.replace_if_changed(id, models);
                if s.compare.composer_mode != compare_view::CompareComposerMode::Direct && s.compare.picks.is_empty() {
                    compare_view::ensure_default_picks(s);
                    if !s.compare.picks.is_empty() {
                        changed = true;
                        s.compare.model_menu = None;
                    }
                }
            }
            // App.tsx:2724–2727: a refused background catalogue read
            // keeps the old list and the account-default route available.
            Err(_) if retry => {}
            Err(error) => {
                changed |= s.models.replace_if_changed(id.clone(), Vec::new());
                if s.model_menu.as_ref() == Some(&id) {
                    changed = true;
                    s.status = error;
                    s.status_tone = StatusTone::Red;
                    s.model_menu = None;
                }
            }
        }
    }
    let stop_settled = !s.stopping.is_pending();
    if let Some((id, result)) = stop_settled.then(|| s.stopping.take()).flatten() {
        s.stopping_receipt_pending = false;
        changed = true;
        match result {
            Ok(_) => {
                // Electron App.tsx:6343–6352 keeps cancelling after the
                // IPC reply; only the run's terminal update ends it.
                s.stop_acknowledged = Some(id.clone());
                if s.own_turn.as_ref().is_some_and(|o| o.conversation == id) {
                    if s.ledger.is_none() {
                        s.waiting.cancel();
                        if let Some(f) = &s.flight
                            && let Some(c) = s.conversations.get_mut(&f.teammate_id)
                        {
                            c.turns.push(("Locust".into(), "Stopped".into()));
                        }
                        s.flight = None;
                    }
                    s.own_turn = None;
                    s.status = "Stop requested".into();
                    s.status_tone = StatusTone::Muted;
                } else if s.engine == Some(Kind::Native) {
                    s.status = "Stop requested".into();
                    s.status_tone = StatusTone::Muted;
                }
            }
            Err(error) => send_away::stop_failed(s, &id, error),
        }
    } else if s.stopping_receipt_pending && stop_settled {
        s.stopping_receipt_pending = false;
        let id = s.stopping_turn.clone().unwrap_or_default();
        send_away::stop_failed(s, &id, "Locust's engine did not answer.".into());
        changed = true;
    }

    if !s.model_job.is_pending() && s.load_error.is_none() && !request_native_thread_models(s, model_request()) {
        let id =
            selected_conversation(s).and_then(|(t, _)| t.runtime.as_ref().map(|_| t.id.clone()));
        if let Some(id) = id && !s.models.contains_key(&id) {
            if s.engine.is_some() && !s.demo && free_offer::failed_free_model(s).is_some() {
                request_models(s, id);
            } else if id != LEDGER_TARGET && s.engine != Some(Kind::Native) {
                runtime_commands_ui::model_retry_superseded(s);
                s.model_job.request(id, |id| {
                    let result = Engine::local().and_then(|e| e.list_models(Some(&id)));
                    (id, result)
                });
            }
        }
    }

    changed |= poll_team(s);

    // A covering page (such as Settings) still shows the pending flight in the sidebar
    // and running count. Only move its slot once settled, and never take it through
    // the active branch while covered: a receipt may arrive just after is_pending.
    let send_covered = s.send_origin.is_some() && !pages::is(s, pages::Page::Conversation);
    if send_covered && !s.sending.is_pending() {
        detach(s);
    }
    changed |= send_away::poll(s);
    changed |= review_action::poll_pair(s);
    if !send_covered && let Some(result) = s.sending.take() {
        changed = true;
        // A follow-up has no mark for the sidebar; its record still carries the press's own id.
        let phase = send_away::phase_id(s).map(str::to_owned);
        let origin = s.send_origin.take();
        let window_send_id = s.window_send_id.take().or(phase);
        // Drop a landed send result if its flight tag no longer matches the active conversation.
        let matches_active = s
            .flight
            .as_ref()
            .is_some_and(|f| active_matches(s, &f.teammate_id, f.conversation_id.as_deref()));
        if matches_active && let Some(id) = s.flight.as_ref().map(|f| f.teammate_id.clone()) {
            let message = s.flight.as_mut().and_then(|f| f.message.take());
            let flight_conv = s.flight.as_ref().and_then(|f| f.conversation_id.clone());
            let flight_header = s.flight.as_ref().and_then(|f| f.header.clone());
            let after = s.flight.as_ref().and_then(|f| f.after_tip.clone());
            match result {
                Ok(started) => {
                    s.turn_undo.resume_pick = None;
                    send_away::accepted_on_screen(s, &started);
                    send_away::named_project_admitted(s);
                    issue_list::reload_on_receipt(s);
                    if let Some((cid, expected_tid, expected_conv)) =
                        s.scout.in_flight_comment_card.take()
                        && expected_tid == id
                        && expected_conv == flight_conv
                    {
                        scout_cards::sent_comment(
                            s,
                            cid.clone(),
                            send_away::turn_of(&started),
                            id.clone(),
                        );
                        if s.scout
                            .composer_card
                            .as_ref()
                            .is_some_and(|(comp_cid, _, _)| comp_cid == &cid)
                        {
                            s.scout.composer_card = None;
                        }
                    }
                    edit_message::sent(s, &started.conversation_id);
                    send_away::settle_queue_on_screen(s);
                    s.queue_in_flight = None;
                    s.queue_originals.clear();
                    // The acknowledged start replaces only its own temporary queue address.
                    let from = match &origin {
                        Some(origin) => origin.queue_key.clone(),
                        None => queue_key_now(s),
                    };
                    if let Some(from) = from {
                        send_away::queue_receipt(s, &from, &started);
                    }
                    let same_conv =
                        flight_conv.as_deref() == Some(started.conversation_id.as_str());
                    if flight_conv.is_none()
                        && let Some(origin) = &origin
                        && conversation_draft_key(s).as_ref() == Some(&origin.draft_key)
                    {
                        promote_draft(s, &origin.draft_key, &started.conversation_id);
                    }
                    if let Some(origin) = &origin { send_away::cloud_admitted_on_screen(s, origin, &started); }
                    let use_ledger =
                        s.ledger_available || s.ledger.is_some() || s.engine == Some(Kind::Native);
                    s.own_turn = if !same_conv {
                        Some(OwnTurn {
                            conversation: started.conversation_id.clone(),
                            tip: Some(started.conversation_id.clone()),
                            before: None,
                        })
                    } else if !use_ledger || after.is_some() {
                        Some(OwnTurn {
                            conversation: started.conversation_id.clone(),
                            tip: None,
                            before: after.clone(),
                        })
                    } else {
                        None
                    };
                    if use_ledger {
                        // Use the header and tip captured when the send was initiated, never another conversation's pane.
                        let header = flight_header
                            .or_else(|| s.teammates.iter().find(|t| t.id == id).cloned());

                        if let Some(header) = header {
                            if let Some(conversation) = s.conversations.get_mut(&id) {
                                conversation.conversation_id =
                                    Some(started.conversation_id.clone());
                                if let Some(message) = &message {
                                    conversation.turns.push(("You".into(), message.clone()));
                                }
                            }
                            begin_ledger(
                                s,
                                started.conversation_id.clone(),
                                message.unwrap_or_default(),
                                header.clone(),
                                after,
                                tx,
                            );
                            s.flight = Some(Flight {
                                teammate_id: id,
                                conversation_id: Some(started.conversation_id),
                                header: Some(header),
                                after_tip: None,
                                message: None,
                            });
                        } else {
                            tracking_error(s, &id, "Teammate is no longer in the team.");
                        }
                    } else if let Some(index) = target_index(s, &id) {
                        if let Some(conversation) = s.conversations.get_mut(&id) {
                            conversation.conversation_id = Some(started.conversation_id.clone());
                            if let Some(message) = message {
                                conversation.turns.push(("You".into(), message));
                            }
                            if let Some(flight) = s.flight.as_mut() {
                                flight.conversation_id = Some(started.conversation_id);
                            }
                            set_status(s, &id, "Working…", StatusTone::Green);
                            request_reply(s, &id, Duration::ZERO);
                            if s.selected == index {
                                tx.scroll_to_bottom("messages");
                            }
                        } else {
                            tracking_error(s, &id, "Conversation is no longer available.");
                        }
                    }
                }
                Err(error) => {
                    // A refused send may be the runner finding the conversation's folder gone: the chip looks again.
                    thread_view::forget_run_folders();
                    s.edit.sending = false;
                    if let Some(origin) = &origin { send_away::queue_refused(s, origin, send_away::unconfirmed(&error)); }
                    s.scout.in_flight_comment_card = None;
                    let stop_pressed = s.stop_when_named.take().is_some();
                    if origin.is_some() && send_away::unconfirmed(&error) {
                        send_away::remember_unconfirmed_stop(s, window_send_id, stop_pressed);
                        if let Some(row) = s.queue_in_flight.take() {
                            let originals = std::mem::take(&mut s.queue_originals);
                            composer_wiring::keep_unacknowledged(s, row, originals);
                        } else if let Some(origin) = &origin {
                            send_away::hold_unanswered_on_screen(s, origin);
                        }
                        s.decision_press = None;
                        refresh_recent(s);
                        set_status(s, &id, &send_away::unconfirmed_note(&error), StatusTone::Red);
                    } else {
                        if let Some(message) = message {
                            let requeued = requeued_after_busy(s, &error);
                            match &origin {
                                // Its words are the queue's or the card's again, and the pick is for them.
                                Some(origin) if requeued => send_away::give_back_pick(s, origin, true),
                                Some(origin) => {
                                    send_away::return_draft(s, origin, &error);
                                    if flight_conv.is_none() && s.queue_in_flight.is_none()
                                        && s.decision_press.is_none() && !send_away::words_stayed(s)
                                        && send_away::ordinary_start(s)
                                    {
                                        send_away::remember_first_refusal(s, origin, send_away::attempt_on_screen(s));
                                    }
                                }
                                None if requeued => {}
                                None => restore_failed_draft(s, message),
                            }
                        }
                        // A refused Resume had taken the pick too.
                        if origin.is_none() && let Some((who, pick)) = s.turn_undo.resume_pick.take() {
                            s.picks.entry(who).or_insert(pick);
                        }
                        s.send_refusal = Some(error.clone());
                        if s.draft_return_note == s.send_refusal {
                            // Said beside the box the words are back in, and only there.
                            s.status.clear();
                        } else {
                            set_status(s, &id, &error, StatusTone::Red);
                        }
                    }
                    if let Some(origin) = &origin {
                        send_away::named_project_refused(s, origin, &error);
                        send_away::cloud_refused_on_screen(s, origin, &error);
                    }
                    if id == LEDGER_TARGET && s.ledger.is_none() && pages::is(s, pages::Page::Conversation) {
                        // It never became a conversation, so there is none to stand in: back where it was typed. While
                        // its flight still says whose box is on screen: without it the words just put back are lost.
                        pages::show(s, pages::Page::Home);
                    }
                    s.flight = None;
                    if let Some(pane) = s.ledger.as_mut() {
                        if pane.worker.is_none()
                            && let Some(id) = &pane.conversation.conversation_id
                        {
                            pane.worker = Some(native::session_for(
                                pane.dir.clone(),
                                id.clone(),
                                pane.header.folder.as_deref(),
                            ));
                        }
                        pane.due = 0.0;
                        tx.wake_after(Duration::ZERO);
                    }
                }
            }
        } else {
            s.scout.in_flight_comment_card = None;
        }
    }

    // The start on screen was answered or left: an earlier refused one from the same place comes back now.
    changed |= send_away::deliver_held(s);

    if stop_press_ui::named(s) {
        changed = true;
    }

    if import_dialog::poll(s) {
        changed = true;
    }

    if land_recent(s, tx, now) {
        changed = true;
        auto_names::look(s);
    }
    changed |= auto_names::poll(s);
    home_panel::history_landed(s);
    changed |= send_away::reconcile_unconfirmed_stops(s);

    if let Some(result) = s.opening.take() {
        changed = true;
        let id = s.opening_teammate.take();
        let conv = s.opening_conversation.take();
        // Drop an opening result if its conversation tag no longer matches the active view.
        if let Some(id) = id
            && s.ledger.is_none()
            && active_matches(s, &id, conv.as_deref())
        {
            s.flight = Some(Flight {
                teammate_id: id.clone(),
                conversation_id: conv,
                header: None,
                after_tip: None,
                message: None,
            });
            land_reply(s, &id, result, tx);
        }
    }
    if let Some(result) = s.waiting.take() {
        changed = true;
        let target = s.waiting_target.take();
        // Drop a waiting result if a ledger opened or its conversation tag no longer matches.
        if s.ledger.is_none()
            && let Some(id) = s.flight.as_ref().map(|f| f.teammate_id.clone())
            && let Some(flight_conv) = s.flight.as_ref().map(|f| f.conversation_id.clone())
            && target.as_ref().is_none_or(|(t_id, t_conv)| {
                t_id == &id
                    && (flight_conv.is_none() || flight_conv.as_deref() == Some(t_conv.as_str()))
            })
            && active_matches(s, &id, flight_conv.as_deref())
        {
            land_reply(s, &id, result, tx);
        }
    }

    changed |= voice_panel::tick(s, now, tx);
    // Words of the arriving reply are told apart from every other change: with nothing else, finished rows stand.
    let read = ledger_tick(s, now, tx);
    let words = read && std::mem::take(&mut s.only_words_arrived);
    changed |= read && !words;
    changed |= settings_panel::tick_face_legend(s, now, tx);
    changed |= crate::composer_wiring::poll_queue_io(s, tx);
    changed |= crate::composer_wiring::poll_queues(s, tx);
    changed |= handoff_divider::refresh_preview(s, now, tx);
    changed |= runtime_commands_ui::poll_model_retries(s, now, tx);
    // Words that read the clock in whole minutes ("3m ago", "resets in 2h", a put-away row coming back) rode on the
    // band's rebuilds while anything worked. They keep that, once a minute, only while a band or sweep is drawn: a
    // window at rest still asks for no wakes, and its labels were never live at rest.
    if turn_motion_drawn(s, tx) && (sidebar::shimmering_as_built(s) || live_word_moving(s)) {
        let wall = label_wall_seconds(now);
        let minute = (wall.floor() as i64).div_euclid(60);
        changed |= s.ages_minute.replace(minute).is_some_and(|was| was != minute);
        if let Some(wake) = working_shimmer::next_grid_wake(wall, 1.0 / 60.0, &mut s.minute_wake) {
            tx.wake_after(wake + MINUTE_LATE);
        }
    }
    phone_section::mirror_desk(s);
    #[cfg(any(test, target_os = "macos"))]
    menu_bar::window::sync_badge(s);
    s.only_words_arrived = words && !changed;
    changed || words
}

/// Whether a running turn's motion (the orb, the live word's sweep, a working row's band) is drawn: while any of the
/// window shows, in front or behind another app's window beside an editor, and motion is wanted. Hidden, minimised or
/// wholly covered it holds and asks for no frames (Big Brother's change 1, 26 Nov: a still live line reads as hung).
fn turn_motion_drawn(s: &State, tx: &Tx) -> bool {
    tx.shown() && !s.reduced_motion.get()
}

/// The app is quitting (⌘Q, the Dock, logout): macOS may end the process once the quit hooks return, before `main`
/// gets to wait. So the turns are asked to stop and their cancelled records waited for here, bounded, or a quit leaves
/// ledgers with no ending that read as running.
static WINDOW_HANDLE: std::sync::OnceLock<rune::WindowHandle> = std::sync::OnceLock::new();

fn save_window_bounds() {
    if cfg!(test) || HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some(handle) = WINDOW_HANDLE.get() else { return };
    let Some(place) = handle.placement() else { return };
    let Some(store) = locust_core::native::store() else { return };
    let _ = locust_core::window_bounds::write_saved_window_file(
        &store.root().join("window-bounds.json"),
        &saved_record(&place),
    );
}

/// What window-bounds.json keeps: Electron's `getNormalBounds()` is in points, and rune's placement is in pixels.
fn saved_record(place: &rune::WindowPlacement) -> locust_core::window_bounds::SavedWindow {
    locust_core::window_bounds::saved_in_points(place.position, place.content_size, place.scale, place.maximized)
}

/// Electron's `createWindow`: `openingPlacement(saved, every display's workArea, the primary's workAreaSize)`. The
/// screens come primary first (`screen_work_areas`); with none known, one 1920x1080 screen, as before.
fn launch_placement(
    saved: Option<&locust_core::window_bounds::SavedWindow>,
    screens: &[locust_core::window_bounds::Rect],
) -> locust_core::window_bounds::OpeningPlacement {
    use locust_core::window_bounds::{Rect, Size, opening_placement};
    let guess = [Rect { x: 0, y: 0, width: 1920, height: 1080 }];
    let screens = if screens.is_empty() { &guess[..] } else { screens };
    opening_placement(saved, screens, Size { width: screens[0].width, height: screens[0].height })
}

/// Each screen's work area (Electron's `display.workArea`), the primary first: on a Mac, NSScreen's `visibleFrame`.
#[cfg(target_os = "macos")]
fn screen_work_areas() -> Vec<locust_core::window_bounds::Rect> {
    let Some(mtm) = objc2::MainThreadMarker::new() else { return Vec::new() };
    let screens = objc2_app_kit::NSScreen::screens(mtm);
    let Some(primary) = screens.iter().next().map(|s| s.frame().size.height) else { return Vec::new() };
    screens
        .iter()
        .map(|s| {
            let v = s.visibleFrame();
            locust_core::window_bounds::work_area_from_bottom_up([v.origin.x, v.origin.y, v.size.width, v.size.height], primary)
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn screen_work_areas() -> Vec<locust_core::window_bounds::Rect> {
    Vec::new()
}

static QUEUE_QUIT_FAILURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn flush_queue_before_exit(s: &mut State, tx: &mut Tx) {
    if let Err(why) = composer_wiring::flush_queue_for_quit(s, tx) {
        eprintln!("{why}");
        if !cfg!(test) {
            *QUEUE_QUIT_FAILURE.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
        }
    }
}

// The queue and a background receipt share Electron's existing six-second
// local checkpoint budget (index.ts:11519–11536), not six seconds each.
fn flush_local_receipts_before_exit(s: &mut State, tx: &mut Tx) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
    flush_queue_before_exit(s, tx);
    if let Err(why)=settings_panel::flush_for_quit(s,deadline){
        eprintln!("{why}");
        if !cfg!(test) {QUEUE_QUIT_FAILURE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);}
    }
    if let Err(why) = people_panel::flush_form_write_for_quit(s, deadline) {
        eprintln!("{why}");
        if !cfg!(test) {QUEUE_QUIT_FAILURE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);}
    }
    if let Err(why) = background_runs::flush_for_quit(s, deadline) {
        eprintln!("{why}");
        if !cfg!(test) {
            QUEUE_QUIT_FAILURE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);
        }
    }
}

fn on_quit(s: &mut State, tx: &mut Tx) {
    flush_local_receipts_before_exit(s, tx);
    #[cfg(any(test, target_os = "macos"))]
    if s.quit_guard.tray.is_some() {
        // A close handled by the tray never calls on_close. Do that teardown once on
        // actual app quit, even if the main window is currently hidden.
        let was_visible = menu_bar::window::dispose(s);
        clear_closing_window(s, was_visible);
    }
    // The cloud computer's owner stops taking requests; nothing here waits on a remote call.
    cloud_window::close(s);
    // Voice typing's owner refuses new work and drops a late answer; nothing waits on the network.
    voice_panel::dispose(s);
    // An explicit app quit can skip the window's on_close. Stop its terminal
    // host (including late creates) at this real before-quit hook as well.
    terminal_panel::dispose(s);
    save_window_bounds();
    os_hosts::release_awake();
    // Claude Code's Remote Control server ends with Locust, waited for.
    remote_control_card::dispose();
    remote_mcp_card::dispose();
    your_account_section::dispose(s);
    phone_section::dispose(s);
    // A test's window quitting must not stop the turns of the other tests running beside it in this process (a
    // window test's on_quit stopped another's queued run seconds after it started); each test stops its own.
    if cfg!(test) {
        stop_this_windows_turns(s);
    } else {
        locust_core::agents::dispose_probes();
        let engine = locust_core::engine_api::api();
        engine.shut_down();
        // index.ts:11606-11609 on main: a quit that could not write its checkpoint exits 1.
        if let Err(why) = engine.shutdown_receipt() {
            quit_to_install::record_failed_quit();
            eprintln!("{why}");
            window_crash_notice::close();
            std::process::exit(1);
        }
    }
    window_crash_notice::close();
}

/// In a test, what quitting stops: only the turn of the conversation this window has open, waited for, never another
/// test's beside it (each test's engine guard stops what is left when it ends).
fn stop_this_windows_turns(s: &State) {
    let api = locust_core::engine_api::api();
    let mine: Vec<String> = api.running().into_iter().filter(|id| api.owns(id) && s.ledger.as_ref().is_some_and(|p| p.snapshot.tip == *id || p.conversation.conversation_id.as_deref() == Some(id.as_str()))).collect();
    for id in &mine {
        let _ = api.stop(id);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while mine.iter().any(|id| api.running().contains(id)) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

fn clear_closing_window(s: &mut State, save_attention: bool) {
    // Fix: cancelled handles never land; clear their flight and visible status too.
    s.team.cancel();
    s.recents.cancel();
    s.sidebar_search.clear();
    s.flight = None;
    detach(s);
    // Closing a window is not navigation. Preserve existing shutdown authority, not hidden pollers.
    s.detached_sends.clear();
    s.send_refusals.clear();
    s.first_send_refusals.clear();
    s.draft_return_note = None;
    s.ledger = None;
    s.ledger_history = None;
    s.thread_away = false;
    s.prompt_rail.reset();
    s.status.clear();
    s.status_tone = StatusTone::Muted;
    // Electron terminal-host dispose: end every tab and bang command before the window is gone.
    // Only this close/quit boundary waits for owned PTYs; ordinary opens run off the window frame.
    terminal_panel::dispose(s);
    if save_attention {
        home_panel::save_attention(s);
    }
    #[cfg(target_os = "macos")]
    browser_mac::dispose();
}

fn on_close(s: &mut State, tx: &mut Tx) {
    #[cfg(any(test, target_os = "macos"))]
    if s.quit_guard.tray.is_some() && rune::quitting() {
        return; // on_quit already did the real teardown for this window.
    }
    flush_local_receipts_before_exit(s, tx);
    clear_closing_window(s, true);
    your_account_section::dispose(s);
    phone_section::dispose(s);
    save_window_bounds();
    // Native turns live in this process: ask each to stop now and let a background thread watch them write their
    // cancelled records. The UI thread does not wait; `main` waits after the window is gone. Not in a test: the turns
    // of the other tests beside it in this process are not this window's to stop.
    if cfg!(test) {
        stop_this_windows_turns(s);
    } else {
        locust_core::agents::dispose_probes();
        locust_core::engine_api::api().shut_down();
    }
}

/// The agent line, plus what native cannot yet run: "runs in Locust for now".
fn agent_line(s: &State, teammate: &Teammate) -> String {
    if s.engine == Some(Kind::Native) && !native::supported(teammate) {
        format!("{} · runs in Locust for now", agent(teammate))
    } else {
        agent(teammate)
    }
}

fn agent(teammate: &Teammate) -> String {
    let runtime = teammate
        .runtime
        .as_deref()
        .map(engine::runtime_name)
        .unwrap_or("Agent");
    // The account's own default is the runtime's name alone, as every route is spelled (the screens say less, 0.723).
    match teammate.model.as_deref().filter(|m| *m != locust_core::models::ACCOUNT_DEFAULT) {
        Some(model) => format!("{runtime} · {}", model.rsplit('/').next().unwrap_or(model)),
        None => runtime.into(),
    }
}

fn mode_word(mode: &str) -> &str {
    match mode {
        "ask" => "Ask",
        "plan" => "Plan",
        "accept-edits" => "Edit",
        "approve-each" => "Approve each action",
        "auto" => "Auto",
        native::IN_LOCUST => "Locust for now",
        other => other,
    }
}

/// A reply link's ink and underline: the reply's own text colour, underlined at Electron's 45% (shell.css:16484
/// `.lc-link`, whose blue design Quiet does not have: KNOWN-DIFFERENCES, 6 Dec 2026; COLIN-ASKS row 37).
fn reply_link_ink(p: &Palette) -> (Color, Color) {
    (p.text, p.text.alpha(0.45))
}

/// Inline code: words in regular-weight mono at 0.92em (`.lc-code--inline`, shell.css:1858, there in
/// `--lc-text-secondary`) in the ink of the client that wrote them (`Palette::for_client`, 27 Dec 2026), on a light wash
/// of the text's own colour, so it reads as part of the sentence on any ground (Colin, 24 Dec 2026). Electron draws a
/// filled `--lc-diff-surface` box with a border, which over Liquid glass is a dark hole in the line.
fn markdown_style(p: &Palette) -> MarkdownStyle {
    let t = look::tokens(p.dark);
    MarkdownStyle::neutral(p.dark)
        .text(p.text)
        .muted(p.muted)
        .link(reply_link_ink(p).0)
        .link_underline(reply_link_ink(p).1)
        .inline_code_bg(p.text.alpha(if p.dark { 0.09 } else { 0.06 }))
        .inline_code_text(p.code)
        .inline_code_pad(type_::INLINE_CODE_PAD)
        .inline_code_font(type_::REPLY_INLINE_CODE_SCALE, type_::INLINE_CODE_WEIGHT)
        .code_block(p.raised, p.hairline)
        .syntax_theme(look::code_ink::code_theme(p.dark, t.color("text-secondary")))
        .rule(p.hairline)
        .body_font(type_::BODY)
}

/// The page the main pane shows.
fn page_shown(s: &State) -> pages::Page {
    s.page
}

/// The same shell class that removes the ordinary button words in the
/// workroom header (App.tsx:9366–9371, shell.css:7890–7894).
fn workroom_wide_viewer(s:&State)->bool {
    if !terminal_panel::shown_in_workroom(page_shown(s)) {return false;}
    let browser_open=crate::invariants::lock(&s.browser.host).open;
    s.terminal.open || browser_open || changes_panel::in_slot(s)
}

/// Compact's viewer and inspector are out of row flow (shell.css:9789–9796,
/// 9835–9842). The matching reservation is made once by the workroom above.
fn compact_side_drawer(pane:El,compact:bool,p:&Palette)->El {
    if !compact {return pane;}
    let mut pane=pane.pin(None,Some(0.0),Some(0.0),Some(0.0)).raise();
    for shadow in look::controls::Look::of(p).t.shadows("shadow-drawer") {pane=pane.box_shadow(shadow);}
    pane
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    look::configure_fonts(&s.settings_panel.settings, settings_panel::fonts_preview_mounted(s));
    phone_section::observe_system_theme(s,cx.system_dark());
    startup_mark!("first_view");
    // Digits refer only to the mode menu this build actually draws.
    let _ = s.mode_digit_menu.replace(None);
    // What this build derives more than once is derived once (view_memo.rs); emptied when the build returns.
    let _memo = s.view_memo.open();
    // The sidebar says so as it draws a shimmering title (`ViewMemo::drew_shimmer`); none drawn, none shimmers.
    s.view_memo.set_shimmer(false);
    s.scout.watch_drawn.set(0);
    // Electron's main.tsx:25 installs the pointer/keyboard modality before any component handles a key.
    cx.focus_on_activation_keys();
    // Electron main.tsx:28–29,58,85,101–103: replace the app, rather than
    // laying glass over it. There must be no underlying input, button,
    // accessibility node or on-layout job owned by the covered page.
    if s.elsewhere_cover.covered {
        cx.set_titlebar(window_glass::standard_titlebar());
        return elsewhere_cover::view(s, &Palette::new(s.appearance.unwrap_or_else(|| cx.system_dark())));
    }
    #[cfg(test)]
    s.window_fallback.throw_if_asked();
    s.reduced_motion.set(cx.is_reduced_motion());
    s.bot_stage.begin_frame();
    let _pet_frame = s.pet_faces.begin_frame(s.data.as_ref().map(|store| store.root()));
    look::faces::set_plush(s.settings_panel.settings.plush);
    // The same scale receipt drives the physical frame and every drawn
    // titlebar-height anchor. A headless Chrome simulation has a leading
    // inset too; a real non-Mac native frame does not.
    s.chrome_leading.set(cx.titlebar_inset());
    s.chrome_zoom.set(if cfg!(target_os="macos") || s.mac_glass || s.chrome_leading.get()>0.0 {
        cx.view_zoom()
    } else {1.0});
    // The lights move for the glass whatever page is open, and move back
    // to the approved Standard origin at 100% (mac-glass.ts `apply`).
    if let Some(titlebar) = window_glass::liquid_titlebar(s) {
        cx.set_titlebar(titlebar);
    } else if s.chrome_zoom.get()!=1.0 {
        cx.set_titlebar(window_glass::drawn_titlebar(s));
    }
    if s.icon_gallery {
        return look::gallery::icons_view(s.appearance.unwrap_or_else(|| cx.system_dark()));
    }
    if s.gallery {
        return look::gallery::view(s.appearance.unwrap_or_else(|| cx.system_dark()));
    }
    let p = window_glass::page_palette(s, s.appearance.unwrap_or_else(|| cx.system_dark()));
    terminal_panel::observe_theme(s,&p);
    // SplashApp.tsx:66–79 mounts only BootScreen; shell.css:19876–19888
    // centers its own bezel on transparent ground, outside the workroom.
    if pages::is(s, pages::Page::Boot) {
        return home_panel::boot_view_ui(s, &p);
    }
    // Every `.help` tooltip in Electron's drawn tooltip's look, fading in (look/tooltip.rs).
    cx.help_look(look::tooltip::look(p.dark));
    // The rail at 1199 points or less unless the person chose (layout.ts resolveLayout).
    // Read only which side of the line the window is on, so resizing re-runs this only when it crosses it.
    let width = match s.layout_pref.as_str() {
        "compact" | "wide" => 0.0,
        _ => cx
            .layout_with("app-body", |r| if r[2] <= rail::COMPACT_MAX_WIDTH { 0.0 } else { f32::MAX })
            .unwrap_or(f32::MAX),
    };
    let compact = rail::compact_for(&s.layout_pref, width);
    s.layout_compact.set(compact);
    if let Some(single) = cx.layout_with("app-window", |r| if r[2] <= 760.0 { 1.0 } else { 0.0 }) {
        // shell.css:6554–6561. This is the window media query, not the width of the card.
        s.home.starter_single_column.set(single > 0.0);
    }
    if pages::is(s, pages::Page::Home) {
        // Electron shell.css:23992–24026: the viewport's height, not the remaining pane under the cover.
        s.home.short_window.set(cx.layout_with("app-window", |r| r[3] <= 860.0).unwrap_or(false));
        // Usage folds at 740px, independently of the 860px Home cover rules.
        s.home.usage_chip.set(cx.layout_with("app-window", |r| r[3] <= 740.0).unwrap_or(false));
    }
    terminal_panel::read_command_cap(s, cx);
    let sidebar = if compact { rail::rail(s, &p) } else { sidebar(s, &p) };
    let flyout_top = if compact {
        s.rail_open.as_ref().and_then(|id| cx.layout(&format!("rail-{id}"))).map(|r| r[1])
    } else {
        // The wide sidebar's faces open the same card (Sidebar.tsx `railEnter` on `.lc-faces__one`).
        s.rail_open.as_ref().and_then(|id| cx.layout(&format!("teammate-{id}"))).map(|r| r[1])
    };
    let page = page_shown(s);
    let home_with_composer = page == pages::Page::Home && composer_target(s).is_some();
    // The box stays under a comparison (App.tsx:11066): it asks every column, or carries on the conversation one became.
    let compare_with_composer = s.load_error.is_none() && compare_view::on_screen(s).is_some() && composer_target(s).is_some();
    let mut thread = match page {
        pages::Page::Changes => changes_panel::view(s, &p),
        pages::Page::Routines => routines_panel::view(s, &p),
        pages::Page::Boot => unreachable!("Boot is drawn before the workroom"),
        pages::Page::Board => home_panel::board_view_with_viewport(
            s, &p, cx.layout_with("app-window", |r| r[3]).unwrap_or(0.0),
        ),
        // With a conversation to send in, Home is drawn inside the thread column, above its message box.
        pages::Page::Home if home_with_composer => thread_view_with_layout(s, &p, Some(cx)),
        pages::Page::Home => home_panel::home_view(s, &p),
        pages::Page::Settings => settings_panel::view(s, &p),
        pages::Page::Team => people_panel::view(s, &p),
        pages::Page::Benchmarks => benchmarks_panel::view(s, &p),
        pages::Page::Missions => {
            let sidebar = if s.layout_compact.get() { window_glass::rail_width(s) } else { window_glass::sidebar_width(s) };
            let narrow = missions_screen::narrow(
                cx.layout_with("missions-rows", |r| r[2]),
                cx.layout_with("app-window", |r| r[2]),
                sidebar,
                &look::controls::Look::of(&p),
            );
            missions_screen::view_with_viewport(s, &p, narrow, cx.layout_with("app-window", |r| r[3]).unwrap_or(0.0))
        }
        pages::Page::Compare if compare_with_composer =>
            thread_view_with_layout(s, &p, Some(cx)),
        pages::Page::Compare => compare_view::view(s, &p),
        pages::Page::Rooms => room_screen::view(s, &p),
        pages::Page::Conversation => thread_view_with_layout(s, &p, Some(cx)),
    };
    // App.tsx:10758 keeps the keychain diagnostic in the main pane regardless
    // of screen. Workroom's own column mounts it immediately before the composer.
    let outside_composer = page != pages::Page::Conversation && !home_with_composer && !compare_with_composer;
    let pane_note = outside_composer && s.keychain_asking;
    let pane_receipts = outside_composer.then(|| row_notices::view(s, &p)).flatten();
    if page == pages::Page::Conversation {
        // The same column with the bar open or closed: a new one would be a new scroller, and opening Find would throw a
        // reader who had scrolled up back to the bottom.
        thread = col()
            .key("conversation-column")
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .children(thread_find_bar(s, &p))
            .child(thread.key("thread-column"));
    }
    // The conversation keeps room for its message box; side panels (terminal, beside, viewer) shrink first.
    // The terminal shows on the workroom only, at its share of the window (App.tsx:11144, shell.css:7885-7887); in the
    // compact layout it floats over the right edge, and the conversation keeps clear of it (shell.css:9816).
    let terminal_shown = s.terminal.open && terminal_panel::shown_in_workroom(page_shown(s));
    let browser_shown = terminal_panel::shown_in_workroom(page_shown(s))
        && crate::invariants::lock(&s.browser.host).open;
    let changes_shown = changes_panel::in_slot(s);
    // App.tsx:11398–11400 holds the toggle on other screens without
    // drawing Activity there. Only a shown conversation has a run to inspect.
    let rail_width = window_glass::rail_width(s);
    let inspector = (!changes_shown && pages::is(s, pages::Page::Conversation))
        .then(|| if cx.view_zoom()>1.0 && compact
            && cx.layout_with("app-window",move |r|r[2]-rail_width<688.0).unwrap_or(false) {
                inspector_panel::panel_with_tabs(s, &p, true)
            } else {inspector_panel::panel(s,&p)}).flatten();
    // App.tsx:11168–11180: a refusal gives way to Browser/Terminal, unlike a successful FileViewer.
    // A draft attachment may be opened from Home, without changing the draft
    // or treating an earlier conversation's viewer as that attachment.
    let home_attachment_view=pages::is(s,pages::Page::Home)
        && s.file_view_draft.is_some()
        && s.file_view_draft==crate::composer_wiring::conversation_draft_key(s)
        && s.file_view.as_ref().is_some_and(|(target,_)|s.attached.contains(&target.path));
    let file_viewer_shown = (pages::is(s, pages::Page::Conversation) && s.compare.file_column.is_none()
        || compare_view::column_viewer_shown(s) || home_attachment_view) && reply_actions::viewer_in_slot(s);
    let wide_viewer = terminal_shown || browser_shown || changes_shown;
    let window = if wide_viewer || file_viewer_shown || inspector.is_some() {
        cx.layout_with("app-window", |r| r[2])
    } else { None };
    // App.tsx:9371 and shell.css:7885–7887,9807–9842. One width
    // from the viewport; the wide .has-viewer.has-changes wins, then
    // the ordinary viewer, then Activity's own width. Compact drawers
    // are absolute and reserve precisely one matching content inset.
    // A zoomed logical viewport can be smaller than Electron's fixed 520pt
    // viewer minimum. Keep both panes usable instead of drawing the viewer
    // across the rail and reducing the workroom to zero. At 100% retain the
    // original CSS clamp, including its normal compact behavior.
    let zoomed_panes = (cx.view_zoom() > 1.0 && compact).then(|| {
        window.map(|w| (w - window_glass::rail_width(s)).max(0.0))
    }).flatten();
    let fit_drawer = |width: f32| zoomed_panes.map_or(width, |available| {
        // The mounted 2.0736 case has a usable 238pt thread. Keep the
        // nominal viewer whenever it leaves at least that much (~240pt);
        // otherwise make room. Don't widen an already usable narrow box
        // simply to avoid its existing under-row wrapping.
        if available - width >= 240.0 {width} else {width.min(available - 380.0_f32.min(available * 0.5))}
    });
    let compact_inset = if !compact {
        None
    } else if wide_viewer {
        Some(fit_drawer(terminal_panel::panel_width(window)))
    } else if file_viewer_shown {
        Some(fit_drawer(reply_actions::viewer_width(window)))
    } else if inspector.is_some() {
        Some(fit_drawer(look::tokens(p.dark).px("inspector-width")))
    } else { None };
    // shell.css:7885–7887,9816–9818: the Changes width is reserved once,
    // even in compact. The thread takes the remaining width.
    // App.tsx:11144–11146,11398–11400 can mount Terminal and Activity
    // together after Ctrl+I. The normal workroom flex child has min-width:0
    // (shell.css:563–567): both side panels keep their widths even there.
    let reserve_two_panes = terminal_shown && inspector.is_some() && !s.layout_compact.get();
    // Keep the mounted screen at the same path when a keychain warning comes
    // and goes. App.tsx:10758 adds a sibling, not a new parent of the screen.
    let mut thread = col().grow(1.0).h_full()
        .min_w(if changes_shown || reserve_two_panes || file_viewer_shown || zoomed_panes.is_some() { 0.0 } else { 380.0 })
        // The permanent zero-height lane holds the conditional diagnostic
        // without renaming the screen's scroll and input seats.
        .child(col().key("conversation-delete-error-lane").children(sidebar::delete_error_view(s, &p)))
        .child(if pane_note || pane_receipts.is_some() { thread.grow(1.0).min_h(0.0) } else { thread })
        .children(pane_receipts)
        .children(outside_composer.then(||home_panel::workspace_notice_view(s,&p)).flatten())
        .children(crate::keychain_note::view(pane_note, p.dark).map(|note| note.shrink_weight(0.0)));
    if let Some(inset)=compact_inset {
        thread=thread.pr(inset);
    }
    // A side panel, the terminal or the sidebar taking or giving back room re-wraps the reply at once, as Electron does
    // (.lc-inspector and its neighbours have no transition, shell.css:9320). Sliding every line from its old place while
    // the scroll place jumps emptied the reply until the lines came home. The panel itself keeps its own entrance.
    let reply_width = cx.layout_with("messages", |r| r[2]);
    let thread = if thread_view::reply_rewraps(s, reply_width) { thread.instant_changes() } else { thread };
    let thread = pages::pane(s, thread, cx);
    let mut right = row().key("app-panes").grow(1.0).h_full().min_w(0.0).fill(window_glass::pane_ground(s, &p)).child(thread);
    let browser = if browser_shown {
        if zoomed_panes.is_some() {
            browser_panel::view_with_width(s, &p, Some(fit_drawer(terminal_panel::panel_width(window))))
        } else {
            browser_panel::view(s, &p)
        }
    } else { None };
    if let Some(browser) = browser {
        // BrowserPanel.tsx:202 mounts .lc-viewer; its parent's
        // .has-changes sets the same viewport clamp as Terminal.
        let width=fit_drawer(terminal_panel::panel_width(window));
        let browser=browser.w(width).min_w(width).max_w(width).shrink_weight(0.0);
        right=right.child(compact_side_drawer(browser,compact,&p));
    }
    if terminal_shown {
        let terminal = if zoomed_panes.is_some() {
            terminal_panel::view_with_width(s, &p, fit_drawer(terminal_panel::panel_width(window)))
        } else {
            terminal_panel::view_in(s, &p, window)
        };
        right = right.child(terminal);
    }
    // App.tsx:11180 and the following alternatives put the file first.
    // Terminal and Browser are independent siblings at :11144–11167.
    if !file_viewer_shown && let Some(beside) = beside_panel(s, &p) {
        right = right.child(beside);
    }
    if let Some(side) = side_chat::panel(s, &p) {
        right = right.child(side);
    }
    if !file_viewer_shown && let Some(review) = review_changes::panel(s, &p) {
        right = right.child(review);
    }
    if changes_shown {
        // .has-changes sets the same clamp as the wide Terminal viewer.
        right = right.child(compact_side_drawer(changes_panel::beside_view(s, &p, fit_drawer(terminal_panel::panel_width(window)), cx),compact,&p));
    } else if let Some(inspector) = inspector {
        let inspector = if zoomed_panes.is_some() { inspector.w(fit_drawer(look::tokens(p.dark).px("inspector-width"))).min_w(0.0) } else { inspector };
        right = right.child(compact_side_drawer(inspector,compact,&p));
    }
    if file_viewer_shown {
        // SheetView's scroll frame is capped by the whole viewport, not the remaining pane.
        let height = cx.layout_with("app-window", |r| r[3]);
        if let Some(viewer) = reply_actions::viewer_in_window(s, &p, window, height) {
            let viewer = if zoomed_panes.is_some() { viewer.w(fit_drawer(reply_actions::viewer_width(window))).min_w(0.0) } else { viewer };
            right = right.child(viewer);
        }
    }
    if !file_viewer_shown && let Some(bg) = background_runs::view(s, &p) {
        right = right.child(bg);
    }
    if !file_viewer_shown && let Some(cloud) = claude_cloud_panel::beside(s, &p) {
        right = right.child(cloud);
    }
    // App.tsx:7235,9372–9381 (3f8b2e0b2): title chrome counts live runs independent of sidebar
    // filters. Keep counting the window's live conversation projection even while a
    // search, face, or source filter hides those conversations in the Sidebar.
    let running = sidebar::recent_missions(s).iter().filter(|m| m.phase == "running").count();
    // Electron App.tsx:9518, organizationPolicy.tsx:11–14 (3f8b2e0b2):
    // a broken policy is an alert above the workroom, even outside Settings.
    // Keep the pane path stable when the alert appears or is withdrawn.
    let policy_alert = thread_view::apart(|| locust_core::org_policy::current().error.map(|words| {
        text(words).key("workroom-policy-alert").role("alert")
            .font(look::type_::BODY).color(look::tokens(p.dark).color("amber-text"))
            .w_full().wrap().pretty_lines()
    }));
    let right = col().key("app-workroom").grow(1.0).min_w(0.0).min_h(0.0).h_full()
        .child(col().key("workroom-policy-lane").w_full().children(policy_alert)
            // Beside the sidebar (App.tsx:10760-10798), never across the glass panel it stands on.
            .children(restored_folders_card::card(s, &p))
            .children(backup_section::restore_notice_banner(s, &p))
            .children(update_banner::restart_notice_banner(s, &p))
            .children(window_crash_notice::view(s, &p)))
        .child(right.min_h(0.0).shrink());
    let mut body = row()
        .key("app-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(sidebar)
        .child(right);
    if s.chrome_zoom.get()!=1.0 {
        // Even an overflowing decorative drawing (e.g. the wide sidebar's
        // negative-margin SVG wordmark) must stay below the native bar.
        // This clip also bounds actual hit targets. Keep the 100% tree.
        body=body.clip_rounded(look::shape::MAC_CHROME_BODY_CLIP);
    }
    if let Some(top) = flyout_top
        && let Some(card) = rail::flyout(s, &p, top - window_glass::titlebar_height(s))
    {
        body = body.child(card);
    }
    let side_width = if compact { window_glass::rail_width(s) } else { window_glass::sidebar_width(s) };
    let mut app = window_glass::window_ground(col().key("app-window").w_full().h_full(), s, &p)
        .children(window_glass::liquid_panel(s, &p, side_width))
        .child(rail::title_bar(s, &p, running))
        .children(remote_mcp_card::card(s, &p))
        .children(background_runs::header_badge(s, &p))
        .child(body)
        .children(runtime_commands_ui::model_retry_mount(s));
    if !compact {
        // The sidebar's Conversation source list, open (sidebar.rs `source_menu_layer`).
        app = app.children(sidebar::source_menu_layer(s, &p));
    }
    if context_menu::is_open(s) {
        // The right-click menu over everything, kept inside the window (context_menu.rs, ContextMenu.tsx placeMenu).
        let win = cx.layout("app-body").map(|r| (r[0] + r[2], r[1] + r[3])).unwrap_or((f32::MAX, f32::MAX));
        if let Some(anchor) = context_menu::project_anchor(s) {
            // Where the button is now, in a list that may be scrolled.
            let at = cx.window_layout(anchor).map(|r| (r[0] + r[2], r[1] + r[3]));
            let measured = cx.layout(&context_menu::panel_key(s)).map(|r| (r[2], r[3]));
            app = app.children(context_menu::view_at(s, &p, win, measured, at));
        } else {
            let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
            app = app.children(context_menu::view(s, &p, win, measured));
        }
    }
    if home_panel::splash_shown(s) {
        app = app.child(home_panel::splash_layer(s, &p));
    }
    // Reduce Motion: a dialog and its dim are simply there (look/motion.rs `rises_in`, `dims_in`).
    let still = s.reduced_motion.get();
    if s.usage_panel.open {
        app = app.child(usage_panel::layer(s, &p));
    }
    if s.keyboard_sheet.open {
        app = app.child(
            // The sheet's own sizing box keeps the 32 points (keyboard_sheet.rs `view_on`), so the scrim keeps none.
            dialog_scrim("keyboard-sheet", s, &p).padding(0.0).child(
                keyboard_sheet::view(s, &p)
                    .modal(true, |s: &mut State| s.keyboard_sheet.open = false),
            ),
        );
    }
    app = app.children(routines_panel::dialog_layer(s, &p));
    app = app.children(people_panel::teammate_dialog(s, &p));
    if s.people_panel.share_card_open {
        app = app.child(
            dialog_scrim("team-card", s, &p).child(look::motion::rises_in(people_panel::share_card_dialog(s, &p), still)),
        );
    }
    app = app.children(setup_card::layer(s, &p));
    // App.tsx:11709 draws it in the shell, not in the pane: its dim covers the sidebar too, from under the title bar.
    app = app.children(tune_teammate::view(s, &p));
    if s.save_record.open {
        app = app.child(
            dialog_scrim("save-record", s, &p).child(
                look::motion::rises_in(save_record::view(s, &p), still)
                    .modal(true, |s: &mut State| s.save_record.open = false),
            ),
        );
    }
    if s.import_dialog.open {
        app = app.child(
            dialog_scrim("import", s, &p).child(
                look::motion::rises_in(import_dialog::view(s, &p), still)
                    .modal(true, crate::import_dialog::close),
            ),
        );
    }
    if s.scout.invite_open {
        app = app.child(
            dialog_scrim("scout-invite", s, &p).child(
                look::motion::rises_in(scout_cards::invite_dialog(s, &p), still).modal(true, |s: &mut State| {
                    s.scout.invite_open = false;
                    s.scout.invite_message = None;
                }),
            ),
        );
    }
    app = app.children(cloud_window::setup_layer(s, &p));
    if s.feedback_dialog.open {
        app = app.child(
            dialog_scrim("feedback", s, &p).child(
                look::motion::rises_in(feedback_dialog::view(s, &p), still)
                    .modal(true, crate::feedback_dialog::close),
            ),
        );
    }
    if s.group_settings.open {
        app = app.child(
            dialog_scrim("group-settings", s, &p).child(
                look::motion::rises_in(group_settings_dialog::view(s, &p), still)
                    .modal(true, crate::group_settings_dialog::close),
            ),
        );
    }
    if s.quit_guard.open {
        app = app.child(
            dialog_scrim("quit-guard", s, &p).child(
                look::motion::rises_in(quit_guard_dialog::view(s, &p), still)
                    .modal(true, |s: &mut State| s.quit_guard.open = false),
            ),
        );
    }
    if s.palette_open {
        app = app.child(command_palette::palette_scrim_below(
            s,
            command_palette::palette_scrim_for(&p, s.reduced_motion.get()).child(command_palette(s, &p).modal(true, |s: &mut State| s.palette_open = false)),
        ));
    }
    // A folded card, another conversation, a menu: a page's web view goes the moment its card does.
    page_card_ui::built(s, |key| cx.layout(key));
    app
        // Locust taps you on the shoulder only while its window is elsewhere (attention.ts shouldNotify).
        .on_window_focus(|s: &mut State, focused: bool, _tx: &mut Tx| {
            s.window_focused = focused;
            if !focused { terminal_panel::clear_active_announcement(s); }
            #[cfg(not(test))]
            if !s.demo && s.engine == Some(Kind::Native) {
                locust_core::chat_host::window_away(!focused || !_tx.shown());
            }
            // Back from a sign-in window: its row offers the button again and the agents are asked again.
            if focused {
                settings_panel::window_focused(s);
                agents_section::window_focused(s, std::time::Instant::now());
                commit_panel::window_focused(s);
                // A folder deleted or added while the window was away: the chip and the title look again.
                thread_view::forget_run_folders();
            }
        })
}

/// `.lc-scrim` (shell.css:10661-10672): the dim a dialog sits on, keyed `dialog-scrim-<name>` so a test can tell the
/// dialog's inside from the window behind it. It lies "below the title bar, not over it" (`inset:
/// var(--lc-titlebar-height) 0 0 0`), is `--lc-overlay-scrim`, and blurs the page by `--lc-scrim-blur`, in every look.
/// The dialog itself holds the keyboard (`.modal`, Electron's `useModal`).
///
/// "Never taller than the window" (`.lc-dialog`, shell.css:10707-10708): `max-width` and `max-height: calc(100% -
/// var(--lc-space-8))`, half of it kept on each side. A column, so a dialog that says `.shrink().min_h(0.0)` gives way in
/// height, and one that says `.w_full()` takes the width there is.
fn dialog_scrim(name: &str, s: &State, p: &Palette) -> El {
    let l = look::controls::Look::of(p);
    look::motion::dims_in(col().key(format!("dialog-scrim-{name}")), s.reduced_motion.get())
        .pin(Some(0.0), Some(window_glass::titlebar_height(s)), Some(0.0), Some(0.0))
        .padding(l.t.px("space-8") / 2.0)
        .fill(l.c("overlay-scrim"))
        .backdrop_blur(l.t.px("scrim-blur"))
        .center()
}

// Only the selected runtime may supply a display name: IDs can overlap across agents.
fn model_chip_name<'a>(id: &'a str, current: Option<&'a engine::Models>) -> &'a str {
    current
        .and_then(|a| a.models.iter().find(|m| m.id == id))
        .map(|m| m.name.as_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(id)
}

#[cfg(any(test, feature = "tooling"))]
/// `--bench-conversation <id>`: the real app over the data `HOME` and `LOCUST_NATIVE_DATA` name, opening that
/// conversation, for a fair measurement beside Electron showing the same one (scripts/bench-pair.mjs).
static BENCH_CONVERSATION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
#[cfg(any(test, feature = "tooling"))]
/// Where the bench says the conversation opened (`<out>.opened`): proof the measured window showed it.
static BENCH_OPENED: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Writes the bench's proof once the conversation it was asked to open is on screen, with how many items it shows.
#[cfg(any(test, feature = "tooling"))]
fn bench_opened(s: &State) {
    let (Some(id), Some(path)) = (BENCH_CONVERSATION.get(), BENCH_OPENED.get()) else { return };
    if path.exists() {
        return;
    }
    if let Some(pane) = s.ledger.as_ref().filter(|p| !p.loading && p.conversation.conversation_id.as_deref() == Some(id.as_str())) {
        let _ = std::fs::write(path, serde_json::json!({"conversation": id, "items": pane.items.len(), "teammate": pane.header.name}).to_string());
    }
}

/// A build without the tooling runs no bench: nothing to prove.
#[cfg(not(any(test, feature = "tooling")))]
fn bench_opened(_: &State) {}

#[cfg(any(test, feature = "tooling"))]
#[derive(Default)]
struct BenchOptions {
    conversation: String,
    snap: Option<std::path::PathBuf>,
    tree: Option<std::path::PathBuf>,
    now: Option<chrono::DateTime<chrono::Utc>>,
    assume_live: bool,
}

#[cfg(any(test, feature = "tooling"))]
static BENCH_REPLAY: std::sync::OnceLock<BenchOptions> = std::sync::OnceLock::new();

#[cfg(any(test, feature = "tooling"))]
fn bench_now() -> Option<chrono::DateTime<chrono::Utc>> {
    BENCH_REPLAY.get().and_then(|replay| replay.now)
}

/// The conversation `--bench-headless` replays reads at the replay's clock, and as live when it says so.
#[cfg(any(test, feature = "tooling"))]
fn bench_replay(worker: locust_core::ledger::Session, id: &str) -> locust_core::ledger::Session {
    match BENCH_REPLAY.get().filter(|replay| replay.conversation == id) {
        Some(replay) => worker.with_headless_replay(replay.now, replay.assume_live),
        None => worker,
    }
}

/// A build without the tooling replays nothing: the reader as it is.
#[cfg(not(any(test, feature = "tooling")))]
fn bench_replay(worker: locust_core::ledger::Session, _: &str) -> locust_core::ledger::Session {
    worker
}

/// A build without the tooling has no replay clock: always the wall clock.
#[cfg(not(any(test, feature = "tooling")))]
fn bench_now() -> Option<chrono::DateTime<chrono::Utc>> {
    None
}

#[cfg(any(test, feature = "tooling"))]
fn parse_bench(
    args: &[String],
    headless: bool,
) -> Result<(std::path::PathBuf, Duration, BenchOptions), String> {
    let mut out = None;
    let mut seconds = 30_u64;
    let mut options = BenchOptions::default();
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().filter(|value| !value.is_empty() && !value.starts_with("--"))
            .ok_or_else(|| format!("{flag} requires a value"));
        match flag.as_str() {
            "--bench" if !headless => out = Some(value()?.into()),
            "--bench-headless" if headless => out = Some(value()?.into()),
            "--bench-conversation" => {
                let id = value()?;
                if !locust_core::ledger::safe_id(id) {
                    return Err("--bench-conversation requires a conversation id".into());
                }
                options.conversation.clone_from(id);
            }
            "--bench-seconds" => {
                seconds = value()?.parse().map_err(|_| "--bench-seconds requires a positive integer")?;
                if seconds == 0 {
                    return Err("--bench-seconds must be positive".into());
                }
            }
            "--snap" if headless => options.snap = Some(value()?.into()),
            "--tree" if headless => options.tree = Some(value()?.into()),
            "--now" if headless => {
                options.now = Some(value()?.parse().ok().and_then(chrono::DateTime::from_timestamp_millis)
                    .ok_or("--now requires valid Unix milliseconds")?);
            }
            "--assume-live" if headless => options.assume_live = true,
            _ => return Err(format!("unsupported benchmark argument: {flag}")),
        }
    }
    if headless && options.conversation.is_empty() {
        return Err("--bench-headless requires --bench-conversation <id>".into());
    }
    Ok((out.ok_or("benchmark output path is required")?, Duration::from_secs(seconds), options))
}

#[cfg(any(test, feature = "tooling"))]
fn bench_options(args: &[String]) -> Result<(std::path::PathBuf, Duration), String> {
    let (out, duration, options) = parse_bench(args, false)?;
    if !options.conversation.is_empty() {
        let _ = BENCH_CONVERSATION.set(options.conversation);
    }
    Ok((out, duration))
}

#[cfg(any(test, feature = "tooling"))]
fn benchmark_app(spec: AppSpec<State>) -> App<State> {
    App::new(spec).chrome(WINDOW_CHROME)
}

#[cfg(any(test, feature = "tooling"))]
fn run_bench(args: &[String], process_start: std::time::Instant) {
    let (out, duration) = bench_options(args).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    // Without a conversation: no setup, poll, key handlers or live scenes, so no engine or ledger access. With one: the
    // real app's setup and poll over the data the environment names, opening that conversation as a person would.
    if BENCH_CONVERSATION.get().is_some() {
        let _ = BENCH_OPENED.set(out.with_extension("opened"));
    }
    let spec = if BENCH_CONVERSATION.get().is_some() {
        AppSpec {
            setup: Some(setup),
            poll: Some(poll),
            fonts: look::BASE_FONTS,
            families: look::families_for(&locust_core::workspace_settings::startup_code_font(None)),
            ..AppSpec::new(
                "Locust — benchmark",
                (1100.0, 780.0),
                || {
                    let mut state = State::default();
                    let id = BENCH_CONVERSATION.get().cloned().unwrap_or_default();
                    state.open_when_listed = Some((id, std::time::Instant::now() + Duration::from_secs(60)));
                    state
                },
                view,
            )
        }
    } else {
        AppSpec::new(
            "Locust — benchmark",
            (1040.0, 720.0),
            || {
                let mut state = State::default();
                team_scene(&mut state);
                state
            },
            view,
        )
    };
    // With a conversation it is the window people have, glass included: what stands behind the page costs time too.
    let real = BENCH_CONVERSATION.get().is_some();
    let app = if real { main_window_look(App::new(spec)) } else { benchmark_app(spec) }
        .args(Vec::<String>::new())
        .accessory()
        .open_inactive()
        // Behind every other window, where WebKit paints nothing: a picture of a web page needs it in sight.
        .macos_window(rune::MacWindowOptions::default().level(if std::env::var_os("LOCUST_BENCH_IN_SIGHT").is_some() { 0 } else { -1 }))
        .on_window(move |window| {
            #[cfg(target_os = "macos")]
            if real { browser_mac::attach(window); }
            #[cfg(not(target_os = "macos"))]
            let _ = window;
        })
        .window_options(rune::WindowOptions {
            click_through: true,
            ..if real { window_glass::window_options(std::env::consts::OS) } else { Default::default() }
        });
    let handle = app.handle();
    let mut recorded = false;
    app.on_frame_drawn(move |_| {
        if recorded {
            return;
        }
        recorded = true;
        // Rune calls this after queue.present and first-frame GPU completion, never
        // for skipped/occluded frames. This is a host observation, not scanout time.
        let ms = process_start.elapsed().as_secs_f64() * 1000.0;
        let result = serde_json::to_vec(&serde_json::json!({"first_frame_ms": ms}))
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&out, bytes));
        if let Err(error) = result {
            eprintln!("cannot write {}: {error}", out.display());
            std::process::exit(1);
        }
        let handle = handle.clone();
        std::thread::spawn(move || {
            std::thread::sleep(duration);
            handle.quit();
        });
    })
    .run();
}

#[cfg(any(test, feature = "tooling"))]
fn bench_headless_state() -> State {
    let mut state = State::default();
    if let Some(id) = BENCH_CONVERSATION.get() {
        state.open_when_listed = Some((id.clone(), std::time::Instant::now() + Duration::from_secs(60)));
    }
    state
}

#[cfg(any(test, feature = "tooling"))]
fn bench_capture_ready(s: &State) -> bool {
    static OPENED_AT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let opened = matches!((BENCH_CONVERSATION.get(), s.ledger.as_ref()), (Some(id), Some(pane))
        if !pane.loading && pane.conversation.conversation_id.as_ref() == Some(id));
    // The opened marker is written during poll, while the new page can still be invisible.
    // Let the window's entrance transition settle over the same frozen ledger prefix.
    opened && OPENED_AT.get_or_init(std::time::Instant::now).elapsed() >= Duration::from_secs(1)
}

#[cfg(any(test, feature = "tooling"))]
/// `--bench-headless <out.json> --bench-conversation <id> [--bench-seconds n]`: the real app's setup, poll and view
/// over the data the environment names, opening that conversation as `--bench-conversation` does, with no window at
/// all (speed-2: measured while the Mac is in use, nothing on its screen). A `rune::Runtime` is stepped on the wall
/// clock at 60 Hz; each frame builds, lays out and paints the view, everything but the GPU. Writes `setup_ms`,
/// `first_frame_ms`, `listed_ms` (the row was listed and the open began) and `opened_ms`, each from process start,
/// once the conversation shows or the time runs out.
fn run_bench_headless(args: &[String], process_start: std::time::Instant) {
    let (out, duration, replay) = parse_bench(args, true).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    let _ = BENCH_CONVERSATION.set(replay.conversation.clone());
    HEADLESS.store(true, std::sync::atomic::Ordering::Relaxed);
    let opened = out.with_extension("opened");
    let _ = std::fs::remove_file(&opened);
    let _ = BENCH_OPENED.set(opened.clone());
    let mut snapshot = rune::tooling::Args::parse_from(vec!["--scale".into(), "1".into()]);
    snapshot.snap.clone_from(&replay.snap);
    snapshot.tree.clone_from(&replay.tree);
    let _ = BENCH_REPLAY.set(replay);
    if snapshot.snap.is_some() || snapshot.tree.is_some() {
        let spec = AppSpec {
            setup: Some(setup),
            poll: Some(poll),
            ..AppSpec::new("Locust — headless replay", (1100.0, 780.0), bench_headless_state, view)
        };
        rune::tooling::headless_until(benchmark_app(spec), snapshot, duration, bench_capture_ready);
        let result = serde_json::json!({"opened_ms": process_start.elapsed().as_secs_f64() * 1000.0});
        if let Err(error) = std::fs::write(&out, result.to_string()) {
            eprintln!("cannot write {}: {error}", out.display());
            std::process::exit(1);
        }
        return;
    }
    let ms = || process_start.elapsed().as_secs_f64() * 1000.0;
    let mut rt = rune::Runtime::new(bench_headless_state(), view, (1100.0, 780.0), rune::Env::new(true, 2.0));
    rt.poll = Some(poll);
    let waker: Waker = Arc::new(|| {});
    rt.set_live_waker(waker.clone());
    setup(&mut rt.state, waker);
    let setup_ms = ms();
    let (mut first_frame_ms, mut listed_ms, mut opened_ms, mut frames) = (None, None, None, 0_u64);
    let end = std::time::Instant::now() + duration;
    let mut last = std::time::Instant::now();
    while std::time::Instant::now() < end && opened_ms.is_none() {
        let now = std::time::Instant::now();
        rt.frame((now - last).as_secs_f64());
        last = now;
        frames += 1;
        first_frame_ms.get_or_insert_with(ms);
        // The row was found in the list and the open began (`open_pressed_notification`).
        if listed_ms.is_none() && rt.state.open_when_listed.is_none() {
            listed_ms = Some(ms());
        }
        if opened.exists() {
            opened_ms = Some(ms());
        }
        std::thread::sleep(Duration::from_millis(16).saturating_sub(now.elapsed()));
    }
    let result = serde_json::json!({
        "setup_ms": setup_ms, "first_frame_ms": first_frame_ms, "listed_ms": listed_ms, "opened_ms": opened_ms,
        "frames": frames,
    });
    if let Err(error) = std::fs::write(&out, result.to_string()) {
        eprintln!("cannot write {}: {error}", out.display());
        std::process::exit(1);
    }
    std::process::exit(0);
}

/// Locust's door when this window serves it itself: only when it could not join the shared engine (E4).
static DOOR: std::sync::OnceLock<locust_core::door::Door> = std::sync::OnceLock::new();
/// A snapshot, video or script: it never opens the door.
static HEADLESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Set when the window was started with `--scene`: it draws a made-up scene, never the computer it runs on.
static SCENE_RUN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The host for a door request, captured on the window thread before dispatch. Transport errors must not
/// masquerade as a successful reply with all switches off (LocustMcpSettings.tsx:18–29).
pub(crate) type DoorRequest = Arc<dyn Fn(locust_core::engine_api::DoorChange) -> Result<locust_core::door::State, String> + Send + Sync>;

#[cfg(test)]
thread_local! {
    /// A test's own door. Capture its worker-safe host on the test thread; never touch the real door in these tests.
    pub(crate) static TEST_DOOR: std::cell::RefCell<Option<DoorRequest>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn door_request() -> Option<DoorRequest> {
    TEST_DOOR.with_borrow(Clone::clone)
}

#[cfg(not(test))]
pub(crate) fn door_request() -> Option<DoorRequest> {
    use locust_core::engine_api::DoorChange;
    if locust_core::engine_api::shared() {
        Some(Arc::new(|change| locust_core::engine_api::api().door(change)))
    } else {
        let door = DOOR.get()?;
        Some(Arc::new(move |change| Ok(match change {
            DoorChange::Load => door.load(),
            DoorChange::Read => door.state(None),
            DoorChange::Enabled(on) => door.set_enabled(on),
            DoorChange::OwnMode(on) => door.set_own_mode(on),
            DoorChange::Conversations(on) => door.set_conversations(on),
            DoorChange::EditorAnswers(on) => door.set_editor_answers(on),
        })))
    }
}

/// Open the door as the person left it, once the window is on the native engine: the shared engine serves it, or,
/// when it could not be joined, this window does, as before E4.
#[cfg(not(test))]
fn open_door() {
    if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if !locust_core::engine_api::shared() && DOOR.get().is_none() {
        let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if let Ok(door) = locust_core::door::Door::local(&exe) {
            let _ = DOOR.set(door);
        }
    }
    if let Some(request) = door_request() {
        if let Some(why) = match request(locust_core::engine_api::DoorChange::Load) {
            Ok(state) => state.message,
            Err(why) => Some(why),
        } {
            eprintln!("Locust's door: {why}");
        }
    }
}

/// Tests never open a door.
#[cfg(test)]
fn open_door() {}

/// Your phone, listening again if the person left it on; never in a headless run.
fn open_phone() {
    if !HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        phone_section::open();
    }
}

/// `--seed-from-electron` and `--check-history <folder>` (Cutover 1), which print and end the process: the exit code, or None for any other start.
fn cutover_flag(args: &[String], out: &mut dyn std::io::Write) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("--seed-from-electron") => Some(seed_from_electron(out)),
        Some("--check-history") => Some(check_history(args.get(2).map(String::as_str), out)),
        // Which build this is, "0.883.0 (1a2b3c4d)" or "0.883.0 (dev)": a print and nothing else.
        Some("--version") => Some(writeln!(out, "{}", locust_core::build_info::line()).map_or(1, |()| 0)),
        _ => None,
    }
}

/// Reads a folder of Electron's conversation files (a COPY of `mission-ledger`) with the Rust ledger reader and says,
/// by reason, every file it refused, found damaged or read with no turns. Writes nothing; exit 1 only when the folder
/// is missing or cannot be listed.
fn check_history(folder: Option<&str>, out: &mut dyn std::io::Write) -> i32 {
    let Some(folder) = folder else {
        let _ = writeln!(out, "Say which folder: --check-history <a copy of mission-ledger>");
        return 1;
    };
    let done = match locust_core::history_check::check_history(std::path::Path::new(folder)) {
        Ok(done) => done,
        Err(why) => {
            let _ = writeln!(out, "{why}");
            return 1;
        }
    };
    let _ = writeln!(out, "Files read: {}. Read whole with turns: {}.", done.files(), done.read_whole);
    for (why, names) in &done.findings {
        let _ = writeln!(out, "{why}: {}", names.len());
        for name in names {
            let _ = writeln!(out, "  {name}");
        }
    }
    0
}

/// Copies Electron's current files into the Rust data folder (LOCUST_NATIVE_DATA, or the default one) again, the old
/// copies moved aside, and says what it did.
fn seed_from_electron(out: &mut dyn std::io::Write) -> i32 {
    let store = match locust_core::store::Store::local() {
        Ok(store) => store,
        Err(why) => {
            let _ = writeln!(out, "The Rust data folder could not be used: {why}");
            return 1;
        }
    };
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let done = match store.reseed_from_electron(&stamp) {
        Ok(done) => done,
        Err(why) => {
            let _ = writeln!(out, "{why}");
            return 1;
        }
    };
    let _ = writeln!(out, "Seeded {} from {}.", store.root().display(), store.electron().display());
    let list = |names: &[String]| if names.is_empty() { "none".to_owned() } else { names.join(", ") };
    let _ = writeln!(out, "Copied: {}", list(&done.copied));
    if let Some(aside) = &done.aside {
        let _ = writeln!(out, "Moved aside into {}: {}", aside.display(), list(&done.moved_aside));
    }
    let _ = writeln!(out, "Already the same: {}", list(&done.unchanged));
    for (name, why) in &done.skipped {
        let _ = writeln!(out, "Not copied: {name}: {why}");
    }
    0
}

/// Every named scene `--scene` can start from (picture-lock.sh and electron-refs.mjs render through these). The
/// picture tests hold LOCKED to this table, so a name can never draw a different scene than the one its test locks.
#[cfg(any(test, feature = "tooling"))]
pub(crate) const SCENES: &[(&str, fn(&mut State))] = &[
    ("kit", kit_scene),
    ("kit-light", kit_light_scene),
    ("icons", icons_scene),
    ("icons-light", icons_light_scene),
    ("cloud-computers", cloud_window::computers_scene),
    ("cloud-computers-light", cloud_window::computers_light_scene),
    ("cloud-setup", cloud_window::setup_scene),
    ("cloud-setup-light", cloud_window::setup_light_scene),
    ("browser", browser_panel::scene),
    ("browser-light", browser_panel::light_scene),
    ("terminal", terminal_panel::scene),
    ("terminal-light", terminal_panel::light_scene),
    ("undo", changes_panel::undo_scene),
    ("undo-light", changes_panel::undo_light_scene),
    ("commit", commit_panel::scene),
    ("commit-light", commit_panel::light_scene),
    ("commit-done", commit_panel::done_scene),
    ("changes", changes_panel::scene),
    ("changes-light", changes_panel::light_scene),
    ("reviews-handed", reviews_handed_scene),
    ("reviews-save", reviews_save_scene),
    ("reviews-live", reviews_live_scene),
    ("live-thinking", live_thinking_scene),
    ("live-shell", live_shell_scene),
    ("live-read", live_read_scene),
    ("live-subagent", live_subagent_scene),
    ("live-stopping", live_stopping_scene),
    ("live-limit", live_limit_scene),
    ("live-after-send", live_after_send_scene),
    ("thread-rich", thread_rich_scene),
    ("thread-pictures", thread_pictures_scene),
    ("reply-link-pictures", reply_link_pictures_scene),
    ("reply-links", reply_links_scene),
    ("reply-links-light", reply_links_light_scene),
    ("thread-rich-open", thread_rich_open_scene),
    ("thread-rich-open-light", thread_rich_open_light_scene),
    ("thread-rich-light", thread_rich_light_scene),
    ("thread-busy-164", scenes::thread_busy_164_scene::dark),
    ("thread-busy-164-light", scenes::thread_busy_164_scene::light),
    ("thread-next", thread_next_scene),
    ("thread-quiet", thread_quiet_scene),
    ("thread-stop", thread_stop_scene),
    ("thread-steps", thread_steps_scene),
    ("thread-failed", thread_failed_scene),
    ("thread-plan", thread_plan_scene),
    ("thread-command", thread_command_scene),
    ("thread-stopped", thread_stopped_scene),
    ("thread-decision", thread_decision_scene),
    ("thread-decision-light", thread_decision_light_scene),
    ("thread-attachment", thread_attachment_scene),
    ("thread-host-failure", thread_host_failure_scene),
    ("attached-files", attached_files_scene),
    ("attached-files-light", attached_files_light_scene),
    ("thread-end", thread_end_scene),
    ("thread-files", thread_files_scene),
    ("thread-files-light", thread_files_light_scene),
    ("thread-files-seen", thread_files_seen_scene),
    ("thread-files-seen-light", thread_files_seen_light_scene),
    ("thread-limit-edits", thread_limit_edits_scene),
    ("thread-limit-edits-light", thread_limit_edits_light_scene),
    ("thread-code-path", thread_code_path_scene),
    ("thread-code-path-light", thread_code_path_light_scene),
    ("thread-gemini-reply", thread_gemini_reply_scene),
    ("thread-gemini-reply-light", thread_gemini_reply_light_scene),
    ("thread-gemini-inline-list", thread_gemini_inline_list_scene),
    ("thread-gemini-inline-list-light", thread_gemini_inline_list_light_scene),
    scenes::READING_SCENES[0],
    scenes::READING_SCENES[1],
    scenes::READING_SCENES[2],
    scenes::READING_SCENES[3],
    scenes::READING_SCENES[4],
    ("thread-folder", thread_folder_scene),
    ("context-menu", context_menu_scene),
    ("context-menu-light", context_menu_light_scene),
    ("context-menu-compact", context_menu_compact_scene),
    ("context-menu-auto", context_menu_auto_scene),
    ("context-menu-auto-light", context_menu_auto_light_scene),
    ("menu-model", menu_model_scene),
    ("menu-mode", menu_mode_scene),
    ("menu-folder", menu_folder_scene),
    ("menu-plus", menu_plus_scene),
    ("people", people_scene),
    ("people-light", people_light_scene),
    ("team-look", team_look_scene),
    ("team-look-light", team_look_light_scene),
    ("memory", memory_scene),
    ("memory-light", memory_light_scene),
    ("memory-forget", memory_forget_scene),
    ("team", team_scene),
    ("empty", empty_scene),
    ("replay", replay_scene),
    ("team-light", team_light_scene),
    ("empty-light", empty_light_scene),
    ("replay-light", replay_light_scene),
    ("ledger-transcript", ledger_transcript_scene),
    ("ledger-live", ledger_live_scene),
    ("ledger-transcript-light", ledger_transcript_light_scene),
    ("ledger-live-light", ledger_live_light_scene),
    ("nobodys-conversation", nobodys_conversation_scene),
    ("native", native_scene_idle),
    ("native-live", native_scene_live),
    ("approval", approval_scene_dark),
    ("approval-light", approval_scene_light),
    ("approval-reach", approval_reach_scene_dark),
    ("approval-reach-light", approval_reach_scene_light),
    ("approval-rules", approval_rules_scene_dark),
    ("approval-rules-light", approval_rules_scene_light),
    ("routines", routines_panel::scene),
    ("routines-light", routines_panel::light_scene),
    ("routine-editor", routines_panel::editor_scene),
    ("routine-editor-light", routines_panel::light_editor_scene),
    ("settings", settings_panel::scene),
    ("settings-reference-general", settings_reference_scenes::general),
    ("settings-reference-agents", settings_reference_scenes::agents),
    ("settings-reference-approvals", settings_reference_scenes::approvals),
    ("settings-reference-models", settings_reference_scenes::models),
    ("settings-reference-command", settings_reference_scenes::command),
    ("settings-reference-workspace", settings_reference_scenes::workspace),
    ("chat-apps", chat_apps_section::scene),
    ("settings-door", settings_panel::door_scene),
    ("settings-connectors", add_connector::scene),
    ("settings-connectors-added", add_connector::added_scene),
    ("settings-carry", settings_panel::carry_settings_scene),
    ("settings-carry-light", settings_panel::carry_settings_light_scene),
    ("references", references_scene),
    ("mode-menu", mode_menu_scene),
    ("plus-menu", plus_menu_scene),
    ("plus-menu-light", plus_menu_light_scene),
    ("mode-menu-light", mode_menu_light_scene),
    ("references-light", references_light_scene),
    ("models", models_scene),
    ("picker-names", picker_names_scene),
    ("models-light", models_light_scene),
    ("models-apple", models_apple_scene),
    ("carry-on", carry_on_scene),
    ("carry-on-light", carry_on_light_scene),
    ("limit-alone", limit_alone_scene),
    ("limit-alone-light", limit_alone_light_scene),
    ("settings-door-light", settings_panel::door_light_scene),
    ("settings-phone", phone_section::scene),
    ("settings-phone-light", phone_section::light_scene),
    ("settings-light", settings_panel::light_scene),
    ("usage", usage_panel::scene),
    ("usage-light", usage_panel::light_scene),
    ("keyboard", keyboard_sheet::scene),
    ("keyboard-light", keyboard_sheet::light_scene),
    ("keychain-note", keychain_note_scene_dark),
    ("keychain-note-light", keychain_note_scene_light),
    ("composer", composer_scene),
    ("composer-light", composer_light_scene),
    ("composer-slash", composer_slash_scene),
    ("composer-slash-light", composer_slash_light_scene),
    ("composer-mention", composer_mention_scene),
    ("composer-mention-light", composer_mention_light_scene),
    ("composer-queue", composer_queue_scene),
    ("composer-queue-light", composer_queue_light_scene),
    ("composer-blocked", composer_blocked_scene),
    ("composer-blocked-light", composer_blocked_light_scene),
    ("diagram", diagram_scene),
    ("diagram-light", diagram_light_scene),
    ("diagram-kinds", diagram_kinds_scene),
    ("diagram-kinds-light", diagram_kinds_light_scene),
    ("math", math_scene),
    ("math-light", math_light_scene),
    ("documents", documents_scene),
    ("documents-light", documents_light_scene),
    ("reply-code", reply_code_scene),
    ("reply-code-light", reply_code_light_scene),
    ("file-viewer", file_viewer_scene),
    ("file-viewer-light", file_viewer_light_scene),
    ("file-viewer-code", file_viewer_code_scene),
    ("file-viewer-code-light", file_viewer_code_light_scene),
    ("recovery", recovery_scene),
    ("recovery-light", recovery_light_scene),
    ("org-sidebar", org_sidebar_scene),
    ("sidebar-sources", sidebar_sources_scene),
    ("thread-memories", thread_memories_scene),
    ("sidebar-sources-open", sidebar_sources_open_scene),
    ("org-sidebar-light", org_sidebar_light_scene),
    ("org-search", org_search_scene),
    ("org-search-light", org_search_light_scene),
    ("org-find", org_find_scene),
    ("org-find-light", org_find_light_scene),
    ("org-palette", org_palette_scene),
    ("org-palette-light", org_palette_light_scene),
    ("org-beside", org_beside_scene),
    ("org-beside-light", org_beside_light_scene),
    ("home", home_panel::home_parity_scene),
    ("home-cover", home_cover_scene),
    ("home-reference", home_panel::home_reference_scene),
    ("home-first-ready", scenes::job232_scenes::first_ready),
    ("home-first-ready-light", scenes::job232_scenes::first_ready_light),
    ("room-exchange", scenes::job232_scenes::room_exchange),
    ("room-exchange-light", scenes::job232_scenes::room_exchange_light),
    ("room-form", scenes::job232_scenes::room_form),
    ("room-form-light", scenes::job232_scenes::room_form_light),
    ("compare-two-answers", scenes::job232_scenes::compare_answers),
    ("compare-two-answers-light", scenes::job232_scenes::compare_answers_light),
    ("rail-flyout", rail::flyout_scene),
    ("rail-flyout-light", rail::flyout_light_scene),
    ("settings-sidebar", rail::sidebar_setting_scene),
    ("settings-agents", agents_section::scene),
    ("settings-agents-light", agents_section::light_scene),
    ("settings-accounts", agent_accounts_card::scene),
    ("settings-accounts-light", agent_accounts_card::light_scene),
    ("home-light", home_panel::home_light_scene),
    ("board", home_panel::board_scene),
    ("missions", missions_scene),
    ("board-light", home_panel::board_light_scene),
    ("boot", home_panel::boot_scene),
    ("boot-light", home_panel::boot_light_scene),
    ("away", home_panel::away_scene),
    ("away-light", home_panel::away_light_scene),
    ("whatsnew", home_panel::whatsnew_scene),
    ("whatsnew-light", home_panel::whatsnew_light_scene),
];

/// A build without the tooling (the one that ships) refuses `--scene` (refuse_tooling), so it needs no named scene. These
/// few stay only because their scene functions live in files other work holds this round (settings_panel.rs,
/// home_panel.rs, keyboard_sheet.rs), which have not yet put them behind the feature; each leaves this table when its
/// file does, and then the table is empty.
#[cfg(not(any(test, feature = "tooling")))]
pub(crate) const SCENES: &[(&str, fn(&mut State))] = &[
    ("settings", settings_panel::scene),
    ("settings-door", settings_panel::door_scene),
    ("settings-carry", settings_panel::carry_settings_scene),
    ("settings-carry-light", settings_panel::carry_settings_light_scene),
    ("settings-door-light", settings_panel::door_light_scene),
    ("settings-light", settings_panel::light_scene),
    ("keyboard", keyboard_sheet::scene),
    ("keyboard-light", keyboard_sheet::light_scene),
    ("home", home_panel::home_parity_scene),
    ("home-reference", home_panel::home_reference_scene),
    ("home-light", home_panel::home_light_scene),
    ("board", home_panel::board_scene),
    ("board-light", home_panel::board_light_scene),
    ("boot", home_panel::boot_scene),
    ("boot-light", home_panel::boot_light_scene),
    ("away", home_panel::away_scene),
    ("away-light", home_panel::away_light_scene),
    ("whatsnew", home_panel::whatsnew_scene),
    ("whatsnew-light", home_panel::whatsnew_light_scene),
];

/// The test tooling's flags: named scenes, Rune's headless renders, scripts and recordings, and the benchmarks. Only a
/// build with the `tooling` feature (tests, CI, scripts/electron-refs.mjs and the picture locks) takes them.
/// `--startup-times`, named in the build that ships too, which refuses it.
const STARTUP_TIMES: &str = "--startup-times";

const TOOLING_FLAGS: &[&str] = &[
    "--scene", "--list-scenes", "--snap", "--tree", "--strip", "--script", "--video", "--out", "--now", "--assume-live",
    // `--ask`: one real exchange saved for the `replay` scene to draw headless (scenes.rs).
    "--ask",
    // Times the real window's first seconds and quits (startup_times.rs); the one flag here that keeps the window.
    STARTUP_TIMES,
    // Rune's other flags that make a run headless (rune::tooling::Args::headless).
    "--html", "--trace", "--frames", "--duration", "--first-pixels", "--list-windows", "--desktop", "--playground",
];

/// The first tooling flag among `args` (the program name left off), if any: `--bench` and every `--bench-` option too.
fn tooling_flag(args: &[String]) -> Option<&str> {
    args.iter().map(String::as_str).find(|arg| TOOLING_FLAGS.contains(arg) || arg.starts_with("--bench"))
}

/// Whether a run is headless: any tooling flag but `--startup-times`, which times the person's own window.
fn headless_run(args: &[String]) -> bool {
    args.iter().any(|arg| arg != STARTUP_TIMES && tooling_flag(std::slice::from_ref(arg)).is_some())
}

/// `--startup-times` (startup_times.rs): the main window says its times on stdout once all three are in, and quits;
/// after `startup_times::LIMIT` it quits with what it has.
#[cfg(any(test, feature = "tooling"))]
fn startup_times_watch(app: App<State>) -> App<State> {
    if !startup_times::running() {
        return app;
    }
    let handle = app.handle();
    let limit = handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(startup_times::LIMIT);
        limit.quit();
    });
    let mut said = false;
    app.on_frame_drawn(move |_| {
        cloud_window::frame_drawn();
        if first_frame_completes(&mut said) {
            handle.quit();
        }
    })
}

/// A drawn frame under `--startup-times`: notes the first frame, and is true once, on the frame that brings in the last
/// of the three times (then the window quits and the line is said).
#[cfg(any(test, feature = "tooling"))]
fn first_frame_completes(said: &mut bool) -> bool {
    if !*said && startup_times::frame_drawn() {
        *said = true;
        return true;
    }
    false
}

/// A tooling flag given to the build that ships: said, and refused with exit status 2, before any window or engine.
#[cfg(not(any(test, feature = "tooling")))]
fn refuse_tooling(args: &[String]) {
    if let Some(flag) = tooling_flag(args) {
        eprintln!("{flag} is test tooling, which this build of Locust does not have (build with --features tooling)");
        std::process::exit(2);
    }
}

fn main() {
    locust_core::runtime::records::refuse_executables_from_the_working_folder();
    // `--startup-times` counts from here, the first thing this process does (startup_times.rs).
    #[cfg(any(test, feature = "tooling"))]
    {
        let main_start = std::time::Instant::now();
        if std::env::args().any(|arg| arg == startup_times::FLAG) {
            startup_times::begin(move || main_start.elapsed());
        }
    }
    #[cfg(any(target_os="macos",target_os="linux"))]
    if std::env::args().nth(1).as_deref()==Some(locust_core::update_exchange::FLAG){
        let result=locust_core::update_exchange::helper_main();
        std::process::exit(if result.is_ok(){0}else{1});
    }
    // The command guard hook runs before every shell command a Claude Code turn makes: answer at once, before anything
    // else this binary does at start.
    if std::env::args().nth(1).as_deref() == Some("--command-guard") {
        locust_core::command_guard::hook_main();
        std::process::exit(0);
    }
    // Locust's git tool for an OpenCode run with no shell (git_reads.rs): one run's stdio MCP server, nothing else.
    if std::env::args().nth(1).as_deref() == Some("--git-reads") {
        std::process::exit(locust_core::git_reads::serve_stdio());
    }
    // A turn's own two helpers: each passes its agent's questions to the window over a socket and looks no program up,
    // so neither waits for the login shell below. Claude starts them for its turns.
    let browser_args: Vec<String> = std::env::args().collect();
    if browser_args.get(1).map(String::as_str) == Some("--browser-bridge") {
        if let Some(socket) = browser_args.get(2) && let Err(e) = browser_tools::serve(socket) { eprintln!("Browser tools: {e}"); std::process::exit(1); }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--permission-bridge") {
        let result =
            runtime::permission_bridge::serve(&std::env::args().nth(2).unwrap_or_default());
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    // Another app's stdio connection to Locust's door: it only reads the connection file and posts to the door.
    if std::env::args().nth(1).as_deref() == Some("--voice-call-bridge") {
        if let Some(connection) = std::env::args_os().nth(2) {
            locust_core::door::voice_bridge_main(std::path::Path::new(&connection));
        }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--door-bridge") {
        let connection = std::env::args().nth(2).unwrap_or_default();
        locust_core::door::bridge_main(std::path::Path::new(&connection));
        std::process::exit(0);
    }
    // An editor's Agent Client Protocol connection (acp.ts): `--acp [teammate]` talks to a teammate through the door
    // of the Locust window that is open on this computer.
    if std::env::args().nth(1).as_deref() == Some("--acp") {
        let Some(connection) = locust_core::door::Door::native_connection() else {
            eprintln!("Locust's data folder could not be found, so no editor can reach its teammates.");
            std::process::exit(1);
        };
        locust_core::acp_agent::acp_main(&connection, std::env::args().nth(2));
        std::process::exit(0);
    }
    // Cutover 1: `--seed-from-electron` copies Electron's current files into the Rust data folder again, says what it
    // did and exits. `--version` says which build this is and exits, before anything slow.
    if let Some(code) = cutover_flag(&std::env::args().collect::<Vec<_>>(), &mut std::io::stdout()) {
        std::process::exit(code);
    }
    // First, before any thread: the PATH a terminal has, or an app opened from Finder finds no agent (shell_path.rs).
    shell_path::adopt_terminal_path();
    startup_mark!("shell_path");
    // The model list this computer's agents give, as JSON: a scripted check of what the picker and the door offer.
    if std::env::args().nth(1).as_deref() == Some("--models") {
        println!("{}", serde_json::Value::Array(locust_core::models::local()));
        std::process::exit(0);
    }
    // What discovery finds on this computer, as JSON: each agent's state and the row the AI agents screen shows.
    if std::env::args().nth(1).as_deref() == Some("--agents") {
        use locust_core::agents;
        let limited = locust_core::store::Store::local()
            .ok()
            .map(|store| locust_core::limits::limited_runtimes(&store))
            .unwrap_or_default();
        let rows: Vec<serde_json::Value> = agents::discover()
            .iter()
            .map(|f| {
                let row = agents::row_status(f, agents::integration_of(&f.id), false, limited.get(&f.id).map(String::as_str));
                serde_json::json!({"id": f.id, "installed": f.installed, "version": f.version, "auth": format!("{:?}", f.auth),
                    "status": format!("{:?}", f.status), "tag": row.tag, "detail": row.detail})
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        std::process::exit(0);
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref().is_some_and(|arg| matches!(arg,"--engine"|"--serve-door")) {
        eprintln!("This option is not available on Windows.");
        std::process::exit(1);
    }
    // The door with no window, for scripted checks: open until stdin closes.
    #[cfg(not(windows))]
    if std::env::args().nth(1).as_deref() == Some("--serve-door") {
        let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if let Err(why) = locust_core::door::serve_main(&exe) {
            eprintln!("{why}");
            std::process::exit(1);
        }
        std::process::exit(0);
    }
    // The engine with no window (plan E2): turns, cards and endings answered on `engine.sock` in the native data folder.
    // A second one refuses while this one runs. The window joins it in E3; until then it keeps its own.
    #[cfg(not(windows))]
    if std::env::args().nth(1).as_deref() == Some("--engine") {
        let Some(store) = locust_core::native::store() else {
            eprintln!("Native data folder could not be determined.");
            std::process::exit(1);
        };
        match locust_core::engine_process::Server::start(store.root()) {
            Ok(server) => {
                eprintln!("Locust's engine is listening on {}", server.socket().display());
                server.run();
            }
            Err(why) => {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
        std::process::exit(0);
    }
    if std::env::args().nth(1).as_deref() == Some("--run") {
        let code = match run_cli::run(&std::env::args().skip(2).collect::<Vec<_>>()) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("{error}");
                1
            }
        };
        std::process::exit(code);
    }
    #[cfg(any(test, feature = "tooling"))]
    let process_start = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    #[cfg(any(test, feature = "tooling"))]
    if args.iter().any(|arg| arg == "--bench-headless") {
        run_bench_headless(&args[1..], process_start);
        return;
    }
    // `--bench-switch`: how long opening a conversation from the sidebar takes to draw (ledger_warming/switch_times.rs).
    #[cfg(any(test, feature = "tooling"))]
    if args.iter().any(|arg| arg == ledger_warming::switch_times::FLAG) {
        ledger_warming::switch_times::run(&args[1..]);
        return;
    }
    #[cfg(any(test, feature = "tooling"))]
    if args
        .iter()
        .any(|arg| arg == "--bench" || arg == "--bench-seconds")
    {
        run_bench(&args[1..], process_start);
        return;
    }
    #[cfg(any(test, feature = "tooling"))]
    if args.get(1).is_some_and(|arg| matches!(arg.as_str(), "--now" | "--assume-live")) {
        eprintln!("--now and --assume-live require --bench-headless");
        std::process::exit(2);
    }
    #[cfg(not(any(test, feature = "tooling")))]
    refuse_tooling(&args[1..]);
    #[cfg(any(test, feature = "tooling"))]
    if args.get(1).map(String::as_str) == Some("--ask") {
        let (who, message) = (
            args.get(2).cloned().unwrap_or_default(),
            args.get(3).cloned().unwrap_or_default(),
        );
        if let Err(words) = ask_cli(&who, &message) {
            eprintln!("{words}");
            std::process::exit(1);
        }
        return;
    }

    // Quick Ask: the floating panel behind a global chord (round 6).
    if args.get(1).map(String::as_str) == Some("--quick") {
        quick::run();
        return;
    }
    #[cfg(any(test, feature = "tooling"))]
    if args.windows(2).any(
        |pair| matches!(pair, [flag, scene] if flag == "--scene" && scene.starts_with("quick-")),
    ) {
        rune::run(quick::scenes());
        return;
    }
    // Locust Buddy: the corner helper that says when a Claude Code session needs the person.
    let exe_name = args.first().and_then(|arg0| std::path::Path::new(arg0).file_stem()).and_then(|stem| stem.to_str());
    if buddy::wanted(&args, exe_name) {
        buddy::run();
        return;
    }
    #[cfg(any(test, feature = "tooling"))]
    if args.windows(2).any(
        |pair| matches!(pair, [flag, scene] if flag == "--scene" && scene.starts_with("buddy-")),
    ) {
        rune::run(buddy::scenes());
        return;
    }
    #[cfg(any(test, feature = "tooling"))]
    if args.iter().any(|arg| arg == "--list-scenes") {
        let names = quick::scenes().scenes.iter().map(|(name, _)| *name).chain(buddy::scenes().scenes.iter().map(|(name, _)| *name));
        for name in names {
            println!("{name}");
        }
    }

    // A real window opens the door when the person left it on; a snapshot, a video or a script never does. It opens
    // once the window knows its engine (open_door): served by the shared engine, else by this window.
    let headless = headless_run(&args[1..]);
    if headless {
        locust_core::own_models::keep_away_from_the_keychain();
    }
    HEADLESS.store(headless, std::sync::atomic::Ordering::Relaxed);
    SCENE_RUN.store(args.iter().any(|a| a == "--scene"), std::sync::atomic::Ordering::Relaxed);
    prepare_window_engine(headless);
    #[cfg(all(windows, not(test)))]
    if !headless {
        if let Err(why) = claim_windows_owner() { refuse_second_window(&why); }
    }

    if !headless && let Some(store) = locust_core::native::store() {
        window_crash_notice::start(&store);
        // Only while no engine has the stores; an engine still exiting from the last Restore and restart gets a moment.
        // Windows already holds the engine lease; do not take it recursively.
        #[cfg(all(windows, not(test)))]
        let _ = locust_core::profile_backup::apply_pending_restore(
            store.root(), env!("CARGO_PKG_VERSION"), chrono::Local::now(),
        );
        #[cfg(any(not(windows), test))]
        let _ = locust_core::profile_backup::apply_pending_restore_alone(
            store.root(),
            env!("CARGO_PKG_VERSION"),
            chrono::Local::now(),
            std::time::Duration::from_secs(5),
        );
    }
    startup_mark!("restore");

    // The record a tester can send back (diagnostic_log.rs): the panic hook, the run's first line and the watch on a
    // window that stops answering, all before the window opens, since a crash at startup is one worth catching.
    if !headless && let Some(store) = locust_core::native::store() {
        locust_core::diagnostic_log::begin(store.root(), locust_core::build_info::version(), !cfg!(debug_assertions));
    }
    startup_mark!("diagnostic_log");
    let placement = if headless {
        locust_core::window_bounds::OpeningPlacement {
            width: 1215,
            height: 800,
            x: None,
            y: None,
            maximized: false,
            min_width: locust_core::window_bounds::MIN_WINDOW_WIDTH,
            min_height: locust_core::window_bounds::MIN_WINDOW_HEIGHT,
        }
    } else {
        let saved = locust_core::native::store().and_then(|st| {
            locust_core::window_bounds::read_saved_window_file(&st.root().join("window-bounds.json"))
        });
        launch_placement(saved.as_ref(), &screen_work_areas())
    };
    startup_mark!("placement");

    let code_font = locust_core::workspace_settings::startup_code_font(locust_core::native::store().as_ref());
    let app = main_window_app(&placement, &code_font)
    .on_window(move |window| {
        startup_mark!("window");
        let _ = WINDOW_HANDLE.set(window.clone());
        if !headless && let (Some(x), Some(y)) = (placement.x, placement.y) {
            // The placement is in points; set_position takes the window's pixels.
            let scale = window.placement().map_or(1.0, |p| p.scale);
            window.set_position(locust_core::window_bounds::to_physical(x, y, scale));
        }
        #[cfg(target_os = "macos")]
        browser_mac::attach(window);
    });
    #[cfg(target_os = "macos")]
    let app = if headless {
        app
    } else {
        menu_bar::window::application(app, args.iter().any(|arg| arg == "--background"))
    };
    startup_mark!("app");
    #[cfg(any(test, feature = "tooling"))]
    let app = startup_times_watch(app);
    app.run();
    window_crash_notice::close();
    #[cfg(any(test, feature = "tooling"))]
    if startup_times::running() {
        let marks = startup_times::marks();
        startup_times::end();
        println!("{}", startup_times::line(&marks));
    }
    // The door closes with the window: its connection file goes, so no app reaches a Locust that is not there.
    if let Some(door) = DOOR.get() {
        door.dispose();
    }
    // The window is gone: let cancelled records land (bounded; an unresponsive server is killed by its watchdog).
    // Then whatever the quit was asked for: an update's install (index.ts:11590-11598). A quit that could not write its
    // checkpoint exits 1 and installs nothing (index.ts:11610-11613).
    let engine = locust_core::engine_api::api();
    let failed = if headless {
        // Tooling never joins the sidecar or requests an install.
        engine.wait_for_shutdown();
        locust_core::native::shutdown_failed()
    } else {
        engine.shut_down(); // idempotent if on_close or on_quit already asked
        engine.shutdown_receipt().err()
    };
    let failed = failed.or_else(|| QUEUE_QUIT_FAILURE.lock().unwrap_or_else(|e| e.into_inner()).take());
    if failed.is_some() {quit_to_install::record_failed_quit();}
    if let Err(why) = quit_to_install::LAST_STEP.end(|| {}, || failed) {
        eprintln!("{why}");
        std::process::exit(1);
    }
}

/// Before setup can schedule anything that asks for the owner, a real
/// window starts in the unknown state. Tooling/picture runs do not join.
fn prepare_window_engine(headless: bool) {
    if !headless { locust_core::engine_api::expect_join(); }
}

/// The production main-window builder, including the callback for an incoming deep link.
fn main_window_app(placement: &locust_core::window_bounds::OpeningPlacement, code_font: &str) -> App<State> {
    main_window_look(App::new(AppSpec {
        min_size: Some((placement.min_width as f32, placement.min_height as f32)),
        scenes: SCENES,
        fonts: look::BASE_FONTS,
        families: look::families_for(code_font),
        ..window_fallback::main_window_spec((placement.width as f32, placement.height as f32))
    })
    .maximized(placement.maximized))
    .on_close(on_close)
    .on_open_url_at(link_open::opened)
    .on_quit(on_quit)
    .on_frame_drawn(|_| cloud_window::frame_drawn())
}

/// The main window's glass options, glyph smoothing and frame: main() and the picture tests' render both take them here.
fn main_window_look<S: 'static>(app: App<S>) -> App<S> {
    let app = app.window_options(window_glass::window_options(std::env::consts::OS))
        .font_smoothing(crate::look::type_::SMOOTHING)
        .chrome(WINDOW_CHROME);
    // A Mac only: on Windows this would replace the native title bar and its controls.
    if cfg!(target_os = "macos") { app.titlebar(window_glass::standard_titlebar()) } else { app }
}

/// What `--scene NAME --snap` draws (main, above), rendered in-process for the picture tests (picture_tests.rs), with
/// the default code font. A look option main sets outside main_window_look is not seen here: put it in there.
#[cfg(test)]
pub(crate) fn picture_render(scenes: &'static [(&'static str, fn(&mut State))], args: Vec<String>) {
    HEADLESS.store(true, std::sync::atomic::Ordering::Relaxed);
    let min = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32;
    let app = main_window_look(App::new(AppSpec {
        min_size: Some((min, locust_core::window_bounds::MIN_WINDOW_HEIGHT as f32)),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        scenes,
        fonts: look::BASE_FONTS,
        families: look::families_for(&locust_core::workspace_settings::startup_code_font(None)),
        ..AppSpec::new("Locust", (1215.0, 800.0), State::default, view)
    }));
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args));
}
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
#[path = "ui/reading_font_tests.rs"]
mod reading_font_tests;
#[cfg(test)]
#[path = "ui/layout_audit_tests.rs"]
mod layout_audit_tests;
#[cfg(test)]
#[path = "ui/wake_audit_tests.rs"]
mod wake_audit_tests;
#[cfg(test)]
#[path = "ui/keyboard_audit_tests.rs"]
mod keyboard_audit_tests;

#[cfg(test)]
#[path = "ui/tests.rs"]
mod tests;

#[path = "ui/send_away.rs"]
mod send_away;

#[cfg(test)]
#[path = "ui/send_away_tests.rs"]
mod send_away_tests;

#[cfg(test)]
#[path = "ui/daily_controls_tests.rs"]
mod daily_controls_tests;
#[cfg(test)]
#[path = "ui/a_conversation_opens_at_once_tests.rs"]
mod a_conversation_opens_at_once_tests;

#[cfg(test)]
#[path = "ui/native_window_tests.rs"]
mod native_window_tests;
#[cfg(test)]
#[path = "ui/engine_presentation_window_tests.rs"]
mod engine_presentation_window_tests;

#[cfg(test)]
#[path = "ui/window_drive_tests.rs"]
mod window_drive_tests;

#[cfg(test)]
#[path = "ui/job140_conversation_chrome_tests.rs"]
mod job140_conversation_chrome_tests;
#[cfg(test)]
#[path = "ui/modal_keyboard_tests.rs"]
mod modal_keyboard_tests;
#[cfg(test)]
#[path = "ui/select_keys_tests.rs"]
mod select_keys_tests;
#[cfg(test)]
#[path = "ui/shortcuts_bound_tests.rs"]
mod shortcuts_bound_tests;
#[cfg(test)]
#[path = "ui/compare_window_tests.rs"]
mod compare_window_tests;

#[cfg(test)]
#[path = "ui/approval_review_tests.rs"]
mod approval_review_tests;

#[cfg(test)]
mod code_colors_tests;

#[cfg(test)]
mod renderer_address_tests {
    use super::*;
    fn mate(id: &str, name: &str) -> Teammate {
        Teammate { id: id.into(), name: name.into(), role: "Custom".into(),
            runtime: None, model: None, account: None, busy: false,
            runs_in: String::new(), folder: None }
    }
    fn state() -> State {
        let mut s = State::default();
        apply_team(&mut s, vec![mate("tm_ash", "Ash"), mate("tm_wren", "Wren")]);
        s
    }
    #[test]
    fn is_the_teammate_picked() {
        let mut s = state();
        s.selected = 1;
        apply_team(&mut s, vec![mate("tm_wren", "Wren"), mate("tm_ash", "Ash")]);
        assert_eq!(selected_conversation(&s).unwrap().0, &mate("tm_wren", "Wren"));
    }
    #[test]
    fn is_nobody_once_that_teammate_is_removed_never_whoever_is_first() {
        let mut s = state();
        s.selected = 1;
        apply_team(&mut s, vec![mate("tm_ash", "Ash")]);
        assert!(selected_conversation(&s).is_none());
        assert!(!can_send(&s));
        apply_team(&mut s, vec![mate("tm_ash", "Ash"), mate("tm_wren", "Wren")]);
        assert!(selected_conversation(&s).is_none());
    }
    #[test]
    fn is_nobody_when_nobody_was_picked() {
        let mut s = state();
        s.selected = usize::MAX;
        apply_team(&mut s, vec![mate("tm_ash", "Ash"), mate("tm_wren", "Wren")]);
        assert!(selected_conversation(&s).is_none());
    }
}
#[cfg(test)]
#[path = "ui/markdown_reply_tests.rs"]
mod markdown_reply_tests;
#[cfg(test)]
#[path = "ui/every_runtime_keeps_its_output_tests.rs"]
mod every_runtime_keeps_its_output_tests;
#[cfg(test)]
#[path = "ui/list_read_holds_tests.rs"]
mod list_read_holds_tests;
#[cfg(test)]
#[path = "ui/limits_off_launch_tests.rs"]
mod limits_off_launch_tests;
#[cfg(test)]
#[path = "look/bot_stage_live_tests.rs"]
mod bot_stage_live_tests;
#[cfg(test)]
#[path = "look/a_bot_face_wears_its_lit_body_tests.rs"]
mod a_bot_face_wears_its_lit_body_tests;
#[cfg(test)]
#[path = "look/lane_running_window_measure_tests.rs"]
mod lane_running_window_measure_tests;
#[cfg(test)]
#[path = "no_keychain_in_tests.rs"]
mod no_keychain_in_tests;
#[cfg(test)]
#[path = "look/band_steps_window_tests.rs"]
mod band_steps_window_tests;
#[cfg(test)]
#[path = "look/minute_wake_window_tests.rs"]
mod minute_wake_window_tests;
#[cfg(test)]
#[path = "look/orb_wake_window_tests.rs"]
mod orb_wake_window_tests;
#[cfg(test)]
#[path = "look/follow_up_wake_window_tests.rs"]
mod follow_up_wake_window_tests;
#[cfg(test)]
#[path = "window_placement_tests.rs"]
mod window_placement_tests;

#[cfg(test)]
mod bench_replay_tests;
#[cfg(test)]
mod tooling_flags_tests;
#[cfg(test)]
mod main_headless_replay_tests;
#[cfg(test)]
mod main_ledger_wake_tests;
#[cfg(test)]
mod main_parked_ledger_tests;

#[cfg(test)]
#[path = "ui/shown_conversation_owner_tests.rs"]
mod shown_conversation_owner_tests;

#[cfg(test)]
mod face_window_presence_tests;

#[cfg(test)]
#[path = "ui/changes_slot_tests.rs"]
mod changes_slot_tests;

#[cfg(test)]
#[path = "ui/fresh_route_171_tests.rs"]
mod fresh_route_171_tests;

#[cfg(test)]
#[path = "ui/engine_action_window_tests.rs"]
mod engine_action_window_tests;

#[cfg(test)]
#[path = "ui/job247_panel_zoom_tests.rs"]
mod job247_panel_zoom_tests;


#[cfg(test)]
#[test]
fn job251_windows_local_owner_is_selected_only_after_the_lease_has_answered() {
    use std::cell::Cell;
    let picked=Cell::new(false);
    let answer=choose_windows_local_with(||Err("Another Locust engine is already running.".into()),||picked.set(true));
    assert_eq!(answer.unwrap_err(),"Another Locust engine is already running.");
    assert!(!picked.get(), "a refused or unknown lease must not publish Local");
    let held=Cell::new(false);
    choose_windows_local_with(||{held.set(true);Ok(())},||{assert!(held.get());picked.set(true)}).unwrap();
    assert!(picked.get());
}
