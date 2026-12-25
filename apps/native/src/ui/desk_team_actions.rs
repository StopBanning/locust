//! Browser Team removal goes through the actual desktop Team worker.
//! The browser already holds DeskHost's existing active-browser authority.
use super::*;
use locust_core::{desk_host::{DeskHandler,DeskValue},store::Store};
use serde_json::{json,Value};
use std::{collections::HashMap,path::PathBuf,sync::{Arc,Mutex}};

pub(super) const CHANNELS:&[&str]=&["teammates:remove"];
#[derive(Clone,PartialEq,Eq)]
struct Profile{root:PathBuf,electron:PathBuf}
impl Profile {fn of(store:&Store)->Self {Self{root:store.root().to_owned(),electron:store.electron().to_owned()}}}
struct Removed{scope:Profile,id:String,own:bool}
#[derive(Default)]
pub(super) struct Changes {
    removed:Mutex<Vec<Removed>>,
    removal:Mutex<()>,
}
pub(super) type Shared=Arc<Changes>;
fn refused()->DeskValue {DeskValue::Json(json!({"ok":false,"error":{"code":"TEAMMATE_REJECTED","message":"That teammate could not be removed."}}))}
/// main/index.ts:7432–7450; App.tsx:7134–7163.
/// The request worker does the real write and returns its own receipt,
/// independently of any movement on the covered window.
pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,
    desk:crate::desk_reads::Shared,changes:Shared,wake:Option<Waker>){
    handlers.insert("teammates:remove".into(),Arc::new(move|_,args|{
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
    for receipt in removed.into_iter().filter(|r|r.scope==scope) {
        crate::people_panel::apply_desk_removal(s,&receipt.id,receipt.own);
        changed=true;
    }
    changed
}
