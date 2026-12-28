//! The fresh local Send may name the project it belongs to (Electron
//! main/index.ts:10255–10305, named-folder.ts). Resolve the exact packet on
//! a worker before folder caution. No disk change or launch from a stale read.
use super::*;
use std::path::{Path,PathBuf};
use std::sync::{Arc,Mutex};
use locust_core::{named_folder::{self,NamedFolderContext,RealFiles},workspace_launch};

#[derive(Clone,PartialEq)]
struct Scope {
    root:PathBuf,electron:PathBuf,folder:PathBuf,invented:bool,folder_revision:u64,visit:u64,page:pages::Page,
    key:String,owner:String,pick:Option<TurnPick>,mode:Option<String>,route:Option<String>,
    packet:composer::BoxDraft,prepared:String,send_now:bool,
}
impl Scope {
    fn current(s:&State,typed:&str,send_now:bool)->Option<Self>{
        if !can_send(s) || s.engine!=Some(Kind::Native) || s.compare.composer_mode!=compare_view::CompareComposerMode::Direct
            || crate::compare_view::asked(s).is_some() || crate::composer_wiring::composer_queue_waiting(s)
            || crate::cloud_window::selected_agent(s).is_some() || crate::cloud_window::choice_unknown(s)
            || (s.cloud.on && crate::claude_cloud_panel::claude_picked(s)) || s.cloud.codex.on
            || crate::background_runs::chosen(s) || s.queue_in_flight.is_some() || s.terminal.catchup.is_pending() {
            return None;
        }
        let target=composer_target(s)?;
        if target.conversation_id().is_some()||target.ledger.is_some(){return None;}
        // What the person said outright wins over a path the words only mention: a brief's own `Folder:` line
        // (folder_line_pick, handled just before this), and a teammate who always works in a folder of its own
        // (native::folder_for), whom the window's folder does not move.
        if s.folder_line_tried.is_some()||target.teammate.folder.is_some(){return None;}
        let store=s.data.as_ref()?;
        let folder=PathBuf::from(s.home.folder_path.as_ref()?);
        let (with_points,files)=crate::page_points_ui::with_points(s,typed,&s.attached);
        let prepared=composer::with_attachments(&with_points,&files);
        let prepared=crate::terminal_panel::preview_carry(s,prepared);
        let prepared=crate::diff_notes_ui::preview_into(s,prepared);
        // Ordinary words without a possible absolute path need no filesystem
        // job. The parser itself, including quotes and URLs, stays on worker.
        if !prepared.contains('/') && !(cfg!(windows)&&prepared.contains('\\')) {return None;}
        Some(Self {root:store.root().into(),electron:store.electron().into(),folder,invented:s.home.folder_invented,folder_revision:s.named_project.folder_revision,visit:s.page_visit,
            page:target.page,key:conversation_draft_key(s)?,owner:target.teammate.id.clone(),
            pick:target.pick(s).cloned(),mode:target.picked_mode(s).map(str::to_owned),route:target.teammate.runtime.clone(),
            packet:composer::BoxDraft {words:s.draft.text.clone(),files:s.attached.clone(),why:None},
            prepared,send_now})
    }
}

