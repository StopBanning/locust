//! Blocks to elements: block keys and margins, code and diff blocks, lists, quotes, tables and
//! diagrams.

use super::*;

pub(super) struct Renderer {
    pub(super) s: MarkdownStyle,
    /// Written blank lines before each root block after the first; zero at a structural edge.
    pub(super) prose_blanks: Vec<usize>,
    pub(super) highlights: Vec<(Vec<Range<usize>>, Highlight)>,
    pub(super) reveal: f32,
    pub(super) streaming: bool,
    pub(super) tail_rule: Option<(f32,f32,f32,Color)>,
    pub(super) tail_active: Cell<bool>,
    pub(super) on_link: Option<LinkWire>,
    pub(super) on_link_secondary: Option<SecondaryWire>,
    pub(super) link_look: Option<LinkLook>,
    pub(super) passive_link: Option<PassiveLinkLook>,
    pub(super) link_help: Option<LinkHelp>,
    pub(super) link_status: Option<link_notes::LinkStatus>,
    pub(super) on_task: Option<TaskWire>,
    pub(super) tasks_read_only: bool,
    pub(super) link_ring: Option<LinkRing>,
    pub(super) selectable: bool,
    /// `Markdown::scroll_wide`.
    pub(super) scroll_wide: bool,
    pub(super) highlighter: Highlighter,
    pub(super) sources: Rc<[Source]>,
    /// The next of `sources`, advanced at each [`Block::Code`] in document order.
    pub(super) next_source: Cell<usize>,
    pub(super) tasks: Rc<[Option<(bool, usize)>]>,
    /// The next of `tasks`, advanced at each list item in document order.
    pub(super) next_task: Cell<usize>,
    pub(super) current_block_key: RefCell<Rc<str>>,
    /// `Markdown::diagram_frame`.
    #[cfg(feature = "mermaid")]
    pub(super) diagram_frame: Option<FrameWire>,
    /// `Markdown::code_frame`.
    pub(super) code_frame: Option<CodeWire>,
    /// `Markdown::link_favicon`.
    pub(super) link_favicon: Option<link_icon::FaviconWire>,
    pub(super) link_image: Option<link_icon::LinkImageWire>,
    /// `Markdown::images` and `Markdown::on_image`.
    pub(super) images: Option<image::ImageWire>,
    pub(super) omit_unavailable_images: bool,
    pub(super) on_image: Option<image::ImagePress>,
    /// Where the blocks being drawn sit: list depth and a quote's text colour.
    pub(super) flow: Cell<Flow>,
}

/// What the blocks being drawn sit in.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Flow {
    /// Lists around them (0 at the top level).
    pub(super) lists: u32,
    /// A block quote's text colour, when they're in one.
    pub(super) ink: Option<Color>,
    /// How much narrower than the text column they are: list indents and quote rules.
    pub(super) inset: f32,
}

thread_local! {
    static KEEP_FINISHED: Cell<bool> = const { Cell::new(true) };
    static FINISHED_BUILT: Cell<usize> = const { Cell::new(0) };
}

/// Whether a reply keeps its finished blocks, on this thread. For tests, which compare the two.
#[doc(hidden)]
pub fn keep_finished_blocks(on: bool) { KEEP_FINISHED.with(|keep| keep.set(on)); }

/// How many kept blocks this thread has built since it was last asked. For tests.
#[doc(hidden)]
pub fn take_finished_blocks_built() -> usize { FINISHED_BUILT.with(|n| n.replace(0)) }

/// A block [`Renderer::own_words`] took, hashed by everything that is drawn from it.
struct Words<'a>(&'a Block);

impl Hash for Words<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        std::mem::discriminant(self.0).hash(h);
        match self.0 {
            Block::Para(inl) => inl.hash(h),
            Block::Heading(level, inl) => (level, inl).hash(h),
            Block::List { start, items } => {
                (start, items.len()).hash(h);
                for item in items {
                    item.len().hash(h);
                    for b in item { Words(b).hash(h); }
                }
            }
            Block::Quote(inner) => {
                inner.len().hash(h);
                for b in inner { Words(b).hash(h); }
            }
            Block::Table(t) => {
                for a in &t.align { (*a as u8).hash(h); }
                (&t.head, &t.rows, t.open).hash(h);
            }
            Block::Code(_) | Block::Rule | Block::Diff(_) | Block::Mermaid(_) | Block::Image { .. } => {}
        }
    }
}

/// Shell languages, which [`MarkdownStyle::shell_code`] styles apart (`markdown.tsx`'s list).
const SHELLS: [&str; 7] = ["bash", "sh", "shell", "zsh", "fish", "console", "terminal"];
/// Plain-text fence names, which [`MarkdownStyle::plain_code_text`] colours as a fence with none.
const PLAIN_TEXT: [&str; 4] = ["text", "txt", "plain", "plaintext"];

/// The keys [`Renderer::blocks`] gives `n` blocks.
pub(super) fn rendered_keys(n: usize, keys: &[String]) -> Vec<String> {
    let mut used = Vec::new();
    (0..n).map(|i| if keys.is_empty() { format!("b{i}") } else { block_key(i, keys, &mut used) }).collect()
}

