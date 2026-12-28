//! Locust Buddy: a small helper that shows which Claude Code sessions need the person.

pub mod answer;
pub mod ascii;
pub mod board;
pub mod claude_events;
pub mod desk;
pub mod desk_art;
pub mod hook_setup;
pub mod listener;
pub mod moves;
pub mod play;
pub mod process;
pub mod settings;
pub mod speak;
pub mod spot;
pub mod stale;
pub mod words;

pub use board::{Ask, AskKind, Board, BuddyState, Change, Key, Pop, Session, Source, FINISH_WORTH_A_BUBBLE_MS};
pub use claude_events::changes_from_hook;
pub use words::{bubble, cut, folder_name, name_of, row_line, row_state, Bubble};
pub use listener::{new_token, start as start_listener, start_holding, start_private, Answer, Listening, StartError};
pub use stale::{sweep, sweep_observed, SWEEP_EVERY_MS, TRANSCRIPT_MOVED_MS};
pub use settings::{quiet_now, BuddySettings, Corner, Look, Quiet, Volume, QUIET_DEFAULT};
pub use speak::{may_pop, may_speak, play_command, spoken_line, voice_clip, VOICE_DIR};
