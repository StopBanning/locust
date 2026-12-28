//! `El::find_text`: finds words in the texts drawn inside an element, marks them where they are drawn (as CSS's
//! Highlight API does, the texts themselves untouched), and brings the one a reader is on into view.
use super::*;
use std::rc::Rc;

/// Where one match runs: `(text, byte)` of its first letter and just past its last one. The texts are counted in the
/// order they were handed to [`FindText::find`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FindSpan {
    pub from: (usize, usize),
    pub to: (usize, usize),
}

/// What [`El::find_text`](crate::El::find_text) looks for and how it marks it.
#[derive(Clone, Debug)]
pub struct FindText {
    pub query: String,
    /// The matches of `query` in the texts, in order. A match may run from one text into the next.
    pub find: fn(&[&str], &str) -> Vec<FindSpan>,
    /// The match the reader is on, drawn on `now` in `now_text`; the others only sit on `hit`.
    pub current: Option<usize>,
    pub hit: Color,
    pub now: Color,
    pub now_text: Color,
    /// Points under the viewport's top that something covers (the find bar): a match there is not in view.
    pub covered: f32,
    /// Points a match keeps clear of the viewport's bottom.
    pub margin: f32,
}

/// What an [`El::on_found`](crate::El::on_found) element hears when its matches change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub query: String,
    pub spans: Vec<FindSpan>,
    /// The words asked for changed; otherwise the texts did.
    pub fresh: bool,
    /// For a `fresh` query, the first match from where the reader is: at or under the covered top of the viewport, or
    /// the very first when none is. Zero otherwise.
    pub first: usize,
}

/// Bytes `from..to` of one text, part of match `hit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mark {
    pub from: usize,
    pub to: usize,
    pub hit: usize,
}

/// What a text's marks are drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MarkInk {
    hit: Color,
    now: Color,
    pub now_text: Color,
    current: Option<usize>,
    /// `El::mark_text`: every mark is drawn as the one the reader is on.
    all: bool,
}

impl MarkInk {
    pub fn is_now(&self, hit: usize) -> bool { self.all || self.current == Some(hit) }
    pub fn fill(&self, hit: usize) -> Color { if self.is_now(hit) { self.now } else { self.hit } }
}

/// One text's marks, and the boxes they draw in its layout (device px), measured when it is first drawn.
#[derive(Default)]
pub(super) struct Marks {
    pub marks: Vec<Mark>,
    boxes: std::cell::OnceCell<Vec<(usize, [f32; 4])>>,
}

impl Marks {
    /// Each mark's boxes with its match, in `n`'s layout.
    pub fn boxes(&self, n: &Node, layout: &Layout<Ink>) -> &[(usize, [f32; 4])] {
        self.boxes.get_or_init(|| {
            self.marks.iter().flat_map(|m| {
                let (a, b) = n.elided.map_or((m.from, m.to), |e| e.range(m.from, m.to));
                crate::text::letter_boxes(layout, a, b).into_iter().map(|r| (m.hit, r))
            }).collect()
        })
    }
}

#[derive(Default)]
pub(super) struct Finding {
    /// The commit `marks` were made for.
    commit: Option<u64>,
    spec: Option<Rc<FindText>>,
    marks: HashMap<NodeId, Rc<Marks>>,
    /// The texts of every `El::mark_text`, marked whole.
    whole: HashMap<NodeId, (Rc<Marks>, MarkInk)>,
    /// The matches, in `texts`.
    ends: Vec<FindSpan>,
    texts: Vec<NodeId>,
    /// The query and matches the app last heard.
    heard: Option<(String, Vec<FindSpan>)>,
}

/// Roles a browser draws as controls, whose words are not the page's text.
fn is_control(role: &str) -> bool {
    matches!(role, "button" | "switch" | "checkbox" | "radio" | "tab" | "menuitem" | "combobox" | "option" | "textbox" | "slider")
}

