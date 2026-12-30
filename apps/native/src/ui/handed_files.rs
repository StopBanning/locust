//! Handed-over files under a reply (`Thread.tsx` `HandedFiles` + `missionView.ts` refused lines).
//! Reveal in the file manager only — never opens or runs the file.

use super::*;
use locust_core::protocol_tags::{self, HandedFile, RefusedFileLine};
use std::path::{Path, PathBuf};

/// What a press on a handed file asks for: each says its refusal in Electron's own words (index.ts, the reveal, the save
/// and the read).
#[derive(Clone, Copy)]
enum Asked {
    Show,
    Copy,
    Save,
}

const OUTSIDE: &str = "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will";

const LINKED_OUT: &str = "That file is a link to somewhere outside the folder your teammates work in, so Locust will not open it.";

/// The file on disk, inside this conversation's folders or named by a teammate's own record (`decideTeammateFile`, 0.787),
/// or why not (said beside the files).
#[cfg(test)]
fn resolved(s: &mut State, scope: &str, path: &str, asked: Asked) -> Option<PathBuf> {
    resolved_with_roots(s, scope, path, asked).map(|(file, _)| file)
}

/// The file, as `resolved`, with the folders a read of it asks its link question of (`readRoots`).
#[cfg(test)]
fn resolved_with_roots(s: &mut State, scope: &str, path: &str, asked: Asked) -> Option<(PathBuf, Vec<PathBuf>)> {
    match HandedRoute::capture(s, path).and_then(|route| route.resolve(asked)) {
        Ok(file) => Some(file),
        Err(why) => { s.handed_file_refusal = Some((scope.to_owned(), why)); None }
    }
}

const CANNOT_REACH: &str = "Locust could not reach that file. Nothing was changed.";

#[derive(Clone)]
struct HandedRoute {
    on_disk: String,
    roots: Vec<PathBuf>,
    folders: Vec<String>,
    side: Option<crate::beside::BesideFiles>,
}
impl HandedRoute {
    // Only the original route is captured at the press. Named-file history and
    // disk resolution are done by the caller, on the Save worker.
    fn capture(s: &State, path: &str) -> Result<Self, String> {
        let folder = selected_conversation(s).and_then(|(t, _)| t.folder.clone()).filter(|f| !f.is_empty());
        let on_disk = match &folder {
            Some(folder) => protocol_tags::handed_file_on_disk(folder, path),
            None if protocol_tags::is_whole_path(path) => path.to_owned(),
            None => return Err(CANNOT_REACH.into()),
        };
        let mut roots: Vec<PathBuf> = folder.iter().map(PathBuf::from).collect();
        roots.extend(s.reference_items.iter().map(|r| PathBuf::from(&r.path)));
        let mut folders: Vec<String> = s.teammates.iter().filter_map(|t| t.folder.clone()).filter(|f| !f.is_empty()).collect();
        folders.extend(folder);
        Ok(Self { on_disk, roots, folders, side:None })
    }
    fn capture_beside(s:&State,side:&crate::beside::BesideFiles,path:&str)->Option<Self>{
        if !side.active(s){return None;}
        let root=side.folder()?.to_owned();
        let on_disk=root.join(path).to_string_lossy().into_owned();
        Some(Self{on_disk,roots:vec![root],folders:Vec::new(),side:Some(side.clone())})
    }
    fn resolve(&self, asked: Asked) -> Result<(PathBuf, Vec<PathBuf>), String> {
        if self.side.is_some() {
            // Keep the requested spelling and its exact recorded root; the
            // actual worker's rooted read refuses a link before descent.
            let path=PathBuf::from(&self.on_disk);
            if !self.roots.iter().any(|root|crate::file_menu::contains(root,&path)){return Err(LINKED_OUT.into());}
            return Ok((path,self.roots.clone()));
        }
        let named = |file: &Path| locust_core::named_files::named_by_a_teammate(
            &locust_core::named_files::ledger_dirs(), &file.to_string_lossy(), &self.folders);
        match locust_core::file_authority::decide_teammate_file(&self.on_disk, &self.roots, named) {
            crate::file_menu::RevealDecision::Ok { path, named } => {
                let read_roots = locust_core::file_authority::read_roots(&path, named, &self.roots);
                Ok((path, read_roots))
            }
            refused => Err(match (asked, refused) {
                (Asked::Show, crate::file_menu::RevealDecision::NoPath) => "There is no file to show.".into(),
                (Asked::Save, crate::file_menu::RevealDecision::NoPath) => "There is no file to save.".into(),
                (Asked::Save, _) => format!("{OUTSIDE} not copy it."),
                _ => format!("{OUTSIDE} not open it."),
            }),
        }
    }
}

