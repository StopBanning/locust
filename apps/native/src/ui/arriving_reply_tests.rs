//! While a reply arrives, each read of the record brings a few more words of it and nothing else. The finished messages
//! and steps above it are then kept, not built again four times a second. Two windows take the same reads through the
//! real poll: one keeps rows, one builds everything every time, and after each read they are compared whole.
use super::*;

/// The window's own next read of the record: never during a test.
const FAR:f64=1.0e6;

struct Dirs(std::path::PathBuf);
impl Drop for Dirs { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); } }

struct Pair {
    kept:Box<rune::Runtime<State>>,
    cold:Box<rune::Runtime<State>>,
    dirs:Dirs,
    _hook:native::hooks::Guard,
}

/// Forty frames in a row with no list on its way. The list comes in two parts, each read on a thread: each is waited for
/// in the very frame that finds it asked, so it never lands late in the forty and leaves its move unfinished.
fn settled(rt:&mut rune::Runtime<State>) {
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    let mut quiet=0;
    while quiet<40 {
        rt.frame(TICK);
        quiet+=1;
        while rt.state.recents.is_pending() {
            assert!(std::time::Instant::now()<until,"the list did not come");
            std::thread::sleep(std::time::Duration::from_millis(1));
            quiet=0;
        }
        if quiet==0 { rt.woken(); }
    }
}

