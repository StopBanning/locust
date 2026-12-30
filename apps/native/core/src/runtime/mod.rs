//! Runtime orchestration has no window or Electron dependency.
pub mod acp;
pub mod acp_elicitation;
pub mod acp_events;
pub mod acp_modes;
pub mod agy_events;
pub mod antigravity;
pub mod apple;
pub mod antigravity_events;
pub mod antigravity_projects;
pub mod claude;
pub mod claude_commands;
pub mod claude_events;
pub mod codex;
pub mod codex_voice;
pub mod codex_cloud;
mod codex_cloud_view;
pub(crate) mod command_length;
pub mod copilot;
pub mod copilot_events;
pub mod cursor;
pub mod cursor_events;
pub mod discovery;
pub mod events;
pub mod goal;
pub mod held_text;
pub mod kilo;
pub mod muse;
pub mod muse_events;
pub mod opencode;
pub mod opencode_config;
pub mod opencode_events;
pub mod opencode_serve;
pub mod opencode_commands;
#[cfg(test)]
mod opencode_serve_queue_tests;
pub mod process;
#[cfg(windows)]
mod process_windows;
pub mod records;
pub mod safety;
pub mod version;
use crate::approval::{Channel, Mode};
use serde_json::Value;
use std::{io, path::PathBuf, sync::Arc};
pub struct Turn {
    pub prompt: String,
    pub folder: PathBuf,
    pub model: Option<String>,
    /// Reasoning effort for this turn only: a plain lowercase word, as codex-app-server-run.ts passes it.
    pub effort: Option<String>,
    /// A prior Codex thread to reopen with `thread/resume` instead of `thread/start` (the follow-up path).
    pub resume: Option<String>,
    /// Teammate mode; drives Codex sandbox / approvalPolicy (`codexAppServerPolicy`).
    pub mode: Mode,
    /// When set, approval requests raise a card instead of being auto-declined.
    pub approvals: Option<Arc<Channel>>,
    pub mission_id: String,
    pub run_id: String,
}
#[derive(Clone)]
pub struct Event {
    pub kind: String,
    pub payload: Value,
    pub thread: Option<String>,
}
/// What became of a message handed to a running turn (`Runtime::steer_outcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    /// The running turn took it.
    Taken,
    /// It was not handed over, or the runtime said no.
    Refused,
    /// Asked, with no answer in time: it may yet be taken.
    Unanswered,
}
/// How long a runtime's `next_event` waits for its agent's next line.
const LINE_WAIT: std::time::Duration = std::time::Duration::from_millis(50);

