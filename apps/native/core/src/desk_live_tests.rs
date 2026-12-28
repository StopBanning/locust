use super::*;
use crate::{engine_api::PresentationReads, ledger_write::LedgerWriter, store::Store};
use std::time::Duration;

struct Fixture {
    root:PathBuf,
    store:Store,
    project:PathBuf,
}
impl Fixture {
    fn new()->Self{
        let root=std::env::temp_dir().join(format!("locust-desk-live-{}",crate::invariants::unique_nanos()));
        let own=root.join("native");let electron=root.join("electron");let project=root.join("project");
        for path in [&own,&electron,&project]{std::fs::create_dir_all(path).unwrap();}
        let store=Store::with_codex(own,electron,vec![]).unwrap();
        Self{root,store,project}
    }
    fn writer(&self,id:&str)->LedgerWriter{
        LedgerWriter::create_runtime_with(&self.store,id,"A fixture message","account-default","codex","codex",&[],None,
            &json!({"workspaceId":crate::people::workspace_id(&self.project)})).unwrap()
    }
    fn history(&self,id:&str)->DeskValue{
        let reads=PresentationReads{live_mission_ids:Some(vec![id.into()]),..Default::default()};
        crate::desk_history::read(&self.store,&self.project,Some(&reads),"mission-history:list",&[]).unwrap()
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}

fn word(writer:&mut LedgerWriter,text:&str,final_:bool){
    writer.append("message.delta",json!({"itemId":"reply","operation":"append","text":text,"final":final_,
        "evidence":{"redacted":true,"raw":{"private":"not a public event field"}}}),None).unwrap();
}
fn received(rx:&Receiver<Value>)->Value{rx.recv_timeout(Duration::from_secs(30)).unwrap()}
fn text_of(history:&DeskValue)->String{
    let value=history.to_json_lossy();
    value["data"]["missions"][0]["events"].as_array().unwrap().iter()
        .filter(|e|e["type"]=="message.delta").filter_map(|e|e["payload"]["text"].as_str()).collect()
}

#[test]
fn job220_live_feed_publishes_only_the_written_public_events_in_turn_order(){
    let f=Fixture::new();
    let (_sub,rx)=subscribe(f.store.root());
    let mut writer=f.writer("m_live");
    writer.append("run.started",json!({"runtimeThreadId":"fixture"}),None).unwrap();
    word(&mut writer,"One ",false);
    let batch=[
        crate::runtime::Event{kind:"tool.started".into(),payload:json!({"itemId":"tool","toolKind":"command","name":"Read"}),thread:None},
        crate::runtime::Event{kind:"tool.completed".into(),payload:json!({"itemId":"tool","toolKind":"command","name":"Read","output":"A result"}),thread:None}
    ];
    writer.append_all(&batch).unwrap();
    word(&mut writer,"two",true);
    writer.append("run.completed",json!({"usage":{},"process":{"exitCode":0}}),None).unwrap();
    let events:Vec<_>=(0..6).map(|_|received(&rx)).collect();
    assert_eq!(events.iter().map(|v|v["event"]["type"].as_str().unwrap()).collect::<Vec<_>>(),
        ["run.started","message.delta","tool.started","tool.completed","message.delta","run.completed"]);
    assert_eq!(events.iter().map(|v|v["event"]["sequence"].as_u64().unwrap()).collect::<Vec<_>>(),[1,2,3,4,5,6]);
    assert_eq!(events[1]["event"]["payload"]["text"],"One ");
    assert_eq!(events[4]["event"]["payload"]["text"],"two");
    assert!(!events[1].to_string().contains("not a public event field"));
    assert_eq!(text_of(&f.history("m_live")),"One two");
    assert!(rx.try_recv().is_err());
}

#[test]
fn job220_new_browser_history_cut_keeps_the_whole_reply_exactly_once_after_coming_back(){
    let f=Fixture::new();
    let (old,old_rx)=subscribe(f.store.root());
    let mut writer=f.writer("m_live");
    word(&mut writer,"First ",false);
    assert_eq!(received(&old_rx)["event"]["payload"]["text"],"First ");
    drop(old);
    word(&mut writer,"during absence ",false);
    // The later browser first opens from its durable history. This intentionally
    // races its history read with two incoming fragments.
    let (_new,new_rx)=subscribe(f.store.root());
    let mut page=Delivery::default();
    page.take(Some("fresh-browser"));
    word(&mut writer,"already in history ",false);
    assert!(page.event(received(&new_rx)).is_none());
    let cut=f.history("m_live");
    assert_eq!(text_of(&cut),"First during absence already in history ");
    word(&mut writer,"and after",true);
    assert!(page.event(received(&new_rx)).is_none());
    let after=page.history("fresh-browser","mission-history:list",&cut).unwrap();
    assert_eq!(after.len(),1);
    assert_eq!(after[0]["event"]["sequence"],4);
    // Electron's messageFragments appends this delta to that joined text.
    assert_eq!(format!("{}{}",text_of(&cut),after[0]["event"]["payload"]["text"].as_str().unwrap()),
        "First during absence already in history and after");
    assert!(page.event(after[0].clone()).is_none());
    writer.append("run.completed",json!({"usage":{}}),None).unwrap();
    assert_eq!(page.event(received(&new_rx)).unwrap()["event"]["type"],"run.completed");
}

#[test]
fn job220_slow_live_browser_does_not_hold_the_ledger_writer_or_replay_a_partial_batch(){
    let f=Fixture::new();
    let (sub,_rx)=subscribe(f.store.root());
    let mut writer=f.writer("m_live");
    for _ in 0..=FEED_ITEMS {word(&mut writer,"x",false);}
    assert!(sub.lost.load(Ordering::Acquire),"a full feed cannot keep more records");
    let history=f.history("m_live");
    assert_eq!(history.to_json_lossy()["data"]["missions"][0]["eventCount"],FEED_ITEMS+1);
    assert_eq!(text_of(&history),"x".repeat(FEED_ITEMS+1));
    assert!(crate::invariants::lock(&FEEDS).get(f.store.root()).is_none());
}

#[test]
fn job220_history_fence_never_offers_a_stale_devices_buffer_or_overflow_as_success(){
    let mut page=Delivery::default();
    let update=|seq|json!({"kind":"event","missionId":"m_live","runId":"run_m_live","event":{
        "missionId":"m_live","runId":"run_m_live","sequence":seq,"type":"message.delta","payload":{"text":"one"}}});
    let history=DeskValue::Json(json!({"ok":true,"data":{"missions":[{"missionId":"m_live","eventCount":1,"digest":"known","events":[]}]}}));
    page.take(Some("old"));
    assert!(page.event(update(1)).is_none());
    page.take(Some("new"));
    assert!(page.history("old","mission-history:list",&history).unwrap().is_empty());
    assert!(page.event(update(2)).is_none());
    assert_eq!(page.history("new","mission-history:list",&history).unwrap(),vec![update(2)]);
    page.take(Some("new"));
    for n in 0..=PENDING_ITEMS{assert!(page.event(update(n+1)).is_none());}
    // The record is still read. No word held before the gap is offered as if nothing were missing, and none after it.
    assert!(page.history("new","mission-history:list",&history).unwrap().is_empty());
    assert!(page.event(update(PENDING_ITEMS+2)).is_none());
    page.take(None);
    assert!(page.event(update(3)).is_none());
}

#[test]
fn job220_unwritten_record_never_reaches_the_browser(){
    let f=Fixture::new();
    let (_sub,rx)=subscribe(f.store.root());
    let mut writer=f.writer("m_live");
    let bad=writer.append("message.delta",json!({"itemId":"reply","operation":"not_an_operation","text":"not recorded","final":true}),None);
    assert!(bad.is_err());
    assert!(rx.try_recv().is_err());
    word(&mut writer,"Written",true);
    assert_eq!(received(&rx)["event"]["payload"]["text"],"Written");
    assert!(rx.try_recv().is_err());
    // A valid event whose write is refused is the stronger witness: its
    // public projection is well formed, but the ledger changed underneath.
    let mut second=f.writer("m_changed");
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(&second.path).unwrap().write_all(b" ").unwrap();
    assert!(second.append("message.delta",json!({"itemId":"reply","operation":"append","text":"would have been written","final":true}),None).is_err());
    assert!(rx.try_recv().is_err());
}

#[test]
fn job220_summary_history_row_never_drops_fragments_that_race_its_full_read(){
    let mut page=Delivery::default(); page.take(Some("browser"));
    let update=|seq|json!({"kind":"event","missionId":"m_live","runId":"run_m_live","event":{
        "missionId":"m_live","runId":"run_m_live","sequence":seq,"type":"message.delta","payload":{"text":"one"}}});
    let list=DeskValue::Json(json!({"ok":true,"data":{"missions":[{"missionId":"m_live","eventCount":1,"events":[]}]}}));
    assert!(page.history("browser","mission-history:list",&list).unwrap().is_empty());
    assert!(page.event(update(2)).is_none());
    assert!(page.event(update(3)).is_none());
    let full=DeskValue::Json(json!({"ok":true,"data":{"mission":{"missionId":"m_live","eventCount":2,"digest":"known","events":[]}}}));
    assert_eq!(page.history("browser","mission-history:read",&full).unwrap(),vec![update(3)]);
    assert_eq!(page.event(update(4)),Some(update(4)));
}

#[test]
fn job220_pending_history_is_byte_bounded_as_well_as_item_bounded(){
    let mut page=Delivery::default();page.take(Some("browser"));
    let text="a".repeat(16_384);
    // Fewer than 512 items, and each far below the ledger's record limit.
    for seq in 1..=256{
        assert!(page.event(json!({"kind":"event","missionId":"m_live","runId":"run_m_live","event":{
            "missionId":"m_live","runId":"run_m_live","sequence":seq,"type":"message.delta","payload":{"text":text}}})).is_none());
    }
    let empty=DeskValue::Json(json!({"ok":true,"data":{"missions":[]}}));
    assert!(page.history("browser","mission-history:list",&empty).unwrap().is_empty());
    assert!(page.lost,"what was held is let go of, not handed on");
}

#[test]
fn one_busy_conversation_nobody_opened_never_stops_the_other_live_replies(){
    let mut page=Delivery::default();page.take(Some("browser"));
    let update=|id:&str,seq:u64|json!({"kind":"event","missionId":id,"runId":format!("run_{id}"),"event":{
        "missionId":id,"runId":format!("run_{id}"),"sequence":seq,"type":"message.delta","payload":{"text":"one"}}});
    let list=DeskValue::Json(json!({"ok":true,"data":{"missions":[
        {"missionId":"m_open","eventCount":0,"digest":"known","events":[]},{"missionId":"m_row","eventCount":0,"events":[]}]}}));
    assert!(page.history("browser","mission-history:list",&list).unwrap().is_empty());
    let held=PENDING_ITEMS as u64+1;
    for seq in 1..=held{assert!(page.event(update("m_row",seq)).is_none());}
    assert_eq!(page.event(update("m_open",1)),Some(update("m_open",1)));
    // Words let go of are not skipped over: a read from before them does not open that conversation's feed.
    let whole=|count:u64|DeskValue::Json(json!({"ok":true,"data":{"mission":{"missionId":"m_row","eventCount":count,"digest":"known","events":[]}}}));
    assert!(page.history("browser","mission-history:read",&whole(held-1)).unwrap().is_empty());
    assert!(page.event(update("m_row",held+1)).is_none());
    assert_eq!(page.history("browser","mission-history:read",&whole(held)).unwrap(),vec![update("m_row",held+1)]);
    assert_eq!(page.event(update("m_row",held+2)),Some(update("m_row",held+2)));
}

fn host_with_history(handler:crate::desk_host::DeskHandler,tell:impl Fn(&str,&[crate::desk_host::DeskTell])->bool+Send+Sync+'static)->crate::desk_host::DeskHost{
    use crate::desk_host::{DeskHost,DeskHostDeps,DeskWindow,DeskSender,DeskHelloInfo};
    DeskHost::new(DeskHostDeps{
        handlers:Arc::new(Mutex::new(HashMap::from([("mission-history:list".into(),handler)]))),
        window:Arc::new(||Some(DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:1,destroyed:false}})),
        tell:Arc::new(tell),cover:Arc::new(|_|{}),hello:Arc::new(||Ok(DeskHelloInfo{
            version:"fixture".into(),computer:"fixture".into(),theme:"dark".into()})),
        waiting:Arc::new(Vec::new),changed:None,
    })
}
fn update(seq:u64)->Value{
    json!({"kind":"event","runId":"run_m_live","missionId":"m_live","event":{
        "runId":"run_m_live","missionId":"m_live","sequence":seq,"type":"message.delta","payload":{"text":"one"}}})
}
fn page_at(seq:u64)->DeskValue{
    DeskValue::Json(json!({"ok":true,"data":{"missions":[{"missionId":"m_live","eventCount":seq,"digest":"known","events":[]}]}}))
}
fn call(id:&str)->crate::desk_host::DeskAsk{
    crate::desk_host::DeskAsk::Call{id:id.into(),channel:"mission-history:list".into(),args:"[]".into()}
}
fn take(host:&crate::desk_host::DeskHost,id:&str)->u64{
    host.handle("browser",&[crate::desk_host::DeskAsk::Take{id:id.into()}]);
    host.live_epoch().1
}
fn event_sequence(tells:&[crate::desk_host::DeskTell])->Vec<u64>{
    tells.iter().filter_map(|item|match item{
        crate::desk_host::DeskTell::Ev{channel,args} if channel=="codex-mission:update"=>
            serde_json::from_str::<Value>(args).ok().and_then(|v|v[0]["event"]["sequence"].as_u64()),
        _=>None,
    }).collect()
}

