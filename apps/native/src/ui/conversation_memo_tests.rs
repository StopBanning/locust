//! A retained conversation is accepted only on an ordinary composer edit.
//! The cold comparison uses the same actual window and paint road.
use crate::*;
const TICK:f64=1.0/60.0;

#[inline(never)]
fn state(turns:usize,cold:bool,kind:&str,dark:bool)->Box<State>{
    let mut s=Box::new(State::default());
    crate::ledger_scene(&mut s,kind=="live",!dark);
    s.voice=crate::voice_panel::Panel::picture();
    s.view_memo.column_cold.set(cold);
    s.draft.replace_text("seed");
    s.scene_live_now_ms=Some(1_800_000_000_000);
    if kind=="live"{
        let at="2026-12-01T12:00:00Z";
        let events=[serde_json::json!({"type":"run.started","occurredAt":at,"payload":{}}),
            serde_json::json!({"type":"tool.started","occurredAt":at,"payload":{"itemId":"working","name":"Bash","command":"made-up command"}})];
        s.ledger.as_mut().unwrap().snapshot.live=locust_core::thread_view::live_line_in(&events,true,at,false,None,false);
        return s;
    }
    let pane=s.ledger.as_mut().unwrap();
    pane.items.clear();
    pane.snapshot.turn_metas.clear();
    for n in 0..turns{
        pane.items.push(ledger::Item::User(format!("Question {n}.")));
        pane.items.push(ledger::Item::Plan{id:format!("plan-{n}"),
            steps:ledger::read_plan(&serde_json::json!([{"step":"Inspect the record","status":"completed"}])),
            finished:true,stopped:false,proposed:false});
        pane.items.push(ledger::Item::Tool{name:"read".into(),status:ledger::Status::Done,
            summary:format!("Read synthetic change {n}"),detail:Box::new(ledger::ToolDetail{id:format!("read-{n}"),..Default::default()})});
        if kind=="command" {
            pane.items.push(ledger::Item::Tool{name:"shell".into(),status:ledger::Status::Done,
                summary:"printf fixture".into(),detail:Box::new(ledger::ToolDetail{id:format!("command-{n}"),
                    arguments:"printf fixture".into(),output:"made-up printed words".into(),output_reported:true,
                    exit_code:Some(0),finished:true,..Default::default()})});
        }
        if kind=="changed-file" {
            pane.items.push(ledger::Item::Tool{name:"file_change".into(),status:ledger::Status::Done,
                summary:"fixture.rs".into(),detail:Box::new(ledger::ToolDetail{id:format!("edit-{n}"),
                    finished:true,patch:Some(locust_core::activity_entries::Patch{
                        text:"diff --git a/fixture.rs b/fixture.rs\n--- a/fixture.rs\n+++ b/fixture.rs\n@@ -1 +1,2 @@\n-old words\n+new words\n+more words\n".into(),
                        added:2,removed:1,truncated:false}),..Default::default()})});
        }
        if kind=="mixed" {
            pane.items.push(ledger::Item::Thought{id:format!("thought-{n}"),text:format!("Weighing answer {n}\n\nIt has two sides."),duration_ms:Some(2_000)});
            pane.items.push(ledger::Item::Tool{name:"shell".into(),status:ledger::Status::Failed,
                summary:"false".into(),detail:Box::new(ledger::ToolDetail{id:format!("failed-{n}"),
                    arguments:"false".into(),output:"made-up refusal".into(),output_reported:true,
                    exit_code:Some(1),finished:true,..Default::default()})});
            // A note is drawn afresh each time, so no such conversation is kept whole.
            pane.items.push(ledger::Item::Note{level:"warning".into(),text:format!("Made-up notice {n}.")});
        }
        let body=match kind{
            "page"=>format!("Here is a page.\n\n```html\n<!doctype html><html><body><h1>Fixture {n}</h1></body></html>\n```"),
            "picture"=>format!("A picture: ![Synthetic picture {n}](./fixture.png)"),
            "code"=>"A Rust example.\n\n```rust\nlet words: Vec<&str> = vec![\"sample\"];\nprintln!(\"{:?}\", words);\n```".into(),
            "table"=>"A table.\n\n|Name|Count|\n|---|---:|\n|Fixture|23|".into(),
            "file-link"=>"Open [fixture.rs](fixture.rs:12).".into(),
            "diagram"=>"A diagram.\n\n```mermaid\nflowchart LR\n A[Start] --> B[End]\n```".into(),
            _=>format!("### Result {n}\n\nThe **synthetic answer** uses *emphasis*, `code` and [documentation](https://example.invalid/docs).")
        };
        pane.items.push(ledger::Item::Assistant{item_id:format!("reply-{n}"),text:body,r#final:true});
        let mut trace=locust_core::activity_trace::Trace::default();
        if kind=="changed-file"{trace.changed_paths.push("fixture.rs".into());}
        pane.items.push(ledger::Item::Trace(trace));
        pane.snapshot.turn_metas.push(ledger::Metadata{mission_id:format!("fixture-turn-{n}"),
            created_at:"2026-12-01T12:00:00Z".into(),..Default::default()});
    }
    pane.snapshot.tip=pane.snapshot.turn_metas.last().unwrap().mission_id.clone();
    pane.snapshot.items=pane.items.clone();
    pane.snapshot.running=false;
    if kind=="page"{s.page_cards.here=true;s.demo=false;}
    s
}

#[inline(never)]
fn window(turns:usize,cold:bool,kind:&str,dark:bool)->Box<rune::Runtime<State>>{
    mount(state(turns,cold,kind,dark))
}
#[inline(never)]
fn mount(s:Box<State>)->Box<rune::Runtime<State>>{
    let dark=s.appearance.unwrap_or(true);
    let mut rt=Box::new(rune::Runtime::with_text(*s,crate::view,(1240.0,860.0),
        rune::Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.on_key=Some(crate::on_key);
    for _ in 0..60{rt.frame(TICK);}
    press(&mut rt,"composer");
    for _ in 0..60{rt.frame(TICK);}
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("composer")&&e.focused));
    rt
}
fn press(rt:&mut rune::Runtime<State>,key:&str){
    let (x,y)=rt.find(key).unwrap_or_else(||panic!("missing {key}"));
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(TICK);
}
fn key(rt:&mut rune::Runtime<State>,key:rune::Key){rt.key(key.into());rt.frame(TICK);}

#[derive(Debug,PartialEq,Eq)]
struct Scene {tree:String,paint:String,pages:String,register:(bool,bool),accessibility:serde_json::Value,keyboard:Vec<serde_json::Value>}
/// Every instance as it is, except where a picture sits in the shared picture sheets: that depends on which picture was
/// decoded first, not on what is drawn. Each place counts as the order its picture is first drawn in, so one picture
/// standing in for another still shows. A place is a sheet and a corner: a large picture has a sheet of its own.
fn drawn_instances(rt:&rune::Runtime<State>)->Vec<rune::render::Instance>{places_by_order(&rt.instances)}
fn places_by_order(instances:&[rune::render::Instance])->Vec<rune::render::Instance>{
    let mut places:Vec<[u32;3]>=Vec::new();
    instances.iter().copied().map(|mut i|{
        if i.params[1]==rune::render::KIND_IMAGE{
            let place=[i.params[0].to_bits(),i.uv[0].to_bits(),i.uv[1].to_bits()];
            let at=places.iter().position(|p|*p==place).unwrap_or_else(||{places.push(place);places.len()-1});
            i.params[0]=0.0;i.uv[0]=at as f32;i.uv[1]=0.0;
        }
        i
    }).collect()
}
#[test]
fn a_picture_counts_the_same_wherever_the_sheets_put_it(){
    let picture=|sheet:f32,x:f32|{
        let mut i=rune::render::Instance{rect:[0.0;4],fill:[0.0;4],border:[0.0;4],radii:[0.0;4],params:[0.0;4],uv:[0.0;4],clip:[0.0;4],fade:[0;4]};
        i.params=[sheet,rune::render::KIND_IMAGE,0.0,1.0];i.uv=[x,0.0,144.0,144.0];i
    };
    let said=|drawn:&[rune::render::Instance]|format!("{:?}",places_by_order(drawn));
    // The large picture has the second sheet to itself. The face came first in one run and second in the other.
    let face_first=said(&[picture(1.0,0.0),picture(0.0,0.0),picture(0.0,150.0)]);
    let face_second=said(&[picture(1.0,0.0),picture(0.0,150.0),picture(0.0,0.0)]);
    assert_eq!(face_first,face_second);
    assert_ne!(face_first,said(&[picture(1.0,0.0),picture(0.0,0.0),picture(0.0,0.0)]),"one picture in the place of another");
}
/// Each window makes its picture files in a folder named by the clock (scenes.rs): the same words here for every one.
fn same_folder(drawn:String)->String{
    let head=format!("locust-scene-visit-{}-",std::process::id());
    let mut parts=drawn.split(head.as_str());
    let first=parts.next().unwrap_or_default().to_owned();
    parts.fold(first,|out,rest|out+&head+rest.trim_start_matches(|c:char|c.is_ascii_digit()))
}
fn same_folder_json(said:serde_json::Value)->serde_json::Value{
    serde_json::from_str(&same_folder(said.to_string())).unwrap()
}
fn scene(rt:&rune::Runtime<State>)->Scene{
    Scene{tree:same_folder(format!("{:?}",rt.elements())),paint:format!("{:?}",drawn_instances(rt)),
        pages:format!("{:?}",rt.state.view_memo.drawn_pages()),register:rt.state.view_memo.live_register(),
        accessibility:same_folder_json(rt.accessibility_json()),keyboard:rt.keyboard_audit().into_iter().map(same_folder_json).collect()}
}
fn compare_frames(turns:usize,kind:&str,dark:bool)->usize{compare_windows(turns,kind,dark,|_|{}).0}
/// How often the whole column and how often a single row was kept over twenty letters, each frame equal to a cold one.
fn compare_windows(turns:usize,kind:&str,dark:bool,alter:fn(&mut State))->(usize,usize){
    let window=|cold|{let mut s=state(turns,cold,kind,dark);alter(&mut s);mount(s)};
    let mut cold=window(true);
    let mut expected=Vec::new();
    for n in 0..20{
        key(&mut cold,if n<10{rune::Key::Text("x".into())}else{rune::Key::Backspace});
        expected.push(scene(&cold));
    }
    assert_eq!(cold.state.draft.text,"seed");
    drop(cold);
    let mut rt=window(false);
    if kind=="page"{assert!(!rt.state.view_memo.drawn_pages().is_empty(),"actual page registration");}
    if kind=="live"{assert!(rt.state.view_memo.live_register().0,"actual live register");}
    let (before,rows)=(rt.state.view_memo.column_hits.get(),rt.state.view_memo.row_hits.get());
    for (n,was) in expected.into_iter().enumerate(){
        key(&mut rt,if n<10{rune::Key::Text("x".into())}else{rune::Key::Backspace});
        let now=scene(&rt);
        // Exact whole element list and instance stream, including path,
        // focus, rect, ink, clipping, glyph atlas, motion and a11y fields.
        assert!(now.tree==was.tree,"{kind} {turns} {dark} key {n}: tree differs");
        assert!(now.paint==was.paint,"{kind} {turns} {dark} key {n}: paint differs");
        assert_eq!(now.pages,was.pages);
        assert_eq!(now.accessibility,was.accessibility,"{kind} {turns} {dark} key {n}: accessibility");
        assert_eq!(now.keyboard,was.keyboard,"{kind} {turns} {dark} key {n}: protected focus order");
        assert_eq!(now.register,was.register);
    }
    assert_eq!(rt.state.draft.text,"seed");
    (rt.state.view_memo.column_hits.get()-before,rt.state.view_memo.row_hits.get()-rows)
}
#[test]
fn a_conversation_with_a_row_that_must_be_drawn_afresh_keeps_the_settled_ones(){
    for (turns,dark) in [(10,true),(30,false)]{
        let (whole,rows)=compare_windows(turns,"mixed",dark,|_|{});
        assert_eq!(whole,0,"a note keeps the column from being kept whole");
        // Its steps, its reply and its foot, for nearly every one of the twenty letters.
        assert!(rows>=turns*3*15,"{turns} turns kept single rows {rows} times");
    }
}
#[test]
fn a_pet_beside_a_face_does_not_stop_the_words_from_being_kept(){
    let (whole,rows)=compare_windows(4,"ordinary",true,|s|{
        s.looks.entry("somebody-else".into()).or_default().pet=
            Some(locust_core::bot_spec::PetRef{source:locust_core::bot_spec::PetSource::Bundled,id:"synthetic-pet".into(),screen:None});
    });
    assert_eq!(whole,0);
    assert!(rows>=4*2*15,"kept single rows {rows} times");
}
#[test]
fn a_kept_row_still_opens_and_shows_what_is_in_it(){
    let run=|cold:bool|{
        let mut rt=window(4,cold,"mixed",true);
        let mut scenes=Vec::new();
        for _ in 0..3{key(&mut rt,rune::Key::Text("x".into()));}
        let kept=rt.state.view_memo.row_hits.get();
        let fold=rt.elements().iter().rev().filter_map(|e|e.key.clone())
            .find(|k|k.contains("/group/") && rt.state.activity_open.get(k).is_none() && rt.find(k).is_some())
            .expect("a line of steps is on screen");
        press(&mut rt,&fold);
        for _ in 0..60{rt.frame(TICK);}
        scenes.push(scene(&rt));
        press(&mut rt,"composer");
        for _ in 0..3{key(&mut rt,rune::Key::Text("y".into()));scenes.push(scene(&rt));}
        (scenes,kept)
    };
    let (cold,none)=run(true);
    let (warm,kept)=run(false);
    assert_eq!(none,0);
    assert!(kept>0,"rows were kept before the press");
    assert!(warm[0].tree.contains("made-up refusal")||warm[0].tree.contains("It has two sides"),"the press opened the steps");
    for (n,(now,was)) in warm.iter().zip(&cold).enumerate(){
        assert!(now.tree==was.tree,"frame {n}: tree differs");
        assert!(now.paint==was.paint,"frame {n}: paint differs");
        assert_eq!(now.accessibility,was.accessibility,"frame {n}");
    }
}
#[test]
fn job237_an_ordinary_mixed_conversation_reuses_the_same_tree_and_paint_while_typing(){
    for (turns,dark) in [(10,true),(60,false)]{
        let hits=compare_frames(turns,"ordinary",dark);
        assert!(hits>=10,"the ordinary mounted column was reused {hits} times");
    }
}

/// Each newly eligible kind compares every drawn node and paint instance
/// after each real composer key, on both themes. The mixed fixture's
/// completed state comes from the same ledger item path as the app.
#[test]
fn job238_finished_command_reuses_and_its_fold_remains_live(){
    assert!(compare_frames(1,"command",true)>=10);
    assert!(compare_frames(1,"command",false)>=10);
    let mut rt=window(1,false,"command",true);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    let fold=rt.elements().into_iter().find(|e|!e.exiting&&e.role=="button"
        && e.key.as_deref().is_some_and(|k|k.starts_with("fold/")&&k.contains("/group/"))).unwrap().key.unwrap();
    rt.update(|_,tx|tx.scroll_into_view_in("messages",fold.clone()));for _ in 0..8{rt.frame(0.033);}
    press(&mut rt,&fold);for _ in 0..8{rt.frame(0.033);}
    let title=rt.elements().into_iter().find(|e|!e.exiting
        && e.key.as_deref().is_some_and(|k|k.ends_with("/command-0/command"))).expect("the real command heading");
    let command=title.key.unwrap().strip_suffix("/command").unwrap().to_owned();
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.role=="button"&&e.key.as_deref()==Some(&command)&&e.expanded==Some(false)),
        "the command's own closed disclosure, not its surrounding group");
    rt.update(|_,tx|tx.scroll_into_view_in("messages",command.clone()));for _ in 0..8{rt.frame(0.033);}
    let control=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(&command)).unwrap();
    assert!(control.visible[2]>0.&&control.visible[3]>0.,"the command is reachable before the press");
    let [x,y,w,h]=control.visible;
    rt.pointer_down(x+w/2.,y+h/2.);rt.pointer_up(x+w/2.,y+h/2.);
    for _ in 0..8{rt.frame(0.033);}
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some(&command)&&e.expanded==Some(true)),
        "the real command expanded");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("made-up printed words")),"opened shell output");
    press(&mut rt,"composer");key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("made-up printed words")),"the expanded recorded output remains drawn");
}
#[test]
fn job238_recorded_file_rows_and_receipts_reuse_and_show_a_late_count(){
    assert!(compare_frames(1,"changed-file",true)>=10);
    assert!(compare_frames(1,"changed-file",false)>=10);
    let mut rt=window(1,false,"changed-file",true);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.elements().iter().any(|e|e.key.as_deref().is_some_and(|k|k.ends_with("/turn-foot"))));
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("fixture.rs")));
    rt.update(|s,_|{
        for row in &mut s.ledger.as_mut().unwrap().items {
            if let ledger::Item::Tool{detail,..}=row && let Some(patch)=&mut detail.patch {
                patch.text=patch.text.replace("+more words\n","+more words\n+late receipt\n").replace("+1,2","+1,3");
                patch.added=3;
            }
        }
    });
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("+3")),"new recorded count replaces the held receipt");
}
#[test]
fn job238_finished_code_and_table_rows_reuse_the_actual_markdown(){
    for kind in ["code","table"] {
        assert!(compare_frames(1,kind,true)>=10,"{kind}");
        assert!(compare_frames(1,kind,false)>=10,"{kind}");
    }
    let mut rt=window(1,false,"code",true);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    rt.update(|s,_|for item in &mut s.ledger.as_mut().unwrap().items {
        if let ledger::Item::Assistant{text,..}=item{*text=text.replace("sample","revised sample");}
    });
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("revised sample"))));
}
#[test]
fn job238_finished_file_links_reuse_and_their_receipt_changes_the_words(){
    assert!(compare_frames(1,"file-link",true)>=10);
    assert!(compare_frames(1,"file-link",false)>=10);
    let (_temp,root)=crate::messages::a_page_runs_tests::temp("file-link");
    let root=root.canonicalize().unwrap();
    std::fs::write(root.join("fixture.rs"),"made-up first file").unwrap();
    std::fs::write(root.join("revised.rs"),"made-up revised file").unwrap();
    let mut s=state(1,false,"file-link",true);
    s.home.folder_path=Some(root.to_string_lossy().into_owned());
    let mut rt=mount(s);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    press(&mut rt,"fixture.rs:12");
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));rt.frame(TICK);
    assert_eq!(rt.state.file_view.as_ref().map(|(f,read)|(f.path.as_str(),read.as_ref().map(String::as_str))),
        Some(("fixture.rs",Ok("made-up first file"))));
    press(&mut rt,"file-reader/close");
    press(&mut rt,"composer");
    rt.update(|s,_|for item in &mut s.ledger.as_mut().unwrap().items {
        if let ledger::Item::Assistant{text,..}=item{*text=text.replace("fixture.rs","revised.rs");}
    });
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("revised.rs"))));
    press(&mut rt,"revised.rs:12");
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));rt.frame(TICK);
    assert_eq!(rt.state.file_view.as_ref().map(|(f,read)|(f.path.as_str(),read.as_ref().map(String::as_str))),
        Some(("revised.rs",Ok("made-up revised file"))));
}
/// What must be drawn afresh on every key: each row below is one a kept row turns into by a single change.
#[test]
fn rows_that_can_still_change_are_never_kept_between_two_letters(){
    use ledger::{Item,Status,ToolDetail};
    let mut wrong=Vec::new();
    let mut check=|keep:bool,item:&Item,what:&str|if crate::messages::static_column_item(item)!=keep{wrong.push(what.to_owned());};
    let patch=|path:&str,new:bool|{
        let from=if new{"/dev/null".into()}else{format!("a/{path}")};
        let head=if new{"new file mode 100644\n"}else{""};
        let hunk=if new{"@@ -0,0 +1 @@\n+new words\n"}else{"@@ -1 +1 @@\n-old words\n+new words\n"};
        locust_core::activity_entries::Patch{text:format!("diff --git a/{path} b/{path}\n{head}--- {from}\n+++ b/{path}\n{hunk}"),
            added:1,removed:usize::from(!new),truncated:false}
    };
    let row=|name:&str,status:Status,summary:&str,detail:ToolDetail|Item::Tool{name:name.into(),status,summary:summary.into(),detail:Box::new(detail)};
    let run=||ToolDetail{id:"one".into(),arguments:"printf fixture".into(),finished:true,..Default::default()};
    let edit=|path:&str,new|ToolDetail{id:"one".into(),finished:true,patch:Some(patch(path,new)),..Default::default()};
    let command=|status,detail|row("shell",status,"printf fixture",detail);

    check(true,&command(Status::Done,run()),"a finished command");
    check(true,&command(Status::Failed,run()),"a failed command");
    check(true,&Item::Thought{id:"one".into(),text:"Weighing it.".into(),duration_ms:None},"finished thinking");
    check(false,&Item::Note{level:"warning".into(),text:"Made-up notice.".into()},"a notice");
    check(false,&command(Status::Running,run()),"a running command");
    check(false,&command(Status::Done,ToolDetail{background:true,..run()}),"a command left running in the background");
    check(false,&command(Status::Done,ToolDetail{helper:true,..run()}),"a helper's row");
    check(false,&command(Status::Done,ToolDetail{children:vec![command(Status::Done,run())],..run()}),"a row with rows of its own");

    let changed=|path:&str,detail|row("file_change",Status::Done,path,detail);
    check(true,&changed("fixture.rs",edit("fixture.rs",false)),"a counted change");
    check(true,&changed("fixture.rs",edit("fixture.rs",true)),"a new code file");
    for path in ["notes.md","rows.csv","page.html"]{
        check(true,&changed(path,edit(path,false)),&format!("a change to {path}"));
        check(false,&changed(path,edit(path,true)),&format!("a new {path} is shown as a page of its own"));
    }
    check(false,&changed("picture.png",edit("picture.png",false)),"a picture");
    check(false,&changed("fixture.rs",ToolDetail{observed_edit:true,..edit("fixture.rs",false)}),"a change read from the folder");
    check(false,&changed("fixture.rs",ToolDetail{patch:None,..edit("fixture.rs",false)}),"a change with no record of its lines");

    let says=|text:&str,done|Item::Assistant{item_id:"reply".into(),text:text.into(),r#final:done};
    check(true,&says("Plain words.",true),"plain words");
    check(false,&says("Plain words.",false),"a reply still arriving");
    check(true,&says("```sh\necho $HOME > out\n```",true),"a dollar and an angle bracket inside code");
    for (text,what) in [("The sum is $x^2$.","an equation"),("A <b>word</b>.","HTML in the words"),("![Shot](shot.png)","a picture"),
        ("```html\n<!doctype html><html><body>Fixture</body></html>\n```","a whole page, which runs in the reply")]{
        check(false,&says(text,true),what);
    }
    assert!(wrong.is_empty(),"kept or redrawn wrongly: {wrong:?}");
}

#[test]
fn job238_a_late_unknown_activity_never_inherits_the_old_eligibility(){
    let mut rt=window(1,false,"changed-file",true);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.column_hits.get()>0);
    rt.update(|s,_|{
        // Same conversation now has a late path-only/observed edit instead
        // of the counted patch. Its content must not be called immutable.
        let item=s.ledger.as_mut().unwrap().items.iter_mut().find(|i|
            matches!(i,ledger::Item::Tool{detail,..} if detail.patch.is_some())).unwrap();
        if let ledger::Item::Tool{detail,..}=item {
            detail.patch=None;detail.observed_edit=true;detail.runtime_status="observed on disk".into();
        }
    });
    let hits=rt.state.view_memo.column_hits.get();
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    assert_eq!(rt.state.view_memo.column_hits.get(),hits,"unknown late activity isn't a counted immutable row");
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("changed in the folder"))),"the changed receipt is on screen");
}
#[test]
fn job238_drawn_diagram_reuses_and_its_tab_press_is_not_stale(){
    assert!(compare_frames(1,"diagram",true)>=10);
    assert!(compare_frames(1,"diagram",false)>=10);
    let mut rt=window(1,false,"diagram",true);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    press(&mut rt,"diagram-0/tab-code");
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("flowchart LR"))));
    press(&mut rt,"composer");key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("flowchart LR"))));
}
#[test]
fn job237_page_picture_and_live_columns_keep_their_registration_and_stay_cold(){
    for kind in ["page","picture","live"]{
        assert_eq!(compare_frames(1,kind,true),0,"{kind} must use the ordinary draw");
    }
}
#[test]
fn job237_other_handlers_and_changed_state_between_keys_never_reuse_the_previous_column(){
    let mut rt=window(10,false,"ordinary",true);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.column_hits.get()>0,"real composer edits warm the memo");
    // A declined update is not a declaration that its callback was the
    // composer edit. Equal-size replacement, same Vec, same mission.
    rt.update_if(|s,_|{
        let item=s.ledger.as_mut().unwrap().items.iter_mut().rev().find_map(|it|if let ledger::Item::Assistant{text,..}=it{Some(text)}else{None}).unwrap();
        *item=item.replace("Result 9","Change 9");
        false
    });
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("Change 9"))),"unknown update never gets masked by a composer edit");
    // The same field-borrow annotation on Sidebar does NOT license actual
    // edits or focus changes there.
    let generation=rune::non_text_edit_generation();
    press(&mut rt,"sidebar-search");
    assert!(rune::non_text_edit_generation()!=generation,"focus switch invalidates");
    let generation=rune::non_text_edit_generation();
    key(&mut rt,rune::Key::Text("a".into()));
    assert_eq!(rt.state.sidebar_query.text,"a");
    assert!(rune::non_text_edit_generation()!=generation,"sidebar edit invalidates");
    press(&mut rt,"composer");
    let generation=rune::non_text_edit_generation();
    rt.set_viewport((1120.0,720.0),1.0);rt.frame(TICK);
    assert_ne!(rune::non_text_edit_generation(),generation,"a new aperture invalidates");
    let generation=rune::non_text_edit_generation();
    rt.set_system_dark(false);rt.frame(TICK);
    assert_ne!(rune::non_text_edit_generation(),generation,"a new system theme invalidates");
}
#[test]
fn job237_unknown_editor_accessor_is_counted_even_when_focus_does_not_change(){
    #[derive(Default)]
    struct EditFixture {own:rune::TextEdit,other:rune::TextEdit,access:usize}
    let view=|s:&EditFixture,_:&mut rune::Cx<EditFixture>|rune::col()
        .child(rune::text_input(&s.own,crate::look::type_::BODY).key("own")
            .on_edit_field(|s:&mut EditFixture|&mut s.own)
            .on_input_key(|_:&mut EditFixture,_,tx|{tx.allow_ordinary_text_edit();false}))
        .child(rune::text_input(&s.other,crate::look::type_::BODY).key("unknown")
            .on_edit(|s:&mut EditFixture|{s.access+=1;&mut s.other}));
    let mut rt=rune::Runtime::new(EditFixture::default(),view,(700.0,400.0),rune::Env::new(true,1.0));
    rt.frame(TICK);
    let (x,y)=rt.find("own").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(TICK);
    let (before,generation)=(rt.state.access,rune::non_text_edit_generation());
    rt.key(rune::Key::Text("x".into()).into());rt.frame(TICK);
    assert_eq!(rt.state.own.text,"x");
    assert!(rt.state.access>before,"unknown accessor really ran in focus sync");
    assert_ne!(rune::non_text_edit_generation(),generation,"unknown accessor cannot ride a certified edit");
}


