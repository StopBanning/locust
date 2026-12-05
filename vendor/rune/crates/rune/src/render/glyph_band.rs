//! An opt-in fragment pipeline for a linear band clipped to glyph coverage. Keep Rune's
//! precompiled Metal and DXBC bundles usable for frames without a band.
use super::*;

#[derive(Default)]
pub(super) struct GlyphBandPipelines {
    shader: Option<dxbc::Shaders>,
    pipelines: Vec<(wgpu::TextureFormat, Blend, wgpu::RenderPipeline)>,
    pub(super) active: bool,
}

impl Renderer {
    pub(super) fn prepare_glyph_bands(&mut self, device: &wgpu::Device, instances: &[Instance]) {
        self.glyph_bands.active = instances.iter().any(|i| i.params[1] == KIND_GLYPH && i.radii[1] > 0.0);
        if !self.glyph_bands.active { return; }
        self.glyph_bands.shader.get_or_insert_with(|| {
            let mut wgsl = metallib::uber_wgsl();
            let glyph_ink = "col = i.fill * pow(cov, i.params.w);";
            assert_eq!(wgsl.matches(glyph_ink).count(), 1, "locate the glyph atlas's coverage step");
            wgsl = wgsl.replacen(glyph_ink, include_str!("glyph_band_paint.wgsl"), 1);
            if self.springs.is_some() {
                wgsl.push('\n');
                wgsl.push_str(crate::gpu::springs::SHADER);
            }
            dxbc::Shaders::one(device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Rune text band"),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            }))
        });
        self.ensure_glyph_band_format(device, self.format, Blend::SourceOver);
        for i in 0..self.extra.len() {
            self.ensure_glyph_band_format(device, self.extra[i].0, Blend::SourceOver);
        }
        if self.layers.additive.is_some() {
            self.ensure_glyph_band_format(device, layers::FORMAT, Blend::PlusLighter);
        }
    }

    pub(super) fn ensure_glyph_band_format(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat, blend: Blend) {
        let Some(shader) = &self.glyph_bands.shader else { return };
        if !self.glyph_bands.pipelines.iter().any(|(f, b, _)| *f == format && *b == blend) {
            let pipeline = Self::pipeline(device, &self.layout, shader, format, self.vertex_entry, blend);
            self.glyph_bands.pipelines.push((format, blend, pipeline));
        }
    }

}

impl GlyphBandPipelines {
    pub(super) fn for_format(&self, format: wgpu::TextureFormat, blend: Blend) -> &wgpu::RenderPipeline {
        &self.pipelines.iter().find(|(f, b, _)| *f == format && *b == blend)
            .expect("prepare the glyph band for this target").2
    }
}
