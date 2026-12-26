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
        let body=match kind{
            "page"=>format!("Here is a page.\n\n```html\n<!doctype html><html><body><h1>Fixture {n}</h1></body></html>\n```"),
            "picture"=>format!("A picture: ![Synthetic picture {n}](./fixture.png)"),
            _=>format!("### Result {n}\n\nThe **synthetic answer** uses *emphasis*, `code` and [documentation](https://example.invalid/docs).")
        };
        pane.items.push(ledger::Item::Assistant{item_id:format!("reply-{n}"),text:body,r#final:true});
        pane.items.push(ledger::Item::Trace(locust_core::activity_trace::Trace::default()));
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
struct Scene {tree:String,paint:String,pages:String,register:(bool,bool)}
fn scene(rt:&rune::Runtime<State>)->Scene{
    Scene{tree:format!("{:?}",rt.elements()),paint:format!("{:?}",rt.instances),
        pages:format!("{:?}",rt.state.view_memo.drawn_pages()),register:rt.state.view_memo.live_register()}
}
fn compare_frames(turns:usize,kind:&str,dark:bool)->usize{
    let mut cold=window(turns,true,kind,dark);
    let mut expected=Vec::new();
    for n in 0..20{
        key(&mut cold,if n<10{rune::Key::Text("x".into())}else{rune::Key::Backspace});
        expected.push(scene(&cold));
    }
    assert_eq!(cold.state.draft.text,"seed");
    drop(cold);
    let mut rt=window(turns,false,kind,dark);
    if kind=="page"{assert!(!rt.state.view_memo.drawn_pages().is_empty(),"actual page registration");}
    if kind=="live"{assert!(rt.state.view_memo.live_register().0,"actual live register");}
    let before=rt.state.view_memo.column_hits.get();
    for (n,was) in expected.into_iter().enumerate(){
        key(&mut rt,if n<10{rune::Key::Text("x".into())}else{rune::Key::Backspace});
        let now=scene(&rt);
        // Exact whole element list and instance stream, including path,
        // focus, rect, ink, clipping, glyph atlas, motion and a11y fields.
        assert!(now.tree==was.tree,"{kind} {turns} {dark} key {n}: tree differs");
        assert!(now.paint==was.paint,"{kind} {turns} {dark} key {n}: paint differs");
        assert_eq!(now.pages,was.pages);
        assert_eq!(now.register,was.register);
    }
    assert_eq!(rt.state.draft.text,"seed");
    rt.state.view_memo.column_hits.get()-before
}
#[test]
fn job237_an_ordinary_mixed_conversation_reuses_the_same_tree_and_paint_while_typing(){
    for (turns,dark) in [(10,true),(60,false)]{
        let hits=compare_frames(turns,"ordinary",dark);
        assert!(hits>=10,"the ordinary mounted column was reused {hits} times");
    }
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
        .child(rune::text_input(&s.own,rune::TextStyle::new(14.0,400.0)).key("own")
            .on_edit_field(|s:&mut EditFixture|&mut s.own)
            .on_input_key(|_:&mut EditFixture,_,tx|{tx.allow_ordinary_text_edit();false}))
        .child(rune::text_input(&s.other,rune::TextStyle::new(14.0,400.0)).key("unknown")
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
