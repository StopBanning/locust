//! Painter-stream instances for an element's outer shadows (`El::box_shadow`).
use super::*;

/// The box casting the shadows and how they paint, in device pixels.
pub(super) struct Caster {
    pub rect: [f32; 4],
    /// Circular corner radii; shadows keep circular corners.
    pub radii: [f32; 4],
    /// The radii the box itself draws with (negative for continuous corners), for `bands`.
    pub shape: [f32; 4],
    /// Device pixels per point.
    pub k_px: f32,
    pub scale: f32,
    pub opacity: f32,
    pub srgb: bool,
    pub clip: [f32; 4],
    pub fade: [f32; 4],
    /// The radius of a hole the shadows leave over the box (negative for continuous corners).
    pub hole: Option<f32>,
    /// The box paints itself solid, hiding the middle of its shadows (bands.rs); `push_outer_shadows` works it out.
    pub opaque: bool,
}

/// One outer shadow `sh` in colour `c` (straight alpha) under `cast`.
pub(super) fn push_shadow(out: &mut Vec<Instance>, sh: &crate::el::Shadow, c: Color, cast: &Caster) {
    let [x, y, w, h] = cast.rect;
    let sp = sh.spread * cast.k_px;
    let rect = [x + sh.x * cast.k_px - sp, y + sh.y * cast.k_px - sp, w + 2.0 * sp, h + 2.0 * sp];
    let sradii = cast.radii.map(|v| if v > 0.0 { (v + sp).max(0.0) } else { 0.0 });
    let (clip, fade) = (cast.clip, crate::render::pack_fade(cast.fade, cast.clip, cast.clip));
    let fill = premul(c, cast.opacity, cast.srgb);
    let ring = sh.x == 0.0 && sh.y == 0.0;
    // A crisp offset copy over a hole draws as the sharpest blurred shadow, which can leave one.
    if sh.blur <= 0.0 && (ring || cast.hole.is_none()) {
        // A crisp shadow: a ring when it sits exactly around the box, else a solid
        // offset copy (hidden under an opaque element, as in CSS).
        if ring && sp <= 0.0 {
            return;
        }
        out.push(Instance {
            rect,
            radii: sradii,
            fill: if ring { [0.0; 4] } else { fill },
            border: if ring { fill } else { [0.0; 4] },
            params: [if ring { sp } else { 0.0 }, KIND_RECT, 0.0, 1.0],
            uv: [0.0; 4],
            clip,
            fade,
        });
        return;
    }
    // Over a native material, backdrop blur or dimmed box, the shadow leaves the interior clear:
    // `uv` holds the hole relative to the shadow's rect, `radii[3]` its radius.
    let (radii, uv) = match cast.hole {
        Some(hole) => ([sradii[0], sradii[1], sradii[2], hole], [x - rect[0], y - rect[1], w, h]),
        None => (sradii, [0.0; 4]),
    };
    let inst = Instance {
        rect,
        radii,
        fill,
        border: [0.0; 4],
        params: [0.0, KIND_SHADOW, (sh.blur * cast.scale * 0.5).max(0.5), 1.0],
        uv,
        clip,
        fade,
    };
    if cast.opaque {
        bands::push_shadow(out, inst, cast.rect, cast.shape);
    } else {
        out.push(inst);
    }
}

/// A stuck header's own shadows (`El::stuck_shadow`), `k` of the way in.
pub(super) fn stuck_shadows(n: &Node, k: f32) -> (f32, &[crate::el::Shadow]) {
    match &n.sticky {
        Some(s) if k > 0.0 => (k, &s.shadows),
        _ => (0.0, &[]),
    }
}

impl<S: 'static> Runtime<S> {
    /// Every outer shadow of element `i` under `cast`, whose `opaque` and dimmed hole it works out from the element.
    pub(super) fn push_outer_shadows(&self, out: &mut Vec<Instance>, i: usize, mut cast: Caster) {
        let n = &self.nodes[i];
        let stuck = stuck_shadows(n, if self.has_sticky { (self.stuck[i].abs() / sticky::SHADOW_RAMP).min(1.0) } else { 0.0 });
        if (n.vis.shadows.is_empty() && stuck.1.is_empty()) || n.vis.liquid.is_some() { return; }
        let own = if n.focus.flat_within && self.focus_within(i) { 0 } else { n.vis.shadows.len() };
        let solid = !n.vis.shadows.is_empty() && cast.hole.is_none() && n.material.is_none()
            && self.color(n.id, P_FILL, n.vis.fill).a >= 1.0;
        // A box that paints itself solid hides the middle of its shadows (bands.rs). Dimmed (`El::dim`), it leaves that
        // middle clear, as CSS clips box-shadow to outside the box.
        cast.opaque = solid && cast.opacity >= 1.0 && n.vis.gradient.is_none() && n.vis.radial.is_none() && n.vis.surface.is_none();
        if solid && cast.opacity < 1.0 {
            let [_, _, w, h] = cast.rect;
            cast.hole = Some(crate::system_material::clamp_radius(cast.radii, w, h) * if n.vis.continuous_corners { -1.0 } else { 1.0 });
        }
        for (k, sh) in n.vis.shadows.iter().enumerate().take(own) {
            let c = if k < P_SHADOWS.len() { self.color(n.id, P_SHADOWS[k], sh.color) } else { sh.color };
            if c.a > 0.0 && !sh.inset { push_shadow(out, &self.shadow_at(n.id, k, sh), c, &cast); }
        }
        for sh in stuck.1 {
            let c = sh.color.alpha(sh.color.a * stuck.0);
            if c.a > 0.0 && !sh.inset { push_shadow(out, sh, c, &cast); }
        }
    }
}
