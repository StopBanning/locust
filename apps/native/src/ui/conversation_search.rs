//! Cross-conversation sidebar search — port of `status.ts` `missionsMatching`.

use crate::conversation_list::{ConversationSource, SidebarMission};
use crate::{State, store::Store};
use locust_core::ledger::{SearchHit, safe_id, search_file};
use rune::{Latest, Waker};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
};

pub(super) fn missions_matching<'a>(
    rows: impl IntoIterator<Item = &'a SidebarMission>,
    query: &str,
    also_called: Option<impl Fn(&SidebarMission) -> Option<String>>,
) -> Vec<&'a SidebarMission> {
    let rows = rows.into_iter();
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return rows.collect();
    }
    rows.filter(|row| {
        row.title.to_lowercase().contains(&needle)
            || row.mission_id.to_lowercase().contains(&needle)
            || row.said.to_lowercase().contains(&needle)
            || also_called.as_ref().and_then(|name| name(row)).is_some_and(|name| name.to_lowercase().contains(&needle))
    }).collect()
}

struct Request {
    query: String,
    source: ConversationSource,
    face: Option<String>,
    profile: (PathBuf, PathBuf),
    /// The list changed since: look again, at what changed.
    old: bool,
}

/// A row, how new it was when its turns were read, and what was found.
type Looked = (String, String, Option<SearchHit>);

struct Scan {
    stop: Arc<AtomicBool>,
    looked: Receiver<Looked>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(super) struct SidebarSearch {
    request: Option<Request>,
    scan: Option<Scan>,
    hits: HashMap<String, SearchHit>,
    /// Rows read for this query, each as new as it was then: read again only once it changed.
    looked: HashMap<String, String>,
    /// Every row was read once for this query: only now can the list say that nothing matches.
    read_through: bool,
    worker: Latest<()>,
    waker: Option<Waker>,
    #[cfg(test)]
    before_file: Option<Arc<dyn Fn(&str) + Send + Sync>>,
}

impl Default for SidebarSearch {
    fn default() -> Self {
        Self {
            request: None,
            scan: None,
            hits: HashMap::new(),
            looked: HashMap::new(),
            read_through: false,
            worker: Latest::default().own_workers(),
            waker: None,
            #[cfg(test)]
            before_file: None,
        }
    }
}

impl SidebarSearch {
    pub(super) fn set_waker(&mut self, waker: Waker) {
        self.worker.set_waker(waker.clone());
        self.waker = Some(waker);
    }

    pub(super) fn clear(&mut self) -> bool {
        self.scan = None;
        self.worker.cancel();
        self.request = None;
        self.looked.clear();
        self.read_through = false;
        !std::mem::take(&mut self.hits).is_empty()
    }

    /// The list changed. What was found stays on screen while the rows that changed are read.
    pub(super) fn look_again(&mut self) {
        if let Some(request) = &mut self.request {
            request.old = true;
        }
    }

    pub(super) fn hit(&self, query: &str, id: &str) -> Option<&SearchHit> {
        self.request.as_ref().filter(|request| request.query == query)?;
        self.hits.get(id)
    }

    /// Whether what was read so far answers `request` too.
    fn goes_on_as(&self, request: &Request) -> bool {
        self.request.as_ref().is_some_and(|held| held.query == request.query && held.profile == request.profile)
    }

