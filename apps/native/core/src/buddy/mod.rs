//! Locust Buddy: a small helper that shows which Claude Code sessions need the person.

pub mod board;
pub mod claude_events;
pub mod words;

pub use board::{Ask, AskKind, Board, BuddyState, Change, Key, Pop, Session, Source, FINISH_WORTH_A_BUBBLE_MS};
pub use claude_events::changes_from_hook;
pub use words::{bubble, cut, name_of, row_line, Bubble};
