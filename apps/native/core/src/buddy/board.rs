//! The board: every session the buddy knows of, what state each is in, and which changes earn a bubble. Pure logic,
//! no clock and no I/O: callers pass `now_ms` in.
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    ClaudeCode,
}

/// Most urgent first: the derived order is the order rows are shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuddyState {
    NeedsYou,
    Blocked,
    Ready,
    Working,
    Idle,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AskKind {
    Run,
    Change,
    Use,
    Question,
    Waiting,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub kind: AskKind,
    pub what: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub source: Source,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub key: Key,
    pub folder: PathBuf,
    pub state: BuddyState,
    pub ask: Option<Ask>,
    /// When the session entered its current state.
    pub since_ms: u64,
    pub turn_began_ms: Option<u64>,
    /// How long the turn that just finished or failed ran, when its start was known. Cleared when a turn begins.
    pub took_ms: Option<u64>,
    pub last_said: Option<String>,
    pub error: Option<String>,
    pub pid: Option<i32>,
    pub process_birth: Option<u64>,
    pub process_visit: u64,
    pub transcript: Option<PathBuf>,
    /// When the last hook event from this session arrived: a transcript written with it is explained by it.
    pub heard_ms: u64,
}

/// Whether a finished tool's ask is the one waiting. A question is answered by its own tool; a waiting reminder (no tool
/// behind it) by anything.
fn answers(done: &Ask, waiting: &Ask) -> bool {
    match waiting.kind {
        AskKind::Waiting => true,
        AskKind::Question => done.kind == AskKind::Question,
        _ => done == waiting,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Seen { key: Key, folder: PathBuf, pid: Option<i32>, transcript: Option<PathBuf> },
    TurnBegan { key: Key },
    Active { key: Key },
    Asked { key: Key, ask: Ask },
    /// A tool finished, failed or was refused. `ask` is the ask it answers, when the payload says; another tool's event
    /// (Claude runs some at once, and a subagent's tools share the session) leaves a different waiting ask in place.
    Answered { key: Key, ask: Option<Ask> },
    /// The turn was refused or cancelled at a prompt: Claude Code says nothing more, so the sweep infers it.
    Interrupted { key: Key },
    /// Claude Code says it is waiting for the person (`idle_prompt`). On a Working session that means the turn ended
    /// with no `Stop` (Esc in the middle of a turn); on any other state it is the usual reminder after a turn.
    WaitingForInput { key: Key },
    Finished { key: Key, last_said: Option<String> },
    Failed { key: Key, error: String },
    Ended { key: Key },
}

impl Change {
    fn key(&self) -> &Key {
        match self {
            Change::Seen { key, .. }
            | Change::TurnBegan { key }
            | Change::Active { key }
            | Change::Asked { key, .. }
            | Change::Answered { key, .. }
            | Change::Interrupted { key }
            | Change::WaitingForInput { key }
            | Change::Finished { key, .. }
            | Change::Failed { key, .. }
            | Change::Ended { key } => key,
        }
    }
}

/// A change worth a bubble: the session and the state it just entered.
#[derive(Debug, Clone, PartialEq)]
pub struct Pop {
    pub key: Key,
    pub state: BuddyState,
}

/// A finish earns a bubble when the turn ran this long or longer, whoever started it.
pub const FINISH_WORTH_A_BUBBLE_MS: u64 = 60_000;

#[derive(Debug)]
struct Entry {
    session: Session,
    /// Set by `Finished` and `Failed`; a late tool event must not wake the session until the next `TurnBegan`.
    over: bool,
}

#[derive(Debug, Default)]
pub struct Board {
    entries: Vec<Entry>,
    next_process_visit: u64,
}

impl Board {
    pub fn new() -> Self {
        Self::default()
    }

    fn position(&self, key: &Key) -> Option<usize> {
        self.entries.iter().position(|e| &e.session.key == key)
    }

    fn index_or_create(&mut self, key: &Key, now_ms: u64) -> usize {
        if let Some(i) = self.position(key) {
            return i;
        }
        self.entries.push(Entry {
            session: Session {
                key: key.clone(),
                folder: PathBuf::new(),
                state: BuddyState::Idle,
                ask: None,
                since_ms: now_ms,
                turn_began_ms: None,
                took_ms: None,
                last_said: None,
                error: None,
                pid: None,
                process_birth: None,
                process_visit: 0,
                transcript: None,
                heard_ms: now_ms,
            },
            over: false,
        });
        self.entries.len() - 1
    }

    pub(super) fn note_birth(&mut self,key:&Key,pid:i32,visit:u64,birth:u64){
        if let Some(i)=self.position(key){
            let session=&mut self.entries[i].session;
            if session.pid==Some(pid)&&session.process_visit==visit&&session.process_birth.is_none(){
                session.process_birth=Some(birth);
            }
        }
    }

    pub fn apply(&mut self, change: Change, now_ms: u64) -> Option<Pop> {
        let key = change.key().clone();
        if matches!(change, Change::Ended { .. }) {
            if let Some(i) = self.position(&key) {
                self.entries.remove(i);
            }
            return None;
        }
        let i = self.index_or_create(&key, now_ms);
        if matches!(change,Change::Seen{pid:Some(_),..}){
            self.next_process_visit=self.next_process_visit.checked_add(1).expect("buddy process visit exhausted");
        }
        let process_visit=self.next_process_visit;
        let entry = &mut self.entries[i];
        let session = &mut entry.session;
        let set_state = |session: &mut Session, state: BuddyState| {
            if session.state != state {
                session.state = state;
                session.since_ms = now_ms;
            }
        };
        match change {
            Change::Seen { folder, pid, transcript, .. } => {
                session.heard_ms = now_ms;
                if !folder.as_os_str().is_empty() {
                    session.folder = folder;
                }
                if pid.is_some() {
                    // A newly heard explicit hook identifies the current session;
                    // discard a process receipt requested before it, even in the same millisecond.
                    session.process_birth=None;
                    session.process_visit=process_visit;
                    session.pid = pid;
                }
                if transcript.is_some() {
                    session.transcript = transcript;
                }
                None
            }
            Change::TurnBegan { .. } => {
                entry.over = false;
                session.turn_began_ms = Some(now_ms);
                session.took_ms = None;
                session.ask = None;
                session.error = None;
                set_state(session, BuddyState::Working);
                None
            }
            Change::Active { .. } => {
                // A tool starting is not an answer, and a late one does not wake a finished turn.
                if entry.over || session.state == BuddyState::NeedsYou {
                    return None;
                }
                set_state(session, BuddyState::Working);
                None
            }
            Change::Answered { ask, .. } => {
                if entry.over {
                    return None;
                }
                if session.state == BuddyState::NeedsYou
                    && let (Some(waiting), Some(done)) = (&session.ask, &ask)
                    && !answers(done, waiting)
                {
                    return None;
                }
                session.ask = None;
                set_state(session, BuddyState::Working);
                None
            }
            Change::Interrupted { .. } => {
                // Only a waiting session is cleared; this is not an answer and does not set the "over" flag.
                if session.state == BuddyState::NeedsYou {
                    session.ask = None;
                    set_state(session, BuddyState::Idle);
                }
                None
            }
            Change::WaitingForInput { .. } => {
                // Never an ask and never a bubble: it comes after every turn. Only a session still shown Working falls
                // back to Idle. The turn is not marked over, so a tool event that does follow wakes it again.
                if session.state == BuddyState::Working {
                    set_state(session, BuddyState::Idle);
                }
                None
            }
            Change::Asked { ask, .. } => {
                // An ask means the turn is live again, so a following `Answered` counts.
                entry.over = false;
                session.ask = Some(ask);
                set_state(session, BuddyState::NeedsYou);
                // A newer ask restarts the clock even when the session was already waiting.
                session.since_ms = now_ms;
                Some(Pop { key, state: BuddyState::NeedsYou })
            }
            Change::Finished { last_said, .. } => {
                session.took_ms = session.turn_began_ms.map(|began| now_ms.saturating_sub(began));
                let worth_it = session.took_ms.is_some_and(|took| took >= FINISH_WORTH_A_BUBBLE_MS);
                entry.over = true;
                session.turn_began_ms = None;
                session.ask = None;
                session.last_said = last_said;
                set_state(session, BuddyState::Ready);
                worth_it.then_some(Pop { key, state: BuddyState::Ready })
            }
            Change::Failed { error, .. } => {
                entry.over = true;
                session.took_ms = session.turn_began_ms.map(|began| now_ms.saturating_sub(began));
                session.turn_began_ms = None;
                session.ask = None;
                session.error = Some(error);
                set_state(session, BuddyState::Blocked);
                Some(Pop { key, state: BuddyState::Blocked })
            }
            // Ended returned above.
            Change::Ended { .. } => None,
        }
    }

    /// By state order, then the session that has been in its state longest; ties keep the order they arrived in.
    pub fn rows(&self) -> Vec<&Session> {
        let mut rows: Vec<&Session> = self.entries.iter().map(|e| &e.session).collect();
        rows.sort_by_key(|s| (s.state, s.since_ms));
        rows
    }

    /// The most urgent state on the board; `Idle` when it is empty.
    pub fn top(&self) -> BuddyState {
        self.entries.iter().map(|e| e.session.state).min().unwrap_or(BuddyState::Idle)
    }

    pub fn get(&self, key: &Key) -> Option<&Session> {
        self.position(key).map(|i| &self.entries[i].session)
    }

    /// Clears a finished or stuck row the person has seen. A waiting ask stays until it is answered.
    pub fn dismiss(&mut self, key: &Key) {
        let Some(i) = self.position(key) else { return };
        let session = &mut self.entries[i].session;
        if matches!(session.state, BuddyState::Ready | BuddyState::Blocked) {
            session.state = BuddyState::Idle;
            session.ask = None;
            session.error = None;
        }
    }

    /// Whether anything is happening that the helper must keep watching.
    pub fn live(&self) -> bool {
        self.entries.iter().any(|e| matches!(e.session.state, BuddyState::NeedsYou | BuddyState::Working))
    }
}

#[cfg(test)]
#[path = "a_buddy_shows_what_most_needs_you_tests.rs"]
mod a_buddy_shows_what_most_needs_you_tests;
