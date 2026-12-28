//! Job 250 B3: actual Changes and Commit entry points, a fresh window on the same profile,
//! local throwaway repositories and the existing synthetic native runtime.
use super::*;

#[inline(never)]
pub(super) fn reopen(store:&Store, root:&Path)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(state_on(store,root),view,(1400.0,1000.0),Env::new(true,1.0)));
    rt.on_key=Some(crate::on_key);
    rt.frame(0.0);
    rt
}
fn repository(work:&Path){
    git(work,&["init","-q","-b","main"]);
    git(work,&["config","user.name","Made up fixture"]);
    git(work,&["config","user.email","fixture@example.test"]); // public-guard: allow
    git(work,&["config","commit.gpgsign","false"]);
}
fn element(rt:&Runtime<State>,key:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"))
}
fn show_changes(rt:&mut Runtime<State>, showing:&str){
    pump(rt,"actual Changes button",|s|s.changes.open || crate::changes_panel::control(s,&Palette::new(true),Some(1400.0)).is_some());
    if !rt.state.changes.open {click(rt,"thread-header-changes");}
    pump(rt,"repository read delivered to changes",|s|s.changes.diff.as_ref().is_some_and(|d|d.as_ref().is_ok_and(|d|d.showing==showing)));
    settle(rt);
}
fn paths(rt:&Runtime<State>)->Vec<(String,String)>{
    let mut files:Vec<_>=rt.state.changes.diff.as_ref().unwrap().as_ref().unwrap().files.iter().map(|f|(f.path.clone(),f.status.clone())).collect();
    files.sort();files
}
fn index(rt:&Runtime<State>,path:&str)->usize{
    rt.state.changes.diff.as_ref().unwrap().as_ref().unwrap().files.iter().position(|f|f.path==path).unwrap()
}