#[test]
fn job237_real_profile_and_changed_poll_reuse_then_refresh_the_drawn_reply(){
    let (_temp,root)=crate::messages::a_page_runs_tests::temp("memo");
    let mut s=state(10,false,"ordinary",true);
    s.data=Some(crate::store::Store::new(root.join("native"),root.join("electron")).unwrap());
    s.demo=false;
    s.engine=Some(Kind::Native);
    let mut rt=mount(s);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.column_hits.get()>0,"a real profile uses the optimization");
    rt.poll=Some(|s,_,_|{
        if s.status!="made-up pending event"{return false;}
        s.status="Ready".into();
        revise(s,"Change 9");
        true
    });
    rt.state.status="made-up pending event".into();
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("Change 9"))),"a new engine/poll receipt cannot be masked by a text edit");
}

fn revise(s:&mut State,words:&str) {
    let pane=s.ledger.as_mut().unwrap();
    let item=pane.items.iter_mut().rev().find_map(|it|if let ledger::Item::Assistant{text,..}=it{Some(text)}else{None}).unwrap();
    let at=item.find("Result 9").or_else(||item.find("Change 9")).unwrap();
    item.replace_range(at..at+8,words);
}
#[test]
fn job237_a_declined_unknown_key_before_ordinary_typing_rebuilds_actual_words(){
    let mut rt=window(10,false,"ordinary",true);
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.column_hits.get()>0);
    // A global handler declining an unfamiliar function key can still
    // mutate app state; the very next certified composer edit must not
    // authorize reusing its prior column.
    rt.on_key=Some(|s,e,tx|{
        if matches!(e.key,rune::Key::Function(12)){revise(s,"Change 9");false}
        else{crate::on_key(s,e,tx)}
    });
    rt.key(rune::Key::Function(12).into());
    rt.key(rune::Key::Text("x".into()).into());
    rt.frame(TICK);
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("Change 9"))));
}

