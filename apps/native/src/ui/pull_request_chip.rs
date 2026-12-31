//! THE FOLDER'S PULL REQUEST, IN THE HEADER, ON LINKS, AND WATCHED FOR NEWS.
//!
//! Port of Electron's `PullRequestChip.tsx`, `PullRequestNewsBanner.tsx`, and `PullLinkChipView`.

use super::*;
use locust_core::{
    folder_commit::{FolderCommits, RealNetwork},
    pull_requests::{
        self, ConversationPiece, FolderPullRequest, IssueLinkState, LinkWatch, LinkedIssue,
        LinkedPullRequest, PullLinkAddress, PullLinkChecks, PullLinkReader, PullRequestChecks,
        PullRequestNews, PullRequestState, PullRequestWatch, conversation_pieces, is_pull_link_moving,
        issue_link_hover, issue_link_word, now_ms, pull_link_hover, pull_link_word, pull_request_ask,
        pull_request_line,
    },
};
use rune::Icon;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

const WATCHED_FILE: &str = "watched_pull_requests.json";
const MAX_WATCHED_URLS: usize = 50;

pub static GITHUB_MARK: Icon = Icon {
    name: "github",
    view: 16.0,
    body: r#"<path fill="currentColor" d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"/>"#,
};

#[derive(Clone)]
enum LinkRead { Pull(PullLinkAddress), Issue(PullLinkAddress) }

pub(super) struct PrState {
    pub commits: Arc<FolderCommits>,
    pub link_reader: Arc<PullLinkReader>,
    pub read_job: Latest<(PathBuf, Option<FolderPullRequest>)>,
    /// Core's watch (Electron main's `createPullRequestWatch`, index.ts 3566): it keeps what is watched, compares each
    /// look with the one before and stops on a merge. The window is its `schedule`: while `timer_armed`, it asks for a
    /// look every `every_ms`. Its looks run `gh` off this thread (`watch_off_thread`).
    pub watch: Arc<PullRequestWatch>,
    /// What the watch reads: the folder whose pull request is watched, and the commits reader (kept current in `poll`).
    pub watch_target: Arc<Mutex<WatchTarget>>,
    watch_profile: Option<(PathBuf,PathBuf)>,
    watch_store_known: bool,
    watch_epochs:HashMap<String,u64>,
    browser_watch: Arc<Mutex<Vec<BrowserWatchCall>>>,
    pub watch_said: Receiver<WatchSaid>,
    /// Watch calls still running off the UI thread, so `poll` keeps coming back for what they say.
    pub watch_out: Arc<AtomicUsize>,
    /// The 50 ms step a wake is asked for while a watch call is out (`working_shimmer::next_grid_wake`).
    watch_wake: Option<i64>,
    pub folder: Option<PathBuf>,
    pub current: Option<(PathBuf, Option<FolderPullRequest>)>,
    pub was_running: bool,
    pub was_focused: bool,
    pub watched_urls: Vec<String>,
    pub watched_loaded: bool,
    pub next_watch_at: Option<Instant>,
    pub news: Option<PullRequestNews>,
    pub link_watch: LinkWatch<LinkedPullRequest>,
    /// The links the shown words held when last searched, and which words those were.
    links_found: Option<(u64, Vec<PullLinkAddress>, Vec<PullLinkAddress>)>,
    pub issue_watch: LinkWatch<LinkedIssue>,
    #[cfg(test)]
    link_worker_starts: usize,
    #[cfg(test)]
    link_worker_refused_for_test: bool,
    link_queued: VecDeque<LinkRead>,
    link_active: usize,
    pub link_pending: HashSet<PullLinkAddress>,
    pub issue_pending: HashSet<PullLinkAddress>,
    pub link_tx: Sender<(PullLinkAddress, Option<LinkedPullRequest>)>,
    pub link_rx: Receiver<(PullLinkAddress, Option<LinkedPullRequest>)>,
    pub issue_tx: Sender<(PullLinkAddress, Option<LinkedIssue>)>,
    pub issue_rx: Receiver<(PullLinkAddress, Option<LinkedIssue>)>,
    pub next_link_tick_at: Option<u64>,
    pub record_opened_urls: bool,
    pub opened_urls: Vec<String>,
}

/// What core's watch tells the window: a look's pull request (for the chip), or news (Electron's `onNews`).
pub(super) enum WatchSaid {
    Read(u64,FolderPullRequest),
    News(u64,PullRequestNews),
}

/// The URL's folder is an admitted address, not whichever folder the
/// desktop happens to draw on the next poll.
pub(super) struct WatchTarget {
    folders: HashMap<String,PathBuf>,
    commits: Arc<FolderCommits>,
}
fn core_watch(target: &Arc<Mutex<WatchTarget>>) -> (Arc<PullRequestWatch>, Receiver<WatchSaid>) {
    let (said_tx, said_rx) = channel();
    let (read_tx, target) = (said_tx.clone(), target.clone());
    let watch = PullRequestWatch::new_observed_many(
        move || {
            let Ok(target) = target.lock() else {return vec![];};
            let (folders,commits)=(target.folders.clone(),target.commits.clone());
            drop(target);
            folders.into_iter().filter_map(|(url,folder)|{
                if canonical_watch_folder(&folder).as_ref()!=Some(&folder){return None;}
                let pr=commits.pull_request(&folder).filter(|pr| pr.url==url)?;
                (canonical_watch_folder(&folder).as_ref()==Some(&folder)).then_some(pr)
            }).collect()
        },
        move |epoch,news| {
            let _ = said_tx.send(WatchSaid::News(epoch,news));
        },
        move |epoch,pr| {let _=read_tx.send(WatchSaid::Read(epoch,pr));},
    );
    (Arc::new(watch), said_rx)
}

impl Default for PrState {
    fn default() -> Self {
        let (link_tx, link_rx) = channel();
        let (issue_tx, issue_rx) = channel();
        let commits = Arc::new(FolderCommits::default());
        let watch_target = Arc::new(Mutex::new(WatchTarget{folders:HashMap::new(),commits:commits.clone()}));
        let (watch, watch_said) = core_watch(&watch_target);
        Self {
            commits,
            link_reader: Arc::new(PullLinkReader::new(Arc::new(RealNetwork))),
            read_job: Latest::default(),
            watch,
            watch_target,
            watch_profile:None, watch_store_known:false, watch_epochs:HashMap::new(),browser_watch:Arc::default(),
            watch_said,
            watch_out: Arc::new(AtomicUsize::new(0)),
            watch_wake: None,
            folder: None,
            current: None,
            was_running: false,
            was_focused: true,
            watched_urls: Vec::new(),
            watched_loaded: false,
            next_watch_at: None,
            news: None,
            link_watch: LinkWatch::default(),
            links_found: None,
            issue_watch: LinkWatch::default(),
            #[cfg(test)]
            link_worker_starts: 0,
            #[cfg(test)]
            link_worker_refused_for_test: false,
            link_queued: VecDeque::new(),
            link_active: 0,
            link_pending: HashSet::new(),
            issue_pending: HashSet::new(),
            link_tx,
            link_rx,
            issue_tx,
            issue_rx,
            next_link_tick_at: None,
            record_opened_urls: false,
            opened_urls: Vec::new(),
        }
    }
}

fn active_folder(s: &State) -> Option<PathBuf> {
    selected_conversation(s)?;
    crate::thread_view::conversation_folder(s)
}

fn load_watched_if_needed(s: &mut State) {
    let profile=s.data.as_ref().map(|store|(store.root().to_path_buf(),store.electron().to_path_buf()));
    if s.pr.watch_profile==profile&&s.pr.watched_loaded{return;}
    if s.pr.watch_profile.is_some()&&s.pr.watch_profile!=profile {
        s.pr.watch.stop();
        let target=Arc::new(Mutex::new(WatchTarget{folders:HashMap::new(),commits:s.pr.commits.clone()}));
        let (watch,said)=core_watch(&target);
        s.pr.watch=watch;s.pr.watch_target=target;s.pr.watch_said=said;
        s.pr.watched_urls.clear();s.pr.watch_epochs.clear();s.pr.watched_loaded=false;s.pr.watch_store_known=false;
        s.pr.next_watch_at=None;s.pr.news=None;
    }
    s.pr.watch_profile=profile;
    let Some(store)=&s.data else{return;};
    if s.pr.watched_loaded{return;}
    s.pr.watched_loaded=true;
    let values=match locust_core::desk_reads::profile_json(store,WATCHED_FILE) {
        Ok(None)=>vec![],
        Ok(Some(serde_json::Value::Array(rows)))=>rows,
        _=>return,
    };
    let mut urls=vec![];let mut bound=HashMap::new();
    for row in values.into_iter().take(MAX_WATCHED_URLS) {
        let Some(url)=row.as_str().or_else(||row["url"].as_str()) else {return;};
        if !is_pull_url(url){return;}
        if let Some(folder)=row["folder"].as_str().map(PathBuf::from) {
            if !folder.is_absolute(){return;}
            bound.insert(url.to_owned(),folder);
        } else if !row.is_string(){return;}
        urls.push(url.to_owned());
    }
    s.pr.watched_urls=urls;
    s.pr.watch_store_known=true;
    let urls:Vec<_>=bound.keys().cloned().collect();
    s.pr.watch_target.lock().unwrap_or_else(|e|e.into_inner()).folders=bound;
    // All restored targets enter the same owner, with its one scheduled look.
    if !urls.is_empty(){for url in urls{if let Some(epoch)=s.pr.watch.set_watching(&url,true){s.pr.watch_epochs.insert(url,epoch);}}watch_off_thread(s,PullRequestWatch::look);}
}

fn canonical_watch_folder(folder:&std::path::Path)->Option<PathBuf>{
    let real=folder.canonicalize().ok()?;
    real.is_dir().then_some(real)
}

fn is_pull_url(url:&str)->bool{
    pull_requests::github_link_of(url).is_some_and(|link|link.kind==pull_requests::GitHubLinkKind::Pull
        && url==format!("https://github.com/{}/{}/pull/{}",link.address.owner,link.address.repo,link.address.number))
}

fn save_watched(store:Option<&locust_core::store::Store>,urls:&[String],folders:&HashMap<String,PathBuf>)->Result<(),String> {
    let Some(store)=store else{return Ok(());};
    let list:Vec<_>=urls.iter().map(|url|match folders.get(url){
        Some(folder)=>serde_json::json!({"url":url,"folder":folder}),
        None=>serde_json::json!(url),
    }).collect();
    store.save_json(WATCHED_FILE,&serde_json::Value::Array(list)).map_err(|_|"The watch could not be saved.".to_owned())
}

struct BrowserWatchCall {
    store:locust_core::store::Store,
    folder:PathBuf,
    chosen:PathBuf,
    generation:u64,
    desk:crate::desk_reads::Shared,
    url:String,
    on:bool,
    admitted:Arc<std::sync::atomic::AtomicU8>,
    answer:Sender<Result<bool,String>>,
}

