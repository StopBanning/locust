//! Calls that belong to this precise window (theme and the queue owner).
//! DeskHost has already admitted the active browser. A worker waits only
//! for this request's own acknowledgement while the window keeps drawing.
use super::*;
use locust_core::{desk_host::{DeskHandler,DeskValue},store::Store,workspace_settings::ThemeChoice};
use serde_json::{Value,json};
use std::sync::{mpsc,atomic::{AtomicU8,Ordering}};
enum Kind { Theme(Option<ThemeChoice>), Queue{workspace:std::path::PathBuf,rows:Value} }
pub(super) struct Call{
    root:std::path::PathBuf,electron:std::path::PathBuf,kind:Kind,
    // 0 waiting, 1 admitted by this owner, 2 expired before admission.
    state:Arc<AtomicU8>,reply:mpsc::Sender<Result<Value,String>>,
}
pub(super) type Shared=Arc<Mutex<Vec<Call>>>;
pub(super) fn register(handlers:&mut std::collections::HashMap<String,DeskHandler>,store:Store,
    desk:crate::desk_reads::Shared,shared:Shared,waker:Option<Waker>){
    for channel in ["appearance:set","queued-messages:write"]{
        let (store,desk,shared,waker)=(store.clone(),desk.clone(),shared.clone(),waker.clone());
        handlers.insert(channel.into(),Arc::new(move|_,args|{
            let workspace=crate::desk_reads::in_scope(&desk,&store,|folder,_,_,_|Ok(folder.map(std::path::Path::to_path_buf)),channel)?;
            let request=match channel{
                "appearance:set"=>Kind::Theme(match args{
                    [DeskValue::Json(v)]=>match v.as_str(){
                        Some("dark")=>Some(ThemeChoice::Dark),Some("light")=>Some(ThemeChoice::Light),
                        Some("system")=>Some(ThemeChoice::System),_=>None},
                    _=>None,
                }),
                _=>{
                    let Some(workspace)=workspace else{return Ok(DeskValue::Json(json!({"ok":false,"message":"Saved messages are unavailable."})));};
                    let [DeskValue::Json(rows)]=args else{return Ok(DeskValue::Json(json!({"ok":false,"message":"This queue change was not saved. Your queued messages are still here; try again."})));};
                    Kind::Queue{workspace,rows:rows.clone()}
                }
            };
            let (send,received)=mpsc::channel();
            let state=Arc::new(AtomicU8::new(0));
            {
                let mut list=shared.lock().unwrap_or_else(|e|e.into_inner());
                if list.len()>=16{return Err("Locust has not answered the earlier request.".into());}
                list.push(Call{root:store.root().into(),electron:store.electron().into(),kind:request,state:state.clone(),reply:send});
            }
            if let Some(wake)=&waker{wake();}
            match received.recv_timeout(std::time::Duration::from_secs(30)){
                Ok(reply)=>reply.map(DeskValue::Json),
                Err(_)=>{
                    let _=state.compare_exchange(0,2,Ordering::AcqRel,Ordering::Acquire);
                    Err("The request could not be confirmed. Check Locust on your computer before trying again.".into())
                }
            }
        }));
    }
}
pub(super) fn poll(s:&mut State,shared:&Shared)->bool{
    let calls=std::mem::take(&mut *shared.lock().unwrap_or_else(|e|e.into_inner()));
    let mut changed=false;
    for call in calls{
        if call.state.compare_exchange(0,1,Ordering::AcqRel,Ordering::Acquire).is_err(){continue;}
        if !s.data.as_ref().is_some_and(|store|store.root()==call.root&&store.electron()==call.electron){
            let _=call.reply.send(Err("The profile changed before that request was made.".into()));continue;
        }
        match call.kind{
            Kind::Theme(theme)=>{
                if let Some(theme)=theme{
                    if theme==ThemeChoice::System&&s.phone_anywhere_link.desk_system_dark.get().is_none(){
                        let _=call.reply.send(Err("The computer's appearance is not known yet.".into()));continue;
                    }
                    // Its answer is the save's own: a browser told before it hears of a theme that never landed.
                    let reply=call.reply;
                    crate::settings_panel::set_theme_then(s,theme,Arc::new(move|s,saved|{
                        let _=reply.send(saved.and_then(|()|super::current_appearance(s).map(super::appearance_json)
                            .ok_or("The computer's appearance is not known yet.".into())));
                    }));
                    changed=true;
                    continue;
                }
                let answer=super::current_appearance(s).map(super::appearance_json)
                    .ok_or("The computer's appearance is not known yet.".into());
                let _=call.reply.send(answer);
            }
            Kind::Queue{workspace,rows}=>{
                if s.home.folder_path.as_deref().map(std::path::Path::new)!=Some(workspace.as_path()){
                    let _=call.reply.send(Err("The project changed before that queue was saved.".into()));continue;
                }
                changed|=crate::composer_wiring::desk_append(s,workspace,rows,call.reply);
            }
        }
    }
    changed
}
