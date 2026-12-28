//! The paint pass's short road for a plain element out of sight.
//!
//! `Runtime::build` walks every element for every picture, so a long conversation pays for all its rows each time a
//! face blinks. A row out of sight draws nothing and takes no press, but what the pass writes down about it is still
//! read: selection, scroll anchors, accessibility, links and folds ask where such rows are. So this road writes exactly
//! what the long one would, and only leaves out the questions whose answers a plain element already settles.
//!
//! An element with anything of its own to say (a clip, a loop, a live value, a scale, a hover group, a cache…) takes the
//! long road, and so does any element near enough to the window or its clip to show.
//!
//! `UNSEEN_CHECK` runs both roads and compares them element by element (`RUNE_UNSEEN_ROAD=check` in a debug build).
use super::*;
use std::sync::atomic::{AtomicU8, Ordering};

pub(super) const UNSEEN_ON: u8 = 1;
pub(super) const UNSEEN_OFF: u8 = 2;
pub(super) const UNSEEN_CHECK: u8 = 3;

static ROAD: AtomicU8 = AtomicU8::new(0);

/// Which road runs: `on`, `off` or `check`. For tests; every window of the process follows it.
#[doc(hidden)]
pub fn set_unseen_road(road: &str) { ROAD.store(named(Some(road)), Ordering::Relaxed); }

fn named(road: Option<&str>) -> u8 {
    match road {
        Some("off") => UNSEEN_OFF,
        Some("check") => UNSEEN_CHECK,
        _ => UNSEEN_ON,
    }
}

/// The road for this pass. Only a debug build reads the environment.
pub(super) fn road() -> u8 {
    match ROAD.load(Ordering::Relaxed) {
        0 => {
            let road = if cfg!(debug_assertions) { named(std::env::var("RUNE_UNSEEN_ROAD").ok().as_deref()) } else { UNSEEN_ON };
            ROAD.store(road, Ordering::Relaxed);
            road
        }
        road => road,
    }
}

/// What the pass writes down for one element: `drawn`, `drawn_scale`, and where what its children inherit differs from
/// what every plain child of the same parent hands down ([`Under`]). `Inh` is some 400 bytes, so it is copied once, into
/// its place.
#[derive(Clone, Copy)]
pub(super) struct Unseen {
    drawn: [f32; 4],
    scale: f32,
    dy: f32,
    mark: u32,
    no_pixel_snap: bool,
}

impl Unseen {
    fn put(&self, inh: &mut Inh) {
        inh.dy += self.dy;
        inh.snap.rigid[1] += self.dy;
        if self.mark != 0 { inh.mark = self.mark; }
        inh.snap.off |= self.no_pixel_snap;
    }
}

/// A parent whose plain children can take the short road, with what each of them inherits before its own shift.
pub(super) struct Under {
    parent: usize,
    /// None: something above needs the long road.
    child: Option<Inh>,
}

/// Whether nothing on the element itself changes where it is drawn, what its children inherit or what the pass keeps for
/// it. It stands for the element until the next commit.
pub(super) fn plain(n: &Node) -> bool {
    n.looping.is_none() && n.live.is_empty() && n.above.is_none() && n.scroll.is_none() && !n.scroll_axes.x()
        && n.input.is_none() && !n.ime_cursor
        && n.static_scale == 1.0 && !n.scale_track && !n.group_fade
        && n.handlers.get().is_none_or(|h| h.press_scale.is_none())
        && n.vis.layer_opacity == 1.0 && n.vis.hover.a <= 0.0 && !n.vis.hover_group && !n.vis.cache && !n.vis.raise
        && n.vis.cold.get().is_none_or(|c| {
            c.clip.is_none() && c.clip_radius.is_none() && c.clip_corners.is_none() && c.cutout.is_none()
                && c.group_opacity.is_none() && c.effect.is_none() && c.surface.is_none() && c.liquid.is_none()
        })
}

/// Where the edges `raw` (points) are drawn under the ancestors' scale `sc` about `anchor`, which lands on `anchor_to`,
/// with a size less than a sub-quantum from its laid-out one put onto it.
pub(super) fn edges_under(raw: [f32; 4], (sc, anchor, anchor_to): (f32, [f32; 2], [f32; 2]), size: [f32; 2], s: f32) -> [f32; 4] {
    // A product of 1 (0.5 inside 2.0) can still move the box.
    let mut rect_pt = if (sc - 1.0).abs() > 1e-5 || anchor != anchor_to {
        [
            anchor_to[0] + (raw[0] - anchor[0]) * sc,
            anchor_to[1] + (raw[1] - anchor[1]) * sc,
            anchor_to[0] + (raw[2] - anchor[0]) * sc,
            anchor_to[1] + (raw[3] - anchor[1]) * sc,
        ]
    } else {
        raw
    };
    // Land a sub-quantum size residual before snapping both edges. Otherwise a
    // translating/scaling box can alternate between neighbouring widths at rest.
    for (axis, target) in size.into_iter().enumerate() {
        let target = grid(target, s);
        if ((rect_pt[axis + 2] - rect_pt[axis]) - target).abs() * s < 1.0 / 32.0 {
            rect_pt[axis + 2] = rect_pt[axis] + target;
        }
    }
    rect_pt
}