fn handed_copy_key(scope: &str, path: &str) -> String {
    format!("handed-file-copy/{scope:?}/{path}")
}

fn settle_handed_copy_refusal(s: &mut State, tx: &mut Tx, key: &str, scope: &str) {
    use crate::reply_actions::{copy_said, settle_copy_feedback};
    let mut feedback = settle_copy_feedback(key, false, std::time::Instant::now());
    feedback.refusal = s.handed_file_refusal.as_ref().filter(|(from, _)| from == scope).map(|(_, why)| {
        if why == "Locust could not reach that file. Nothing was changed." {
            "Locust could not reach that file.".to_owned()
        } else {
            why.clone()
        }
    });
    s.copy_feedback = Some(feedback);
    tx.wake_after(copy_said(false).1);
}

/// Copy a handed text file's words (Electron's CopyButton on the file): a spreadsheet or a Word file has none to copy.
fn copy_handed_file(s: &mut State, tx: &mut Tx, scope: &str, path: &str) {
    let key = handed_copy_key(scope, path);
    match HandedRoute::capture(s, path) {
        Ok(route) => ask_file_action(s, scope, FileAction::Copy(route, path.to_owned())),
        Err(why) => {
            s.handed_file_refusal = Some((scope.to_owned(), why));
            settle_handed_copy_refusal(s, tx, &key, scope);
        }
    }
}

/// A press can read every ledger to prove a name, then wait for the file or
/// the file manager. Thread.tsx:118–128,176–187 asks the host asynchronously.
enum FileAction {
    Show(HandedRoute),
    ShowViewer(SaveAuthority),
    Copy(HandedRoute, String),
}

#[derive(Clone, PartialEq, Eq)]
struct FileActionOrigin {
    address: CopyOrigin,
    visit: u64,
    folder: Option<String>,
}
impl FileActionOrigin {
    fn current(s: &State, scope: &str) -> Self {
        Self {
            address: CopyOrigin::current(s, scope),
            visit: s.page_visit,
            folder: selected_conversation(s).and_then(|(t, _)| t.folder.clone()),
        }
    }
}

pub(super) struct FileActionJob {
    scope: String,
    origin: FileActionOrigin,
    copy_key: Option<String>,
    job: rune::Latest<Result<Option<String>, String>>,
}

#[cfg(test)]
type TestFileAction = std::sync::Arc<dyn Fn() + Send + Sync>;
#[cfg(test)]
type TestReveal = std::sync::Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
thread_local! {
    static TEST_FILE_ACTION: std::cell::RefCell<Option<TestFileAction>> = const { std::cell::RefCell::new(None) };
    static TEST_REVEAL: std::cell::RefCell<Option<TestReveal>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) struct HeldFileActionTest;
#[cfg(test)]
impl Drop for HeldFileActionTest {
    fn drop(&mut self){
        TEST_FILE_ACTION.with(|slot|slot.borrow_mut().take());
        TEST_REVEAL.with(|slot|slot.borrow_mut().take());
    }
}
#[cfg(test)]
pub(super) fn test_file_action(check:Option<TestFileAction>,reveal:TestReveal)->HeldFileActionTest {
    TEST_FILE_ACTION.with(|slot|*slot.borrow_mut()=check);
    TEST_REVEAL.with(|slot|*slot.borrow_mut()=Some(reveal));
    HeldFileActionTest
}

