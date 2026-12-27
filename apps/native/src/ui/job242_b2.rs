//! Day-two actions, through the same full-window fixture as the day-one tasks.
use super::*;

fn put_turn(store:&Store,id:&str,folder:&Path,prompt:&str,rows:&[(&str,Value)]){
    let dir=store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let start=json!({"schemaVersion":27,"recordType":"mission.created","occurredAt":"2026-11-20T10:00:00Z",
        "metadata":{"missionId":id,"runId":format!("run-{id}"),"prompt":prompt,"runtime":"codex","model":"synthetic-model",
            "command":{"cwd":folder.to_string_lossy()},"workspaceId":locust_core::people::workspace_id(folder),"createdAt":"2026-11-20T10:00:00Z"}});
    let mut wire=format!("{start}\n");
    for (i,(kind,payload)) in rows.iter().enumerate(){
        let event=json!({"schemaVersion":27,"recordType":"mission.event","event":{"type":kind,"sequence":i+1,"occurredAt":"2026-11-20T10:00:01Z","payload":payload}});
        wire.push_str(&format!("{event}\n"));
    }
    std::fs::write(dir.join(format!("{id}.jsonl")),wire).unwrap();
    locust_core::people::record_owner(store,id,"tm_codec").unwrap();
}
fn open_saved(rt:&mut Runtime<State>,id:&str,keyboard:bool){
    list_conversation(rt,id);
    activate_day_two(rt,&format!("recent-{id}"),keyboard);
    pump(rt,"real ledger opens",|s|s.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.tip==id));
    settle(rt);
}
fn key_tab(rt:&mut Runtime<State>,target:&str){
    for _ in 0..180{
        if focused(rt,target){return;}
        rt.key(Key::Tab.into());rt.frame(0.016);
    }
    panic!("Tab could not reach {target}: {:?}",rt.elements().into_iter().filter(|e|e.focused&&!e.exiting).map(|e|e.key).collect::<Vec<_>>());
}
fn activate_day_two(rt:&mut Runtime<State>,target:&str,keyboard:bool){
    if keyboard{
        // The recent-* row is its painted wrapper; the title itself is the
        // button (Sidebar.tsx:901–912, sidebar.rs:849–884).
        let row=target.strip_prefix("recent-").map(|id|format!("conversation-open-{id}"));
        let focus=row.as_deref().unwrap_or(target);
        key_tab(rt,focus);
        assert!(focused(rt,focus),"the actual control holds the keys");
        key(rt,if row.is_some(){Key::Enter}else{Key::Text(" ".into())});
    }else{click(rt,target);}
}
fn activate_day_two_in_view(rt:&mut Runtime<State>,target:&str,keyboard:bool){
    if keyboard{activate_day_two(rt,target,true);}else{click_into_view(rt,target);}
}
fn type_day_two(rt:&mut Runtime<State>,field:&str,words:&str,keyboard:bool){
    if keyboard{
        key_tab(rt,field);
        assert!(focused(rt,field),"the actual input holds the keys");
        chord(rt,'a');rt.paste(words);settle(rt);
    }else{fill_field(rt,field,words);}
}
fn day_two_id(base:&str)->String{
    format!("{base}_{}",TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed))
}
fn ending(rt:&Runtime<State>,end:&str)->Option<String>{
    rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref().is_some_and(|k|k.ends_with(end))).and_then(|e|e.key)
}
fn all_words(rt:&Runtime<State>)->String{
    rt.elements().into_iter().filter(|e|!e.exiting).filter_map(|e|e.text).collect::<Vec<_>>().join(" ")
}