#[derive(Clone)]
pub(super) struct Move {
    id:u128,
    key:String,
    store:store::Store,
    pub(super) from:PathBuf,
    pub(super) to:PathBuf,
    before:Result<Option<native::OpenFolderReceipt>,String>,
    from_invented:bool,
    selection:Arc<Mutex<Selection>>,
    #[cfg(test)]
    switch_gate:Option<Arc<dyn Fn()+Send+Sync>>,
}
#[derive(Default)]
enum Selection {
    #[default] Pending,
    Switched,
    Superseded,
    RolledBack,
    Failed,
    RollbackFailed(String),
}
impl Move {
    /// Electron index.ts:10270–76 switches before starting; the exact
    /// worker owns both the switch and a definite refusal's compensation.
    pub(super) fn run<T>(&self,wake:Option<&Waker>,send:impl FnOnce()->Result<T,String>)->Result<T,String>{
        #[cfg(test)]
        if let Some(gate)=&self.switch_gate{gate();}
        let result=self.before.as_ref().map_err(Clone::clone).and_then(|before|
            native::set_open_folder_if_receipt(&self.store,before,&self.to));
        let installed=match result {
            Ok(installed)=>installed,
            Err(error)=>{
                *invariants::lock(&self.selection)=Selection::Failed;
                if let Some(wake)=wake{wake();}
                return Err(format!("Not sent: the project folder could not be changed. ({error})"));
            }
        };
        *invariants::lock(&self.selection)=if installed.is_some(){Selection::Switched}else{Selection::Superseded};
        if let Some(wake)=wake{wake();}
        let result=send();
        // The lack of an answer is not response.ok=false. It never switches
        // the project back and never causes the packet to be sent again.
        if result.as_ref().is_err_and(|error|!crate::send_away::unconfirmed(error)) && let Some(installed)=installed {
            let rollback=native::set_open_folder_if_receipt(&self.store,&Some(installed),&self.from);
            *invariants::lock(&self.selection)=match rollback {
                Ok(Some(_))=>Selection::RolledBack,
                Ok(None)=>Selection::Superseded,
                Err(error)=>Selection::RollbackFailed(error),
            };
            if let Some(wake)=wake{wake();}
        }
        result
    }
}
const CHANGED_WHILE_LOOKING:&str="Not sent: the message or its settings changed while Locust looked up the folder it names. Press Send again.";
struct Resolved {scope:Scope,moved:Option<Move>}
struct Unknown {
    id:u128,key:String,root:PathBuf,folder:PathBuf,packet:composer::BoxDraft,
}
#[derive(Default)]
pub(super) struct Book {
    job:rune::Latest<Option<Move>>,
    waiting:Option<Scope>,
    resolved:Option<Resolved>,
    unknown:Vec<Unknown>,
    // The one project change whose visible state has not been superseded
    // by another folder choice. The Send owns its independent durable receipt.
    active:Option<Move>,
    folder_revision:u64,
    #[cfg(test)]
    gate:Option<Arc<dyn Fn()+Send+Sync>>,
    #[cfg(test)]
    switch_gate:Option<Arc<dyn Fn()+Send+Sync>>,
    // A temporary home for deterministic fixture caution; no real home
    // directory is inspected by those tests.
    #[cfg(test)]
    home:Option<String>,
}

