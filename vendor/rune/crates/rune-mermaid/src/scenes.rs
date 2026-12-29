//! Built scenes, kept by source, style and hover, so a diagram rebuilt with nothing new costs a
//! lookup, and a diagram streaming in builds each line held to the one before (see [`steady`]).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rune::Color;

use crate::canvas::Scene;
use crate::{DiagramStyle, Hover, Parsed, Read, draw, read, scene, steady};

const CACHE_LEN: usize = 16;

#[derive(Default)]
pub(crate) struct Cache {
    map: HashMap<u64, Built>,
    order: VecDeque<u64>,
}

thread_local! {
    pub(crate) static SCENES: RefCell<Cache> = RefCell::new(Cache::default());
}

/// A scene and, for one built growing, what its layouts leave for the next build to hold to.
pub(crate) type Built = (Option<Rc<Scene>>, Option<Rc<steady::Memory>>);

/// `src`'s scene, from the cache or built and kept; held to `prev` when it is `Some`.
pub(crate) fn built(src: &str, style: &DiagramStyle, hover: Option<(Hover, Color)>, prev: Option<Option<Rc<steady::Memory>>>) -> Built {
    let key = scene_key(src, style, hover, prev.is_some());
    if let Some(b) = SCENES.with_borrow(|c| c.map.get(&key).cloned()) {
        return b;
    }
    let b = build(src, style, hover, prev);
    SCENES.with_borrow_mut(|c| {
        if c.order.len() >= CACHE_LEN
            && let Some(old) = c.order.pop_front()
        {
            c.map.remove(&old);
        }
        c.order.push_back(key);
        c.map.insert(key, b.clone());
    });
    b
}

fn build(src: &str, style: &DiagramStyle, hover: Option<(Hover, Color)>, prev: Option<Option<Rc<steady::Memory>>>) -> Built {
    // Defensive: a bug in reading or layout must cost a diagram, not the app.
    fn safe<R>(f: impl FnOnce() -> Option<R>) -> Option<R> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok().flatten()
    }
    let Some(prev) = prev else {
        return (safe(|| scene(src, style, hover)).map(Rc::new), None);
    };
    let held = prev.as_ref().map_or([0.0; 2], |m| m.size);
    // A source past its bounds only grows further past them: a longer one is refused unread.
    if let Some(p) = prev.as_ref().filter(|p| p.read == Seen::TooBig) {
        return (None, Some(p.clone()));
    }
    let parsed = match safe(|| Some(read(src))) {
        Some(Read::Parsed(parsed)) => parsed,
        too_big_or_unread => {
            let read = if matches!(too_big_or_unread, Some(Read::TooBig)) { Seen::TooBig } else { Seen::Unread };
            let mut memory = steady::Memory::default();
            (memory.size, memory.read) = (held, read);
            return (None, Some(Rc::new(memory)));
        }
    };
    // A line that leaves the diagram reading as it did (a comment, a closing brace, a checkout) draws nothing new.
    let seen = Seen::Read(digest(&parsed));
    if let Some(p) = prev.as_ref().filter(|p| p.read == seen) {
        return (p.scene.clone(), Some(p.clone()));
    }
    let (s, mut memory) = steady::build(prev, || safe(|| draw(&parsed, style, hover)));
    // Nor does the card shrink, even as the diagram shrinks to fit a wider layout.
    let s = s.map(|mut s| {
        s.size = [s.size[0].max(held[0]), s.size[1].max(held[1])];
        Rc::new(s)
    });
    memory.size = s.as_ref().map_or(held, |s| s.size);
    memory.read = seen;
    memory.scene = s.clone();
    (s, Some(Rc::new(memory)))
}

/// What a source last read as, for a build of a longer one to compare with.
#[derive(Clone, Default, PartialEq)]
pub(crate) enum Seen {
    #[default]
    Unread,
    /// A digest of everything it read, which is all a drawing is made from.
    Read([u64; 2]),
    TooBig,
}

/// Two hashes of `parsed` written out whole, so two diagrams that differ in anything read differently.
fn digest(parsed: &Parsed) -> [u64; 2] {
    struct Feed([std::collections::hash_map::DefaultHasher; 2]);
    impl std::fmt::Write for Feed {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            for h in &mut self.0 {
                h.write(s.as_bytes());
            }
            Ok(())
        }
    }
    let mut feed = Feed(Default::default());
    feed.0[1].write_u8(0x5a);
    let _ = std::fmt::Write::write_fmt(&mut feed, format_args!("{parsed:?}"));
    [feed.0[0].finish(), feed.0[1].finish()]
}

fn scene_key(src: &str, style: &DiagramStyle, hover: Option<(Hover, Color)>, growing: bool) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    src.hash(&mut h);
    style.hash(&mut h);
    hover.hash(&mut h);
    growing.hash(&mut h);
    // Layout measures labels in the app's fonts.
    rune::text::font_epoch().hash(&mut h);
    h.finish()
}

/// How many lines back a growing build looks for one it can hold to before it starts afresh.
const MAX_HELD_LINES: usize = 64;

/// `src` laid out held to the same source a line shorter, laid out held to the one a line
/// shorter again, and so on, so it lays out the same however many lines each build added.
pub(crate) fn growing(src: &str, style: &DiagramStyle, hover: Option<(Hover, Color)>) -> Option<Rc<Scene>> {
    let mut chain = vec![src.trim_end()];
    let mut prev = None;
    if let Some(b) = SCENES.with_borrow(|c| c.map.get(&scene_key(chain[0], style, hover, true)).cloned()) {
        return b.0;
    }
    while let Some(shorter) = chain.last().and_then(|s| s.rfind('\n').map(|i| s[..i].trim_end())) {
        if let Some(b) = SCENES.with_borrow(|c| c.map.get(&scene_key(shorter, style, hover, true)).cloned()) {
            prev = b.1;
            break;
        }
        if chain.len() >= MAX_HELD_LINES {
            break;
        }
        chain.push(shorter);
    }
    // Only the source asked for is kept: the shorter ones were built for it alone.
    let last = chain.remove(0);
    for s in chain.into_iter().rev() {
        prev = build(s, style, hover, Some(prev)).1;
    }
    built(last, style, hover, Some(prev)).0
}