/// [`Markdown::copy_source`]: the source of the top-level blocks (keyed `names`, starting at
/// `starts`) that `sel` touches, `None` for part of one block.
pub(super) fn source_copy(src: &str, starts: &[usize], names: &[String], sel: &rune::TextSelection) -> Option<String> {
    // The longest key that is the path or its first segments: an app's key may hold a `/`.
    let block_of = |path: &str| names.iter().enumerate()
        .filter(|(_, k)| path == k.as_str() || path.strip_prefix(k.as_str()).is_some_and(|rest| rest.starts_with('/')))
        .max_by_key(|(_, k)| k.len()).map(|(b, _)| b);
    let mut touched: Option<(usize, usize)> = None;
    for t in sel.texts().iter().filter(|t| t.is_selected()) {
        let Some(b) = block_of(t.path()) else { continue };
        touched = Some(touched.map_or((b, b), |(first, _)| (first, b)));
    }
    let (first, last) = touched?;
    if first == last && !sel.texts().iter().filter(|t| block_of(t.path()) == Some(first)).all(|t| t.is_whole() || t.is_empty()) {
        return None;
    }
    if (first == 0 && last + 1 >= starts.len()) || sel.texts().iter().all(|t| t.is_whole() || t.is_empty()) {
        return Some(src.to_owned());
    }
    let start = *starts.get(first)?;
    let end = starts.get(last + 1).copied().unwrap_or(src.len());
    Some(src.get(start..end)?.trim_end().to_owned())
}

fn block_key(i: usize, keys: &[String], used: &mut Vec<String>) -> String {
    if let Some(k) = keys.get(i).filter(|k| !k.is_empty() && !used.iter().any(|u| u == *k)) {
        used.push(k.clone());
        return k.clone();
    }
    let taken = |cand: &str, used: &[String]| {
        used.iter().any(|u| u == cand) || keys.get(i + 1..).is_some_and(|rest| rest.iter().any(|k| k == cand))
    };
    let mut cand = format!("b{i}");
    let mut n = 0usize;
    while taken(&cand, used) {
        cand = format!("b{n}");
        n += 1;
    }
    used.push(cand.clone());
    cand
}

/// A direct child's margins in the outer flex column.
pub(super) fn flow_margins(b: &Block, f: &BlockFlow) -> [f32; 2] {
    match b {
        Block::Para(_) => f.para,
        Block::Heading(..) => f.heading,
        Block::Code(_) | Block::Diff(_) => f.code,
        Block::List { .. } => f.list,
        Block::Quote(_) => f.quote,
        Block::Table(_) => f.table,
        Block::Rule => f.rule,
        Block::Mermaid(_) | Block::Image { .. } => f.media,
    }
}

/// (margin-top, margin-bottom) per block, collapsed like CSS margins.
pub(super) fn margins(b: &Block, s: &MarkdownStyle) -> (f32, f32) {
    match b {
        Block::Para(_) => (0.0, 12.0),
        Block::Heading(1, _) => (28.0, 12.0),
        Block::Heading(2, _) => (24.0, 10.0),
        Block::Heading(..) => (20.0, 8.0),
        Block::Code { .. } | Block::Diff(_) | Block::Mermaid(_) => (12.0, 24.0),
        Block::List { .. } => (8.0, 12.0),
        Block::Quote(_) => (16.0, 16.0),
        Block::Rule => (32.0, 32.0),
        Block::Table(_) => (s.table_margin[0], s.table_margin[1]),
        Block::Image { .. } => (24.0, 24.0),
    }
}

thread_local! {
    static PAD_WIDTHS: RefCell<std::collections::HashMap<u64, f32>> = RefCell::new(std::collections::HashMap::new());
}

/// Keep the code chip's horizontal padding without giving its invisible spaces a larger
/// font. Their line strut must remain the item's own strut, as for CSS inline padding.
fn pad_tracking(font: TextStyle, pad: f32) -> f32 {
    let key = hash_of((font, rune::text::font_epoch()));
    let normal = PAD_WIDTHS.with_borrow(|m| m.get(&key).copied()).unwrap_or_else(|| {
        let probe = PAD.repeat(64);
        let wide = rune::text::measure(&probe, &[], font, None).0 / 64.0;
        PAD_WIDTHS.with_borrow_mut(|m| m.insert(key, wide));
        wide
    });
    (pad - normal) / PAD.chars().count() as f32
}

/// Code as rich text with `spans` and `highlights` (byte ranges of `code`). Text layout widens
/// tabs in a monospace `style` to four-column stops itself; in any other family it draws a tab
/// as one space, so each tab is padded with uncopied spaces to the next stop: lines line up and a
/// copy still gets the tab.
fn tabbed(code: &str, mut spans: Vec<Span>, mut highlights: Vec<TextHighlight>, style: TextStyle) -> El {
    if !code.contains('\t') || matches!(style.family, Family::Mono | Family::SystemMono) {
        return rich(code.to_owned(), spans).text_highlights(highlights);
    }
    let mut shown = String::with_capacity(code.len() + code.len() / 8);
    // (source byte, shown byte, pad, padding so far including this tab's)
    let mut tabs: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut col = 0;
    for (i, c) in code.char_indices() {
        if c == '\t' {
            let pad = 3 - col % 4;
            let total = tabs.last().map_or(0, |t| t.3) + pad;
            tabs.push((i, shown.len(), pad, total));
            shown.push('\t');
            shown.extend(std::iter::repeat_n(' ', pad));
            col += pad + 1;
            continue;
        }
        col = if c == '\n' { 0 } else { col + 1 };
        shown.push(c);
    }
    let shift = |b: u32| match tabs.partition_point(|t| (t.0 as u32) < b) {
        0 => b,
        n => b + tabs[n - 1].3 as u32,
    };
    for sp in &mut spans {
        (sp.start, sp.end) = (shift(sp.start), shift(sp.end));
    }
    for hl in &mut highlights {
        let r = hl.range();
        *hl = hl.clone().with_range(shift(r.start as u32) as usize..shift(r.end as u32) as usize);
    }
    tabs.iter().fold(rich(shown, spans).text_highlights(highlights), |el, t| el.uncopied(t.1 + 1..t.1 + 1 + t.2))
}