const WATCH_CHANNEL:&str="folder:pull-request-watch";
/// Electron index.ts:3594–3598: the bool is the resulting watch state,
/// not another request to start a run. The browser supplies a URL, never
/// a folder. Verify the current project and its actual PR off-window.
pub(super) fn register_desk_watch(s:&State,handlers:&mut HashMap<String,locust_core::desk_host::DeskHandler>,
    store:locust_core::store::Store,desk:crate::desk_reads::Shared,wake:Option<Waker>) {
    use locust_core::desk_host::DeskValue;
    let commits=s.pr.commits.clone();
    let lane=s.pr.browser_watch.clone();
    handlers.insert(WATCH_CHANNEL.into(),Arc::new(move|_,args|{
        let [DeskValue::Json(serde_json::Value::String(url)),DeskValue::Json(on)]=args else {
            return Ok(DeskValue::Json(serde_json::json!(false)));
        };
        if !is_pull_url(url){return Ok(DeskValue::Json(serde_json::json!(false)));}
        let generation=crate::desk_reads::scope_stamp(&desk,&store)?;
        let folder=crate::desk_reads::in_scope(&desk,&store,|folder,made,_,_|{
            if made {return Err("The project folder could not be read.".into());}
            let folder=folder.ok_or("The project folder could not be read.")?;
            // A cache from before a branch switch is not a receipt.
            let real=canonical_watch_folder(folder).ok_or("The project folder could not be read.")?;
            commits.forget_sign_in();
            let found=commits.pull_request(&real);
            if canonical_watch_folder(folder).as_ref()!=Some(&real){return Err("The open folder changed. Choose it again.".into());}
            Ok(found.filter(|pr|pr.url==*url&&matches!(pr.state,PullRequestState::Open|PullRequestState::Draft))
                .map(|_|(folder.to_path_buf(),real)))
        },WATCH_CHANNEL)?;
        let Some((chosen,folder))=folder else{return Ok(DeskValue::Json(serde_json::json!(false)));};
        if crate::desk_reads::scope_stamp(&desk,&store)?!=generation{return Err("The open folder changed. Choose it again.".into());}
        let (answer,received)=channel();
        let admitted=Arc::new(std::sync::atomic::AtomicU8::new(0));
        {
            let mut pending=lane.lock().unwrap_or_else(|e|e.into_inner());
            if pending.len()>=16{return Err("The watch could not be confirmed.".into());}
            pending.push(BrowserWatchCall{store:store.clone(),folder,chosen,generation,desk:desk.clone(),url:url.clone(),on:on==&serde_json::Value::Bool(true),admitted:admitted.clone(),answer});
        }
        if let Some(wake)=&wake{wake();}
        let answer=received.recv_timeout(Duration::from_secs(30)).map_err(|_|{
            let _=admitted.compare_exchange(0,2,Ordering::AcqRel,Ordering::Acquire);
            "The watch could not be confirmed. Check Locust on your computer before trying again.".to_owned()
        })??;
        Ok(DeskValue::Json(serde_json::json!(answer)))
    }));
}

fn poll_browser_watch(s:&mut State)->bool {
    let pending=std::mem::take(&mut *s.pr.browser_watch.lock().unwrap_or_else(|e|e.into_inner()));
    let mut changed=false;
    for call in pending{
        if call.admitted.compare_exchange(0,1,Ordering::AcqRel,Ordering::Acquire).is_err(){continue;}
        let current=s.data.as_ref().is_some_and(|store|store.root()==call.store.root()&&store.electron()==call.store.electron())
            && s.home.folder_path.as_deref().map(std::path::Path::new)==Some(call.chosen.as_path())
            && canonical_watch_folder(&call.chosen).as_ref()==Some(&call.folder)
            && crate::desk_reads::scope_stamp(&call.desk,&call.store)==Ok(call.generation);
        let result=if !current{Err("The open folder changed. Choose it again.".into())}
            else{set_watched(s,&call.folder,&call.url,call.on).map(|_|{changed=true;is_watched(s,&call.url)})};
        let _=call.answer.send(result);
    }
    changed
}

pub(super) fn open_github_url(s: &mut State, url: &str) {
    if pull_requests::github_link_of(url).is_none() {
        return;
    }
    if s.pr.record_opened_urls {
        s.pr.opened_urls.push(url.to_owned());
        return;
    }
    crate::desktop_open_ui::external(s, url.to_owned(), |_, _| {});
}

fn start_folder_read(s: &mut State, folder: PathBuf) {
    let commits = s.pr.commits.clone();
    s.pr.read_job.request(folder, move |folder| {
        let pr = commits.pull_request(&folder);
        (folder, pr)
    });
}

/// Steps a second while a watch call is out and no window waker is kept (`poll`'s fallback).
const WATCH_STEPS: f64 = 20.0;

#[cfg(test)]
thread_local! {
    /// A window test's clock for the chip: set, it stands in for the time since the chip's clock started.
    pub(super) static WATCH_CLOCK: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// The chip's clock in seconds, on which a watch call's wakes keep their steps.
fn watch_clock() -> f64 {
    #[cfg(test)]
    if let Some(set) = WATCH_CLOCK.with(std::cell::Cell::get) {
        return set;
    }
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// A call into core's watch, off the UI thread: `watch(url, true)` and `look` both run `gh`. When it is done it wakes
/// the window (the waker `setup` keeps on `pet_faces`), so `poll` reads what it said without coming back to ask while
/// it runs (speed-3 row 4).
fn watch_off_thread(s: &State, call: impl FnOnce(&PullRequestWatch) + Send + 'static) {
    let (watch, out) = (s.pr.watch.clone(), s.pr.watch_out.clone());
    let waker = s.pet_faces.waker.borrow().clone();
    out.fetch_add(1, Ordering::SeqCst);
    // Dropping the reservation also wakes the window if the worker cannot
    // be spawned or unwinds. Neither path is a successful PR observation.
    struct WatchFinish(Arc<AtomicUsize>, Option<Waker>);
    impl Drop for WatchFinish {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
            if let Some(wake) = self.1.take() { wake(); }
        }
    }
    let finish = WatchFinish(out, waker);
    let _ = std::thread::Builder::new().name("locust-pr-watch".into()).spawn(move || {
        let _finish = finish;
        call(&watch);
    });
}

/// One look now, as a tick of the watch's timer would ask (test seam for headless drives, Electron's `look`).
#[cfg(test)]
pub(super) fn watch_look_now(s: &mut State) {
    s.pr.commits.forget_sign_in();
    watch_off_thread(s, PullRequestWatch::look);
}

fn is_watched(s: &State, url: &str) -> bool {
    s.pr.watched_urls.iter().any(|u| u == url)
}

/// The window's own list (PullRequestChip.tsx `keepWatched`), and core's watch told the same.
fn set_watched(s: &mut State, folder:&PathBuf,url: &str, on: bool) -> Result<(),String> {
    let canonical=canonical_watch_folder(folder);
    let folder=if on&&s.data.is_some(){canonical.as_ref().ok_or("The project folder could not be read.")?}
        else{canonical.as_ref().unwrap_or(folder)};
    let mut urls=s.pr.watched_urls.clone();
    let mut bound=s.pr.watch_target.lock().unwrap_or_else(|e|e.into_inner()).folders.clone();
    if on {
        if bound.get(url).is_some_and(|old|old!=folder) {return Err("That pull request is watched in another folder.".into());}
        bound.insert(url.to_owned(),folder.clone());
    } else {
        if bound.get(url).is_some_and(|old|old!=folder) {return Err("That pull request is watched in another folder.".into());}
        bound.remove(url);
    }
    urls.retain(|u|u!=url);
    if on {urls.insert(0,url.to_owned());}
    let evicted:Vec<_>=urls.iter().skip(MAX_WATCHED_URLS).cloned().collect();
    urls.truncate(MAX_WATCHED_URLS);
    for url in &evicted { bound.remove(url); }
    if s.data.is_some() && !s.pr.watch_store_known {return Err("The watched pull requests could not be read.".into());}
    save_watched(s.data.as_ref(),&urls,&bound)?;
    s.pr.watched_urls=urls;
    s.pr.watch_target.lock().unwrap_or_else(|e|e.into_inner()).folders=bound;
    for url in evicted {s.pr.watch_epochs.remove(&url);s.pr.watch.watch(&url,false);}
    if on {
        if let Some(epoch)=s.pr.watch.set_watching(url,true){s.pr.watch_epochs.insert(url.to_owned(),epoch);}
        watch_off_thread(s,PullRequestWatch::look);
    }else{s.pr.watch_epochs.remove(url);s.pr.watch.watch(url,false);}
    Ok(())
}

fn current_pr(s: &State) -> Option<&FolderPullRequest> {
    let folder = active_folder(s)?;
    s.pr.current
        .as_ref()
        .filter(|(f, _)| *f == folder)
        .and_then(|(_, pr)| pr.as_ref())
}

/// App.tsx:10330: the folder's PR belongs to a live or saved turn on the project branch,
/// not a teammate's own copy. A cached folder read is not evidence of either condition.
fn header_pr(s: &State) -> Option<&FolderPullRequest> {
    // The Electron-engine compatibility path can already have drawn turns while its ID is still coming back.
    let recorded = crate::active_record_mission_id(s).is_some()
        || selected_conversation(s).is_some_and(|(_, conversation)| !conversation.turns.is_empty());
    if !recorded && !crate::composer_wiring::composer_running(s) {
        return None;
    }
    if let Some((teammate, _)) = selected_conversation(s)
        && crate::view_memo::team(s).is_some_and(|team|
            team["teammates"].as_array().is_some_and(|rows| rows.iter().any(|row|
                row["teammateId"] == teammate.id.as_str() && row["worktree"] == true)))
    {
        return None;
    }
    current_pr(s)
}

// A queued press is for the button the person saw, not a new folder or replacement pull request.
fn matches_drawn_pr(s: &State, folder: &PathBuf, url: &str) -> bool {
    active_folder(s).as_ref() == Some(folder) && header_pr(s).is_some_and(|pr| pr.url == url)
}

fn toggle_watch(s: &mut State, tx: &mut Tx, folder: &PathBuf, url: &str, shown_watching: bool) {
    if !matches_drawn_pr(s, folder, url)
        || !current_pr(s).is_some_and(|pr| matches!(pr.state, PullRequestState::Open | PullRequestState::Draft))
        || is_watched(s, url) != shown_watching
    {
        return;
    }
    let _=set_watched(s, folder,url, !shown_watching);
    tx.wake_after(Duration::from_millis(50));
}

#[cfg(test)]
thread_local! {
    static LINK_SEARCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Which words the conversation shows, told by where they lie: a new reading of it is a new copy of them. Cheap enough
/// for every look the window takes; reading the words themselves is not.
fn shown_words(s: &State) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut words = std::collections::hash_map::DefaultHasher::new();
    if let Some(pane) = &s.ledger {
        pane.conversation.conversation_id.hash(&mut words);
        for item in &pane.items {
            if let ledger::Item::User(body) | ledger::Item::Assistant { text: body, .. } = item {
                (body.as_ptr() as usize, body.len()).hash(&mut words);
            }
            // A reply still being written can be corrected where it stands, at the same place and length.
            if let ledger::Item::Assistant { text, r#final: false, .. } = item {
                text.hash(&mut words);
            }
        }
    }
    words.finish()
}

fn collect_conversation_links(s: &State) -> (Vec<PullLinkAddress>, Vec<PullLinkAddress>) {
    let mut pulls = Vec::new();
    let mut issues = Vec::new();
    let mut seen_pulls = HashSet::new();
    let mut seen_issues = HashSet::new();
    #[cfg(test)]
    LINK_SEARCHES.with(|n| n.set(n.get() + 1));
    let Some(pane) = &s.ledger else {
        return (pulls, issues);
    };
    for item in &pane.items {
        let text_body = match item {
            ledger::Item::User(body) => body.as_str(),
            ledger::Item::Assistant { text, .. } => text.as_str(),
            _ => continue,
        };
        for piece in conversation_pieces(text_body) {
            if let ConversationPiece::Link { pull, issue, .. } = piece {
                if let Some(addr) = pull
                    && seen_pulls.insert(addr.clone())
                {
                    pulls.push(addr);
                }
                if let Some(addr) = issue
                    && seen_issues.insert(addr.clone())
                {
                    issues.push(addr);
                }
            }
        }
    }
    (pulls, issues)
}

fn spawn_pull_link_read(s: &mut State, addr: PullLinkAddress) {
    if s.pr.link_pending.insert(addr.clone()) {
        s.pr.link_queued.push_back(LinkRead::Pull(addr));
    }
}

fn spawn_issue_link_read(s: &mut State, addr: PullLinkAddress) {
    if s.pr.issue_pending.insert(addr.clone()) {
        s.pr.link_queued.push_back(LinkRead::Issue(addr));
    }
}

// Electron main/pull-link.ts:15,27: two remote lookups at once. Bound
// native workers BEFORE they wait on the reader's own semaphore.
fn start_link_reads(s:&mut State) {
    while s.pr.link_active < locust_core::pull_requests::PULL_LINK_AT_ONCE {
        let Some(work)=s.pr.link_queued.pop_front() else {break};
        s.pr.link_active+=1;
        #[cfg(test)]
        {s.pr.link_worker_starts+=1;}
        let reader=s.pr.link_reader.clone();
        let (pull,issue)=(s.pr.link_tx.clone(),s.pr.issue_tx.clone());
        let wake=s.pet_faces.waker.borrow().clone();
        let actual=work.clone();
        let run=move || {
            match actual {
                LinkRead::Pull(addr) => {
                    let value=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||reader.read_address(&addr))).ok().flatten();
                    let _=pull.send((addr,value));
                }
                LinkRead::Issue(addr) => {
                    let value=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||reader.read_issue_address(&addr))).ok().flatten();
                    let _=issue.send((addr,value));
                }
            }
            if let Some(wake)=wake {wake();}
        };
        #[cfg(test)]
        let worker=if s.pr.link_worker_refused_for_test {Err(std::io::Error::other("fixture refuses thread creation"))}
            else {std::thread::Builder::new().spawn(run)};
        #[cfg(not(test))]
        let worker=std::thread::Builder::new().spawn(run);
        // The OS may refuse even one thread. Finish that slot with no badge,
        // using the same receipt road rather than panicking or holding it forever.
        if worker.is_err() {
            match work {
                LinkRead::Pull(addr)=>{let _=s.pr.link_tx.send((addr,None));}
                LinkRead::Issue(addr)=>{let _=s.pr.issue_tx.send((addr,None));}
            }
            if let Some(wake)=s.pet_faces.waker.borrow().as_ref(){wake();}
        }
    }
}