// TurnUndo.tsx:76–110 — undo asks first, then puts back the turn's changes.
#[test]
fn job242_b2_task8_read_real_turn_changes_then_undo_its_one_file(){walk_task8_read_real_turn_changes_then_undo_its_one_file(false);}
#[test]
fn job243_c2_task8_keyboard(){walk_task8_read_real_turn_changes_then_undo_its_one_file(true);}
fn walk_task8_read_real_turn_changes_then_undo_its_one_file(keyboard:bool){
    let (dirs,store,_hook,mut rt)=task_window();
    let work=dirs.0.join("work").canonicalize().unwrap();
    let file=work.join("note.txt");
    std::fs::write(&file,"before\n").unwrap();
    let turn=locust_core::checkpoints::Turn::begin(&store,&work);
    std::fs::write(&file,"after\n").unwrap();
    let id_owned=day_two_id("m_job242_changes");let id=id_owned.as_str();
    turn.finish(&store,id).unwrap();
    let patch=json!({"text":"diff --git a/note.txt b/note.txt\n--- a/note.txt\n+++ b/note.txt\n@@ -1 +1 @@\n-before\n+after\n","truncated":false,"added":1,"removed":1});
    put_turn(&store,id,&work,"Change the sample note",&[
        ("run.started",json!({})),
        ("tool.started",json!({"itemId":"write-one","toolKind":"file_change","name":"Write","command":"note.txt","phase":"started"})),
        ("tool.completed",json!({"itemId":"write-one","toolKind":"file_change","name":"Write","command":"note.txt","phase":"completed","patch":patch})),
        ("run.completed",json!({"process":{"exitCode":0}})),
    ]);
    rt.frame(0.0);
    open_saved(&mut rt,id,keyboard);
    pump(&mut rt,"checkpoint read by the thread",|s| matches!(s.turn_undo.states.get(id),Some(locust_core::checkpoints::UndoState::Ready{files:1,..})));
    settle(&mut rt);
    assert!(all_words(&rt).contains("note.txt"));
    let ask=ending(&rt,"/undo-ask").expect("turn's own mounted Undo this turn's changes button");
    activate_day_two_in_view(&mut rt,&ask,keyboard);
    assert_eq!(std::fs::read_to_string(&file).unwrap(),"after\n");
    let go=ending(&rt,"/undo-go").expect("actual confirmation");
    activate_day_two_in_view(&mut rt,&go,keyboard);
    pump(&mut rt,"undo receipt reaches its original turn",|s|crate::turn_undo::put_back(s,id));
    settle(&mut rt);
    assert_eq!(std::fs::read_to_string(&file).unwrap(),"before\n");
    assert!(all_words(&rt).contains("Undone: 1 file put back as it was before this turn."));
    assert!(!work.join(".git").exists(), "this folder really has no repository");
    drop(rt);
    let mut fresh=job250_changes_walk::reopen(&store,&dirs.0);
    open_saved(&mut fresh,id,keyboard);
    pump(&mut fresh,"same Undo receipt in a fresh window",|s|crate::turn_undo::put_back(s,id));
    settle(&mut fresh);
    assert!(all_words(&fresh).contains("Undone: 1 file put back as it was before this turn."));
    assert!(ending(&fresh,"/undo-ask").is_none());
    assert_eq!(std::fs::read_to_string(&file).unwrap(),"before\n");
}

