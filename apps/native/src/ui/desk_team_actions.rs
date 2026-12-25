//! Browser Team removal goes through the actual desktop Team worker.
//! The browser already holds DeskHost's existing active-browser authority.
use super::*;
use locust_core::{desk_host::{DeskHandler,DeskValue},store::Store};
use serde_json::{json,Value};
use std::{collections::HashMap,path::PathBuf,sync::{Arc,Mutex}};

pub(super) const CHANNELS:&[&str]=&["teammates:remove","scout:notes","scout:edit-post","rooms:post"];
#[derive(Clone,PartialEq,Eq)]
struct Profile{root:PathBuf,electron:PathBuf}
impl Profile {fn of(store:&Store)->Self {Self{root:store.root().to_owned(),electron:store.electron().to_owned()}}}
struct Removed{scope:Profile,id:String,own:bool}
#[derive(Default)]
pub(super) struct Changes {
    removed:Mutex<Vec<Removed>>,
    removal:Mutex<()>,
    room_posts:Mutex<Vec<Profile>>,
    scout:Mutex<Option<(Profile,std::sync::Weak<locust_core::scout::host::ScoutHost>)>>,
}
pub(super) type Shared=Arc<Changes>;
fn refused()->DeskValue {DeskValue::Json(json!({"ok":false,"error":{"code":"TEAMMATE_REJECTED","message":"That teammate could not be removed."}}))}
/// main/index.ts:7432–7450; App.tsx:7134–7163.
/// The request worker does the real write and returns its own receipt,
/// independently of any movement on the covered window.
/// Only the window's already-owned Scout may answer a browser. Hold a
/// weak receipt: replacing the desktop profile never keeps its host alive.
pub(super) fn publish(s:&State,changes:&Shared){
    let current=s.data.as_ref().and_then(|store|{
        (s.scout.host_root.as_deref()==Some(store.root())).then(||s.scout.host.as_ref()).flatten()
            .map(|host|(Profile::of(store),Arc::downgrade(host)))
    });
    *changes.scout.lock().unwrap_or_else(|e|e.into_inner())=current;
}

pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,
    desk:crate::desk_reads::Shared,changes:Shared,wake:Option<Waker>){
    for &channel in CHANNELS.iter().filter(|channel|channel.starts_with("scout:")) {
        let store=store.clone();let desk=desk.clone();let changes=changes.clone();let wake=wake.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|{
            crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|Ok(()),channel)?;
            let host=changes.scout.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
                .filter(|(scope,_)|scope==&Profile::of(&store)).and_then(|(_,host)|host.upgrade())
                .ok_or("Scout’s record is not available yet.")?;
            // No look, fix, schedule, relay or provider call; the real kept
            // state owner writes local notes or unposted text only.
            let state=match (channel,args) {
                ("scout:notes",[DeskValue::Json(Value::String(text))])=>host.scout.save_notes_checked(text)?,
                ("scout:edit-post",[DeskValue::Json(Value::String(id)),DeskValue::Json(Value::String(text))])=>host.scout.edit_post_checked(id,text)?,
                _=>return Err("Scout could not read that request.".into()),
            };
            if let Some(wake)=&wake{wake();}
            Ok(DeskValue::Json(state.to_json()))
        }));
    }
    {
        let store=store.clone();let desk=desk.clone();let changes=changes.clone();let wake=wake.clone();
        handlers.insert("rooms:post".into(),Arc::new(move|_,args|{
            let workspace=crate::desk_reads::in_scope(&desk,&store,|folder,_,_,_|Ok(folder.map(std::path::Path::to_owned)),"rooms:post")?;
            #[cfg(test)]
            let stand_in=desk.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone();
            #[cfg(test)]
            let engine:&dyn locust_core::engine_api::EngineApi=match &stand_in{Some(engine)=>engine.as_ref(),None=>locust_core::engine_api::api()};
            #[cfg(not(test))]
            let engine=locust_core::engine_api::api();
            let (answer,refresh)=locust_core::rooms::desk_post(&store,workspace.as_deref(),engine,args);
            if refresh{
                changes.room_posts.lock().unwrap_or_else(|e|e.into_inner()).push(Profile::of(&store));
                if let Some(wake)=&wake{wake();}
            }
            answer
        }));
    }
    handlers.insert(CHANNELS[0].into(),Arc::new(move|_,args|{
        let [DeskValue::Json(Value::String(id))]=args else{return Ok(refused())};
        if !locust_core::ledger::safe_id(id){return Ok(refused());}
        let _removal=changes.removal.lock().unwrap_or_else(|e|e.into_inner());
        crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|Ok(()),"teammates:remove")?;
        #[cfg(test)]
        let stand_in=desk.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone();
        #[cfg(not(test))]
        let stand_in=None;
        let Ok(own)=crate::people_panel::remove_on_disk(&store,id,false,stand_in) else{return Ok(refused());};
        changes.removed.lock().unwrap_or_else(|e|e.into_inner()).push(Removed{scope:Profile::of(&store),id:id.clone(),own});
        if let Some(wake)=&wake{wake();}
        Ok(DeskValue::Json(json!({"ok":true,"data":{}})))
    }));
}
pub(super) fn poll(s:&mut State,changes:&Shared)->bool {
    let removed=std::mem::take(&mut *changes.removed.lock().unwrap_or_else(|e|e.into_inner()));
    let Some(scope)=s.data.as_ref().map(Profile::of) else{return false};
    let mut changed=false;
    let mut room_posts=changes.room_posts.lock().unwrap_or_else(|e|e.into_inner());
    room_posts.retain(|profile|profile==&scope);
    if !room_posts.is_empty() && !s.rooms.action_job.is_pending() && !s.rooms.change_job.is_pending(){
        room_posts.clear();drop(room_posts);
        s.rooms.load_job.cancel();
        crate::room_screen::refresh(s);changed=true;
    } else {drop(room_posts);}
    for receipt in removed.into_iter().filter(|r|r.scope==scope) {
        crate::people_panel::apply_desk_removal(s,&receipt.id,receipt.own);
        changed=true;
    }
    changed
}
