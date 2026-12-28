//! Browser state and address rules. No AppKit, user profile or implicit store access.
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use url::Url;

pub const TEMPORARY_SIGN_INS: &str = "On this macOS, teammate sign-ins last until Locust quits.";
pub type Shared = Arc<Mutex<Host>>;
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Profile(pub Option<String>);
impl Profile {
    pub fn owns(&self, other: &Self) -> bool {
        self == other
    }
}
#[derive(Clone, Debug)]
pub enum Command {
    Load(String),
    Back,
    Forward,
    Reload,
    Stop,
    /// Point at a part of the page the person chooses (browser_point): the host runs Locust's own probe and picker,
    /// photographs the part where `browser_point::picture_rect` allows, and answers once.
    Point {
        reply: std::sync::mpsc::SyncSender<crate::browser_point::PointAnswer>,
    },
    /// Let go of a pick still waiting on the person; its Point answers Nothing.
    CancelPoint,
    Evaluate {
        script: String,
        expected_url: String,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        reply: std::sync::mpsc::SyncSender<Result<Value, String>>,
    },
}
pub struct Tab {
    pub id: u64,
    pub profile: Profile,
    /// The separately issued local-page capability, owned only by this mounted tab.
    page: Option<crate::page_preview::MountedPage>,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub origins: HashSet<String>,
    pub tool_origins: HashSet<String>,
    pub tool_control: bool,
    pub console: VecDeque<Value>,
    pub network: VecDeque<Value>,
    pub commands: VecDeque<Command>,
    /// Why the page this tab was asked for cannot be shown. `Host::error` also holds smaller troubles of a page that runs.
    pub failed: Option<String>,
    /// Whether the part of the page under the pointer can still scroll up, and down (browser_wheel.js; `page_wheel`).
    pub room: [bool; 2],
    /// Part of the page is seen in a still picture (`page_still`), so the window is told when it scrolls.
    pub watched: bool,
    /// It has scrolled since that was last looked at.
    pub scrolled: bool,
    /// The files a page in its turn's card has asked for, each as it was when it last did.
    pub read: std::collections::HashMap<String, Option<crate::page_preview::Stamp>>,
    /// WebKit's process for the page ended while it was hidden: there is nothing left to come back to.
    pub lost: bool,
    /// It ended in sight, and the page was loaded once more for it.
    pub reloaded: bool,
}
/// A page that asks for more files than this is not followed: it counts as changed.
const MOST_READ: usize = 256;
/// Where one of several pages shown at once sits in the window, and what part of the window it may be seen through.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub rect: [f32; 4],
    pub through: [f32; 4],
    pub round: Round,
}
/// Which of a page's corners its card rounds: a web view lies over the card, so the card's own clip does not reach it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Round {
    pub radius: f32,
    pub top: bool,
    pub bottom: bool,
}
/// A rect the app laid out, in the window's own points: Cmd and + makes everything the app lays out this much larger.
pub fn in_window(rect: [f32; 4], zoom: f32) -> [f32; 4] {
    if zoom == 1. { rect } else { rect.map(|v| v * zoom) }
}
impl Place {
    /// The same place in the window's own points.
    pub fn in_window(self, zoom: f32) -> Self {
        Self { rect: in_window(self.rect, zoom), through: in_window(self.through, zoom), round: Round { radius: self.round.radius * zoom, ..self.round } }
    }
    /// The part of the window the page shows in, and the whole page measured from that part's top left. None when
    /// nothing of it shows.
    pub fn cut(&self) -> Option<([f32; 4], [f32; 4])> {
        let ([x, y, w, h], [tx, ty, tw, th]) = (self.rect, self.through);
        let (left, top) = (x.max(tx), y.max(ty));
        let (wide, tall) = ((x + w).min(tx + tw) - left, (y + h).min(ty + th) - top);
        (wide >= 1. && tall >= 1.).then_some(([left, top, wide, tall], [x - left, y - top, w, h]))
    }
    /// The corners to round of the part that shows: an edge the scroll cuts is straight.
    pub fn corners(&self) -> Round {
        let ([_, y, _, h], [_, ty, _, th]) = (self.rect, self.through);
        let Round { radius, top, bottom } = self.round;
        Round { radius, top: top && y >= ty, bottom: bottom && y + h <= ty + th }
    }
}
/// One teammate tool while the browser host is answering it (browser-host.ts:789–805).
pub struct Activity {
    pub teammate: String,
    pub action: &'static str,
    pub detail: Option<String>,
}

