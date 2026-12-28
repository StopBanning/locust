#[test]
fn job223_browser_watch_uses_its_project_and_persists_the_exact_url() {
    use serde_json::json;
    use locust_core::folder_commit::{FolderCommits,Network};
    use std::path::{Path,PathBuf};
    const URL:&str="https://github.com/fixture/notes/pull/12";
    const WRONG:&str="https://github.com/fixture/other/pull/13";
    struct Gh { asked:Arc<Mutex<Vec<PathBuf>>> }
    impl Network for Gh {
        fn run(&self,program:&str,args:&[String],folder:&Path)->Result<String,String>{
            assert_eq!(program,"gh");
            match args.first().map(String::as_str){
                Some("auth")=>Ok("signed in".into()),
                Some("pr")=>{
                    self.asked.lock().unwrap().push(folder.to_path_buf());
                    Ok(json!({"isDraft":false,"number":12,"state":"OPEN","statusCheckRollup":[],"url":URL,"title":"Fixture"}).to_string())
                },
                _=>Err("unexpected stand-in call".into())
            }
        }
    }
    let(root,store)=temp_store("desk-watch");
    let project=root.0.join("project");
    std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let other=root.0.join("other");std::fs::create_dir(&other).unwrap();
    let git=|args:&[&str]|{let out=std::process::Command::new("git").args(args).current_dir(&project).output().unwrap();
        assert!(out.status.success(),"{args:?}: {:?}",out.stderr);};
    git(&["init","-q","-b","main"]);
    git(&["config","user.email","fixture@example.invalid"]);
    git(&["config","user.name","Fixture"]);
    std::fs::write(project.join("notes"),"fixture").unwrap();
    git(&["add","."]);git(&["commit","-qm","fixture"]);
    git(&["remote","add","origin","https://github.com/fixture/notes.git"]);
    git(&["checkout","-qb","feature"]);
    let asked=Arc::new(Mutex::new(vec![]));
    #[cfg(unix)] let chosen={let alias=root.0.join("chosen");std::os::unix::fs::symlink(&project,&alias).unwrap();alias};
    #[cfg(not(unix))] let chosen=project.clone();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|{
        s.pr.commits=Arc::new(FolderCommits::new(Box::new(Gh{asked:asked.clone()})));
        s.home.folder_path=Some(chosen.to_string_lossy().into_owned());
        s.home.folder_invented=false;
    });
    click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-watch"}]));
    pump_until(&mut rt,"active browser",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-watch").is_some());
    desk_frame(&relay,&browser,2,json!([
        {"kind":"call","id":"wrong","channel":"folder:pull-request-watch","args":json!([WRONG,true]).to_string()},
        {"kind":"call","id":"watch","channel":"folder:pull-request-watch","args":json!([URL,true]).to_string()}
    ]));
    pump_until(&mut rt,"watched",|_|job219_desk_answer(&relay,&browser,"watch").is_some()&&job219_desk_answer(&relay,&browser,"wrong").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"wrong"),false);
    assert_eq!(job219_read_value(&relay,&browser,"watch"),true);
    assert!(rt.state.pr.watch.watching(URL));
    assert!(rt.state.pr.watch.timer_armed());
    let saved=std::fs::read_to_string(store.root().join("watched_pull_requests.json")).unwrap(); // profile-classified existing file
    assert_eq!(serde_json::from_str::<serde_json::Value>(&saved).unwrap(),json!([{"url":URL,"folder":project}]));
    assert!(asked.lock().unwrap().iter().all(|folder|folder==&project));
    #[cfg(unix)]{
        // A stored canonical folder is a location, not a reusable alias.
        // The replacement still has the same branch/PR, so checking only
        // the URL would otherwise send gh into it.
        pump_until(&mut rt,"first watch look ended",|s|s.pr.watch_out.load(Ordering::SeqCst)==0);
        let before=asked.lock().unwrap().len();
        let moved=root.0.join("moved");
        std::fs::rename(&project,&moved).unwrap();
        std::os::unix::fs::symlink(&moved,&project).unwrap();
        rt.update(|s,_|crate::pull_request_chip::watch_look_now(s));
        pump_until(&mut rt,"replaced watch look ended",|s|s.pr.watch_out.load(Ordering::SeqCst)==0);
        assert_eq!(asked.lock().unwrap().len(),before,"an alias substituted after proof is never followed");
        std::fs::remove_file(&project).unwrap();
        std::fs::rename(&moved,&project).unwrap();
    }
    rt.update(|s,_|{s.home.folder_path=Some(other.to_string_lossy().into_owned());mirror_desk(s);});
    desk_frame(&relay,&browser,3,json!([{"kind":"call","id":"wrong-unwatch","channel":"folder:pull-request-watch","args":json!([URL,false]).to_string()}]));
    pump_until(&mut rt,"wrong unwatch refused",|_|job219_desk_answer(&relay,&browser,"wrong-unwatch").is_some());
    assert!(rt.state.pr.watch.watching(URL),"another project's press may not unwatch this URL");
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());mirror_desk(s);});
    desk_frame(&relay,&browser,4,json!([{"kind":"call","id":"unwatch","channel":"folder:pull-request-watch","args":json!([URL,false]).to_string()}]));
    pump_until(&mut rt,"unwatched",|_|job219_desk_answer(&relay,&browser,"unwatch").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"unwatch"),false);
    assert!(!rt.state.pr.watch.watching(URL));
    assert!(!rt.state.pr.watch.timer_armed());
}