impl Renderer {
    pub(super) fn spans(&self, inl: &Inline, font: TextStyle) -> Vec<Span> {
        self.inline_spans(inl, font, false)
    }

    fn inline_spans(&self, inl: &Inline, font: TextStyle, prose: bool) -> Vec<Span> {
        let s = &self.s;
        let base = font.size;
        let links: Vec<Span> = if inl.links.is_empty() {
            Vec::new()
        } else {
            inl.spans.iter().filter(|s| matches!(s.2, Style::Link)).map(|&(a, b, _)| self.link_span(a, b, inl, base)).collect()
        };
        let mut next_link = 0;
        let mut out = Vec::with_capacity(inl.spans.len());
        for &(a, b, st) in &inl.spans {
            if matches!(st, Style::Link) {
                let sp = links[next_link].clone();
                next_link += 1;
                let at = out.iter().position(|p: &Span| p.start < sp.end && sp.start < p.end).unwrap_or(out.len());
                out.insert(at, sp);
                continue;
            }
            if matches!(st, Style::Strike) {
                continue;
            }
            let in_link = links.iter().find(|l| l.start <= a as u32 && b as u32 <= l.end);
            let mut sp = Span::new(a, b);
            // Code in a link is a chip in the link's colour, not underlined as well.
            let no_line = in_link.is_some_and(|l| l.underline.is_some()).then_some(Color::TRANSPARENT);
            match st {
                Style::Code => {
                    let link_base = in_link.and_then(|l| l.size).unwrap_or(base);
                    let own = s.inline_code_span_drawn(a, b, link_base);
                    (sp.mono, sp.weight, sp.size) = (own.mono, own.weight, own.size);
                    sp.underline = no_line;
                    if in_link.is_none() {
                        sp.color = own.color;
                    }
                    if in_link.is_none_or(|l| l.bg.is_none()) {
                        (sp.bg, sp.bg_pad, sp.bg_font_box_pad) = (own.bg, own.bg_pad, own.bg_font_box_pad);
                    }
                }
                Style::CodePad => {
                    sp = sp.tracking(pad_tracking(font, s.inline_code_pad));
                    sp.underline = no_line;
                }
                Style::Strong => sp.weight = Some(s.strong_weight),
                Style::Em if prose => sp = s.emphasis_span_drawn(a, b),
                Style::Em => sp.italic = true,
                Style::LinkNote => sp = s.link_note_drawn(a, b, base),
                Style::LinkStatus => {
                    let plain = inl.links.iter().find(|l| l.1==a).and_then(|l| self.link_status.as_ref()?.as_ref()(&l.2,base)).is_some_and(|(_,_,style)|style.height==0.0);
                    sp = if plain { sp.size(base*0.86).weight(400.0) } else { sp.size(base*0.82).weight(500.0) };
                },
                Style::Strike | Style::Link => unreachable!(),
            }
            out.push(sp);
        }
        out
    }

    /// Resolves `hl` against [`MarkdownStyle`] into a [`TextHighlight`] for `range`.
    fn make_text_highlight(&self, idx: usize, range: Range<usize>, hl: &Highlight) -> TextHighlight {
        let s = &self.s;
        let bg = hl.bg.unwrap_or(if hl.current { s.highlight_current_bg } else { s.highlight_bg });
        let fg = hl.fg.or(if hl.current { s.highlight_current_fg } else { s.highlight_fg });
        let ring = hl.ring.or(if hl.current { s.highlight_current_ring } else { s.highlight_ring });
        let key = hl.key.clone().unwrap_or_else(|| Markdown::highlight_key(idx));
        let mut th = TextHighlight::new(range, bg).key(key);
        if let Some(c) = fg {
            th = th.color(c);
        }
        if let Some((rc, rw)) = ring {
            th = th.ring(rc, rw);
        }
        th
    }

    fn text_highlights_for(&self, text: &str, map: Option<&SpanMap>) -> Vec<TextHighlight> {
        let Some(map) = map.filter(|_| !self.highlights.is_empty()) else { return Vec::new() };
        let mut out = Vec::new();
        for (idx, (src_ranges, hl)) in self.highlights.iter().enumerate() {
            for r in map.map_ranges(src_ranges, text) {
                out.push(self.make_text_highlight(idx, r, hl));
            }
        }
        out
    }

    /// `e`, a text, selectable when the markdown is (after its links, so it shows the I-beam).
    pub(super) fn select(&self, e: El) -> El {
        if self.selectable { e.selectable(true).selection_color(self.s.selection) } else { e }
    }

