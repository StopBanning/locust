//! A short note after a link's words, such as the site it goes to.

use super::*;

pub(super) type LinkNote = Rc<dyn Fn(&str, &str) -> Option<String>>;

impl Markdown {
    /// Words drawn straight after a link, inside it: `f` receives the link's visible words and
    /// its destination, and returns the note (with any leading space) or `None` for no note.
    /// Notes are small muted mono ([`MarkdownStyle::link_note_drawn`]), and they press, hover,
    /// select and copy as part of the link. A source highlight ([`Markdown::highlights`]) after
    /// a note in the same text block is not moved along with it.
    pub fn link_note(mut self, f: impl Fn(&str, &str) -> Option<String> + 'static) -> Self {
        self.link_note = Some(Rc::new(f));
        self
    }
}

/// `inl` with `note`'s words added at the end of each link, for apps that draw an [`Inline`]
/// themselves. Each note is a [`Style::LinkNote`] run inside its link.
pub fn add_link_notes(inl: &mut Inline, note: impl Fn(&str, &str) -> Option<String>) {
    let mut at = 0;
    while at < inl.links.len() {
        let (a, b, url) = inl.links[at].clone();
        at += 1;
        let Some(words) = inl.text.get(a..b).and_then(|label| note(label, &url)).filter(|w| !w.is_empty()) else { continue };
        let n = words.len();
        inl.text.insert_str(b, &words);
        // The link itself, and a run that wraps it from outside, grow over the note. A run inside
        // the link that merely ends with it (`[the **notes**](…)`) does not.
        let grown = |s: usize, e: usize, link: bool| e > b || (e == b && ((link && s == a) || s < a));
        for (s, e, st) in &mut inl.spans {
            let link = matches!(st, Style::Link);
            if grown(*s, *e, link) {
                *e += n;
            }
            if *s >= b {
                *s += n;
            }
        }
        for (s, e, _) in &mut inl.links {
            if grown(*s, *e, true) {
                *e += n;
            }
            if *s >= b {
                *s += n;
            }
        }
        inl.spans.push((b, b + n, Style::LinkNote));
    }
}

fn has_links(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| match b {
        Block::Para(i) | Block::Heading(_, i) => !i.links.is_empty(),
        Block::List { items, .. } => items.iter().any(|item| has_links(item)),
        Block::Quote(inner) => has_links(inner),
        Block::Table(t) => t.head.iter().chain(t.rows.iter().flatten()).any(|i| !i.links.is_empty()),
        _ => false,
    })
}

fn annotate(blocks: &mut [Block], note: &LinkNote) {
    for b in blocks {
        match b {
            Block::Para(i) | Block::Heading(_, i) => add_link_notes(i, |l, u| note(l, u)),
            Block::List { items, .. } => items.iter_mut().for_each(|item| annotate(item, note)),
            Block::Quote(inner) => annotate(inner, note),
            Block::Table(t) => t.head.iter_mut().chain(t.rows.iter_mut().flatten()).for_each(|i| add_link_notes(i, |l, u| note(l, u))),
            _ => {}
        }
    }
}

/// `blocks` with their links' notes; the parsed (cached) blocks themselves when there is nothing to add.
pub(super) fn noted(blocks: Rc<Vec<Block>>, note: Option<&LinkNote>) -> Rc<Vec<Block>> {
    let Some(note) = note.filter(|_| has_links(&blocks)) else { return blocks };
    let mut own = (*blocks).clone();
    annotate(&mut own, note);
    Rc::new(own)
}

/// A read, non-interactive standing beside a link, separate from its words and
/// destination. The callback is pure: it is asked once for the label and again
/// for its measured appearance at the paragraph or heading's type size.
pub type LinkStatus = Rc<dyn Fn(&str, f32) -> Option<(String, String, rune::InlineStatusStyle)>>;

impl Markdown {
    pub fn link_status(mut self, f: LinkStatus) -> Self {
        self.link_status = Some(f);
        self
    }
}

/// Insert only after the link (including its host note), never into the
/// link itself. Each repeated address gets its own range.
pub fn add_link_statuses(inl: &mut Inline, status: &LinkStatus) {
    for i in 0..inl.links.len() {
        let (_, at, url) = inl.links[i].clone();
        let Some((word, _, _)) = status(&url, 1.0).filter(|s| !s.0.is_empty() && !s.0.contains('\n')) else { continue };
        let n = word.len();
        inl.text.insert_str(at, &word);
        for (a,b,_) in &mut inl.spans {
            if *b > at { *b += n; }
            if *a >= at { *a += n; }
        }
        for (a,b,_) in &mut inl.links {
            if *b > at { *b += n; }
            if *a >= at { *a += n; }
        }
        inl.spans.push((at, at+n, Style::LinkStatus));
    }
}

pub fn wire_statuses(mut e: El, inl: &Inline, base: f32, status: &LinkStatus) -> El {
    for (i, (a,b,_)) in inl.spans.iter().filter(|s| matches!(s.2,Style::LinkStatus)).enumerate() {
        let Some((_,_,url)) = inl.links.iter().find(|l| l.1 == *a) else {continue};
        if let Some((word, said, style)) = status(url, base) {
            if inl.text.get(*a..*b) == Some(word.as_str()) {
                e = e.inline_status(*a..*b,format!("link-status-{i}"),said,style);
            }
        }
    }
    e
}

pub(super) fn statused(blocks: Rc<Vec<Block>>, status: Option<&LinkStatus>) -> Rc<Vec<Block>> {
    fn annotate(blocks: &mut [Block], status: &LinkStatus) {
        for b in blocks {
            match b {
                Block::Para(i) | Block::Heading(_, i) => add_link_statuses(i,status),
                Block::List {items,..} => items.iter_mut().for_each(|item| annotate(item,status)),
                Block::Quote(inner) => annotate(inner,status),
                Block::Table(t) => t.head.iter_mut().chain(t.rows.iter_mut().flatten()).for_each(|i| add_link_statuses(i,status)),
                _ => {}
            }
        }
    }
    let Some(status) = status.filter(|_| has_links(&blocks)) else {return blocks};
    let mut own = (*blocks).clone();
    annotate(&mut own,status);
    Rc::new(own)
}

/// Source maps were made before the host inserted notes and standings.
/// Keep their original bytes, then project each highlighted piece onto
/// the decorated paragraph without including either derived range.
pub(super) fn mapped_without_derived(inl:&Inline,map:&SpanMap,queries:&[Range<usize>])->Vec<Range<usize>> {
    let mut derived:Vec<_>=inl.spans.iter().filter_map(|(a,b,kind)|
        matches!(kind,Style::LinkNote|Style::LinkStatus).then_some(*a..*b)).collect();
    derived.sort_by_key(|r|r.start);
    let mut original=String::with_capacity(inl.text.len());
    let mut projection=Vec::new();
    let mut at=0;
    for r in derived.into_iter().chain(std::iter::once(inl.text.len()..inl.text.len())) {
        if at<r.start {
            let start=original.len();
            original.push_str(&inl.text[at..r.start]);
            projection.push((start..original.len(),at));
        }
        at=at.max(r.end);
    }
    let mut drawn=Vec::new();
    for matched in map.map_ranges(queries,&original) {
        for (source,at) in &projection {
            let a=matched.start.max(source.start);
            let b=matched.end.min(source.end);
            if a<b {drawn.push(at+a-source.start..at+b-source.start);}
        }
    }
    drawn
}
