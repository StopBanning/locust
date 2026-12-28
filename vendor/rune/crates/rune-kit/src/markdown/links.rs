//! Links in Markdown: their handlers, looks and rings, and wiring them onto the text.
use super::*;
use rune::PointerPress;

pub(super) type LinkWire = Rc<dyn Fn(El) -> El>;
type SecondaryCode = Rc<dyn Fn(&str) -> Option<String>>;

pub(super) struct SecondaryWire {
    install: LinkWire,
    pub(super) code: Option<SecondaryCode>,
}

pub(super) type PassiveLinkLook = Rc<dyn Fn(&str, f32) -> Option<Span>>;
pub(super) type LinkLook = Rc<dyn Fn(&str) -> Option<(Span, LinkPaint)>>;
pub(super) type LinkRing = Rc<dyn Fn(&str) -> Option<(Color, f32)>>;
pub(super) type LinkHelp = Rc<dyn Fn(&str) -> Option<String>>;

impl Markdown {
    /// Called with a link's destination when it is clicked, or pressed with Enter or Space
    /// while focused. With a handler, links show a hand and a solid underline under the
    /// pointer and are Tab stops; without one they are styled text only. Shares its slot with
    /// [`Self::on_link_tx`] (the later call wins).
    pub fn on_link<S: 'static>(self, f: impl Fn(&mut S, &str) + 'static) -> Self {
        self.on_link_tx(move |s: &mut S, url, _| f(s, url))
    }
    /// [`Self::on_link`] with the [`Tx`] of the press, for a handler that opens a screen, scrolls
    /// or copies in the same commit (an app's own `scheme:id` links, say). Replaces any earlier
    /// `on_link` or `on_link_tx` handler (the later call wins).
    pub fn on_link_tx<S: 'static>(mut self, f: impl Fn(&mut S, &str, &mut Tx) + 'static) -> Self {
        let f = Rc::new(f);
        self.on_link = Some(Rc::new(move |e: El| {
            let f = f.clone();
            e.on_link(move |s: &mut S, url, tx| f(s, url, tx))
        }));
        self
    }
    /// Called with a link's destination and the point (window points) when a right-click (or
    /// macOS control-click) lands on it: a menu for that link (Open, Copy Link). It takes the
    /// press from the menus of the elements around the Markdown, which still get right-clicks
    /// elsewhere in the text. Links show a hand and are Tab stops with this alone, too.
    pub fn on_link_secondary<S: 'static>(mut self, f: impl Fn(&mut S, &str, PointerPress, &mut Tx) + 'static) -> Self {
        let f = Rc::new(f);
        self.on_link_secondary = Some(SecondaryWire { install: Rc::new(move |e: El| {
            let f = f.clone();
            e.on_link_secondary(move |s: &mut S, url, p, tx| f(s, url, p, tx))
        }), code: None });
        self
    }

    /// Let selected inline code take a secondary press, without turning it into a link.
    /// The mapper receives the code's plain text and returns its action id or `None`.
    /// Only the shaped glyphs take the press. Prose, code blocks, text selection, and
    /// linked text are otherwise unchanged. Like [`Self::on_link_secondary`], the handler
    /// receives existing links' ids too; applications can distinguish their own ids.
    pub fn on_inline_code_secondary<S: 'static>(self, code: impl Fn(&str) -> Option<String> + 'static,
        f: impl Fn(&mut S, &str, PointerPress, &mut Tx) + 'static) -> Self {
        let mut this = self.on_link_secondary(f);
        this.on_link_secondary.as_mut().unwrap().code = Some(Rc::new(code));
        this
    }

    /// A look for some links by destination. `f` returns `None` for the default look
    /// ([`MarkdownStyle::link`] with its underline, and an accent underline on hover), or
    /// `Some((resting, hover))`: the [`Span`] drawn over the link's text (colour, weight,
    /// `bg` with its padding, underline; its range is ignored, and emphasis, strong and inline
    /// code inside the link keep their styles over it) and the [`LinkPaint`] over it while
    /// hovered. Applies with or without a handler.
    pub fn link_style(mut self, f: impl Fn(&str) -> Option<(Span, LinkPaint)> + 'static) -> Self {
        self.link_look = Some(Rc::new(f));
        self
    }
    /// Treat selected destinations as labels rather than primary links. The callback receives
    /// the surrounding text's size, so labels can scale relative to the list or paragraph.
    /// `None` preserves the ordinary link. Labels have no Tab stop or hand cursor; they can
    /// still use the secondary handler and link tooltip.
    pub fn passive_links(mut self, f: impl Fn(&str, f32) -> Option<Span> + 'static) -> Self {
        self.passive_link = Some(Rc::new(f));
        self
    }
    /// An inset border ring `(color, width_pt)` inside the rounded [`Span::bg`] of chosen links
    /// by destination (`None`: no ring). Stays on hover unless the link's hover [`LinkPaint`]
    /// sets its own [`LinkPaint::ring`]. Applies with or without a handler.
    /// Links without a background draw no resting ring; use [`Self::link_style`] to set one.
    pub fn link_ring(mut self, f: impl Fn(&str) -> Option<(Color, f32)> + 'static) -> Self {
        self.link_ring = Some(Rc::new(f));
        self
    }
    /// A tooltip for links by destination (`None`: none), shown after the hover delay while
    /// the pointer rests on the link ([`Link::help`]): where it goes, say. Links take it only
    /// with a handler ([`Self::on_link`] or [`Self::on_link_secondary`]).
    pub fn link_help(mut self, f: impl Fn(&str) -> Option<String> + 'static) -> Self {
        self.link_help = Some(Rc::new(f));
        self
    }
}