    /// `e`, the text of `inl`, with its strikethroughs, highlights, links and selectable, copying
    /// without inline code's padding.
    pub(super) fn select_inline(&self, mut e: El, inl: &Inline, map: Option<&SpanMap>, base: f32) -> El {
        for &(a, b, st) in &inl.spans {
            if matches!(st, Style::Strike) {
                e = e.strike(a, b, None);
            }
        }
        // The ring goes on the chips `spans` draws: not on code in a link with a chip of its own.
        if let Some((c, w)) = self.s.inline_code_ring {
            let link_chip = |a: usize, b: usize| {
                inl.links.iter().any(|&(la, lb, _)| la <= a && b <= lb && self.link_span(la, lb, inl, self.s.body.size).bg.is_some())
            };
            for &(a, b, st) in &inl.spans {
                if matches!(st, Style::Code) && !link_chip(a, b) {
                    e = e.span_ring(a, b, c, w);
                }
            }
        }
        let highlights = if let Some(map)=map.filter(|_| !self.highlights.is_empty() && inl.spans.iter().any(|s|matches!(s.2,Style::LinkStatus))) {
            self.highlights.iter().enumerate().flat_map(|(idx,(src,hl))| {
                link_notes::mapped_without_derived(inl,map,src).into_iter().map(move|r| self.make_text_highlight(idx,r,hl))
            }).collect()
        }else{self.text_highlights_for(&inl.text, map)};
        e = e.text_highlights(highlights);
        let mut e = self.select(self.wire_link(self.link_icons(e, inl), inl));
        if let Some(status) = &self.link_status {
            e = link_notes::wire_statuses(e, inl, base, status);
        }
        if !self.selectable { return e; }
        inl.spans.iter().filter(|s| matches!(s.2, Style::CodePad)).fold(e, |e, s| e.uncopied(s.0..s.1))
    }

    pub(super) fn with_reveal(&self, e: El) -> El {
        if self.reveal >= 0.0 {
            e.reveal(self.reveal)
        } else if self.streaming {
            e.reveal(0.0)
        } else {
            e
        }
    }

    pub(super) fn para(&self, inl: &Inline, map: Option<&SpanMap>, style: TextStyle, color: Color) -> El {
        self.inline_line(inl, map, style, color, true)
    }

    fn inline_line(&self, inl: &Inline, map: Option<&SpanMap>, style: TextStyle, color: Color, prose: bool) -> El {
        // Lines keep their own 22.4 points, as a page's do, so a long list doesn't drift a
        // point per item.
        let e = self.with_reveal(rich(inl.text.clone(), self.inline_spans(inl, style, prose)).font(style).color(color).exact_lines()).w_full();
        // Locust patch: a hash, a token or a long address breaks inside itself rather than running past the column, as a
        // page's `overflow-wrap: break-word` does. Only a line holding one asks, so every other keeps its own wrapping.
        let e = if has_long_word(&inl.text) { e.wrap_anywhere() } else { e };
        let e = self.select_inline(e, inl, map, style.size);
        self.tail_rule_on(e)
    }

    /// No copy or name is added; the actual final line reserves the rule's advance.
    fn tail_rule_on(&self, e: El) -> El {
        if let Some((w,gap,h,ink))=self.tail_rule.filter(|_|self.tail_active.get()) {
            e.inline_tail_rule(w,gap,h,ink)
        } else {e}
    }

    /// `blocks` in a column, spaced by their collapsed margins. A heading's bottom margin alone
    /// sets the gap under it (CSS's `h2 + p { margin-top: 0 }`). In a list item (`in_item`) the
    /// first paragraph has no margins, a later one 8 above, and a nested list 4 above and below,
    /// as a web page spaces an `li`'s children.
    pub(super) fn blocks(&self, blocks: &[Block], maps: &[BlockMap], keys: &[String], top_level: bool) -> El {
        self.blocks_in(blocks, maps, keys, top_level, false)
    }