    fn start(&mut self, request: Request, store: Store, mut candidates: Vec<Candidate>) {
        if self.goes_on_as(&request) {
            self.take_hits();
            self.scan = None;
            self.worker.cancel();
            // Another filter lists chats that were not read yet; the list itself changing says nothing new.
            let refiltered = self.request.as_ref().is_some_and(|held| held.source != request.source || held.face != request.face);
            if refiltered && candidates.iter().any(|candidate| !self.looked.contains_key(&candidate.row)) {
                self.read_through = false;
            }
            candidates.retain(|candidate| self.looked.get(&candidate.row) != Some(&candidate.at));
        } else {
            self.clear();
        }
        let needle = request.query.trim().to_lowercase();
        self.request = Some(request);
        if candidates.is_empty() {
            self.read_through = true;
            return;
        }
        let (send, looked) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.scan = Some(Scan { stop: stop.clone(), looked });
        let waker = self.waker.clone();
        #[cfg(test)]
        let before_file = self.before_file.clone();
        self.worker.request((), move |()| {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let native = store.ledger_dir().ok();
            let electron = store.electron().join("mission-ledger");
            let cancelled = || stop.load(Ordering::Relaxed);
            for candidate in candidates {
                if cancelled() {
                    break;
                }
                let mut hit = None;
                for (id, from_native) in candidate.turns {
                    if cancelled() {
                        return;
                    }
                    #[cfg(test)]
                    if let Some(before_file) = &before_file {
                        before_file(&id);
                    }
                    let filename = format!("{id}.jsonl");
                    let path = match from_native {
                        Some(true) => native.as_ref().map(|dir| dir.join(&filename)),
                        Some(false) => Some(electron.join(&filename)),
                        None => native.as_ref().map(|dir| dir.join(&filename)).filter(|path| path.is_file())
                            .or_else(|| Some(electron.join(&filename))),
                    };
                    let Some(path) = path else { continue };
                    match search_file(&path, &id, &needle, cancelled) {
                        Some(SearchHit::Person) => {
                            hit = Some(SearchHit::Person);
                            break;
                        }
                        Some(found) if hit.is_none() => hit = Some(found),
                        _ => {}
                    }
                }
                let found = hit.is_some();
                if cancelled() || send.send((candidate.row, candidate.at, hit)).is_err() {
                    break;
                }
                if found && let Some(wake) = &waker {
                    wake();
                }
            }
        });
    }

    fn take_hits(&mut self) -> bool {
        let done = self.worker.take().is_some();
        let mut changed = false;
        if let Some(scan) = &self.scan {
            for (row, at, hit) in scan.looked.try_iter() {
                changed |= match hit {
                    Some(hit) => { self.hits.insert(row.clone(), hit); true }
                    None => self.hits.remove(&row).is_some(),
                };
                self.looked.insert(row, at);
            }
        }
        if done {
            self.scan = None;
            changed |= !std::mem::replace(&mut self.read_through, true);
        }
        changed
    }
}

struct Candidate {
    row: String,
    /// When each of its turns was last written.
    at: String,
    turns: Vec<(String, Option<bool>)>,
}

/// Whether the answers are still being read for what is in the search box, so that nothing matching yet means nothing.
pub(super) fn still_looking(s: &State) -> bool {
    let query = &s.sidebar_query.text;
    s.data.is_some() && !query.trim().is_empty()
        && !(s.sidebar_search.read_through && s.sidebar_search.request.as_ref().is_some_and(|request| request.query == *query))
}

pub(super) fn newest_first(rows: &mut [&SidebarMission]) {
    rows.sort_by_cached_key(|row| {
        std::cmp::Reverse(row.last_at.as_deref().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map(|at| at.timestamp_millis()).unwrap_or(0))
    });
}

pub(super) fn immediate<'a>(s: &State, rows: &[&'a SidebarMission]) -> Vec<&'a SidebarMission> {
    let teammates: HashMap<_, _> = s.recent.iter().map(|row| (row.id.as_str(), row.teammate.as_str())).collect();
    missions_matching(rows.iter().copied(), &s.sidebar_query.text, Some(|row: &SidebarMission| {
        teammates.get(row.mission_id.as_str()).map(|name| (*name).to_owned())
    }))
}

