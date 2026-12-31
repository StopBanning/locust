//! "Find your folders on this computer" (App.tsx, the `restoreFolders` card): after a backup from another computer is
//! restored, and when the person goes to choose a folder, the folders the conversations were in that are not on this
//! computer are listed with the one found for each. Nothing moves until Apply folders.

use super::*;
use locust_core::restored_folders::{self, FolderMove, RestoredFolderMatch};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(super) const TITLE: &str = "Find your folders on this computer";
pub(super) const LATER_NOTE: &str = "Unmatched folders can be found later from the folder button.";
pub(super) const NOT_APPLIED: &str = "The folders could not be applied. Open the list again to try.";
const PICK_TITLE: &str = "Find this folder on this computer";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(super) matches: Vec<RestoredFolderMatch>,
    /// The folder chosen for each row: the one found, until the person turns it off or picks another.
    pub(super) choices: HashMap<String, String>,
    /// What may be applied for each row: the one found and any the person picked (index.ts `restoreOffers`).
    pub(super) offers: HashMap<String, HashSet<String>>,
    pub(super) message: String,
    /// The home folder the scan looked under, which no row may be moved to (index.ts `folderCaution`).
    pub(super) home: Option<String>,
    plan: Option<String>,
    plan_unknown: bool,
    /// The folders were moved, and `message` says what was left as it was: nothing more to apply.
    moved: bool,
}

/// The person's home folder. None in a test, which never scans a real home: the tests give one of their own.
fn home(s:&State) -> Option<PathBuf> {
    #[cfg(test)]
    return s.restore_scan_home.clone();
    #[cfg(not(test))]
    let _=s;
    #[cfg(not(test))]
    locust_core::home_folder::path()
}

#[derive(Clone, PartialEq, Eq)]
struct ScanScope {
    root: PathBuf,
    electron: PathBuf,
    project: Option<String>,
    home: PathBuf,
}
impl ScanScope {
    fn current(s: &State, home: PathBuf) -> Option<Self> {
        let store=s.data.as_ref()?;
        Some(Self {root:store.root().to_owned(),electron:store.electron().to_owned(),project:s.home.folder_path.clone(),home})
    }
}
pub(super) struct Scan {
    scope: ScanScope,
    prior: Finding,
    settings: Option<(Option<String>,u64)>,
    job: rune::Latest<Result<Finding,String>>,
}
fn pending_finding(id: String, moves: Vec<FolderMove>, home: Option<String>) -> Finding {
    let matches: Vec<_> = moves.into_iter().map(|one| RestoredFolderMatch {
        id: one.id, path: one.old_path, candidate: Some(one.path)
    }).collect();
    Finding {
        choices: matches.iter().filter_map(|m| Some((m.id.clone(), m.candidate.clone()?))).collect(),
        offers: matches.iter().map(|m| (m.id.clone(), m.candidate.iter().cloned().collect())).collect(),
        matches, message: restored_folders::WAITING.into(), home, plan: Some(id), plan_unknown: false, moved: false,
    }
}
fn read_finding(store: &crate::store::Store, home: &Path) -> Result<Finding,String> {
    match restored_folders::pending_plan(store) {
        Ok(Some((id, moves))) => return Ok(pending_finding(id, moves, Some(home.to_string_lossy().into_owned()))),
        Err(why) => return Ok(Finding {message: why, plan_unknown: true, ..Default::default()}),
        Ok(None) => {}
    }
    let matches = restored_folders::check_known(store, home)?;
    Ok(Finding {
        choices: matches.iter().filter_map(|m| Some((m.id.clone(), m.candidate.clone()?))).collect(),
        offers: matches.iter().map(|m| (m.id.clone(), m.candidate.iter().cloned().collect())).collect(),
        matches,
        message: String::new(),
        home: Some(home.to_string_lossy().into_owned()),
        plan: None, plan_unknown: false, moved: false,
    })
}
fn ask_scan(s: &mut State, home: &Path, settings: Option<(Option<String>,u64)>) -> bool {
    if s.restore_applying { return true; }
    let (Some(store),Some(scope))=(s.data.clone(),ScanScope::current(s,home.to_owned())) else { return false; };
    if let Some(current)=s.restore_scan.as_mut().filter(|current|current.scope==scope) {
        if settings.is_some() {current.settings=settings;}
        return true;
    }
    let job=s.restore_scan.take().map(|old|old.job).unwrap_or_else(||s.waiting.sibling().own_workers());
    let path=home.to_owned();
    #[cfg(test)]
    let hold=s.restore_scan_hold.take();
    job.request((),move |()| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
            #[cfg(test)]
            if let Some(hold)=hold {hold();}
            read_finding(&store,&path)
        })).unwrap_or_else(|_|Err("The restored folders could not be read.".into()))
    });
    s.restore_scan=Some(Scan {scope,prior:s.restore_folders.clone(),settings,job});
    true
}

