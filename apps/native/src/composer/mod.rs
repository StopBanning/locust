//! Composer & input — M4b. Pure logic ports Electron; the window wires them in `main.rs`.

pub mod attachments;
pub mod drafts;
pub mod file_mentions;
pub mod keys;
pub mod placeholder;
pub mod queue;
pub mod queue_store;
pub mod send_blocked;
pub mod slash;
pub mod workspace_files;

pub use attachments::{MAX_PASTED_BYTES, attach_paths, attachment_label, with_attachments};
pub use drafts::{Drafts, draft_key};
pub(crate) use drafts::{BoxDraft, DraftTarget};
pub use file_mentions::{at_query, file_matches, without_at_query};
pub use keys::{ComposerKey, KeyAction, KeyMods, handle_key, shift_tab_mode};
pub use placeholder::{PlaceholderInput, asking_placeholder, placeholder};
pub use queue::{
    Origin, QueuedRow, QueuedVerdict, VerdictInput, queue_note, queued_in, queued_verdict,
    take_next, without_queue_of,
};
pub use queue_store::{new_queue_id, write_queue};
#[cfg(test)]
pub use queue_store::read_queue;
pub use send_blocked::{SEND_LIVE_TITLE, SendBlocked, send_blocked_reason};
pub use slash::{
    AvailableInput, SlashAction, SlashCommand, available_commands, matching_commands, own_slash_commands, runtime_slash_commands,
    slash_query,
};

/// Electron composer textarea max height (shell.css `.lc-composer textarea`).
pub const COMPOSER_MAX_HEIGHT_PX: f32 = 180.0;
/// ~11 lines at Electron's 16px line-height before the 180px cap.
pub const COMPOSER_MAX_LINES: usize = 11;
pub const COMPOSER_MIN_LINES: usize = 1;

/// Files heading when the host listed every path it knows.
pub const FILES_HEADING: &str = "Files in this folder";
/// Teammates group in the `@` popup.
pub const TEAMMATES_HEADING: &str = "Teammates";
/// Empty `@` match in a partial listing (Composer.tsx).
pub const NO_MATCH_PARTIAL: &str =
    "No match among these. This folder has more files than @ lists; + attaches any of them.";
/// Teammate `@` detail line.
pub fn teammate_detail(role: &str) -> String {
    format!("{role}: sent this message too")
}
/// Queued strip action labels.
pub const EDIT_LABEL: &str = "Edit";
pub const DISCARD_LABEL: &str = "Discard";
pub const SEND_NOW_LABEL: &str = "Send now";
pub const STOP_AND_SEND_NOW_LABEL: &str = "Stop and send now";
/// Send now where the run takes a message at its next step: given there, without stopping it (Composer.tsx@3dd0bca:1951).
pub fn steer_now_title(working_name: &str) -> String {
    format!("Gives this to {working_name} now; it reads it at its next step without stopping")
}
/// An app's queued message (Composer.tsx@3dd0bca:2005-2007): whose it is, then when it goes or why it is held.
pub fn app_queued_note(from: Option<&str>, held: Option<&str>, working_name: &str) -> String {
    let when = match held {
        None => format!("Sends when {working_name} finishes"),
        Some(held) => {
            let mut chars = held.chars();
            chars.next().map_or_else(String::new, |c| format!("{}{}", c.to_uppercase(), chars.as_str()))
        }
    };
    format!("From {} · {when}", from.unwrap_or("an app"))
}
/// Its Discard's name (Composer.tsx@3dd0bca:2010).
pub const DISCARD_APP_QUEUED_LABEL: &str = "Discard the app's queued message";
pub const QUEUE_SEND_TITLE: &str = "Send this when the reply finishes";