fn forget_queued_links(s:&mut State,pulls:&[PullLinkAddress],issues:&[PullLinkAddress]) {
    let pulls:HashSet<_>=pulls.iter().collect();
    let issues:HashSet<_>=issues.iter().collect();
    let waiting=std::mem::take(&mut s.pr.link_queued);
    for read in waiting {
        match &read {
            LinkRead::Pull(addr) if !pulls.contains(addr)=>{
                s.pr.link_pending.remove(addr);
                s.pr.link_watch.cancel_pending(addr);
            }
            LinkRead::Issue(addr) if !issues.contains(addr)=>{
                s.pr.issue_pending.remove(addr);
                s.pr.issue_watch.cancel_pending(addr);
            }
            _=>s.pr.link_queued.push_back(read),
        }
    }
}

pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    load_watched_if_needed(s);
    changed|=poll_browser_watch(s);

    let running = turn_running(s);
    let folder = active_folder(s);
    let focus_regained = !s.pr.was_focused && s.window_focused;
    let run_ended = s.pr.was_running && !running;
    let folder_changed = s.pr.folder != folder;
    s.pr.was_running = running;
    s.pr.was_focused = s.window_focused;

    if let Ok(mut target) = s.pr.watch_target.lock() {
        target.commits=s.pr.commits.clone();
    }
    if folder_changed {
        s.pr.folder = folder.clone();
        s.pr.read_job.cancel();
        if folder.is_none() {
            s.pr.current = None;
            changed = true;
        }
    }

    if let Some(folder_path) = &folder
        && !running
        && (folder_changed || run_ended || focus_regained)
    {
        start_folder_read(s, folder_path.clone());
    }

    if let Some((read_folder, found)) = s.pr.read_job.take()
        && folder.as_ref() == Some(&read_folder)
    {
        if let Some(pr) = &found {
            if matches!(pr.state, PullRequestState::Open | PullRequestState::Draft) {
                // A pull request watched before is watched again when it shows (PullRequestChip.tsx, 0.731).
                if is_watched(s, &pr.url) && !s.pr.watch.watching(&pr.url) {
                    let _=set_watched(s,&read_folder,&pr.url,true);
                }
            } else if is_watched(s, &pr.url) {
                let _=set_watched(s,&read_folder,&pr.url,false);
            }
        }
        s.pr.current = Some((read_folder, found));
        changed = true;
    }

    // The watch's timer: one while anything is watched, none otherwise (`timer_armed`); each tick is one look.
    if s.pr.watch.timer_armed() {
        let every = Duration::from_millis(s.pr.watch.every_ms());
        let now = Instant::now();
        let next_at = *s.pr.next_watch_at.get_or_insert(now + every);
        if now >= next_at {
            watch_off_thread(s, PullRequestWatch::look);
            s.pr.next_watch_at = Some(now + every);
            tx.wake_after(every);
        } else {
            tx.wake_after(next_at.saturating_duration_since(now));
        }
    } else {
        s.pr.next_watch_at = None;
    }

    // What the watch read and said: the chip takes the newest read; news is the banner; a merged or closed one the
    // watch has let go is no longer on the window's list either.
    while let Ok(said) = s.pr.watch_said.try_recv() {
        match said {
            WatchSaid::News(epoch,news) => {
                if s.pr.watch_epochs.get(&news.url)!=Some(&epoch){continue;}
                let bound=s.pr.watch_target.lock().unwrap_or_else(|e|e.into_inner()).folders.get(&news.url).cloned();
                if !bound.is_some_and(|folder|canonical_watch_folder(&folder).as_ref()==Some(&folder)){continue;}
                crate::attention_watch::pull_request_news(s, &news);
                s.pr.news=Some(news);
            }
            WatchSaid::Read(epoch,pr) => {
                if s.pr.watch_epochs.get(&pr.url)!=Some(&epoch){continue;}
                let bound=s.pr.watch_target.lock().unwrap_or_else(|e|e.into_inner()).folders.get(&pr.url).cloned();
                let Some(read_folder)=bound else{continue;};
                if canonical_watch_folder(&read_folder).as_ref()!=Some(&read_folder){continue;}
                if matches!(pr.state,PullRequestState::Merged|PullRequestState::Closed)&&is_watched(s,&pr.url) {
                    let _=set_watched(s,&read_folder,&pr.url,false);
                }
                if folder.as_ref().and_then(|p|canonical_watch_folder(p)).as_ref()==Some(&read_folder) {
                    if let Some(chosen)=folder.clone(){s.pr.current=Some((chosen,Some(pr)));}
                }
            }
        }
        changed = true;
    }
    // A watch call wakes the window when it is done (`watch_off_thread`). With no waker kept, come back each 50 ms step
    // while one is out: one wake a step on the chip's clock, however many polls ask (speed-3 row 4: a wake 50 ms on
    // from every poll started a chain of its own at every frame something else drew).
    if s.pr.watch_out.load(Ordering::SeqCst) > 0
        && s.pet_faces.waker.borrow().is_none()
        && let Some(wake) = crate::working_shimmer::next_grid_wake(watch_clock(), WATCH_STEPS, &mut s.pr.watch_wake)
    {
        tx.wake_after(wake);
    }

    // Conversation links: read once, refresh on focus after 1 min, poll every 3 min while running.
    let now_epoch = now_ms();
    while let Ok((addr, val)) = s.pr.link_rx.try_recv() {
        s.pr.link_active=s.pr.link_active.saturating_sub(1);
        s.pr.link_pending.remove(&addr);
        s.pr.link_watch.finish_read(&addr, val, now_epoch, is_pull_link_moving);
        changed = true;
    }
    while let Ok((addr, val)) = s.pr.issue_rx.try_recv() {
        s.pr.link_active=s.pr.link_active.saturating_sub(1);
        s.pr.issue_pending.remove(&addr);
        s.pr.issue_watch.finish_read(&addr, val, now_epoch, |_| false);
        changed = true;
    }

    // Each link drawn now holds one listener; a link that left the screen lets its listener go.
    let words = shown_words(s);
    let (pulls, issues) = match s.pr.links_found.take() {
        Some((found_in, pulls, issues)) if found_in == words => (pulls, issues),
        _ => collect_conversation_links(s),
    };
    for addr in s.pr.link_watch.show(&pulls, now_epoch, is_pull_link_moving) {
        spawn_pull_link_read(s, addr);
    }
    for addr in s.pr.issue_watch.show(&issues, now_epoch, |_| false) {
        spawn_issue_link_read(s, addr);
    }
    forget_queued_links(s, &pulls, &issues);
    s.pr.links_found = Some((words, pulls, issues));

    if focus_regained {
        for addr in s.pr.link_watch.on_focus(now_epoch) {
            spawn_pull_link_read(s, addr);
        }
        for addr in s.pr.issue_watch.on_focus(now_epoch) {
            spawn_issue_link_read(s, addr);
        }
    }

    let period = s.pr.link_watch.again_ms();
    let armed = s.pr.link_watch.timer_armed();
    if let Some((read, wait)) = link_tick(&mut s.pr.next_link_tick_at, armed, now_epoch, period) {
        if read {
            for addr in s.pr.link_watch.on_tick(is_pull_link_moving) {
                spawn_pull_link_read(s, addr);
            }
        }
        tx.wake_after(Duration::from_millis(wait));
    }

    start_link_reads(s);
    changed
}

/// Wait a full period from arming, even if the window has been open for hours.
fn link_tick(next: &mut Option<u64>, armed: bool, now: u64, period: u64) -> Option<(bool, u64)> {
    if !armed {
        *next = None;
        return None;
    }
    let due = *next.get_or_insert_with(|| now.saturating_add(period));
    if now >= due {
        *next = Some(now.saturating_add(period));
        Some((true, period))
    } else {
        Some((false, due - now))
    }
}

#[cfg(test)]
mod link_tick_tests {
    use super::link_tick;

    #[test]
    fn a_new_timer_waits_a_full_interval_each_time_it_is_armed() {
        let mut next = None;
        assert_eq!(link_tick(&mut next, true, 600_000, 180_000), Some((false, 180_000)));
        assert_eq!(link_tick(&mut next, true, 779_999, 180_000), Some((false, 1)));
        assert_eq!(link_tick(&mut next, true, 780_000, 180_000), Some((true, 180_000)));
        assert_eq!(link_tick(&mut next, false, 800_000, 180_000), None);
        assert_eq!(link_tick(&mut next, true, 810_000, 180_000), Some((false, 180_000)));
    }
}

fn pr_tone_name(pr: &FolderPullRequest) -> &'static str {
    match pr.state {
        PullRequestState::Merged => "blue",
        PullRequestState::Closed | PullRequestState::Draft => "text-muted",
        PullRequestState::Open => match pr.checks {
            PullRequestChecks::Failing => "red",
            PullRequestChecks::Pending => "amber",
            PullRequestChecks::Passing | PullRequestChecks::None => "green",
        },
    }
}

/// The box, feedback and focus of Electron's .lc-button (shell.css:686–708).
fn pr_button(l: &crate::look::controls::Look, border: &str) -> El {
    let ease = rune::Curve::tween(crate::look::motion::PULL_REQUEST_CHIP_HOVER_SECONDS, rune::Easing::EASE);
    row()
        .h(30.0)
        .px(l.t.px("space-5"))
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-control"))
        .border(1.0, l.c(border))
        .border_layout()
        .hover(l.c("hover-surface"))
        .hover_border(l.c("hover-border"))
        .hover_motion(ease, ease)
        .press_scale(0.98)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .role("button")
}

fn pr_button_type(l: &crate::look::controls::Look) -> rune::TextStyle {
    l.ty.body.lh(l.t.px("text-description") * type_::LEADING)
}

/// The pull request chip itself, from FolderPullRequest (PullRequestChip.tsx:87–105).
pub(super) fn chip_view(pr: &FolderPullRequest, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let line = pull_request_line(pr);
    // The dot paints currentColor (shell.css:7860–7866), so the lc-tone-* text roles apply (19015–19032).
    let tone = match pr_tone_name(pr) {
        "blue" => "blue-text",
        "red" => "red-text",
        "amber" => "amber-text",
        "green" => "green-text",
        _ => "text-muted",
    };
    let words = pr_button_type(&l);
    pr_button(&l, "border-control")
        .key("pr-chip")
        .gap(6.0)
        .label(format!("Pull request {}, {}. Opens on GitHub.", pr.number, line))
        .help(format!("Pull request #{}: {}\n{}\nOpens on GitHub", pr.number, pr.title, line))
        .child(rune::icon(&GITHUB_MARK, 13.0).key("pr-chip-mark").color(l.c("text-secondary")))
        .child(text(format!("#{}", pr.number)).key("pr-chip-number")
            .font(words.mono().features("'tnum' 1")).color(l.c("text-secondary")))
        .child(el().key("pr-chip-dot").size(6.0, 6.0).radius(crate::look::shape::PULL_REQUEST_CHIP_CHIP_PR_CHIP_STATE).fill(l.c(tone)))
        .child(text(pr.state.word()).key("pr-chip-state").font(words).color(l.c("text-secondary")))
}