/// Startup and the ordinary folder button share this one scoped read.
pub(super) fn show(s: &mut State) -> bool {
    home(s).is_some_and(|home|ask_scan(s,&home,None))
}
#[cfg(test)]
pub(super) fn show_in(s: &mut State, home: &Path) -> bool {
    if s.restore_applying { return !s.restore_folders.matches.is_empty(); }
    let Some(store)=s.data.as_ref() else {return false;};
    if let Ok(finding)=read_finding(store,home) {s.restore_folders=finding;}
    !s.restore_folders.matches.is_empty() || s.restore_folders.plan_unknown
}

/// Native's ordinary chooser has always opened beside its restoration
/// card; the potentially large scan must not delay that system dialog.
pub(super) fn choose_workspace(s: &mut State, tx: &mut Tx) {
    let home=home(s);
    choose_workspace_in(s,tx,home.as_deref());
}
pub(super) fn choose_workspace_in(s: &mut State, tx: &mut Tx, home: Option<&Path>) {
    s.workspace_notice=None;
    if let Some(home)=home {ask_scan(s,home,None);}
    crate::home_panel::choose_folder(tx);
}

/// Settings uses Electron's conditional chooser (App.tsx:7242–7245).
pub(super) fn scan_for_settings(s: &mut State, folder: Option<String>, generation: u64) -> bool {
    if s.restore_applying {return true;}
    home(s).is_some_and(|home|ask_scan(s,&home,Some((folder,generation))))
}
pub(super) fn poll_scan(s: &mut State,tx: &mut Tx) -> bool {
    let Some(scan)=&s.restore_scan else {return false;};
    let Some(answer)=scan.job.take() else {return false;};
    let scan=s.restore_scan.take().unwrap();
    if ScanScope::current(s,scan.scope.home.clone()).as_ref()!=Some(&scan.scope)||s.restore_applying {return false;}
    // An intervening Later, Pick or Apply must not be undone by an older
    // list answer. On a failed read keep the last known card.
    let current=s.restore_folders==scan.prior;
    if current {
        if let Ok(finding)=answer {s.restore_folders=finding;}
    }
    if let Some((folder,generation))=scan.settings {
        if s.restore_folders.matches.is_empty() && !s.restore_folders.plan_unknown && current {
            crate::settings_panel::project_folder_settings::choose_after_restore(s,tx,folder,generation);
        }
    }
    current
}

fn toggle(s: &mut State, id: &str) {
    let finding = &mut s.restore_folders;
    if finding.plan.is_some() || finding.plan_unknown { return; }
    let candidate = finding.matches.iter().find(|m| m.id == id).and_then(|m| m.candidate.clone());
    match (finding.choices.contains_key(id), candidate) {
        (false, Some(candidate)) => {
            finding.choices.insert(id.to_owned(), candidate);
        }
        _ => {
            finding.choices.remove(id);
        }
    }
}

/// A folder the person picked for a row. Never one a teammate should not work in (index.ts `folderCaution`).
pub(super) fn picked(s: &mut State, id: &str, path: &Path) {
    if s.restore_applying || s.restore_folders.plan.is_some() || s.restore_folders.plan_unknown { return; }
    let path = path.to_string_lossy().into_owned();
    if locust_core::thread_view::folder_caution(&path, s.restore_folders.home.as_deref(), cfg!(windows), None).is_some() {
        return;
    }
    let Some(offered) = s.restore_folders.offers.get_mut(id) else { return };
    offered.insert(path.clone());
    s.restore_folders.choices.insert(id.to_owned(), path);
}

fn pick(id: String, tx: &mut Tx) {
    let options = rune::FileDialogOptions { title: PICK_TITLE.into(), ..Default::default() };
    tx.open_folder(options, move |s: &mut State, answer, _tx| {
        if let Ok(Some(path)) = answer {
            picked(s, &id, &path);
        }
    });
}

/// Apply folders: every choice checked first, nothing moved while a conversation runs, then each folder moved and the
/// open folder followed when it was one of them.
pub(super) struct ApplyReceipt {
    store: locust_core::store::Store,
    applied: Vec<FolderMove>,
    result: Result<(), String>,
    pending: Result<Option<(String, Vec<FolderMove>)>, String>,
    home: Option<String>,
    folder_choice: u64,
}

