//! The window's side of `locust_core::cover_activity` (Electron's `useCoverActivity`): it tells the rule what the
//! window did since the last poll (focus, reduced motion, the platform's last input), and answers whether motion that
//! follows the rule rests. Settings' face legend follows it; Home's cover, when the Rust app has one, will too.
//!
//! Not carried: a hidden window (`visibilitychange`). Rune tells the app about focus, not about being minimised or
//! covered; a hidden window has lost focus first, so it already rests.

use super::*;
use locust_core::cover_activity::{is_stoppable, work_signature, CoverActivity};

/// The inputs to the signature already held by `CoverActivity`. Compare their contents
/// because data may land between Home's poll and the visual tail, even on one frame.
pub(super) struct WorkInputs {
    recent: Vec<(String, String)>,
    seen_live: Vec<String>,
    open: Option<(String, usize)>,
}

impl WorkInputs {
    fn open(s: &State) -> Option<(&str, usize)> {
        s.ledger.as_ref().map(|pane| (pane.snapshot.tip.as_str(), pane.items.len()))
    }

    fn read(s: &State) -> Self {
        Self {
            recent: s.recent.iter().map(|row| (row.id.clone(), row.state.clone())).collect(),
            seen_live: s.seen_live.clone(),
            open: Self::open(s).map(|(id, len)| (id.to_owned(), len)),
        }
    }

    fn matches(&self, s: &State) -> bool {
        self.open.as_ref().map(|(id, len)| (id.as_str(), *len)) == Self::open(s)
            && self.seen_live == s.seen_live
            && self.recent.len() == s.recent.len()
            && self.recent.iter().zip(&s.recent).all(|((id, state), row)| *id == row.id && *state == row.state)
    }
}

#[cfg(test)]
thread_local! {
    static SIGNATURE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What the window hands the cover (`workSignature`, 0.623): each stoppable run in `s.recent` (or `s.seen_live`),
/// by its id, phase, and item count (when open in `s.ledger`), never the runs map itself.
fn work_of(s: &State) -> String {
    #[cfg(test)]
    SIGNATURE_BUILDS.with(|n| n.set(n.get() + 1));
    let active_len = |id: &str| {
        s.ledger
            .as_ref()
            .filter(|pane| pane.snapshot.tip == id)
            .map_or(0, |pane| pane.items.len())
    };
    let mut entries: Vec<(&str, &str, usize)> = s
        .recent
        .iter()
        .map(|row| (row.id.as_str(), row.state.as_str(), active_len(&row.id)))
        .collect();
    for id in &s.seen_live {
        if !entries.iter().any(|(k, _, _)| *k == id.as_str()) {
            entries.push((id.as_str(), "running", active_len(id)));
        }
    }
    work_signature(entries, is_stoppable)
}

/// In `poll`, before anything asks `away`. `last_input` is `rune::last_input()`; tests pass their own.
pub(crate) fn observe(s: &mut State, now: f64, last_input: Option<rune::time::Instant>) {
    let reduced = s.reduced_motion.get();
    let work = if s.cover.is_none() || s.cover_work_inputs.as_ref().is_none_or(|inputs| !inputs.matches(s)) {
        let work = work_of(s);
        s.cover_work_inputs = Some(WorkInputs::read(s));
        Some(work)
    } else {
        None
    };
    let cover = s.cover.get_or_insert_with(|| CoverActivity::new(now, s.window_focused, false, reduced));
    if cover.focused() != s.window_focused {
        cover.set_focused(s.window_focused, now);
    }
    if cover.reduced() != reduced {
        cover.set_reduced(reduced, now);
    }
    if last_input.is_some() && last_input != s.cover_input_seen {
        s.cover_input_seen = last_input;
        cover.touch(now);
    }
    if let Some(work) = work {
        cover.work(&work, now);
    }
}

/// Whether motion that follows the cover's rule rests now (`presence.away()`).
pub(crate) fn away(s: &State, now: f64) -> bool {
    s.cover.as_ref().map_or(!s.window_focused || s.reduced_motion.get(), |cover| cover.away(now))
}

/// Until when a face may come alive on its own (`useAwake`): the time the cover next rests, or None while it rests.
pub(crate) fn awake_until(s: &State, now: f64) -> Option<f64> {
    let cover = s.cover.as_ref()?;
    if cover.away(now) {
        return None;
    }
    Some(cover.rests_in(now).map_or(f64::INFINITY, |left| now + left))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, state: &str) -> ConversationRow {
        ConversationRow {
            id: id.into(),
            teammate: String::new(),
            title: String::new(),
            started_by: "the person".into(),
            state: state.into(),
            updated: String::new(),
        }
    }

    // case: is what the app hands the cover, never the map itself
    #[test]
    fn is_what_the_app_hands_the_cover_never_the_map_itself() {
        let mut s = State::default();
        s.window_focused = true;
        s.recent = vec![row("run_a", "running"), row("run_b", "completed")];
        observe(&mut s, 0.0, None);
        assert!(!away(&s, 0.0));
        // Routine rebuild of `s.recent` with the same runs does not reset the rest clock.
        s.recent = vec![row("run_b", "completed"), row("run_a", "running")];
        observe(&mut s, 30.0, None);
        assert!(away(&s, 45.0), "rebuilt list with same runs still rests at 45 s");
        // Real work arriving (a new running run) wakes the cover via work_signature.
        s.recent.push(row("run_c", "starting"));
        observe(&mut s, 50.0, None);
        assert!(!away(&s, 50.0), "new running run wakes the cover");
        assert!(away(&s, 95.0), "rests again 45 s later");
    }

    #[test]
    fn observations_share_a_signature_until_work_changes_between_them() {
        let mut s = State::default();
        crate::team_scene(&mut s);
        s.window_focused = true;
        s.recent = vec![row("run_a", "running")];
        s.seen_live.clear();
        s.ledger = Some(LedgerPane {
            header: s.teammates[0].clone(),
            conversation: Conversation::default(),
            items: Vec::new(),
            dir: std::path::PathBuf::new(),
            worker: None,
            snapshot: ledger::Snapshot { tip: "run_a".into(), ..Default::default() },
            cold_tip: None,
            due: 0.0,
            loading: false,
            after_tip: None,
            after_tip_deadline: None,
            backoff: 0.0,
        });
        SIGNATURE_BUILDS.with(|n| n.set(0));
        let builds = || SIGNATURE_BUILDS.with(std::cell::Cell::get);

        observe(&mut s, 0.0, None);
        s.recent[0].updated = "a new list timestamp".into();
        observe(&mut s, 0.0, None);
        observe(&mut s, 45.0, None);
        assert_eq!(builds(), 1);
        assert!(away(&s, 45.0));

        // Data arrives after the first observation of this wake.
        s.seen_live.push("run_b".into());
        observe(&mut s, 45.0, None);
        assert_eq!(builds(), 2);
        assert!(!away(&s, 45.0));
        observe(&mut s, 90.0, None);
        assert_eq!(builds(), 2);
        assert!(away(&s, 90.0));

        s.recent[0].state = "cancelling".into();
        observe(&mut s, 90.0, None);
        assert_eq!(builds(), 3);
        assert!(!away(&s, 90.0));
        observe(&mut s, 135.0, None);
        assert_eq!(builds(), 3);
        assert!(away(&s, 135.0));

        s.ledger.as_mut().unwrap().items.push(ledger::Item::Assistant {
            item_id: "a1".into(),
            text: "More work".into(),
            r#final: false,
        });
        observe(&mut s, 135.0, None);
        assert_eq!(builds(), 4);
        assert!(!away(&s, 135.0));
    }
}