pub struct Host {
    pub tabs: Vec<Tab>,
    pub activities: std::collections::BTreeMap<u64, Activity>,
    pub activity_revision: u64,
    pub wake_first_tab: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    pub active: Option<u64>,
    pub next: u64,
    pub open: bool,
    pub rect: [f32; 4],
    /// Each tab's own place, where several show at once (the pages in a conversation's turns). None: the active tab, in
    /// `rect`.
    pub places: Option<std::collections::HashMap<u64, Place>>,
    /// How much larger than it was laid out the window shows its contents. `rect` and `places` are as laid out; whoever
    /// puts a web view in the window multiplies them, once.
    pub zoom: f32,
    pub error: Option<String>,
    pub workspace: Option<PathBuf>,
    pub data_root: Option<PathBuf>,
    pub profiles: Vec<(String, String)>,
    pub temporary: bool,
    pub refusal: Option<String>,
    pub namespace: String,
    pub occluded: bool,
    pub forgotten: Vec<Profile>,
    pub clearing: HashSet<Profile>,
}
impl Default for Host {
    fn default() -> Self {
        Self {
            tabs: vec![],
            activities: Default::default(),
            activity_revision: 0,
            wake_first_tab: None,
            active: None,
            next: 0,
            open: false,
            rect: [0.; 4],
            places: None,
            zoom: 1.,
            error: None,
            workspace: None,
            data_root: None,
            profiles: vec![],
            temporary: false,
            refusal: None,
            namespace: String::new(),
            occluded: false,
            forgotten: vec![],
            clearing: HashSet::new(),
        }
    }
}
impl Host {
    /// Invalidate the chrome at both ends, using the existing browser host wake.
    pub fn begin_activity(&mut self, activity: Activity) -> u64 {
        self.open = true;
        self.activity_revision += 1;
        let ticket = self.activity_revision;
        self.activities.insert(ticket, activity);
        if let Some(wake) = &self.wake_first_tab { wake(); }
        ticket
    }

    /// Something a person should read about a page, said at once though the window is resting.
    pub fn say(&mut self, why: String) {
        self.error = Some(why);
        if let Some(wake) = &self.wake_first_tab { wake(); }
    }