pub(super) fn poll(s: &mut State, shown: bool) -> bool {
    let query = &s.sidebar_query.text;
    let active = shown && !s.layout_compact.get() && s.layout_pref != "compact"
        && !s.elsewhere_cover.covered && !crate::pages::is(s, crate::pages::Page::Boot);
    let Some(store) = s.data.as_ref().filter(|_| active && !query.trim().is_empty()) else {
        return s.sidebar_search.request.is_some() && s.sidebar_search.clear();
    };
    let current = s.sidebar_search.request.as_ref().is_some_and(|request| {
        !request.old && request.query == *query && request.source == s.sidebar_source && request.face == s.sidebar_face_filter
            && request.profile.0.as_path() == store.root() && request.profile.1.as_path() == store.electron()
    });
    if !current {
        let request = Request {
            query: query.clone(),
            source: s.sidebar_source,
            face: s.sidebar_face_filter.clone(),
            profile: (store.root().to_owned(), store.electron().to_owned()),
            old: false,
        };
        let missions = crate::sidebar::recent_missions(s);
        let mut visible = crate::sidebar::visible_sidebar_missions(s, &missions);
        newest_first(&mut visible);
        let immediate: HashSet<_> = immediate(s, &visible).into_iter().map(|m| m.mission_id.as_str()).collect();
        let listed: HashMap<_, _> = s.recent.iter().filter_map(|row| {
            let native = match row.started_by.as_str() {
                "native" => true,
                "ledger" => false,
                _ => return None,
            };
            Some((row.id.as_str(), native))
        }).collect();
        let updated: HashMap<_, _> = s.recent.iter().map(|row| (row.id.as_str(), row.updated.as_str())).collect();
        let candidates = visible.into_iter().filter(|m| !immediate.contains(m.mission_id.as_str()))
            .filter_map(|m| {
                let members = if m.member_ids.is_empty() { std::slice::from_ref(&m.mission_id) } else { &m.member_ids };
                let turns = members.iter().rev().filter(|id| safe_id(id)).map(|id| {
                    (id.clone(), listed.get(id.as_str()).copied())
                }).collect::<Vec<_>>();
                // Any of its turns can change, not only the newest.
                let at = members.iter().map(|id| updated.get(id.as_str()).copied().unwrap_or_default())
                    .chain(m.last_at.as_deref()).collect::<Vec<_>>().join(" ");
                (!turns.is_empty()).then(|| Candidate { row: m.mission_id.clone(), at, turns })
            }).collect();
        let changed = !s.sidebar_search.hits.is_empty() && !s.sidebar_search.goes_on_as(&request);
        let read_through = s.sidebar_search.read_through;
        s.sidebar_search.start(request, store.clone(), candidates);
        return changed || s.sidebar_search.read_through != read_through;
    }
    s.sidebar_search.take_hits()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation_list::SidebarMission;

    fn row(id: &str, title: &str, said: &str) -> SidebarMission {
        SidebarMission {
            mission_id: id.into(),
            title: title.into(),
            phase: "completed".into(),
            last_at: Some("2026-10-10T05:00:00.000Z".into()),
            root_id: None,
            member_ids: Vec::new(),
            owner_id: None,
            said: said.into(),
            nested_under: None,
            integrity_issue_count: 0,
            needs_you: false,
            app_started: false,
        }
    }

    // search-finds-every-turn.test.tsx / missionsMatching
    #[test]
    fn a_sidebar_search_finds_title_id_said_and_teammate() {
        let rows = [
            row("m_1", "Deploy plan", "also check the signup form"),
            row("m_2", "Other", "nothing here"),
        ];
        let by_said = missions_matching(
            &rows,
            "signup",
            None::<fn(&SidebarMission) -> Option<String>>,
        );
        assert_eq!(by_said.len(), 1);
        assert_eq!(by_said[0].mission_id, "m_1");
        let by_title = missions_matching(
            &rows,
            "deploy",
            None::<fn(&SidebarMission) -> Option<String>>,
        );
        assert_eq!(by_title.len(), 1);
        let by_id = missions_matching(&rows, "m_2", None::<fn(&SidebarMission) -> Option<String>>);
        assert_eq!(by_id.len(), 1);
        let by_mate = missions_matching(
            &rows,
            "atlas",
            Some(|r: &SidebarMission| {
                if r.mission_id == "m_1" {
                    Some("Atlas".into())
                } else {
                    None
                }
            }),
        );
        assert_eq!(by_mate.len(), 1);
        assert_eq!(
            missions_matching(&rows, "   ", None::<fn(&SidebarMission) -> Option<String>>).len(),
            2
        );
    }
}

#[cfg(test)]
#[path = "conversation_reply_search_tests.rs"]
mod reply_tests;