/// A real element handler outside the keyboard road can write state too.
/// It may be a live-only callback and have no separate frame commit.
#[test]
fn job237_an_unknown_hover_handler_before_typing_invalidates_a_retained_view(){
    #[derive(Default)]
    struct HoverFixture {draft:rune::TextEdit,words:bool}
    let view=|s:&HoverFixture,_:&mut rune::Cx<HoverFixture>|rune::col()
        .child(rune::text_input(&s.draft,crate::look::type_::BODY).key("own")
            .on_edit_field(|s:&mut HoverFixture|&mut s.draft)
            .on_input_key(|_:&mut HoverFixture,_,tx|{tx.allow_ordinary_text_edit();false}))
        .child(rune::el().key("hover-target").w(100.0).h(40.0)
            .on_hover_change(|s:&mut HoverFixture,inside,tx|{
                if inside{s.words=true;}
                tx.live_only();
            }))
        .child(rune::memo::cached(rune::memo::digest(&rune::non_text_edit_generation()),
            ||rune::text(if s.words{"New words"}else{"Old words"})));
    let mut rt=rune::Runtime::new(HoverFixture::default(),view,(700.0,400.0),rune::Env::new(true,1.0));
    rt.frame(TICK);
    let (x,y)=rt.find("own").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(TICK);
    for _ in 0..60{rt.frame(TICK);}
    rt.key(rune::Key::Text("x".into()).into());rt.frame(TICK);
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Old words")));
    let before=rune::non_text_edit_generation();
    let (x,y)=rt.find("hover-target").unwrap();rt.pointer_move(x,y);
    for _ in 0..60{rt.frame(TICK);if rt.state.words{break;}}
    assert!(rt.state.words,"real hover handler ran");
    assert_ne!(rune::non_text_edit_generation(),before,"non-key callback is itself an invalidation");
    rt.key(rune::Key::Text("x".into()).into());rt.frame(TICK);
    assert_eq!(rt.state.draft.text,"xx");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("New words")));
}