    /// The page in tab `id` cannot be shown. A tab already closed has nothing to say about the one after it.
    pub fn cannot_show(&mut self, id: u64, why: &str) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return };
        tab.failed = Some(why.to_owned());
        self.say(why.to_owned());
    }

    /// The page in tab `id` scrolled. Said once until it is looked at, so a page cannot keep the window awake with it.
    pub fn page_scrolled(&mut self, id: u64) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id && t.watched && !t.scrolled) else { return };
        tab.scrolled = true;
        if let Some(wake) = &self.wake_first_tab { wake(); }
    }

    /// The page in tab `id` is about to read `address`. Asked before the file is, so that no change slips in between.
    pub fn page_reads(&mut self, id: u64, mount: &str, address: &str) {
        if self.places.is_none() || self.refusal.is_some() || !self.mount_matches(id, Some(mount)) { return; }
        let file = address.split(['?', '#']).next().unwrap_or(address);
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) && tab.read.len() <= MOST_READ
            && let Some(page) = &tab.page && page.owns(file)
        {
            tab.read.insert(file.to_owned(), page.stamp(file));
        }
    }

    /// WebKit's process for the page in tab `id` ended. Says whether to load the page again where it stands: once, as
    /// WebKit does by itself. A hidden page is not worth that; it starts again when it is back in sight.
    pub fn page_ended(&mut self, id: u64) -> bool {
        let hidden = self.places.as_ref().is_some_and(|places| !places.contains_key(&id));
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return false };
        if !hidden { return !std::mem::replace(&mut tab.reloaded, true); }
        tab.lost = true;
        if let Some(wake) = &self.wake_first_tab { wake(); }
        false
    }

    /// Whether any file the page in tab `id` was made from is no longer as it was read.
    pub fn page_changed(&self, id: u64) -> bool {
        self.tabs.iter().find(|t| t.id == id).is_some_and(|tab| {
            tab.read.len() > MOST_READ || tab.read.iter().any(|(file, stamp)| tab.page.as_ref().and_then(|page| page.stamp(file)) != *stamp)
        })
    }

    pub fn end_activity(&mut self, ticket: u64) {
        if self.activities.remove(&ticket).is_some() {
            self.activity_revision += 1;
            if let Some(wake) = &self.wake_first_tab { wake(); }
        }
    }

    pub fn add(&mut self, profile: Profile) -> Result<u64, String> {
        if let Some(refusal) = &self.refusal {
            return Err(refusal.clone());
        }
        if self.clearing.contains(&profile) {
            return Err(
                "Browser sign-ins are being cleared. Try again when clearing has finished.".into(),
            );
        }
        if profile
            .0
            .as_ref()
            .is_some_and(|id| !self.profiles.iter().any(|(p, _)| p == id))
        {
            return Err("That teammate does not have its own browser sign-ins any more, so no tab was opened.".into());
        }
        if self.tabs.len() >= 32 {
            return Err("Close a browser tab before opening another.".into());
        }
        self.next += 1;
        self.tabs.push(Tab {
            id: self.next,
            profile,
            page: None,
            url: String::new(),
            title: "New tab".into(),
            loading: false,
            back: false,
            forward: false,
            origins: HashSet::new(),
            tool_origins: HashSet::new(),
            tool_control: false,
            console: VecDeque::new(),
            network: VecDeque::new(),
            commands: VecDeque::new(),
            failed: None,
            room: [false; 2],
            watched: false,
            scrolled: false,
            read: Default::default(),
            lost: false,
            reloaded: false,
        });
        self.active = Some(self.next);
        self.open = true;
        if self.tabs.len() == 1 && let Some(wake) = &self.wake_first_tab { wake(); }
        Ok(self.next)
    }
    pub fn forget(&mut self, profile: Profile) {
        let ids = self
            .tabs
            .iter()
            .filter(|t| t.profile == profile)
            .map(|t| t.id)
            .collect::<Vec<_>>();
        for id in ids {
            self.close(id);
        }
        self.clearing.insert(profile.clone());
        self.forgotten.push(profile);
    }
    /// Retire only local pages in the comparison copies about to be
    /// removed. Other local pages and ordinary browser tabs stay open.
    pub fn close_pages_in_roots(&mut self, copies: &[PathBuf]) -> Vec<u64> {
        let ids: Vec<_> = self.tabs.iter_mut().filter_map(|tab| {
            tab.page.as_mut().is_some_and(|page| page.revoke_in_roots(copies)).then_some(tab.id)
        }).collect();
        for id in &ids { self.close(*id); }
        ids
    }
    pub fn close(&mut self, id: u64) {
        let index = self.tabs.iter().position(|t| t.id == id);
        self.tabs.retain(|t| t.id != id);
        if let Some(places) = &mut self.places {
            places.remove(&id);
        }
        if self.active == Some(id) {
            self.active = index
                .and_then(|i| self.tabs.get(i.min(self.tabs.len().saturating_sub(1))))
                .map(|t| t.id);
        }
    }