    pub(super) fn blocks_in(&self, blocks: &[Block], maps: &[BlockMap], keys: &[String], top_level: bool, in_item: bool) -> El {
        let mut c = col().w_full();
        let mut prev_mb = 0.0f32;
        let flow = if top_level { self.s.flow } else { None };
        if let Some(f) = flow { c = c.gap(f.gap); }
        let mut after_heading = false;
        let names = rendered_keys(blocks.len(), keys);
        // While a reply arrives, its finished blocks and every reply above it are drawn again with every few words.
        let look = (top_level && self.keeps()).then(|| rune::memo::digest(&(&self.s, self.selectable, self.streaming, self.reveal.to_bits())));
        if top_level && blocks.is_empty() && let Some((w,gap,h,ink))=self.tail_rule {
            let above = self.s.body.line_px() - rune::text::line_descent(self.s.body) - h;
            return c.child(row().w_full().h(self.s.body.line_px())
                .child(el().size(w,h).offset(gap,above.max(0.0)).fill(ink).pixel_snap(false).a11y_hidden()));
        }
        let empty = BlockMap::None;
        for ((i, b), key) in blocks.iter().enumerate().zip(names) {
            // A fence still arriving with no lines yet (its language may be half written:
            // ```` ```mer ````) shows nothing until its first line, then mounts as what it is.
            if self.streaming && matches!(b, Block::Code(c) if c.is_empty()) {
                let n = self.next_source.get();
                if self.sources.get(n).is_some_and(|s| s.open && s.len == 0) {
                    self.next_source.set(n + 1);
                    continue;
                }
            }
            let [mt, mb] = match (flow, b) {
                (Some(f), b) => {
                    let [t, b] = flow_margins(b, &f);
                    [if f.trim && i == 0 { 0.0 } else { t }, if f.trim && i + 1 == blocks.len() { 0.0 } else { b }]
                }
                (None, Block::Para(_)) if self.s.flow.is_some() => [0.0, 0.0],
                (None, Block::Para(_)) if in_item => if i == 0 { [0.0, 0.0] } else { [8.0, 12.0] },
                (None, Block::List { .. }) if in_item => [4.0, 4.0],
                _ => { let (t, b) = margins(b, &self.s); [t, b] },
            };
            let top = match b {
                _ if flow.is_some() => mt,
                _ if i == 0 => 0.0,
                // An image keeps its own 24 under a heading: the page zeroes the top margin of
                // the paragraph holding it, not the image's, which collapses through.
                Block::Heading(..) | Block::Rule | Block::Image { .. } => mt.max(prev_mb),
                _ if after_heading => prev_mb,
                _ => mt.max(prev_mb),
            };
            if top_level {
                self.current_block_key.replace(key.clone().into());
            }
            // Locust patch: a list item's first paragraph in the list font, where one is set.
            self.tail_active.set(top_level && i+1==blocks.len() && matches!(b,Block::Para(_)|Block::Code(_)));
            let blanks = if top_level { i.checked_sub(1).and_then(|z| self.prose_blanks.get(z)).copied().unwrap_or(0) } else { 0 };
            // The column already contributes its ordinary gap. Replace it only at a
            // written prose boundary, not whenever a following block was separated in source.
            let top = if blanks > 0 {
                blanks as f32 * self.s.body.line_px() - flow.map_or(0.0, |f| f.gap)
            } else {
                top
            };
            let tasks_before = self.next_task.get();
            let seated = |shown: El| {
                let shown = shown.key(key.clone()).mt(top);
                if flow.is_some() { shown.mb(mb) } else { shown }
            };
            if let Some(look) = look.filter(|_| !self.streaming || i + 1 < blocks.len()) && let Some(items) = self.own_words(b) {
                let seat = (&key, top.to_bits(), flow.map(|_| mb.to_bits()));
                // A table's columns are measured as it is built: in the fonts of the moment, the room the text has, and
                // whether it scrolls sideways.
                let measured = matches!(b, Block::Table(_)).then(|| (rune::text::font_epoch(), self.scroll_wide, self.flow.get().inset.to_bits()));
                let words = rune::memo::digest(&(look, seat, Words(b), measured));
                c = c.child(rune::memo::cached(words, || {
                    FINISHED_BUILT.with(|n| n.set(n.get() + 1));
                    seated(self.block(b, maps.get(i).unwrap_or(&empty)))
                }));
                // A list built this time has counted its own; a kept one has not.
                self.next_task.set(tasks_before + items);
                prev_mb = mb;
                after_heading = matches!(b, Block::Heading(..));
                continue;
            }
            let shown = match (b, self.s.list_body) {
                (Block::Image { src, alt, title }, _) => {
                    let Some(shown) = self.image(src, alt, title) else { continue };
                    shown
                }
                (Block::Para(inl), Some(font)) if in_item && i == 0 => {
                    let inl_map = match maps.get(i) {
                        Some(BlockMap::Inline(m)) => Some(m),
                        _ => None,
                    };
                    self.para(inl, inl_map, font, self.flow.get().ink.unwrap_or(self.s.text))
                }
                _ => self.block(b, maps.get(i).unwrap_or(&empty)),
            };
            self.tail_active.set(false);
            c = c.child(seated(shown));
            prev_mb = mb;
            after_heading = matches!(b, Block::Heading(..));
        }
        c
    }

    /// Whether finished blocks are kept between renders. A highlight (find in page) is drawn into the text it is in, so
    /// nothing is kept while there is one.
    fn keeps(&self) -> bool {
        self.highlights.is_empty() && KEEP_FINISHED.with(Cell::get)
    }

    /// The list items in `b` when its look comes from its words and the style alone: no link, no code the app has a menu
    /// for, no code card, picture, table or tick box. Each of those asks the app, whose answer can change under the same
    /// words. `None` for any other block.
    fn own_words(&self, b: &Block) -> Option<usize> {
        self.own_words_at(b, &mut self.next_task.get())
    }

    fn own_words_at(&self, b: &Block, task: &mut usize) -> Option<usize> {
        let first = *task;
        let menu = self.on_link_secondary.as_ref().and_then(|wire| wire.code.as_ref());
        let asks = |inl: &Inline| !inl.links.is_empty() || inl.spans.iter().any(|&(a, b, style)| match style {
            Style::Code => menu.is_some_and(|menu| inl.text.get(a..b).is_some_and(|words| menu(words).is_some())),
            _ => false,
        });
        match b {
            Block::Para(inl) | Block::Heading(_, inl) => {
                if asks(inl) { return None; }
            }
            // Its column widths are measured as it is built, so it is kept with the fonts it was measured in.
            Block::Table(t) => {
                if t.head.iter().chain(t.rows.iter().flatten()).any(asks) { return None; }
            }
            Block::List { items, .. } => {
                for item in items {
                    if self.tasks.get(*task).copied().flatten().is_some() { return None; }
                    *task += 1;
                    for b in item { self.own_words_at(b, task)?; }
                }
            }
            Block::Quote(inner) => for b in inner { self.own_words_at(b, task)?; },
            Block::Code(_) | Block::Rule | Block::Diff(_) | Block::Mermaid(_) | Block::Image { .. } => return None,
        }
        Some(*task - first)
    }

