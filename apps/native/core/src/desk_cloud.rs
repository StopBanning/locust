//! Electron main/index.ts:6184–6210,6254; cloud-turns.ts:323–333,
//! 498–516,626–647. The paired browser asks the existing cloud owner, never
//! prepares or starts a computer. Its project and ledger authority are
//! checked on the desk worker; the owner rechecks the same source on the
//! exact cloud receipt it uses.
use crate::{
    cloud_service::{DeskRead,Reply,Request,OFF_REASON},
    cloud_turns::{CloudComputerError,CloudComputerReading,CloudFolder,CloudComputerListing,CloudComputerState,PublicCloudTurn,CloudPullRequest,cloud_state_of},
    desk_host::DeskValue,engine_api::EngineApi,store::Store
};
use serde_json::{Value,json};
use std::{path::{Path,PathBuf},sync::{Arc,mpsc},time::{Duration,Instant}};

pub const CHANNELS:&[&str]=&["cloud-computer:folder","cloud-computer:list","cloud-turn:list","cloud-turn:patch"];
const UNKNOWN:&str="Locust could not read that cloud computer answer.";
const OUTSIDE:&str="That cloud turn is not in this folder.";

fn value(v:Value)->DeskValue{DeskValue::Json(v)}
fn refusal(message:&str,permission:bool,not_on_github:bool)->DeskValue{
    let mut answer=json!({"ok":false,"message":scrub(message)});
    if permission{answer["permission"]=json!(true);}
    if not_on_github{answer["notOnGitHub"]=json!(true);}
    value(answer)
}
fn computer(c:CloudComputerReading)->Value{
    let space=c.computer;
    let state=match cloud_state_of(&space.state){CloudComputerState::Available=>"available",CloudComputerState::Starting=>"starting",CloudComputerState::Stopped=>"stopped",CloudComputerState::Other=>"other"};
    let mut out=json!({"name":space.name,"repo":space.repository,"state":state});
    if let Some(at)=space.last_used_at{out["lastUsedAt"]=json!(at);}
    if !c.agents.is_empty(){out["agents"]=Value::Object(c.agents.into_iter().filter(|(agent,_)|matches!(agent.as_str(),"codex"|"claude")).map(|(agent,state)|(agent,json!(state.as_str()))).collect());}
    if let Some(hours)=c.hours_this_month{out["hoursThisMonth"]=json!(hours);}
    out
}
fn folder(f:CloudFolder)->Value{
    let mut v=json!({"ok":true,"repo":f.repo});
    if let Some(branch)=f.branch{v["branch"]=json!(branch);}
    if let Some(c)=f.computer{v["computer"]=computer(c);}
    v
}
fn listing(l:CloudComputerListing)->Value{
    let mut v=json!({"ok":true,"computers":l.computers.into_iter().map(computer).collect::<Vec<_>>()});
    if let Some(u)=l.usage{
        let mut r=json!({"hours":u.hours});
        if let Some(since)=u.since{r["since"]=json!(since);}
        v["use"]=r;
    }
    v
}
fn pr(p:CloudPullRequest)->Result<Value,String>{
    let parsed=crate::pull_requests::github_link_of(&p.url).ok_or(UNKNOWN)?;
    if parsed.kind!=crate::pull_requests::GitHubLinkKind::Pull||parsed.address.number!=p.number
        ||p.url!=format!("https://github.com/{}/{}/pull/{}",parsed.address.owner,parsed.address.repo,p.number){return Err(UNKNOWN.into());}
    let mut out=json!({"number":p.number,"url":p.url});
    if let Some(into)=p.into{out["into"]=json!(into);}
    Ok(out)
}
fn turn(t:PublicCloudTurn)->Result<Value,String>{
    let mut out=json!({"missionId":t.mission_id,"codespace":t.codespace,"repo":t.repo,"taskId":t.task_id,"state":t.state.as_str()});
    if let Some(branch)=t.branch{out["branch"]=json!(branch);}
    if let Some(files)=t.files{
        let mut projected=Vec::new();
        for f in files{
            if f.path.is_empty()||f.path.contains(['\0','\\'])||!Path::new(&f.path).components().all(|part|matches!(part,std::path::Component::Normal(_))){
                return Err(UNKNOWN.into());
            }
            let mut row=json!({"path":f.path,"added":f.added,"removed":f.removed});
            if f.binary{row["binary"]=json!(true);}
            projected.push(row);
        }
        out["files"]=json!(projected);
    }
    if let Some(at)=t.applied_at{out["appliedAt"]=json!(at);}
    if let Some(problem)=t.problem{out["problem"]=json!(scrub(&problem));}
    if let Some(p)=t.pull_request{out["pullRequest"]=pr(p)?;}
    if let Some(p)=t.open_pull_request{out["openPullRequest"]=pr(p)?;}
    if let Some(o)=t.outcome{out["outcome"]=json!(o.as_str());}
    Ok(out)
}