#[test]
fn job220_real_host_puts_the_history_reply_before_its_live_events_and_drops_old_page_callbacks(){
    use crate::desk_host::DeskTell;
    let sent=Arc::new(Mutex::new(Vec::new()));
    let copy=sent.clone();
    let host=host_with_history(Arc::new(|_,_|Ok(page_at(1))),move|_,items|{copy.lock().unwrap().extend_from_slice(items);true});
    let old=take(&host,"take-old");
    host.mirror_persisted_event("browser",old,Some(update(1)));
    host.mirror_persisted_event("browser",old,Some(update(2)));
    host.handle("browser",&[call("old-history")]);host.flush();
    let first=sent.lock().unwrap().clone();
    assert_eq!(event_sequence(&first),[2]);
    let answer=first.iter().position(|x|matches!(x,DeskTell::ResOk{id,..} if id=="old-history")).unwrap();
    let event=first.iter().position(|x|matches!(x,DeskTell::Ev{..})).unwrap();
    assert!(answer<event);
    sent.lock().unwrap().clear();
    let new=take(&host,"take-new");
    assert_ne!(old,new);
    host.mirror_persisted_event("browser",old,Some(update(5)));
    host.mirror_persisted_event("elsewhere",new,Some(update(6)));
    host.mirror_persisted_event("browser",new,Some(update(3)));
    host.handle("browser",&[call("new-history")]);host.flush();
    assert_eq!(event_sequence(&sent.lock().unwrap()),[3]);
}

