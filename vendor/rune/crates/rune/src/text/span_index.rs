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

    /// The pieces holding a byte of `a..b` (`a < b`): from the first to before the last.
    fn pieces_over(&self, a: u32, b: u32) -> (usize, usize) {
        (self.ends.partition_point(|&e| e <= a), self.starts.partition_point(|&s| s < b))
    }

    /// Whether any range shares a byte with `a..b` (`a < b`).
    pub(crate) fn any_over(&self, a: u32, b: u32) -> bool {
        step(1);
        let (from, to) = self.pieces_over(a, b);
        from < to
    }
}

/// [`Latest`] that also answers which range, of all those sharing a byte with a stretch, is the
/// latest: the largest of its pieces' numbers, from a table of maxima over runs of 2^k pieces.
pub(crate) struct LatestOver {
    cover: Latest,
    levels: Vec<Vec<usize>>,
}

impl LatestOver {
    pub(crate) fn new(items: impl IntoIterator<Item = (u32, u32, usize)>) -> LatestOver {
        let cover = Latest::new(items);
        let mut levels = vec![cover.top.clone()];
        let mut width = 1;
        while 2 * width <= cover.top.len() {
            let prev = &levels[levels.len() - 1];
            let next: Vec<usize> = (0..=cover.top.len() - 2 * width).map(|i| prev[i].max(prev[i + width])).collect();
            step(next.len());
            levels.push(next);
            width *= 2;
        }
        LatestOver { cover, levels }
    }

    /// The latest range sharing a byte with `a..b` (`a < b`).
    pub(crate) fn latest_over(&self, a: u32, b: u32) -> Option<usize> {
        step(1);
        let (from, to) = self.cover.pieces_over(a, b);
        if from >= to {
            return None;
        }
        let k = (usize::BITS - 1 - (to - from).leading_zeros()) as usize;
        Some(self.levels[k][from].max(self.levels[k][to - (1 << k)]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every set of three ranges over seven bytes, asked at every byte and over every stretch, against a plain scan:
    /// a range ends before its last bound, and the later range wins wherever two share a byte.
    #[test]
    fn a_lookup_answers_as_a_scan_of_every_range_does() {
        let ranges: Vec<(u32, u32)> = (0..6).flat_map(|a| (a..7).map(move |b| (a, b))).collect();
        for &x in &ranges {
            for &y in &ranges {
                for &z in &ranges {
                    let items = [(x.0, x.1, 0), (y.0, y.1, 1), (z.0, z.1, 2)];
                    let latest = Latest::new(items);
                    let over = LatestOver::new(items);
                    for a in 0..8 {
                        let here = items.iter().rev().find(|i| i.0 <= a && a < i.1).map(|i| i.2);
                        assert_eq!(latest.at(a), here, "{items:?} at {a}");
                        for b in a + 1..9 {
                            let shared = items.iter().rev().find(|i| i.0 < i.1 && i.0 < b && a < i.1).map(|i| i.2);
                            assert_eq!(latest.any_over(a, b), shared.is_some(), "{items:?} over {a}..{b}");
                            assert_eq!(over.latest_over(a, b), shared, "{items:?} over {a}..{b}");
                        }
                    }
                }
            }
        }
    }
}
