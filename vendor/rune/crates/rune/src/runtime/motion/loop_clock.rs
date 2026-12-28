//! Loops keep the app's time. Animation time drops most of what a covered, hidden, idle or
//! suspended window spends, so motion never teleports. A periodic loop is a rhythm, though,
//! often one an app keys to its own clock with `LoopSpec::delay`, and two loops started at
//! different times fell out of step by whatever animation time dropped between their starts:
//! a shimmer's window and the bright copy that slides back inside it stopped cancelling, and
//! the copy sat off its label. Every periodic loop gets the time animation time dropped
//! before any commit can start another, and a frame's commits start loops at the frame's
//! presented time, so loops whose delays come from the app clock stay in step however late
//! each mounts.
use super::*;

/// Below this, a difference between the clocks is a frame's timing jitter, not dropped time.
const JITTER: f64 = 1.0 / 30.0;

#[derive(Default)]
struct AmbientEpoch {
    held: Option<(f64, f64)>,
    lost_animation: f64,
    lost_wall: f64,
    resumed_at: Option<f64>,
    last: Option<(f64, f64)>,
    owed: f64,
}

impl AmbientEpoch {
    fn set_away(&mut self, away: bool, t: f64, last_wall: f64, now: f64) -> bool {
        match (away, self.held) {
            (true, None) => {
                self.held = Some((t, last_wall));
                self.resumed_at = None;
            }
            (false, Some((at, wall))) => {
                self.held = None;
                self.lost_animation += t - at;
                self.lost_wall += now.max(last_wall) - wall;
                self.resumed_at = Some(now.max(last_wall));
            }
            _ => return false,
        }
        true
    }

    // A compositor catch-up that reaches over the return edge includes time spent away.
    // Normal owner frames (dt) and input timers still run; only ambient catches are trimmed.
    fn after_resume(&mut self, clock: f64, catch_up: f64, dt: f64, scale: f64) {
        if let Some(resumed) = self.resumed_at.take() {
            self.lost_animation += (catch_up - (clock - resumed - dt).max(0.0)).max(0.0) * scale;
        }
    }

    fn times(&self, node_time: f64, node_scale: f64, t: f64, wall: f64) -> (f64, f64) {
        let (anim_held, wall_held) = self.held.map_or((0.0, 0.0), |(at, w)| (t - at, wall - w));
        (node_time - (self.lost_animation + anim_held) * node_scale, wall - self.lost_wall - wall_held)
    }

    fn catch_up(&mut self, t: f64, clock: f64, end: f64, k: f64) -> f64 {
        let (end, clock) = self.times(end, 1.0, t, clock);
        if self.held.is_some() { return 0.0; }
        if let Some((last_clock, last_end)) = self.last {
            self.owed = (self.owed + (clock - last_clock) * k - (end - last_end)).max(-JITTER);
        }
        self.last = Some((clock, end));
        if self.owed > JITTER { std::mem::take(&mut self.owed) } else { 0.0 }
    }
}

#[derive(Default)]
pub(super) struct LoopClock {
    normal: AmbientEpoch,
    shown: AmbientEpoch,
    /// The step this frame still takes after its commits; loops they start begin after it.
    lead: f64,
}

impl LoopClock {
    fn epoch(&self, while_unfocused: bool) -> &AmbientEpoch {
        if while_unfocused { &self.shown } else { &self.normal }
    }
}