#[inline(never)]
fn named_window(make:fn(&mut State),cold:bool)->Box<rune::Runtime<State>>{
    let mut s=Box::new(State::default());
    make(&mut s);
    s.scene_live_now_ms.get_or_insert(1_800_000_000_000);
    s.view_memo.column_cold.set(cold);
    let dark=s.appearance.unwrap_or(true);
    let mut rt=Box::new(rune::Runtime::with_text(*s,crate::view,(1240.0,860.0),
        rune::Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.on_key=Some(crate::on_key);
    for _ in 0..60{rt.frame(TICK);}
    if rt.find("composer").is_some(){press(&mut rt,"composer");}
    for _ in 0..60{rt.frame(TICK);}
    rt
}
fn has_composer_focus(rt:&rune::Runtime<State>)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some("composer")&&e.focused)
}
fn first_difference(now:&str,was:&str)->String {
    let at=now.chars().zip(was.chars()).take_while(|(a,b)|a==b).count();
    let fragment=|text:&str|text.chars().skip(at.saturating_sub(80)).take(200).collect::<String>();
    format!("first differing character {at}; now {:?}; expected {:?}",fragment(now),fragment(was))
}
#[test]
fn job237_every_mounted_conversation_scene_keeps_the_same_tree_paint_and_registers(){
    // Existing scene constructors can read the same virtual wall time.
    struct Reset;impl Drop for Reset{fn drop(&mut self){crate::messages::TEST_NOW_MS.set(None);}}
    crate::messages::TEST_NOW_MS.set(Some(1_800_000_000_000));let _reset=Reset;
    let prefixes=["thread-","ledger-","reply-","live-","approval","attached-files","org-beside","native",
        "diagram","math","documents","file-viewer","recovery","carry-on","reviews-","composer",
        "context-menu","menu-","org-find","org-sidebar","replay","references","models","picker-names",
        "mode-menu","plus-menu","browser","terminal","changes","commit","undo","nobodys-conversation"];
    let mut typed=0;
    let mut failures=Vec::new();
    for &(name,make) in crate::SCENES{
        if !prefixes.iter().any(|pre|name.starts_with(pre)){continue;}
        // The folder a new conversation starts in is read from the engine's own store, which another test may set for
        // its own while this runs: a scene's two windows are drawn with nobody else's store between them.
        let _alone=locust_core::native::hooks::no_saved_rules();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(||compare_named_scene(name,make))){
            Ok(accepted)=>{if accepted{typed+=1;}},
            Err(_)=>failures.push(name),
        }
    }
    assert!(failures.is_empty(),"named scene failures: {failures:?}");
    assert!(typed>20,"the witness actually typed across the fixture register");
}
#[inline(never)]
fn compare_named_scene(name:&str,make:fn(&mut State))->bool {
    let mut cold=named_window(make,true);
    let accepted=has_composer_focus(&cold);
    let original=cold.state.draft.text.clone();
    let mut expected=vec![scene(&cold)];
    if accepted{
        for n in 0..20{
            key(&mut cold,if n<10{rune::Key::Text("x".into())}else{rune::Key::Backspace});
            expected.push(scene(&cold));
        }
    }
    let final_draft=cold.state.draft.text.clone();
    drop(cold);
    let mut rt=named_window(make,false);
    assert_eq!(has_composer_focus(&rt),accepted,"{name} same focus/disabled state");
    assert_eq!(rt.state.draft.text,original,"{name} same starting draft");
    for (n,was) in expected.into_iter().enumerate(){
        if n>0{key(&mut rt,if n<=10{rune::Key::Text("x".into())}else{rune::Key::Backspace});}
        let now=scene(&rt);
        assert!(now.tree==was.tree,"{name} key {n}: exact drawn elements: {}",first_difference(&now.tree,&was.tree));
        assert!(now.paint==was.paint,"{name} key {n}: exact paint instances: {}",first_difference(&now.paint,&was.paint));
        assert_eq!(now.register,was.register,"{name} key {n}: live register");
        assert_eq!(now.pages,was.pages,"{name} key {n}: drawn pages");
        assert_eq!(now.accessibility,was.accessibility,"{name} key {n}: accessibility");
        assert_eq!(now.keyboard,was.keyboard,"{name} key {n}: protected focus order");
    }
    if rt.state.ledger.as_ref().is_some_and(|p|p.snapshot.running)
        || rt.state.flight.is_some() || rt.state.view_memo.live_register().0
        || !rt.state.view_memo.drawn_pages().is_empty() {
        assert_eq!(rt.state.view_memo.column_hits.get(),0,"{name}: actual running/page register is always cold");
    }
    assert_eq!(rt.state.draft.text,final_draft,"{name} same actual typed/deleted words");
    if accepted{eprintln!("JOB237 scene {name}: 20 key events, {} column hits",rt.state.view_memo.column_hits.get());}
    else{eprintln!("JOB237 scene {name}: composer cannot take focus, mounted tree/paint only");}
    accepted
}


#[test]
fn job237_empty_command_and_mention_boundaries_do_not_reuse_the_column(){
    let mut rt=window(1,false,"ordinary",true);
    for _ in 0..4{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.column_hits.get()>0);
    rt.update(|s,_|s.draft.replace_text("x"));rt.frame(TICK);
    key(&mut rt,rune::Key::Backspace);
    assert!(rt.state.draft.text.is_empty());
    // Job238 now asks whether the empty transition can reuse the transcript.
    // The mounted test below compares the real Send, tree and paint across
    // both directions. Command and mention still must never be reused.
    let hits=rt.state.view_memo.column_hits.get();
    for ch in ["/","a","b"]{key(&mut rt,rune::Key::Text(ch.into()));}
    // The popup itself may cause an unrelated invalidation. Continue a
    // genuinely unmatched command after its menu has left, to exercise
    // the draft guard rather than an unrelated layout notification.
    for _ in 0..12{key(&mut rt,rune::Key::Text("z".into()));}
    assert!(crate::composer_wiring::slash_choices_now(&rt.state).is_empty());
    assert!(rt.state.draft.text.starts_with("/abzz"));
    assert_eq!(rt.state.view_memo.column_hits.get(),hits,"slash draft remains cold");
    rt.update(|s,_|s.draft.replace_text("seed"));
    rt.frame(TICK);
    let hits=rt.state.view_memo.column_hits.get();
    for ch in ["@","a","b"]{key(&mut rt,rune::Key::Text(ch.into()));}
    assert_eq!(rt.state.view_memo.column_hits.get(),hits,"mention draft remains cold");
}

#[test]
fn job238_the_first_and_last_letter_rebuild_send_but_keep_the_static_transcript(){
    #[inline(never)]
    fn run(cold:bool)->(Vec<Scene>,usize) {
        let mut s=state(1,cold,"ordinary",true);
        s.demo=false;s.engine=Some(Kind::Native);
        s.selected_ready=true;s.route_can_run=true;s.nothing_installed=false;
        s.browser.initialized=true;s.draft.replace_text("x");
        let mut rt=mount(s);
        let send=|rt:&rune::Runtime<State>|rt.elements().into_iter()
            .find(|e|e.key.as_deref()==Some("send")&&!e.exiting).expect("actual Send");
        assert!(send(&rt).focusable,"the one letter enables the actual Send");
        let mut scenes=Vec::new();
        let mut empty_hits=0;
        for n in 0..20 {
            let empty=n%2==0;
            let before=rt.state.view_memo.column_hits.get();
            key(&mut rt,if empty{rune::Key::Backspace}else{rune::Key::Text("x".into())});
            assert_eq!(rt.state.draft.text.is_empty(),empty);
            assert_eq!(send(&rt).focusable,!empty,"real Send follows the first/last letter");
            if empty{empty_hits+=rt.state.view_memo.column_hits.get()-before;}
            scenes.push(scene(&rt));
        }
        (scenes,empty_hits)
    }
    let (cold,_)=run(true);let (kept,hits)=run(false);
    assert!(kept==cold,"the same whole tree, paint, pages and live registers");
    assert!(hits>0,"the column actually reuses on a real deletion to empty");
}

