//! The entry points that lay out rich text: [`TextSystem::layout_rich`] and its aligned,
//! option, block-indented and per-spec variants, all over `layout_blocks_inner`.
use super::*;

/// How [`TextSystem::layout_rich_with`] lays out a paragraph. The default is
/// [`layout_rich`](TextSystem::layout_rich): start-aligned, breaking only between words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RichLayoutOptions {
    align: Alignment,
    wrap_anywhere: bool,
    pretty: bool,
}

impl RichLayoutOptions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Aligns each line within the wrap width, as [`layout_aligned`](TextSystem::layout_aligned) does.
    pub fn align(mut self, align: Alignment) -> Self {
        self.align = align;
        self
    }

    /// Breaks inside a word that has no break opportunity and is wider than the wrap width
    /// (a long URL, hash or token) instead of letting it run past the line, as
    /// [`El::wrap_anywhere`](crate::El::wrap_anywhere) does. Words that fit still break at spaces.
    pub fn wrap_anywhere(mut self) -> Self {
        self.wrap_anywhere = true;
        self
    }

    /// Use CSS pretty wrapping instead of greedy breaks for an orphan on the last line.
    pub fn pretty_lines(mut self) -> Self {
        self.pretty = true;
        self
    }
}

impl TextSystem {
    /// A layout in device pixels, wrapped at `max_width` device px when given.
    pub fn layout_rich(
        &mut self,
        text: &str,
        spans: &[Span],
        style: TextStyle,
        scale: f32,
        max_width: Option<f32>,
    ) -> Rc<Layout<Ink>> {
        self.layout_aligned(text, spans, style, scale, max_width, Alignment::Start)
    }

    /// [`layout_rich`](Self::layout_rich) with each line aligned within `max_width`, so wrapped
    /// centred or end-aligned text lines up per line rather than as one left-aligned block.
    pub fn layout_aligned(
        &mut self,
        text: &str,
        spans: &[Span],
        style: TextStyle,
        scale: f32,
        max_width: Option<f32>,
        align: Alignment,
    ) -> Rc<Layout<Ink>> {
        self.layout_blocks(text, spans, &[], &[], style, scale, max_width, align)
    }

    /// [`layout_rich`](Self::layout_rich) with [`RichLayoutOptions`]: line alignment, and
    /// wrapping inside a word wider than `max_width`.
    pub fn layout_rich_with(
        &mut self,
        text: &str,
        spans: &[Span],
        style: TextStyle,
        scale: f32,
        max_width: Option<f32>,
        options: RichLayoutOptions,
    ) -> Rc<Layout<Ink>> {
        self.layout_keyed(None, text, spans, &[], &[], style, scale, max_width, options.align, options.wrap_anywhere, options.pretty, true)
    }

    /// [`layout_aligned`](Self::layout_aligned) with per-paragraph [`Block`](crate::Block)
    /// indentation applied during line breaking, and room around each pill's label for its
    /// chip. A pill never wraps inside; one that starts a line starts its chip at the line's start.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn layout_blocks(
        &mut self,
        text: &str,
        spans: &[Span],
        blocks: &[crate::edit::Block],
        pills: &[PillChip],
        style: TextStyle,
        scale: f32,
        max_width: Option<f32>,
        align: Alignment,
    ) -> Rc<Layout<Ink>> {
        self.layout_blocks_inner(text, spans, blocks, pills, style, scale, max_width, align, false, true)
    }

    /// [`layout_blocks`](Self::layout_blocks) with overflow-wrap, and out of the shared cache
    /// when `cache` is false.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn layout_blocks_inner(
        &mut self,
        text: &str,
        spans: &[Span],
        blocks: &[crate::edit::Block],
        pills: &[PillChip],
        style: TextStyle,
        scale: f32,
        max_width: Option<f32>,
        align: Alignment,
        wrap_anywhere: bool,
        cache: bool,
    ) -> Rc<Layout<Ink>> {
        self.layout_keyed(None, text, spans, blocks, pills, style, scale, max_width, align, wrap_anywhere, false, cache)
    }

    /// Secure display runs must not enter the shared layout cache or leave character
    /// scratch in the reusable shaping context. Layouts contain glyphs and byte ranges,
    /// not source strings; only the mounted node owns a secure run's layout.
    pub(crate) fn layout_for_spec(
        &mut self,
        spec: &crate::el::TextSpec,
        scale: f32,
        max_width: Option<f32>,
        align: Alignment,
    ) -> Rc<Layout<Ink>> {
        let shape = spec.shape_key(scale);
        let mut layout_at = |width| self.layout_keyed(shape, &spec.content, &spec.spans,
            &spec.blocks, &spec.pills, spec.style, scale, width, align, spec.wrap_anywhere, spec.pretty, !spec.redacted);
        let mut layout = layout_at(max_width);
        // As in Chromium's text-wrap: balance, don't add lines. Search the narrowest measure
        // that fits the existing number, only for short wrapped text. Audit/selection still
        // see the same byte ranges; the layout, not the string, changes.
        if let Some(mut hi) = max_width.filter(|w| w.is_finite() && *w > 0.0)
            && spec.balance && align == Alignment::Start && (2..=6).contains(&layout.len())
            && !spec.redacted && !spec.content.contains('\n')
        {
            let lines = layout.len();
            let mut lo = 0.0;
            while hi - lo > 1.0 {
                let mid = (lo + hi) * 0.5;
                let trial = layout_at(Some(mid));
                if trial.len() == lines && trial.full_width() <= mid + 0.5 {
                    hi = mid;
                    layout = trial;
                } else {
                    lo = mid;
                }
            }
        }
        layout
    }
}

#[cfg(test)]
#[path = "rich_layout_tests.rs"]
mod tests;
