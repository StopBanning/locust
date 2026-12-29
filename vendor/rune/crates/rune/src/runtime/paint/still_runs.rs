//! Runs of hidden rows whose answers still stand from the last picture.
//!
//! An app draws several pictures for one commit: a spinner turns, a word fades in. `unseen` made a hidden row cheap, but
//! every picture still asked each of them. What the pass writes down about a plain element out of sight follows from the
//! commit, the window, its own place, its growth row and what its parent hands down. So the pass remembers which
//! neighbouring elements took the short road and what the parents outside each run handed down, and the next picture
//! passes over a run while none of that has changed, leaving last time's answers where they are.
//!
//! With the road on `check` the run is walked all the same, and what the pass writes must be what was standing there.
use super::*;

/// A run shorter than this costs as much to remember as to walk.
const SHORTEST: usize = 8;

/// What every answer of a pass follows from. Another one of these and no run stands.
#[derive(Clone, Copy, PartialEq)]
struct Pass {
    commit: u64,
    elements: usize,
    window: [f32; 4],
    scale: f32,
}

#[derive(Clone, Copy)]
struct Run {
    start: usize,
    end: usize,
    /// Where its parents outside the run are, in the same pass's `above`.
    above: (usize, usize),
}

#[derive(Default)]
struct Runs {
    runs: Vec<Run>,
    above: Vec<(usize, Inh)>,
}

/// What stood in a run that `check` walks again.
struct Standing {
    start: usize,
    drawn: Vec<[f32; 4]>,
    scale: Vec<f32>,
    inh: Vec<Inh>,
}

#[derive(Default)]
pub(in crate::runtime) struct StillRuns {
    pass: Option<Pass>,
    last: Runs,
    now: Runs,
    /// The next of `last` the pass comes to.
    next: usize,
    /// The run the pass is in: its last entry in `now` still grows.
    open: bool,
    /// `row_dy`, `row_h` and `row_mask` of the last pass.
    rows: [Vec<f32>; 3],
    moved: Vec<NodeId>,
    standing: Option<Standing>,
}

impl StillRuns {
    /// Ends the run being written, and forgets it when it is short.
    fn close(&mut self) {
        if !std::mem::take(&mut self.open) { return; }
        if let Some(run) = self.now.runs.last().filter(|r| r.end - r.start < SHORTEST) {
            self.now.above.truncate(run.above.0);
            self.now.runs.pop();
        }
    }
}