/// Explicit fields only, not a serialized native engine object. An identity
/// or note containing a recognized secret is never passed to the browser.
fn scrub(text:&str)->String{crate::secrets::scrub_secrets(&crate::secrets::redact_secrets(text)).0}
fn scrubbed(v:Value)->Value{
    match v{
        Value::String(s)=>json!(scrub(&s)),
        Value::Array(rows)=>Value::Array(rows.into_iter().map(scrubbed).collect()),
        Value::Object(rows)=>Value::Object(rows.into_iter().map(|(k,v)|(k,scrubbed(v))).collect()),
        v=>v,
    }
}
fn checked_folder(workspace:Option<&Path>,made:bool)->Result<PathBuf,String>{
    let folder=workspace.filter(|p|p.is_absolute()&&!made).ok_or("Choose the folder your teammates work in first.")?;
    let real=folder.canonicalize().map_err(|_| "The project folder could not be read.")?;
    if !real.is_dir(){return Err("The project folder could not be read.".into());}
    Ok(real)
}

fn mission_id(id:&str)->bool{
    id.strip_prefix("mission_").is_some_and(|tail|(1..=80).contains(&tail.len())
        &&tail.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-'))
}
fn authorize_missions(store:&Store,folder:&Path,ids:&[String])->Result<(),String>{
    if ids.is_empty(){return Ok(());}
    let (paths,_)=crate::desk_history::paths(store).map_err(|_| OUTSIDE)?;
    let expected=crate::people::workspace_id(folder);
    for id in ids{
        let path=paths.get(id).ok_or(OUTSIDE)?;
        // This is the same plain-ledger authority as desk history, without
        // permitting a raw file argument or a hidden panel record.
        if !std::fs::symlink_metadata(path).is_ok_and(|m|m.is_file()){return Err(OUTSIDE.into());}
        let recorded=crate::ledger::read_ledger(path).map_err(|_|OUTSIDE)?;
        if recorded.unreadable||!recorded.issues.is_empty(){return Err(OUTSIDE.into());}
        let meta=&recorded.records.first().ok_or(OUTSIDE)?["metadata"];
        if meta["missionId"]!=id.as_str()||meta["workspaceId"]!=expected||crate::panel_runs::is_hidden(meta["startedBy"]["kind"].as_str()){
            return Err(OUTSIDE.into());
        }
    }
    Ok(())
}

fn ask(engine:&dyn EngineApi,request:DeskRead)->Result<Result<Reply,CloudComputerError>,String>{
    let ticket=engine.cloud_request(Request::DeskRead(request))?;
    let (wake,ready)=mpsc::sync_channel(1);
    ticket.on_answer(Arc::new(move||{let _=wake.try_send(());}));
    let deadline=Instant::now()+Duration::from_secs(180);
    loop{
        if let Some(reply)=ticket.poll(){return Ok(reply);}
        ready.recv_timeout(deadline.saturating_duration_since(Instant::now())).map_err(|_|UNKNOWN)?;
    }
}
fn projected(channel:&str,reply:Result<Reply,CloudComputerError>,ids:&[String])->Result<DeskValue,String>{
    let reply=match reply{
        Ok(answer)=>answer,
        Err(error)=>{
            let permission=matches!(error,CloudComputerError::Permission(_));
            let not_on_github=matches!(error,CloudComputerError::NotOnGitHub(_))&&channel=="cloud-computer:folder";
            let words=error.words();
            if channel.starts_with("cloud-computer:"){return Ok(refusal(&words,permission,not_on_github));}
            return Err(scrub(&words));
        }
    };
    match (channel,reply){
        ("cloud-computer:list",Reply::Computers(l))=>Ok(value(scrubbed(listing(l)))),
        ("cloud-computer:folder",Reply::Folder(f))=>Ok(value(scrubbed(folder(f)))),
        ("cloud-turn:list",Reply::Turns(rows))=>{
            if rows.iter().any(|r|!ids.contains(&r.mission_id)){return Err(UNKNOWN.into());}
            Ok(value(scrubbed(json!(rows.into_iter().map(turn).collect::<Result<Vec<_>,_>>()?))))
        }
        ("cloud-turn:patch",Reply::Patch(Some(patch)))=>Ok(value(json!(scrub(&patch)))),
        ("cloud-turn:patch",Reply::Patch(None))=>Ok(DeskValue::Undefined),
        _=>Err(UNKNOWN.into())
    }
}

pub fn answer(on:bool,store:&Store,workspace:Option<&Path>,made:bool,engine:&dyn EngineApi,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
    // Off is first: not even a store or workspace read or engine request.
    if !on{
        return if channel.starts_with("cloud-computer:"){Ok(refusal(OFF_REASON,false,false))}else{Err(OFF_REASON.into())};
    }
    let mut ids=Vec::new();
    let mut checked=None;
    let request=match channel{
        "cloud-computer:list" if args.is_empty()=>DeskRead::Computers,
        "cloud-computer:folder" if args.is_empty()=>{
            let real=checked_folder(workspace,made)?;checked=Some(real.clone());DeskRead::Folder(real)
        }
        "cloud-turn:list"=>{
            let [DeskValue::Json(Value::Array(rows))]=args else{return Err(UNKNOWN.into());};
            ids=rows.iter().filter_map(Value::as_str).filter(|id|mission_id(id)).take(200).map(str::to_owned).collect();
            let real=checked_folder(workspace,made)?;
            authorize_missions(store,&real,&ids)?;checked=Some(real.clone());
            DeskRead::Turns{folder:real,ids:ids.clone()}
        }
        "cloud-turn:patch"=>{
            let [DeskValue::Json(Value::String(id))]=args else{return Ok(DeskValue::Undefined);};
            if !mission_id(id){return Ok(DeskValue::Undefined);}
            let real=checked_folder(workspace,made)?;
            ids.push(id.clone());authorize_missions(store,&real,&ids)?;checked=Some(real.clone());
            DeskRead::Patch{folder:real,id:id.clone()}
        }
        _=>return Err(UNKNOWN.into())
    };
    let received=ask(engine,request)?;
    if let Some(real)=checked{
        if checked_folder(workspace,made)?!=real{return Err("The open folder changed. Choose it again.".into());}
    }
    projected(channel,received,&ids)
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::cloud_turns::{CloudTurnState,CloudChangeFile};
    fn sample()->PublicCloudTurn{
        PublicCloudTurn{mission_id:"mission_fixture".into(),codespace:"owned-space".into(),repo:"example/fixture".into(),
            task_id:"t_abcdef".into(),state:CloudTurnState::There,branch:None,files:None,applied_at:None,problem:None,
            pull_request:None,open_pull_request:None,outcome:None}
    }
    #[test]
    fn job223_f_cloud_projection_refuses_unasked_turns_private_paths_and_authenticated_urls(){
        assert!(projected("cloud-turn:list",Ok(Reply::Turns(vec![sample()])),&["mission_other".into()]).is_err());
        let mut t=sample();t.files=Some(vec![CloudChangeFile{path:"/home/fixture/private".into(),added:0,removed:0,binary:false}]);
        assert!(turn(t).is_err());
        let mut t=sample();t.open_pull_request=Some(CloudPullRequest{number:12,url:"https://github.com/example/fixture/pull/12?token=invented".into(),into:None}); // public-guard: allow
        assert!(turn(t).is_err());
    }
}