fn ask_file_action(s: &mut State, scope: &str, action: FileAction) {
    let mut origin = FileActionOrigin::current(s, scope);
    origin.address.side = match &action {FileAction::Show(route)|FileAction::Copy(route,_)=>route.side.clone(),_=>None};
    let copy_key = match &action {
        FileAction::Copy(_, path) => Some(handed_copy_key(scope, path)),
        _ => None,
    };
    let job = s.waiting.sibling().own_workers();
    #[cfg(test)]
    let check = TEST_FILE_ACTION.with(|slot| slot.borrow().clone());
    #[cfg(test)]
    let reveal = TEST_REVEAL.with(|slot| slot.borrow().clone());
    let work = move |action| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(check) = check { check(); }
            let show = |file: &Path| {
                #[cfg(test)]
                if let Some(reveal) = &reveal { return reveal(file); }
                crate::file_menu::reveal_checked(file)
            };
            match action {
                FileAction::Show(route) => {
                    let (file, roots) = route.resolve(Asked::Show)?;
                    let checked=locust_core::file_authority::rooted_file(&file,&roots)
                        .map_err(|why| match why {
                            locust_core::file_authority::ReadRefusal::Outside|locust_core::file_authority::ReadRefusal::LinkedOut=>LINKED_OUT.to_owned(),
                            _=>CANNOT_REACH.to_owned(),
                        })?;
                    // A handed folder can be shown as well as a regular file.
                    let meta=checked.file.metadata().map_err(|_|CANNOT_REACH.to_owned())?;
                    if !meta.is_file()&&!meta.is_dir(){return Err(CANNOT_REACH.into());}
                    show(&checked.path).map(|()| None)
                }
                FileAction::ShowViewer(authority) => {
                    let (_, real) = authority.check()?;
                    show(&real.ok_or_else(|| CANNOT_REACH.to_owned())?.path).map(|()| None)
                }
                FileAction::Copy(route, path) => {
                    let (file, roots) = route.resolve(Asked::Copy)?;
                    // Follow the actual link before opening the text, as the
                    // viewer does. A named path is not authority for its target.
                    if !crate::file_menu::inside_on_disk(&file, &roots) {
                        return Err(LINKED_OUT.into());
                    }
                    // The same checked descriptor as a paired browser:
                    // a late parent-directory link change cannot widen it.
                    locust_core::text_files::read_for_copy_checked(&path, &file, &roots).map(Some)
                }
            }
        })).unwrap_or_else(|_| Err(CANNOT_REACH.into()))
    };
    job.request(action, work);
    s.handed_file_actions.push(FileActionJob { scope: scope.to_owned(), origin, copy_key, job });
}

fn poll_file_actions(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut at = 0;
    while at < s.handed_file_actions.len() {
        let Some(answer) = s.handed_file_actions[at].job.take() else { at += 1; continue };
        let action = s.handed_file_actions.remove(at);
        // A late read neither copies into a different conversation nor puts
        // an old Show/Copy refusal under the newly shown answer.
        if !action.origin.address.is_current(s,&action.scope) || (action.origin.address.side.is_none() && FileActionOrigin::current(s, &action.scope) != action.origin) { continue; }
        changed = true;
        match answer {
            Ok(words) => {
                s.handed_file_refusal = None;
                if let (Some(words), Some(key)) = (words, action.copy_key) {
                    crate::reply_actions::request_copy_for(tx, words, key);
                }
            }
            Err(why) => {
                s.handed_file_refusal = Some((action.scope.clone(), why));
                if let Some(key) = action.copy_key {
                    settle_handed_copy_refusal(s, tx, &key, &action.scope);
                }
            }
        }
    }
    changed
}

/// Tests that used to assert the same press's synchronous disk receipt wait
/// for that receipt instead; the assertions themselves are unchanged.
#[cfg(test)]
pub(super) fn wait_for_file_actions_test(s: &mut State, tx: &mut Tx) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !s.handed_file_actions.is_empty() {
        poll_file_actions(s, tx);
        assert!(std::time::Instant::now() < until, "handed file action did not answer");
        std::thread::yield_now();
    }
}

/// Save a copy where the person picks, in the system's save dialog; the file itself is never opened or run.
pub(super) fn save_handed_copy(s: &mut State, _tx: &mut Tx, scope: &str, path: &str) {
    match HandedRoute::capture(s, path) {
        Ok(route) => check_before_save(s, scope, SaveAuthority::Handed(route)),
        Err(why) => s.handed_file_refusal = Some((scope.to_owned(), why)),
    }
}

