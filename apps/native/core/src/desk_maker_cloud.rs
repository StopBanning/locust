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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cloud_task_service,cloud_tasks::Ran,claude_cloud::{self,ClaudeLaunch,CloudPlatform,GitRan,PseudoTerminalResult}};
    use std::{path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
    struct Root(PathBuf);
    impl Drop for Root{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    fn fixture()->(Root,Store,PathBuf){
        static N:AtomicU64=AtomicU64::new(0);
        let path=std::env::temp_dir().join(format!("locust-maker-stale-{}-{}",std::process::id(),N.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir_all(path.join("electron")).unwrap();
        std::fs::create_dir_all(path.join("native")).unwrap();
        std::fs::create_dir_all(path.join("project")).unwrap();
        let project=path.join("project").canonicalize().unwrap();
        let store=Store::new(path.join("native"),path.join("electron")).unwrap();
        (Root(path),store,project)
    }
    #[test]
    fn job227_e1_browser_where_refuses_a_failed_repository_read_not_a_missing_repo() {
        let (_root,store,project)=fixture();
        // Every one of these reads can fail to execute while the others
        // still produce valid data. The failed read must not be projected
        // into dirty=false or absent repository/branch/ahead fields.
        for failed in ["remote","rev-parse","rev-list","status"] {
            let read=answer(&store,Some(&project),false,"cloud:where",&[],
                || CloudTaskService::from_runners(cloud_task_service::store_path_of(&store),
                    |_,_| panic!("no cloud command for an unreadable repository"),
                    |args,cwd|{
                        assert_eq!(cwd,project);
                        if args[0]==failed{return Err("fixture Git did not answer".into());}
                        Ok(Ran::ok(match args[0]{
                            "remote"=>"https://github.com/fixture/project",
                            "rev-parse"=>"main","rev-list"=>"2","status"=>"",
                            _=>panic!("unexpected read"),
                        }))
                    }).with_ready(||false),
                ||panic!("no Claude owner for Codex"));
            assert_eq!(read,Err("The project repository could not be read.".into()),"{failed}");
        }
        // A real nonzero exit is not the same as a lost subprocess answer.
        let read=answer(&store,Some(&project),false,"cloud:where",&[],
            ||CloudTaskService::from_runners(cloud_task_service::store_path_of(&store),|_,_|panic!("no cloud command"),
                |_,_|Ok(Ran::new(1,"","not a repository"))).with_ready(||false),
            ||panic!("no Claude owner")).unwrap();
        assert_eq!(read,value(json!({"dirty":false,"codexReady":false,"folderName":"project"})));
    }

    #[test]
    fn job227_e1_browser_claude_check_distinguishes_oversized_change_from_no_change() {
        let (_root,store,project)=fixture();
        let record=json!({"sessions":[{"id":"cc_a","folder":project,"prompt":"Fixture",
            "startedAt":"2026-01-01T00:00:00Z","sessionId":"session_abcdefgh1234"}]});
        std::fs::write(claude_cloud::store_path_of(&store),record.to_string()).unwrap();
        for (size,expected_too_big) in [(0,false),(4*1024*1024+1,true)] {
            let read=answer(&store,Some(&project),false,"claude-cloud:check",&[value(json!("cc_a"))],
                ||panic!("no Codex owner"),|| {
                    let git_root=project.join(".git").to_string_lossy().into_owned();
                    ClaudeCloud::new(claude_cloud::store_path_of(&store),CloudPlatform::Darwin,||Some(ClaudeLaunch{
                        discovered_path:"fixture".into(),executable_path:"fixture".into(),prefix_args:vec![],env:None}))
                        .with_process_env(Vec::new).with_claude_home(project.join("fixture-claude-home"))
                        .with_now(||"2026-01-02T00:00:00Z".into())
                        .with_git(move|args,_,_|GitRan{code:0,stderr:String::new(),stdout:match args{
                            ["rev-parse","--path-format=absolute","--git-common-dir"]=>git_root.clone(),
                            ["rev-parse","HEAD"]|["merge-base","HEAD",_]=>"fixture-base".into(),
                            ["diff","--binary",_,"HEAD"]=>"x".repeat(size),
                            _=>String::new(),
                        }})
                        .with_terminal(|run|{
                            let at=PathBuf::from(run.stop_when_written.as_ref().expect("transcript destination"));
                            std::fs::create_dir_all(&at).unwrap();
                            std::fs::write(at.join("fixture.jsonl"),concat!(
                                r#"{"type":"user","entrypoint":"cli","promptSource":"sdk","remoteSourced":true,"timestamp":"2026-01-01T20:00:01.000Z","message":{"role":"user","content":"Fixture question"}}"#,
                                "\n",
                                r#"{"type":"assistant","entrypoint":"cli","timestamp":"2026-01-01T20:00:09.000Z","message":{"role":"assistant","model":"claude-fixture","stop_reason":"end_turn","content":[{"type":"text","text":"Fixture reply."}]}}"#
                            )).unwrap();
                            PseudoTerminalResult::Ok{drawn:"Session resumed".into()}
                        })
                }).unwrap().to_json_lossy();
            assert_eq!(read["ok"],true,"{read}");
            assert_eq!(read["exchanges"][0]["answer"],"Fixture reply.");
            assert!(read.get("diff").is_none(),"neither no change nor oversized changes yield bytes");
            if expected_too_big {assert_eq!(read["changeTooBig"],true,"the browser must know why the bytes are absent");}
            else {assert!(read.get("changeTooBig").is_none(),"an empty change is not too big");}
        }
    }

    #[test]
    fn job224_b_maker_refresh_diff_and_check_discard_a_changed_record(){
        let(_root,store,project)=fixture();
        let task=|prompt:&str|json!({"taskId":"task_fixture","url":"https://fixture.invalid/task","runtime":"codex","repo":"fixture/project",
            "prompt":prompt,"folder":project,"createdAt":"2026-01-01T00:00:00Z","status":{"state":"pending"}});
        let old=task("Old");let newer=task("New");
        let args=[value(json!("task_fixture"))];
        for (channel,status) in [("cloud:refresh","[READY] A result"),("cloud:refresh","unrecognized status"),("cloud:diff","diff --git a/f b/f")] {
            std::fs::write(cloud_task_service::store_path_of(&store),json!([old]).to_string()).unwrap();
            let read=answer(&store,Some(&project),false,channel,&args,
                ||CloudTaskService::from_runners(cloud_task_service::store_path_of(&store),|_,_|{
                    // The maker response only belongs to the older saved row.
                    // Simulate an external edit in the command's deterministic hook.
                    std::fs::write(cloud_task_service::store_path_of(&store),json!([newer]).to_string()).unwrap();
                    Ok(Ran::ok(status))
                },|_,_|panic!("the task already has a repository")),
                ||panic!("no Claude owner for a Codex task"));
            assert!(read.is_err(),"changed task returned a stale result: {channel}");
            let saved:Value=serde_json::from_str(&std::fs::read_to_string(cloud_task_service::store_path_of(&store)).unwrap()).unwrap();
            assert_eq!(saved,json!([newer]));
        }
        let session=|prompt:&str|json!({"sessions":[{"id":"cc_a","folder":project,"prompt":prompt,
            "startedAt":"2026-01-01T00:00:00Z","sessionId":"session_abcdefgh1234"}]});
        std::fs::write(claude_cloud::store_path_of(&store),session("Old").to_string()).unwrap();
        let read=answer(&store,Some(&project),false,"claude-cloud:check",&[value(json!("cc_a"))],
            ||panic!("no Codex for Claude"),||{
                let git=project.join(".git").to_string_lossy().into_owned();
                ClaudeCloud::new(claude_cloud::store_path_of(&store),CloudPlatform::Darwin,||Some(ClaudeLaunch{
                    discovered_path:"fixture".into(),executable_path:"fixture".into(),prefix_args:vec![],env:None}))
                    .with_git(move|_,_,_|GitRan{code:0,stdout:git.clone(),stderr:String::new()})
                    .with_terminal(|_|{
                        std::fs::write(claude_cloud::store_path_of(&store),session("New").to_string()).unwrap();
                        PseudoTerminalResult::Err
                    })
            });
        assert!(read.is_err(),"changed Claude session returned an older reading");
    }

    #[cfg(unix)]
    #[test]
    fn job224_b_maker_receipt_cannot_follow_a_file_swapped_at_open(){
        let(root,store,project)=fixture();
        let file=cloud_task_service::store_path_of(&store);
        let outside=root.0.join("outside.json");
        let task=|prompt:&str|json!({"taskId":"task_fixture","url":"https://fixture.invalid/task","runtime":"codex","repo":"fixture/project",
            "prompt":prompt,"folder":project,"createdAt":"2026-01-01T00:00:00Z","status":{"state":"pending"}});
        std::fs::write(&file,json!([task("Owned")]).to_string()).unwrap();
        std::fs::write(&outside,json!([task("Outside private words")]).to_string()).unwrap();
        crate::scout::store::CHECKED_BEFORE_OPEN.with(|slot|{
            *slot.borrow_mut()=Some(Box::new({
                let(file,outside)=(file.clone(),outside.clone());
                move||{
                    std::fs::remove_file(&file).unwrap();
                    std::os::unix::fs::symlink(&outside,&file).unwrap();
                }
            }));
        });
        let read=answer(&store,Some(&project),false,"cloud:list",&[],
            ||CloudTaskService::from_runners(file,|_,_|panic!("No maker command"),|_,_|panic!("No Git command")),
            ||panic!("No Claude owner"));
        // A failed mutant must not leave this thread-local hook behind.
        crate::scout::store::CHECKED_BEFORE_OPEN.with(|slot|{let _=slot.borrow_mut().take();});
        assert!(read.is_err(),"a swapped maker receipt must be refused, not read elsewhere");
    }

    #[test]
    fn job224_b_invalid_maker_calls_do_not_construct_either_owner(){
        let(_root,store,project)=fixture();
        for (ch,args) in [("cloud:refresh",vec![value(json!("../task_fixture"))]),("claude-cloud:check",vec![value(json!(""))]),
            ("cloud:diff",vec![value(json!("task_fixture")),value(json!("extra"))]),("cloud:where",vec![value(json!("extra"))])]{
            let _=answer(&store,Some(&project),false,ch,&args,||panic!("invalid call reached Codex"),||panic!("invalid call reached Claude"));
        }
        let missing=project.join("missing");let file=project.join("file");std::fs::write(&file,"fixture").unwrap();
        for (folder,made) in [(None,false),(Some(project.as_path()),true),(Some(Path::new(".")),false),(Some(missing.as_path()),false),(Some(file.as_path()),false)]{
            assert!(answer(&store,folder,made,"cloud:list",&[],||panic!("no project reached Codex"),||panic!("no project reached Claude")).is_err());
        }
    }
}