thread_local! {
    /// Set while the run takes only what a runtime already holds (`Runtime::ready_event`).
    static READY_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How long to wait for the agent's next line: `LINE_WAIT`, or nothing while the run takes only what is ready.
pub(crate) fn line_wait() -> std::time::Duration {
    if READY_ONLY.with(std::cell::Cell::get) { std::time::Duration::ZERO } else { LINE_WAIT }
}

/// `READY_ONLY` for as long as it lives, put back as it was after.
struct ReadyOnly(bool);

impl ReadyOnly {
    fn enter() -> Self {
        Self(READY_ONLY.with(|ready| ready.replace(true)))
    }
}

impl Drop for ReadyOnly {
    fn drop(&mut self) {
        READY_ONLY.with(|ready| ready.set(self.0));
    }
}

pub trait Runtime {
    fn start(&mut self, turn: &Turn) -> io::Result<()>;
    /// A timeout returns None; terminal events are explicit.
    fn next_event(&mut self) -> io::Result<Option<Event>>;
    /// The next event this runtime already holds, without waiting for its agent to say more: `next_event` with the
    /// agent's line wait at nothing (`line_wait`), so what it queued, then what its reader has already passed on, comes
    /// first, and `None` means it holds nothing now. The run takes these before writing an answered card, so the words
    /// said before the card was asked stand before its record (speed-3 row 6).
    fn ready_event(&mut self) -> io::Result<Option<Event>> {
        let _ready_only = ReadyOnly::enter();
        self.next_event()
    }
    fn stop(&mut self) -> io::Result<()>;
    /// Whether the next event waits on a card the runtime is about to raise: the run loop writes the text it holds
    /// first (codex-mission.ts:3273-3276, a request flushes the events before it).
    fn asks_next(&self) -> bool {
        false
    }
    fn can_steer(&self) -> bool {
        false
    }
    /// Whether a steer reaches the RUNNING turn at its next step (Codex app-server's `turn/steer`, Claude Code's open
    /// stream-json input), not only the next prompt once it ends (ACP). Only these take a person's or an app's message
    /// mid-turn (mid_turn.rs); the rest queue it.
    fn steers_mid_turn(&self) -> bool {
        false
    }
    /// The runtime's own slash commands, when it announced a list during the run (Claude Code, at its start).
    fn learned_commands(&mut self) -> Option<Vec<crate::runtime_commands::CommandInfo>> {
        None
    }
    fn steer(&mut self, _text: &str) -> bool {
        false
    }
    /// `steer`, with a request that went unanswered told apart from a no. Codex's `turn/steer` is a request, and one not
    /// answered in time may still be taken at the turn's next step (mid_turn.rs then says unknown and never queues it
    /// too). The rest answer at once, so theirs is `steer`'s yes or no.
    fn steer_outcome(&mut self, text: &str) -> Steer {
        if self.steer(text) { Steer::Taken } else { Steer::Refused }
    }
    /// A standing goal on the runtime's thread (Codex app-server `thread/goal/*`). A runtime without them says so; it
    /// is never a turn-ending error.
    fn goal(&mut self, _ask: goal::GoalAsk) -> goal::GoalAnswer {
        goal::GoalAnswer::NoStandingGoals
    }
}

#[cfg(test)]
mod antigravity_tests;
#[cfg(test)]
mod agy_stray_line_tests;
#[cfg(test)]
mod agy_stderr_tests;
#[cfg(test)]
mod the_programs_last_words_tests;
#[cfg(test)]
mod apple_tests;
#[cfg(test)]
mod compaction_tests;
#[cfg(test)]
mod copilot_tests;
#[cfg(test)]
mod cursor_tests;
#[cfg(test)]
mod muse_tests;
#[cfg(test)]
mod muse_stray_line_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "own_plan_events_fill_the_steps_tests.rs"]
mod own_plan_events_fill_the_steps_tests;
#[cfg(test)]
mod command_grid_tests;
#[cfg(test)]
mod event_goldens_tests;
#[cfg(test)]
mod oversized_cursor_edit_tests;
#[cfg(test)]
mod copilot_quiet_records_tests;
#[cfg(test)]
mod denied_read_and_file_row_tests;
#[cfg(test)]
mod message_tail_tests;
#[cfg(test)]
mod claude_background_calls_tests;
#[cfg(test)]
mod claude_thinking_tests;
#[cfg(test)]
mod claude_helper_children_tests;
#[cfg(test)]
mod codex_config_warning_tests;
#[cfg(test)]
mod large_cursor_result_tests;
#[cfg(test)]
mod claude_command_connectors_tests;
#[cfg(test)]
mod opencode_sealed_run_tests;
#[cfg(test)]
mod side_question_fork_tests;
#[cfg(test)]
mod opencode_2_step_tests;
#[cfg(test)]
mod opencode_parent_git_tests;
#[cfg(test)]
mod opencode_approve_each_worktree_tests;
#[cfg(test)]
mod acp_rename_tests;
#[cfg(test)]
mod run_skills_tests;
#[cfg(test)]
mod runtime_adapters_case_tests;

pub mod permission_bridge;

#[cfg(test)]
mod test_support;

pub use discovery::find_named as find_executable;

#[cfg(test)]
mod termination_receipts_tests;

#[cfg(windows)]
mod windows_pipe;

#[cfg(any(windows, test))]
mod permission_wire;

#[cfg(test)]
#[path = "made_up_records_tests.rs"]
mod made_up_records_tests;
