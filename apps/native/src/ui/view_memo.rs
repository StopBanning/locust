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
    /// The recorded cloud turns as this build read them: every turn drawn asks, and each ask looked at two files on disk.
    cloud_turns: RefCell<Option<CloudTurns>>,
    /// Whether a row the last build drew shimmers (`sidebar::shimmering`). Kept past the build, unlike the rest: the poll
    /// asks it on every poll, and answering it there built the sidebar's whole list each time (154 of the poll's 230
    /// samples). Any change that could turn it rebuilds the window, which sets it again.
    shimmer: Cell<Option<bool>>,
    /// The main register and its timed caption, as the last build drew them.
    /// A clipped piece still counts as mounted; the intersection handlers
    /// track whether those mounted pieces have paint to update.
    live_register: Cell<(bool, bool)>,
    /// The new web pages whose cards the last build drew open, by their row's key. Kept past the build: a page runs only
    /// while its card is drawn (page_card_ui.rs).
    pages: RefCell<std::collections::BTreeMap<String, crate::page_card_ui::Drawn>>,
    /// How many times the build under way has drawn each whole page a reply holds: the same page twice in a conversation
    /// is two pages.
    reply_pages: RefCell<std::collections::HashMap<u64, usize>>,
    /// The teammates file as last read, with the size and time it had on disk then. Kept across builds: a build whose
    /// file has not changed since takes it from here, so a window at work reads the file only when someone changes it.
    team_file: RefCell<Option<(TeamStamp, Rc<serde_json::Value>)>>,
    // If an apparently ordinary column registered live/page work, keep
    // it cold instead of skipping that per-build registration.
    column_unreusable: Cell<Option<(u64,u64)>>,
    /// The exact generation/ledger/aperture classifier is independent of
    /// ordinary draft letters. Never retain its answer across that version.
    column_eligibility: Cell<Option<((u64,u64),bool)>>,
    // The prefix may retain the same root's earlier siblings, but the
    // suffix always builds. Only this plain cursor crosses the retained
    // boundary; no deferred card or registration is ever retained.
    prefix_border: Cell<Option<((u64,u64),crate::messages::ColumnBorder)>>,
    prefix_unreusable: Cell<Option<(u64,u64)>>,
    #[cfg(test)]
    pub(super) prefix_hits: Cell<usize>,
    #[cfg(test)]
    pub(super) prefix_attempts: Cell<usize>,
    #[cfg(test)]
    pub(super) prefix_rows: Cell<usize>,
    #[cfg(test)]
    pub(super) tail_rows: Cell<usize>,

    /// Which single rows are settled, for one version of the column: asked once, not again on every letter.
    settled_rows: RefCell<((u64,u64),std::collections::HashMap<(&'static str,usize),bool>)>,
    #[cfg(test)]
    pub(super) row_builds: Cell<usize>,
    #[cfg(test)]
    pub(super) row_hits: Cell<usize>,

    // Every registration call, not merely the final map's length or value.
    column_registrations: Cell<u64>,
    #[cfg(test)]
    pub(super) column_cold: Cell<bool>,
    #[cfg(test)]
    pub(super) column_builds: Cell<usize>,
    #[cfg(test)]
    pub(super) column_hits: Cell<usize>,
}

type CloudTurns = Option<Rc<std::collections::BTreeMap<String, locust_core::cloud_turns::PublicCloudTurn>>>;

/// What a file on disk looked like when it was read: its length and when it last changed.
pub(crate) type TeamStamp = (u64, std::time::SystemTime);

/// Empties the memo when the build it was opened for returns.
pub(crate) struct Open<'a>(&'a ViewMemo);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.open.set(false);
        self.0.recent.borrow_mut().take();
        self.0.team.borrow_mut().take();
        self.0.cloud_turns.borrow_mut().take();
    }
}