#[test]
fn job220_old_history_worker_cannot_move_a_same_pairings_fresh_page_cut(){
    use crate::desk_host::DeskTell;
    let (entered,heard)=mpsc::channel();
    let (release,wait)=mpsc::channel();
    let gate=Mutex::new(Some(wait));
    let sent=Arc::new(Mutex::new(Vec::new()));let copy=sent.clone();
    let host=host_with_history(Arc::new(move|_,_|{
        let waiting=gate.lock().unwrap().take();
        if let Some(wait)=waiting{entered.send(()).unwrap();wait.recv_timeout(Duration::from_secs(30)).unwrap();Ok(page_at(1))}
        else{Ok(page_at(2))}
    }),move|_,items|{copy.lock().unwrap().extend_from_slice(items);true});
    take(&host,"old-take");host.flush();
    std::thread::scope(|scope|{
        let job=scope.spawn(||{host.handle("browser",&[call("old-read")]);host.flush();});
        heard.recv_timeout(Duration::from_secs(30)).unwrap();
        let fresh=take(&host,"fresh-take");
        host.mirror_persisted_event("browser",fresh,Some(update(2)));
        host.mirror_persisted_event("browser",fresh,Some(update(3)));
        release.send(()).unwrap();job.join().unwrap();
    });
    assert!(event_sequence(&sent.lock().unwrap()).is_empty(),"the old answer is not this page's cut");
    host.handle("browser",&[call("fresh-read")]);host.flush();
    let all=sent.lock().unwrap();
    assert_eq!(event_sequence(&all),[3]);
    let answer=all.iter().position(|t|matches!(t,DeskTell::ResOk{id,..} if id=="fresh-read")).unwrap();
    let event=all.iter().position(|t|matches!(t,DeskTell::Ev{..})).unwrap();
    assert!(answer<event);
}

