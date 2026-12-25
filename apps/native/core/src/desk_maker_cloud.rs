//! The maker cloud products, distinct from CloudService's GitHub Codespaces.
//! Electron index.ts:6143–6152,6300–6313,6321–6324,6340–6341,
//! 6361–6363,6372–6378. Explicit browser reads use the desktop's existing
//! makers, on the desk worker. No start, home, apply or background poll.
use crate::{cloud_task_service::{CloudTaskService,task_to_json},cloud_tasks::{CloudTask,CloudEnvironment},
    claude_cloud::{ClaudeCloud,ClaudeCloudSession,ClaudeCloudReading,session_to_json},
    desk_host::DeskValue,store::Store};
use serde_json::{Value,json};
use std::path::Path;

pub const CHANNELS:&[&str]=&["cloud:where","cloud:folders","cloud:list","cloud:refresh","cloud:diff",
    "claude-cloud:environment","claude-cloud:list","claude-cloud:check"];

const REFUSED:&str="That request was rejected.";
const CLAUDE_REFUSED:&str="That cloud session could not be read.";
fn value(v:Value)->DeskValue{DeskValue::Json(v)}
fn undefined()->DeskValue{DeskValue::Undefined}
fn env(e:CloudEnvironment)->&'static str{match e{CloudEnvironment::Ready=>"ready",CloudEnvironment::Missing=>"missing",CloudEnvironment::Unknown=>"unknown"}}
fn scrub(text:&str)->String{crate::secrets::scrub_secrets(&crate::secrets::redact_secrets(text)).0}
fn safe_url(raw:&str)->bool{
    url::Url::parse(raw).is_ok_and(|u|matches!(u.scheme(),"https"|"http")&&u.has_host()&&u.username().is_empty()&&u.password().is_none()&&u.query().is_none()&&u.fragment().is_none()) &&
        !raw.chars().any(char::is_control)&&scrub(raw)==raw
}
fn public_words(raw:&str)->String{
    static URLS:std::sync::OnceLock<regex::Regex>=std::sync::OnceLock::new();
    let urls=URLS.get_or_init(||regex::Regex::new(r#"(?i)[a-z][a-z0-9+.-]*://[^\s<>"']+"#).expect("url regex"));
    scrub(&urls.replace_all(raw,|caps:&regex::Captures<'_>|if safe_url(&caps[0]){caps[0].to_owned()}else{"[redacted]".into()}))
}
fn scrubbed(v:Value)->Value{
    match v{
        Value::String(s)=>json!(public_words(&s)),
        Value::Array(rows)=>Value::Array(rows.into_iter().map(scrubbed).collect()),
        Value::Object(rows)=>Value::Object(rows.into_iter().map(|(k,v)|(k,scrubbed(v))).collect()),
        v=>v,
    }
}
fn public_row(mut v:Value)->Value{
    if let Some(row)=v.as_object_mut(){
        row.remove("folder");
        if row.get("url").and_then(Value::as_str).is_some_and(|u|!safe_url(u)){row.remove("url");}
    }
    scrubbed(v)
}
fn task(t:CloudTask)->Value{public_row(task_to_json(&t))}
fn session(s:ClaudeCloudSession)->Value{public_row(session_to_json(&s))}
fn reading(r:ClaudeCloudReading)->Value{
    match r{
        ClaudeCloudReading::Err{message}=>json!({"ok":false,"message":public_words(&message)}),
        ClaudeCloudReading::Ok{exchanges,checked_at,diff,change_too_big,note}=>{
            let rows:Vec<_>=exchanges.into_iter().map(|e|{
                let mut r=json!({"prompt":e.prompt,"at":e.at});
                if let Some(answer)=e.answer{r["answer"]=json!(answer);}
                if let Some(model)=e.model{r["model"]=json!(model);}
                r
            }).collect();
            let mut v=json!({"ok":true,"exchanges":rows,"checkedAt":checked_at});
            if let Some(diff)=diff{v["diff"]=json!(diff);}
            if change_too_big{v["changeTooBig"]=json!(true);}
            if let Some(note)=note{v["note"]=json!(note);}
            scrubbed(v)
        }
    }
}
fn valid_id(id:&str)->bool{!id.is_empty()&&id.len()<=160&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-')}
fn folders(store:&Store,codex:&CloudTaskService<'_>)->Result<Value,String>{
    // Electron asks only known, existing, non-install folders, at most 40,
    // then at most 12 GitHub repositories for their actual environments.
    let raw=crate::desk_reads::profile_json(store,crate::folders::FOLDERS_FILE)?.unwrap_or_else(||json!({"schemaVersion":1,"folders":[]}));
    if raw["schemaVersion"]!=1{return Err("The saved folders could not be read.".into());}
    let expected=raw["folders"].as_array().ok_or("The saved folders could not be read.")?.len();
    let mut known=crate::folders::parse_folders(&raw);
    if known.len()!=expected{return Err("The saved folders could not be read.".into());}
    known.sort_by(|a,b|b.last_used_at.cmp(&a.last_used_at));
    let install=crate::workspace_launch::startup_install_directory(std::env::current_exe().ok().as_deref());
    let mut found=Vec::new();
    for row in known.into_iter().filter(|r|Path::new(&r.path).is_dir()&&!crate::workspace_launch::is_inside_directory(&r.path,install.as_deref(),cfg!(windows))).take(40){
        let path=Path::new(&row.path);
        let Some(repo)=codex.desk_repo(path)? else{continue;};
        let environment=codex.environment(&repo,path);
        let rank=match environment{CloudEnvironment::Ready=>0,CloudEnvironment::Unknown=>1,CloudEnvironment::Missing=>2};
        found.push((rank,json!({"id":row.id,"name":row.name,"path":row.path,"repo":repo,"environment":env(environment)})));
        if found.len()==12{break;}
    }
    found.sort_by_key(|(rank,_)|*rank);
    Ok(Value::Array(found.into_iter().map(|(_,v)|scrubbed(v)).collect()))
}

/// Constructors are lazy: malformed calls and missing project authority
/// cannot even look for a CLI. Real makers already own the runners/store.
pub fn answer<'a>(store:&Store,workspace:Option<&Path>,made:bool,channel:&str,args:&[DeskValue],
    codex:impl FnOnce()->CloudTaskService<'a>,claude:impl FnOnce()->ClaudeCloud<'a>)->Result<DeskValue,String>{
    let id=match channel{
        "cloud:refresh"|"cloud:diff"|"claude-cloud:check"=>{
            match args{
                [DeskValue::Json(Value::String(id))] if valid_id(id)=>Some(id.as_str()),
                _=>return Ok(if channel=="claude-cloud:check"{value(json!({"ok":false,"message":CLAUDE_REFUSED}))}else{undefined()}),
            }
        },
        _ if args.is_empty()=>None,
        _=>return Err(REFUSED.into()),
    };
    let folder=workspace.filter(|p|p.is_absolute()&&!made).ok_or("Choose the folder your teammates work in first.")?;
    let folder=folder.canonicalize().map_err(|_|"The project folder could not be read.")?;
    if !folder.is_dir(){return Err("The project folder could not be read.".into());}
    let folder=folder.as_path();
    Ok(match channel{
        "cloud:list"=>value(json!(codex().desk_list(folder)?.into_iter().map(task).collect::<Vec<_>>())),
        "cloud:refresh"=>codex().desk_refresh(folder,id.ok_or(REFUSED)?)?.map(task).map(value).unwrap_or_else(undefined),
        "cloud:diff"=>codex().desk_diff(folder,id.ok_or(REFUSED)?)?.map(|d|value(json!(public_words(&d)))).unwrap_or_else(undefined),
        "cloud:where"=>{
            let c=codex();
            let place=c.desk_where(folder)?;
            let ready=c.codex_ready();
            let mut v=json!({"dirty":place.dirty,"codexReady":ready,"folderName":crate::folders::folder_name(&folder.to_string_lossy())});
            if let Some(repo)=place.repo{
                if ready{v["environment"]=json!(env(c.environment(&repo,folder)));}
                v["repo"]=json!(repo);
            }
            if let Some(branch)=place.branch{v["branch"]=json!(branch);}
            if let Some(n)=place.unpushed{v["unpushed"]=json!(n);}
            value(scrubbed(v))
        },
        "cloud:folders"=>value(folders(store,&codex())?),
        "claude-cloud:list"=>value(json!(claude().desk_list(folder)?.into_iter().map(session).collect::<Vec<_>>())),
        "claude-cloud:environment"=>claude().desk_environment(folder)?.map(|e|value(json!(public_words(&e)))).unwrap_or_else(undefined),
        "claude-cloud:check"=>value(reading(claude().desk_check(folder,id.ok_or(REFUSED)?)?)),
        _=>return Err(REFUSED.into()),
    })
}