/// Runs the web page at `path` in tab `id` at its own `locust-page` address, served from its folder only while
    /// `folder` holds it (page_preview), as the person asked. `navigate` takes what a person types, which never names
    /// that scheme; a page Locust itself opens comes here.
    pub fn open_page(&mut self, id: u64, path: &Path, folder: &Path) -> Result<(), String> {
        if let Some(refusal) = &self.refusal {
            return Err(refusal.clone());
        }
        let index = self.tabs.iter().position(|t| t.id == id).ok_or("That browser tab is no longer open.")?;
        let page = self.mount_page(path, folder)?;
        let address = page.address().to_owned();
        let tab = &mut self.tabs[index];
        tab.page = Some(page);
        tab.read.clear();
        tab.origins.insert("file://workspace".into());
        tab.tool_control = false;
        tab.commands.push_back(Command::Load(address));
        Ok(())
    }

    fn mount_page(&self, path: &Path, folder: &Path) -> Result<crate::page_preview::MountedPage, String> {
        let page = crate::page_preview::MountedPage::open(path, folder)?;
        // The caller supplies the checked project/copy or single reply folder.
        // That never authorizes the rest of Locust's own private data directory.
        let data = self.data_root.as_deref().or_else(|| (!self.namespace.is_empty()).then_some(Path::new(&self.namespace)));
        if let Some(data) = data {
            let from_data = path.starts_with(data) || folder.starts_with(data);
            let data = data.canonicalize().map_err(|_| "Locust's own data folder could not be checked.")?;
            if from_data || page.root().starts_with(&data) {
                let reply_pages = data.join(crate::reply_page::REPLY_PAGES_FOLDER);
                let env_val = std::env::var(crate::compare_copies::COMPARE_ROOT_ENV).ok();
                let copies = crate::compare_copies::compare_root_from(&data, env_val.as_deref());
                // A parent directory of every saved reply or comparison is not itself a page's folder.
                if !(page.root() != reply_pages && page.root().starts_with(&reply_pages)
                    || page.root() != copies && page.root().starts_with(&copies))
                {
                    return Err("Locust's own files are not served to a page.".into());
                }
            }
        }
        Ok(page)
    }

    /// Called with the id of the WebKit view issuing the scheme request (or asking to save).
    /// The URL is deliberately not enough to select the authority.
    pub fn read_preview(&self, id: u64, mount: &str, address: &str) -> crate::page_preview::Response {
        if self.refusal.is_some() || !self.mount_matches(id, Some(mount)) { return crate::page_preview::gone(); }
        self.tabs.iter().find(|t| t.id == id).and_then(|t| t.page.as_ref())
            .map_or_else(crate::page_preview::gone, |page| page.read(address))
    }

    /// The initial address is the immutable mount identity passed to the WebKit
    /// delegate. A new page in the same tab must get a new delegate and view.
    pub fn preview_mount(&self, id: u64) -> Option<&str> {
        self.tabs.iter().find(|t| t.id == id)?.page.as_ref().map(|p| p.address())
    }
    pub fn mount_matches(&self, id: u64, mount: Option<&str>) -> bool {
        self.tabs.iter().find(|t| t.id == id)
            .is_some_and(|t| t.page.as_ref().map(|p| p.address()) == mount)
    }
    /// Queued commands from before another mount cannot open a document in its view.
    pub fn load_matches(&self, id: u64, address: &str) -> bool {
        self.tabs.iter().find(|t| t.id == id).is_some_and(|t| {
            if let Some(page) = &t.page { page.owns(address) }
            else { !is_preview_address(address) }
        })
    }
    /// A redirect/response is checked too, not only the action that began
    /// navigation. It must not show a different origin in a preview view.
    pub fn preview_response_allowed(&self, id: u64, mount: Option<&str>, address: &str) -> bool {
        self.mount_matches(id, mount) && self.load_matches(id, address)
    }
    /// Unexpected committed location in a preview: revoke that mount, never a
    /// replacement mount. Native immediately hides the now unauthorized view.
    pub fn observed_page_url(&mut self, id: u64, mount: Option<&str>, address: &str) -> bool {
        if !self.mount_matches(id, mount) { return false; }
        if mount.is_none() && is_preview_address(address) {
            self.cannot_show(id, crate::page_preview::rules::STAYED);
            return false;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return false; };
        if let Some(page) = &tab.page && !page.owns(address) {
            tab.page = None;
            tab.read.clear();
            self.cannot_show(id, crate::page_preview::rules::STAYED);
            false
        } else { true }
    }

    /// The engine's tool is scoped to the run's folder, not the selected window or tab's old authority.
    pub(crate) fn preview_belongs_to(&self, id: u64, address: &str, folder: &Path) -> bool {
        self.tabs.iter().find(|t| t.id == id).and_then(|t| t.page.as_ref())
            .is_some_and(|page| page.belongs_to(address, folder))
    }

    #[cfg(test)]
    pub(crate) fn preview_stamp(&self, id: u64, address: &str) -> Option<crate::page_preview::Stamp> {
        self.tabs.iter().find(|t| t.id == id)?.page.as_ref()?.stamp(address)
    }
    pub fn navigate(&mut self, id: u64, raw: &str, person: bool) -> Result<(), String> {
        let workspace = self.workspace.clone();
        self.navigate_in(id, raw, person, workspace.as_deref())
    }

    /// Only the registered turn's tool road calls this, with the folder
    /// fixed by its admission, not by tool arguments or the visible window.
    #[cfg(any(unix,test))]
    pub(crate) fn navigate_for_run(&mut self, id: u64, raw: &str, folder: &Path) -> Result<(), String> {
        self.navigate_in(id, raw, false, Some(folder))
    }

    fn navigate_in(&mut self, id: u64, raw: &str, person: bool, workspace: Option<&Path>) -> Result<(), String> {
        if let Some(refusal) = &self.refusal {
            return Err(refusal.clone());
        }
        let index = self.tabs.iter().position(|t| t.id == id).ok_or("That browser tab is no longer open.")?;
        let resolved = resolve(raw, workspace)?;
        let page = if resolved.scheme() == "file" {
            Some(self.mount_page(
                &resolved.to_file_path().map_err(|_| "Not an address.")?,
                workspace.ok_or("No conversation folder.")?,
            )?)
        } else { None };
        let address = if let Some(page) = &page {
            // The mount owns the path and origin; retain only the requested page's location within it.
            let mut mounted = Url::parse(page.address()).map_err(|_| "Not an address.")?;
            mounted.set_query(resolved.query());
            mounted.set_fragment(resolved.fragment());
            mounted.to_string()
        } else {
            resolved.to_string()
        };
        let tab = &mut self.tabs[index];
        tab.page = page;
        tab.read.clear();
        if person {
            tab.origins.insert(origin(&resolved));
            tab.tool_control = false;
        } else {
            tab.tool_control = true;
            tab.tool_origins.insert(origin(&resolved));
        }
        tab.commands.push_back(Command::Load(address));
        Ok(())
    }
    pub fn scoped(&self, id: u64, profile: &Profile) -> Result<&Tab, String> {
        let tab = self
            .tabs
            .iter()
            .find(|t| t.id == id)
            .ok_or("That browser tab is no longer open.")?;
        if !profile.owns(&tab.profile) {
            return Err(format!(
                "Tab \"tab_{id}\" is signed in as someone else, so it is not yours to use. Open a tab of your own with browser_tabs."
            ));
        }
        Ok(tab)
    }
    pub fn state(&self, profile: &Profile) -> Value {
        json!(self.tabs.iter().filter(|t|profile.owns(&t.profile)).map(|t|json!({"id":format!("tab_{}",t.id),"title":t.title,"url":t.url,"loading":t.loading,"canGoBack":t.back,"canGoForward":t.forward})).collect::<Vec<_>>())
    }
}
pub fn bounded_log(entries: &mut VecDeque<Value>, entry: Value) {
    entries.push_back(entry);
    while entries.len() > 100 {
        entries.pop_front();
    }
}
pub fn origin(u: &Url) -> String {
    if u.scheme() == "file" || u.scheme() == "locust-page" {
        "file://workspace".into()
    } else {
        u.origin().ascii_serialization().to_lowercase()
    }
}
pub fn loopback(u: &Url) -> bool {
    u.host_str().is_some_and(|s| {
        s == "localhost" || s.ends_with(".localhost") || s == "127.0.0.1" || s == "[::1]"
    })
}
fn real_with_suffix(path: &Path) -> Result<PathBuf, String> {
    let mut base = path.to_path_buf();
    let mut rest = vec![];
    while !base.exists() {
        rest.push(base.file_name().ok_or("Not an address.")?.to_owned());
        if !base.pop() {
            return Err("Not an address.".into());
        }
    }
    let mut real = base.canonicalize().map_err(|e| e.to_string())?;
    for part in rest.iter().rev() {
        real.push(part);
    }
    // Normalize remaining .. after following the existing prefix.
    let mut out = PathBuf::new();
    for c in real.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    Ok(out)
}
fn is_preview_address(address: &str) -> bool {
    Url::parse(address).is_ok_and(|u| u.scheme() == crate::page_preview::PAGE_SCHEME)
}