#[test]
fn job220_full_or_failed_live_delivery_still_reads_the_record_and_never_replays(){
    use crate::desk_host::DeskTell;
    let sent=Arc::new(Mutex::new(Vec::new()));let copy=sent.clone();
    let fail=Arc::new(AtomicBool::new(false));let bad=fail.clone();
    let host=host_with_history(Arc::new(|_,_|Ok(page_at(0))),move|_,items|{
        copy.lock().unwrap().extend_from_slice(items);!bad.load(Ordering::Acquire)
    });
    let epoch=take(&host,"start");
    host.handle("browser",&[call("first-history")]);host.flush();
    for seq in 1..=513{host.mirror_persisted_event("browser",epoch,Some(update(seq)));}
    host.flush();
    assert!(event_sequence(&sent.lock().unwrap()).is_empty(),"a partial live batch is not a recovery ledger");
    host.handle("browser",&[call("after-overflow")]);host.flush();
    // The record was never at fault: it is answered, with no live word added to it.
    assert!(sent.lock().unwrap().iter().any(|t|matches!(t,DeskTell::ResOk{id,..} if id=="after-overflow")));
    assert!(event_sequence(&sent.lock().unwrap()).is_empty());
    let restarted=take(&host,"fresh");
    host.handle("browser",&[call("fresh-history")]);host.flush();
    fail.store(true,Ordering::Release);
    host.mirror_persisted_event("browser",restarted,Some(update(1)));host.flush();
    fail.store(false,Ordering::Release);
    host.mirror_persisted_event("browser",restarted,Some(update(2)));host.flush();
    host.handle("browser",&[call("after-send-failed")]);host.flush();
    let all=sent.lock().unwrap();
    assert_eq!(event_sequence(&all),[1],"only the failed attempt, never a replay or later fragment");
    assert!(all.iter().any(|t|matches!(t,DeskTell::ResOk{id,..} if id=="after-send-failed")));
}