impl<S: 'static> Runtime<S> {
    /// Readies the pass's places for each element. Those of the runs that may still stand keep their answers.
    pub(super) fn begin_still_runs(&mut self, road: u8, window: [f32; 4]) {
        let elements = self.nodes.len();
        let all_known = self.scene.take_moved(&mut self.still.moved);
        let pass = (road != unseen::UNSEEN_OFF && self.layer_paint_order.is_empty() && self.paint_rank.is_none())
            .then_some(Pass { commit: self.commit_gen, elements, window, scale: self.env.scale });
        let stands = all_known && pass.is_some() && pass == self.still.pass
            && self.inh_scratch.len() == elements && self.drawn.len() == elements && self.drawn_scale.len() == elements;
        let still = &mut self.still;
        still.pass = pass;
        still.close();
        std::mem::swap(&mut still.last, &mut still.now);
        still.now.runs.clear();
        still.now.above.clear();
        still.next = 0;
        still.standing = None;
        if !stands {
            still.last.runs.clear();
            self.inh_scratch.clear();
            self.inh_scratch.resize(elements, Inh::default());
            self.drawn.clear();
            self.drawn.resize(elements, [0.0; 4]);
            self.drawn_scale.clear();
            self.drawn_scale.resize(elements, 1.0);
            return;
        }
        for id in &still.moved {
            let Some(&i) = self.node_index.get(id) else { continue };
            let k = still.last.runs.partition_point(|r| r.end <= i);
            if still.last.runs.get(k).is_some_and(|r| r.start <= i) { still.last.runs.remove(k); }
        }
        let mut from = 0;
        for k in 0..=self.still.last.runs.len() {
            let (start, end) = self.still.last.runs.get(k).map_or((elements, elements), |r| (r.start, r.end));
            self.clear_places(from, start);
            from = end;
        }
    }

    fn clear_places(&mut self, from: usize, to: usize) {
        self.inh_scratch[from..to].fill(Inh::default());
        self.drawn[from..to].fill([0.0; 4]);
        self.drawn_scale[from..to].fill(1.0);
    }

    /// Places the growth rows, and drops each run one of them moved in.
    pub(super) fn place_growth_rows_under_still_runs(&mut self) {
        let [dy, h, mask] = &mut self.still.rows;
        std::mem::swap(dy, &mut self.row_dy);
        std::mem::swap(h, &mut self.row_h);
        std::mem::swap(mask, &mut self.row_mask);
        self.place_growth_rows();
        let mut k = 0;
        while let Some(&Run { start, end, .. }) = self.still.last.runs.get(k) {
            let [dy, h, mask] = &self.still.rows;
            if dy[start..end] == self.row_dy[start..end] && h[start..end] == self.row_h[start..end] && mask[start..end] == self.row_mask[start..end] {
                k += 1;
            } else {
                self.still.last.runs.remove(k);
                self.clear_places(start, end);
            }
        }
    }

    /// Where the pass goes on, when a run that starts at `i` still stands.
    pub(super) fn pass_over(&mut self, i: usize, road: u8) -> Option<usize> {
        let &run = self.still.last.runs.get(self.still.next)?;
        if run.start != i { return None; }
        self.still.next += 1;
        let (start, end) = (run.start, run.end);
        if self.still.last.above[run.above.0..run.above.1].iter().any(|(parent, inh)| self.inh_scratch[*parent] != *inh) {
            self.clear_places(start, end);
            return None;
        }
        if road == unseen::UNSEEN_CHECK {
            self.still.standing = Some(Standing {
                start,
                drawn: self.drawn[start..end].to_vec(),
                scale: self.drawn_scale[start..end].to_vec(),
                inh: self.inh_scratch[start..end].to_vec(),
            });
            self.clear_places(start, end);
            return None;
        }
        self.still.close();
        let from = self.still.now.above.len();
        self.still.now.above.extend_from_slice(&self.still.last.above[run.above.0..run.above.1]);
        self.still.now.runs.push(Run { above: (from, self.still.now.above.len()), ..run });
        self.unseen_rows += end - start;
        self.still_rows += end - start;
        Some(end)
    }

    /// Adds element `i`, which took the short road, to the run before it or starts one.
    pub(super) fn note_unseen(&mut self, i: usize) {
        if self.still.pass.is_none() { return; }
        let Some(parent) = self.nodes[i].parent else { return };
        if !self.still.open || self.still.now.runs.last().is_none_or(|r| r.end != i) {
            self.still.close();
            let at = self.still.now.above.len();
            self.still.now.runs.push(Run { start: i, end: i, above: (at, at) });
            self.still.open = true;
        }
        let now = &mut self.still.now;
        let Some(run) = now.runs.last_mut() else { return };
        run.end = i + 1;
        if parent < run.start && !now.above[run.above.0..].iter().rev().any(|a| a.0 == parent) {
            now.above.push((parent, self.inh_scratch[parent]));
            run.above.1 = now.above.len();
        }
    }

    /// Holds a run `check` walked again against what stood there, once the pass is past it.
    pub(super) fn check_standing(&mut self, at: usize) {
        let Some(was) = self.still.standing.take_if(|s| at >= s.start + s.drawn.len()) else { return };
        for k in 0..was.drawn.len() {
            let i = was.start + k;
            assert!(!self.seen[i], "{} stood in a hidden run, and can be seen", self.nodes[i].path);
            let (stood, walked) = ((was.drawn[k], was.scale[k], was.inh[k]), (self.drawn[i], self.drawn_scale[i], self.inh_scratch[i]));
            assert!(stood == walked, "the answer kept for {} no longer stands:\n kept {stood:?}\n walked {walked:?}", self.nodes[i].path);
        }
        self.still_rows += was.drawn.len();
    }
}
