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