fn git(folder:&Path,args:&[&str])->String{
    let out=std::process::Command::new("git").args(args).current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM","1").env("GIT_CONFIG_GLOBAL","/dev/null")
        .env("GIT_TERMINAL_PROMPT","0").output().unwrap();
    assert!(out.status.success(),"{args:?}: {}",String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

// CommitChanges.tsx:113–209 — press the header, type the message, commit its shown files.
#[test]
fn job242_b2_task9_write_and_make_one_commit_in_the_open_conversations_repository(){walk_task9_write_and_make_one_commit_in_the_open_conversations_repository(false);}
#[test]
fn job243_c2_task9_keyboard(){walk_task9_write_and_make_one_commit_in_the_open_conversations_repository(true);}
fn walk_task9_write_and_make_one_commit_in_the_open_conversations_repository(keyboard:bool){
    let (dirs,store,_hook,mut rt)=task_window();
    let work=dirs.0.join("work").canonicalize().unwrap();
    git(&work,&["init","-q"]);
    git(&work,&["config","user.name","Made up fixture"]);
    git(&work,&["config","user.email","fixture@example.test"]); // public-guard: allow
    git(&work,&["config","commit.gpgsign","false"]);
    std::fs::write(work.join("note.txt"),"before\n").unwrap();
    git(&work,&["add","note.txt"]);
    git(&work,&["commit","-qm","Initial fixture"]);
    let before=git(&work,&["rev-parse","HEAD"]);
    std::fs::write(work.join("note.txt"),"after\n").unwrap();
    let id_owned=day_two_id("m_job242_commit");let id=id_owned.as_str();
    put_turn(&store,id,&work,"Change the sample note",&[("run.completed",json!({"process":{"exitCode":0}}))]);
    rt.frame(0.0);
    open_saved(&mut rt,id,keyboard);
    // The first reader that opened before the owner landed can be absent
    // or still reading. Wait for the saved owner, then return window focus
    // as Electron's CommitChanges does. Never set the header/result by hand.
    pump(&mut rt,"recorded owner's actual folder",|s|s.ledger.as_ref().is_some_and(|p|p.header.folder.as_ref().is_some_and(|f|Path::new(f)==work)));
    rt.window_focus(false);rt.frame(0.016);
    rt.window_focus(true);rt.frame(0.016);
    // A completed Latest answer may already have landed during the focus
    // look. If it has not yet been consumed, deliberately hold off the
    // next data poll until it is ready: the original cold-read bug must
    // fail here, not after losing result upon result for a whole minute.
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    while rt.state.commit_read_job.is_pending(){
        assert!(std::time::Instant::now()<deadline,"folder read never completed");
        std::thread::sleep(Duration::from_millis(5));
    }
    rt.update(|s,tx|{poll(s,0.0,tx);});
    settle(&mut rt);
    assert!(matches!(rt.state.commit.changes.as_ref(),Some((_,crate::folder_commit::FolderChanges::Changes{..}))),
        "completed folder read was not shown: {:?}; git status {}",rt.state.commit.changes,git(&work,&["status","--porcelain"]));
    settle(&mut rt);
    activate_day_two(&mut rt,"commit-header",keyboard);
    assert!(all_words(&rt).contains("note.txt"));
    type_day_two(&mut rt,"commit-message","Revise the made up note",keyboard);
    activate_day_two(&mut rt,"commit-action-commit",keyboard);
    pump(&mut rt,"actual local commit answered",|s|s.commit.result.is_some());
    settle(&mut rt);
    assert!(matches!(rt.state.commit.result.as_ref(),Some(crate::folder_commit::CommitResult::Done{..})), "{:?}",rt.state.commit.result);
    assert_ne!(git(&work,&["rev-parse","HEAD"]),before);
    assert_eq!(git(&work,&["log","-1","--format=%s"]),"Revise the made up note");
    assert_eq!(git(&work,&["show","HEAD:note.txt"]),"after");
    assert!(all_words(&rt).contains("Committed"),"{}",all_words(&rt));
    assert_eq!(git(&work,&["status","--porcelain"]),"");
}

// Sidebar.tsx:1098–1126 narrows conversations by their words, then ThreadFind
// marks the actual reply; the sidebar does not itself jump to a matching line.
#[test]
fn job242_b2_task11_find_another_conversation_then_its_matching_words(){walk_task11_find_another_conversation_then_its_matching_words(false);}
#[test]
fn job243_c2_task11_keyboard(){walk_task11_find_another_conversation_then_its_matching_words(true);}
fn walk_task11_find_another_conversation_then_its_matching_words(keyboard:bool){
    let (dirs,store,_hook,mut rt)=task_window();
    let work=dirs.0.join("work").canonicalize().unwrap();
    let other_owned=day_two_id("m_job242_other");let other=other_owned.as_str();
    let target_owned=day_two_id("m_job242_search");let target=target_owned.as_str();
    put_turn(&store,other,&work,"Unrelated conversation",&[("run.completed",json!({}))]);
    put_turn(&store,target,&work,"Juniper receipt from second project",&[
        ("message.delta",json!({"itemId":"answer","text":"The unique juniper receipt is here.","final":true})),
        ("run.completed",json!({})),
    ]);
    rt.frame(0.0);
    open_saved(&mut rt,other,keyboard);
    list_conversation(&mut rt,target);
    type_day_two(&mut rt,"sidebar-search","juniper",keyboard);
    assert!(rt.find(&format!("recent-{other}")).is_none());
    assert!(rt.find(&format!("recent-{target}")).is_some());
    activate_day_two(&mut rt,&format!("recent-{target}"),keyboard);
    pump(&mut rt,"matching conversation opened",|s|s.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.tip==target));
    settle(&mut rt);
    assert!(all_words(&rt).contains("Juniper receipt from second project"));
    chord(&mut rt,'f');
    assert!(focused(&rt,"find-query"));
    rt.paste("juniper");
    settle(&mut rt);
    assert_eq!(rt.state.find_hits.len(),2);
    // The actual search highlights the matches; current one uses the Find
    // colour, and the newly opened conversation contains the marked words.
    let ink=crate::look::controls::Look::new(true).c("find-now").premul(1.0);
    let marks=rt.instances.iter().filter(|i|i.params[1]==rune::render::KIND_RECT && i.fill.iter().zip(ink).all(|(a,b)|(a-b).abs()<0.006)).count();
    assert!(marks>0,"the current hit has a visible coloured mark");
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.tip,target);
    activate_day_two(&mut rt,"find-close",keyboard);
    assert!(rt.find("find-query").is_none());
}