pub(super) fn set_waker(s:&State,wake:rune::Waker){s.named_project.job.set_waker(wake);}
pub(super) fn home_for(s:&State)->Option<String>{
    let home=locust_core::home_folder::text();
    #[cfg(test)]
    let home=s.named_project.home.clone().or(home);
    let _=s;
    home
}
fn same_folder(a:&Path,b:&Path)->bool{
    let (a,b)=(a.to_string_lossy(),b.to_string_lossy());
    workspace_launch::is_inside_directory(&a,Some(&b),cfg!(windows))
        && workspace_launch::is_inside_directory(&b,Some(&a),cfg!(windows))
}
fn read(scope:&Scope,store:store::Store,home:Option<String>)->Option<Move>{
    let install=workspace_launch::startup_install_directory(std::env::current_exe().ok().as_deref());
    let system=std::env::var("SystemRoot").ok();
    let no_project=|p:&Path|{
        let path=p.to_string_lossy();
        locust_core::thread_view::folder_caution(&path,home.as_deref(),cfg!(windows),system.as_deref()).is_some()
            || workspace_launch::is_inside_directory(&path,install.as_deref(),cfg!(windows))
            || p.join("resources").join("app.asar").exists()
    };
    let context=NamedFolderContext{current:&scope.folder,is_no_project:&no_project,same:&same_folder,
        windows:cfg!(windows),files:&RealFiles};
    let to=named_folder::project_named_in(&scope.prepared,&context)?;
    // switchFolder keeps a known path's spelling. A moved registry alias
    // must not redirect this message into a different checkout.
    let to=locust_core::folders::same_as(&store,&to).ok().map(PathBuf::from)
        .filter(|known|same_folder(known,&to)).unwrap_or(to);
    let before=native::open_folder_receipt(&store);
    Some(Move{id:locust_core::invariants::unique_nanos(),key:scope.key.clone(),store,from:scope.folder.clone(),to,before,
        from_invented:scope.invented,selection:Default::default(),
        #[cfg(test)] switch_gate:None})
}

/// The actual composer entry. A newer press may supersede a read, but only
/// its exact still-present packet may proceed. Nothing is consumed yet.
pub(super) fn hold(s:&mut State,typed:&str,send_now:bool)->bool{
    let Some(scope)=Scope::current(s,typed,send_now) else{
        s.named_project.resolved=None;
        return false;
    };
    if s.named_project.resolved.as_ref().is_some_and(|r|r.scope==scope){return false;}
    s.named_project.resolved=None;
    if s.named_project.waiting.as_ref()==Some(&scope){return true;}
    let store=s.data.clone().unwrap();
    let home=home_for(s);
    #[cfg(test)]
    let gate=s.named_project.gate.clone();
    s.named_project.job.request(scope.clone(),move |scope|{
        #[cfg(test)]
        if let Some(gate)=gate{gate();}
        read(&scope,store,home)
    });
    s.named_project.waiting=Some(scope);
    true
}
pub(super) fn poll(s:&mut State,tx:&mut Tx)->bool{
    let selected=poll_selection(s);
    let Some(scope)=s.named_project.waiting.as_ref() else{return selected};
    if s.named_project.job.is_pending(){return selected;}
    let send_now=scope.send_now;
    let current=Scope::current(s,s.draft.text.trim(),send_now);
    let scope=s.named_project.waiting.take().unwrap();
    let answer=s.named_project.job.take();
    if current.as_ref()!=Some(&scope){
        // Send was pressed and nothing went: say so in the box it was pressed in, whose words are still there.
        if conversation_draft_key(s).as_deref()!=Some(scope.key.as_str())||s.draft.text.trim().is_empty(){return selected;}
        s.composer_note=Some(CHANGED_WHILE_LOOKING.into());
        return true;
    }
    // A panicked worker has no receipt. Do not send on its behalf.
    let Some(moved)=answer else{return selected};
    s.named_project.resolved=Some(Resolved{scope,moved});
    crate::composer_wiring::submit_composer(s,tx,send_now);
    // A refusal/queue or folder question may prevent dispatch; don't
    // leave a one-use decision available to a different future press.
    s.named_project.resolved=None;
    true
}
pub(super) fn effective_folder(s:&State)->Option<&str>{
    s.named_project.resolved.as_ref()?.moved.as_ref()?.to.to_str()
}
pub(super) fn take_move(s:&mut State)->Option<Move>{
    let moved=s.named_project.resolved.take()?.moved?;
    #[cfg(test)]
    let moved={let mut moved=moved;moved.switch_gate=s.named_project.switch_gate.take();moved};
    s.named_project.active=Some(moved.clone());
    Some(moved)
}
fn same_profile(s:&State,moved:&Move)->bool{
    s.data.as_ref().is_some_and(|store|store.root()==moved.store.root()&&store.electron()==moved.store.electron())
}
/// A real chooser's committed selection supersedes even a choice of the
/// same path: an older refusal cannot put that person's project back.
pub(super) fn folder_revision(s:&State)->u64{s.named_project.folder_revision}

pub(super) fn chosen_folder(s:&mut State){
    s.named_project.active=None;
    s.named_project.folder_revision=s.named_project.folder_revision.wrapping_add(1);
}
/// How many times a folder was chosen, for tests of the places that choose one.
#[cfg(test)]
pub(super) fn folder_choices(s:&State)->u64{s.named_project.folder_revision}
/// Before the worker's switch result is known, a second new Send from the
/// same project's UI could otherwise read a different durable workspace.
pub(super) fn switching(s:&State)->bool{
    s.named_project.active.as_ref().is_some_and(|m|same_profile(s,m)
        && s.home.folder_path.as_deref()==m.from.to_str()
        && matches!(*invariants::lock(&m.selection),Selection::Pending|Selection::Switched))
}
fn poll_selection(s:&mut State)->bool{
    let Some(moved)=s.named_project.active.clone() else{return false};
    if !same_profile(s,&moved){s.named_project.active=None;return false;}
    let (folder,invented)={
        let selection=invariants::lock(&moved.selection);
        match &*selection {
            Selection::Switched | Selection::RollbackFailed(_)
                if s.home.folder_path.as_deref()==moved.from.to_str()=>(&moved.to,false),
            Selection::RolledBack
                if s.home.folder_path.as_deref()==moved.to.to_str()=>(&moved.from,moved.from_invented),
            _=>return false,
        }
    };
    s.home.folder_path=Some(folder.to_string_lossy().into_owned());
    s.home.folder_invented=invented;
    s.folder_question=None;
    crate::thread_view::forget_run_folders();
    refresh_recent(s);
    true
}
pub(super) fn land_move(s:&mut State,moved:&Move,refusal:Option<&str>){
    if !s.named_project.active.as_ref().is_some_and(|active|active.id==moved.id){return;}
    poll_selection(s);
    if let Selection::RollbackFailed(error)=&*invariants::lock(&moved.selection){
        let reason=refusal.unwrap_or("The conversation did not start.");
        s.send_refusals.insert(moved.key.clone(),format!("{reason} Locust could not restore its previous folder. ({error})"));
    }
    s.named_project.active=None;
}

const UNCERTAIN:&str="Your message may already have been sent. Check the conversation before pressing Send again.";
pub(super) fn hold_unknown(s:&mut State,moved:Move,origin:&crate::send_away::Origin){
    let folder=if matches!(*invariants::lock(&moved.selection),Selection::Switched|Selection::RollbackFailed(_)){
        moved.to.clone()
    }else{moved.from.clone()};
    s.named_project.unknown.push(Unknown{id:locust_core::invariants::unique_nanos(),key:origin.draft_key.clone(),
        root:moved.store.root().into(),folder,
        packet:composer::BoxDraft{words:origin.words.clone(),files:origin.files.clone().unwrap_or_default(),why:None}});
}
fn unknown_at(s:&State)->Option<usize>{
    let key=conversation_draft_key(s)?;
    let root=s.data.as_ref()?.root();
    let folder=s.home.folder_path.as_deref().map(Path::new)?;
    s.named_project.unknown.iter().position(|u|u.key==key&&u.root==root&&u.folder==folder)
}
pub(super) fn unknown_here(s:&State)->Option<(&composer::BoxDraft,u128)>{
    let entry=&s.named_project.unknown[unknown_at(s)?];
    Some((&entry.packet,entry.id))
}
pub(super) fn restore(s:&mut State,tx:&mut Tx,id:u128){
    let Some(at)=unknown_at(s) else{return};
    if s.named_project.unknown[at].id!=id{return;}
    let u=s.named_project.unknown.remove(at);
    s.send_refusals.remove(&u.key);
    s.draft.replace_text(composer::Drafts::restored_text(&u.packet.words,&s.draft.text));
    let mut files=u.packet.files;
    composer::drafts::add_unique_files(&mut files,std::mem::take(&mut s.attached));
    s.attached=files;
    s.draft_return_note=Some(UNCERTAIN.into());
    s.draft.focused=true;
    tx.focus_key("composer");
}
#[cfg(test)]
#[path="named_project_send_tests.rs"]
mod tests;
