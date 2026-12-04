//! The send button's liquid-metal ring, as Electron's `MetalSend` draws it with metal-fx (MetalSend.tsx,
//! `<MetalFx variant="circle">`): a polished ring around the 40-point disc, still at rest and flowing while the
//! pointer is on it, in the metal chosen in Settings > Send button. "Off" draws no ring and mounts nothing.
//!
//! The ring is an effect slot (`El::effect`) the window's compositor paints with rune-fx's liquid metal as a border.
//! Everything the compositor needs travels in the slot's data, so nothing here reads app state while drawing:
//! `[metal, ring width, awake, strength]`, the metal plus `LIGHT` in a light theme.
use rune::compose::{Compositor, Frame};
use rune::render::{EffectSite, KIND_EFFECT};
use rune::El;
use rune_fx::{Fx, FxFrame, FxLayer, FxOptions, FxRenderer, FxSlot, LiquidMetalParams, Shape, rgb};

/// The send ring's effect mark: one ring on screen at a time.
pub const SEND_METAL_MARK: u32 = 0x4d45_5441;

/// metal-fx 2.0.10 draws the circle variant's ring 2 CSS px wide (`ringCssPx`, index.es.js:869) over a 2-px rim;
/// the rolled tube reads a little wider than its edge, as the 4 Dec side-by-side showed.
pub const RING_WIDTH: f32 = 2.5;

/// Added to the metal's number in a light theme, where metal-fx draws a paler ring (`data-theme='light'`).
pub const LIGHT: f32 = 8.0;

/// Settings > Send button's metals, in the order the slot carries them. Unknown names draw silver, as
/// `MetalSend`'s default `preset = 'silver'` does.
pub fn metal_index(metal: &str) -> Option<f32> {
    match metal {
        "off" => None,
        "gold" => Some(1.0),
        "chromatic" => Some(2.0),
        _ => Some(0.0),
    }
}

/// metal.ts `METAL_STRENGTHS`: subtle 0.35, standard 0.55, strong 0.8.
pub fn strength_value(strength: &str) -> f32 {
    match strength {
        "subtle" => 0.35,
        "strong" => 0.8,
        _ => 0.55,
    }
}

/// The ring over a 40-point send disc, or nothing when the metal is off. `awake` is the pointer on the button (or
/// `motion` "always"): the metal flows; otherwise it holds still, as MetalSend freezes it at rest.
pub fn ring(metal: &str, strength: &str, awake: bool, dark: bool) -> Option<El> {
    let index = metal_index(metal)? + if dark { 0.0 } else { LIGHT };
    let size = super::controls::SEND_SIZE;
    Some(
        rune::effect(SEND_METAL_MARK)
            .key("send-metal")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .w(size)
            .h(size)
            .radius(size / 2.0)
            .effect_data([index, RING_WIDTH, if awake { 1.0 } else { 0.0 }, strength_value(strength)])
            .a11y_hidden(),
    )
}

/// What a slot's data paints: the metal's look, and whether it flows.
pub fn params(data: [f32; 4]) -> (LiquidMetalParams, bool) {
    let [metal, _, awake, strength] = data;
    let light = metal >= LIGHT;
    let metal = if light { metal - LIGHT } else { metal };
    let base = match metal as u32 {
        1 => LiquidMetalParams::gold(),
        // metal-fx's chromatic: the same chrome, its thin-film colour turned up.
        2 => LiquidMetalParams { iridescence: 0.6, ..LiquidMetalParams::chrome() },
        // metal-fx's silver: cool chrome with the faint warm and blue glints its ring shows.
        _ => LiquidMetalParams { light: rgb(0xf4f7ff), iridescence: 0.14, ..LiquidMetalParams::chrome() },
    };
    // A stronger metal is a harder-lit one; standard (0.55) is the studio as lit.
    let mut contrast = 1.0 + (strength - 0.55) * 0.6;
    if light {
        // On white, metal-fx's ring is a pale silver: a softer studio, lifted floor.
        contrast *= 0.7;
    }
    // Broad reflections on a narrow tube: metal-fx's ring at rest is a smooth band with a glint or two, not ripples
    // (Big Brother's baked rest frames, metal-frames/dark/silver-standard/rest.png).
    (LiquidMetalParams { contrast, bevel: 1.25, scale: 180.0, dome: 0.35, ..base }, awake > 0.5)
}

/// The window's compositor: Rune's frame, with each send-metal slot painted where it sits in the painter order.
/// With no slot it draws exactly Rune's default frame. It asks for frames only while a ring flows.
#[derive(Default)]
pub struct SendMetal {
    fx: Option<(rune::compose::DeviceKey, FxRenderer)>,
    /// The metal's own clock: it runs only while awake, so a ring that stops holds the frame it stopped on and starts
    /// again from there (no jump).
    phase: f32,
    flowing: bool,
}

impl<S: 'static> Compositor<S> for SendMetal {
    fn animating(&self) -> bool {
        self.flowing
    }

    fn render(&mut self, f: &mut Frame<'_, S>) {
        let mut at: Vec<u32> = Vec::new();
        let mut layers: Vec<FxLayer> = Vec::new();
        let mut slots: Vec<FxSlot> = Vec::new();
        let mut flowing = false;
        for (n, i) in f.rt.instances.iter().enumerate() {
            if i.params[1] != KIND_EFFECT || f.rt.marks.get(n).copied() != Some(SEND_METAL_MARK) {
                continue;
            }
            let (metal, awake) = params(i.uv);
            flowing |= awake && !f.rt.reduced_motion;
            let k = i.params[3];
            let [x, y, w, h] = i.rect.map(|v| v / k);
            let width = if i.uv[1] > 0.0 { i.uv[1] } else { RING_WIDTH };
            layers.push(Fx::fill(metal.border(width)).on(Shape::rounded(x, y, w, h, w.min(h) / 2.0)).at(self.phase));
            slots.push(FxSlot::default().scale(k).clip(i.clip, i.fade));
            at.push(n as u32);
        }
        if flowing {
            self.phase += f.dt as f32;
        }
        self.flowing = flowing;
        if layers.is_empty() {
            f.draw_ui();
            return;
        }
        let (device, queue, size) = (f.device, f.queue, f.size);
        let key = f.device_key();
        if self.fx.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut fx = FxRenderer::new(device, f.format, FxOptions { dither: true });
            fx.add_format(device, wgpu::TextureFormat::Rgba16Float);
            self.fx = Some((key, fx));
        }
        let Some((_, fx)) = self.fx.as_mut() else { return };
        fx.set_srgb_blend(f.srgb_blend());
        fx.prepare_with_slots(device, queue, &FxFrame { viewport: [size.0, size.1], scale: 1.0, layers: &layers, backdrop: None, sources: &[] }, &slots);
        let clear = f.rt.clear_color();
        f.ui.prepare(device, queue, &mut f.rt.text.atlas, &f.rt.instances, size);
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site: &EffectSite<'_>| {
            if let Some(k) = at.iter().position(|n| *n == site.index) {
                fx.draw_layer_in(pass, site.format, site.origin, k);
            }
        });
    }
}

#[cfg(test)]
#[path = "send_metal_tests.rs"]
mod tests;
