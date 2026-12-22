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