impl Pair {
    fn open(turns:usize)->Pair {
        static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
        let root=std::env::temp_dir().join(format!("locust-arriving-{}-{}",std::process::id(),
            NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        let store=locust_core::store::Store::new(root.join("native"),root.join("electron")).unwrap();
        let hook=native::hooks::install(store.clone(),None);
        let window=|cold|{
            let mut s=running_work(cold,turns);
            s.data=Some(store.clone());
            s.browser.initialized=true;
            s.ledger.as_mut().unwrap().due=FAR;
            let mut rt=mount(s);
            rt.state.demo=false;
            rt.poll=Some(crate::poll);
            rt.window_focus(true);
            for _ in 0..30 { rt.frame(TICK); }
            settled(&mut rt);
            rt
        };
        let (kept,cold)=(window(false),window(true));
        Pair{kept,cold,dirs:Dirs(root),_hook:hook}
    }

    /// Both windows read a record changed by `change`. Returns how many rows the keeping one kept and built for it.
    fn read(&mut self,what:&str,change:impl Fn(&mut ledger::Snapshot))->(usize,usize) {
        let folder=self.dirs.0.join("electron/mission-ledger");
        let counts=|rt:&rune::Runtime<State>|(rt.state.view_memo.row_hits.get(),rt.state.view_memo.row_builds.get());
        let before=counts(&self.kept);
        for rt in [&mut self.kept,&mut self.cold] {
            let pane=rt.state.ledger.as_mut().unwrap();
            let mut next=pane.snapshot.clone();
            next.items=pane.items.clone();
            change(&mut next);
            pane.due=FAR;
            let worker=ledger::Session::new(folder.clone(),pane.conversation.conversation_id.clone().unwrap());
            let sent=next.items.clone();
            rt.state.ledger_job.request((),move |()|Ok((worker,next.into(),false,Vec::new())));
            let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
            while rt.state.ledger_job.is_pending() {
                assert!(std::time::Instant::now()<until,"the read did not finish");
                std::thread::yield_now();
            }
            rt.woken();
            rt.frame(TICK);
            let pane=rt.state.ledger.as_mut().unwrap();
            assert!(pane.items==sent,"{what}: the read landed");
            pane.due=FAR;
        }
        self.same(what);
        // Longer words move things: the rows and the column say where they are now, a frame later.
        self.both(|rt|for _ in 0..3 { rt.frame(TICK); });
        let after=counts(&self.kept);
        self.same(what);
        (after.0-before.0,after.1-before.1)
    }

    /// As `read`, for words that build no finished row. The whole run is one program: a conversation another test starts
    /// reaches every window's poll, and rightly builds its rows once. After that, two more reads have to build none.
    fn quiet_read(&mut self,what:&str,words:&'static str)->usize {
        let (hits,builds)=self.read(what,more(words));
        if builds==0 { return hits; }
        let mut least=usize::MAX;
        for again in 1..3 {
            let (hits,builds)=self.read(&format!("{what}, again {again}"),more(words));
            assert_eq!(builds,0,"{what}: no finished row is built again");
            least=least.min(hits);
        }
        least
    }

    /// What a big change leaves for the next frames (places told to the state, rows coming in) is over.
    /// Each window also reads the conversation list on a thread of its own. Where that lands is up to the machine, and it
    /// can put the faces above the list in another order: it is waited for in both, and so is the move it starts.
    fn settle(&mut self) { self.both(settled); }

    fn both(&mut self,act:impl Fn(&mut rune::Runtime<State>)) { act(&mut self.kept); act(&mut self.cold); }

    /// The whole run is one program, so what another test does can move something in one window a moment before the other.
    /// Only the last pixel of a move that both are making to the same place is waited for; anything else fails at once.
    fn same(&mut self,what:&str) {
        let (mut kept,mut cold)=(scene(&self.kept),scene(&self.cold));
        if kept.tree!=cold.tree && nearly_there(&kept.tree)==nearly_there(&cold.tree) {
            self.settle();
            (kept,cold)=(scene(&self.kept),scene(&self.cold));
        }
        assert!(kept.tree==cold.tree,"{what}: elements differ: {}",differences(&kept.tree,&cold.tree));
        assert!(kept.paint==cold.paint,"{what}: paint differs: {}",first_difference(&kept.paint,&cold.paint));
        assert_eq!(kept.accessibility,cold.accessibility,"{what}: accessibility");
        assert_eq!(kept.keyboard,cold.keyboard,"{what}: keyboard order");
        assert_eq!((kept.pages,kept.register),(cold.pages,cold.register),"{what}: pages and the live line");
    }
}

/// Every element the two lists do not have in common, up to six of each: the first one alone does not say what moved.
fn differences(now:&str,was:&str)->String {
    let split=|text:&str|text.split("ElementInfo {").map(str::to_owned).collect::<Vec<_>>();
    let (now,was)=(split(now),split(was));
    let only=|these:&[String],those:&[String]|these.iter().filter(|e|!those.contains(e)).take(6)
        .map(|e|format!("\n  {}",e.chars().take(600).collect::<String>())).collect::<String>();
    format!("{} and {} elements; only in the kept window:{}\nonly in the other:{}",now.len()-1,was.len()-1,only(&now,&was),only(&was,&now))
}
#[test]
fn every_element_that_differs_is_named() {
    let said=differences("[ElementInfo { a: 1 }, ElementInfo { b: 2 }, ElementInfo { c: 3 }]","[ElementInfo { a: 1 }, ElementInfo { b: 5 }, ElementInfo { c: 6 }]");
    assert!(["3 and 3","b: 2","c: 3","b: 5","c: 6"].iter().all(|part|said.contains(part))&&!said.contains("a: 1"),"{said}");
}

/// The element list with each place less than a pixel from where it is going written as there.
fn nearly_there(tree:&str)->String {
    static PLACE:std::sync::LazyLock<regex::Regex>=std::sync::LazyLock::new(||
        regex::Regex::new(r"rect: \[([^\]]*)\], target: \[([^\]]*)\]").unwrap());
    static MOVING:std::sync::LazyLock<regex::Regex>=std::sync::LazyLock::new(||regex::Regex::new(r"\bmoving: (true|false)").unwrap());
    // One of the two may be there already, and so no longer be moving.
    PLACE.replace_all(&MOVING.replace_all(tree,"moving: either"),|found:&regex::Captures| {
        let numbers=|n:usize|found[n].split(',').map(|v|v.trim().parse::<f32>().unwrap()).collect::<Vec<_>>();
        if numbers(1).iter().zip(numbers(2)).all(|(at,to)|(at-to).abs()<1.0) { format!("there: [{}]",&found[2]) } else { found[0].to_owned() }
    }).into_owned()
}
#[test]
fn only_the_last_pixel_of_a_move_is_waited_for() {
    let at=|x:&str,to:&str|nearly_there(&format!("Element {{ rect: [{x}, 2.0], target: [{to}, 2.0], opacity: 1.0 }}"));
    assert_eq!(at("6.125","6.0"),at("6.0","6.0"));
    let moving=|x:&str,now:bool|nearly_there(&format!("Element {{ rect: [{x}, 2.0], target: [6.0, 2.0], moving: {now} }}"));
    assert_eq!(moving("6.125",true),moving("6.0",false),"one is there first");
    assert_ne!(at("8.0","6.0"),at("6.0","6.0"),"still on its way");
    assert_ne!(at("6.0","6.0"),at("6.5","6.5"),"another place");
}

fn arriving(next:&mut ledger::Snapshot)->&mut String {
    match next.items.last_mut() { Some(ledger::Item::Assistant{text,r#final:false,..})=>text, other=>panic!("no reply arriving: {other:?}") }
}
fn more(words:&'static str)->impl Fn(&mut ledger::Snapshot) {
    move |next| {
        arriving(next).push_str(words);
        let events=next.tip_receipt.as_ref().map_or(0,|receipt|receipt.events)+1;
        next.tip_receipt=Some(ledger::TipReceiptFacts{events,truncated:false,cost:None});
    }
}
fn command(id:&str,status:ledger::Status)->ledger::Item {
    let finished=status!=ledger::Status::Running;
    ledger::Item::Tool{name:"shell".into(),status,summary:format!("printf {id}"),detail:Box::new(ledger::ToolDetail{
        id:id.into(),arguments:format!("printf {id}"),output:if finished{format!("printed {id}")}else{String::new()},
        output_reported:finished,exit_code:finished.then_some(0),finished,..Default::default()})}
}
fn finish(next:&mut ledger::Snapshot) {
    if let Some(ledger::Item::Assistant{r#final,..})=next.items.last_mut() { *r#final=true; }
}
fn reply(id:&str,text:&str)->ledger::Item { ledger::Item::Assistant{item_id:id.into(),text:text.into(),r#final:false} }
fn says(rt:&rune::Runtime<State>,words:&str)->bool {
    rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|text|text.contains(words)))
}

fn a_group_of_steps(pair:&Pair)->String {
    pair.kept.elements().iter().filter(|e|!e.inert&&!e.exiting)
        .filter_map(|e|e.key.clone()).find(|key|key.starts_with("fold/")&&key.contains("/group/"))
        .expect("a group of steps to open")
}

#[test]
fn finished_rows_stay_as_they_are_while_only_the_arriving_words_change() {
    let mut pair=Pair::open(3);
    // The same turn first does some finished work, so there are rows to keep in it.
    pair.read("steps in the running turn",|next|{
        finish(next);
        for n in 0..3 {
            next.items.push(command(&format!("done-{n}"),ledger::Status::Done));
            next.items.push(reply(&format!("said-{n}"),&format!("Finished piece {n}.")));
            finish(next);
        }
        next.items.push(command("last",ledger::Status::Done));
        next.items.push(reply("arriving","The answer"));
    });
    pair.settle();
    pair.read("the first words",more(" begins"));
    for n in 0..4 {
        let hits=pair.quiet_read(&format!("words {n}")," and goes on");
        assert!(hits>=7,"words {n}: the running turn's finished rows are kept, not only skipped: {hits}");
    }
    assert!(says(&pair.kept,"and goes on and goes on and goes on and goes on"),"the new words are on screen");
    // The reply grows line by line, and the conversation with it.
    let tall=|pair:&Pair|pair.kept.state.prompt_rail.column_rect[3];
    let before=tall(&pair);
    for n in 0..4 {
        let hits=pair.quiet_read(&format!("line {n}"),"\n\nAnother paragraph of it.");
        assert!(hits>=7,"line {n}: {hits}");
    }
    assert!(tall(&pair)>before+60.0,"the conversation grew: {before} to {}",tall(&pair));
    // The same while the person is not in the message box.
    let fold=a_group_of_steps(&pair);
    pair.both(|rt|press(rt,&fold));
    pair.settle();
    pair.read("the first words after leaving the box",more(" Now"));
    for n in 0..3 {
        let hits=pair.quiet_read(&format!("away from the box {n}"),"\n\nAnd on.");
        assert!(!pair.kept.state.draft.focused,"the box has no cursor");
        assert!(hits>=7,"away from the box {n}: {hits}");
    }
    pair.both(|rt|press(rt,"composer"));
    pair.settle();
    pair.read("the first words back in the box",more(" Back"));
    // The live line's clock moves on by itself.
    let before=pair.kept.state.view_memo.row_builds.get();
    pair.both(|rt|{ rt.state.scene_live_now_ms=rt.state.scene_live_now_ms.map(|at|at+1_000); rt.woken(); rt.frame(TICK); });
    pair.same("a second passes");
    assert_eq!(pair.kept.state.view_memo.row_builds.get(),before,"the clock builds no finished row");
    // Anything else in the same pass may have changed what a finished row reads: they are all built again.
    pair.both(|rt|rt.state.handoff_glances.held.push(crate::handoff_glances::HeldHandoff{
        key:"over".into(),from:"codec".into(),to:"argon".into(),until_s:0.0}));
    let (_,builds)=pair.read("words beside another change",more(" and on"));
    assert!(builds>=7,"another change builds the finished rows again: {builds}");
    for _ in 0..2 { pair.read("words after it",more(" and on")); }
    pair.both(|rt|crate::home_panel::answer_away(&rt.state,[("one".into(),"Finished.".into())].into()));
    let (_,builds)=pair.read("words beside another answer",more(" and on"));
    assert!(builds>=7,"another answer builds the finished rows again: {builds}");
    let beside:[(&str,fn(&mut State));3]=[
        ("the engine says something new",|s|{
            assert!(s.engine_presentation_known,"it answered before");
            s.engine_presentation=None;
        }),
        ("the day in the thread's own label changed",|s|{
            let snapshot=&mut s.ledger.as_mut().unwrap().snapshot;
            (snapshot.started_label,snapshot.started_label_minute)=(Some("Long ago".into()),1);
        }),
        ("the turn is no longer known as ours",|s|{
            let conversation=s.ledger.as_ref().unwrap().conversation.conversation_id.clone().unwrap();
            s.own_turn=Some(OwnTurn{conversation,tip:None,before:None});
        }),
    ];
    for (what,change) in beside {
        for _ in 0..2 { pair.read("words before it",more(" and on")); }
        pair.both(|rt|change(&mut rt.state));
        let (_,builds)=pair.read(what,more(" and on"));
        assert!(builds>=7,"{what}: the finished rows are built again: {builds}");
    }
}

#[test]
fn a_reply_that_arrives_is_drawn_exactly_as_if_every_row_were_built_again() {
    let mut pair=Pair::open(3);
    pair.read("words",more(" More."));
    pair.read("words again",more(" And more."));
    pair.read("a code block opens",more("\n\n```rust\nfn main() {"));
    pair.read("the code block closes",more(" }\n```\n\nAfter it."));
    pair.read("the reply ends and a step starts",|next|{ finish(next); next.items.push(command("a",ledger::Status::Running)); });
    pair.read("the step finishes",|next|{ *next.items.last_mut().unwrap()=command("a",ledger::Status::Done); });
    pair.read("the group of steps grows",|next|next.items.push(command("b",ledger::Status::Running)));
    pair.read("and finishes",|next|{ *next.items.last_mut().unwrap()=command("b",ledger::Status::Done); });
    pair.read("a reply begins with nothing to show",|next|next.items.push(reply("second","")));
    pair.read("its first words",more("Now it speaks"));
    pair.read("its next words",more(" at length"));
    pair.read("an earlier message changes with the words",|next|{
        more(" once more")(next);
        if let ledger::Item::User(words)=&mut next.items[0] { *words="A changed first question.".into(); }
    });
    assert!(says(&pair.kept,"A changed first question."));
    pair.read("words after that",more("."));
    pair.read("the words are replaced",|next|{ *arriving(next)="Something else entirely".into(); });
    pair.read("words after the replacement",more(", and on"));
    pair.read("an earlier step's outcome changes",|next|{
        let at=next.items.iter().position(|item|matches!(item,ledger::Item::Tool{summary,..} if summary=="printf a")).unwrap();
        next.items[at]=command("a",ledger::Status::Failed);
    });
    pair.read("words after the failure",more(", still"));
    pair.read("the turn ends",|next|{
        finish(next);
        next.items.push(ledger::Item::Trace(Default::default()));
        next.running=false; next.live=None;
    });
    pair.read("a new turn starts",|next|{
        next.items.push(ledger::Item::User("One more thing.".into()));
        next.items.push(reply("third","Of course"));
        next.turn_metas.push(ledger::Metadata{mission_id:"fixture-turn-new".into(),
            created_at:"2026-12-01T12:05:00Z".into(),..Default::default()});
        next.tip="fixture-turn-new".into(); next.running=true;
    });
    for n in 0..3 { pair.read(&format!("the new turn's words {n}"),more(", here it is")); }
    assert!(says(&pair.kept,"One more thing."));
}

#[test]
fn a_press_while_words_arrive_still_changes_the_row_it_is_in() {
    let mut pair=Pair::open(3);
    for _ in 0..3 { pair.read("words",more(" more")); }
    let fold=a_group_of_steps(&pair);
    pair.both(|rt|{ press(rt,&fold); for _ in 0..40 { rt.frame(TICK); } });
    pair.same("a group is opened");
    pair.both(|rt|press(rt,"composer"));
    pair.settle();
    for n in 0..3 { pair.read(&format!("words after opening {n}"),more(" more")); }
    pair.both(|rt|{ rt.key(rune::Key::Text("x".into()).into()); rt.frame(TICK); });
    pair.same("a letter is typed");
    pair.read("words after the letter",more(" more"));
}

/// One window follows the record as the app does, a few words at a time; the other reads the whole file every time.
/// They show the same after every read, also when the rows on screen changed while a read was under way.
#[test]
fn words_read_a_few_at_a_time_show_what_a_whole_read_shows() {
    use serde_json::{Value,json};
    use std::io::Write as _;
    let mut pair=Pair::open(2);
    let folder=pair.dirs.0.join("electron/mission-ledger");
    let id=pair.kept.state.ledger.as_ref().unwrap().conversation.conversation_id.clone().unwrap();
    let path=folder.join(format!("{id}.jsonl"));
    let head=json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":id,"prompt":"Tell me about it.",
        "runtime":"codex","model":"sample","createdAt":"2026-01-01T00:00:00Z"}});
    std::fs::write(&path,format!("{head}\n")).unwrap();
    let mut sequence=0;
    let mut write=|kind:&str,payload:Value| {
        sequence+=1;
        let line=json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":sequence,
            "occurredAt":"2026-01-01T00:00:01Z","type":kind,"payload":payload}});
        writeln!(std::fs::OpenOptions::new().append(true).open(&path).unwrap(),"{line}").unwrap();
    };
    let words=|text:&str|json!({"itemId":"answer","operation":"append","text":text,"final":false});
    let fresh=||ledger::Session::new(folder.clone(),id.clone())
        .with_headless_replay(Some("2026-01-01T00:03:00Z".parse().unwrap()),true).with_history_projection();
    let mut follower=Some(fresh());
    // `moved`: what the window did to its rows after the read began. Returns whether only words were sent.
    let mut read=|pair:&mut Pair,what:&str,moved:Option<fn(&mut State)>|->bool {
        let mut few=false;
        for whole in [false,true] {
            let rt=if whole {&mut pair.cold} else {&mut pair.kept};
            let mut worker=if whole {fresh()} else {follower.take().unwrap()};
            let update=if whole {worker.poll().unwrap().into()} else {worker.poll_update(false).unwrap()};
            if !whole { few=!matches!(update,ledger::SnapshotUpdate::Full(_)); }
            if let Some(moved)=moved { rt.update(move |s,_|moved(s)); }
            rt.state.ledger.as_mut().unwrap().due=FAR;
            rt.state.ledger_job.request((),move |()|Ok((worker,update,false,Vec::new())));
            let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
            while rt.state.ledger_job.is_pending() {
                assert!(std::time::Instant::now()<until,"the read did not finish");
                std::thread::yield_now();
            }
            rt.woken();
            rt.frame(TICK);
            let pane=rt.state.ledger.as_mut().unwrap();
            pane.due=FAR;
            if !whole { follower=Some(pane.worker.take().expect("the reader comes back")); }
        }
        let shown=|rt:&rune::Runtime<State>|{let pane=rt.state.ledger.as_ref().unwrap(); (pane.items.clone(),pane.snapshot.clone())};
        let (kept,cold)=(shown(&pair.kept),shown(&pair.cold));
        assert_eq!(kept.0,cold.0,"{what}: the rows");
        assert!(kept.1==cold.1,"{what}: the facts");
        pair.settle();
        pair.same(what);
        few
    };
    write("tool.started",json!({"itemId":"read","name":"Read","command":"notes.md"}));
    write("tool.completed",json!({"itemId":"read","output":"Done"}));
    write("message.delta",words("The answer"));
    assert!(!read(&mut pair,"the first read",None));
    for (n,text) in [" goes on"," and on","\n\n- with a list"," sk-abcdefg","hijklmnopqrstu"," and ends."].into_iter().enumerate() {
        write("message.delta",words(text));
        assert!(read(&mut pair,&format!("words {n}"),None),"words {n}: the turn above was not read again");
    }
    assert!(says(&pair.kept,"[redacted]") && !says(&pair.kept,"hijklmnop"));
    assert!(read(&mut pair,"nothing new",None));
    let hidden:fn(&mut State)=|s|{ s.ledger.as_mut().unwrap().items.clear(); };
    let reopened:fn(&mut State)=|s|{ let pane=s.ledger.as_mut().unwrap(); pane.items.clear(); pane.snapshot=Default::default(); };
    for (what,moved) in [("rows hidden",hidden),("opened again",reopened)] {
        write("message.delta",words(" More"));
        assert!(read(&mut pair,what,Some(moved)));
        assert!(read(&mut pair,what,Some(moved)),"nothing new, and nothing on screen");
        assert!(says(&pair.kept,"and ends. More"));
    }
    write("message.delta",json!({"itemId":"answer","operation":"replace","text":"Another answer","final":false}));
    assert!(read(&mut pair,"replaced",None));
    write("message.delta",json!({"itemId":"answer","operation":"append","text":".","final":true}));
    assert!(!read(&mut pair,"finished",None));
}
