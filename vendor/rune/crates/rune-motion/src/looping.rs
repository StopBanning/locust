//! Clock-driven periodic and finite motion. Visibility is a renderer decision, not a second clock.
use crate::{Animated, Beat, Cycle, Easing, Sequence, PropClass, Spring};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoopKind {
    Opacity { low: f32, high: f32 },
    /// Piecewise-linear, wall-clock opacity with a bounded frame rate.
    OpacityCycle(Cycle),
    /// Piecewise-constant wall-clock opacity, with a wake on each slot boundary.
    SteppedOpacityCycle { cycle: Cycle, slots: std::num::NonZeroU16 },
    /// An eased cycle with its offset measured in points, not fractions of the box.
    ShiftedCycle { opacity: Cycle, y: Cycle, easing: Easing },
    /// An eased vertical keyframe cycle, in fractions of the node’s height.
    VerticalCycle { cycle: Cycle, easing: Easing },
    /// Finite opacity/scale choreography; holds its last pose at rest.
    Sequence(Sequence),
    Rotation,
    /// An eased one-way sweep that wraps, in fractions of the node's own size (an
    /// indeterminate progress segment). Descendants and hit tests follow it.
    Slide { from: [f32; 2], to: [f32; 2] },
    /// A `Slide` swept along `easing` instead of ease-in-out ([`LoopSpec::easing`]).
    SlideEased { from: [f32; 2], to: [f32; 2], easing: Easing },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopSpec {
    pub period: f64,
    pub delay: f64,
    pub kind: LoopKind,
    /// Draw this loop at most this many times a second (CSS `steps()` pacing), waking for each
    /// step instead of asking for every display frame. `None` follows the display.
    pub max_fps: Option<f32>,
    /// A visible loading surface may keep its own motion behind a non-key window.
    pub while_unfocused: bool,
}

impl LoopSpec {
    pub fn sequence(frames: Sequence) -> Self {
        Self { period: frames.duration(), delay: frames.delay, kind: LoopKind::Sequence(frames), max_fps: None, while_unfocused: false }
    }
    pub fn cycle(cycle: Cycle) -> Self {
        Self { period: f64::from(cycle.period), delay: 0.0, kind: LoopKind::OpacityCycle(cycle), max_fps: None, while_unfocused: false }
    }
    /// Sample each equal slot once, and wake on wall-clock slot boundaries rather
    /// than at a fixed interval from the previous paint (which can drift).
    pub fn stepped_cycle(cycle: Cycle, period: f64, slots: std::num::NonZeroU16) -> Self {
        Self { period, kind: LoopKind::SteppedOpacityCycle { cycle, slots }, ..Self::cycle(cycle) }
    }
    /// Run an opacity and vertical-offset curve on the same clock, with easing between each pair of stops.
    pub fn shifted_cycle(opacity: Cycle, y: &'static [(f32, f32)], easing: Easing) -> Self {
        Self {
            period: f64::from(opacity.period), delay: f64::from(opacity.period) * f64::from(opacity.phase), max_fps: None, while_unfocused: false,
            kind: LoopKind::ShiftedCycle { opacity: Cycle { phase: 0.0, ..opacity }, y: Cycle { phase: 0.0, stops: y, still: 0.0, ..opacity }, easing },
        }
    }
    /// A stepped or eased periodic vertical translation without changing layout. Its
    /// caller already wakes frames for the surface whose wrapper this translates.
    pub fn vertical_cycle(cycle: Cycle, easing: Easing) -> Self {
        Self { period: f64::from(cycle.period), delay: 0.0, kind: LoopKind::VerticalCycle { cycle, easing }, max_fps: Some(cycle.fps), while_unfocused: false }
    }
    pub const fn opacity(period: f64, delay: f64, low: f32, high: f32) -> Self {
        Self { period, delay, kind: LoopKind::Opacity { low, high }, max_fps: None, while_unfocused: false }
    }
    pub const fn rotation(period: f64) -> Self {
        Self { period, delay: 0.0, kind: LoopKind::Rotation, max_fps: None, while_unfocused: false }
    }
    /// Reduced motion holds the sweep's midpoint; removal cools it back to no offset.
    pub const fn slide(period: f64, from: [f32; 2], to: [f32; 2]) -> Self {
        Self { period, delay: 0.0, kind: LoopKind::Slide { from, to }, max_fps: None, while_unfocused: false }
    }
    /// The curve a slide sweeps along each period, ease-in-out by default; `Easing::LINEAR`
    /// sweeps at a constant speed (a shimmer). Only slides take a curve; other kinds keep theirs.
    pub const fn easing(mut self, easing: Easing) -> Self {
        if let LoopKind::Slide { from, to } | LoopKind::SlideEased { from, to, .. } = self.kind {
            self.kind = LoopKind::SlideEased { from, to, easing };
        }
        self
    }
    /// Keep this loop requesting frames when the visible window is not key.
    /// A hidden window or reduced-motion preference still stops the loop.
    pub const fn while_unfocused(mut self) -> Self {
        self.while_unfocused = true;
        self
    }
    /// Caps how often the loop draws (a slow ambient float needs ~30 a second, not 120).
    pub const fn max_fps(mut self, fps: f32) -> Self {
        self.max_fps = Some(fps);
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LoopTrack {
    spec: LoopSpec,
    epoch: f64,
    phase0: f64,
    amplitude: Animated<f32>,
    finished: bool,
}

impl LoopTrack {
    pub fn new(spec: LoopSpec, now: f64) -> Self {
        assert!(spec.period.is_finite() && spec.period > 0.0);
        assert!(spec.delay.is_finite() && spec.delay >= 0.0);
        Self { spec, epoch: now + spec.delay, phase0: 0.0,
            amplitude: Animated::new(1.0).with_class(PropClass::Opacity), finished: false }
    }
    /// This track uses the visibility-only ambient clock (the boot surface).
    pub fn while_unfocused(&self) -> bool { self.spec.while_unfocused }

    /// Companion translations share their surface's paint frames rather than waking
    /// a second time. They still sample the same held/rebased per-window clock.
    pub fn requests_own_frames(&self) -> bool { !matches!(self.spec.kind, LoopKind::VerticalCycle { .. }) }
    pub fn phase(&self, now: f64) -> f64 {
        if matches!(self.spec.kind, LoopKind::Sequence(_)) {
            return if self.finished { 1.0 } else { ((now - self.epoch) / self.spec.period).clamp(0.0, 1.0) };
        }
        (self.phase0 + (now - self.epoch).max(0.0) / self.spec.period).rem_euclid(1.0)
    }
    /// Preserve the presented phase when changing speed. An unchanged spec is a no-op.
    pub fn retime(&mut self, spec: LoopSpec, now: f64) {
        assert!(spec.period.is_finite() && spec.period > 0.0);
        if self.spec == spec { return; }
        if matches!(self.spec.kind, LoopKind::Sequence(_)) || matches!(spec.kind, LoopKind::Sequence(_)) {
            *self = Self::new(spec, now);
            return;
        }
        self.phase0 = self.phase(now);
        self.epoch = now.max(self.epoch);
        self.spec = spec;
    }
    /// Cool to rest without stopping or resetting phase. Reversal inherits envelope velocity.
    pub fn enabled(&mut self, enabled: bool, now: f64) {
        if matches!(self.spec.kind, LoopKind::Sequence(_)) {
            if enabled && self.amplitude.target() == 0.0 {
                self.epoch = now + self.spec.delay;
                self.finished = false;
            } else if !enabled { self.finished = true; }
        }
        if matches!(self.spec.kind, LoopKind::VerticalCycle { .. }) {
            if enabled && self.amplitude.target() == 0.0 {
                self.epoch = now + self.spec.delay;
                self.phase0 = 0.0;
            }
            self.amplitude = Animated::new(if enabled { 1.0 } else { 0.0 }).with_class(PropClass::Opacity);
            return;
        }
        self.amplitude.animate_to(if enabled { 1.0 } else { 0.0 }, Spring::new(0.18, 0.0), now);
    }
    /// Moves the track onto a clock reading `delta` more, at the same place.
    pub fn shift(&mut self, delta: f64) {
        self.epoch += delta;
        self.amplitude.shift(delta);
    }
    /// Moves a periodic loop `dt` further along its rhythm, for time its clock didn't see; a
    /// loop still waiting starts `dt` sooner. Finite sequences keep their place.
    pub fn advance(&mut self, dt: f64) {
        if !matches!(self.spec.kind, LoopKind::Sequence(_)) { self.epoch -= dt; }
    }
    /// Explicit settle/reduced motion lands finite sequences; periodic loops keep their phase.
    pub fn finish(&mut self) {
        if matches!(self.spec.kind, LoopKind::Sequence(_)) { self.finished = true; }
    }
    pub fn active(&self, now: f64) -> bool {
        if matches!(self.spec.kind, LoopKind::Sequence(_)) {
            return !self.finished && now >= self.epoch && now < self.epoch + self.spec.period;
        }
        (self.amplitude.target() > 0.0 && now >= self.epoch) || !self.amplitude.is_settled(now)
    }
    /// The animation-clock instant to wake at; no frames are needed before it.
    pub fn pending_start(&self, now: f64) -> Option<f64> {
        (!self.finished && self.amplitude.target() > 0.0 && now < self.epoch).then_some(self.epoch)
    }
    /// The next fixed slot boundary, relative to the current wall-clock sample.
    pub fn stepped_wake_in(&self, wall: f64) -> Option<f64> {
        let LoopKind::SteppedOpacityCycle { slots, .. } = self.spec.kind else { return None };
        let step = self.spec.period / f64::from(slots.get());
        let slot = (wall / step + 1e-9).floor();
        Some((slot + 1.0) * step - wall)
    }
    /// A pure staircase translation has no new pose between its authored
    /// discontinuities. Return the next discontinuity on the node's clock,
    /// not a display-rate approximation. A single sloping segment, an
    /// unsettled amplitude or a capped loop keeps its existing clock policy.
    pub fn stepped_offset_wake_in(&self, now: f64) -> Option<f64> {
        let LoopKind::SlideEased { easing: Easing::Piecewise(stops), .. } = self.spec.kind else { return None };
        if self.spec.max_fps.is_some() || !self.active(now) || !self.amplitude.is_settled(now)
            || stops.len() < 2 || stops.first()?[0] != 0.0 || stops.last()?[0] != 1.0
            || stops.iter().any(|p| !p[0].is_finite() || !p[1].is_finite())
            || stops.windows(2).any(|w| w[1][0] < w[0][0] || (w[1][0] > w[0][0] && w[1][1] != w[0][1]))
        {
            return None;
        }
        let phase = self.phase(now);
        let sampled = phase as f32;
        let jumps = || stops.windows(2).filter(|w| w[0][0] == w[1][0] && w[0][1] != w[1][1] && w[0][0] < 1.0);
        let next = jumps().find(|w| w[0][0] > sampled).map(|w| f64::from(w[0][0]));
        // At the cycle edge the sampled phase wraps to zero. Include a
        // change there, even when the last keyframe closes the curve.
        let before_wrap = f32::from_bits(1.0_f32.to_bits() - 1);
        let ease = Easing::Piecewise(stops);
        let next = next.or_else(|| {
            if ease.eval(before_wrap) != ease.eval(0.0) || ease.eval(1.0) != ease.eval(0.0) {
                Some(1.0)
            } else {
                jumps().next().map(|w| 1.0 + f64::from(w[0][0]))
            }
        })?;
        // The arithmetic sampling the phase is f64, then the authored curve
        // receives f32. A nanosecond past the edge prevents a zero-delay
        // repeat if the clock lands infinitesimally before its own edge.
        Some(((next - phase).max(0.0) * self.spec.period).max(1e-9))
    }

    /// Wall-clock cycles retain their cadence even when animation time is paused.
    pub fn frame_interval(&self) -> Option<f64> {
        match self.spec.kind {
            LoopKind::OpacityCycle(c) | LoopKind::ShiftedCycle { opacity: c, .. } => Some(f64::from(1.0 / c.fps.max(1.0))),
            _ => self.spec.max_fps.map(|f| f64::from(1.0 / f.max(1.0))),
        }
    }
    /// Opacity multiplier or clockwise radians. Reduced motion uses the calm first pose.
    pub fn sample(&self, now: f64, reduced: bool) -> f32 {
        self.sample_at(now, now, reduced)
    }
    pub fn sample_at(&self, now: f64, wall: f64, reduced: bool) -> f32 {
        let phase = if reduced { 0.0 } else { self.phase(now) as f32 };
        match self.spec.kind {
            LoopKind::Sequence(_) => self.pose(now, reduced).unwrap().opacity,
            LoopKind::OpacityCycle(c) => if reduced { c.still } else { c.sample(wall) },
            LoopKind::SteppedOpacityCycle { cycle, slots } => {
                if reduced { return cycle.still; }
                let step = self.spec.period / f64::from(slots.get());
                let slot = (wall / step + 1e-9).floor().rem_euclid(f64::from(slots.get()));
                cycle.sample((slot + 0.5) / f64::from(slots.get()) * f64::from(cycle.period))
            }
            LoopKind::ShiftedCycle { opacity, easing, .. } => {
                if reduced { opacity.still }
                else if now < self.epoch { 1.0 }
                else { opacity.sample_eased(self.phase(now) * self.spec.period, easing) }
            }
            LoopKind::Rotation => phase * core::f32::consts::TAU,
            LoopKind::Slide { .. } | LoopKind::SlideEased { .. } | LoopKind::VerticalCycle { .. } => 1.0,
            LoopKind::Opacity { low, high } => {
                let triangle = if phase < 0.5 { phase * 2.0 } else { (1.0 - phase) * 2.0 };
                low + (high - low) * Easing::EASE_IN_OUT.eval(triangle) * self.amplitude.sample(now)
            }
        }
    }
    /// A shifted cycle's offset in points. Reduced motion holds its original position.
    pub fn shift_y_at(&self, now: f64, reduced: bool) -> Option<f32> {
        let LoopKind::ShiftedCycle { y, easing, .. } = self.spec.kind else { return None };
        Some(if reduced || now < self.epoch { y.still } else { y.sample_eased(self.phase(now) * self.spec.period, easing) })
    }
    /// A `Slide`'s offset in fractions of the node's own size.
    pub fn offset(&self, now: f64, reduced: bool) -> Option<[f32; 2]> {
        if let LoopKind::VerticalCycle { cycle, easing } = self.spec.kind {
            let v = if reduced || self.amplitude.target() == 0.0 || now < self.epoch {
                cycle.still
            } else {
                cycle.sample_eased(self.phase(now) * self.spec.period, easing)
            };
            return Some([0.0, v]);
        }
        let (from, to, easing) = match self.spec.kind {
            LoopKind::Slide { from, to } => (from, to, Easing::EASE_IN_OUT),
            LoopKind::SlideEased { from, to, easing } => (from, to, easing),
            _ => return None,
        };
        let t = if reduced { 0.5 } else { easing.eval(self.phase(now) as f32) };
        let a = self.amplitude.sample(now);
        Some([0, 1].map(|i| (from[i] + (to[i] - from[i]) * t) * a))
    }
    pub fn pose(&self, now: f64, reduced: bool) -> Option<Beat> {
        let LoopKind::Sequence(frames) = self.spec.kind else { return None };
        Some(frames.sample(if reduced || self.finished { frames.duration() } else { self.phase(now) * frames.duration() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_delays_interpolates_holds_and_finishes_without_restarting() {
        const BEATS: &[Beat] = &[
            Beat::new(0.0).opacity(0.0).scale(0.8),
            Beat::new(0.3).easing(Easing::LINEAR),
            Beat::new(0.6).opacity(0.5).scale(1.1).easing(Easing::LINEAR),
            Beat::new(0.9).easing(Easing::LINEAR),
        ];
        let spec = LoopSpec::sequence(Sequence::new(BEATS).delay(0.2));
        let mut track = LoopTrack::new(spec, 4.0);
        assert_eq!(track.pending_start(4.0), Some(4.2));
        assert!(!track.active(4.1));
        let pose = track.pose(4.35, false).unwrap();
        assert!((pose.opacity - 0.5).abs() < 1e-5 && (pose.scale - 0.9).abs() < 1e-5);
        track.retime(spec, 4.35);
        assert_eq!(track.pose(4.35, false).unwrap(), pose);
        assert!(track.active(4.35));
        assert!(!track.active(5.2));
        assert_eq!(track.pose(5.2, false).unwrap().opacity, 1.0);
        assert_eq!(track.pose(4.35, true).unwrap().scale, 1.0);
        track.finish();
        assert!(!track.active(4.35));
        assert_eq!(track.pending_start(4.0), None);
        assert_eq!(track.pose(4.35, false).unwrap().scale, 1.0);
    }
    #[test]
    fn cycle_preserves_wall_phase_stops_still_and_cadence() {
        let c = Cycle { period: 1.7, phase: 0.3, stops: &[(0.0, 0.2), (0.2, 1.0), (0.7, 0.1), (1.0, 0.2)], still: 0.4, fps: 30.0 };
        let track = LoopTrack::new(LoopSpec::cycle(c), 4.0);
        for i in 0..200 {
            let wall = i as f64 * 0.037;
            assert_eq!(track.sample_at(4.0, wall, false), c.sample(wall));
            assert_eq!(track.sample_at(4.0, wall, true), c.still);
        }
        assert!((track.sample_at(4.0, 1.7 * 0.3, false) - 0.2).abs() < 1e-6);
        assert!((track.sample_at(4.0, 1.7 * 0.4, false) - 0.6).abs() < 1e-6);
        assert!((track.sample_at(4.0, 1.7 * 0.5, false) - 1.0).abs() < 1e-6);
        assert_eq!(track.frame_interval(), Some(f64::from(1.0 / 30.0_f32)));
    }
    #[test]
    fn delay_has_one_wake_and_no_active_frames() {
        let track = LoopTrack::new(LoopSpec::opacity(1.0, 2.0, 0.0, 1.0), 3.0);
        assert_eq!(track.pending_start(3.0), Some(5.0));
        assert!(!track.active(4.999));
        assert_eq!(track.sample(4.999, false), 0.0);
        assert_eq!(track.pending_start(5.0), None);
        assert!(track.active(5.0));
        assert_eq!(track.phase(5.0), 0.0);
    }
    #[test]
    fn phase_continuity_and_clock_sampling() {
        let mut t = LoopTrack::new(LoopSpec::rotation(0.9), 4.0);
        for i in 0..200 {
            let now = 4.0 + i as f64 * 0.037;
            let before = t.phase(now);
            let new_period = 0.2 + (i % 9) as f64 * 0.1;
            t.retime(LoopSpec::rotation(new_period), now);
            assert!((before - t.phase(now)).abs() < 1e-12);
            let expected_next = (before + 0.037 / new_period).rem_euclid(1.0);
            assert!((t.phase(now + 0.037) - expected_next).abs() < 1e-12);
            assert_eq!(t.sample(now, false), t.sample(now, false));
            assert!((t.sample(now, false) - before as f32 * core::f32::consts::TAU).abs() < 1e-5);
        }
        assert_eq!(t.sample(100.0, true), 0.0);
    }
    #[test]
    fn slide_sweeps_wraps_holds_midpoint_reduced_and_cools_to_rest() {
        let mut t = LoopTrack::new(LoopSpec::slide(2.0, [-1.0, 0.0], [3.0, 0.0]), 0.0);
        assert_eq!(t.offset(0.0, false), Some([-1.0, 0.0]));
        assert_eq!(t.offset(1.0, false), Some([1.0, 0.0]));
        assert_eq!(t.offset(2.0, false), t.offset(0.0, false));
        let xs: Vec<f32> = (0..200).map(|i| t.offset(i as f64 * 0.01, false).unwrap()[0]).collect();
        assert!(xs.windows(2).all(|w| w[1] >= w[0]), "a sweep only moves forward within a period");
        assert_eq!(t.offset(0.37, true), Some([1.0, 0.0]));
        assert_eq!(t.sample(0.37, false), 1.0, "a slide never changes opacity");
        assert_eq!(LoopTrack::new(LoopSpec::rotation(1.0), 0.0).offset(0.5, false), None);
        t.enabled(false, 1.0);
        assert!(t.active(1.01));
        assert!(!t.active(10.0));
        assert_eq!(t.offset(10.0, false), Some([0.0, 0.0]));
    }
    #[test]
    fn a_linear_slide_sweeps_at_a_constant_speed_and_holds_its_midpoint_reduced() {
        let spec = LoopSpec::slide(2.0, [-1.0, 0.0], [3.0, 0.0]).easing(Easing::LINEAR);
        let t = LoopTrack::new(spec, 0.0);
        // 240 frames at 120 Hz: one period, each frame the same step forward.
        let xs: Vec<f32> = (0..240).map(|i| t.offset(i as f64 / 120.0, false).unwrap()[0]).collect();
        assert_eq!(xs[0], -1.0);
        for pair in xs.windows(2) {
            assert!((pair[1] - pair[0] - 4.0 / 240.0).abs() < 1e-4, "step {} -> {}", pair[0], pair[1]);
        }
        assert_eq!(t.offset(2.0, false), Some([-1.0, 0.0]), "wraps after a period");
        assert_eq!(t.offset(0.37, true), Some([1.0, 0.0]), "reduced motion holds the midpoint");
        assert_eq!(t.sample(0.37, false), 1.0);
        // The default stays ease-in-out, and naming it is the same spec.
        let eased = LoopSpec::slide(2.0, [-1.0, 0.0], [3.0, 0.0]);
        assert_eq!(eased.easing(Easing::LINEAR).easing(Easing::EASE_IN_OUT).kind,
            LoopKind::SlideEased { from: [-1.0, 0.0], to: [3.0, 0.0], easing: Easing::EASE_IN_OUT });
        let e = LoopTrack::new(eased, 0.0);
        let steps: Vec<f32> = (0..121).map(|i| e.offset(i as f64 / 120.0, false).unwrap()[0]).collect::<Vec<_>>()
            .windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps[60] > steps[0] * 4.0, "ease-in-out starts slow");
        assert_eq!(LoopSpec::rotation(1.0).easing(Easing::LINEAR), LoopSpec::rotation(1.0), "only slides take a curve");
    }
    #[test]
    fn cooling_keeps_phase_and_settles() {
        let mut t = LoopTrack::new(LoopSpec::opacity(1.0, 0.0, 0.15, 0.65), 0.0);
        let before = t.sample(0.3, false);
        t.enabled(false, 0.3);
        assert_eq!(t.sample(0.3, false), before);
        assert!(t.active(0.31));
        assert!(!t.active(10.0));
        assert_eq!(t.sample(10.0, false), 0.15);
    }
    #[test]
    fn clock_pause_scale_step_and_seek_match_reference() {
        let spec = LoopSpec::rotation(0.9);
        let t = LoopTrack::new(spec, 0.0);
        let mut clock = crate::Clock::manual(120.0);
        for _ in 0..17 { clock.step(); }
        let first = t.sample(clock.now(), false);
        clock.pause(0.0);
        for _ in 0..40 { clock.step(); }
        assert_eq!(t.sample(clock.now(), false), first);
        clock.resume(0.0);
        clock.set_scale(0.25, 0.0);
        clock.step();
        let reference = ((17.0 / 120.0 + 0.25 / 120.0) / 0.9) as f32 * core::f32::consts::TAU;
        assert!((t.sample(clock.now(), false) - reference).abs() < 1e-6);
        clock.seek(0.45);
        assert!((t.sample(clock.now(), false) - core::f32::consts::PI).abs() < 1e-6);
    }

    #[test]
    fn a_capped_slide_wakes_at_its_own_pace_and_an_uncapped_one_follows_the_display() {
        let slide = LoopSpec::slide(3.8, [0.0, 0.0], [0.0, -10.0]).easing(Easing::EASE_IN_OUT);
        assert_eq!(LoopTrack::new(slide, 0.0).frame_interval(), None);
        let capped = LoopTrack::new(slide.max_fps(30.0), 0.0);
        assert!((capped.frame_interval().unwrap() - 1.0 / 30.0).abs() < 1e-6);
        assert_eq!(capped.offset(1.0, false), LoopTrack::new(slide, 0.0).offset(1.0, false));
    }
}

#[cfg(test)]
mod job237_step_clock_tests {
    use super::*;

    #[test]
    fn job237_staircase_guard_keeps_envelope_and_explicit_cap_on_their_own_clocks() {
        // Real translation positions are retained while only its scheduling
        // is classified. A cooling envelope is continuous, even in a flat
        // piecewise offset interval; an explicit cap remains authoritative.
        let spec = LoopSpec::slide(1.0, [0.0, 0.0], [0.0, 1.0])
            .easing(Easing::Piecewise(&[[0.0, 0.0], [0.25, 0.0], [0.25, 0.5], [1.0, 0.5], [1.0, 0.0]]));
        let mut track = LoopTrack::new(spec, 0.0);
        assert_eq!(track.stepped_offset_wake_in(0.0), Some(0.25));
        assert_eq!(track.stepped_offset_wake_in(0.30), Some(0.70));
        let delayed = LoopTrack::new(LoopSpec { delay: 0.50, ..spec }, 0.0);
        assert_eq!(delayed.stepped_offset_wake_in(0.0), None);
        let capped = LoopTrack::new(spec.max_fps(10.0), 0.0);
        assert_eq!(capped.stepped_offset_wake_in(0.0), None);
        assert!(capped.frame_interval().is_some());
        track.enabled(false, 0.30);
        assert!(track.active(0.31));
        assert_eq!(track.stepped_offset_wake_in(0.31), None);
        assert_ne!(track.offset(0.31, false), track.offset(0.40, false));
    }

    #[test]
    fn job237_only_valid_staircases_can_offer_a_discrete_deadline() {
        let curve = |points: &'static [[f32; 2]]| LoopTrack::new(
            LoopSpec::slide(1.0, [0.0,0.0], [0.0,1.0]).easing(Easing::Piecewise(points)), 0.0);
        // These all have a plausible first jump, but aren't a valid
        // authored staircase across the complete period.
        assert_eq!(curve(&[[0.1,0.0],[0.25,0.0],[0.25,0.5],[1.0,0.5]]).stepped_offset_wake_in(0.0), None);
        assert_eq!(curve(&[[0.0,0.0],[0.25,0.0],[0.25,0.5],[0.9,0.5]]).stepped_offset_wake_in(0.0), None);
        assert_eq!(curve(&[[0.0,0.0],[0.25,0.0],[0.25,0.5],[f32::NAN,0.5],[1.0,0.5]]).stepped_offset_wake_in(0.0), None);
        assert_eq!(curve(&[[0.0,0.0],[0.25,0.0],[0.25,0.5],[0.2,0.5],[1.0,0.5]]).stepped_offset_wake_in(0.0), None);
        assert_eq!(curve(&[[0.0,0.0],[0.25,0.25],[0.25,0.5],[1.0,0.5]]).stepped_offset_wake_in(0.0), None);
        assert_eq!(curve(&[[0.0,0.0],[0.5,0.8],[1.0,1.0]]).stepped_offset_wake_in(0.0), None);
    }
}