impl ViewMemo {
    /// Opens the memo for one build; it is emptied when the returned guard drops.
    pub(crate) fn open(&self) -> Open<'_> {
        self.recent.borrow_mut().take();
        self.team.borrow_mut().take();
        self.cloud_turns.borrow_mut().take();
        self.open.set(true);
        self.live_register.set((false, false));
        self.pages.borrow_mut().clear();
        self.reply_pages.borrow_mut().clear();
        Open(self)
    }

    pub(super) fn column_eligible(&self, version:(u64,u64), check:impl FnOnce()->bool)->bool {
        if let Some((held,eligible))=self.column_eligibility.get() && held==version {
            return eligible;
        }
        let eligible=check();
        self.column_eligibility.set(Some((version,eligible)));
        eligible
    }

    /// Retains the earlier children of the original column root. The
    /// caller appends the live tail to that root; Rune's cached(root)
    /// shares prior children and El::child appends the new siblings.
    pub(super) fn finished_prefix(&self,version:(u64,u64),build:impl FnOnce()->crate::messages::PrefixDraw)
        -> crate::messages::PrefixDraw
    {
        #[cfg(test)]
        self.prefix_attempts.set(self.prefix_attempts.get()+1);
        if !self.open.get() || self.prefix_unreusable.get()==Some(version) {
            return build();
        }
        #[cfg(test)]
        if self.column_cold.get(){return build();}
        let registered=self.column_registrations.get();
        let Some((_,held))=self.prefix_border.get().filter(|(v,_)|*v==version) else {
            // Establish the actual border in a cold build before a memo
            // can possibly return retained children.
            let result=build();
            if result.2.is_some() || result.3.is_some() || self.column_registrations.get()!=registered {
                self.prefix_unreusable.set(Some(version));
            } else {self.prefix_border.set(Some((version,result.1)));}
            return result;
        };
        let border=Cell::new(held);
        let deferred=RefCell::new((None,None));
        let built=Cell::new(false);
        let root=rune::memo::cached_prefix(version,|| {
            built.set(true);
            let (root,next,stopped,carry)=build();
            border.set(next);
            if stopped.is_some() || carry.is_some() || self.column_registrations.get()!=registered {
                self.prefix_unreusable.set(Some(version));
                *deferred.borrow_mut()=(stopped,carry);
            } else {self.prefix_border.set(Some((version,next)));}
            root
        });
        #[cfg(test)]
        if !built.get(){self.prefix_hits.set(self.prefix_hits.get()+1);}
        let (stopped,carry)=deferred.into_inner();
        (root,border.get(),stopped,carry)
    }

    /// One settled row of a column that cannot be kept whole, under the same version as the whole column would be. A row
    /// that registers live work or a page while it is built is built every time from then on.
    pub(super) fn settled_row(&self,version:(u64,u64),seat:(&'static str,usize),settled:impl FnOnce()->bool,
        build:impl FnOnce()->rune::El)->rune::El
    {
        if !self.open.get() { return build(); }
        #[cfg(test)]
        if self.column_cold.get() { return build(); }
        let keep={
            let mut rows=self.settled_rows.borrow_mut();
            if rows.0!=version { rows.0=version; rows.1.clear(); }
            *rows.1.entry(seat).or_insert_with(settled)
        };
        if !keep { return build(); }
        let registered=self.column_registrations.get();
        let built=Cell::new(false);
        let el=rune::memo::cached(rune::memo::digest(&("settled-row",version,seat)),|| {
            built.set(true);
            let el=build();
            if self.column_registrations.get()!=registered {
                self.settled_rows.borrow_mut().1.insert(seat,false);
            }
            el
        });
        #[cfg(test)]
        { let count=if built.get(){&self.row_builds}else{&self.row_hits}; count.set(count.get()+1); }
        el
    }

    /// Only the main static column calls this. Rune preserves the original
    /// unkeyed identity and retained handlers. Dynamic registration is
    /// checked on the real build; a registering column is never reused.
    pub(super) fn static_column(&self, version:(u64,u64), build: impl FnOnce() -> rune::El) -> rune::El {
        if !self.open.get() || self.column_unreusable.get()==Some(version) {
            return build();
        }
        #[cfg(test)]
        if self.column_cold.get() { return build(); }
        let built=Cell::new(false);
        let registered=self.column_registrations.get();
        let el=rune::memo::cached(version, || {
            built.set(true);
            #[cfg(test)]
            self.column_builds.set(self.column_builds.get()+1);
            let el=build();
            // This is also a fail-closed backstop if a new kind registers a
            // page or live line without the static-kind predicate knowing it.
            if self.column_registrations.get()!=registered {
                self.column_unreusable.set(Some(version));
            }
            el
        });
        #[cfg(test)]
        if !built.get() { self.column_hits.set(self.column_hits.get()+1); }
        el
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
    /// The teammates file, read once per build; outside a build, read every time. The window reads it through
    /// [`team`] (shared, [`Self::team_shared`]); this owned-value form is the tests'.
    #[cfg(test)]
    pub(crate) fn team(&self, read: impl FnOnce() -> Option<serde_json::Value>) -> Option<Rc<serde_json::Value>> {
        self.team_shared(|| read().map(Rc::new))
    }

    /// [`Self::team`] for a reader that hands out a value it already shares.
    pub(crate) fn team_shared(&self, read: impl FnOnce() -> Option<Rc<serde_json::Value>>) -> Option<Rc<serde_json::Value>> {
        if !self.open.get() {
            return read();
        }
        if let Some(kept) = self.team.borrow().as_ref() {
            return kept.clone();
        }
        let made = read();
        *self.team.borrow_mut() = Some(made.clone());
        made
    }

    /// The recorded cloud turns, read once per build; outside a build, read every time.
    pub(crate) fn cloud_turns(&self, read: impl FnOnce() -> CloudTurns) -> CloudTurns {
        if !self.open.get() {
            return read();
        }
        if let Some(kept) = self.cloud_turns.borrow().as_ref() {
            return kept.clone();
        }
        let made = read();
        *self.cloud_turns.borrow_mut() = Some(made.clone());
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

    /// True when this register was drawn inside the main window's view.
    /// A standalone transcript renderer must not install that window's
    /// stateful scheduling handlers.
    pub(crate) fn drew_live_register(&self, has_clock: bool) -> bool {
        if !self.open.get() { return false; }
        self.column_registrations.set(self.column_registrations.get().wrapping_add(1));
        self.live_register.set((true, has_clock));
        true
    }

    /// True when this page's card was drawn inside the main window's view; a transcript drawn on its own runs none.
    pub(crate) fn drew_page(&self, key: &str, page: impl FnOnce() -> Option<crate::page_card_ui::Drawn>) -> bool {
        if !self.open.get() { return false; }
        let Some(page) = page() else { return false };
        self.column_registrations.set(self.column_registrations.get().wrapping_add(1));
        self.pages.borrow_mut().insert(key.to_owned(), page);
        true
    }

    /// Which drawing of the reply page `source` this is, in the build under way.
    pub(crate) fn nth_reply_page(&self, source: u64) -> usize {
        self.column_registrations.set(self.column_registrations.get().wrapping_add(1));
        let mut seen = self.reply_pages.borrow_mut();
        let nth = seen.entry(source).or_default();
        *nth += 1;
        *nth - 1
    }

    pub(crate) fn drawn_pages(&self) -> std::collections::BTreeMap<String, crate::page_card_ui::Drawn> {
        self.pages.borrow().clone()
    }

    pub(crate) fn live_register(&self) -> (bool, bool) {
        self.live_register.get()
    }

    /// Whether the last build drew a shimmering row; `None` before the first build.
    pub(crate) fn shimmer(&self) -> Option<bool> {
        self.shimmer.get()
    }
}

/// The teammates file (`people::team`), read once per build of the window, and only when it changed on disk since the
/// last read: a build otherwise asks the file's size and time, which costs no read and no parse.
pub(crate) fn team(s: &crate::State) -> Option<Rc<serde_json::Value>> {
    s.view_memo.team_shared(|| {
        let store = s.data.as_ref()?;
        let path = store.root().join("teammates.json");
        let stamp = || -> Option<TeamStamp> {
            let meta = std::fs::metadata(&path).ok()?;
            Some((meta.len(), meta.modified().ok()?))
        };
        let before = stamp();
        if let (Some(now), Some((at, kept))) = (before, s.view_memo.team_file.borrow().as_ref())
            && now == *at
        {
            return Some(kept.clone());
        }
        #[cfg(test)]
        TEAM_FILE_READS.with(|reads| reads.set(reads.get() + 1));
        let read = locust_core::people::team(store).ok().map(Rc::new);
        // `people::team` may write the file first (it seeds a missing one), so the stamp kept is the one after the read,
        // and only when nothing changed it in between.
        let after = stamp();
        *s.view_memo.team_file.borrow_mut() = match (&read, after) {
            (Some(value), Some(at)) if before.is_none() || before == Some(at) => Some((at, value.clone())),
            _ => None,
        };
        read
    })
}

#[cfg(test)]
thread_local! {
    /// How many times [`team`] read the teammates file from disk on this thread.
    pub(crate) static TEAM_FILE_READS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
#[path = "view_memo_tests.rs"]
mod view_memo_tests;

#[cfg(test)]
#[path="conversation_memo_tests.rs"]
mod conversation_memo_tests;
