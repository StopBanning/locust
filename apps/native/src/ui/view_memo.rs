//! Work a single build of the window does more than once, done once per build.
//!
//! `view` takes the state read-only, so anything derived from it is the same for the whole build. Some derivations are
//! asked for from many places in one build: the sidebar's conversation list (`sidebar::recent_as_missions`) was built
//! seven or more times per frame, from the sidebar, its running rows, the title bar's Needs you, the thread's header and
//! more; on Colin's window with two lanes running that was 17% of the main thread (10 Dec, `sample` of the dogfood app,
//! ~/work/scratch/evidence/perf/ui-sample-1.txt). The memo holds such a result for the length of one `view` call only:
//! it is opened as the build starts and emptied when the build returns, so nothing outside a build ever reads a kept
//! value, and a handler that changes the state between builds can never see a stale one.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct ViewMemo {
    open: Cell<bool>,
    recent: RefCell<Option<Rc<Vec<crate::conversation_list::SidebarMission>>>>,
    /// The teammates file as this build read it. `people::team` reads and parses teammates.json from disk on every call,
    /// and the pull request chip and Review changes asked for it on every build.
    team: RefCell<Option<Option<Rc<serde_json::Value>>>>,
    /// Whether a row the last build drew shimmers (`sidebar::shimmering`). Kept past the build, unlike the rest: the poll
    /// asks it on every poll, and answering it there built the sidebar's whole list each time (154 of the poll's 230
    /// samples). Any change that could turn it rebuilds the window, which sets it again.
    shimmer: Cell<Option<bool>>,
}

/// Empties the memo when the build it was opened for returns.
pub(crate) struct Open<'a>(&'a ViewMemo);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.open.set(false);
        self.0.recent.borrow_mut().take();
        self.0.team.borrow_mut().take();
    }
}

impl ViewMemo {
    /// Opens the memo for one build; it is emptied when the returned guard drops.
    pub(crate) fn open(&self) -> Open<'_> {
        self.recent.borrow_mut().take();
        self.team.borrow_mut().take();
        self.open.set(true);
        Open(self)
    }

    /// The value kept for this build, made by `make` the first time it is asked for. Outside a build, `make` every time.
    pub(crate) fn recent(
        &self,
        make: impl FnOnce() -> Vec<crate::conversation_list::SidebarMission>,
    ) -> Rc<Vec<crate::conversation_list::SidebarMission>> {
        if !self.open.get() {
            return Rc::new(make());
        }
        if let Some(kept) = self.recent.borrow().as_ref() {
            return kept.clone();
        }
        let made = Rc::new(make());
        *self.recent.borrow_mut() = Some(made.clone());
        made
    }
}

impl ViewMemo {
    /// The teammates file, read once per build; outside a build, read every time.
    pub(crate) fn team(&self, read: impl FnOnce() -> Option<serde_json::Value>) -> Option<Rc<serde_json::Value>> {
        if !self.open.get() {
            return read().map(Rc::new);
        }
        if let Some(kept) = self.team.borrow().as_ref() {
            return kept.clone();
        }
        let made = read().map(Rc::new);
        *self.team.borrow_mut() = Some(made.clone());
        made
    }

    /// Records whether the build drew a shimmering row; the build starts with `false`.
    pub(crate) fn set_shimmer(&self, shimmers: bool) {
        self.shimmer.set(Some(shimmers));
    }

    /// The sidebar drew a working row's (or room's) shimmering title in this build. Asked where the title is drawn, so
    /// it is exactly "a shimmering row is on screen": the narrow rail draws none, and a filter that hides the row hides
    /// it here too. A row reused from an earlier build without its code running (a `rune::memo`) would not say so:
    /// keep this call outside any memo.
    pub(crate) fn drew_shimmer(&self) {
        self.shimmer.set(Some(true));
    }

    /// Whether the last build drew a shimmering row; `None` before the first build.
    pub(crate) fn shimmer(&self) -> Option<bool> {
        self.shimmer.get()
    }
}

/// The teammates file (`people::team`), read once per build of the window.
pub(crate) fn team(s: &crate::State) -> Option<Rc<serde_json::Value>> {
    s.view_memo.team(|| s.data.as_ref().and_then(|store| locust_core::people::team(store).ok()))
}

#[cfg(test)]
#[path = "view_memo_tests.rs"]
mod view_memo_tests;
