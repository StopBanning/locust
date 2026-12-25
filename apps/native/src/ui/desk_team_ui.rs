//! Land the browser's checked writer receipt in the covered window, through
//! existing reader jobs. A late result belongs to its own profile.
use super::*;
use locust_core::{desk_host::{DeskHandler,DeskValue},groups::ListedGroups,store::Store};
use std::{collections::HashMap,path::PathBuf,sync::{Arc,Mutex}};

#[derive(Clone,PartialEq,Eq)]
struct Profile(PathBuf,PathBuf);
impl Profile{
    fn of(store:&Store)->Self{Self(store.root().into(),store.electron().into())}
}
enum Land{
    Groups(Option<ListedGroups>),
    Rooms,
    Memory,
    Roster,
}
#[derive(Default)]
pub(super) struct Notices{landed:Mutex<Vec<(Profile,Land)>>}
pub(super) type Shared=Arc<Notices>;

pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,desk:crate::desk_reads::Shared,notices:Shared,waker:Option<Waker>){
    for &channel in locust_core::desk_team::CHANNELS{
        let store=store.clone();let desk=desk.clone();let notices=notices.clone();let waker=waker.clone();
        handlers.insert(channel.into(),Arc::new(move|_,args|{
            if channel=="approval-rules:list"{
                return crate::desk_reads::in_scope(&desk,&store,|folder,_,_,_|locust_core::desk_team::answer(&store,folder,channel,args),channel);
            }
            // A write captures its scope before proceeding. Once the write
            // answers, a project switch cannot turn that known receipt into
            // an apparent refusal; it only stops its old UI receipt landing.
            let folder=crate::desk_reads::in_scope(&desk,&store,|folder,_,_,_|Ok(folder.map(|f|f.to_owned())),channel)?;
            let result=locust_core::desk_team::answer(&store,folder.as_deref(),channel,args)?;
            if matches!(&result,DeskValue::Json(v) if v["ok"]==true){
                let land=if channel.starts_with("groups:"){
                    let receipt=locust_core::desk_reads::profile_json(&store,"groups.json").ok().flatten()
                        .and_then(|raw|locust_core::groups::parse_groups_str(&raw.to_string()).ok());
                    Land::Groups(receipt)
                }else if channel.starts_with("rooms:"){Land::Rooms}else{Land::Memory};
                notices.landed.lock().unwrap_or_else(|e|e.into_inner()).push((Profile::of(&store),land));
                if let Some(wake)=&waker{wake();}
            }
            Ok(result)
        }));
    }
}

pub(super) fn poll(s:&mut State,notices:&Shared)->bool{
    let items=std::mem::take(&mut *notices.landed.lock().unwrap_or_else(|e|e.into_inner()));
    let Some(profile)=s.data.as_ref().map(Profile::of)else{return false;};
    let mut changed=false;
    for (scope,land) in items.into_iter().filter(|(scope,_)|scope==&profile){
        match land{
            Land::Groups(Some(receipt))=>{
                s.org.groups=receipt.groups;s.org.members=receipt.members;s.org.left=receipt.left;
                s.org.groups_unreadable=false;changed=true;
            }
            Land::Groups(None)=>{s.org.groups_unreadable=true;changed=true;}
            Land::Rooms if s.rooms.load_job.is_pending()=>{
                // Its already registered completion wake will ask again.
                notices.landed.lock().unwrap_or_else(|e|e.into_inner()).push((scope,Land::Rooms));
            }
            Land::Rooms=>{crate::room_screen::refresh(s);changed=true;}
            Land::Memory=>{crate::people_panel::refresh_memories(s);changed=true;}
            Land::Roster if s.team.is_pending() || s.flight.is_some()=>{
                notices.landed.lock().unwrap_or_else(|e|e.into_inner()).push((scope,Land::Roster));
            }
            Land::Roster=>{crate::load_team(s);changed=true;}
        }
    }
    changed
}

/// Construct the existing reader clients lazily on the call worker, not
/// when the window is painting/restoring the paired link.
pub(super) fn register_extras(handlers:&mut HashMap<String,DeskHandler>,store:Store,desk:crate::desk_reads::Shared,notices:Shared,waker:Option<Waker>){
    let extras=Arc::new(std::sync::OnceLock::<locust_core::desk_team_extra::TeamExtras>::new());
    for &channel in locust_core::desk_team_extra::CHANNELS{
        let store=store.clone();let desk=desk.clone();let notices=notices.clone();let waker=waker.clone();let extras=extras.clone();
        handlers.insert(channel.into(),Arc::new(move|_,args|{
            if matches!(channel,"teammates:create"|"teammates:update"){
                let folder=crate::desk_reads::in_scope(&desk,&store,|folder,_,_,_|Ok(folder.map(|f|f.to_owned())),channel)?;
                let answer=extras.get_or_init(||locust_core::desk_team_extra::TeamExtras::new(store.clone())).answer(folder.as_deref(),channel,args)?;
                if matches!(&answer,DeskValue::Json(v) if v["ok"]==true){
                    notices.landed.lock().unwrap_or_else(|e|e.into_inner()).push((Profile::of(&store),Land::Roster));
                    if let Some(wake)=&waker{wake();}
                }
                Ok(answer)
            }else{
                crate::desk_reads::in_scope(&desk,&store,|folder,_,_,_|extras.get_or_init(||locust_core::desk_team_extra::TeamExtras::new(store.clone())).answer(folder,channel,args),channel)
            }
        }));
    }
}