#[derive(Clone, PartialEq, Eq)]
struct CopyOrigin {
    conversation: Option<String>,
    viewer: Option<(String, Option<PathBuf>)>,
    side: Option<crate::beside::BesideFiles>,
}
impl CopyOrigin {
    fn is_current(&self,s:&State,scope:&str)->bool{
        self.side.as_ref().map_or_else(||&Self::current(s,scope)==self,|side|side.active(s))
    }
    fn current(s: &State, scope: &str) -> Self {
        Self {
            conversation: crate::composer_wiring::conversation_draft_key(s),
            side:None,
            viewer: if scope == "file-reader" {
                s.file_view.as_ref().map(|(target, _)| (target.path.clone(), s.file_view_folder.clone()))
            } else { None },
        }
    }
}

#[derive(Clone)]
enum SaveAuthority {
    Handed(HandedRoute),
    Viewer { path: String, root: PathBuf },
}

struct CheckedCopy {
    authority: SaveAuthority,
    // The original named path determines the dialog's default filename.
    file: PathBuf,
    // An existing source must still resolve here after the chooser.
    real: Option<PathBuf>,
}
impl SaveAuthority {
    fn check(&self) -> Result<(PathBuf, Option<locust_core::file_authority::RootedFile>), String> {
        match self {
            Self::Handed(route) => {
                let (file, roots) = route.resolve(Asked::Save)?;
                use locust_core::file_authority::{checked_regular_handle,ReadRefusal};
                match checked_regular_handle(&file,&roots) {
                    Ok(real)=>Ok((file,Some(real))),
                    Err(ReadRefusal::Missing)=>Ok((file,None)),
                    Err(_)=>Err(format!("{OUTSIDE} not copy it.")),
                }
            }
            Self::Viewer { path, root } => {
                let full = crate::file_menu::rooted_path(path, root.to_str());
                let roots = [root.clone()];
                if let crate::file_menu::RevealDecision::Ok { path, .. } = crate::file_menu::decide_reveal(&full, &roots)
                    && let Ok(real)=locust_core::file_authority::checked_regular_handle(&path,&roots)
                {
                    return Ok((path, Some(real)));
                }
                Err(CANNOT_REACH.into())
            }
        }
    }
}
impl CheckedCopy {
    fn recheck(&self) -> Result<locust_core::file_authority::RootedFile, String> {
        let (file, real) = self.authority.check()?;
        let real = real.ok_or_else(|| SAVE_FAILED.to_owned())?;
        if file != self.file || self.real.as_ref().is_some_and(|before| before != &real.path) {
            return Err(SAVE_FAILED.into());
        }
        Ok(real)
    }
}
pub(super) struct CopyCheckJob {
    scope: String,
    origin: CopyOrigin,
    job: rune::Latest<Result<CheckedCopy, String>>,
}

// index.ts:6686–6706: await authority before offering the chooser; the
// chooser and copy still belong to the route that initiated the request.
fn check_before_save(s: &mut State, scope: &str, authority: SaveAuthority) {
    let mut origin = CopyOrigin::current(s,scope);
    origin.side=match &authority{SaveAuthority::Handed(route)=>route.side.clone(),_=>None};
    let job = s.waiting.sibling();
    #[cfg(test)]
    let stand_in = TEST_CHECK.with(|slot| slot.borrow().clone());
    job.request(authority, move |authority| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(check) = stand_in { check(); }
            let (file, real) = authority.check()?;
            Ok(CheckedCopy { authority, file, real: real.map(|checked| checked.path) })
        })).unwrap_or_else(|_| Err(SAVE_FAILED.into()))
    });
    s.handed_copy_checks.push(CopyCheckJob { scope: scope.to_owned(), origin, job });
}

pub(super) struct CopyJob {
    scope: String,
    origin: CopyOrigin,
    job: rune::Latest<Result<(), String>>,
}

const SAVE_FAILED: &str = "The copy could not be saved. Nothing was changed.";

