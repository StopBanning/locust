//! Electron main/index.ts:6385–6392,2087–2097: resolve the remembered ID
//! on the host, switch using the ordinary chooser, answer the folder only
//! after the window has applied and published it. No browser-supplied path.
use super::*;
use locust_core::{desk_host::{DeskHandler,DeskValue}, folders::KnownFolder, store::Store};
use serde_json::{Value,json};
use std::{collections::HashMap,path::PathBuf,sync::{Arc,Mutex,mpsc},time::Duration};

pub(super) const CHANNELS:&[&str]=&["folder:switch"];
#[derive(Clone,PartialEq,Eq)]
struct Origin { root:PathBuf,electron:PathBuf,folder:Option<String>,revision:u64 }
impl Origin {
    fn current(s:&State)->Option<Self>{ let store=s.data.as_ref()?;
        Some(Self{root:store.root().into(),electron:store.electron().into(),folder:s.home.folder_path.clone(),revision:crate::named_project_send::folder_revision(s)}) }
    fn owns(&self,store:&Store)->bool{self.root==store.root()&&self.electron==store.electron()}
}
struct Land { from:Origin, folder:KnownFolder, answer:mpsc::SyncSender<DeskValue> }
#[derive(Default)]
pub(super) struct Lane {
    origin:Option<Origin>,
    landed:Option<Land>,
    after_publish:Option<(mpsc::SyncSender<DeskValue>,DeskValue)>,
    #[cfg(test)]
    pub(super) before_save:Option<Arc<dyn Fn()+Send+Sync>>,
}
pub(super) type Shared=Arc<Mutex<Lane>>;
fn said(message:&str)->DeskValue{DeskValue::Json(json!({"ok":false,"message":message}))}
const CHANGED:&str="The open folder changed. Choose it again.";
const UNKNOWN:&str="The folder change was not confirmed. Check the open folder before trying again.";

fn prepare(store:&Store,args:&[DeskValue])->Result<PathBuf,String>{
    let [DeskValue::Json(Value::String(id))]=args else{return Err("That folder could not be opened.".into())};
    let file=locust_core::desk_reads::profile_json(store,locust_core::folders::FOLDERS_FILE)?
        .ok_or("Locust does not know where that folder is.")?;
    if file["schemaVersion"]!=1{return Err("That folder could not be opened.".into());}
    let rows=file["folders"].as_array().ok_or("That folder could not be opened.")?;
    let mut matched=rows.iter().filter(|row|row["id"].as_str()==Some(id));
    let row=matched.next().ok_or("Locust does not know where that folder is.")?;
    if matched.next().is_some(){return Err("That folder could not be opened.".into());}
    let path=PathBuf::from(row["path"].as_str().ok_or("That folder could not be opened.")?);
    if !path.is_absolute(){return Err("That folder could not be opened.".into());}
    if crate::reference_chips::is_install_folder(&path){return Err("That is where Locust itself is installed. Pick a project folder instead.".into());}
    if !path.is_dir(){return Err(format!("{} is not there any more.",path.display()));}
    Ok(path)
}
fn on_worker(store:&Store,shared:&Shared,args:&[DeskValue],wake:Option<&Waker>)->Result<DeskValue,String>{
    let origin={let lane=shared.lock().unwrap_or_else(|e|e.into_inner());
        // A caller whose earlier reply timed out may still have a window
        // receipt pending. Never overwrite it or begin a second switch.
        if lane.landed.is_some()||lane.after_publish.is_some(){return Err(UNKNOWN.into());}
        lane.origin.clone().filter(|o|o.owns(store)).ok_or(CHANGED)?};
    // Read the durable chooser receipt before the potentially held ID lookup.
    // If the displayed folder already lags a newer choice, do not replace it.
    let before=native::open_folder_receipt(store)?;
    if let Some(value)=locust_core::desk_reads::profile_json(store,"workspace.json")? {
        if value["schemaVersion"]!=1 || value["path"].as_str()!=origin.folder.as_deref(){return Ok(said(CHANGED));}
    }
    let path=match prepare(store,args){Ok(path)=>path,Err(why)=>return Ok(said(&why))};
    #[cfg(test)]
    {let hold=shared.lock().unwrap_or_else(|e|e.into_inner()).before_save.clone();if let Some(hold)=hold{hold();}}
    if shared.lock().unwrap_or_else(|e|e.into_inner()).origin.as_ref()!=Some(&origin){return Ok(said(CHANGED));}
    let now=chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true);
    let folder=match crate::pages::save_project_folder(store,&path,&now,Some(&before)){
        Ok(folder)=>folder,Err(why)=>return Ok(said(&why)),
    };
    let (answer,rx)=mpsc::sync_channel(1);
    { let mut lane=shared.lock().unwrap_or_else(|e|e.into_inner());
      lane.landed=Some(Land{from:origin,folder,answer}); }
    if let Some(wake)=wake{wake();}
    rx.recv_timeout(Duration::from_secs(30)).map_err(|_|UNKNOWN.into())
}
pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,shared:Shared,wake:Option<Waker>){
    handlers.insert(CHANNELS[0].into(),Arc::new(move|_,args|on_worker(&store,&shared,args,wake.as_ref())));
}
/// Reuse the window's normal switch landing. A local chooser that ran
/// meanwhile wins; the old action cannot replace its draft or shown folder.
pub(super) fn poll(s:&mut State,shared:&Shared,tx:&mut Tx)->bool{
    let pending=shared.lock().unwrap_or_else(|e|e.into_inner()).landed.take();
    let Some(Land{from,folder,answer})=pending else{return false;};
    let value=if Origin::current(s).as_ref()==Some(&from) {
        let value=DeskValue::Json(json!({"ok":true,"folder":{"id":folder.id,"path":folder.path,"name":folder.name}}));
        crate::pages::land_project_folder(s,folder,tx);
        value
    }else{said(CHANGED)};
    shared.lock().unwrap_or_else(|e|e.into_inner()).after_publish=Some((answer,value));
    true
}
/// Same end-of-look publication as all desk reads. The accepted promise
/// cannot wake the browser into reading the previous project.
pub(super) fn publish(s:&State,shared:&Shared){
    let reply={let mut lane=shared.lock().unwrap_or_else(|e|e.into_inner());lane.origin=Origin::current(s);lane.after_publish.take()};
    if let Some((answer,value))=reply{let _=answer.send(value);}
}