#[test]
fn job237_fold_copy_link_type_permission_and_end_update_the_next_drawn_column(){
    use locust_core::pull_requests::{PullLinkAddress,LinkedPullRequest,PullRequestState,PullLinkChecks};
    let mut rt=window(1,false,"ordinary",true);
    for _ in 0..4{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.column_hits.get()>0);
    let fold=rt.elements().into_iter().find(|e|!e.exiting && e.key.as_deref().is_some_and(|k|k.starts_with("fold/")))
        .expect("actual work disclosure");
    let fold_key=fold.key.unwrap();
    press(&mut rt,&fold_key);
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some(&fold_key)&&e.expanded==Some(true)));
    press(&mut rt,"composer");
    key(&mut rt,rune::Key::Text("x".into()));
    // Copied receipt changes Copy's drawn words even though the reply did not.
    let reply=rt.state.ledger.as_ref().unwrap().items.iter().find_map(|i|match i{ledger::Item::Assistant{text,..}=>Some(text.clone()),_=>None}).unwrap();
    rt.update(|s,_|s.copy_feedback=Some(crate::reply_actions::settle_copy_feedback(&reply,true,std::time::Instant::now())));
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.label.as_deref().is_some_and(|t|t.contains("Copied"))||e.text.as_deref()==Some("Copied")),"Copy's actual receipt");
    rt.update(|s,_|{
        s.copy_feedback=None;
        let pane=s.ledger.as_mut().unwrap();
        for item in &mut pane.items{if let ledger::Item::Assistant{text,..}=item{*text="See [the made-up pull request](https://github.com/example/test/pull/42).".into();}}
        pane.snapshot.items=pane.items.clone();
    });
    key(&mut rt,rune::Key::Text("x".into()));
    let pr=PullLinkAddress{owner:"example".into(),repo:"test".into(),number:42};
    rt.update(|s,_|{
        s.pr.link_watch.show(&[pr.clone()],10_000,|_|false);
        s.pr.link_watch.finish_read(&pr,Some(LinkedPullRequest{state:PullRequestState::Merged,checks:PullLinkChecks::Passing,
            passed:1,failed:0,running:0,total:1}),10_000,|_|false);
    });
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("Merged"))||e.label.as_deref().is_some_and(|t|t.contains("Merged"))),"the held link's new standing is drawn");
    let before=rt.elements().into_iter().find(|e|e.text.as_deref().is_some_and(|t|t.contains("made-up pull request"))).unwrap().text_style.unwrap().size;
    rt.update(|s,_|s.settings_panel.settings.reply_size="largest".into());
    key(&mut rt,rune::Key::Text("x".into()));
    let after=rt.elements().into_iter().find(|e|e.text.as_deref().is_some_and(|t|t.contains("made-up pull request"))).unwrap().text_style.unwrap().size;
    assert!(after>before,"the changed reply font size is actually drawn");
    // A waiting command belongs to this exact turn and must appear, not
    // be hidden behind a retained previously-completed column.
    rt.update(|s,_|{
        let mission=s.ledger.as_ref().unwrap().snapshot.tip.clone();
        s.pending_approvals=vec![approval::Request{approval_id:"made-up-approval".into(),mission_id:mission,runtime:"codex".into(),
            kind:approval::Kind::Command,summary:"Run a made-up command".into(),detail:"echo fixture".into(),cwd:None,
            requested_at:"2026-12-01T12:00:00Z".into(),always_covers:None,always_key:None,data_sent_says:None,
            reversible_says:None,patch:None,skippable:false,answer_in:None,claude_input:None,questions:Vec::new()}];
        s.ledger.as_mut().unwrap().snapshot.running=true;
    });
    rt.frame(TICK);
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("echo fixture"))),"the newly waiting command");
    rt.update(|s,_|{
        s.pending_approvals.clear();
        let pane=s.ledger.as_mut().unwrap();
        pane.snapshot.running=false;
        pane.snapshot.live=None;
        pane.items.push(ledger::Item::Assistant{item_id:"end".into(),text:"The made-up turn ended.".into(),r#final:true});
        pane.snapshot.items=pane.items.clone();
    });
    rt.frame(TICK);
    assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("The made-up turn ended."))));
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains("echo fixture"))));
}

#[inline(never)]
fn running_work(cold:bool,turns:usize)->Box<State>{
    let mut s=state(turns,cold,"command",true);
    let pane=s.ledger.as_mut().unwrap();
    // Each earlier answer has a completed command, counted recorded
    // edit and ordinary code/table; the newest one is still speaking.
    let mut work=Vec::new();
    let total=pane.items.len();
    for (at,item) in std::mem::take(&mut pane.items).into_iter().enumerate(){
        if let ledger::Item::Assistant{item_id,mut text,..}=item{
            let latest=at+2==total;
            let path=format!("made-up/{item_id}.rs");
            work.push(ledger::Item::Tool{name:"file_change".into(),status:ledger::Status::Done,
                summary:path.clone(),detail:Box::new(ledger::ToolDetail{
                    id:format!("edit-{item_id}"),finished:true,patch:Some(locust_core::activity_entries::Patch{
                        text:format!("--- a/{path}\n+++ b/{path}\n@@ -1 +1,2 @@\n old\n+new\n"),
                        added:1,removed:0,truncated:false}),..Default::default()})});
            text.push_str("\n\n```rust\nfn made_up() -> usize { 42 }\n```\n\n| Case | Result |\n| --- | --- |\n| Edit | Kept |");
            if latest{text.push_str("\n\nLast answer is arriving.");}
            work.push(ledger::Item::Assistant{item_id,text,r#final:!latest});
        }else if !(at+1==total&&matches!(item,ledger::Item::Trace(_))){
            work.push(item);
        }
    }
    pane.items=work;pane.snapshot.items=pane.items.clone();pane.snapshot.running=true;
    let at="2026-12-01T12:00:00Z";
    let events=[serde_json::json!({"type":"run.started","occurredAt":at,"payload":{}}),
        serde_json::json!({"type":"tool.started","occurredAt":at,"payload":{
            "itemId":"named-live-call","toolKind":"commandExecution","name":"shell","command":"made-up running command"}})];
    pane.snapshot.live=locust_core::thread_view::live_line_in(&events,true,at,false,None,false);
    let tip=pane.snapshot.tip.clone();
    let header=pane.header.clone();
    let conversation=pane.conversation.conversation_id.clone().unwrap();
    s.scene_live_now_ms=Some(chrono::DateTime::parse_from_rfc3339(at).unwrap().timestamp_millis()+3_000);
    s.conversations.get_mut(&header.id).unwrap().conversation_id=Some(conversation.clone());
    s.flight=Some(Flight{teammate_id:header.id.clone(),conversation_id:Some(conversation.clone()),
        header:Some(header),after_tip:None,message:None});
    s.own_turn=Some(OwnTurn{conversation,tip:Some(tip),before:None});
    let history=conversation_history_key(&s);s.earlier_turn_budgets.insert(history,1000);
    s
}

#[inline(never)]
fn running_work_frames(cold:bool)->(Vec<Scene>,usize,usize,usize){
    let mut rt=mount(running_work(cold,10));
    let items=rt.state.ledger.as_ref().unwrap().items.len();
    let last=item_key(&rt.state,items-1);
    assert!(rt.find("thread-live-line").is_some());
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("live-step-orb")),"real running orb");
    assert!(rt.state.view_memo.live_register().0);
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some(&last)),"actual live reply is mounted");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Question 0.")),"the earlier work is mounted too");
    let mut seen=Vec::new();
    for n in 0..20{
        if n==6 {
            // A live receipt, not a draft edit. Keep the newest reply
            // and clock outside the retained earlier children.
            rt.update(|s,_|{
                let pane=s.ledger.as_mut().unwrap();
                if let Some(ledger::Item::Assistant{text,..})=pane.items.last_mut(){text.push_str(" New live words.");}
                pane.snapshot.items=pane.items.clone();
                s.scene_live_now_ms=Some(s.scene_live_now_ms.unwrap()+1_000);
            });
        }
        key(&mut rt,if n<10{rune::Key::Text("x".into())}else{rune::Key::Backspace});
        assert!(rt.state.view_memo.live_register().0);
        if n>=6{
            assert!(rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|t|t.contains("New live words."))));
            assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("live-step-time")&&e.text.as_deref()==Some("4s")));
        }
        seen.push(scene(&rt));
    }
    assert_eq!(rt.state.draft.text,"seed");
    let (hits,prefix,tail)=(rt.state.view_memo.prefix_hits.get(),rt.state.view_memo.prefix_rows.get(),rt.state.view_memo.tail_rows.get());
    // The terminal receipt immediately removes the live register and
    // draws the last completed turn's own foot.
    let last_trace=rt.state.ledger.as_ref().unwrap().items.len();
    rt.update(|s,_|{
        let pane=s.ledger.as_mut().unwrap();
        if let Some(ledger::Item::Assistant{r#final,..})=pane.items.last_mut(){*r#final=true;}
        pane.items.push(ledger::Item::Trace(locust_core::activity_trace::Trace::default()));
        pane.snapshot.items=pane.items.clone();pane.snapshot.running=false;pane.snapshot.live=None;
        s.flight=None;s.own_turn=None;
    });
    rt.frame(TICK);
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some("thread-live-line")));
    assert!(!rt.state.view_memo.live_register().0);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref().is_some_and(|k|k.ends_with(&format!("/foot/{last_trace}/turn-foot")))),
        "the just-ended edited turn wears its own real foot");
    seen.push(scene(&rt));
    (seen,hits,prefix,tail)
}