pub(super) fn poll_copies(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = poll_file_actions(s, tx);
    let mut checking = 0;
    while checking < s.handed_copy_checks.len() {
        let Some(result) = s.handed_copy_checks[checking].job.take() else { checking += 1; continue };
        let check = s.handed_copy_checks.swap_remove(checking);
        match result {
            Ok(checked) if check.origin.side.is_none() || check.origin.is_current(s,&check.scope) => save_resolved_copy(tx, check.scope, check.origin, checked),
            Ok(_) => {},
            Err(why) if check.origin.is_current(s,&check.scope) => {
                s.handed_file_refusal = Some((check.scope, why));
                changed = true;
            }
            Err(_) => {}
        }
    }
    let mut at = 0;
    while at < s.handed_copy_jobs.len() {
        let Some(answer) = s.handed_copy_jobs[at].job.take() else { at += 1; continue };
        let copy = s.handed_copy_jobs.swap_remove(at);
        // Thread.tsx:190–204 / FileViewer.tsx:192–202: the result belongs to the
        // original row/viewer, not an unrelated conversation or another file.
        if copy.origin.is_current(s,&copy.scope) {
            s.handed_file_refusal = answer.err().map(|why| (copy.scope, why));
            changed = true;
        }
    }
    changed
}

fn save_resolved_copy(tx: &mut Tx, scope: String, origin: CopyOrigin, checked: CheckedCopy) {
    let name = checked.file.file_name().map(|n| n.to_string_lossy().into_owned());
    let options = rune::FileDialogOptions { title: "Save a copy".into(), file_name: name, ..Default::default() };
    tx.save_file(options, move |s: &mut State, answer, _tx| match answer {
        Ok(None) => {}
        Ok(Some(dest)) => {
            if origin.side.is_some() && !origin.is_current(s,&scope){return;}
            let job = s.waiting.sibling();
            #[cfg(test)]
            let stand_in = TEST_COPY.with(|slot| slot.borrow().clone());
            job.request((checked, dest), move |(checked, dest)| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // The chosen destination never authorizes another source:
                    // check the original route's fresh named history, actual
                    // roots and canonical file again before opening it.
                    let file = checked.recheck()?;
                    #[cfg(test)]
                    if let Some(copy) = stand_in { return copy(&file.path, &dest); }
                    locust_core::file_authority::save_chosen_copy(file, &dest).map_err(|_| SAVE_FAILED.into())
                })).unwrap_or_else(|_| Err(SAVE_FAILED.into()))
            });
            s.handed_copy_jobs.push(CopyJob { scope, origin, job });
        }
        Err(_) if origin.is_current(s,&scope) => s.handed_file_refusal = Some((scope, SAVE_FAILED.into())),
        Err(_) => {}
    });
}

#[cfg(test)]
type TestCheck = std::sync::Arc<dyn Fn() + Send + Sync>;
#[cfg(test)]
thread_local! { static TEST_CHECK: std::cell::RefCell<Option<TestCheck>> = const { std::cell::RefCell::new(None) }; }

#[cfg(test)]
type TestCopy = std::sync::Arc<dyn Fn(&Path, &Path) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
thread_local! { static TEST_COPY: std::cell::RefCell<Option<TestCopy>> = const { std::cell::RefCell::new(None) }; }

pub(super) fn save_viewer_copy(s: &mut State, _tx: &mut Tx) {
    let Some(path) = s.file_view.as_ref().map(|(target, _)| target.path.clone()) else { return };
    // The real open call retains the folder alongside its file. With no
    // folder there is no source authority; never guess from a later composer.
    let Some(root) = s.file_view_folder.clone() else {
        s.handed_file_refusal = Some(("file-reader".into(), CANNOT_REACH.into()));
        return;
    };
    check_before_save(s, "file-reader", SaveAuthority::Viewer { path, root });
}

pub(super) fn reveal_viewer_file(s: &mut State) {
    let Some(path) = s.file_view.as_ref().map(|(target, _)| target.path.clone()) else { return };
    let Some(root) = crate::reply_actions::viewer_folder(s) else { return };
    ask_file_action(s, "file-reader", FileAction::ShowViewer(SaveAuthority::Viewer { path, root }));
}