/// Watch / Watching in the normal control fill, with the green stroke and ink when pressed.
pub(super) fn watch_toggle(watching: bool, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let (label, border, ink, help) = if watching {
        ("Watching", "green-border", "green-text",
            "Watching: Locust looks every few minutes and says when a check fails, a review lands or it conflicts. Press to stop.")
    } else {
        ("Watch", "border-control", "text-secondary",
            "Watch it: Locust looks every few minutes and says when a check fails, a review lands or it conflicts.")
    };
    pr_button(&l, border)
        .key("pr-watch-toggle")
        .checked(watching)
        .label(label)
        .help(help)
        .child(text(label).font(pr_button_type(&l)).color(l.c(ink)))
}

/// Header control for the active conversation's folder pull request.
pub(super) fn control(s: &State, p: &Palette) -> El {
    let Some((folder, pr)) = active_folder(s).zip(header_pr(s)) else {
        return row();
    };
    let (open_folder, open_url) = (folder.clone(), pr.url.clone());
    let chip = chip_view(pr, p).on_press(move |s: &mut State| {
        if matches_drawn_pr(s, &open_folder, &open_url) {
            open_github_url(s, &open_url);
        }
    });
    let l = crate::look::controls::Look::of(p);
    let mut out = row().gap(l.t.px("space-3")).center_y().child(chip);
    if matches!(pr.state, PullRequestState::Open | PullRequestState::Draft) {
        let watching = is_watched(s, &pr.url);
        let url = pr.url.clone();
        out = out.child(watch_toggle(watching, p).on_press_tx(move |s: &mut State, tx: &mut Tx| {
            toggle_watch(s, tx, &folder, &url, watching);
        }));
    }
    out
}

#[cfg(test)]
#[path = "pull_request_chip_port_tests.rs"]
mod chip_port_tests;

/// News banner above the composer when a watched pull request changes.
pub(super) fn news_banner(s: &State, p: &Palette) -> Option<El> {
    let news = s.pr.news.as_ref()?;
    let teammate_name = selected_conversation(s).map(|(t, _)| t.name.as_str());
    Some(news_banner_view(
        news,
        teammate_name,
        crate::composer_wiring::conversation_draft_key(s),
        p,
    ))
}

fn news_banner_view(
    news: &PullRequestNews,
    teammate_name: Option<&str>,
    draft_key: Option<String>,
    p: &Palette,
) -> El {
    let l = crate::look::controls::Look::of(p);
    // PullRequestNewsBanner.tsx:24–39 and shell.css:8208–8227,8640–8666.
    let (border, fill, ink) = if news.needs_work {
        ("amber-border", l.c("amber-tint"), "amber-text")
    } else {
        ("border-card", rune::Color::TRANSPARENT, "text-muted")
    };
    let mut actions = row().key("pr-news-actions").gap(l.t.px("space-2")).items_start().flex_wrap().shrink();
    if news.needs_work {
        let ask_label = match teammate_name {
            Some(name) => format!("Ask {name} to fix it"),
            None => "Ask to fix it".to_owned(),
        };
        let ask_news = news.clone();
        actions = actions.child(
            crate::look::controls::button(&l, &ask_label, crate::look::controls::Tone::Neutral, false)
                .border_layout()
                .key("pr-news-ask")
                .on_press(move |s: &mut State| {
                    // A new watch result or a conversation switch can land before the old press.
                    if s.pr.news.as_ref() != Some(&ask_news)
                        || crate::composer_wiring::conversation_draft_key(s) != draft_key
                    {
                        return;
                    }
                    // App.tsx:10805–10808 and Composer.tsx:1362–1367 hand back just
                    // these words, with no files; only the person can send them.
                    s.draft.replace_text(&pull_request_ask(&ask_news));
                    s.attached.clear();
                    s.draft.focused = true;
                    s.pr.news = None;
                }),
        );
    }
    let open_news = news.clone();
    let dismiss_news = news.clone();
    actions = actions
        .child(
            crate::look::controls::button(&l, "Open on GitHub", crate::look::controls::Tone::Neutral, false)
                .border_layout()
                .key("pr-news-open")
                .on_press(move |s: &mut State| {
                    if s.pr.news.as_ref() == Some(&open_news) {
                        open_github_url(s, &open_news.url);
                    }
                }),
        )
        .child(
            // shell.css:11272–11287: the 32-point transparent Dismiss, not a filled .lc-button.
            crate::look::controls::ghost_button(&l, "Dismiss")
                .hover(l.c("hover-surface-strong"))
                .hover_border(l.c("hover-border"))
                .border_layout()
                .key("pr-news-dismiss")
                .on_press(move |s: &mut State| {
                    if s.pr.news.as_ref() == Some(&dismiss_news) {
                        s.pr.news = None;
                    }
                }),
        );

    // The workroom supplies the measured thread width and 8-point sibling gap (thread_view.rs:454,1068).
    row()
        .key("pr-news-banner")
        .role("status")
        .live_region(rune::LiveRegion::Polite)
        .w_full()
        .max_w(840.0)
        .self_center()
        .px(l.t.px("space-5"))
        .py(l.t.px("space-4"))
        .gap(l.t.px("space-4"))
        .center_y()
        .flex_wrap()
        .radius(l.t.px("radius-button"))
        .fill(fill)
        .border(1.0, l.c(border))
        .border_layout()
        .child(
            text(format!("Pull request #{}: {}.", news.number, news.said))
                .key("pr-news-said")
                .font(type_::BODY)
                .color(l.c(ink))
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .wrap(),
        )
        .child(actions)
}

/// Chip beside/below a pull request link in a conversation reply.
#[cfg(test)]
pub(super) fn pull_link_chip(link: &LinkedPullRequest, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let hover = pull_link_hover(link);
    let word = pull_link_word(link.state);
    let mut chip = row()
        .key("pr-link-chip")
        .py(2.0)
        .px(7.0)
        .gap(5.0)
        .center_y()
        .radius(crate::look::shape::PULL_REQUEST_CHIP_PULL_LINK_CHIP_PR_LINK_CHIP)
        .fill(l.c("bg-control"))
        .border(1.0, l.c("border-card"))
        .role("status")
        .label(hover.clone())
        .help(hover)
        .child(text(word).font(type_::LABEL).color(l.c("text-secondary")));
    if link.checks != PullLinkChecks::None {
        let dot_tone = match link.checks {
            PullLinkChecks::Failing => "red",
            PullLinkChecks::Running => "amber",
            PullLinkChecks::Passing => "green",
            PullLinkChecks::None => "text-muted",
        };
        chip = chip.child(el().key("pr-link-mark").size(6.0, 6.0).radius(crate::look::shape::PULL_REQUEST_CHIP_PULL_LINK_CHIP_PR_LINK_MARK).fill(l.c(dot_tone)));
    }
    chip
}

/// A person's message words, with web links they wrote pressable where they stand (ThreadItems.tsx `LinkedWords`). One
/// text, not a box for each piece: `.lc-bubble` is `white-space: pre-line` (shell.css:949-960), and a line break beside
/// a link has to break the line there too. Links look and open as a reply's do (KNOWN-DIFFERENCES: the words' own ink,
/// and the host only when the words do not name it).
#[cfg(test)]
pub(super) fn linked_words(body: &str, style: rune::TextStyle, p: &Palette) -> El {
    linked_words_in(None,body,style,p)
}

/// Person's message, with each already-read state beside its own link
/// (ThreadItems.tsx:202–248). The watch remains the only reader; unknown
/// states wear no chip. No detached duplicate receipt below the bubble.
pub(super) fn linked_words_with_states(s:&State,body:&str,style:rune::TextStyle,p:&Palette)->El {
    linked_words_in(Some(s),body,style,p)
}

fn linked_words_in(s:Option<&State>,body:&str,style:rune::TextStyle,p:&Palette)->El {
    let (ink, rule) = crate::reply_link_ink(p);
    let l=crate::look::controls::Look::of(p);
    let mut words = String::with_capacity(body.len());
    let mut spans = Vec::new();
    let mut links = Vec::new();
    let mut badges=Vec::new();
    let mut pulls=0usize;
    let mut issues=0usize;
    let mut sources=Vec::new();
    let mut derived=Vec::new();
    for (source,piece) in pull_requests::conversation_pieces_with_ranges(body) {
        let start=words.len();
        match piece {
            ConversationPiece::Text(plain) => {
                words.push_str(&plain);
                sources.push((start..words.len(),source));
            }
            ConversationPiece::Link { text: label, href, pull, issue } => {
                words.push_str(&label);
                let end=words.len();
                sources.push((start..end,source));
                spans.push(rune::Span::new(start, end).color(ink).underline(rule));
                if let Some(note) = crate::markdown_prep::link_host_note(&label, &href) {
                    let at = words.len();
                    words.push_str(&note);
                    // .lc-link__host (shell.css:16393–16397): mono, 0.86em, muted.
                    spans.push(rune::Span::new(at, words.len()).mono().size(style.size * LINK_HOST_EM).color(p.muted));
                    derived.push(at..words.len());
                }
                links.push(rune::Link::new(start..words.len(), href.clone()).hover(crate::reply_actions::reply_link_hover(p)).help(href));

                let read=if let Some(link)=pull.as_ref().and_then(|addr|s?.pr.link_watch.current(addr)) {
                    let (ink,bg)=match link.state {
                        PullRequestState::Open=>("green-text","green-tint"),
                        PullRequestState::Draft=>("text-muted","chip-bg"),
                        PullRequestState::Merged=>("violet-text","violet-tint"),
                        PullRequestState::Closed=>("red-text","red-tint"),
                    };
                    let dot=match link.checks {
                        PullLinkChecks::Passing=>Some(l.c("green")),
                        PullLinkChecks::Failing=>Some(l.c("red")),
                        PullLinkChecks::Running=>Some(l.c("amber")),
                        PullLinkChecks::None=>None,
                    };
                    let key=if pulls==0{"pr-link-chip".into()}else{format!("pr-link-chip-{pulls}")};
                    pulls+=1;
                    Some((key,pull_link_word(link.state),pull_link_hover(link),ink,bg,dot))
                } else if let Some(link)=issue.as_ref().and_then(|addr|s?.pr.issue_watch.current(addr)) {
                    let (ink,bg)=match link.state {
                        IssueLinkState::Open=>("green-text","green-tint"),
                        IssueLinkState::ClosedCompleted=>("violet-text","violet-tint"),
                        IssueLinkState::ClosedNotPlanned=>("text-muted","chip-bg"),
                    };
                    let key=if issues==0{"issue-link-chip".into()}else{format!("issue-link-chip-{issues}")};
                    issues+=1;
                    Some((key,issue_link_word(link.state),issue_link_hover(link),ink,bg,None))
                } else {None};
                if let Some((key,word,said,ink,bg,dot))=read {
                    // shell.css:16413–16425,16470–16477; em values are
                    // relative to the chip's own 0.82em face (weight 500).
                    let size=style.size*0.82;
                    let at=words.len();words.push_str(word);
                    spans.push(rune::Span::new(at,words.len()).size(size).weight(500.0));
                    badges.push((at..words.len(),key,said,rune::InlineStatusStyle{
                        margin_before:size*0.4,padding:size*0.5,height:size*1.6,rise:size*0.06,
                        bg:l.c(bg),fg:l.c(ink),dot:dot.map(|c|(size*0.45,size*0.35,c)),
                    }));
                }
            }
        }
    }
    // Keep the full original spelling of a selected Markdown link; a
    // partial selection of its label remains those selected characters.
    // Derived host/state words are neither part of the link source nor
    // selectable source bytes. Plain URL/words map one-to-one.
    if links.is_empty() {return text(words).font(style).color(p.text).shrink().wrap_anywhere().selectable(true);}
    let source=body.to_owned();
    let visible=words.clone();
    let mut drawn = text(words).font(style).color(p.text).shrink().wrap_anywhere().selectable(true)
        .spans(spans).on_link(|s: &mut State, url, _| crate::published_cards::open_web_link_later(s, url))
        .selection_copy(move |sel|{
            let picked=sel.texts().iter().find(|t|t.is_selected())?.range();
            let mut copied=String::new();
            for (drawn,raw) in &sources {
                let a=picked.start.max(drawn.start);let b=picked.end.min(drawn.end);
                if a>=b {continue;}
                if a==drawn.start&&b==drawn.end {
                    copied.push_str(source.get(raw.clone())?);
                }else{
                    copied.push_str(visible.get(a..b)?);
                }
            }
            Some(copied)
        });
    for range in derived {drawn=drawn.uncopied(range);}
    for (range,key,said,badge) in badges {drawn=drawn.inline_status(range,key,said,badge);}
    links.into_iter().fold(drawn, El::link)
}