fn apply_on_disk(store: locust_core::store::Store, finding: Finding, running: Result<bool, String>, folder_choice: u64) -> ApplyReceipt {
    let chosen: Vec<(String, String)> = finding.matches.iter().filter_map(|m|
        Some((m.id.clone(), finding.choices.get(&m.id)?.clone()))).collect();
    let mut applied = Vec::new();
    let result = (|| {
        if running? { return Err(restored_folders::WAIT_FOR_RUNS.to_owned()); }
        if finding.plan_unknown { return Err(restored_folders::UNREADABLE.into()); }
        let captured: Vec<_> = finding.matches.iter().filter_map(|m| Some(FolderMove {
            id: m.id.clone(), old_path: m.path.clone(), path: finding.choices.get(&m.id)?.clone(),
        })).collect();
        // A lost worker answer can leave the old card in place. A second
        // deliberate press may resume only the exact plan that card named.
        let held = restored_folders::pending_plan(&store)?;
        let (moves, id) = if let Some((id, moves)) = held {
            if captured != moves || finding.plan.as_ref().is_some_and(|shown| shown != &id) {
                return Err(restored_folders::WAITING.into());
            }
            (moves, Some(id))
        } else if finding.plan.is_some() {
            (captured, finding.plan.clone())
        } else {
            let moves = restored_folders::moves_for(&store, &chosen, &finding.offers, finding.home.as_deref())
                .map_err(|said| said.unwrap_or(NOT_APPLIED).to_owned())?;
            if captured != moves { return Err(restored_folders::FOLDERS_CHANGED.into()); }
            (moves, None)
        };
        let (done, answer) = restored_folders::apply_plan(&store, &moves, id.as_deref());
        applied = done;
        answer
    })();
    let pending = restored_folders::pending_plan(&store);
    ApplyReceipt { store, applied, result, pending, home: finding.home, folder_choice }
}

fn land_apply(s: &mut State, receipt: ApplyReceipt) {
    if s.data.as_ref().is_none_or(|store| store.root() != receipt.store.root() || store.electron() != receipt.store.electron()) { return; }
    let original_choice = crate::named_project_send::folder_revision(s) == receipt.folder_choice;
    for one in &receipt.applied {
        if !original_choice { break; }
        if s.home.folder_path.is_none() || s.home.folder_path.as_deref() == Some(one.old_path.as_str()) {
            let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            if let Ok(entry) = locust_core::folders::use_folder_without_probe(&receipt.store, Path::new(&one.path), &now) {
                if s.data.as_ref().is_some_and(|data| data.root() == receipt.store.root() && data.electron() == receipt.store.electron()) {
                    crate::pages::learn_folder_remote(s, &entry);
                }
                let _ = native::set_open_folder(&receipt.store, Path::new(&entry.path));
                crate::named_project_send::chosen_folder(s);
                s.home.folder_path = Some(entry.path);
                s.home.folder_invented = false;
            }
        }
    }
    let left = match receipt.result {
        Ok(()) => String::new(),
        // The folders were moved: some conversations stay as they were, and pressing again changes nothing.
        Err(why) if why == restored_folders::ONE_UNTOLD && matches!(receipt.pending, Ok(None)) => why,
        Err(why) => {
            match receipt.pending {
                Ok(Some((id, moves))) => {
                    s.restore_folders = pending_finding(id, moves, receipt.home);
                    s.restore_folders.message = format!("{why} {}", restored_folders::WAITING);
                }
                Err(problem) => {
                    s.restore_folders.plan_unknown = true;
                    s.restore_folders.message = problem;
                }
                Ok(None) => s.restore_folders.message = why,
            }
            return;
        }
    };
    s.restore_folders = Finding { moved: !left.is_empty(), message: left, ..Finding::default() };
    if !cfg!(test) { load_team(s); }
}

// Existing direct validation tests exercise the same disk work and receipt.
#[cfg(test)]
pub(super) fn apply(s: &mut State, running: bool) {
    if let Some(store) = s.data.clone() {
        let receipt = apply_on_disk(store, s.restore_folders.clone(), Ok(running), crate::named_project_send::folder_revision(s));
        land_apply(s, receipt);
    }
}

/// A saved move that cannot be read is kept under another name, and the folders still missing are looked for again.
fn set_aside(s: &mut State) {
    if s.restore_applying { return; }
    let Some(store) = s.data.clone() else { return };
    match restored_folders::set_plan_aside(&store, s.restore_folders.plan.as_deref()) {
        Ok(()) => { s.restore_folders = Finding::default(); show(s); }
        Err(why) => s.restore_folders.message = why,
    }
}

fn start_apply(s: &mut State) {
    if s.restore_applying || s.restore_folders.choices.is_empty() { return; }
    let Some(store) = s.data.clone() else { return };
    s.restore_applying = true;
    let folder_choice = crate::named_project_send::folder_revision(s);
    s.restore_apply.request((store, s.restore_folders.clone(), folder_choice), |(store, finding, folder_choice)| {
        // App.tsx:10769–10783, main/index.ts applyRestoredFolders: the
        // whole group waits for this fresh check, never a painted idle list.
        let running = locust_core::engine_api::api().running_now().map(|ids| !ids.is_empty());
        apply_on_disk(store, finding, running, folder_choice)
    });
}
pub(super) fn poll_apply(s: &mut State) -> bool {
    if s.restore_apply.is_pending() { return false; }
    let Some(receipt) = s.restore_apply.take() else {
        if s.restore_applying {
            s.restore_applying = false;
            s.restore_folders.message = NOT_APPLIED.into();
            return true;
        }
        return false;
    };
    s.restore_applying = false;
    land_apply(s, receipt);
    true
}