#[test]
fn job239_a_running_reply_retains_only_earlier_rows_and_keeps_the_identical_scene(){
    let (cold,cold_hits,cold_prefix,cold_tail)=running_work_frames(true);
    assert_eq!((cold_hits,cold_prefix,cold_tail),(0,0,0),"the independent ordinary traversal");
    let (kept,hits,prefix,tail)=running_work_frames(false);
    assert!(cold==kept,"every mounted element, paint instance and register is identical");
    assert!(prefix>0&&tail>0,"both real traversal ranges ran");
    assert!(hits>0,"earlier work was actually reused during ordinary typing");
}

#[test]
fn job239_a_live_prefix_never_keeps_an_earlier_record_after_it_changes(){
    let mut rt=mount(running_work(false,3));
    for _ in 0..8{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.prefix_hits.get()>0);
    let old=rt.state.view_memo.prefix_rows.get();
    rt.update_if(|s,_|{
        let pane=s.ledger.as_mut().unwrap();
        if let ledger::Item::User(words)=&mut pane.items[0]{*words="Changed older question.".into();}
        // A handler that declines is not a proof its write was harmless.
        false
    });
    key(&mut rt,rune::Key::Text("x".into()));
    assert!(rt.state.view_memo.prefix_rows.get()>old,"unknown/non-text handler rebuilds earlier work");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Changed older question.")));
    assert!(rt.state.view_memo.live_register().0);
}

#[test]
fn job239_queue_and_stop_stay_live_after_the_earlier_rows_were_reused(){
    // The process-wide engine fixture must never leak into the test suite.
    const CHILD:&str="LOCUST_JOB239_PREFIX_QUEUE_STOP_CHILD";
    if std::env::var_os(CHILD).is_none(){
        let name=concat!(module_path!(),"::job239_queue_and_stop_stay_live_after_the_earlier_rows_were_reused");
        let output=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",name.split_once("::").unwrap().1,"--nocapture"])
            .env(CHILD,"1").output().unwrap();
        assert!(output.status.success()&&String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
        return;
    }
    use std::sync::{Arc,Mutex,mpsc};
    struct Fake {
        id:String,
        calls:Mutex<Vec<String>>,
        release:Mutex<mpsc::Receiver<()>>,
    }
    impl locust_core::engine_api::EngineApi for Fake{
        fn presentation_snapshot(&self)->Option<Arc<locust_core::engine_api::PresentationReads>>{
            Some(locust_core::engine_api::PresentationReads::from_local(self))
        }
        fn send(&self,_:native::Send,_:native::Origin)->Result<engine::Started,String>{panic!("a queue press must never launch")}
        fn stop(&self,id:&str)->Result<String,String>{
            self.calls.lock().unwrap().push(id.into());
            self.release.lock().unwrap().recv_timeout(Duration::from_secs(30)).map_err(|_|"fixture Stop not released".to_owned())?;
            Ok("Stopped".into())
        }
        fn owns(&self,id:&str)->bool{id==self.id}
        fn running(&self)->Vec<String>{vec![self.id.clone()]}
        fn waiting(&self)->Vec<approval::Request>{Vec::new()}
        fn decide(&self,_:&str,_:approval::Decision,_:Option<String>)->Result<(),String>{unreachable!()}
        fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{unreachable!()}
        fn save_rule_and_decide(&self,_:&approval::Request,_:locust_core::approval_rules::RuleEffect)->Result<(),String>{unreachable!()}
        fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{unreachable!()}
        fn shut_down(&self){}
        fn wait_for_shutdown(&self){}
        fn room_notices(&self)->Vec<locust_core::room_tasks::RoomNotice>{Vec::new()}
    }
    let (_temp,root)=crate::messages::a_page_runs_tests::temp("running-prefix-queue");
    let mut s=running_work(false,3);
    let mission=s.ledger.as_ref().unwrap().snapshot.tip.clone();
    let (release,wait)=mpsc::channel();
    let fake=Arc::new(Fake{id:mission.clone(),calls:Mutex::new(Vec::new()),release:Mutex::new(wait)});
    locust_core::engine_api::install(fake.clone()).unwrap();
    s.demo=false;s.engine=Some(Kind::Native);
    s.browser.initialized=true;
    s.data=Some(store::Store::new(root.join("native"),root.join("electron")).unwrap());
    crate::read_engine_presentation(&mut s);
    let (wake,ready)=mpsc::channel();
    s.queue_io.set_waker(Arc::new(move||{let _=wake.send(());}));
    crate::composer_wiring::begin_queue_for_test(&mut s);
    let mut rt=mount(s);
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while rt.state.queue_io.blocked(){
        rt.update_if(crate::composer_wiring::poll_queue_io);rt.frame(TICK);
        if !rt.state.queue_io.blocked(){break;}
        assert!(std::time::Instant::now()<until,"the initial queue read");
        let _=ready.recv_timeout(Duration::from_millis(50));
    }
    for _ in 0..6{key(&mut rt,rune::Key::Text("x".into()));}
    assert!(rt.state.view_memo.prefix_hits.get()>0);
    let words=rt.state.draft.text.clone();
    key(&mut rt,rune::Key::Enter);
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while rt.state.queue_rows.is_empty() {
        rt.update_if(crate::composer_wiring::poll_queue_io);rt.frame(TICK);
        if !rt.state.queue_rows.is_empty(){break;}
        assert!(std::time::Instant::now()<until,"the actual Queue press was not saved");
        let _=ready.recv_timeout(Duration::from_millis(50));
    }
    assert_eq!(rt.state.queue_rows[0].text,words);
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some(&words)),"the saved message is drawn on its queued bubble");
    assert!(rt.state.draft.text.is_empty());
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("send")&&e.label.as_deref()==Some("Stop the running reply")));
    press(&mut rt,"send");
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some("live-step-label")&&e.text.as_deref()==Some("Stopping…")));
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while fake.calls.lock().unwrap().is_empty(){
        assert!(std::time::Instant::now()<until,"the actual Stop press reached its worker");
        std::thread::yield_now();
    }
    assert_eq!(*fake.calls.lock().unwrap(),vec![mission]);
    release.send(()).unwrap();
}

// Mount the real column against the same admitted running ledger as 239,
// without its surrounding input resetting the very gate under examination.
// The real memo is opened for the view and the real rows must appear.
// Counting actual finished_prefix entry (not an inferred flag) establishes
// that each guard denies even the *attempt* to retain earlier children.
#[inline(never)]
fn job240_prefix_probe(s:Box<State>)->Box<rune::Runtime<State>>{
    let mut rt=Box::new(rune::Runtime::with_text(*s,|s,_|{
        let _opened=s.view_memo.open();
        let pane=s.ledger.as_ref().unwrap();
        crate::messages::message_column_mounted(&pane.items,&pane.header.name,&Palette::new(true),s,720.0)
    },(800.0,860.0),rune::Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(TICK);rt.frame(TICK);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("Question 0.")),
        "the actual earlier question was mounted");
    rt
}
#[inline(never)]
fn job240_prefix_guard_case(label:&str,alter:fn(&mut State)){
    let mut s=running_work(false,3);
    s.draft.focused=true;
    alter(&mut s);
    let rt=job240_prefix_probe(s);
    assert_eq!(rt.state.view_memo.prefix_attempts.get(),0,"{label}: the real column must not enter the retained-prefix memo");
    // An admission guard is a proof about the actual scene too, not only
    // that a memo wasn't attempted. Compare every drawn field and input road.
    let guarded=scene(&rt);
    drop(rt);
    let mut cold=running_work(true,3);
    cold.draft.focused=true;
    alter(&mut cold);
    let cold=job240_prefix_probe(cold);
    assert!(guarded==scene(&cold),"{label}: cold tree, paint or accessibility differs");
}
#[test]
fn job240_running_prefix_requires_every_admission_receipt_part(){
    let mut ready=running_work(false,3);ready.draft.focused=true;
    let rt=job240_prefix_probe(ready);
    assert!(rt.state.view_memo.prefix_attempts.get()>0,"control: eligible real prefix enters the memo");
    let eligible=scene(&rt);
    drop(rt);
    let mut ready_cold=running_work(true,3);ready_cold.draft.focused=true;
    let rt=job240_prefix_probe(ready_cold);
    assert!(eligible==scene(&rt),"the eligible prefix and cold view agree too");
    drop(rt);
    let cases:[(&str,fn(&mut State));9]=[
        ("running",|s|s.ledger.as_mut().unwrap().snapshot.running=false),
        ("live",|s|s.ledger.as_mut().unwrap().snapshot.live=None),
        ("tip",|s|s.ledger.as_mut().unwrap().snapshot.tip.clear()),
        ("pane after-tip",|s|s.ledger.as_mut().unwrap().after_tip=Some("old-tip".into())),
        ("opening",|s|s.opening_teammate=Some("other-teammate".into())),
        ("flight owner",|s|s.flight.as_mut().unwrap().teammate_id="other-teammate".into()),
        ("flight conversation",|s|s.flight.as_mut().unwrap().conversation_id=Some("other-conversation".into())),
        ("flight unsent words",|s|s.flight.as_mut().unwrap().message=Some("Not admitted yet".into())),
        ("flight after-tip",|s|s.flight.as_mut().unwrap().after_tip=Some("old-tip".into())),
    ];
    for (label,alter) in cases{job240_prefix_guard_case(label,alter);}
}
#[test]
fn job240_running_prefix_does_not_hold_a_stop_or_send_in_flight(){
    job240_prefix_guard_case("stop receipt",|s|s.stopping_receipt_pending=true);
    for stopping in [true,false] {
        let mut expected=None;
        for cold in [true,false] {
            let mut s=running_work(cold,3);s.draft.focused=true;
            let (release,wait)=std::sync::mpsc::channel::<()>();
            if stopping {
                s.stopping.request((),move |_|{
                    let _=wait.recv_timeout(Duration::from_secs(30));
                    ("synthetic-mission".into(),Ok("Stopped".into()))
                });
                assert!(s.stopping.is_pending());
            }else{
                s.sending.request((),move |_|{
                    let _=wait.recv_timeout(Duration::from_secs(30));
                    Err("synthetic refusal".into())
                });
                assert!(s.sending.is_pending());
            }
            let rt=job240_prefix_probe(s);
            let count=rt.state.view_memo.prefix_attempts.get();
            let drawn=scene(&rt);
            release.send(()).unwrap();
            assert_eq!(count,0,"held worker stopping={stopping}");
            if cold{expected=Some(drawn);}else{
                assert!(expected.as_ref()==Some(&drawn),"held worker stopping={stopping}: cold scene");
            }
        }
    }
}
#[test]
fn job240_prefix_boundary_needs_a_real_user_and_previous_foot(){
    job240_prefix_guard_case("missing previous Trace",|s|{
        let pane=s.ledger.as_mut().unwrap();
        let start=pane.items.iter().rposition(|i|matches!(i,ledger::Item::User(_))).unwrap();
        assert!(matches!(pane.items[start-1],ledger::Item::Trace(_)));
        pane.items.remove(start-1);
        pane.snapshot.items=pane.items.clone();
    });
    job240_prefix_guard_case("check-fix is not a user's turn",|s|{
        let pane=s.ledger.as_mut().unwrap();
        let item=pane.items.iter_mut().rev().find(|i|matches!(i,ledger::Item::User(_))).unwrap();
        *item=ledger::Item::CheckFix{command:"synthetic check".into(),fix:1,of:2,prompt:"Fix it.".into()};
        pane.snapshot.items=pane.items.clone();
    });
    job240_prefix_guard_case("previous plan belongs to live presentation",|s|{
        let pane=s.ledger.as_mut().unwrap();
        let at=pane.items.iter().rposition(|i|matches!(i,ledger::Item::Plan{..})).unwrap();
        // Without a plan in the current turn, the live presentation
        // attaches to the last older full plan.
        pane.items.remove(at);
        pane.snapshot.items=pane.items.clone();
        pane.snapshot.live.as_mut().unwrap().plan=Some(vec![locust_core::thread_view::PlanStepView{
            text:"Synthetic live step".into(),state:"running"}]);
    });
    job240_prefix_guard_case("dynamic earlier item",|s|{
        let pane=s.ledger.as_mut().unwrap();
        pane.items.insert(1,ledger::Item::Note{level:"info".into(),text:"Synthetic later receipt.".into()});
        pane.snapshot.items=pane.items.clone();
    });
}
#[test]
fn job240_prefix_eligibility_is_not_inherited_after_the_version_changes(){
    let run=|cold|{
        let mut s=running_work(cold,3);s.draft.focused=true;
        let mut rt=job240_prefix_probe(s);
        let before=rt.state.view_memo.prefix_attempts.get();
        if !cold{assert!(before>0);}
        rt.update(|s,_|{
            let pane=s.ledger.as_mut().unwrap();
            // In-place row substitution: pointer/length can remain the same.
            pane.items[1]=ledger::Item::Note{level:"info".into(),text:"A later visible receipt.".into()};
            pane.snapshot.items=pane.items.clone();
        });
        rt.frame(TICK);
        assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("A later visible receipt.")));
        assert_eq!(rt.state.view_memo.prefix_attempts.get(),before,"old eligible version must not authorize a changed prefix");
        scene(&rt)
    };
    assert!(run(true)==run(false),"a changed older record has the identical cold scene");
}