// ChangesPanel.tsx:93–101,104–129,138–168,185–213,235–278; DiffView.tsx:70.
#[test]
fn job250_b3_repository_changes_folds_files_hunks_and_a_commit_then_fresh_window(){
    let (dirs,store,_hook,mut rt)=task_window();
    let work=dirs.0.join("work").canonicalize().unwrap();
    repository(&work);
    let doc=|changed:bool|(0..65).map(|i|if changed&&[1,25,50].contains(&i){format!("revised distinct line {i}\n")}else{format!("original line {i}\n")}).collect::<String>();
    std::fs::write(work.join("body.txt"),doc(false)).unwrap();
    std::fs::write(work.join("remove.txt"),"gone soon\n").unwrap();
    std::fs::write(work.join("bits.bin"),[0,1,2,3]).unwrap();
    git(&work,&["add","."]);git(&work,&["commit","-qm","Initial sample"]);
    git(&work,&["checkout","-qb","review"]);
    std::fs::write(work.join("body.txt"),doc(true)).unwrap();
    std::fs::write(work.join("guide.md"),"# Sample guide\n\nThe changed guide.\n").unwrap();
    git(&work,&["add","."]);git(&work,&["commit","-qm","Change text and add guide"]);
    let first=git(&work,&["rev-parse","HEAD"]);
    std::fs::remove_file(work.join("remove.txt")).unwrap();
    std::fs::write(work.join("bits.bin"),[0,3,7,9]).unwrap();
    git(&work,&["add","-A"]);git(&work,&["commit","-qm","Remove and change binary"]);
    let head=git(&work,&["rev-parse","HEAD"]);
    let id=day_two_id("m_job250_changes");
    put_turn(&store,&id,&work,"Read sample changes",&[("run.completed",json!({}))]);
    rt.frame(0.0);open_saved(&mut rt,&id,false);
    show_changes(&mut rt,"all");
    let expected=vec![("bits.bin".into(),"MODIFIED".into()),("body.txt".into(),"MODIFIED".into()),("guide.md".into(),"ADDED".into()),("remove.txt".into(),"DELETED".into())];
    assert_eq!(paths(&rt),expected);
    for (path,status) in &expected {
        let header=element(&rt,&format!("changes-file-{}",index(&rt,path)));
        assert_eq!(header.label.as_deref(),Some(format!("{path} · {status}").as_str()));
        assert_eq!(header.expanded,Some(true));
    }
    let body=index(&rt,"body.txt");let file=format!("changes-file-{body}");
    click_into_view(&mut rt,&file);
    assert_eq!(element(&rt,&file).expanded,Some(false));
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.label.as_deref()==Some("Changes to body.txt")));
    if rt.find("changes-side").is_none(){click(&mut rt,"changes-files");}
    click(&mut rt,&format!("changes-tree-file-{body}"));
    assert_eq!(element(&rt,&file).expanded,Some(true));
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.label.as_deref()==Some("Changes to body.txt")));
    assert!(rt.find("diff-expand").is_some());
    click_into_view(&mut rt,"diff-expand");
    assert!(rt.find("diff-expand").is_none());
    assert!(all_words(&rt).contains("revised distinct line 50"));
    click(&mut rt,"changes-more");click(&mut rt,"changes-menu-Collapse all files");
    for i in 0..expected.len(){assert_eq!(element(&rt,&format!("changes-file-{i}")).expanded,Some(false));}
    click(&mut rt,"changes-more");click(&mut rt,"changes-menu-Expand all files");
    for i in 0..expected.len(){assert_eq!(element(&rt,&format!("changes-file-{i}")).expanded,Some(true));}
    click(&mut rt,"changes-files");assert!(rt.find("changes-side").is_none());
    click(&mut rt,"changes-files");assert!(rt.find("changes-side").is_some());
    click(&mut rt,&format!("changes-commit-{first}"));
    show_changes(&mut rt,&first);
    assert_eq!(paths(&rt),vec![expected[1].clone(),expected[2].clone()]);
    click(&mut rt,"changes-commit-all");
    show_changes(&mut rt,"all");assert_eq!(paths(&rt),expected);
    click(&mut rt,"changes-close");assert!(rt.find("changes-panel").is_none());
    assert_eq!(git(&work,&["rev-parse","HEAD"]),head);assert_eq!(git(&work,&["status","--porcelain"]),"");
    drop(rt);
    let mut fresh=reopen(&store,&dirs.0);
    open_saved(&mut fresh,&id,false);show_changes(&mut fresh,"all");
    assert_eq!(paths(&fresh),expected);
    assert!(all_words(&fresh).contains("review"));
}