pub(super) fn card(s: &State, p: &Palette) -> Option<El> {
    let finding = &s.restore_folders;
    let working = s.restore_applying;
    let locked = working || finding.plan.is_some() || finding.plan_unknown;
    if finding.matches.is_empty() && !finding.plan_unknown && !finding.moved {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let mut body = col()
        .key("restore-folders")
        .role("region")
        .label("Find restored folders")
        .w_full()
        // App.tsx:10766–10783; shell.css:1891–1911,10609–10617.
        .gap(8.0)
        .pl(22.0).pr(12.0)
        .py(13.0)
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card")).border_layout()
        .child(el().key("restore-folders-rule").pin(Some(0.0),Some(0.0),None,Some(0.0))
            .w(2.0).fill(l.c("border-card")).a11y_hidden());
    if finding.moved {
        return Some(body
            .child(text(finding.message.clone()).key("restore-folders-said").role("status").font(l.ty.body).color(l.c("text-secondary")).wrap())
            .child(row().child(crate::look::controls::button(&l, "Dismiss", crate::look::controls::Tone::Neutral, false)
                .key("restore-folders-dismiss").on_press(|s: &mut State| s.restore_folders = Finding::default()))));
    }
    body = body.child(text(TITLE).font(type_::BODY).color(l.c("text-secondary")));
    for (index, m) in finding.matches.iter().enumerate() {
        let mut line = row()
            .key(format!("restore-folders-row-{index}"))
            .w_full()
            .gap(8.0)
            .center_y()
            .child(text(m.path.clone()).font(type_::BODY).color(l.c("text-secondary")).shrink().wrap_anywhere());
        let chosen = finding.choices.get(&m.id);
        if let Some(shown) = chosen.or(m.candidate.as_ref()) {
            let id = m.id.clone();
            let label = format!("Use {shown}{}", if chosen.is_some() { " ✓" } else { "" });
            let use_it = crate::look::controls::button(&l, &label, crate::look::controls::Tone::Neutral,locked).key(format!("restore-folders-use-{index}"));
            line = line.child(if locked { use_it.disabled(true).cursor(rune::Cursor::Default).hit() } else {
                use_it.on_press(move |s: &mut State| { if !s.restore_applying { toggle(s, &id); } })
            });
        }
        let id = m.id.clone();
        let choose = crate::look::controls::button(&l, "Choose…", crate::look::controls::Tone::Neutral,locked).key(format!("restore-folders-choose-{index}"));
        line = line.child(if locked { choose.disabled(true).cursor(rune::Cursor::Default).hit() } else {
            choose.on_press_tx(move |s: &mut State, tx: &mut Tx| { if !s.restore_applying { pick(id.clone(), tx); } })
        });
        body = body.child(line);
    }
    let message = if finding.message.is_empty() { LATER_NOTE } else { finding.message.as_str() };
    let blocked = finding.choices.is_empty() || working || finding.plan_unknown;
    let apply = crate::look::controls::button(&l, "Apply folders", crate::look::controls::Tone::Neutral, blocked)
        .key("restore-folders-apply");
    let apply = if finding.plan_unknown {
        crate::look::controls::button(&l, "Set it aside", crate::look::controls::Tone::Neutral, false)
            .key("restore-folders-aside").on_press(set_aside)
    } else if blocked { apply.hit() } else { apply.on_press(start_apply) };
    // A move that stopped at something changed since stops there on every press, and its folder can take no message.
    let aside = (finding.plan.is_some() && !working && finding.message.starts_with(restored_folders::FOLDERS_CHANGED))
        .then(|| crate::look::controls::button(&l, "Set it aside", crate::look::controls::Tone::Neutral, false)
            .key("restore-folders-aside").on_press(set_aside));
    let later = crate::look::controls::button(&l, "Later", crate::look::controls::Tone::Neutral,working).key("restore-folders-later");
    let later = if working { later.disabled(true).cursor(rune::Cursor::Default).hit() } else {
        later.on_press(|s: &mut State| { if !s.restore_applying { s.restore_folders = Finding::default(); } })
    };
    Some(body.child(text(message.to_owned()).key("restore-folders-said").font(l.ty.body).color(l.c("text-secondary")).wrap())
        .child(row().gap(8.0).child(apply).children(aside).child(later)))
}

#[cfg(test)]
#[path = "restored_folders_card_tests.rs"]
mod restored_folders_card_tests;