pub(super) fn reveal_beside_file(s:&mut State,side:&crate::beside::BesideFiles,path:&str){
    reveal_beside_file_at(s,side,&side.key_prefix(),path);
}
pub(super) fn reveal_beside_file_at(s:&mut State,side:&crate::beside::BesideFiles,scope:&str,path:&str){
    if let Some(route)=HandedRoute::capture_beside(s,side,path){
        ask_file_action(s,scope,FileAction::Show(route));
    }
}
pub(super) fn copy_beside_file(s:&mut State,side:&crate::beside::BesideFiles,scope:&str,path:&str){
    if let Some(route)=HandedRoute::capture_beside(s,side,path){
        ask_file_action(s,scope,FileAction::Copy(route,path.to_owned()));
        // This action belongs to a file-foot/step control rather than the
        // handed-file pill. The receipt follows that same pressed control.
        if let Some(job)=s.handed_file_actions.last_mut(){job.copy_key=Some(scope.to_owned());}
    }
}

pub(super) fn reveal_handed_file(s: &mut State, scope: &str, path: &str) {
    if selected_conversation(s).is_none() { return; }
    match HandedRoute::capture(s, path) {
        Ok(route) => ask_file_action(s, scope, FileAction::Show(route)),
        Err(why) => s.handed_file_refusal = Some((scope.to_owned(), why)),
    }
}

// Electron shell.css:1198–1202,1285–1292,1306–1317.
const INLINE_NOTE_ABOVE: f32 = 520.0;
const PATH_MIN_CH: f32 = 6.0;
const PATH_MAX: f32 = 320.0;
const NOTE_MAX: f32 = 260.0;
const NOTE_SHRINK: f32 = 1000.0;

pub(super) fn view(
    s: &State,
    files: &[HandedFile],
    refused: &[RefusedFileLine],
    scope: &str,
    p: &Palette,
) -> Option<El> {
    view_at(s,files,refused,scope,p,None)
}
pub(super) fn view_beside(s:&State,files:&[HandedFile],refused:&[RefusedFileLine],scope:&str,p:&Palette,side:&crate::beside::BesideFiles)->Option<El>{
    view_at(s,files,refused,scope,p,Some(side))
}
/// The reply's own source, not the currently selected teammate's folder.
fn elsewhere(s:&State,scope:&str,side:Option<&crate::beside::BesideFiles>)->Option<&'static str>{
    let meta=if let Some(side)=side{
        side.metadata(s)?
    }else{
        let pane=s.ledger.as_ref()?;
        let conversation=pane.conversation.conversation_id.as_deref().unwrap_or("preview");
        let tail=scope.strip_prefix(conversation)?.strip_prefix('-')?;
        let (index,id)=tail.split_once('-')?;
        let index=index.parse::<usize>().ok()?;
        if !matches!(pane.items.get(index),Some(ledger::Item::Assistant{item_id,..}) if item_id==id){return None;}
        let count=pane.items[..index].iter().filter(|item|matches!(item,ledger::Item::User(_)|ledger::Item::CheckFix{..})).count();
        pane.snapshot.turn_metas.get(count.checked_sub(1)?)?
    };
    crate::messages::cloud_files_elsewhere(s,&meta.mission_id,meta.cloud_computer)
}