impl<S: 'static> Runtime<S> {
    /// The texts of `scope` and its subtree a reader sees, in tree order: no control's words, no field's, nothing hidden from
    /// accessibility, folded away or on its way out, and no secret.
    fn find_texts(&self, scope: usize) -> Vec<usize> {
        let mut skipped: Vec<bool> = Vec::new();
        let mut out = Vec::new();
        let drawn = |n: &Node| n.text_layout.is_some() && n.text.as_ref().is_some_and(|t| !t.content.is_empty());
        if drawn(&self.nodes[scope]) { out.push(scope); }
        for j in scope + 1..self.nodes.len() {
            let n = &self.nodes[j];
            let Some(p) = n.parent.filter(|&p| p >= scope && p < j) else { break };
            let folded = (n.vis.clip.is_some() || n.scroll.is_some()) && (n.local.h < 0.5 || n.local.w < 0.5);
            let skip = (p > scope && skipped[p - scope - 1])
                || is_control(n.role)
                || n.input.is_some()
                || n.is_secure()
                || n.cold.get().is_some_and(|c| c.a11y.hidden)
                || n.handlers.get().is_some_and(|h| h.find_skip)
                || folded
                || self.subtree_exiting(j);
            skipped.push(skip);
            if !skip && drawn(n) { out.push(j); }
        }
        out
    }

    /// Finds the matches again when a commit has replaced the texts or the words asked for.
    pub(super) fn refresh_find(&mut self) {
        if self.finding.commit == Some(self.commits) { return; }
        let scope = self.nodes.iter().position(|n| n.handlers.get().is_some_and(|h| h.find.is_some()));
        let had = self.finding.spec.is_some();
        self.finding.commit = Some(self.commits);
        self.finding.whole.clear();
        for g in 0..self.nodes.len() {
            let Some((fill, ink)) = self.nodes[g].handlers.get().and_then(|h| h.mark_text) else { continue };
            let ink = MarkInk { hit: fill, now: fill, now_text: ink, current: None, all: true };
            for j in self.find_texts(g) {
                let marks = vec![Mark { from: 0, to: self.content_of(j).len(), hit: 0 }];
                self.finding.whole.insert(self.nodes[j].id, (Rc::new(Marks { marks, ..Marks::default() }), ink));
            }
        }
        self.finding.marks.clear();
        self.finding.ends.clear();
        self.finding.texts.clear();
        self.finding.spec = scope.filter(|&g| !self.subtree_exiting(g)).and_then(|g| self.nodes[g].handlers.find.clone());
        let (Some(scope), Some(spec)) = (scope, self.finding.spec.clone()) else {
            if had { self.finding.heard = None; }
            return;
        };
        let texts = self.find_texts(scope);
        let pieces: Vec<&str> = texts.iter().map(|&j| self.content_of(j)).collect();
        let spans = (spec.find)(&pieces, &spec.query);
        let mut marks: HashMap<NodeId, Vec<Mark>> = HashMap::default();
        for (hit, span) in spans.iter().enumerate() {
            for t in span.from.0..=span.to.0.min(pieces.len().saturating_sub(1)) {
                let from = if t == span.from.0 { span.from.1 } else { 0 };
                let to = if t == span.to.0 { span.to.1 } else { pieces[t].len() };
                if from < to { marks.entry(self.nodes[texts[t]].id).or_default().push(Mark { from, to, hit }); }
            }
        }
        self.finding.marks = marks.into_iter().map(|(id, marks)| (id, Rc::new(Marks { marks, ..Marks::default() }))).collect();
        self.finding.texts = texts.iter().map(|&j| self.nodes[j].id).collect();
        self.finding.ends = spans;
    }

    /// Tells the app's `El::on_found` what this frame's commit changed about the matches. True when it ran, so the view
    /// is built again before anything is drawn: the count and the marks never lag what was typed.
    pub(super) fn hear_find(&mut self, tx: &mut Tx) -> bool {
        self.refresh_find();
        let Some(spec) = &self.finding.spec else { return false };
        let fresh = match &self.finding.heard {
            Some((query, spans)) if *query == spec.query => {
                if *spans == self.finding.ends { return false; }
                false
            }
            _ => true,
        };
        let query = spec.query.clone();
        let Some(f) = self.nodes.iter().find(|n| n.handlers.get().is_some_and(|h| h.find.is_some())).and_then(|n| n.handlers.on_found.clone())
        else { return false };
        let first = if fresh { self.first_in_view() } else { 0 };
        let found = Found { query: query.clone(), spans: self.finding.ends.clone(), fresh, first };
        self.finding.heard = Some((query, self.finding.ends.clone()));
        let mut one = self.transaction();
        crate::runtime::cx::non_text_edit();
        f(states!(self), &found, &mut one);
        action::merge(tx, one);
        true
    }

    /// The box match `hit` is laid out in, `[top, bottom]` in window points, and the viewport it scrolls in.
    fn find_place(&self, hit: usize) -> Option<([f32; 2], usize)> {
        let span = self.finding.ends.get(hit)?;
        let mut place: Option<[f32; 2]> = None;
        let mut viewport = None;
        for t in span.from.0..=span.to.0 {
            let id = *self.finding.texts.get(t)?;
            let i = self.nodes.iter().position(|n| n.id == id)?;
            let n = &self.nodes[i];
            let (Some(spec), Some(layout)) = (&n.text, &n.text_layout) else { continue };
            viewport = viewport.or_else(|| self.viewport_of(i));
            let s = self.env.scale;
            let y = self.laid_out(&self.nodes, i)[1] + n.inset[1];
            let from = if t == span.from.0 { span.from.1 } else { 0 };
            let to = if t == span.to.0 { span.to.1 } else { spec.content.len() };
            let (a, b) = n.elided.map_or((from, to), |e| e.range(from, to));
            for r in crate::text::letter_boxes(layout, a, b) {
                let (top, bottom) = (y + r[1] / s, y + r[3] / s);
                place = Some(place.map_or([top, bottom], |p| [p[0].min(top), p[1].max(bottom)]));
            }
        }
        Some((place?, viewport?))
    }

    fn first_in_view(&self) -> usize {
        let Some(covered) = self.finding.spec.as_ref().map(|s| s.covered) else { return 0 };
        (0..self.finding.ends.len())
            .find(|&hit| self.find_place(hit).is_some_and(|(p, v)| p[0] >= self.laid_out(&self.nodes, v)[1] + covered))
            .unwrap_or(0)
    }

    /// The scroll that brings the match the reader is on into view, a third of the way down its viewport, or none when it
    /// is in view already (`Tx::reveal_found`).
    pub(super) fn find_scroll(&mut self) -> Option<ScrollRequest> {
        self.refresh_find();
        let spec = self.finding.spec.clone()?;
        // This frame's commit may have changed the content: measure the extent first.
        self.step_scroll(0.0);
        let (place, v) = self.find_place(spec.current?)?;
        let [_, top, _, height] = self.laid_out(&self.nodes, v);
        if place[0] >= top + spec.covered && place[1] <= top + height - spec.margin { return None; }
        let offset = self.scrolls.get(&self.nodes[v].id).map_or(0.0, |st| st.offset) as f32;
        let y = (offset + place[0] - top - height / 3.0).max(0.0);
        Some(ScrollRequest { key: self.nodes[v].path.clone(), x: None, y: Some(y), glide: None, anchor: false })
    }

    /// The marks of node `i`'s text and how they are drawn.
    pub(super) fn find_marks(&self, i: usize) -> Option<(Rc<Marks>, MarkInk)> {
        let id = &self.nodes[i].id;
        if let Some(whole) = self.finding.whole.get(id) { return Some(whole.clone()); }
        let s = self.finding.spec.as_ref()?;
        let ink = MarkInk { hit: s.hit, now: s.now, now_text: s.now_text, current: s.current, all: false };
        Some((self.finding.marks.get(id)?.clone(), ink))
    }

    /// What the marks draw, for a cached layer to notice.
    pub(super) fn hash_find(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        let bits = |c: Color| [c.r, c.g, c.b, c.a].map(f32::to_bits);
        for (at, n) in self.nodes.iter().enumerate() {
            if let Some((fill, ink)) = n.handlers.get().and_then(|h| h.mark_text) { (at, bits(fill), bits(ink)).hash(h); }
        }
        let Some(spec) = &self.finding.spec else { return };
        (&spec.query, spec.current, &self.finding.ends, &self.finding.texts.iter().map(|id| id.0).collect::<Vec<_>>()).hash(h);
        for c in [spec.hit, spec.now, spec.now_text] { bits(c).hash(h); }
    }
}
