//! A count of the steps the span and ring lookups of one text take, so tests can show that a
//! paragraph twice as long costs about twice as much (debug builds only; release counts nothing).

#[cfg(debug_assertions)]
thread_local! {
    static STEPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts `n` steps of a span or ring lookup on this thread.
#[inline]
pub(crate) fn step(n: usize) {
    #[cfg(debug_assertions)]
    STEPS.with(|s| s.set(s.get().wrapping_add(n as u64)));
    #[cfg(not(debug_assertions))]
    let _ = n;
}

/// Steps the span and ring lookups have taken on this thread so far (always 0 in release builds).
#[doc(hidden)]
pub fn span_lookup_steps() -> u64 {
    #[cfg(debug_assertions)]
    return STEPS.with(|s| s.get());
    #[cfg(not(debug_assertions))]
    0
}

#[cfg(debug_assertions)]
thread_local! {
    static PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes this thread's span and ring lookups scan every span again, as they did before they were
/// indexed, so a test can show the indexed ones draw the same (debug builds only).
#[doc(hidden)]
pub fn set_plain_span_lookups(on: bool) {
    #[cfg(debug_assertions)]
    PLAIN.with(|p| p.set(on));
    #[cfg(not(debug_assertions))]
    let _ = on;
}

/// Whether this thread's lookups scan every span (see [`set_plain_span_lookups`]).
#[inline]
pub(crate) fn plain() -> bool {
    #[cfg(debug_assertions)]
    return PLAIN.with(|p| p.get());
    #[cfg(not(debug_assertions))]
    false
}

/// Byte ranges cut wherever one of a list of ranges starts or ends, each piece with the latest
/// (highest numbered) range that covers it: which span's style a byte takes when later spans win.
pub(crate) struct Latest {
    starts: Vec<u32>,
    ends: Vec<u32>,
    top: Vec<usize>,
}

impl Latest {
    /// `items` are `(start, end, number)`, in any order; empty and reversed ones cover nothing.
    pub(crate) fn new(items: impl IntoIterator<Item = (u32, u32, usize)>) -> Latest {
        let mut items: Vec<(u32, u32, usize)> = items.into_iter().filter(|&(a, b, _)| a < b).collect();
        step(items.len());
        let mut bounds: Vec<u32> = items.iter().flat_map(|&(a, b, _)| [a, b]).collect();
        bounds.sort_unstable();
        bounds.dedup();
        items.sort_unstable_by_key(|&(a, _, _)| a);
        let mut covering: std::collections::BinaryHeap<(usize, u32)> = std::collections::BinaryHeap::new();
        let mut next = 0;
        let mut latest = Latest { starts: Vec::new(), ends: Vec::new(), top: Vec::new() };
        for w in bounds.windows(2) {
            let (a, b) = (w[0], w[1]);
            while let Some(&(_, end, number)) = items.get(next).filter(|item| item.0 <= a) {
                covering.push((number, end));
                next += 1;
                step(1);
            }
            while covering.peek().is_some_and(|&(_, end)| end <= a) {
                covering.pop();
                step(1);
            }
            let Some(&(number, _)) = covering.peek() else { continue };
            if latest.ends.last() == Some(&a) && latest.top.last() == Some(&number) {
                *latest.ends.last_mut().unwrap() = b;
            } else {
                latest.starts.push(a);
                latest.ends.push(b);
                latest.top.push(number);
            }
        }
        latest
    }

    /// The latest range holding `byte`.
    pub(crate) fn at(&self, byte: u32) -> Option<usize> {
        step(1);
        let j = self.starts.partition_point(|&s| s <= byte);
        (j > 0 && byte < self.ends[j - 1]).then(|| self.top[j - 1])
    }

    /// Whether any range shares a byte with `a..b` (`a < b`).
    pub(crate) fn any_over(&self, a: u32, b: u32) -> bool {
        step(1);
        let j = self.ends.partition_point(|&e| e <= a);
        j < self.starts.len() && self.starts[j] < b
    }
}