/// Whether a page's own navigation goes through the address rules (Electron: will-navigate / will-redirect, main
/// frame only, about:blank let through). A preview tab checks every navigation: it may only show its own pages.
pub fn navigation_is_checked(main_frame: bool, url: &str, preview: bool) -> bool {
    preview || (main_frame && url != "about:blank")
}

pub fn resolve(raw: &str, workspace: Option<&Path>) -> Result<Url, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("Enter a web address or a file inside this conversation folder. The current page stayed open.".into());
    }
    let lower = raw.to_lowercase();
    let local = regex::Regex::new(r"(?i)^(localhost|127\.0\.0\.1|\[::1\])(?::\d+)?(/|$)")
        .map_err(|e| e.to_string())?
        .is_match(raw);
    let hostport = regex::Regex::new(
        r"(?i)^(localhost|127\.0\.0\.1|\[::1\]|[a-z0-9-]+(?:\.[a-z0-9-]+)+):\d+(/|$|[?#])",
    )
    .map_err(|e| e.to_string())?
    .is_match(raw);
    let relative = workspace.is_some()
        && (raw.starts_with("./")
            || raw.starts_with("../")
            || lower
                .split(['?', '#'])
                .next()
                .is_some_and(|p| p.ends_with(".html") || p.ends_with(".htm")));
    let scheme = regex::Regex::new(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")
        .map_err(|e| e.to_string())?
        .is_match(raw)
        && !hostport;
    let candidate = if !scheme && relative {
        let cut = raw.find(['?', '#']).unwrap_or(raw.len());
        let mut u = Url::from_file_path(
            workspace
                .ok_or("No conversation folder.")?
                .join(&raw[..cut]),
        )
        .map_err(|_| "Not an address.")?;
        let tail = &raw[cut..];
        if let Some((_, hash)) = tail.split_once('#') {
            u.set_fragment(Some(hash));
        }
        if let Some(query) = tail.strip_prefix('?') {
            u.set_query(Some(query.split('#').next().unwrap_or_default()));
        }
        u.to_string()
    } else if !scheme {
        format!("{}://{raw}", if local { "http" } else { "https" })
    } else {
        raw.into()
    };
    let mut u = Url::parse(&candidate)
        .map_err(|_| format!("\"{raw}\" is not a valid address. The current page stayed open."))?;
    match u.scheme() {
        "http"|"https"=>Ok(u),
        "file"=>{
            let workspace=workspace.ok_or("Local file URLs require an open conversation folder. The current page stayed open.")?;
            let requested = u.to_file_path().map_err(|_|"Not an address.")?;
            let path = real_with_suffix(&requested)?;
            let root = real_with_suffix(workspace)?;
            if !path.starts_with(&root) {return Err("That file is outside this conversation folder. The current page stayed open.".into());}
            let spelling = requested.strip_prefix(workspace).or_else(|_| requested.strip_prefix(&root))
                .map_err(|_| "That file is outside this conversation folder. The current page stayed open.")?;
            if path != root.join(spelling) {
                return Err("That file is a link. The current page stayed open.".into());
            }
            let query=u.query().map(str::to_owned);let hash=u.fragment().map(str::to_owned);
            u=Url::from_file_path(path).map_err(|_|"Not an address.")?;u.set_query(query.as_deref());u.set_fragment(hash.as_deref());Ok(u)
        },
        blocked if ["javascript","data","vbscript","blob","chrome","chrome-extension","devtools","about","view-source","ws","wss","ftp","mailto","tel","locust-page"].contains(&blocked)=>Err(format!("The {blocked}: scheme is not allowed in the Locust browser. The current page stayed open.")),
        _=>Err("Only http:, https:, and workspace file: addresses can open in the Locust browser. The current page stayed open.".into())
    }
}

#[path = "browser_actions.rs"]
pub mod actions;

pub fn policy_refusal(value: &Value, path: &Path) -> Option<String> {
    let invalid = !value.is_object()
        || (!value["version"].is_null() && value["version"] != 1)
        || [
            "otherApps",
            "phone",
            "chatApps",
            "cloud",
            "terminal",
            "browser",
            "accounts",
        ]
        .iter()
        .any(|k| !value[k].is_null() && !value[k].is_boolean());
    if invalid {
        return Some(format!(
            "Organization policy could not be read ({}). Nothing was started.",
            path.display()
        ));
    }
    if value["browser"] == false {
        Some(format!(
            "The browser panel is off. Set by your organization (browser in {}). Nothing was started.",
            path.display()
        ))
    } else {
        None
    }
}

#[cfg(test)]
#[path = "browser_parity_tests.rs"]
mod parity_tests;