#[test]
fn job240_real_running_prefix_respects_the_shared_cold_gates(){
    // Each case starts from the same positive admitted-prefix fixture,
    // toggles only the named input, and mounts the actual transcript.
    let cases:&[(&str,fn(&mut State))]=&[
        ("loading",|s|s.ledger.as_mut().unwrap().loading=true),
        ("approval",|s|{
            let mission=s.ledger.as_ref().unwrap().snapshot.tip.clone();
            s.pending_approvals=vec![approval::Request{approval_id:"synthetic-approval".into(),mission_id:mission,runtime:"codex".into(),
                kind:approval::Kind::Command,summary:"Run a synthetic command".into(),detail:"echo fixture".into(),cwd:None,
                requested_at:"2026-12-01T12:00:00Z".into(),always_covers:None,always_key:None,data_sent_says:None,
                reversible_says:None,patch:None,skippable:false,answer_in:None,claude_input:None,questions:Vec::new()}];
        }),
        ("reply copy receipt",|s|s.copy_feedback=Some(crate::reply_actions::settle_copy_feedback("synthetic words",true,std::time::Instant::now()))),
        ("shell copy receipt",crate::activity_drawers::job240_hold_shell_copy_for_guard),
        ("plan peek",crate::messages::job240_hold_plan_peek_for_guard),
        ("status change",|s|s.status_change=Some(crate::reply_actions::StatusChange{reply:0,tone:"waiting".into(),item:"synthetic-item".into()})),
        ("selection Ask",|s|s.selection_ask=Some(crate::side_chat::SelectionAskState{scope:"synthetic-scope".into(),text:"Selected words".into()})),
        ("Find",|s|s.find_open=true),
        ("model menu",|s|s.model_menu=Some("synthetic-menu".into())),
        ("mode menu",|s|s.mode_menu=true),
        ("plus menu",|s|s.plus_menu=true),
        ("references menu",|s|s.reference_menu=true),
        ("row menu",|s|s.row_menu=Some(crate::context_menu::MenuState::default())),
        ("palette",|s|s.palette_open=true),
        ("handoff menu without model menu",|s|{
            s.engine=Some(Kind::Native);
            s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap().run_id=Some("synthetic-run".into());
            let crate::live_handoff::Availability::Available(source)=crate::live_handoff::availability(s)
                else{panic!("actual live handoff source")};
            s.handoff_menu=Some(source);
            assert!(s.model_menu.is_none(),"independent from ordinary model menu");
        }),
        ("earlier edit",|s|{
            let pane=s.ledger.as_ref().unwrap();
            s.edit.editing=Some(crate::edit_message::Editing{conversation:pane.conversation.conversation_id.clone().unwrap(),
                tip:pane.snapshot.tip.clone(),turn:"fixture-turn-0".into(),before:None,set_aside:Vec::new(),folder:None,offer:None,put_back:false,key:None,kept:Default::default()});
        }),
        ("own command ask",|s|s.own_commands.ask=Some(crate::own_commands_ui::Ask{
            name:"synthetic-command".into(),source:locust_core::own_commands::Source::Project,args:String::new(),
            lines:vec!["echo fixture".into()],target:None,at_press:String::new(),context:None})),
        ("cloud enabled",|s|s.cloud_computer.switch=true),
        ("historical cloud meta",|s|s.ledger.as_mut().unwrap().snapshot.turn_metas[0].cloud_computer=true),
        ("draft unfocused",|s|s.draft.focused=false),
        ("IME preedit",|s|s.draft.preedit=Some(("synthetic composition".into(),None))),
        ("slash draft",|s|s.draft.replace_text("  /fixture")),
        ("shell draft",|s|s.draft.replace_text("  !fixture")),
        ("scene popup",|s|s.scene_popup=ComposerScenePopup::Blocked),
        ("mention draft",|s|s.draft.replace_text("Hello @fixture")),
        ("peer link",|s|s.ledger.as_mut().unwrap().snapshot.peer_links.push(("synthetic-turn".into(),ledger::PeerLink{
            direction:"out".into(),message_id:"synthetic-message".into(),peer_teammate_id:"synthetic-peer".into(),
            occurred_at:"2026-12-01T12:00:00Z".into()}))),
        ("workroom messages",|s|{
            let message=locust_core::workroom::Message{message_id:"synthetic-message".into(),sequence:1,
                from:locust_core::workroom::Party{teammate_id:"synthetic-peer".into(),name:"Peer".into()},
                from_mission:"synthetic-turn".into(),to:locust_core::workroom::Party{teammate_id:"synthetic-target".into(),name:"Target".into()},
                text:"A made-up exchange".into(),posted_at:"2026-12-01T12:00:00Z".into(),observed:None};
            s.workroom_messages.insert(message.message_id.clone(),message);
        }),
        ("pet rig",|s|{
            s.looks.insert("synthetic-peer".into(),locust_core::native::FaceLook{
                pet:Some(locust_core::bot_spec::PetRef{source:locust_core::bot_spec::PetSource::Bundled,id:"synthetic-pet".into(),screen:None}),
                ..Default::default()});
        }),
        ("call pieces",|s|{
            s.calls.saved.push(serde_json::json!({"callId":"synthetic-call","teammateId":"synthetic-peer","name":"Peer",
                 "startedAt":1000,"endedAt":2000,"afterMissionId":"fixture-turn-0",
                 "lines":[{"role":"you","text":"Synthetic call words","at":1100}],"turns":[]}));
            assert!(!crate::call_words::pieces(s).is_empty());
        }),
    ];
    for &(label,alter) in cases {job240_prefix_guard_case(label,alter);}
}
#[test]
fn job240_running_prefix_respects_the_old_cloud_sidecar_without_the_switch(){
    // No account or service: a historical sidecar on a temporary local
    // profile is sufficient evidence that the old row is dynamic.
    let (_temp,root)=crate::messages::a_page_runs_tests::temp("prefix-cloud-receipt");
    let store=crate::store::Store::new(root.join("native"),root.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    std::fs::write(store.electron().join("cloud-turns.json"),serde_json::json!({
        "tasks":{"t_synthetic":{"taskId":"t_synthetic","codespace":"made-up-space","repo":"example/fixture","branch":"main"}},
        "turns":{"fixture-turn-0":{"missionId":"fixture-turn-0","taskId":"t_synthetic","state":"none"}}
    }).to_string()).unwrap();
    let run=|cold|{
        let mut s=running_work(cold,3);s.draft.focused=true;s.data=Some(store.clone());
        assert!(!s.cloud_computer.switch);
        assert!(s.ledger.as_ref().unwrap().snapshot.turn_metas.iter().all(|m|!m.cloud_computer));
        let rt=job240_prefix_probe(s);
        assert_eq!(rt.state.view_memo.prefix_attempts.get(),0,"old sidecar alone denies reuse");
        scene(&rt)
    };
    assert!(run(true)==run(false),"historical sidecar is identical cold");
}

// A native layout observation can change between view passes, even though
// the input was a certified local edit. Drive the actual width and compact
// inputs to message_column_mounted independently. This is a defensive
// version-seat fixture, not a replacement for the real resize witness.
#[inline(never)]
fn job240_prefix_aperture_case(marker:&str){
    let run=|cold|{
        let mut s=running_work(cold,3);s.draft.focused=true;
        let mut rt=Box::new(rune::Runtime::with_text(*s,|s,_|{
            let _opened=s.view_memo.open();
            let width=if s.draft.text.contains('w'){540.0}else{700.0};
            s.layout_compact.set(s.draft.text.contains('c'));
            let pane=s.ledger.as_ref().unwrap();
            col().w_full()
                .child(rune::text_input(&s.draft,crate::look::type_::BODY).key("proof-draft")
                    .on_edit_field(|s:&mut State|&mut s.draft)
                    .on_input_key(|_:&mut State,_,tx|{tx.allow_ordinary_text_edit();false}))
                .child(el().key("proof-aperture").w(width).h(1.0))
                .child(crate::messages::message_column_mounted(&pane.items,&pane.header.name,&Palette::new(true),s,width))
        },(800.0,860.0),rune::Env::new(true,1.0),
            rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
        rt.frame(TICK);press(&mut rt,"proof-draft");
        for _ in 0..4{key(&mut rt,rune::Key::Text("z".into()));}
        if !cold{assert!(rt.state.view_memo.prefix_hits.get()>0,"ordinary key actually reused prefix before change");}
        let drawn_width=|rt:&rune::Runtime<State>|rt.elements().into_iter().find(|e|e.key.as_deref()==Some("proof-aperture")).unwrap().rect[2];
        let before_width=drawn_width(&rt);
        let before=rt.state.view_memo.prefix_rows.get();
        let generation=rune::non_text_edit_generation();
        key(&mut rt,rune::Key::Text(marker.into()));
        assert_eq!(rune::non_text_edit_generation(),generation,"only the actual certified field key ran");
        assert_eq!(drawn_width(&rt)<before_width,marker=="w","actual aperture geometry");
        assert_eq!(rt.state.layout_compact.get(),marker=="c");
        if !cold{assert!(rt.state.view_memo.prefix_rows.get()>before,"{marker}: changed version seat rebuilds the real prefix");}
        scene(&rt)
    };
    assert!(run(true)==run(false),"{marker}: changed aperture and compact seat cold scene");
}
#[test]
fn job240_prefix_aperture_and_compact_seats_cannot_share_version(){
    job240_prefix_aperture_case("w");
    job240_prefix_aperture_case("c");
}

/// Replay the same state transitions with and without the retained prefix.
/// Real fold buttons, real composer keys and actual layout state, not a
/// reconstructed subset of a turn's elements.
#[inline(never)]
fn job243_prefix_changes(cold:bool)->Vec<(&'static str,Scene)>{
    let mut s=running_work(cold,4);
    s.appearance=None;
    let mut rt=mount(s);
    let mut scenes=Vec::new();
    let settles=|rt:&mut rune::Runtime<State>|for _ in 0..24{rt.frame(TICK);};
    for _ in 0..5{key(&mut rt,rune::Key::Text("x".into()));}
    scenes.push(("warm typing",scene(&rt)));
    assert!(rt.state.view_memo.live_register().0);
    if !cold{assert!(rt.state.view_memo.prefix_hits.get()>0);}
    let fold=rt.elements().into_iter().find(|e|!e.exiting&&e.role=="button"&&e.expanded==Some(false)
        &&e.key.as_deref().is_some_and(|k|k.starts_with("fold/")&&k.contains("/group/"))).unwrap().key.unwrap();
    rt.update(|_,tx|tx.scroll_into_view_in("messages",fold.clone()));
    settles(&mut rt);
    press(&mut rt,&fold);
    settles(&mut rt);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some(fold.as_str())&&e.expanded==Some(true)));
    scenes.push(("earlier group opened",scene(&rt)));
    press(&mut rt,&fold);
    settles(&mut rt);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some(fold.as_str())&&e.expanded==Some(false)));
    scenes.push(("earlier group closed",scene(&rt)));
    press(&mut rt,"composer");
    key(&mut rt,rune::Key::Text("y".into()));
    scenes.push(("typing after fold",scene(&rt)));
    rt.set_viewport((1120.0,720.0),1.0);
    settles(&mut rt);
    scenes.push(("resized",scene(&rt)));
    rt.update(|s,_|s.settings_panel.settings.reply_size="largest".into());
    settles(&mut rt);
    let big=scene(&rt);
    assert_ne!(big.paint,scenes.last().unwrap().1.paint,"the changed reply size actually changes the drawn text");
    scenes.push(("larger replies",big));
    rt.set_system_dark(false);
    settles(&mut rt);
    let light=scene(&rt);
    assert_ne!(light.paint,scenes.last().unwrap().1.paint,"the changed system theme actually changes the drawn ink");
    scenes.push(("light theme",light));
    let pane=rt.state.ledger.as_ref().unwrap();
    assert!(pane.items.iter().any(|item|matches!(item,ledger::Item::User(words) if words=="Question 0.")));
    rt.update(|s,_|{
        let pane=s.ledger.as_mut().unwrap();
        let end=pane.items.iter().position(|item|matches!(item,ledger::Item::Trace(_))).unwrap();
        pane.items.drain(..=end);
        pane.snapshot.turn_metas.remove(0);
        pane.snapshot.items=pane.items.clone();
    });
    settles(&mut rt);
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("Question 0.")));
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("Question 1.")));
    assert!(rt.state.view_memo.live_register().0);
    scenes.push(("earlier turn removed",scene(&rt)));
    press(&mut rt,"composer");
    key(&mut rt,rune::Key::Text("z".into()));
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("composer")&&e.focused));
    assert_eq!(rt.state.draft.text,"seedxxxxxyz");
    scenes.push(("typing after removal",scene(&rt)));
    scenes
}

