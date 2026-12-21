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

#[cfg(test)]
mod tests {
    use super::*;

    fn para(src: &str) -> Inline {
        match parse(src).into_iter().next() {
            Some(Block::Para(i)) => i,
            other => panic!("not a paragraph: {other:?}"),
        }
    }

    fn site(_: &str, url: &str) -> Option<String> {
        url.contains("noted").then(|| " (site)".to_owned())
    }

    fn drawn(i: &Inline, st: Style) -> Vec<&str> {
        i.spans.iter().filter(|s| s.2 == st).map(|s| &i.text[s.0..s.1]).collect()
    }

    #[test]
    fn a_note_joins_its_link_and_moves_what_follows() {
        let mut i = para("See [one](https://noted.example/1), [two](https://plain.example) and [three](https://noted.example/3) **now**.");
        add_link_notes(&mut i, site);
        assert_eq!(i.text, "See one (site), two and three (site) now.");
        let links: Vec<_> = i.links.iter().map(|l| &i.text[l.0..l.1]).collect();
        assert_eq!(links, ["one (site)", "two", "three (site)"]);
        assert_eq!(drawn(&i, Style::Link), ["one (site)", "two", "three (site)"]);
        assert_eq!(drawn(&i, Style::LinkNote), [" (site)", " (site)"]);
        assert_eq!(drawn(&i, Style::Strong), ["now"]);
    }

    #[test]
    fn emphasis_inside_a_link_does_not_take_the_note_and_a_wrap_around_it_does() {
        let mut inside = para("[the **notes**](https://noted.example)");
        add_link_notes(&mut inside, site);
        assert_eq!(drawn(&inside, Style::Strong), ["notes"]);
        let mut around = para("**read [the notes](https://noted.example)** now");
        add_link_notes(&mut around, site);
        assert_eq!(drawn(&around, Style::Strong), ["read the notes (site)"]);
    }

    #[test]
    fn notes_reach_lists_quotes_and_tables_and_leave_a_linkless_reply_shared() {
        let note: LinkNote = Rc::new(site);
        let src = "- [a](https://noted.example)\n\n> [b](https://noted.example)\n\n| h |\n| - |\n| [c](https://noted.example) |\n";
        let out = format!("{:?}", noted(Rc::new(parse(src)), Some(&note)));
        for words in ["a (site)", "b (site)", "c (site)"] {
            assert!(out.contains(words), "{words}: {out}");
        }
        let plain = Rc::new(parse("no links"));
        assert!(Rc::ptr_eq(&plain, &noted(plain.clone(), Some(&note))));
    }
}