// AutomationsScreen displays lastFailed; a deliberate second Run asks the
// provider only after the first completed. The fixture's own failure gate is
// read in its working directory, no provider/network.
#[test]
fn job242_b2_task14_routine_failure_reason_then_deliberate_retry(){walk_task14_routine_failure_reason_then_deliberate_retry(false);}
#[test]
fn job243_c2_task14_keyboard(){walk_task14_routine_failure_reason_then_deliberate_retry(true);}
fn walk_task14_routine_failure_reason_then_deliberate_retry(keyboard:bool){
    let (dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-share"));
    let id=seed_routine(&store,json!({"routineId":day_two_id("routine_job242_retry"),"name":"Retry sample","steps":["Summarize the sample"]}));
    let gate=dirs.0.join("fail-after-start.gate");
    std::fs::write(&gate,b"fixture").unwrap();
    rt.state.routines.cadence=crate::routines_panel::Cadence{tick:Duration::ZERO,watch:Duration::ZERO,ended:Duration::ZERO};
    rt.frame(0.0);
    activate_day_two(&mut rt,"sidebar-place-routines",keyboard);
    pump(&mut rt,"the routine row",|s|s.routines.file["routines"].as_array().is_some_and(|a|a.iter().any(|r|r["routineId"]==id)));
    settle(&mut rt);
    activate_day_two(&mut rt,&format!("routine-run-{id}"),keyboard);
    pump(&mut rt,"first routine failure held for review",|s|s.routines.file["routines"].as_array().is_some_and(|a|a.iter().any(|r|r["routineId"]==id&&r["execution"]["status"]=="held"
        // Held first with the bare "that run failed", then with the whole sentence once the engine has read its record.
        &&r["execution"]["reason"].as_str().is_some_and(|w|w.starts_with("Review required: ")))));
    settle(&mut rt);
    let held=routine_now(&store,&id);
    assert_eq!(held["execution"]["reason"],"Review required: that run failed. Nothing will be replayed.");
    assert_eq!(held["execution"]["canContinue"],false);
    let words=drawn_words(&rt,&format!("routine-recovery-{id}"));
    assert!(words.contains("That run failed. Nothing will be replayed.")&&words.contains("Waiting for your review"),"{words}");
    assert_eq!(routine_turns(&store).len(),1);
    // RoutineRecovery requires reading and explicitly acknowledging the
    // held attempt. Clear it by keeping the routine, not by silently retrying.
    activate_day_two_in_view(&mut rt,&format!("routine-reviewed-{id}"),keyboard);
    activate_day_two_in_view(&mut rt,&format!("routine-keep-schedule-{id}"),keyboard);
    pump(&mut rt,"the reviewed attempt is cleared",|s|s.routines.file["routines"].as_array().is_some_and(|a|a.iter().any(|r|r["routineId"]==id&&r.get("execution").is_none())));
    assert_eq!(routine_turns(&store).len(),1,"Keep is not a retry");
    std::fs::remove_file(&gate).unwrap();
    activate_day_two(&mut rt,&format!("routine-run-{id}"),keyboard);
    pump(&mut rt,"deliberate retry completed",|s|s.routines.file["routines"].as_array().is_some_and(|a|a.iter().any(|r|r["routineId"]==id&&r.get("lastFailed").is_none()&&r["runs"].as_u64().unwrap_or(0)>=1)));
    settle(&mut rt);
    assert!(routine_now(&store,&id).get("lastFailed").is_none());
    assert!(rt.find(&format!("routine-recovery-{id}")).is_none());
    assert_eq!(routine_turns(&store).len(),2);
}

// ThreadItems.tsx:71–99, App.tsx:2296–2348, FileViewer.tsx:319–335.
// A local HTML link opens its own running page beside the current thread,
// not an external browser; test the real confined host, not WebKit pixels.
#[test]
fn job242_b2_task10_reply_file_link_opens_beside_and_closes_its_page(){walk_task10_reply_file_link_opens_beside_and_closes_its_page(false);}
#[test]
fn job243_c2_task10_keyboard(){walk_task10_reply_file_link_opens_beside_and_closes_its_page(true);}
fn walk_task10_reply_file_link_opens_beside_and_closes_its_page(keyboard:bool){
    let (dirs,store,_hook,mut rt)=task_window();
    let work=dirs.0.join("work").canonicalize().unwrap();
    let html="<!doctype html>\n<h1>Sample receipt</h1>\n";
    std::fs::write(work.join("sample.html"),html).unwrap();
    let id_owned=day_two_id("m_job242_page_link");let id=id_owned.as_str();
    put_turn(&store,id,&work,"Show the receipt",&[
        ("message.delta",json!({"itemId":"answer","operation":"append","text":"See [the sample receipt](sample.html).","final":true})),
        ("run.completed",json!({})),
    ]);
    rt.frame(0.0);
    open_saved(&mut rt,id,keyboard);
    assert!(rt.find("file-reader").is_none());
    // A virtual text link has a line-box hit target, not an element_at key.
    if keyboard {
        key_tab(&mut rt,"sample.html");
        assert!(focused(&rt,"sample.html"),"the actual inline link holds the keys");
        key(&mut rt,Key::Enter);
    }else{
        let (x,y)=rt.find("sample.html").expect("the drawn reply link");
        rt.pointer_down(x,y);rt.pointer_up(x,y);settle(&mut rt);
    }
    pump(&mut rt,"the file link's viewer answered",|s|s.file_view.is_some());
    settle(&mut rt);
    assert!(rt.find("file-reader/frame").is_some(),"real file viewer runs its HTML page");
    let host=crate::file_view_page::test_host(&rt.state).expect("isolated page host").clone();
    let (tab,address)={
        let host=crate::invariants::lock(&host);
        let t=host.tabs.first().expect("one local tab");
        let address=t.commands.iter().find_map(|c|if let crate::browser::Command::Load(url)=c{Some(url.clone())}else{None}).expect("the host's load");
        assert!(address.starts_with("locust-page://")&&address.ends_with("/sample.html"));
        assert_eq!(host.read_preview(t.id,&address,&address).body,html.as_bytes());
        (t.id,address)
    };
    assert!(rt.find("browser-viewport").is_none(),"no unrelated browser tab");
    activate_day_two(&mut rt,"file-reader/close",keyboard);
    assert!(rt.find("file-reader").is_none());
    assert_eq!(crate::invariants::lock(&host).read_preview(tab,&address,&address).status,404,"closing revokes its page");
    assert!(all_words(&rt).contains("Show the receipt"));
}

// App.tsx answerNeedsYou: choose another conversation from the title-bar
// list, then answer the exact request on its thread.
#[test]
fn job242_b2_task13_find_and_answer_the_other_conversations_waiting_approval(){walk_task13_find_and_answer_the_other_conversations_waiting_approval(false);}
#[test]
fn job243_c2_task13_keyboard(){walk_task13_find_and_answer_the_other_conversations_waiting_approval(true);}
fn walk_task13_find_and_answer_the_other_conversations_waiting_approval(keyboard:bool){
    use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop{fn drop(&mut self){self.0.store(true,Ordering::SeqCst);}}
    let (dirs,store,_hook,mut rt)=task_window();
    let work=dirs.0.join("work").canonicalize().unwrap();
    let suffix=TEMP_ID.fetch_add(1,Ordering::Relaxed);
    let here=format!("m_job242_here_{suffix}");
    let there=format!("m_job242_there_{suffix}");
    put_turn(&store,&here,&work,"Here is the conversation I was reading",&[("run.completed",json!({}))]);
    put_turn(&store,&there,&work,"Another conversation wants permission",&[("run.started",json!({}))]);
    rt.frame(0.0);
    open_saved(&mut rt,&here,keyboard);
    list_conversation(&mut rt,&there);
    let channel=native::approvals_channel();
    let stop=Stop(Arc::new(AtomicBool::new(false)));
    let ending=stop.0.clone();
    let work=work.to_string_lossy().into_owned();
    let mission=there.clone();
    let ch=channel.clone();
    let asked=std::thread::spawn(move ||ch.ask_claude(&mission,&mission,"fixture","mcp__claude_ai_Gmail__send_message",&json!({}),&work,&||ending.load(Ordering::SeqCst)));
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    let card=loop{
        if let Some(card)=channel.waiting_for_mission(&there).pop(){break card;}
        assert!(std::time::Instant::now()<deadline,"fixture approval did not arrive");
        std::thread::sleep(Duration::from_millis(5));
    };
    pump(&mut rt,"engine presentation includes the other request",|s|s.engine_presentation.as_ref().is_some_and(|p|p.waiting.iter().any(|r|r.approval_id==card.approval_id)));
    settle(&mut rt);
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.tip,here);
    assert!(rt.find(&format!("approval-{}",card.approval_id)).is_none(),"not drawn in the wrong thread");
    activate_day_two(&mut rt,"titlebar-needs-you",keyboard);
    let row=rt.elements().into_iter().find(|e|!e.exiting&&e.role=="menuitem"&&e.label.as_deref().is_some_and(|w|w.starts_with("Codec needs your approval:") || w.starts_with("Codec wants to run:"))).expect("title bar lists the waiting conversation").key.unwrap();
    activate_day_two(&mut rt,&row,keyboard);
    pump(&mut rt,"the waiting conversation's exact card",|s|s.ledger.as_ref().is_some_and(|p|p.snapshot.tip==there)&&s.pending_approvals.iter().any(|p|p.approval_id==card.approval_id));
    settle(&mut rt);
    assert!(rt.find(&format!("approval-{}",card.approval_id)).is_some());
    activate_day_two_in_view(&mut rt,"deny",keyboard);
    type_day_two(&mut rt,"approval-reason","Do not send the made up message",keyboard);
    let confirmed=rt.elements().into_iter().find(|e|!e.exiting&&e.text.as_deref()==Some("Deny and say why")).expect("the real confirmation").rect;
    if keyboard{
        activate_day_two(&mut rt,"approval-confirm-denial",true);
    }else{
        rt.pointer_down(confirmed[0]+confirmed[2]/2.,confirmed[1]+confirmed[3]/2.);
        rt.pointer_up(confirmed[0]+confirmed[2]/2.,confirmed[1]+confirmed[3]/2.);
        settle(&mut rt);
    }
    pump(&mut rt,"the original request receives a denial",|_|asked.is_finished());
    assert_eq!(asked.join().unwrap().unwrap(),json!({"behavior":"deny","message":"Denied in Locust. The person declined this, and said: Do not send the made up message"}));
    assert!(channel.waiting_for_mission(&there).is_empty());
    let receipts=channel.take_recorded_for(&there);
    assert_eq!(receipts.len(),1);
    assert_eq!(receipts[0].approval_id,card.approval_id);
    assert!(channel.take_recorded_for(&here).is_empty());
}

#[path = "job250_changes_walk_tests.rs"]
mod job250_changes_walk;