fn view_at(s:&State,files:&[HandedFile],refused:&[RefusedFileLine],scope:&str,p:&Palette,side:Option<&crate::beside::BesideFiles>)->Option<El>{
    if files.is_empty() && refused.is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let mut container = col().w_full().gap(6.0);

    if !files.is_empty() {
        // Beside the browser the reply is ~418px wide (the-thread-beside-the-browser-keeps-its-parts-whole, 0.867): a
        // file and its buttons wrap to a line of their own, the pill gives way inside the reply, its note before its
        // path, and Copy and Save a copy stay whole.
        let container_key = format!("handed-files-width-{scope}");
        let show_notes = rune::memo::layout_with(&container_key, |rect| rect[2] > INLINE_NOTE_ABOVE).unwrap_or(false);
        let mut pills = row().key(container_key).w_full().gap(l.t.px("space-2")).mt(l.t.px("space-2")).flex_wrap();
        // The plain HTML button inherits the unitless leading (shell.css:29; tokens.css:570).
        let label = crate::look::type_::SIDEBAR_MONO_CAPTION;
        let name_style = label.lh(label.size * 1.55);
        let min_name = rune::text::advance("0", name_style) * PATH_MIN_CH;
        let away=elsewhere(s,scope,side).or_else(||side.filter(|side|side.folder().is_none()).map(|_|"This conversation has no folder."));
        let drawn_draft=crate::conversation_draft_key(s);
        for (idx, file) in files.iter().enumerate() {
            let display_path = if away.is_none() && protocol_tags::is_whole_path(&file.path) {
                file.path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&file.path)
                    .to_owned()
            } else {
                file.path.clone()
            };
            // shell.css:1243–1256,1267–1277. The icon controls consume fixed space inside the
            // same pill, not the width of their English labels. Only the open side gives way.
            let mut inner = row()
                .gap(l.t.px("space-2"))
                .center_y()
                .child(rune::icon(&crate::look::icons::FILE, 12.0).color(l.c("text-muted")))
                .child(
                    text(display_path)
                        .font(name_style)
                        .color(l.c("text-muted"))
                        .shrink()
                        .truncate()
                        .min_w(min_name)
                        .max_w(PATH_MAX),
                );
            if show_notes && let Some(note) = &file.note {
                inner = inner.child(
                    text(note.clone())
                        .font(name_style)
                        .color(l.c("text-muted"))
                        .opacity(0.85)
                        .truncate()
                        .shrink_weight(NOTE_SHRINK)
                        .max_w(NOTE_MAX),
                );
            }
            if let Some(away)=away {
                // Thread.tsx:133–139, shell.css:1233–1241. This is a
                // named file on another computer, never a local action.
                let help=format!("{}\n\n{away}",file.note.as_deref().unwrap_or(&file.path));
                let pill=inner.shrink().min_w(0.0).key(format!("handed-file-{scope}-{idx}"))
                    .py(3.0).px(8.0).help(help);
                pills=pills.child(row().items_stretch().shrink().min_w(0.0)
                    .key(format!("handed-group-{scope}-{idx}"))
                    .radius(crate::look::shape::HANDED_FILES_PILL).clip_rounded(crate::look::shape::HANDED_FILES_PILL)
                    .border(1.0,l.c("border-control")).border_layout().child(pill));
                continue;
            }
            let path = file.path.clone();
            let scope_owned = scope.to_owned();
            let reveal_draft=drawn_draft.clone();
            let side_reveal=side.cloned();
            let pill = inner
                .shrink()
                .key(format!("handed-file-{scope}-{idx}"))
                .py(3.0)
                .px(8.0)
                .focusable(true)
                .focus_ring(2.0, 2.0, l.c("focus-ring"))
                .role("button")
                .label(format!("Show {} in the file manager", file.path))
                .on_press(move |s: &mut State| {
                    if elsewhere(s,&scope_owned,side_reveal.as_ref()).is_some(){return;}
                    if let Some(side)=&side_reveal{reveal_beside_file_at(s,side,&scope_owned,&path)}else if crate::conversation_draft_key(s)==reveal_draft{reveal_handed_file(s, &scope_owned, &path);}
                });
            // THE NOTE IS IN THE HOVER (Thread.tsx HandedFiles), because the note is what truncates: the teammate's
            // own words about the file, then what a press does, so the cut-off half is never lost.
            let what = format!("Show {} in the file manager", file.path);
            let hover = match &file.note { Some(note) => format!("{note}\n\n{what}"), None => what };
            // The tooltip's anchor row must give way as the pill does, or a narrow reply cannot cut the note.
            let pill = super::hover::tip(s, &l, &format!("handed-tip-{scope}-{idx}"), &hover, pill).shrink().min_w(0.0);
            let (copy_path, copy_scope, save_path, save_scope) = (file.path.clone(), scope.to_owned(), file.path.clone(), scope.to_owned());
            let small = |icon, key: String, words: String, is_copy| {
                let mut glyph = rune::icon(icon, 12.0).color(l.c("text-muted"));
                if is_copy {
                    glyph = glyph.group_color(l.c("text-primary"));
                }
                row().center_y().py(3.0).px(8.0)
                    .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-control")).border_layout()
                    .hover(l.c("bg-control")).key(key).role("button").label(words)
                    .child(glyph)
            };
            // Thread.tsx:176–188 passes the file path as CopyButton's label and the read refusal as its tooltip.
            let word = crate::reply_actions::copy_label(s.copy_feedback.as_ref(), &handed_copy_key(scope, &file.path), std::time::Instant::now());
            let help = if word == "Not copied" {
                s.copy_feedback.as_ref().and_then(|feedback| feedback.refusal.as_deref())
                    .unwrap_or(crate::reply_actions::CLIPBOARD_REFUSED)
            } else {
                word
            };
            let copy_icon = if word == "Copied" { &crate::look::icons::CHECK } else { &crate::look::icons::COPY };
            let ease = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
            let side_copy=side.cloned();
            let side_save=side.cloned();
            let copy_draft=drawn_draft.clone();
            let save_draft=drawn_draft.clone();
            let copy = small(copy_icon, format!("handed-file-copy-{scope}-{idx}"), crate::reply_actions::copy_accessible_name(word, &file.path), true)
                .hover_group().hover_motion(ease, ease)
                .focusable(true).focus_ring(2.0, 1.0, l.c("focus-ring"))
                .help(help.to_owned())
                .children((word != "Copy").then(|| crate::reply_actions::copy_receipt(&l, word, l.c("text-primary"))))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    if elsewhere(s,&copy_scope,side_copy.as_ref()).is_some(){return;}
                    if let Some(side)=&side_copy {
                        if let Some(route)=HandedRoute::capture_beside(s,side,&copy_path){ask_file_action(s,&copy_scope,FileAction::Copy(route,copy_path.clone()));}
                    }else if crate::conversation_draft_key(s)==copy_draft{copy_handed_file(s,tx,&copy_scope,&copy_path)}
                });
            pills = pills.child(
                row()
                    .items_stretch()
                    .shrink()
                    .radius(crate::look::shape::HANDED_FILES_PILL)
                    .clip_rounded(crate::look::shape::HANDED_FILES_PILL)
                    .border(1.0, l.c("border-control")).border_layout()
                    .hover_border(l.c("border-strong"))
                    .key(format!("handed-group-{scope}-{idx}"))
                    .child(pill)
                    .child(copy)
                    .child(small(&crate::look::icons::DOWNLOAD, format!("handed-file-save-{scope}-{idx}"), format!("Save a copy of {}", file.path), false).focusable(true).focus_ring(2.0, 1.0, l.c("focus-ring")).help("Save a copy…").on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        if elsewhere(s,&save_scope,side_save.as_ref()).is_some(){return;}
                        if let Some(side)=&side_save {
                            if let Some(route)=HandedRoute::capture_beside(s,side,&save_path){check_before_save(s,&save_scope,SaveAuthority::Handed(route));}
                        }else if crate::conversation_draft_key(s)==save_draft{save_handed_copy(s,tx,&save_scope,&save_path)}
                    })),
            );
        }
        container = container.child(pills);
    }

    if let Some((err_scope, err)) = &s.handed_file_refusal
        && err_scope == scope
    {
        container = container.child(
            // Thread.tsx:209–213; shell.css:1300–1304: readable amber words.
            text(err.clone())
                .font(l.ty.label)
                .color(l.c("amber-text"))
                .wrap_anywhere(),
        );
    }

    if !refused.is_empty() {
        let paths: Vec<&str> = refused.iter().map(|r| r.path.as_str()).collect();
        let word = if refused.len() == 1 {
            "this is not one"
        } else {
            "these are not"
        };
        let msg = format!(
            "Not shown as a file: {} — a file is handed over by its path on this computer, and {word}.",
            paths.join(", ")
        );
        container = container.child(
            text(msg)
                .font(l.ty.label)
                .color(p.amber)
                .w_full()
                .wrap_anywhere(),
        );
    }

    Some(container)
}

#[cfg(test)]
#[path = "handed_files_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "handed_control_tests.rs"]
mod handed_control_tests;

#[cfg(test)]
#[path = "reveal_file_tests.rs"]
mod reveal_file_tests;
