//! Two local browser calls, routed to the same worker sources as the
//! Usage and Room screens. Never create a second room or Scout host.
use super::*;
use locust_core::{desk_host::DeskHandler, store::Store};
use std::{collections::HashMap,path::PathBuf,sync::{Arc,Mutex}};
#[derive(Clone,PartialEq,Eq)]
struct Profile {root:PathBuf,electron:PathBuf}
impl Profile {fn of(store:&Store)->Self {Self{root:store.root().to_owned(),electron:store.electron().to_owned()}}}
#[derive(Default)]
pub(super) struct Changed {rooms:Mutex<Vec<Profile>>}
pub(super) type Shared=Arc<Changed>;

pub(super) fn register(handlers:&mut HashMap<String,DeskHandler>,store:Store,
    desk:crate::desk_reads::Shared,changed:Shared,wake:Option<Waker>) {
    for &channel in locust_core::desk_local_extras::CHANNELS {
        let store=store.clone();let desk=desk.clone();let changed=changed.clone();let wake=wake.clone();
        handlers.insert(channel.to_owned(),Arc::new(move|_,args|{
            if channel=="usage:read" {
                return crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|Ok(locust_core::desk_local_extras::usage_read(&store,args)),channel);
            }
            // Capture the profile, then return the outcome to this exact
            // request: a changed view is not a refusal of a finished write.
            crate::desk_reads::in_scope(&desk,&store,|_,_,_,_|Ok(()),channel)?;
            let (answer,written)=locust_core::desk_local_extras::room_task(&store,args);
            if written {
                changed.rooms.lock().unwrap_or_else(|e|e.into_inner()).push(Profile::of(&store));
                if let Some(wake)=&wake{wake();}
            }
            Ok(answer)
        }));
    }
}

pub(super) fn poll(s:&mut State,changed:&Shared)->bool {
    let Some(scope)=s.data.as_ref().map(Profile::of) else {
        changed.rooms.lock().unwrap_or_else(|e|e.into_inner()).clear();return false
    };
    // The existing desktop's own room actions can finish with an older
    // snapshot after our write. Hold this one invalidation until they land,
    // then cancel any older READER and let the established reader catch up.
    // Their own worker's answer already wakes the window.
    let mut rooms=changed.rooms.lock().unwrap_or_else(|e|e.into_inner());
    rooms.retain(|profile|profile==&scope);
    if rooms.is_empty()||s.rooms.action_job.is_pending()||s.rooms.change_job.is_pending(){return false;}
    rooms.clear();drop(rooms);
    s.rooms.load_job.cancel();
    crate::room_screen::refresh(s);
    true
}