    pub(super) fn code(&self, code: &str, source: Option<&Source>, map: Option<&SpanMap>) -> El {
        let s = &self.s;
        let highlights = self.text_highlights_for(code, map);
        let shell = s.shell.filter(|_| source.and_then(|src| src.lang.as_deref()).is_some_and(|l| SHELLS.iter().any(|sh| l.eq_ignore_ascii_case(sh))));
        let plain = source.and_then(|src| src.lang.as_deref()).is_none_or(|l| PLAIN_TEXT.iter().any(|p| l.eq_ignore_ascii_case(p)));
        let (fill, border, ink) = match shell {
            Some(sh) => (sh.fill, sh.border, sh.text),
            None if plain => (s.code_block_fill, s.code_block_border, s.plain_code_text.or(s.code_text).unwrap_or(s.text)),
            None => (s.code_block_fill, s.code_block_border, s.code_text.unwrap_or(s.text)),
        };
        let spans = if shell.is_some() { Vec::new() } else { self.syntax_spans(code, source) };
        let body = self.tail_rule_on(self.with_reveal(tabbed(code, spans, highlights, s.code_block).font(s.code_block).color(ink)));
        let (radius, stroke) = s.code_card.map_or((6.0, 0.5), |card| (card.radius, card.stroke));
        let frame = col().role("code").w_full().radius(radius).fill(fill).border(stroke, border);
        let frame = if s.code_card.is_some() { frame.clip_rounded(radius) } else { frame };
        if self.scroll_wide || s.code_card.is_some() {
            // The text sizes to its longest line inside the viewport, which scrolls under the
            // padding so lines run to the frame's edge.
            let viewport = col().key("scroll").w_full().scroll_x();
            let viewport = if s.wide_fade > 0.0 { viewport.scroll_edge_fade(s.wide_fade) } else { viewport };
            let badge = s.code_card.zip(source.and_then(|src| src.lang.as_deref()));
            let [x, y] = s.code_block_pad;
            let viewport = viewport.child(col().pl(x).pr(x + if badge.is_some() { 96.0 } else { 0.0 })
                .py(y).child(self.select(body.no_wrap())));
            let mut frame = frame.child(viewport);
            if let Some((look, lang)) = badge {
                frame = frame.child(col().key("language").pin(None, Some(7.0), Some(9.0), None)
                    .px(7.0).py(2.0).radius(4.0).fill(look.badge_fill).border(1.0, look.badge_border)
                    .box_shadow(rune::Shadow { x: -14.0, blur: 10.0, spread: 2.0, color: fill, ..Default::default() })
                    .child(text(lang.to_uppercase()).font(look.badge_font).color(look.badge_text)));
            }
            return frame;
        }
        frame.px(s.code_block_pad[0]).py(s.code_block_pad[1]).child(self.select(body.w_full()))
    }

    /// Colour-only spans, so highlighting never moves a glyph: a block streaming in draws its
    /// newest line plain and colours it in place once the line ends.
    pub(super) fn syntax_spans(&self, code: &str, source: Option<&Source>) -> Vec<Span> {
        let Some(src) = source.filter(|_| self.s.highlight) else { return Vec::new() };
        let lang = src.lang.as_deref();
        // The built-in scanners leave other languages plain; skip the cache for those.
        if self.highlighter.is_builtin() && !lang.is_some_and(crate::syntax::known) {
            return Vec::new();
        }
        let Some(prefix) = code.get(..src.coloured) else { return Vec::new() };
        self.s.syntax.spans(&self.highlighter.highlight(lang, prefix), 0)
    }

    /// One row per line, so added and removed lines are tinted edge to edge.
    pub(super) fn diff(&self, src: &str, map: Option<&SpanMap>) -> El {
        let s = &self.s;
        let all_hl = self.text_highlights_for(src, map);
        let mut c = col().role("code").w_full().py(s.code_block_pad[1]).radius(6.0).fill(s.code_block_fill).border(0.5, s.code_block_border);
        let mut line_start = 0usize;
        for (n, line) in src.split('\n').enumerate() {
            let line_end = line_start + line.len();
            let line_hl: Vec<TextHighlight> = all_hl
                .iter()
                .filter_map(|h| {
                    let r = h.range();
                    let a = r.start.max(line_start);
                    let b = r.end.min(line_end);
                    (a < b).then(|| h.clone().with_range((a - line_start)..(b - line_start)))
                })
                .collect();
            line_start = line_end + 1;
            let line = line.strip_suffix('\r').unwrap_or(line);
            let header = ["@@", "diff ", "index ", "--- ", "+++ "].iter().any(|p| line.starts_with(p));
            let (tint, color) = match line.as_bytes().first() {
                _ if header => (None, s.diff_hunk),
                Some(b'+') => (Some(s.diff_add), s.diff_add_text),
                Some(b'-') => (Some(s.diff_remove), s.diff_remove_text),
                _ => (None, s.text),
            };
            let shown = if line.is_empty() { " " } else { line };
            let mut r = row()
                .key(format!("l{n}"))
                .w_full()
                .px(s.code_block_pad[0])
                .child(self.select(self.with_reveal(tabbed(shown, Vec::new(), line_hl, s.code_block).font(s.code_block).color(color).wrap()).w_full()));
            if let Some(t) = tint {
                r = r.fill(t);
            }
            c = c.child(r);
        }
        c
    }