#[test]
fn job220_live_feed_cannot_cross_profiles_or_accept_a_mismatched_event_envelope(){
    let f=Fixture::new();let other=Fixture::new();
    let (_sub,rx)=subscribe(f.store.root());
    let mut unrelated=other.writer("m_other");word(&mut unrelated,"not this profile",false);
    let mut writer=f.writer("m_live");word(&mut writer,"this profile",false);
    assert_eq!(received(&rx)["missionId"],"m_live");
    assert!(rx.try_recv().is_err());
    let mut page=Delivery::default();page.take(Some("browser"));
    page.history("browser","mission-history:list",&page_at(0)).unwrap();
    let mut wrong=update(1);wrong["event"]["missionId"]=json!("m_other");
    assert!(page.event(wrong).is_none());
    let mut wrong=update(1);wrong["event"]["runId"]=json!("run_other");
    assert!(page.event(wrong).is_none());
    assert_eq!(page.event(update(1)),Some(update(1)));
}

#[cfg(unix)]
#[test]
fn job220_private_feed_reader_refuses_a_partial_or_overbound_frame(){
    let line=format!("{}\n",update(1));
    let mut good=std::io::Cursor::new(line.as_bytes());
    assert_eq!(read_update(&mut good).unwrap(),Some(update(1)));
    assert!(read_update(&mut std::io::Cursor::new(line.trim_end().as_bytes())).is_err());
    let mut wide=String::from("{}");
    wide.extend(std::iter::repeat_n(' ',1024*1024));
    wide.push('\n');
    assert!(read_update(&mut std::io::Cursor::new(wide.as_bytes())).is_err());
}