/// Whether the edges `r` (device px) come within `m` of both `clip` and the window `vp`.
pub(super) fn near(r: [f32; 4], clip: [f32; 4], vp: [f32; 4], m: f32) -> bool {
    r[2].max(r[0]) >= clip[0].max(vp[0]) - m && r[0] <= clip[2].min(vp[2]) + m
        && r[3].max(r[1]) >= clip[1].max(vp[1]) - m && r[1] <= clip[3].min(vp[3]) + m
}

impl<S: 'static> Runtime<S> {
    /// Marks the plain elements, once for each commit.
    pub(super) fn mark_plain(&mut self) {
        if self.plain_at == Some(self.commit_gen) && self.plain.len() == self.nodes.len() { return; }
        self.plain.clear();
        self.plain.extend(self.nodes.iter().map(plain));
        self.plain_at = Some(self.commit_gen);
    }

    /// Whether anything in this window keeps every element on the long road.
    pub(super) fn all_on_the_long_road(&self) -> bool {
        self.has_sticky || self.has_dissolve || self.track_marks || !self.flying.is_empty()
    }

    /// What the pass writes down for element `i`, when it is plain and out of sight; None for the long road.
    pub(super) fn unseen(&self, i: usize, vp: [f32; 4], under: &mut Option<Under>) -> Option<Unseen> {
        if !self.plain[i] || self.row_h[i] >= 0.0 || self.row_mask[i] >= 0.0 { return None; }
        let n = &self.nodes[i];
        let parent = n.parent?;
        if under.as_ref().is_none_or(|u| u.parent != parent) {
            *under = Some(Under { parent, child: inherited(&self.inh_scratch[parent]) });
        }
        let up = &self.inh_scratch[parent];
        let inh = under.as_ref()?.child.as_ref()?;
        let (s, dy) = (self.env.scale, inh.dy + self.row_dy[i]);
        let p = self.scene.presented_ref(n.id)?;
        if p.opacity != 1.0 || p.blur != 0.0 || p.transform.scale.x != 1.0 || p.transform.rotate != 0.0 || !p.mask.is_none() { return None; }
        let mut raw = p.rect.edges();
        raw[0] += inh.dx;
        raw[2] += inh.dx;
        raw[1] += dy;
        raw[3] += dy;
        let r = edges_under(raw, (inh.scale, inh.anchor, inh.anchor_to), [n.local.w, n.local.h], s).map(|v| grid(v, s) * s);
        if near(r, up.paint_clip, vp, inh.blur * s * 3.0 + 2.0) { return None; }
        // A track with no picture yet, or a scale of its own still settling.
        if self.loops.contains_key(&n.id) || self.static_scales.contains_key(&n.id) { return None; }
        let store = self.scene.store();
        if store.running() && (store.is_animating(n.id, prop::SCALE) || store.is_animating(n.id, prop::PRESENCE)) { return None; }
        let shown = [r[0], r[1], r[2].max(r[0]), r[3].max(r[1])];
        Some(Unseen {
            drawn: [shown[0] / s, shown[1] / s, (shown[2] - shown[0]) / s, (shown[3] - shown[1]) / s],
            scale: inh.scale,
            dy: self.row_dy[i],
            mark: n.vis.mark,
            no_pixel_snap: n.vis.no_pixel_snap,
        })
    }

    /// Writes the short road's answer for element `i`, a child of `under`.
    pub(super) fn write_unseen(&mut self, i: usize, short: &Unseen, under: &Option<Under>) {
        let Some(child) = under.as_ref().and_then(|u| u.child.as_ref()) else { return };
        (self.drawn[i], self.drawn_scale[i]) = (short.drawn, short.scale);
        self.inh_scratch[i] = *child;
        short.put(&mut self.inh_scratch[i]);
    }

    /// Holds the short road's answer for element `i` against what the long one wrote.
    pub(super) fn check_unseen(&mut self, i: usize, short: &Unseen, under: &Option<Under>) {
        assert!(!self.seen[i], "the short road took {}, which can be seen", self.nodes[i].path);
        let long = (self.drawn[i], self.drawn_scale[i], self.inh_scratch[i]);
        self.write_unseen(i, short, under);
        let short = (self.drawn[i], self.drawn_scale[i], self.inh_scratch[i]);
        assert!(short == long, "the two roads differ for {}:\n short {short:?}\n long {long:?}", self.nodes[i].path);
    }
}

/// What a plain element out of sight hands its children under `up`, before the shift of its own row. None when something
/// above it asks for more: a turn, a rounded mask, a cached picture, a header fading its title.
fn inherited(up: &Inh) -> Option<Inh> {
    if up.turn != 0 || up.in_cache || up.rounded.is_some() || up.first_fade < 1.0 { return None; }
    let (mut fade, mut fade_origin) = (up.fade, up.fade_origin);
    inherit_fade(&mut fade, &mut fade_origin, up.paint_fade_origin, up.paint_fade);
    Some(Inh {
        opacity: up.opacity.clamp(0.0, 1.0),
        paint_opacity: up.paint_opacity.clamp(0.0, 1.0),
        hit_opacity: up.hit_opacity.clamp(0.0, 1.0),
        first_fade: 1.0,
        clip: intersect(up.clip, up.paint_clip),
        fade,
        fade_origin,
        still: if up.scale_motion == ScaleMotion::Still { (up.scale, up.anchor, up.anchor_to) } else { up.still },
        snap: pixel_snap::Inherit { parent: None, ..up.snap },
        ..*up
    })
}