impl Renderer {
    pub(super) fn link_span(&self, a: usize, b: usize, inl: &Inline, base: f32) -> Span {
        let s = &self.s;
        let url = inl.links.iter().find(|l| (l.0, l.1) == (a, b)).map(|l| l.2.as_str());
        if let Some(own) = self.passive_link.as_ref().and_then(|look| url.and_then(|u| look(u, base))) {
            return Span { start: a as u32, end: b as u32, ..own };
        }
        if let Some((own, _)) = self.link_look.as_ref().and_then(|look| url.and_then(|u| look(u))) {
            Span { start: a as u32, end: b as u32, ..own }
        } else {
            Span { color: Some(s.accent), underline: Some(s.link_underline), ..Span::new(a, b) }
        }
    }

    /// The single place a link press is connected: each of `inl.links` becomes a pressable
    /// span of `e` (the text element holding it) reporting its destination.
    pub(super) fn wire_link(&self, mut e: El, inl: &Inline) -> El {
        if let Some(ring) = self.link_ring.as_ref().filter(|_| !inl.links.is_empty()) {
            for (a, b, url) in &inl.links {
                if let Some((color, width)) = ring(url) {
                    e = e.span_ring(*a, *b, color, width);
                }
            }
        }
        let mut has_secondary_code = false;
        if let Some(code) = self.on_link_secondary.as_ref().and_then(|wire| wire.code.as_ref()) {
            for &(a, b, ref style) in &inl.spans {
                if matches!(style, Style::Code)
                    && let Some(id) = inl.text.get(a..b).and_then(|words| code(words))
                {
                    e = e.secondary_text_span(a..b, id);
                    has_secondary_code = true;
                }
            }
        }
        if !has_secondary_code && (inl.links.is_empty() || (self.on_link.is_none() && self.on_link_secondary.is_none() && self.passive_link.is_none())) { return e; }
        let default = match self.s.link_hover {
            Some(c) => LinkPaint::new().color(c).underline(c),
            None => LinkPaint::new().underline(self.s.accent),
        };
        let hover = |url: &str| self.link_look.as_ref().and_then(|f| f(url)).map_or(default, |l| l.1);
        let help = |url: &str| self.link_help.as_ref().and_then(|f| f(url)).unwrap_or_default();
        let e = inl.links.iter().fold(e, |e, (a, b, url)| {
            if self.passive_link.as_ref().is_some_and(|label| label(url, self.s.body.size).is_some()) {
                e.secondary_text_span_with_help(*a..*b, url.clone(), help(url))
            } else if self.on_link.is_some() || self.on_link_secondary.is_some() {
                e.link(Link::new(*a..*b, url.clone()).hover(hover(url)).help(help(url)))
            } else {
                e
            }
        });
        let e = match &self.on_link { Some(f) => f(e), None => e };
        match &self.on_link_secondary { Some(wire) => (wire.install)(e), None => e }
    }
}