#[test]
fn the_feeds_reader_hands_its_events_over_while_the_line_is_held(){
    use crate::desk_host::DeskHost;
    let (entered,held)=mpsc::channel();
    let (release,wait)=mpsc::channel::<()>();
    let (sent,heard)=mpsc::channel();
    let gate=Mutex::new(Some(wait));
    let host=Arc::new(host_with_history(Arc::new(|_,_|Ok(page_at(0))),move|_,items|{
        if !event_sequence(items).is_empty()&&let Some(wait)=gate.lock().unwrap().take(){
            entered.send(std::thread::current().id()).unwrap();
            wait.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        sent.send(event_sequence(items)).unwrap();
        true
    }));
    let epoch=take(&host,"take");
    host.handle("browser",&[call("history")]);host.flush();
    while heard.try_recv().is_ok(){}
    let send=DeskHost::sender(&host).unwrap();
    host.mirror_persisted_event("browser",epoch,Some(update(1)));
    let first_ask=send.clone();
    let (first_returned,returned)=mpsc::channel();
    let first=std::thread::spawn(move||{first_ask();first_returned.send(()).unwrap();});
    let flusher=held.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_ne!(flusher,first.thread().id(),"the first feed reader must hand the event to its sender worker");
    returned.recv_timeout(Duration::from_secs(30)).expect("the first feed reader does not wait for its held line");
    first.join().unwrap();
    // The reader is one thread and holds FEED_ITEMS events: far more than that arrive while the first is on the wire.
    let last=FEED_ITEMS as u64*4;
    let reader=host.clone();
    let (done,returned)=mpsc::channel();
    let asks=send.clone();
    std::thread::spawn(move||{
        for seq in 2..=last{reader.mirror_persisted_event("browser",epoch,Some(update(seq)));asks();}
        done.send(()).unwrap();
    });
    returned.recv_timeout(Duration::from_secs(30)).expect("the reader waits for nobody");
    assert!(heard.try_recv().is_err(),"nothing passes the event that is still on the wire");
    release.send(()).unwrap();
    let mut got=Vec::new();
    while got.last()!=Some(&last){got.extend(heard.recv_timeout(Duration::from_secs(30)).unwrap());}
    assert_eq!(got,(1..=last).collect::<Vec<_>>(),"every event, once, in order");
    // With the feed and the host gone the thread lets go of the line.
    drop(send);drop(host);
    assert!(matches!(heard.recv_timeout(Duration::from_secs(30)),Err(mpsc::RecvTimeoutError::Disconnected)));
}
