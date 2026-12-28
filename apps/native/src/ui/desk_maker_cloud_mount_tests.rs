// Electron main/index.ts:6147–6152,6300–6313,6340–6341,6361–6363,6372–6378.
// The real sealed browser route calls the desktop maker factories, not the
// Codespace owner and not a freshly created provider. The fixtures supply
// every command; no real GitHub, Codex, Claude or terminal is involved.
#[test]
fn job224_b_browser_maker_reads_use_the_existing_owners_and_exact_project() {
    use serde_json::json;
    use locust_core::{cloud_task_service::{self,CloudTaskService},cloud_tasks::Ran,
        claude_cloud::{self,ClaudeCloud,CloudPlatform,ClaudeLaunch,GitRan,PseudoTerminalResult}};
    use std::{path::{Path,PathBuf},sync::atomic::{AtomicUsize,Ordering}};
    let (root,store)=temp_store("maker-desk");
    let project=root.0.join("project");let outside=root.0.join("other");
    std::fs::create_dir(&project).unwrap();std::fs::create_dir(&outside).unwrap();
    let project=project.canonicalize().unwrap();let outside=outside.canonicalize().unwrap();
    let task=|id:&str,folder:&Path,url:&str|json!({"taskId":id,"url":url,"runtime":"codex","repo":"fixture/project",
        "branch":"main","prompt":"A fixture task","folder":folder,"createdAt":"2026-01-01T00:00:00Z",
        "status":{"state":"pending"}});
    let session=|id:&str,folder:&Path|json!({"id":id,"startedAt":"2026-01-01T00:00:00Z","prompt":"A fixture session",
        "folder":folder,"sessionId":"session_abcdefgh1234","url":"https://claude.ai/code/session_abcdefgh1234"});
    let task_here=task("task_here",&project,"https://chatgpt.com/codex/tasks/task_here");
    std::fs::write(cloud_task_service::store_path_of(&store),json!([task_here,task("task_other",&outside,"https://chatgpt.com/codex/tasks/task_other")]).to_string()).unwrap();
    let session_here=session("cc_aa",&project);
    std::fs::write(claude_cloud::store_path_of(&store),json!({"sessions":[session_here,session("cc_bb",&outside)]}).to_string()).unwrap();
    let environment=claude_cloud::store_path_of(&store).with_file_name("claude-cloud.json.environments.json");
    std::fs::write(&environment,json!([{"folder":project,"id":"ccpool_fixture"},{"folder":outside,"id":"ccpool_other"}]).to_string()).unwrap();
    locust_core::folders::use_folder(&store,&project,"2026-01-02T00:00:00Z").unwrap();
    locust_core::folders::use_folder(&store,&outside,"2026-01-03T00:00:00Z").unwrap();
    let calls=Arc::new(Mutex::new(Vec::<(Vec<String>,PathBuf)>::new()));
    let teleports=Arc::new(AtomicUsize::new(0));
    let hold=Arc::new(Mutex::new(None::<(std::sync::mpsc::Sender<()>,std::sync::mpsc::Receiver<()>)>));
    let make_codex:crate::cloud_tasks::MakeCodex={
        let (calls,hold,project)=(calls.clone(),hold.clone(),project.clone());
        Arc::new(move |store|{
            let(calls,hold,project)=(calls.clone(),hold.clone(),project.clone());
            CloudTaskService::from_runners(cloud_task_service::store_path_of(store),move|args,cwd|{
                calls.lock().unwrap().push((args.iter().map(|s|s.to_string()).collect(),cwd.to_path_buf()));
                match args {
                    ["cloud","status","task_here"]=>Ok(Ran::ok("[READY] Fixture result")),
                    ["cloud","diff","task_here"]=>{
                        let held=hold.lock().unwrap().take();
                        if let Some((entered,release))=held{
                            entered.send(()).unwrap();release.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
                        }
                        Ok(Ran::ok("diff --git a/f b/f\n+password=synthetic-private-diff\n")) // public-guard: allow
                    },
                    ["cloud","list","--env","fixture/other","--limit","1"]=>Ok(Ran::new(1,"","environment 'fixture/other' not found")),
                    ["cloud","list","--env","fixture/project","--limit","1"]=>Ok(Ran::ok("")),
                    _=>panic!("unexpected maker command: {args:?}"),
                }
            },move|args,cwd|{
                let result=match args{
                    ["remote","get-url","origin"]=>if cwd==project{ "https://github.com/fixture/project" }else{"https://github.com/fixture/other"},
                    ["rev-parse","--abbrev-ref","HEAD"]=>"main",
                    ["rev-list","--count","@{u}..HEAD"]=>"2",
                    ["status","--porcelain"]=>" M file",
                    _=>panic!("unexpected git read: {args:?}"),
                };
                Ok(Ran::ok(result))
            })
        })
    };
    let make_claude:crate::claude_cloud_panel::MakeClaude={
        let (teleports,project)=(teleports.clone(),project.clone());
        Arc::new(move|store,reads|{
            let (teleports,project)=(teleports.clone(),project.clone());
            let git_root=project.join(".git").to_string_lossy().into_owned();
            let worktree=project.join(".claude/worktrees").join(claude_cloud::reading_worktree_name("cc_aa"));
            let home=project.join("fixture-claude-home");

            ClaudeCloud::new(claude_cloud::store_path_of(store),CloudPlatform::Darwin,||Some(ClaudeLaunch{
                discovered_path:"fixture-claude".into(),executable_path:"fixture-claude".into(),prefix_args:vec![],env:None}))
                .with_reads(reads).with_process_env(Vec::new).with_claude_home(home).with_now(||"2026-01-02T00:00:00Z".into())
                .with_git(move|args,cwd,_|{
                    assert!(Path::new(cwd)==project||Path::new(cwd)==worktree);
                    let stdout=match args{
                        ["rev-parse","--path-format=absolute","--git-common-dir"]=>git_root.clone(),
                        ["rev-parse","HEAD"]|["merge-base","HEAD",_]=>"fixture-base".into(),
                        ["diff","--binary",..,_,"HEAD"]=>"diff --git a/f b/f\n+fixture".into(),
                        _=>String::new(),
                    };
                    GitRan{code:0,stdout,stderr:String::new()}
                })
                .with_terminal(move|run|{
                    teleports.fetch_add(1,Ordering::SeqCst);
                    let at=PathBuf::from(run.stop_when_written.as_ref().expect("transcript destination"));
                    std::fs::create_dir_all(&at).unwrap();
                    std::fs::write(at.join("fixture.jsonl"),concat!(
                        r#"{"type":"user","entrypoint":"cli","promptSource":"sdk","remoteSourced":true,"timestamp":"2026-01-01T20:00:01.000Z","message":{"role":"user","content":"Fixture prompt"}}"#,
                        "\n",
                        r#"{"type":"assistant","entrypoint":"cli","timestamp":"2026-01-01T20:00:09.000Z","message":{"role":"assistant","model":"claude-fixture","stop_reason":"end_turn","content":[{"type":"text","text":"Fixture reply."}]}}"#
                    )).unwrap();
                    PseudoTerminalResult::Ok{drawn:"Session resumed".into()}
                })
        })
    };
    let relay=FakeRelay::new();
    let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|{
        s.home.folder_path=Some(project.to_string_lossy().into_owned());s.home.folder_invented=false;
        s.cloud.codex.make=Some(make_codex.clone());s.cloud.make=Some(make_claude);
        // The separate Codespace route is off. Maker calls remain available
        // as in the desktop, but never construct anything during mirror.
        s.phone_anywhere_link.desk_reads.lock().unwrap().cloud_read_enabled=Some(false);
    });
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));let browser=pair_desk_browser(&mut rt,&relay);
    assert!(calls.lock().unwrap().is_empty());assert_eq!(teleports.load(Ordering::SeqCst),0);
    let call=|id:&str,ch:&str,args:serde_json::Value|json!({"kind":"call","id":id,"channel":ch,"args":args.to_string()});
    let send=|rt:&mut rune::Runtime<State>,seq,ids:&[&str],body|{
        desk_frame(&relay,&browser,seq,body);
        pump_until(rt,"maker cloud read",|_|ids.iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    };
    send(&mut rt,1,&["tasks","sessions","env","outside-task","outside-session","extra","invalid"],json!([
        call("tasks","cloud:list",json!([])),call("sessions","claude-cloud:list",json!([])),
        call("env","claude-cloud:environment",json!([])),call("outside-task","cloud:diff",json!(["task_other"])),
        call("outside-session","claude-cloud:check",json!(["cc_bb"])),call("extra","cloud:list",json!(["extra"])),
        call("invalid","cloud:refresh",json!(["../../task_here"]))
    ]));
    let mut public_task=task_here.clone();public_task.as_object_mut().unwrap().remove("folder");
    let mut public_session=session_here.clone();public_session.as_object_mut().unwrap().remove("folder");
    assert_eq!(job219_read_value(&relay,&browser,"tasks"),json!([public_task]));
    assert_eq!(job219_read_value(&relay,&browser,"sessions"),json!([public_session]));
    assert_eq!(job219_read_value(&relay,&browser,"env"),"ccpool_fixture");
    assert_eq!(job219_read_value(&relay,&browser,"outside-task"),json!({"$undefined":true}));
    assert_eq!(job219_read_value(&relay,&browser,"outside-session")["ok"],false);
    assert_eq!(job219_desk_answer(&relay,&browser,"extra").unwrap()["ok"],false);
    assert_eq!(job219_read_value(&relay,&browser,"invalid"),json!({"$undefined":true}));
    assert!(calls.lock().unwrap().is_empty());assert_eq!(teleports.load(Ordering::SeqCst),0);
    send(&mut rt,2,&["where","folders","check"],json!([call("where","cloud:where",json!([])),call("folders","cloud:folders",json!([])),
        call("check","claude-cloud:check",json!(["cc_aa"]))]));
    assert_eq!(job219_read_value(&relay,&browser,"where"),json!({"repo":"fixture/project","branch":"main","unpushed":2,
        "dirty":true,"codexReady":true,"folderName":"project","environment":"ready"}));
    let folders=job219_read_value(&relay,&browser,"folders");
    assert_eq!(folders.as_array().unwrap().len(),2);
    assert_eq!(folders[0]["path"],json!(project));assert_eq!(folders[0]["environment"],"ready");
    assert_eq!(folders[1]["path"],json!(outside));assert_eq!(folders[1]["environment"],"missing");
    let checked=job219_read_value(&relay,&browser,"check");
    assert_eq!(checked["ok"],true);assert_eq!(checked["checkedAt"],"2026-01-02T00:00:00Z");
    assert_eq!(checked["exchanges"][0]["prompt"],"Fixture prompt");
    assert_eq!(checked["exchanges"][0]["answer"],"Fixture reply.");
    assert_eq!(checked["diff"],"diff --git a/f b/f\n+fixture");
    assert_eq!(teleports.load(Ordering::SeqCst),1);
    send(&mut rt,3,&["refresh"],json!([call("refresh","cloud:refresh",json!(["task_here"]))]));
    assert_eq!(job219_read_value(&relay,&browser,"refresh")["status"]["state"],"ready");
    send(&mut rt,4,&["diff"],json!([call("diff","cloud:diff",json!(["task_here"]))]));
    let diff=job219_read_value(&relay,&browser,"diff");
    assert!(diff.as_str().unwrap().contains("diff --git"));
    assert!(!diff.as_str().unwrap().contains("synthetic-private-diff"));
    assert!(calls.lock().unwrap().iter().filter(|(args,_)|args.get(1).is_some_and(|s|s=="status"||s=="diff")).all(|(_,cwd)|cwd==&project));

    // Hold one actual browser diff while the desktop's same maker tries
    // the same task. It must not launch another command. The scope change
    // during the held read must suppress the old project's answer.
    let (entered,waiting)=std::sync::mpsc::channel();let (release,held)=std::sync::mpsc::channel();
    *hold.lock().unwrap()=Some((entered,held));
    desk_frame(&relay,&browser,5,json!([call("stale","cloud:diff",json!(["task_here"]))]));
    let mut started=false;pump_until(&mut rt,"maker held",|_|{started|=waiting.try_recv().is_ok();started});
    let desktop=make_codex(&store).diff("task_here");
    desk_frame(&relay,&browser,6,json!([call("busy-diff","cloud:refresh",json!(["task_here"]))]));
    pump_until(&mut rt,"second maker answer",|_|job219_desk_answer(&relay,&browser,"busy-diff").is_some());
    let busy=job219_desk_answer(&relay,&browser,"busy-diff").unwrap()["ok"].clone();
    rt.update(|s,_|{s.home.folder_path=Some(outside.to_string_lossy().into_owned());mirror_desk(s);});
    release.send(()).unwrap();
    assert!(desktop.is_none(),"same desktop task is already being read");
    assert_eq!(busy,false,"same browser task is already being read");
    pump_until(&mut rt,"stale maker answer",|_|job219_desk_answer(&relay,&browser,"stale").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"stale").unwrap()["ok"],false);
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());mirror_desk(s);});
    // Corrupt stores are not empty maker lists or absent environments.
    std::fs::write(cloud_task_service::store_path_of(&store),"not json").unwrap();
    std::fs::write(claude_cloud::store_path_of(&store),"not json").unwrap();
    std::fs::write(environment,"not json").unwrap();
    send(&mut rt,7,&["bad-tasks","bad-sessions","bad-env"],json!([
        call("bad-tasks","cloud:list",json!([])),call("bad-sessions","claude-cloud:list",json!([])),call("bad-env","claude-cloud:environment",json!([]))]));
    for id in ["bad-tasks","bad-sessions","bad-env"]{assert_eq!(job219_desk_answer(&relay,&browser,id).unwrap()["ok"],false);}
    // Unreadable records, including malformed rows or duplicate identity,
    // must refuse rather than become a seemingly valid list.
    let mut invalid_task=task_here.clone();invalid_task.as_object_mut().unwrap().remove("status");
    std::fs::write(cloud_task_service::store_path_of(&store),json!([invalid_task]).to_string()).unwrap();
    std::fs::write(claude_cloud::store_path_of(&store),json!({"sessions":[session_here,session_here]}).to_string()).unwrap();
    std::fs::write(claude_cloud::store_path_of(&store).with_file_name("claude-cloud.json.environments.json"),
        json!([{"folder":project,"id":"ccpool_fixture"},{"folder":project,"id":"ccpool_other"}]).to_string()).unwrap();
    send(&mut rt,8,&["invalid-task","duplicate-session","duplicate-env"],json!([
        call("invalid-task","cloud:list",json!([])),call("duplicate-session","claude-cloud:list",json!([])),call("duplicate-env","claude-cloud:environment",json!([]))]));
    for id in ["invalid-task","duplicate-session","duplicate-env"]{assert_eq!(job219_desk_answer(&relay,&browser,id).unwrap()["ok"],false);}
    std::fs::write(cloud_task_service::store_path_of(&store),json!([task_here,task_here]).to_string()).unwrap();
    send(&mut rt,9,&["duplicate-task"],json!([call("duplicate-task","cloud:list",json!([]))]));
    assert_eq!(job219_desk_answer(&relay,&browser,"duplicate-task").unwrap()["ok"],false);

    // Known empty is a true empty array; the bad store never gets that answer.
    std::fs::write(cloud_task_service::store_path_of(&store),"[]").unwrap();
    std::fs::write(claude_cloud::store_path_of(&store),r#"{"sessions":[]}"#).unwrap();
    send(&mut rt,10,&["empty-task","empty-session"],json!([call("empty-task","cloud:list",json!([])),call("empty-session","claude-cloud:list",json!([]))]));
    assert_eq!(job219_read_value(&relay,&browser,"empty-task"),json!([]));
    assert_eq!(job219_read_value(&relay,&browser,"empty-session"),json!([]));
    let private=task("task_private",&project,"https://fixture.invalid/task?x=synthetic-private");
    std::fs::write(cloud_task_service::store_path_of(&store),json!([private]).to_string()).unwrap();
    send(&mut rt,11,&["private-url"],json!([call("private-url","cloud:list",json!([]))]));
    let row=&job219_read_value(&relay,&browser,"private-url")[0];
    assert!(row.get("url").is_none());

}
