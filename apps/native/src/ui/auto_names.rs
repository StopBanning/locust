//! The window's part of short names (core conversation_names.rs): which conversations have none, asked for one at a
//! time, newest first, off the window's thread. It works from the list the sidebar shows, so it names what the person
//! sees however it was started, and the ones they already have.
use crate::{State, conversation_list::{SidebarMission, held_for}};
use locust_core::conversation_names::{self as names, Named};
use rune::Latest;
use std::{collections::{HashMap, HashSet}, time::{Duration, Instant}};

/// The newest conversations looked through each time the list is read.
const LOOKS: usize = 200;
/// The list is drawn for new names at most this often. A first start has up to 200 to give, about four a second, and
/// each drawing also glides the rows it changed: the window worked without a rest for 50 seconds (27 Dec 2026).
const DRAW_EVERY: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct AutoNames {
    held: HashMap<String, Named>,
    read: bool,
    job: Latest<Landed>,
    /// From asking until the answer is taken. The job itself is no longer pending once its answer has landed, and asking
    /// again then would throw that answer away.
    asking: bool,
    /// Names taken and not drawn yet, and when the list was last drawn for one.
    fresh: bool,
    drawn: Option<Instant>,
    /// Asked this launch and left unanswered: no model here, or a file that would not take it.
    passed: HashSet<String>,
    /// A test's model; without one a test asks nothing.
    #[cfg(test)]
    pub(super) model: Option<fn(&str, &str) -> Option<String>>,
}

enum Landed {
    Read(HashMap<String, Named>),
    Name(String, Option<Named>),
}

impl AutoNames {
    pub(super) fn set_waker(&self, waker: rune::Waker) {
        self.job.set_waker(waker);
    }

    #[cfg(not(test))]
    fn asker(&self) -> Option<fn(&str, &str) -> Option<String>> {
        cfg!(target_os = "macos").then_some(names::ask_this_mac)
    }

    #[cfg(test)]
    fn asker(&self) -> Option<fn(&str, &str) -> Option<String>> {
        self.model
    }
}

/// What a row is called: the name the person gave it, else the short one, else nothing and its first line stands.
pub(super) fn name_for<'a>(s: &'a State, mission: &SidebarMission) -> Option<&'a String> {
    held_for(mission, &s.org.titles).or_else(|| short_name(s, mission))
}

fn short_name<'a>(s: &'a State, mission: &SidebarMission) -> Option<&'a String> {
    s.auto_names.held.get(mission.root_id.as_deref().unwrap_or(&mission.mission_id))?.name.as_ref()
}

/// The first line a short name stands in for, for the row's hover: a name leaves out what the person may look for.
pub(super) fn first_line(s: &State, mission: &SidebarMission) -> Option<String> {
    if held_for(mission, &s.org.titles).is_some() || short_name(s, mission).is_none() {
        return None;
    }
    let root = mission.root_id.as_deref().unwrap_or(&mission.mission_id);
    let line = locust_core::ledger::mission_title(&s.ledger_summaries.get(root)?.words);
    let short: String = line.chars().take(200).collect();
    (!short.is_empty()).then(|| if short.len() < line.len() { format!("{short}\u{2026}") } else { short })
}

/// The next to name: its id, the message to name it from and which of the conversation's messages that is.
fn next(s: &State) -> Option<(String, String, usize)> {
    crate::sidebar::recent_missions(s).iter().take(LOOKS).find_map(|mission| {
        let root = mission.root_id.as_deref()?;
        if held_for(mission, &s.org.titles).is_some() || s.auto_names.passed.contains(root) {
            return None;
        }
        let first = s.ledger_summaries.get(root)?;
        // A person's own, or another app's for them. A relay, a routine or a side question is called by where it came from.
        if !matches!(first.started_by_kind.as_deref(), None | Some("mcp")) {
            return None;
        }
        let messages: Vec<&str> = std::iter::once(root)
            .chain(mission.member_ids.iter().map(String::as_str).filter(|id| *id != root))
            .filter_map(|id| s.ledger_summaries.get(id).map(|m| m.words.as_str()))
            .collect();
        let at = names::next_message(s.auto_names.held.get(root), &messages)?;
        Some((root.to_owned(), messages[at - 1].to_owned(), at))
    })
}

/// Ask for the next name, if one is wanted and none is being asked for.
pub(super) fn look(s: &mut State) {
    if s.demo || s.auto_names.asking {
        return;
    }
    let (Some(store), Some(ask)) = (s.data.clone(), s.auto_names.asker()) else { return };
    if !s.auto_names.read {
        s.auto_names.asking = true;
        s.auto_names.job.request((), move |()| Landed::Read(names::load(&store)));
        return;
    }
    if let Some((root, words, at)) = next(s) {
        s.auto_names.asking = true;
        s.auto_names.job.request((), move |()| {
            let named = names::name(&store, &root, &words, at, &ask);
            Landed::Name(root, named)
        });
    }
}

/// True when the list should be drawn again: for the first name at once, then for those that came in the last
/// [`DRAW_EVERY`] together, and for the last ones when no more are being asked for.
pub(super) fn poll(s: &mut State) -> bool {
    let Some(landed) = s.auto_names.job.take() else { return false };
    s.auto_names.asking = false;
    let changed = match landed {
        Landed::Read(held) => {
            s.auto_names.read = true;
            let any = !held.is_empty();
            s.auto_names.held = held;
            any
        }
        Landed::Name(root, Some(named)) => {
            let any = named.name.is_some();
            s.auto_names.held.insert(root, named);
            any
        }
        Landed::Name(root, None) => {
            s.auto_names.passed.insert(root);
            false
        }
    };
    look(s);
    let names = &mut s.auto_names;
    names.fresh |= changed;
    if !names.fresh || names.asking && names.drawn.is_some_and(|at| at.elapsed() < DRAW_EVERY) {
        return false;
    }
    names.fresh = false;
    names.drawn = Some(Instant::now());
    true
}

#[cfg(test)]
#[path = "auto_names_tests.rs"]
mod tests;