#[test]
fn job243_retained_prefix_matches_a_cold_scene_through_fold_resize_font_theme_and_removal(){
    let expected=job243_prefix_changes(true);
    let kept=job243_prefix_changes(false);
    assert_eq!(expected.len(),kept.len());
    for ((label,expected),(actual_label,actual)) in expected.into_iter().zip(kept){
        assert_eq!(label,actual_label);
        assert!(expected.tree==actual.tree,"{label}: whole element tree");
        assert!(expected.paint==actual.paint,"{label}: instances including actual clip/geometry");
        assert_eq!(expected.accessibility,actual.accessibility,"{label}: accessibility");
        assert_eq!(expected.keyboard,actual.keyboard,"{label}: keyboard focus/order");
        assert_eq!((expected.pages,expected.register),(actual.pages,actual.register),"{label}: page and live registration");
    }
}

/// A count, not a check: how many real conversations the column's reuse reaches, and which rows stop the others.
/// `LOCUST_COUNT_LEDGERS=<a folder of mission ledgers>` names a scratch copy; nothing is written and no words are shown.
#[test]
#[ignore = "a count over a folder of ledgers: run by hand with LOCUST_COUNT_LEDGERS"]
fn what_keeps_real_conversations_from_being_reused(){
    use std::collections::{BTreeMap,BTreeSet};
    let Ok(folder)=std::env::var("LOCUST_COUNT_LEDGERS") else {return};
    let folder=std::path::PathBuf::from(folder);
    // One conversation per tip: a turn another one goes on from is in that one's thread already.
    let recent=ledger::try_list_recent(&folder,5_000).unwrap();
    let went_on:BTreeSet<&str>=recent.iter().filter_map(|summary|summary.parent.as_deref()).collect();
    let (mut conversations,mut whole,mut rows,mut kept_rows)=(0,0,0,0);
    let (mut stops,mut only,mut by_row)=(BTreeMap::new(),BTreeMap::new(),BTreeMap::new());
    for summary in recent.iter().filter(|summary|!went_on.contains(summary.mission_id.as_str())) {
        let Ok(snapshot)=ledger::Session::new(folder.clone(),summary.mission_id.clone()).poll() else {continue};
        let items=&snapshot.items;
        let (first,_)=locust_core::thread_view::newest_turn_window(items,locust_core::thread_view::EARLIER_ROWS_SHOWN);
        if items.is_empty() {continue}
        conversations+=1;
        let mut here=BTreeSet::new();
        for item in &items[first..] {
            rows+=1;
            match crate::messages::why_not_static(item) {
                None=>kept_rows+=1,
                Some(why)=>{*by_row.entry(why).or_insert(0)+=1;here.insert(why);}
            }
        }
        if here.is_empty() {whole+=1}
        if here.len()==1 {*only.entry(*here.first().unwrap()).or_insert(0)+=1}
        for why in here {*stops.entry(why).or_insert(0)+=1}
    }
    println!("COUNT {conversations} conversations, {whole} reused whole; {rows} rows drawn, {kept_rows} of them settled");
    for (what,counts) in [("conversations it stops",stops),("conversations only it stops",only),("rows",by_row)] {
        let mut counts:Vec<_>=counts.into_iter().collect();
        counts.sort_by_key(|(_,n):&(&str,i32)|-n);
        println!("COUNT {what}: {counts:?}");
    }
}

#[path="arriving_reply_tests.rs"]
mod arriving_reply_tests;