// CommitChanges.tsx:171–209: actual generation in the engine, then explicit commit.
#[test]
fn job250_b3_write_it_from_changes_then_commit_the_generated_message(){
    let (dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _hook=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-job250-commit-draft"));
    let work=dirs.0.join("work").canonicalize().unwrap();
    repository(&work);
    std::fs::write(work.join("note.txt"),"before\n").unwrap();
    git(&work,&["add","note.txt"]);git(&work,&["commit","-qm","Initial sample"]);
    let before=git(&work,&["rev-parse","HEAD"]);
    std::fs::write(work.join("note.txt"),"after\n").unwrap();
    let id=day_two_id("m_job250_commit_draft");
    put_turn(&store,&id,&work,"Change the sample note",&[("run.completed",json!({}))]);
    rt.frame(0.0);open_saved(&mut rt,&id,false);
    pump(&mut rt,"recorded owner folder",|s|s.ledger.as_ref().is_some_and(|p|p.header.folder.as_ref().is_some_and(|f|Path::new(f)==work)));
    rt.window_focus(false);rt.frame(0.016);rt.window_focus(true);rt.frame(0.016);
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    while rt.state.commit_read_job.is_pending(){
        assert!(std::time::Instant::now()<deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    rt.update(|s,tx|{poll(s,0.0,tx);});settle(&mut rt);
    assert!(matches!(rt.state.commit.changes.as_ref(),Some((_,crate::folder_commit::FolderChanges::Changes{..}))));
    click(&mut rt,"commit-header");
    assert!(all_words(&rt).contains("note.txt"));
    assert!(element(&rt,"commit-write-it").focusable);
    activate_day_two(&mut rt,"commit-write-it",true);
    pump(&mut rt,"draft answer",|s|!s.commit.drafting);
    settle(&mut rt);
    let message="Revise the fixture note\n\nKeep the sample consistent.\n\nLocust-Teammate: Codec";
    assert_eq!(rt.state.commit.message.text,message,"{:?}",rt.state.commit.draft_said);
    assert!(rt.find("commit-message").is_some());
    assert_eq!(git(&work,&["rev-parse","HEAD"]),before,"the writing press did not commit");
    click(&mut rt,"commit-action-commit");
    pump(&mut rt,"commit answer",|s|s.commit.result.is_some());settle(&mut rt);
    assert!(matches!(rt.state.commit.result.as_ref(),Some(crate::folder_commit::CommitResult::Done{..})),"commit receipt: {:?}",rt.state.commit.result);
    assert!(all_words(&rt).contains("Committed"));
    assert_eq!(git(&work,&["log","-1","--format=%B"]),message);
    assert_eq!(git(&work,&["show","HEAD:note.txt"]),"after");
    assert_eq!(git(&work,&["status","--porcelain"]),"");
    drop(rt);
    let mut fresh=reopen(&store,&dirs.0);open_saved(&mut fresh,&id,false);
    show_changes(&mut fresh,"all");assert!(paths(&fresh).is_empty());
    assert_eq!(git(&work,&["log","-1","--format=%B"]),message);
}

// ReviewChanges.tsx:111–189,258–263,300–325 — two branch turns, one person's commit.
#[test]
fn job250_b3_land_two_branch_turns_as_one_commit_read_again(){
    let (dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _hook=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    let (work,tree)=own_branch_with_two_turns(&dirs,&store);
    type_and_send(&mut rt,"Synthetic prompt");
    pump(&mut rt,"the reply",answered);settle(&mut rt);
    let id=rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    let before=git(&work,&["rev-parse","main"]);
    click(&mut rt,"review-changes-open");
    pump(&mut rt,"branch review and landing preview",|s|s.review.as_ref().is_some_and(|r|r.review.is_some()&&r.preview.is_some()));
    settle(&mut rt);
    let words=text_in(&rt,"review-changes").join(" | ");
    assert!(words.contains("2 turns saved on locust/codec since it left main. Nothing here is in your branch until you land it."),"{words}");
    assert!(words.contains("Fix the cart total")&&words.contains("Write down why"));
    click(&mut rt,"review-turn-1");
    pump(&mut rt,"individual turn",|s|s.review.as_ref().is_some_and(|r|r.turn_text.is_some()));
    assert!(rt.state.review.as_ref().unwrap().turn_text.as_ref().unwrap().1.contains("cart.py"));
    click(&mut rt,"review-land-start");
    assert!(text_in(&rt,"review-land").join(" ").contains("2 files, one commit made as you."));
    assert_eq!(git(&work,&["rev-parse","main"]),before);
    activate_day_two(&mut rt,"review-land-it",true);
    pump(&mut rt,"landing outcome",|s|s.review.as_ref().is_some_and(|r|!r.working&&(r.note.is_some()||r.problem.is_some())));
    pump(&mut rt,"read back branch",|s|s.review.as_ref().is_some_and(|r|r.note.is_some()&&r.preview.is_some()));
    settle(&mut rt);
    assert!(all_words(&rt).contains("2 files, one commit of yours. Codec's branch now starts from there."));
    assert_eq!(git(&work,&["rev-list","--count",&format!("{before}..main")]),"1");
    assert_eq!(git(&work,&["show","main:cart.py"]),"def total(items):\n    return sum(items)");
    assert_eq!(git(&work,&["show","main:notes.md"]),"summed items");
    assert_eq!(git(&tree,&["rev-parse","HEAD"]),git(&work,&["rev-parse","main"]));
    click(&mut rt,"review-close");
    drop(rt);
    let mut fresh=reopen(&store,&dirs.0);
    open_saved(&mut fresh,&id,false);
    click(&mut fresh,"review-changes-open");
    pump(&mut fresh,"fresh branch review",|s|s.review.as_ref().is_some_and(|r|r.review.is_some()&&r.preview.is_some()));
    settle(&mut fresh);
    assert!(all_words(&fresh).contains("Nothing new on locust/codec."));
    assert!(fresh.find("review-land-start").is_none());
    assert_eq!(git(&work,&["rev-list","--count",&format!("{before}..main")]),"1");
}

// ReviewChanges.tsx:245–249,328–345,354–367 — the recorded teammate's own conversation
// receives the conflict, and the permission mode is selected by the mounted chip.
#[test]
fn job250_b3_conflict_handed_to_the_teammate_without_touching_main(){
    let (dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _hook=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-job250-conflict"));
    let (work,tree)=own_branch_with_two_turns(&dirs,&store);
    std::fs::write(work.join("cart.py"),"def total(items):\n    return len(items)\n").unwrap();
    git(&work,&["commit","-qam","Person's change"]);
    let before=git(&work,&["rev-parse","main"]);
    type_and_send(&mut rt,"Synthetic prompt");
    pump(&mut rt,"the reply",answered);settle(&mut rt);
    let id=rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    click(&mut rt,"review-changes-open");
    pump(&mut rt,"actual conflict preview",|s|s.review.as_ref().is_some_and(|r|r.preview.is_some()));
    settle(&mut rt);
    let words=text_in(&rt,"review-land").join(" ");
    assert!(words.contains("cart.py was changed on main too, in the same places."),"{words}");
    assert!(words.contains("Codec is in a mode that cannot edit files. Switch the mode to Edit, then ask Codec to resolve it."),"{words}");
    assert!(rt.find("review-resolve").is_none());
    click(&mut rt,"mode-chip");click(&mut rt,"mode-accept-edits");
    assert!(all_words(&rt).contains("Ask Codec to resolve"));
    click(&mut rt,"review-resolve");
    pump(&mut rt,"conflict handed back",|s|s.review.as_ref().is_some_and(|r|r.note.is_some()));
    settle(&mut rt);
    assert!(all_words(&rt).contains("Asked Codec to resolve cart.py. Land it when that turn ends."));
    let prompt="Merging main into your branch has begun, and cart.py conflict. Resolve them: keep what both sides meant, remove every conflict marker, and change nothing else.";
    // The stand-in confirms admission with the exact prompt, mode and actual
    // conflict markers in its working directory, before emitting its answer.
    pump(&mut rt,"stand-in confirms conflict handoff",|s|s.ledger.as_ref().is_some_and(|p|!p.snapshot.running && p.snapshot.tip!=id && p.items.iter().any(|i|matches!(i,ledger::Item::Assistant{text,..} if text=="Conflict received in the teammate's copy."))));
    settle(&mut rt);
    assert!(all_words(&rt).contains("Conflict received in the teammate's copy."));
    assert!(all_words(&rt).contains(prompt));
    let child=rt.state.ledger.as_ref().unwrap().snapshot.tip.clone();
    assert!(std::fs::read_to_string(tree.join("cart.py")).unwrap().contains("<<<<<<<"));
    assert_eq!(git(&work,&["rev-parse","main"]),before);
    assert_eq!(std::fs::read_to_string(work.join("cart.py")).unwrap(),"def total(items):\n    return len(items)\n");
    drop(rt);
    let mut fresh=reopen(&store,&dirs.0);
    open_saved(&mut fresh,&child,false);
    assert!(all_words(&fresh).contains("Conflict received in the teammate's copy."));
    assert!(all_words(&fresh).contains(prompt));
    assert_eq!(git(&work,&["rev-parse","main"]),before);
}