    /// A diagram, drawn from its complete lines while its fence is still open; until any read
    /// (or for a type it doesn't draw), its source as a code block. While [`Renderer::streaming`],
    /// a fence whose header may yet draw shows nothing until it does, so the source never
    /// flashes before the diagram.
    pub(super) fn mermaid(&self, src: &str, source: Option<&Source>, map: Option<&SpanMap>, index: usize) -> El {
        #[cfg(not(feature = "mermaid"))]
        let _ = index;
        #[cfg(feature = "mermaid")]
        {
            let open = source.is_some_and(|s| s.open);
            let lines = if open { &src[..source.map_or(src.len(), |s| s.coloured.min(src.len()))] } else { src };
            // The card sits in a bare holder, so a fence that draws nothing yet holds its place
            // and the card mounts into it (fading in) rather than the block turning into one.
            let holder = || col().w_full().transition(rune::Transition::none());
            if let Some(d) = crate::mermaid::diagram(lines, &self.s.diagram, self.streaming, open) {
                let card = d.key("card");
                let card = match &self.diagram_frame {
                    Some(f) => f(card, &DiagramFrame { index, source: lines, open }),
                    None => card,
                };
                return holder().child(card);
            }
            if open && self.streaming && crate::mermaid::may_draw(lines) {
                return holder();
            }
            col().w_full().child(self.code(src, source, map).key("source"))
        }
        #[cfg(not(feature = "mermaid"))]
        self.code(src, source, map)
    }

    #[allow(clippy::too_many_arguments)]
    fn task_item(&self, (k, n): (usize, usize), indent: f32, item: &[Block], item_maps: &[BlockMap], item_idx: usize, checked: bool) -> El {
        let t = &self.s.task;
        let interactive = self.on_task.is_some() && !self.tasks_read_only;
        let (fill, border) = if checked {
            (t.fill_on, t.border_on)
        } else {
            (t.fill_off, t.border_off)
        };
        let mut control = el()
            .key("control")
            .size(t.size, t.size)
            .ml(t.left)
            .mr((indent - t.left - t.size).max(0.0))
            .mt(t.top.unwrap_or(((self.s.list_body.unwrap_or(self.s.body).line_height - t.size) * 0.5).max(0.0)))
            .center()
            .radius(t.radius)
            .fill(fill)
            .border(1.0, border)
            .token_motion(t.motion)
            .focus_ring(1.0, 0.0, t.focus_ring)
            .child(icon(t.check, t.size * 0.625).key("mark").color(t.mark).opacity(if checked { 1.0 } else { 0.0 }))
            .a11y_hidden();
        if interactive {
            control = control.hover(t.hover);
        }
        let mut r = row()
            .key(format!("i{k}"))
            .role("checkbox")
            .label(item_label(item))
            .checked(checked)
            .read_only(!interactive)
            .position_in_set(k + 1, n)
            .focus_selected(checked)
            .focusable(interactive)
            .w_full()
            .child(control)
            .child(self.blocks_in(item, item_maps, &[], false, true).grow(1.0).shrink());
        if let Some(on_task) = self.on_task.as_ref().filter(|_| !self.tasks_read_only) {
            let block_key = self.current_block_key.borrow().clone();
            r = on_task(r.cursor(Cursor::Pointer), block_key, item_idx, !checked);
        }
        r
    }