/// The Markdown reply consumes the same held link-watch receipts as the
/// person's message. Capture this reply's finite address set; the renderer
/// must not ask for another read or retain all window state.
pub(super) fn reply_statuses(s:&State,body:&str,p:&Palette)->rune_kit::markdown::LinkStatus {
    let mut states=std::collections::HashMap::new();
    for piece in pull_requests::conversation_pieces(body) {
        if let ConversationPiece::Link {href,pull,issue,..}=piece {
            let l=crate::look::controls::Look::of(p);
            let read=if let Some(link)=pull.as_ref().and_then(|addr|s.pr.link_watch.current(addr)) {
                let (ink,bg)=match link.state {
                    PullRequestState::Open=>("green-text","green-tint"),
                    PullRequestState::Draft=>("text-muted","chip-bg"),
                    PullRequestState::Merged=>("violet-text","violet-tint"),
                    PullRequestState::Closed=>("red-text","red-tint"),
                };
                let dot=match link.checks {
                    PullLinkChecks::Passing=>Some(l.c("green")),
                    PullLinkChecks::Failing=>Some(l.c("red")),
                    PullLinkChecks::Running=>Some(l.c("amber")),
                    PullLinkChecks::None=>None,
                };
                Some((pull_link_word(link.state),pull_link_hover(link),l.c(ink),l.c(bg),dot))
            }else if let Some(link)=issue.as_ref().and_then(|addr|s.pr.issue_watch.current(addr)){
                let (ink,bg)=match link.state {
                    IssueLinkState::Open=>("green-text","green-tint"),
                    IssueLinkState::ClosedCompleted=>("violet-text","violet-tint"),
                    IssueLinkState::ClosedNotPlanned=>("text-muted","chip-bg"),
                };
                Some((issue_link_word(link.state),issue_link_hover(link),l.c(ink),l.c(bg),None))
            }else{None};
            if let Some(read)=read { states.insert(href,read); }
        }
    }
    std::rc::Rc::new(move |url,base| {
        let (word,said,fg,bg,dot)=states.get(url)?;
        let size=base*0.82;
        Some(((*word).to_owned(),said.clone(),rune::InlineStatusStyle{
            margin_before:size*0.4,padding:size*0.5,height:size*1.6,rise:size*0.06,
            fg:*fg,bg:*bg,dot:dot.map(|c|(size*0.45,size*0.35,c)),
        }))
    })
}

/// `.lc-link__host`'s `font-size: 0.86em` (shell.css:16395).
const LINK_HOST_EM: f32 = 0.86;

/// Chip for a linked GitHub issue in a conversation reply.
#[cfg(test)]
pub(super) fn issue_link_chip(link: &LinkedIssue, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let hover = issue_link_hover(link);
    let word = issue_link_word(link.state);
    // shell.css `.lc-prlink[data-issue-state=...]`: open green, completed violet, not planned grey; never a pull
    // request's red, which would say a finished issue failed.
    let (tone, ink, tint) = match link.state {
        IssueLinkState::Open => ("green", "green-text", "green-tint"),
        IssueLinkState::ClosedCompleted => ("violet", "violet-text", "violet-tint"),
        IssueLinkState::ClosedNotPlanned => ("text-muted", "text-muted", "chip-bg"),
    };
    row()
        .key("issue-link-chip")
        .py(2.0)
        .px(7.0)
        .gap(5.0)
        .center_y()
        .radius(crate::look::shape::PULL_REQUEST_CHIP_ISSUE_LINK_CHIP)
        .fill(l.c(tint))
        .border(1.0, l.c("border-card"))
        .role("status")
        .label(hover.clone())
        .help(hover)
        .child(el().key("issue-link-dot").size(6.0, 6.0).radius(crate::look::shape::PULL_REQUEST_CHIP_ISSUE_LINK_CHIP_ISSUE_LINK_STATE).fill(l.c(tone)))
        .child(text(word).key("issue-link-state").font(type_::LABEL).color(l.c(ink)))
}

/// Renders link state chips for any GitHub pull request or issue links in a message that have loaded.
#[cfg(test)]
pub(super) fn link_chips_for_text(s: &State, body: &str, p: &Palette) -> Option<El> {
    let mut chips = Vec::new();
    let mut seen_pulls = HashSet::new();
    let mut seen_issues = HashSet::new();
    for piece in conversation_pieces(body) {
        if let ConversationPiece::Link { href, pull, issue, .. } = piece {
            if let Some(addr) = pull
                && seen_pulls.insert(addr.clone())
                && let Some(link) = s.pr.link_watch.current(&addr)
            {
                let url = href.clone();
                chips.push(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(text(format!("{}#{}:", addr.repo, addr.number)).font(type_::LABEL).color(p.muted))
                        .child(pull_link_chip(link, p))
                        .on_press(move |s: &mut State| open_github_url(s, &url)),
                );
            }
            if let Some(addr) = issue
                && seen_issues.insert(addr.clone())
                && let Some(link) = s.pr.issue_watch.current(&addr)
            {
                let url = href.clone();
                chips.push(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(text(format!("{}#{}:", addr.repo, addr.number)).font(type_::LABEL).color(p.muted))
                        .child(issue_link_chip(link, p))
                        .on_press(move |s: &mut State| open_github_url(s, &url)),
                );
            }
        }
    }
    if chips.is_empty() {
        return None;
    }
    let mut strip = row().gap(8.0).flex_wrap();
    for chip in chips {
        strip = strip.child(chip);
    }
    Some(strip)
}

#[cfg(test)]
#[path = "pull_request_news_tests.rs"]
mod pull_request_news_tests;