impl<S: 'static> Runtime<S> {
    /// Whether the root's ambient effects are currently held (equivalent to `data-away`).
    pub fn ambient_away(&self) -> bool { self.loop_clock.normal.held.is_some() }

    /// Native focus and drawable-visibility edges land on the same window-local clocks.
    pub(super) fn sync_ambient_presence(&mut self) {
        let now = self.now_clock();
        let hidden = !self.surface_visible;
        let normal = self.loop_clock.normal.set_away(hidden || self.window_focused == Some(false), self.t, self.clock, now);
        let shown = self.loop_clock.shown.set_away(hidden, self.t, self.clock, now);
        if normal || shown {
            // A sleeping deadline belonged to the old clock mapping. The next presented
            // frame re-arms any visible loop on its rebased clock.
            self.loop_wake = None;
            if !self.loops.is_empty() { self.dirty = true; }
        }
    }

    pub(super) fn loop_active_here(&self, track: &rune_motion::LoopTrack) -> bool {
        self.loop_clock.epoch(track.while_unfocused()).held.is_none()
    }

    pub(super) fn loop_times(&self, id: NodeId, while_unfocused: bool) -> (f64, f64) {
        self.modal_loop_holds.get(&id).copied().unwrap_or_else(|| self.open_loop_times(id, while_unfocused))
    }

    fn open_loop_times(&self, id: NodeId, while_unfocused: bool) -> (f64, f64) {
        let store = self.scene.store();
        self.loop_clock.epoch(while_unfocused).times(store.node_time(id),
            f64::from(store.node_time_scale(id)), self.t, self.clock)
    }

    /// The same retained modal membership used by input bounds visual work.
    /// Covered loops retain their sampled pose even while a foreground action
    /// draws another frame. Revealing lets periodic wall-clock cycles resume
    /// at the current clock (as the CSS cycles do), never restarting them.
    pub(super) fn hold_covered_loops(&mut self) {
        if self.active_modal().is_none() {
            self.modal_loop_holds.clear();
            return;
        }
        let mut held = std::mem::take(&mut self.modal_loop_holds);
        held.retain(|id, _| self.loops.contains_key(id) && self.node_index.get(id).is_some_and(|&i| !self.allowed(i)));
        for (id, track) in &self.loops {
            if self.node_index.get(id).is_some_and(|&i| !self.allowed(i)) {
                held.entry(*id).or_insert_with(|| self.open_loop_times(*id, track.while_unfocused()));
            }
        }
        self.modal_loop_holds = held;
    }

    /// Before a frame's commits, which then step `dt` more.
    pub(super) fn keep_loops_on_clock(&mut self, catch_up: f64, dt: f64) {
        let k = f64::from(self.time_scale);
        self.loop_clock.normal.after_resume(self.clock, catch_up, dt, k);
        self.loop_clock.shown.after_resume(self.clock, catch_up, dt, k);
        self.loop_clock.lead = dt * k;
        self.catch_loops_up();
    }

    /// Gives running loops the app time animation time dropped since they last caught up.
    /// Commits call it too, so a loop a hidden wake starts isn't given time from before it.
    pub(super) fn catch_loops_up(&mut self) {
        let k = f64::from(self.time_scale);
        let end = self.t + self.loop_clock.lead;
        let owed = [self.loop_clock.normal.catch_up(self.t, self.clock, end, k),
                    self.loop_clock.shown.catch_up(self.t, self.clock, end, k)];
        if owed == [0.0; 2] { return; }
        for (id, track) in &mut self.loops {
            track.advance(owed[usize::from(track.while_unfocused())] * f64::from(self.scene.store().node_time_scale(*id)));
        }
    }

    /// Where a loop a commit starts at local clock time `t` begins.
    pub(super) fn loop_start(&self, id: NodeId, t: f64, while_unfocused: bool) -> f64 {
        if self.loop_clock.epoch(while_unfocused).held.is_some() { t }
        else { t + self.loop_clock.lead * f64::from(self.scene.store().node_time_scale(id)) }
    }

    /// The frame's step: commits after it start their loops where they are.
    pub(super) fn loops_stepped(&mut self) {
        self.loop_clock.lead = 0.0;
    }

    /// Runs each of `nodes` from `scales.len()` on at its `El::time_scale` times its parent's,
    /// pushing the products onto `scales`. `exiting` nodes drop their own factor, which the app
    /// can no longer change, and follow their parent's. A node whose clock changes keeps its
    /// place: the store rebases its tracks, and its reveal words and loop shift by the same amount.
    pub(super) fn sync_time_scales(&mut self, nodes: &[Node], scales: &mut Vec<f32>, exiting: bool) {
        for n in &nodes[scales.len()..] {
            let own = if exiting { 1.0 } else { n.time_scale };
            let k = own * n.parent.and_then(|p| scales.get(p).copied()).unwrap_or(1.0);
            scales.push(k);
            // Unmounted at once this commit: its clock went with it. (Present nodes not yet in
            // the scene get theirs now, before their first tracks.)
            if exiting && !self.scene.contains(n.id) { continue; }
            let store = self.scene.store_mut();
            let before = store.node_time(n.id);
            let old_scale = store.node_time_scale(n.id);
            store.set_node_time_scale(n.id, k);
            let shift = store.node_time(n.id) - before;
            if shift != 0.0 {
                if let Some(st) = self.reveals.get_mut(&n.id) {
                    for w in &mut st.words { w.1 += shift; }
                }
            }
            // A held node's virtual clock also retains its place through clock-scale edits.
            if let Some(l) = self.loops.get(&n.id) {
                let policy = l.while_unfocused();
                let after = self.loop_times(n.id, policy).0;
                let scale = old_scale;
                let prior = self.loop_clock.epoch(policy).times(before, f64::from(scale), self.t, self.clock).0;
                if after != prior { self.loops.get_mut(&n.id).unwrap().shift(after - prior); }
            }
        }
    }
}