    pub(super) fn block(&self, b: &Block, map: &BlockMap) -> El {
        let s = &self.s;
        let inl_map = match map {
            BlockMap::Inline(m) => Some(m),
            _ => None,
        };
        let code_map = match map {
            BlockMap::Code(m) => Some(m),
            _ => None,
        };
        match b {
            Block::Para(inl) => self.para(inl, inl_map, s.body, self.flow.get().ink.unwrap_or(s.text)),
            Block::Heading(l, inl) => {
                let secondary = s.small_heading_ink.filter(|_| *l == 3);
                let ink = secondary.unwrap_or(if *l >= 4 { s.muted } else { s.text });
                let heading = self.inline_line(inl, inl_map, s.headings[(*l as usize).clamp(1, 4) - 1], ink, false)
                    .role("heading").level(u32::from(*l));
                if secondary.is_some() || s.headings_balance { heading.balance_lines() } else { heading }
            }
            Block::Code(code) => {
                let n = self.next_source.get();
                self.next_source.set(n + 1);
                let source = self.sources.get(n).filter(|src| src.len == code.len());
                let card = self.code(code, source, code_map);
                match &self.code_frame {
                    Some(f) => f(card.key("card"), &CodeFrame { index: n, source: code, language: source.and_then(|s| s.lang.as_deref()), open: source.is_some_and(|s| s.open) }),
                    None => card,
                }
            }
            Block::Diff(src) => match map {
                BlockMap::Diff(m, source) if s.code_card.is_some() => self.code(src, Some(source), Some(m)),
                BlockMap::Diff(m, _) => self.diff(src, Some(m)),
                _ => self.diff(src, None),
            },
            Block::Mermaid(src) => {
                let n = self.next_source.get();
                self.next_source.set(n + 1);
                self.mermaid(src, self.sources.get(n).filter(|s| s.len == src.len()), code_map, n)
            }
            Block::Table(t) => {
                let (head_maps, row_maps) = match map {
                    BlockMap::Table { head, rows } => (head.as_slice(), rows.as_slice()),
                    _ => (&[][..], &[][..]),
                };
                self.table(t, head_maps, row_maps)
            }
            Block::List { start, items } => {
                let item_maps = match map {
                    BlockMap::List(m) => m.as_slice(),
                    _ => &[][..],
                };
                let flow = self.flow.get();
                let indent = match s.list_nested {
                    Some([bullets, numbers]) if flow.lists > 0 => if start.is_some() { numbers } else { bullets },
                    _ => s.list_indent,
                };
                // Outside markers end a space's width before the text, as a browser sets "1. ".
                // Locust patch: the marker stands in the item's own font, where `list_font` sets one.
                let item_font = s.list_body.unwrap_or(s.body);
                let marker_font = s.marker_font.unwrap_or(item_font);
                let space = if let (true, Some(gap)) = (s.list_outside, s.marker_gap) { gap } else if s.list_outside { rune::text::measure("x x", &[], marker_font, None).0 - rune::text::measure("xx", &[], marker_font, None).0 } else { 0.0 };
                // An ordered list has one marker column, large enough for the widest
                // number in the actual marker face. An outside marker may stand to
                // the left of that column, like CSS ::marker: do not move the item
                // body (or the marker's right edge) to make a wider numeral fit.
                let marker_width = start.map_or(indent, |first| (0..items.len()).fold(indent, |width, k| {
                    let marker = format!("{}.", first + k as u64);
                    width.max(rune::text::measure(&marker, &[], marker_font, None).0 + space)
                }));
                let indent = if s.list_outside { indent } else { marker_width };
                self.flow.set(Flow { lists: flow.lists + 1, inset: flow.inset + indent, ..flow });
                let marker_ink = s.marker_ink.unwrap_or(s.muted);
                let mut c = col().role("list").w_full().gap(s.list_gap);
                let n = items.len();
                for (k, item) in items.iter().enumerate() {
                    let imap = item_maps.get(k).map_or(&[][..], Vec::as_slice);
                    let task_idx = self.next_task.get();
                    self.next_task.set(task_idx + 1);
                    if let Some((checked, marker_offset)) = self.tasks.get(task_idx).copied().flatten() {
                        c = c.child(self.task_item((k, n), indent, item, imap, marker_offset, checked));
                        continue;
                    }
                    let marker = match (start, s.bullet_dot) {
                        // Locust patch: a round dot (`list_bullet_dot`), its bottom `lift` above the item's first baseline.
                        (None, Some([d, lift])) => {
                            let base = rune::text::ink("H", item_font).map_or(item_font.line_px() * 0.78, |i| i.bounds[1] + i.bounds[3]);
                            let dot = el().key("bullet").w(d).h(d);
                            let dot = match (s.nested_bullet_stroke, flow.lists) {
                                (Some(stroke), 1) => dot.radius(d / 2.0).border(stroke, marker_ink),
                                (Some(_), depth) if depth > 1 => dot.fill(marker_ink),
                                _ => dot.radius(d / 2.0).fill(marker_ink),
                            };
                            let m = row().w(indent).pt((base - lift - d).max(0.0)).child(dot);
                            if s.list_outside { m.justify_end().pr(space) } else { m.justify_center() }
                        }
                        _ => {
                            let marker = match start {
                                Some(n) => format!("{}.", n + k as u64),
                                None => "•".into(),
                            };
                            let marker = text(marker).font(marker_font).color(marker_ink).exact_lines().w(marker_width);
                            if s.list_outside {
                                let marker = marker.align(Align::End).pr(space);
                                if marker_width > indent {
                                    // Keep the old in-flow indent and line height. The full,
                                    // right-aligned marker is an outside child of that seat.
                                    el().w(indent).h(marker_font.line_px()).child(
                                        self.with_reveal(marker.absolute(indent - marker_width, 0.0)).a11y_hidden())
                                } else { marker }
                            } else { marker.align(Align::Center) }
                        }
                    };
                    // The item's place in the list says what its marker shows.
                    c = c.child(
                        row()
                            .key(format!("i{k}"))
                            .role("listitem")
                            .position_in_set(k + 1, n)
                            .w_full()
                            .child(self.with_reveal(marker).a11y_hidden())
                            .child(self.blocks_in(item, imap, &[], false, true).grow(1.0).shrink()),
                    );
                }
                self.flow.set(flow);
                c
            }
            Block::Quote(inner) => {
                let inner_maps = match map {
                    BlockMap::Quote(m) => m.as_slice(),
                    _ => &[][..],
                };
                let q = s.quote;
                let flow = self.flow.get();
                self.flow.set(Flow { ink: q.text.or(flow.ink), inset: flow.inset + q.width + q.pad, ..flow });
                let inner = self.blocks(inner, inner_maps, &[], false);
                self.flow.set(flow);
                row()
                    .role("blockquote")
                    .w_full()
                    .child(el().w(q.width).h_full().radius((q.width / 2.0).min(1.0)).fill(s.quote_rule))
                    .child(inner.grow(1.0).shrink().pl(q.pad))
            }
            // A clear rule is spacing only (`hr { border: none; height: 0 }`).
            Block::Image { src, alt, title } => self.image(src, alt, title).unwrap_or_else(el),
            Block::Rule if s.rule.a <= 0.0 => el().w_full().h(0.0),
            Block::Rule => el().role("separator").w_full().h(s.rule_width).fill(s.rule),
        }
    }
}

fn item_label(blocks: &[Block]) -> String {
    let mut out = String::new();
    for b in blocks {
        let text = match b {
            Block::Para(inl) | Block::Heading(_, inl) => inl.text.replace(PAD, ""),
            Block::Code(s) | Block::Diff(s) | Block::Mermaid(s) => s.clone(),
            Block::Image { alt, .. } => alt.clone(),
            _ => continue,
        };
        if !text.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&text);
        }
    }
    out
}

pub(super) fn hash_of(v: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// Whether `text` holds a piece no ordinary break falls inside (a space, or after a slash or a hyphen) that could be wider
/// than a narrow column: 30 characters are about 300 points at the largest reading size.
fn has_long_word(text: &str) -> bool {
    text.split(|c: char| c.is_whitespace() || matches!(c, '/' | '-')).any(|piece| piece.chars().nth(29).is_some())
}