#[cfg(test)]
#[path = "pull_request_watch_wake_tests.rs"]
mod pull_request_watch_wake_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    struct TestHarness {
        state: State,
        build: Box<dyn Fn(&State) -> El>,
    }

    fn harness_view(h: &TestHarness, _: &mut Cx<TestHarness>) -> El {
        col().w_full().h_full().child((h.build)(&h.state))
    }

    fn render_tree(build: impl Fn(&State) -> El + 'static) -> Runtime<TestHarness> {
        let mut rt = Runtime::new(
            TestHarness {
                state: State::default(),
                build: Box::new(build),
            },
            harness_view,
            (800.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt
    }

    fn collect_text(rt: &Runtime<TestHarness>) -> String {
        let mut out = String::new();
        for node in rt.elements() {
            if let Some(t) = node.text {
                out.push_str(&t);
                out.push('\n');
            }
            if let Some(lbl) = node.label {
                out.push_str(&lbl);
                out.push('\n');
            }
        }
        out
    }

    // --- a-pull-request-chip-says-its-state.test.tsx ---

    // case: names the pull request by number and state, with GitHub’s mark, and the whole line on hover
    #[test]
    fn the_chip_names_the_number_and_state_with_githubs_mark_and_the_whole_line_on_hover() {
        let pr = FolderPullRequest {
            number: 17,
            title: "Fix the cart total".into(),
            url: "https://github.com/someone/pebble/pull/17".into(),
            state: PullRequestState::Open,
            checks: PullRequestChecks::Passing,
            check_count: 2,
            not_passed: 0,
            review: None,
            conflicts: false,
            updated_at: None,
        };
        let rt = render_tree(move |_| chip_view(&pr, &Palette::new(true)));
        let all = rt.elements();
        let chip = all.iter().find(|e| e.key.as_deref() == Some("pr-chip")).expect("the chip");
        // Electron's title attribute, word for word.
        assert_eq!(
            chip.help.as_deref(),
            Some("Pull request #17: Fix the cart total\nOpen · all 2 checks passed\nOpens on GitHub")
        );
        let mark = all.iter().find(|e| e.key.as_deref() == Some("pr-chip-mark")).expect("GitHub's mark");
        assert_eq!(mark.role, "icon");
        assert_eq!(GITHUB_MARK.view, 16.0, "GitHub's mark is drawn in a 16 x 16 box, like Electron's viewBox");
        assert!(GITHUB_MARK.body.contains("M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59"));
        let texts: Vec<String> = all.iter().filter_map(|e| e.text.clone()).collect();
        assert_eq!(texts, vec!["#17".to_string(), "Open".to_string()]);
    }

    // case: wears its checks’ tone while open, and merged’s own once merged
    #[test]
    fn pull_request_chip_names_number_state_and_line() {
        let pr = FolderPullRequest {
            number: 17,
            title: "Fix the cart total".into(),
            url: "https://github.com/someone/pebble/pull/17".into(),
            state: PullRequestState::Open,
            checks: PullRequestChecks::Passing,
            check_count: 2,
            not_passed: 0,
            review: None,
            conflicts: false,
            updated_at: None,
        };
        let rt = render_tree(move |_| chip_view(&pr, &Palette::new(true)));
        let text = collect_text(&rt);
        assert!(text.contains("#17"));
        assert!(text.contains("Open"));
        assert!(text.contains("Pull request 17, Open · all 2 checks passed. Opens on GitHub."));
        assert_eq!(pr_tone_name(&FolderPullRequest {
            number: 17,
            title: "Fix the cart total".into(),
            url: "https://github.com/someone/pebble/pull/17".into(),
            state: PullRequestState::Open,
            checks: PullRequestChecks::Failing,
            check_count: 2,
            not_passed: 1,
            review: None,
            conflicts: false,
            updated_at: None,
        }), "red");
        assert_eq!(pr_tone_name(&FolderPullRequest {
            number: 17,
            title: "Fix the cart total".into(),
            url: "https://github.com/someone/pebble/pull/17".into(),
            state: PullRequestState::Open,
            checks: PullRequestChecks::Pending,
            check_count: 2,
            not_passed: 1,
            review: None,
            conflicts: false,
            updated_at: None,
        }), "amber");
        assert_eq!(pr_tone_name(&FolderPullRequest {
            number: 17,
            title: "Fix the cart total".into(),
            url: "https://github.com/someone/pebble/pull/17".into(),
            state: PullRequestState::Merged,
            checks: PullRequestChecks::Failing,
            check_count: 2,
            not_passed: 1,
            review: None,
            conflicts: false,
            updated_at: None,
        }), "blue");
        assert_eq!(pr_tone_name(&FolderPullRequest {
            number: 17,
            title: "Fix the cart total".into(),
            url: "https://github.com/someone/pebble/pull/17".into(),
            state: PullRequestState::Draft,
            checks: PullRequestChecks::None,
            check_count: 0,
            not_passed: 0,
            review: None,
            conflicts: false,
            updated_at: None,
        }), "text-muted");
    }

    // --- a-pull-request-link-wears-its-state.test.tsx ---

    // case: wears the state in words, and the checks as one mark
    #[test]
    fn pull_link_chip_wears_state_in_words_and_hover() {
        let l = crate::look::controls::Look::new(true);
        let running = LinkedPullRequest {
            state: PullRequestState::Open,
            checks: PullLinkChecks::Running,
            passed: 3,
            failed: 0,
            running: 1,
            total: 4,
        };
        let rt1 = render_tree(move |_| pull_link_chip(&running, &Palette::new(true)));
        let t1 = collect_text(&rt1);
        assert!(t1.contains("Open"));
        assert!(t1.contains("Open · 3 of 4 checks passed · 1 running"));
        // ThreadItems.tsx:244: the check status is a hover, not only an AX label.
        assert_eq!(rt1.elements().into_iter().find(|e| e.key.as_deref() == Some("pr-link-chip")).unwrap().help.as_deref(),
            Some("Open · 3 of 4 checks passed · 1 running"));
        let mark1 = rt1.elements().into_iter().find(|e| e.key.as_deref() == Some("pr-link-mark")).expect("running mark");
        assert_eq!(mark1.fill, l.c("amber"));

        let failing = LinkedPullRequest {
            state: PullRequestState::Open,
            checks: PullLinkChecks::Failing,
            passed: 1,
            failed: 1,
            running: 0,
            total: 2,
        };
        let rt2 = render_tree(move |_| pull_link_chip(&failing, &Palette::new(true)));
        assert!(collect_text(&rt2).contains("Open · 1 of 2 checks passed · 1 failing"));
        let mark2 = rt2.elements().into_iter().find(|e| e.key.as_deref() == Some("pr-link-mark")).expect("failing mark");
        assert_eq!(mark2.fill, l.c("red"));

        let merged = LinkedPullRequest {
            state: PullRequestState::Merged,
            checks: PullLinkChecks::None,
            passed: 2,
            failed: 0,
            running: 0,
            total: 2,
        };
        let rt3 = render_tree(move |_| pull_link_chip(&merged, &Palette::new(true)));
        let t3 = collect_text(&rt3);
        assert!(t3.contains("Merged"));
        assert!(!t3.contains("checks"));
        assert!(rt3.find("pr-link-mark").is_none(), "no checks mark once merged");
    }

    // --- pull-request-news-is-said.test.tsx ---

    #[test]
    fn pull_request_news_banner_says_what_changed_and_offers_fix_only_when_needed() {
        let news = PullRequestNews {
            number: 12,
            url: "https://github.com/acme/shop/pull/12".into(),
            said: "1 of 3 checks did not pass".into(),
            needs_work: true,
        };
        let n1 = news.clone();
        let rt1 = render_tree(move |_| news_banner_view(&n1, Some("Wren"), None, &Palette::new(true)));
        let t1 = collect_text(&rt1);
        assert!(t1.contains("Pull request #12: 1 of 3 checks did not pass."));
        assert!(t1.contains("Ask Wren to fix it"));
        assert!(t1.contains("Open on GitHub"));
        assert_eq!(
            pull_request_ask(&news),
            "Pull request #12 (https://github.com/acme/shop/pull/12): 1 of 3 checks did not pass. Look at what is wrong, fix it on this branch, and push the fix."
        );

        let approved = PullRequestNews {
            said: "It was approved".into(),
            needs_work: false,
            ..news
        };
        let rt2 = render_tree(move |_| news_banner_view(&approved, Some("Wren"), None, &Palette::new(true)));
        let t2 = collect_text(&rt2);
        assert!(!t2.contains("to fix it"));
        assert!(t2.contains("Open on GitHub"));

        let rt3 = render_tree(|_| watch_toggle(false, &Palette::new(true)));
        assert!(collect_text(&rt3).contains("Watch"));
        let rt4 = render_tree(|_| watch_toggle(true, &Palette::new(true)));
        assert!(collect_text(&rt4).contains("Watching"));
    }
    // --- an-issue-link-wears-its-state.test.tsx ---

    const ISSUE_URL: &str = "https://github.com/acme/app/issues/3";

    fn issue(state: IssueLinkState) -> LinkedIssue {
        LinkedIssue { state, title: "The cart forgets".into() }
    }

    fn address() -> PullLinkAddress {
        PullLinkAddress { owner: "acme".into(), repo: "app".into(), number: 3 }
    }

    // case: wears open, closed and not planned, its standing and title on hover
    #[test]
    fn the_chip_beside_an_issue_link_wears_open_closed_and_not_planned_its_standing_and_title_on_hover() {
        let l = crate::look::controls::Look::new(true);
        // Electron's words and colors: open green, completed violet, not planned grey; never the red of an abandoned
        // pull request.
        for (state, word, hover, tone) in [
            (IssueLinkState::Open, "Open", "Open · The cart forgets", "green"),
            (IssueLinkState::ClosedCompleted, "Closed", "Closed as completed · The cart forgets", "violet"),
            (IssueLinkState::ClosedNotPlanned, "Not planned", "Closed as not planned · The cart forgets", "text-muted"),
        ] {
            let link = issue(state);
            let rt = render_tree(move |_| issue_link_chip(&link, &Palette::new(true)));
            let all = rt.elements();
            let chip = all.iter().find(|e| e.key.as_deref() == Some("issue-link-chip")).expect("the chip");
            assert_eq!(chip.help.as_deref(), Some(hover), "the hover says its standing, then the title");
            assert_eq!(chip.label.as_deref(), Some(hover), "and a screen reader hears the same");
            let said = all.iter().find(|e| e.key.as_deref() == Some("issue-link-state")).expect("the state word");
            assert_eq!(said.text.as_deref(), Some(word));
            let dot = all.iter().find(|e| e.key.as_deref() == Some("issue-link-dot")).expect("the state's dot");
            assert_eq!(dot.fill, l.c(tone), "{word}");
            assert_ne!(dot.fill, l.c("red"), "{word}: a finished issue never wears a failure's red");
            // No mark for checks it has not got: the pull request chip's mark is not drawn.
            assert!(all.iter().all(|e| e.key.as_deref() != Some("pr-link-mark")), "{word}");
        }
    }

    // case: makes a bare issue in the person's message a link, as a pull request is
    #[test]
    fn a_bare_issue_in_the_persons_message_is_a_link_as_a_pull_request_is() {
        let words = |body: &'static str| {
            let rt = render_tree(move |_| linked_words(body, type_::BODY, &Palette::new(true)));
            // A link inside a text is listed after it as a part of its own (`<text>#link-0`).
            let drawn: Vec<String> = rt.elements().iter().filter(|e| !e.path.contains("#link-")).filter_map(|e| e.text.clone()).collect();
            (drawn, rt.find(ISSUE_URL).is_some())
        };
        // One text, so what was typed around the link stays around it.
        let typed = "See https://github.com/acme/app/issues/3 today";
        assert_eq!(words(typed), (vec![typed.to_owned()], true));
        // A label that hides where it goes says so after itself (ThreadItems.tsx:85-93).
        assert_eq!(words("See [the issue](https://github.com/acme/app/issues/3)."), (vec!["See the issue (github.com).".to_owned()], true));
        assert_eq!(words("The first thing"), (vec!["The first thing".to_owned()], false));
        // No answer has arrived yet, so no chip is worn.
        assert!(link_chips_for_text(&State::default(), "See https://github.com/acme/app/issues/3 today", &Palette::new(true)).is_none());
    }

    // case: keep their line breaks in a conversation, as in a room
    #[test]
    fn a_line_break_beside_a_link_breaks_the_line_as_it_does_in_plain_words() {
        let tall = |body: &'static str| {
            let rt = render_tree(move |_| col().items_start().child(linked_words(body, type_::BODY, &Palette::new(true)).key("said")));
            rt.elements().into_iter().find(|e| e.key.as_deref() == Some("said")).expect("the words").rect[3]
        };
        let three = tall("one\ntwo\nthree");
        assert!(three > tall("one") * 2.5, "plain words keep their breaks");
        assert_eq!(tall("one\nhttps://github.com/acme/app/issues/3\nthree"), three, "a link on a line of its own");
        assert_eq!(tall("https://github.com/acme/app/issues/3 one\ntwo\nthree"), three, "a link before the breaks");
        assert_eq!(tall("one\ntwo\nthree https://github.com/acme/app/issues/3"), three, "a link after them");
    }

    /// A `gh` that answers `issue view` with `answer` (None: no gh on the machine), counting the asks; no other call
    /// is answered.
    struct IssueGh {
        asked: std::sync::atomic::AtomicUsize,
        answer: Option<&'static str>,
    }
    impl locust_core::folder_commit::Network for IssueGh {
        fn run(&self, program: &str, args: &[String], _cwd: &std::path::Path) -> Result<String, String> {
            if program == "gh" && args.first().map(String::as_str) == Some("issue") && args.get(1).map(String::as_str) == Some("view") {
                self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return self.answer.map(str::to_owned).ok_or_else(|| "spawn gh ENOENT".to_owned());
            }
            Err("unexpected call".into())
        }
    }
    struct NoGh;
    impl locust_core::folder_commit::Network for NoGh {
        fn run(&self, _: &str, _: &[String], _: &std::path::Path) -> Result<String, String> {
            Err("no gh".into())
        }
    }

    /// A conversation whose person wrote the issue link, with `gh` standing in.
    fn conversation_with_the_link(gh: &Arc<IssueGh>) -> State {
        let mut s = State::default();
        crate::scenes::reply_code_scene(&mut s);
        s.pr.commits = Arc::new(locust_core::folder_commit::FolderCommits::new(Box::new(NoGh)));
        // The reader keeps no answer of its own, so every ask the window makes reaches `gh` and is counted.
        s.pr.link_reader = Arc::new(PullLinkReader::with_options(gh.clone(), Arc::new(|| 0), 0, 2));
        if let Some(pane) = s.ledger.as_mut() {
            pane.items.push(ledger::Item::User(format!("See {ISSUE_URL} today")));
        }
        s
    }

    fn pump_until(s: &mut State, done: impl Fn(&State) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            poll(s, &mut Tx::default());
            if done(s) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    // case: reads on show, again on focus after a minute, and never on a timer
    #[test]
    fn an_issue_link_is_read_on_show_again_on_focus_after_a_minute_and_never_on_a_timer() {
        use std::sync::atomic::Ordering;
        let gh = Arc::new(IssueGh { asked: Default::default(), answer: Some(r#"{"state":"OPEN","stateReason":"","title":"The cart forgets"}"#) });
        let mut s = conversation_with_the_link(&gh);
        // Not on screen yet: nothing is read, and nothing is worn.
        assert_eq!(s.pr.issue_watch.current(&address()), None);
        assert_eq!(gh.asked.load(Ordering::SeqCst), 0);
        // Shown: read, once, and the answer is worn.
        assert!(pump_until(&mut s, |s| s.pr.issue_watch.current(&address()).is_some()), "the issue was read");
        assert_eq!(s.pr.issue_watch.current(&address()), Some(&issue(IssueLinkState::Open)));
        assert_eq!(gh.asked.load(Ordering::SeqCst), 1);
        // The window leaves and comes back inside the minute: no new read.
        s.window_focused = false;
        poll(&mut s, &mut Tx::default());
        s.window_focused = true;
        for _ in 0..30 {
            poll(&mut s, &mut Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(gh.asked.load(Ordering::SeqCst), 1, "inside the minute it is not read again");
        // Never on a timer, however long it sits: nothing is armed for an issue, and a tick reads nothing.
        assert!(!s.pr.issue_watch.timer_armed());
        assert!(s.pr.issue_watch.on_tick(|_| true).is_empty());
        // In the conversation: the person's link is a link, and the answer is worn beside it.
        let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.05);
        let all = rt.elements();
        assert!(rt.find(ISSUE_URL).is_some(), "the link");
        let chip = all.iter().find(|e| e.key.as_deref() == Some("issue-link-chip")).expect("the chip is worn once read");
        assert_eq!(chip.label.as_deref(), Some("Open · The cart forgets"));
        // The minute itself, on the watch's own clock (Electron's test moves its clock the same way).
        let mut watch = LinkWatch::<LinkedIssue>::default();
        assert_eq!(watch.show(&[address()], 10_000, |_| false), [address()]);
        watch.finish_read(&address(), Some(issue(IssueLinkState::Open)), 10_000, |_| false);
        assert!(watch.on_focus(40_000).is_empty(), "back after 30 s: no new read");
        assert_eq!(watch.on_focus(71_000), [address()], "back after a minute: read again");
        assert!(!watch.timer_armed());
    }

    // case: wears open, closed and not planned, its standing and title on hover (the colors, shell.css `.lc-prlink[data-issue-state]`)
    #[test]
    fn the_state_word_and_the_chip_take_each_states_ink_and_tint() {
        let l = crate::look::controls::Look::new(true);
        // shell.css: open green-text on green-tint; completed violet-text on violet-tint; not planned text-muted on chip-bg.
        for (state, ink, tint) in [
            (IssueLinkState::Open, "green-text", "green-tint"),
            (IssueLinkState::ClosedCompleted, "violet-text", "violet-tint"),
            (IssueLinkState::ClosedNotPlanned, "text-muted", "chip-bg"),
        ] {
            let link = issue(state);
            let rt = render_tree(move |_| issue_link_chip(&link, &Palette::new(true)));
            let all = rt.elements();
            let chip = all.iter().find(|e| e.key.as_deref() == Some("issue-link-chip")).expect("the chip");
            assert_eq!(chip.fill, l.c(tint), "{ink}: the chip's tint");
            let said = all.iter().find(|e| e.key.as_deref() == Some("issue-link-state")).expect("the state word");
            assert_eq!(said.text_color, Some(l.c(ink)), "{tint}: the word's ink");
        }
    }

    // case: says nothing and wears nothing when gh cannot answer
    #[test]
    fn an_issue_link_says_nothing_and_wears_nothing_when_gh_cannot_answer() {
        use std::sync::atomic::Ordering;
        let gh = Arc::new(IssueGh { asked: Default::default(), answer: None });
        let mut s = conversation_with_the_link(&gh);
        assert!(pump_until(&mut s, |s| gh.asked.load(Ordering::SeqCst) == 1 && s.pr.issue_pending.is_empty()), "gh was asked");
        assert_eq!(s.pr.issue_watch.current(&address()), None);
        assert!(link_chips_for_text(&s, &format!("See {ISSUE_URL} today"), &Palette::new(true)).is_none(), "no chip is worn");
    }

    struct HeldManyLinks {
        released: std::sync::Mutex<bool>,
        gate: std::sync::Condvar,
        calls: AtomicUsize,
    }
    impl locust_core::folder_commit::Network for HeldManyLinks {
        fn run(&self,program:&str,args:&[String],_:&std::path::Path)->Result<String,String>{
            assert_eq!(program,"gh");
            assert_eq!(args.first().map(String::as_str),Some("issue"));
            self.calls.fetch_add(1,Ordering::SeqCst);
            let held=self.released.lock().unwrap();
            let _held=self.gate.wait_while(held,|released| !*released).unwrap();
            Ok(r#"{"state":"OPEN","stateReason":"","title":"A fixture issue"}"#.into())
        }
    }

    #[inline(never)]
    fn many_link_window(gh:Arc<HeldManyLinks>) -> Box<Runtime<State>> {
        let mut s=State::default();
        crate::scenes::reply_code_scene(&mut s);
        s.pr.commits=Arc::new(FolderCommits::new(Box::new(NoGh)));
        s.pr.link_reader=Arc::new(PullLinkReader::with_options(gh,Arc::new(||0),0,2));
        let pane=s.ledger.as_mut().unwrap();
        pane.items.push(ledger::Item::User((1..=12).map(|n|format!("https://github.com/acme/app/issues/{n}")).collect::<Vec<_>>().join(" ")));
        let mut rt=Box::new(Runtime::new(s,crate::view,(1200.0,900.0),Env::new(true,1.0)));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn job254_c705_link_heavy_conversation_does_not_start_one_worker_per_address() {
        let gh=Arc::new(HeldManyLinks{released:Mutex::new(false),gate:std::sync::Condvar::new(),calls:AtomicUsize::new(0)});
        let mut rt=many_link_window(gh.clone());
        rt.update(|s,tx|{poll(s,tx);});
        // Count actual worker starts, synchronously at dispatch, before the
        // shared gh semaphore can hide how many OS threads were created.
        let starts=rt.state.pr.link_worker_starts;
        // Release before the assertion so a red test doesn't strand workers.
        *gh.released.lock().unwrap()=true; gh.gate.notify_all();
        assert_eq!(starts,locust_core::pull_requests::PULL_LINK_AT_ONCE);
        let deadline=Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx|poll(s,tx));
            if rt.state.pr.issue_pending.is_empty(){break;}
            assert!(Instant::now()<deadline,"queued link did not receive an answer");
            std::thread::yield_now();
        }
        assert_eq!(gh.calls.load(Ordering::SeqCst),12);
        for n in 1..=12 {
            let addr=PullLinkAddress{owner:"acme".into(),repo:"app".into(),number:n};
            assert!(rt.state.pr.issue_watch.current(&addr).is_some(),"issue {n} did not receive its lookup");
        }
    }

    #[test]
    fn job254_c705_navigation_retires_unstarted_links_and_reopening_asks_again() {
        let gh=Arc::new(HeldManyLinks{released:Mutex::new(false),gate:std::sync::Condvar::new(),calls:AtomicUsize::new(0)});
        let mut rt=many_link_window(gh.clone());
        rt.update(|s,tx|{poll(s,tx);});
        rt.update(|s,tx|{
            s.ledger.as_mut().unwrap().items.clear();
            poll(s,tx);
        });
        *gh.released.lock().unwrap()=true;gh.gate.notify_all();
        let deadline=Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx|poll(s,tx));
            if rt.state.pr.issue_pending.is_empty(){break;}
            assert!(Instant::now()<deadline,"the held reads did not finish");
            std::thread::yield_now();
        }
        assert_eq!(gh.calls.load(Ordering::SeqCst),2,"nothing not yet started should run after leaving");
        rt.update(|s,tx|{
            s.ledger.as_mut().unwrap().items.push(ledger::Item::User("https://github.com/acme/app/issues/12".into()));
            poll(s,tx);
        });
        let addr=PullLinkAddress{owner:"acme".into(),repo:"app".into(),number:12};
        let deadline=Instant::now()+Duration::from_secs(30);
        while rt.state.pr.issue_watch.current(&addr).is_none(){
            assert!(Instant::now()<deadline,"a cancelled queued link was never read again");
            rt.update_if(|s,tx|poll(s,tx));
            std::thread::yield_now();
        }
        assert_eq!(gh.calls.load(Ordering::SeqCst),3);
    }

    #[test]
    fn job254_c705_refused_worker_creation_finishes_each_link_without_a_badge() {
        let gh=Arc::new(HeldManyLinks{released:Mutex::new(true),gate:std::sync::Condvar::new(),calls:AtomicUsize::new(0)});
        let mut rt=many_link_window(gh.clone());
        rt.update(|s,tx|{s.pr.link_worker_refused_for_test=true;poll(s,tx);});
        let deadline=Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx|poll(s,tx));
            if rt.state.pr.issue_pending.is_empty(){break;}
            assert!(Instant::now()<deadline,"a refused worker left a link held forever");
            std::thread::yield_now();
        }
        assert_eq!(rt.state.pr.link_worker_starts,12);
        assert_eq!(rt.state.pr.link_active,0);
        assert!(rt.state.pr.link_queued.is_empty());
        assert_eq!(gh.calls.load(Ordering::SeqCst),0);
        for n in 1..=12 {
            let addr=PullLinkAddress{owner:"acme".into(),repo:"app".into(),number:n};
            assert!(rt.state.pr.issue_watch.current(&addr).is_none());
        }
    }

    const PR_URL:&str="https://github.com/acme/app/pull/42";
    const TWO_LINKS:&str="[PR](https://github.com/acme/app/pull/42) then [issue](https://github.com/acme/app/issues/3)";

    #[inline(never)]
    fn held_link_state() -> State {
        let mut s=State::default();
        s.demo=true;s.browser.initialized=true;
        let pull=PullLinkAddress{owner:"acme".into(),repo:"app".into(),number:42};
        s.pr.link_watch.show(&[pull.clone()],10_000,|_|false);
        s.pr.link_watch.finish_read(&pull,Some(LinkedPullRequest{
            state:PullRequestState::Open,checks:PullLinkChecks::Passing,passed:3,failed:0,running:0,total:3
        }),10_000,|_|false);
        let addr=address();
        s.pr.issue_watch.show(&[addr.clone()],10_000,|_|false);
        s.pr.issue_watch.finish_read(&addr,Some(LinkedIssue{state:IssueLinkState::ClosedNotPlanned,
            title:"A made-up very long tracker title. ".repeat(24)
        }),10_000,|_|false);
        assert!(s.pr.link_watch.current(&pull).is_some(),"the held PR receipt is read");
        assert!(s.pr.issue_watch.current(&addr).is_some(),"the held issue receipt is read");
        s
    }

    #[inline(never)]
    fn mounted_own_links(width:f32,dark:bool) -> Box<Runtime<State>> {
        let mut s=held_link_state();
        s.draft.text=TWO_LINKS.into();
        let mut rt=Box::new(Runtime::with_text(s,|s,cx|{
            crate::messages::message_column(&[ledger::Item::User(s.draft.text.clone())],"Wren",&Palette::new(cx.system_dark()),s)
        },(width,440.0),Env::new(dark,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
        rt.set_tab_visits_controls(true);rt.window_focus(true);
        rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        rt
    }

    fn own_item(rt:&Runtime<State>,key:&str)->rune::ElementInfo {
        rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}: {:?}",rt.elements().iter().filter_map(|e| e.key.as_deref()).collect::<Vec<_>>()))
    }

    // ThreadItems.tsx:202–248, shell.css:16413–16485. Actual own turn
    // bubble: both links wear only their own state, no extra row or
    // long title in the paragraph, and the next words follow the badge.
    #[test]
    fn job230_two_own_links_wear_inline_statuses_and_wrap_inside_the_bubble() {
        let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
        for dark in [true,false] {
            let l=crate::look::controls::Look::new(dark);
            let mut rt=mounted_own_links(800.0,dark);
            let first=own_item(&rt,PR_URL);let pull=own_item(&rt,"pr-link-chip");
            let next=own_item(&rt,ISSUE_URL);let issue=own_item(&rt,"issue-link-chip");
            assert_eq!(pull.role,"status");assert_eq!(issue.role,"status");
            assert!(!pull.focusable&&!issue.focusable,"only the real links have a keyboard seat");
            assert_eq!(pull.text.as_deref(),Some("Open"));assert_eq!(issue.text.as_deref(),Some("Not planned"));
            assert_eq!(pull.fill,l.c("green-tint"));assert_eq!(pull.text_color,Some(l.c("green-text")));
            assert_eq!(issue.fill,l.c("chip-bg"));assert_eq!(issue.text_color,Some(l.c("text-muted")));
            assert_eq!(pull.help.as_deref(),Some("Open · 3 of 3 checks passed"));
            let long_title=format!("Closed as not planned · {}","A made-up very long tracker title. ".repeat(24));
            assert_eq!(issue.help.as_deref(),Some(long_title.as_str()));
            assert_eq!(issue.label,issue.help);
            assert!(first.rect[0]+first.rect[2]<=pull.rect[0]+0.5&&pull.rect[0]+pull.rect[2]<=next.rect[0]+0.5
                &&next.rect[0]+next.rect[2]<=issue.rect[0]+0.5,"both badges sit after the right link on the same line");
            assert!((pull.rect[1]-issue.rect[1]).abs()<1.1);
            let bubble=rt.elements().into_iter().find(|e|e.key.as_deref().is_some_and(|k|k.ends_with("-person-bubble"))).unwrap();
            assert!(pull.path.starts_with(&bubble.path)&&issue.path.starts_with(&bubble.path),"not a detached row");
            assert!(rt.elements().iter().all(|e|!e.text.as_deref().is_some_and(|t|t.contains("app#42:")||t.contains("app#3:")||t.contains("very long tracker title"))));
            let tree=rt.accessibility_tree();
            assert!(tree.nodes.iter().any(|(_,n)|n.author_id()==Some("issue-link-chip")&&n.role()==rune::accesskit::Role::Status&&n.label()==Some(long_title.as_str())));
            let size=type_::prose(&rt.state.settings_panel.settings.reply_size).size*0.82;
            assert!((pull.rect[3]-size*1.6).abs()<=0.6);
            // Exact trailing dot colour and size in the actual paint, not
            // an icon before the word and not an issue's invented check.
            let dot=l.c("green").premul(1.0);
            let inside=|r:[f32;4],b:[f32;4]|r[0]>=b[0]-0.5&&r[1]>=b[1]-0.5&&r[0]+r[2]<=b[0]+b[2]+0.5&&r[1]+r[3]<=b[1]+b[3]+0.5;
            let mark=rt.instances.iter().find(|i|inside(i.rect,pull.rect)&&i.fill.iter().zip(dot).all(|(a,b)|(a-b).abs()<0.002)
                &&(i.rect[2]-size*0.45).abs()<0.6).expect("a real checks dot");
            assert!(mark.rect[0]>pull.rect[0]+pull.rect[2]/2.0);
            assert!(!rt.instances.iter().any(|i|inside(i.rect,issue.rect)&&i.fill.iter().zip(dot).all(|(a,b)|(a-b).abs()<0.002)
                &&(i.rect[2]-size*0.45).abs()<0.6),"issues wear no checks dot");
            rt.set_viewport((320.0,440.0),1.0);rt.settle_all();rt.frame(0.016);rt.settle_all();rt.frame(0.016);
            let pull=own_item(&rt,"pr-link-chip");let issue=own_item(&rt,"issue-link-chip");
            let bubble=rt.elements().into_iter().find(|e|e.key.as_deref().is_some_and(|k|k.ends_with("-person-bubble"))).unwrap();
            assert!(inside(pull.rect,bubble.rect)&&inside(issue.rect,bubble.rect),"atomic badges stay in a narrow wrapped person's bubble");
            assert!(issue.rect[1]>pull.rect[1],"the real second badge moves to another line");
        }
    }

    #[test]
    fn job230_inline_status_never_takes_the_link_or_the_authored_selection() {
        let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
        let mut rt=mounted_own_links(800.0,true);
        let issue=own_item(&rt,"issue-link-chip");
        let (x,y)=(issue.rect[0]+1.0,issue.rect[1]+issue.rect[3]/2.0);
        rt.pointer_move(x,y);rt.frame(0.0);rt.frame(1.0);
        assert_eq!(rt.help_tooltip().map(|(words,_)|words),issue.help.as_deref());
        // ElementInfo and the tooltip share their hit-box projection; a
        // regression reducing both to glyphs could still satisfy a hover
        // derived from ElementInfo. Use the independently painted PR
        // plate (green tint, full rounded height), including its padding.
        let pull=own_item(&rt,"pr-link-chip");
        let tint=crate::look::controls::Look::new(true).c("green-tint").premul(1.0);
        let em=type_::prose(&rt.state.settings_panel.settings.reply_size).size*0.82;
        let plate=rt.instances.iter().find(|i|i.fill.iter().zip(tint).all(|(a,b)|(a-b).abs()<0.002)
            &&(i.rect[3]-em*1.6).abs()<=0.6 && i.rect[2]>em*2.0).expect("the independently painted PR plate").rect;
        // A point just inside each side is outside the word glyphs, even
        // where the right side holds the checks dot. The middle stays
        // hoverable too. Re-enter from outside, so stale help can't pass.
        for px in [plate[0]+1.0,plate[0]+plate[2]*0.5,plate[0]+plate[2]-1.0] {
            rt.pointer_leave();rt.frame(0.0);rt.frame(1.0);
            rt.pointer_move(px,plate[1]+plate[3]*0.5);rt.frame(0.0);rt.frame(1.0);
            assert_eq!(rt.help_tooltip().map(|(words,_)|words),pull.help.as_deref(),"the painted plate owns its whole hover area at {px}; plate {plate:?}");
        }
        rt.pointer_move(x,y);rt.frame(0.0);rt.frame(1.0);
        assert!(!rt.accessibility_action("issue-link-chip",rune::accesskit::Action::Click,None));
        assert!(!rt.accessibility_action("issue-link-chip",rune::accesskit::Action::Focus,None));
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert!(rt.state.opened_links.is_empty(),"a status never opens anything");
        rt.pointer_leave();
        rt.key(rune::Key::Tab.into());rt.frame(0.016);
        assert!(own_item(&rt,PR_URL).focused);rt.key(rune::Key::Enter.into());rt.frame(0.016);
        rt.key(rune::Key::Tab.into());rt.frame(0.016);
        assert!(own_item(&rt,ISSUE_URL).focused);rt.key(rune::Key::Enter.into());rt.frame(0.016);
        assert_eq!(rt.state.opened_links,[PR_URL,ISSUE_URL]);
        // Select the actual bubble's whole text, and send the ordinary
        // keyboard Copy through the same selection road as a drag.
        let bubble=rt.elements().into_iter().find(|e|e.key.as_deref().is_some_and(|k|k.ends_with("-person-bubble"))).unwrap();
        let clipboard=rune::clipboard::memory();rt.use_clipboard(&clipboard);
        rt.update(|_,tx|tx.select_all_text(bubble.key.unwrap()));
        rt.key(rune::KeyEvent{key:rune::Key::Command('c'),mods:rune::Mods{cmd:true,..Default::default()}});rt.frame(0.016);
        assert_eq!(clipboard.text().as_deref().map(String::as_str),Some(TWO_LINKS),"the original Markdown, never the derived host/state");
        // A repeated address is two occurrences, not a set or a detached
        // one-per-address list. Unknown still produces no status.
        rt.update(|s,_|{s.draft.text=format!("{ISSUE_URL} and {ISSUE_URL}");s.pr.link_watch=LinkWatch::default();});
        rt.settle_all();rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        assert!(own_item(&rt,"issue-link-chip").text.as_deref()==Some("Not planned"));
        assert!(own_item(&rt,"issue-link-chip-1").text.as_deref()==Some("Not planned"));
        rt.update(|s,_|s.pr.issue_watch=LinkWatch::default());
        rt.settle_all();rt.frame(0.016);
        assert!(rt.elements().iter().all(|e|!e.key.as_deref().is_some_and(|k|k.starts_with("issue-link-chip"))),"unknown is not a made-up state");
    }


    // ThreadItems.tsx:187–192 and 307–328: agent replies use the
    // same OutboundLink standing within the formatted Markdown paragraph.
    #[test]
    fn job230_a_formatted_assistant_reply_wears_both_standings_inside_its_words() {
        let mut s=held_link_state();
        s.draft.text=format!("**Before** {TWO_LINKS} *after*");
        let mut rt=Box::new(Runtime::with_text(s,|s,cx|{
            crate::messages::message_column(&[ledger::Item::Assistant{
                item_id:"reply-fixture".into(),text:s.draft.text.clone(),r#final:true
            }],"Wren",&Palette::new(cx.system_dark()),s)
        },(800.0,440.0),Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
        rt.set_tab_visits_controls(true);rt.window_focus(true);
        rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        let a=own_item(&rt,PR_URL);let b=own_item(&rt,ISSUE_URL);
        let pr=own_item(&rt,"link-status-0");let issue=own_item(&rt,"link-status-1");
        assert!(a.path.split("#link-").next()==pr.path.split("#status-").next());
        assert!(b.path.split("#link-").next()==issue.path.split("#status-").next());
        assert_eq!(pr.text.as_deref(),Some("Open"));assert_eq!(issue.text.as_deref(),Some("Not planned"));
        assert!(a.rect[0]+a.rect[2]<=pr.rect[0]+0.5 && pr.rect[0]+pr.rect[2]<=b.rect[0]+0.5);
        assert!(!pr.focusable&&!issue.focusable);
        assert!(rt.elements().iter().all(|e|!e.key.as_deref().is_some_and(|k|k=="pr-link-chip"||k=="issue-link-chip")),"no detached strip");
        // The original reply link remains actionable, not the nearby standing.
        assert!(!rt.accessibility_action("link-status-0",rune::accesskit::Action::Click,None));
        let (x,y)=(a.rect[0]+a.rect[2]*0.5,a.rect[1]+a.rect[3]*0.5);
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert_eq!(rt.state.opened_links,[PR_URL]);
        // Actual paragraph selection excludes only the generated standing;
        // Markdown's established rendered-word selection (incl. host note)
        // and the separate whole-reply original-source Copy are preserved.
        let paragraph=rt.elements().into_iter().find(|e|e.path==a.path.split("#link-").next().unwrap()).expect("paragraph");
        let clipboard=rune::clipboard::memory();rt.use_clipboard(&clipboard);
        rt.update(|_,tx|tx.select_all_text(paragraph.key.expect("paragraph's own key")));
        rt.key(rune::KeyEvent{key:rune::Key::Command('c'),mods:rune::Mods{cmd:true,..Default::default()}});rt.frame(0.016);
        let copied=clipboard.text().expect("the paragraph copied");
        assert!(copied.contains("Before PR")&&copied.contains("issue")&&copied.ends_with("after"));
        assert!(!copied.contains("Open")&&!copied.contains("Not planned"));
    }

    #[test]
    fn job230_reply_status_cells_measure_their_plates_and_find_marks_the_authored_tail(){
        let mut rt=Runtime::new((),|_,_| {
            let fixture: &'static str="| Standing | Other |\n| --- | --- |\n| [PR](https://github.com/acme/app/pull/42) [tail](https://example.test/) | next |";
            let tail=fixture.find("tail").unwrap();
            let state:rune_kit::markdown::LinkStatus=std::rc::Rc::new(|url,_|{
                (url==PR_URL).then(||("Open".into(),"Open · a title".into(),rune::InlineStatusStyle{
                    margin_before:20.0,padding:20.0,height:16.0,rise:0.0,
                    bg:Color::BLACK,fg:Color::WHITE,dot:Some((6.0,5.0,Color::WHITE))
                }))
            });
            rune_kit::Markdown::new(fixture)
                .on_link(|_: &mut (),_|{}).link_status(state)
                .highlights([tail..tail+4]).render(&rune_kit::MarkdownStyle::neutral(true).table_unwrapped())
        },(800.0,340.0),Env::new(true,1.0));
        rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        let nodes=rt.elements();
        let standing=nodes.iter().find(|e|e.key.as_deref()==Some("link-status-0")).expect("table standing");
        let link=nodes.iter().find(|e|e.key.as_deref()==Some("https://example.test/")).expect("the authored tail");
        let mark=nodes.iter().find(|e|e.role=="mark").expect("the Find mark");
        let cell=nodes.iter().find(|e|e.role=="cell"&&standing.path.starts_with(&e.path)).expect("the standing's cell");
        assert!(standing.rect[0]+standing.rect[2]<=cell.rect[0]+cell.rect[2]+0.5);
        assert!(link.rect[0]+link.rect[2]<=cell.rect[0]+cell.rect[2]+0.5);
        assert!(standing.visible[2]>=standing.rect[2]-0.5&&link.visible[2]>=link.rect[2]-0.5,"the real measured cell cannot clip its standing or tail");
        assert!((mark.rect[0]-link.rect[0]).abs()<1.5&&(mark.rect[2]-link.rect[2]).abs()<2.0,"Find marks the original tail, not its standing or earlier words");
    }

    // Same actual Rune primitive in the native test binary, which can
    // exercise the library even when its standalone optional Cargo graph
    // is unavailable. No app-specific source-copy handler is installed.
    #[test]
    fn job230_inline_status_primitive_excludes_derived_words_and_rebreaks_its_geometry(){
        let mut rt=Runtime::new(4.0f32,|margin,_|text("leftOpen right")
            .key("sentence").w_full().wrap_anywhere().selectable(true)
            .link(rune::Link::new(9..14,"after"))
            .inline_status(4..8,"standing","Open · a title",rune::InlineStatusStyle{
                margin_before:*margin,padding:5.0,height:16.0,rise:0.0,bg:Color::BLACK,fg:Color::WHITE,dot:None,
            }),(250.0,90.0),Env::new(true,1.0));
        rt.set_tab_visits_controls(true);rt.window_focus(true);
        rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        let x=|rt:&Runtime<f32>|rt.elements().into_iter().find(|e|e.key.as_deref()==Some("after")).unwrap().rect[0];
        let before=x(&rt);
        rt.update(|margin,_|*margin=20.0);rt.settle_all();rt.frame(0.016);
        assert!((x(&rt)-before-16.0).abs()<0.6,"following text moves with changed inline reservation");
        assert!(!rt.accessibility_action("standing",rune::accesskit::Action::Focus,None));
        assert!(!rt.accessibility_action("standing",rune::accesskit::Action::Click,None));
        let clipboard=rune::clipboard::memory();rt.use_clipboard(&clipboard);
        rt.update(|_,tx|tx.select_all_text("sentence"));
        rt.key(rune::KeyEvent{key:rune::Key::Command('c'),mods:rune::Mods{cmd:true,..Default::default()}});rt.frame(0.016);
        assert_eq!(clipboard.text().as_deref().map(String::as_str),Some("left right"));
    }

}

#[cfg(test)]
#[path = "link_search_tests.rs"]
mod link_search_tests;
