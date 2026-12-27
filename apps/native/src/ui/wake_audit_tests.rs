//! Mounted idle audit: follow only requests the real Runtime makes for the next
//! frame, never advance an idle scene with a synthetic display-link pulse.
use super::*;
use rune::{Runtime,Tx};
use std::collections::BTreeMap;
use std::hash::{Hash,Hasher};

const MINUTE:f64=60.0;
const FRAME:f64=1.0/60.0;
// This is a dense-wake witness, not a fictional count over 60 seconds. A
// spinner asking for every frame is fully identified in a short sample. Only
// quiet/sparse scenes follow their exact deadlines for a whole minute.
const DENSE_LIMIT:usize=12;
const MAX_EVENTS:usize=64;

fn geometry(rt:&Runtime<State>)->BTreeMap<String,[f32;5]> {
    rt.elements().into_iter().filter(|e|!e.exiting&&e.visible[2]>0.5&&e.visible[3]>0.5)
        .map(|e|(e.path,[e.rect[0],e.rect[1],e.rect[2],e.rect[3],e.scale])).collect()
}

fn paint_signature(rt:&Runtime<State>)->u64 {
    let mut hash=std::collections::hash_map::DefaultHasher::new();
    rt.instances.len().hash(&mut hash);
    for i in &rt.instances {
        for v in [i.rect,i.radii,i.fill,i.border,i.params,i.uv,i.clip] {
            for n in v {n.to_bits().hash(&mut hash);}
        }
        i.fade.hash(&mut hash);
    }
    hash.finish()
}

// The actual cover's existing test clock must follow the same simulated
// time as main::poll (instead of relying on wall seconds during compilation).
fn frame(rt:&mut Runtime<State>,dt:f64)->(bool,Vec<(&'static str,u32,bool,std::time::Duration)>) {
    home_panel::COVER_CLOCK.with(|v|v.set(Some(1000.0+rt.clock+dt)));
    Tx::audit_wakes(||rt.frame(dt))
}
struct CoverClock(Option<f64>,Option<f64>);
impl CoverClock {
    fn new()->Self {
        let cover=home_panel::COVER_CLOCK.with(|v|v.get());
        let labels=crate::LABEL_WALL_BASE.with(|v|v.replace(Some(1_800_000_000.0)));
        Self(cover,labels)
    }
}
impl Drop for CoverClock {
    fn drop(&mut self){home_panel::COVER_CLOCK.with(|v|v.set(self.0));crate::LABEL_WALL_BASE.with(|v|v.set(self.1));}
}

#[derive(Default)]
struct Walk {
    frames:usize, draws:usize, commits:u64, dense:bool,
    asks:BTreeMap<(&'static str,u32,bool),(usize,f64,f64)>,
    timers:[usize;3],
    animations:BTreeMap<&'static str,usize>,
    tracks:BTreeMap<(String,u16),usize>,
    geometry_changes:BTreeMap<String,usize>,
    loops:BTreeMap<String,(bool,bool)>,
}
impl Walk {
    fn ask(&mut self,reqs:Vec<(&'static str,u32,bool,std::time::Duration)>) {
        for (file,line,paint,duration) in reqs {
            let delay=duration.as_secs_f64();
            let at=self.asks.entry((file,line,paint)).or_insert((0,delay,delay));
            at.0+=1;at.1=at.1.min(delay);at.2=at.2.max(delay);
        }
    }
    fn loops(&mut self,rt:&Runtime<State>) {
        for e in rt.elements().into_iter().filter(|e|e.loop_phase.is_some()) {
            let drawn=e.opacity>1.0/255.0&&e.visible[2]>0.5&&e.visible[3]>0.5&&!e.inert&&!e.exiting;
            let old=self.loops.entry(e.path).or_insert((false,false));
            old.0|=drawn;old.1|=e.moving;
        }
    }
}

#[inline(never)]
fn walk_minute(rt:&mut Runtime<State>,name:&str,mode:&str) -> Walk {
    let start=rt.clock;let end=start+MINUTE;
    let mut out=Walk::default();let mut consecutive=0usize;
    let mut paint=paint_signature(rt);let commits=rt.stats.commits;
    let original_geometry=(mode=="reduced").then(||geometry(rt));
    out.loops(rt);
    while out.frames<MAX_EVENTS {
        let wake=rt.wake_deadline();
        let moving=rt.animating||rt.live_pending();
        let Some(target)=wake.into_iter().chain(moving.then_some(rt.clock+FRAME)).min_by(f64::total_cmp) else {break;};
        if target>end{break;}
        let delays=rt.wake_audit_deadlines();
        let next=target.max(rt.clock+FRAME);
        if next>end {break;}
        for (i,due) in delays.into_iter().enumerate(){if due.is_some_and(|d|d<=next+1e-8){out.timers[i]+=1;}}
        consecutive=if next-rt.clock<0.20{consecutive+1}else{0};
        let dt=next-rt.clock;
        let (_,requests)=frame(rt,dt);
        out.ask(requests);out.frames+=1;
        let lanes=rt.wake_audit_animations();
        if mode!="normal"&&lanes.contains(&"tracks") {
            // This is the store's actual sampled tracks, not an inference
            // from a moving element's descendants or a painted shape.
            for (track,node,prop) in rt.scene.store().touched_tracks() {
                if !rt.scene.store().is_active(track){continue;}
                if let Some((path,_))=rt.element_path(node) {*out.tracks.entry((path.to_owned(),prop.0)).or_default()+=1;}
            }
        }
        for source in lanes{*out.animations.entry(source).or_default()+=1;}
        if let Some(original)=&original_geometry {
            for (path,rect) in geometry(rt) {
                if original.get(&path).is_some_and(|old|rect.iter().zip(old).any(|(a,b)|(a-b).abs()>0.05)) {
                    *out.geometry_changes.entry(path).or_default()+=1;
                }
            }
        }
        let new_paint=paint_signature(rt);
        out.draws+=usize::from(new_paint!=paint);paint=new_paint;
        if consecutive>=if mode=="normal"{6}else{DENSE_LIMIT} {out.dense=true;break;}
    }
    out.loops(rt);
    out.commits=rt.stats.commits-commits;
    let complete=!out.dense&&out.frames<MAX_EVENTS;
    eprintln!("WAKE_CASE\t{name}\t{mode}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}",out.frames,out.draws,out.commits,if complete{MINUTE}else{rt.clock-start},if complete{"complete"}else{"dense-or-capped"},out.timers,rt.wake_audit_deadlines().map(|d|d.map(|v|v-rt.clock)));
    for ((file,line,paint),(count,least,most)) in &out.asks {
        // Rust dependency paths may contain a local prefix. Print only the source-relative suffix.
        let file=file.split_once("apps/native/").map_or_else(||file.split_once("vendor/rune/").map_or(*file,|(_,p)|p),|(_,p)|p);
        eprintln!("WAKE_SOURCE\t{name}\t{mode}\t{file}:{line}\t{}\t{count}\t{least:.6}\t{most:.6}",if *paint{"paint"}else{"data"});
    }
    for (lane,count) in &out.animations {eprintln!("WAKE_ANIMATION\t{name}\t{mode}\t{lane}\t{count}");}
    for ((path,prop),count) in &out.tracks {eprintln!("WAKE_TRACK\t{name}\t{mode}\t{path}\t{prop}\t{count}");}
    for (path,count) in &out.geometry_changes {eprintln!("WAKE_GEOMETRY_MOVE\t{name}\t{mode}\t{path}\t{count}");}
    if out.frames>0 {
        for (path,(drawn,moving)) in &out.loops {
            if *moving {eprintln!("WAKE_LOOP\t{name}\t{mode}\t{drawn}\t{path}");}
        }
    }
    out
}

fn poll_fixture(s:&mut State,now:f64,tx:&mut Tx)->bool {
    let stood=s.frame_clock;
    assert!(s.demo,"fixture may not enter the real data road");
    let changed=crate::poll(s,now,tx);
    crate::poll_visual_tail(s,now,stood,changed,tx)
}

// Preserve the unrelated picture fixture's original activity, rather than
// drive a working rig through an artificial finish/reduced-motion cycle and
// then mislabel its finite settling as idle. This is the same actual scene
// mounted once, with its own cards and active conversations unchanged.
struct SampleWork {
    retired:bool,
    retired_busy:bool,
    argon_busy:Option<bool>,
    seen:Vec<String>,
    cover:Option<locust_core::cover_activity::CoverActivity>,
    lit_count:u32,
}
impl SampleWork {
    fn quiet(s:&mut State)->Self {
        let argon_work=s.recent.iter().any(|r|r.id!="sample-2"&&r.teammate.eq_ignore_ascii_case("argon")&&(r.state=="running"||r.state=="starting"))
            ||s.ledger.as_ref().is_some_and(|p|p.header.id=="argon"&&p.snapshot.running)
            ||s.flight.as_ref().is_some_and(|f|f.teammate_id=="argon")
            ||s.seen_live.iter().any(|id|id!="sample-2"&&s.mission_owners.get(id).is_some_and(|owner|owner=="argon"));
        let saved=Self{
            retired:s.recent.iter().any(|r|r.id=="sample-2"&&r.teammate=="Argon"&&r.state=="running"),
            retired_busy:!argon_work&&s.teammates.iter().any(|t|t.id=="argon"&&t.busy),
            argon_busy:s.teammates.iter().find(|t|t.id=="argon").map(|t|t.busy),
            seen:s.seen_live.clone(),cover:s.cover.take(),lit_count:s.home.cover_lit_count,
        };
        if saved.retired {
            if let Some(row)=s.recent.iter_mut().find(|r|r.id=="sample-2"){row.state="completed".into();}
            s.seen_live.retain(|id|id!="sample-2");
        }
        if saved.retired_busy {
            if let Some(argon)=s.teammates.iter_mut().find(|t|t.id=="argon"){argon.busy=false;}
        }
        s.reduced_motion.set(false);
        // A ready cover after its first finite power-on has no light track
        // waiting. Preserve the actual normal sample's initial receipt below.
        if crate::pages::is(s,crate::pages::Page::Home)&&s.settings_panel.agents.is_some()&&s.home.cover_lit_count==0 {
            s.home.cover_lit_count=1;
        }
        crate::cover_watch::observe(s,-60.0,rune::last_input());
        saved
    }
    fn restore(self,s:&mut State) {
        if self.retired {
            if let Some(row)=s.recent.iter_mut().find(|r|r.id=="sample-2"){row.state="running".into();}
            s.seen_live=self.seen;
        }
        if self.retired_busy {
            if let Some(argon)=s.teammates.iter_mut().find(|t|t.id=="argon") {argon.busy=self.argon_busy.unwrap_or(false);}
        }
        s.cover=self.cover;
        s.home.cover_lit_count=self.lit_count;
    }
}

fn actual_work(s:&State)->bool {
    crate::turn_running(s)||s.recent.iter().any(|r|r.state=="running"||r.state=="starting")||!s.seen_live.is_empty()||s.teammates.iter().any(|t|t.busy)
}
// DecisionCard is a finished turn awaiting a person's answer. The waiting
// face's actual CSS eyes (`lcStare`, shell.css:15704; face_motion Waiting)
// remain visibly active, distinct from an unattended idle teammate. The
// New teammate/Look editor preview is explicitly working/full in Electron
// (NewTeammateDialog.tsx:515); the actual preview, not the whole modal, owns it.
fn visible_deliberate_face(rt:&Runtime<State>)->bool {
    use locust_core::bot_rig::FaceActivity;
    let elements=rt.elements();
    let on=|e:&rune::ElementInfo|!e.inert&&!e.exiting&&e.opacity>0.01&&e.visible[2]>0.5&&e.visible[3]>0.5;
    let decision=elements.iter().any(|e|on(e)&&e.key.as_deref()==Some("decision-card"));
    elements.iter().any(|e|{
        if !on(e){return false;}
        let Some(slot)=e.key.as_deref().and_then(|key|key.strip_prefix("bot-"))else{return false;};
        let activity=rt.state.bot_stage.desired_activity(slot);
        (slot=="team-look-preview"&&activity==Some(FaceActivity::Working))
            || (decision&&activity==Some(FaceActivity::Waiting)&&(slot.starts_with("rail-")||slot.starts_with("roster-")||slot.starts_with("thread-")))
    })
}

fn reviewed_visible_loop(idle:&Walk)->bool {
    idle.loops.iter().any(|(path,(visible,moving))|*visible&&*moving&&(
        path.ends_with("/titlebar-working-dot")||path.contains("/rail-codec/")||path.contains("/thread-header-face")
        ||path.contains("/stop-beam-canvas")||path.contains("/home-cover-beam-light")||path.contains("/home-cover-bot-")
        ||path.ends_with("/boot-glass")||path.ends_with("/boot-sweep")||path.ends_with("/pulse")
        ||path.contains("/spark-glyph-")||path.contains("/cloud-setup-active-dot-")
    ))
}

#[inline(never)]
fn audit_mounted(name:&str,rt:&mut Runtime<State>,saved:SampleWork,opened_by_press:bool) {
    // Demo mode guards the entry to real storage/transport/setup. Use the
    // application's production callback and the shared real visual tail.
    assert!(rt.state.demo&&rt.state.browser.initialized);
    // The dialog opener was a real key/button; this quiet variant represents
    // the same open dialog sixty seconds after that input, not a new press.
    let rested_at=rt.clock-60.0;
    rt.state.cover=None;
    crate::cover_watch::observe(&mut rt.state,rested_at,rune::last_input());
    rt.poll=Some(poll_fixture);
    rt.settle_all();frame(rt,FRAME);frame(rt,FRAME);rt.settle_all();frame(rt,FRAME);frame(rt,FRAME);
    if opened_by_press {
        // The real routine dialog button opened an entrance transition.
        // Allow only its actual finite retained tracks to finish before
        // asking about idle. Do not advance any timer or declarative loop.
        let mut frames=0;
        while frames<12&&rt.animating&&rt.wake_deadline().is_none()&&rt.wake_audit_animations()==["tracks"] {
            let (_,requests)=frame(rt,FRAME);frames+=1;
            assert!(requests.is_empty(),"{name}: a finishing dialog track asked a new timer: {requests:?}");
        }
        if frames>0 {eprintln!("WAKE_SETTLE\t{name}\tactual opener's finite tracks\t{frames}");}
    }
    let idle=walk_minute(rt,name,"idle");
    if std::env::var_os("LOCUST_WAKE_DIAGNOSTIC").is_none(){
        let work=actual_work(&rt.state);
        let visible_work_face=work&&rt.state.bot_stage.active_count()>0;
        let visible_live=work&&(rt.state.live_word_on_screen||rt.state.live_clock_on_screen);
        let owned=reviewed_visible_loop(&idle)||visible_work_face||visible_live||visible_deliberate_face(rt);
        if idle.dense {
            assert!(owned,"{name}: repeated frame without a reviewed visible owner: {:?}, asks {:?}",idle.animations,idle.asks);
        }
        if !owned {
            let timed_receipt=rt.elements().iter().any(|e|!e.inert&&e.opacity>0.01&&e.visible[2]>0.5&&e.visible[3]>0.5&&matches!(e.key.as_deref(),Some("home-card-watch"|"scout-watching-receipt")));
            let mut named_due=false;
            for ((file,_line,paint),(count,least,most)) in &idle.asks {
                let minute=!*paint&&file.ends_with("scout_cards.rs")&&timed_receipt&&*count<=1&&*least>=59.9&&*most<=60.1;
                let find=!*paint&&file.ends_with("thread_find_bar.rs")&&rt.state.find_open&&*count<=2&&*most<=0.05;
                let snooze=!*paint&&file.ends_with("sidebar.rs")&&*count<=1&&*most>0.0
                    &&rt.state.org.settled.values().any(|e|e.until.is_some());
                named_due|=minute||find||snooze;
                assert!(minute||find||snooze,"{name}: quiet owner asks an unexplained wake {file} {count} {least} {most}");
            }
            if !named_due&&!timed_receipt&&!rt.state.find_open {
                assert_eq!(idle.frames,0,"{name}: quiet scene still has a frame/timer without an owner");
            }
        }
    }
    // The original full picture state, including the unrelated sample run,
    // now gets its own active and reduced-motion measurement.
    rt.update(|s,_|saved.restore(s));rt.settle_all();frame(rt,FRAME);frame(rt,FRAME);
    let _normal=walk_minute(rt,name,"normal");
    rt.set_system_reduced_motion(true);rt.settle_all();
    frame(rt,FRAME);frame(rt,FRAME);
    // The preference toggle may finish an existing finite track. Keep that
    // measurement separate from the fresh-preference Job164 witness below;
    // don't use another settle_all to hide a real repeated animation.
    let reduced=walk_minute(rt,name,"reduced");
    if std::env::var_os("LOCUST_WAKE_DIAGNOSTIC").is_none(){assert!(!reduced.dense,"{name}: reduced motion still drives a frame-rate chain");}
}

use super::layout_audit_tests::{routine_fixture,compared_fixture,room_fixture,scout_fixture};

#[inline(never)]
fn mount(name:&str,fixture:impl FnOnce(&mut State),open:Option<&str>){
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let _clock=CoverClock::new();
    home_panel::COVER_CLOCK.with(|v|v.set(Some(1000.0)));
    locust_core::teammate_tooltip::remember_own_models(std::iter::empty());
    let mut s=State::default();fixture(&mut s);
    s.demo=true;s.browser.initialized=true;
    let saved=SampleWork::quiet(&mut s);
    let dark=s.appearance.unwrap_or(true);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1120.0,720.0),rune::Env::new(dark,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.settle_all();rt.frame(FRAME);
    if let Some(key)=open {
        let Some((x,y))=rt.find(key) else {eprintln!("WAKE_INACCESSIBLE\t{name}\t{key}");return;};
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.settle_all();rt.frame(FRAME);
    }
    rt.pointer_leave();rt.settle_all();rt.frame(FRAME);
    audit_mounted(name,&mut rt,saved,open.is_some());
}

fn named(shard:usize){
    for (i,(name,scene)) in SCENES.iter().enumerate(){
        if i%12!=shard {continue;}
        if name.starts_with("replay"){eprintln!("WAKE_INACCESSIBLE\t{name}\tsaved exchange not a fixture");continue;}
        mount(name,*scene,None);
    }
}
macro_rules! shards {($($name:ident=$n:expr),*)=>{$(#[test]fn $name(){named($n);})*}}
shards!(job227_wake_sweep_00=0,job227_wake_sweep_01=1,job227_wake_sweep_02=2,
    job227_wake_sweep_03=3,job227_wake_sweep_04=4,job227_wake_sweep_05=5,
    job227_wake_sweep_06=6,job227_wake_sweep_07=7,job227_wake_sweep_08=8,
    job227_wake_sweep_09=9,job227_wake_sweep_10=10,job227_wake_sweep_11=11);

#[test]
fn job227_wake_sweep_settings(){
    for page in settings_pages::SETTINGS_PAGES {
        let name=format!("settings:{}",page.id.as_str());
        mount(&name,|s|{
            team_scene(s);pages::show(s,pages::Page::Settings);
            s.settings_panel.page=Some(page.id);
        },None);
    }
}

#[test]
fn job227_wake_sweep_dialogs(){
    for (name,key) in [("routine-new","routine-new"),("routine-edit","routine-edit-rt_review"),
        ("routine-run","routine-run-rt_review"),("routine-templates","routine-templates-open"),("routine-export","routine-export-rt_review")]{
        mount(name,routine_fixture,Some(key));
    }
    mount("feedback",|s|{team_scene(s);s.feedback_dialog.suppress_os_open=true;feedback_dialog::open(s,None);},None);
    mount("quit-guard",|s|{team_scene(s);s.quit_guard.open=true;s.quit_guard.message="A teammate is still working.".into();s.quit_guard.detail="Synthetic detail".into();},None);
    mount("new-teammate",|s|{people_scene(s);people_panel::edit(s,None);},None);
    mount("tune",|s|{team_scene(s);s.tune_card=Some(tune_teammate::sample_card("codex"));},None);
    mount("import",|s|{
        use locust_core::session_import::{ImportRuntime,ImportableSession};
        team_scene(s);s.import_dialog.open=true;
        s.import_dialog.sessions=Some(vec![ImportableSession{runtime:ImportRuntime::Claude,session_id:"synthetic".into(),title:"A sample session".into(),cwd:"/sample/workspace".into(),folder_name:"workspace".into(),updated_at:"2026-11-29T14:00:00Z".into(),bytes:10,open_now:false,folder_missing:false}]);
    },None);
}
#[test]
fn job227_wake_sweep_panels(){
    mount("compare-list",|s|{compared_fixture(s,false);s.compare.active_id=None;},None);
    mount("compare-three-columns",|s|compared_fixture(s,false),None);
    mount("compare-blind-three-columns",|s|compared_fixture(s,true),None);
    mount("room-list",|s|room_fixture(s,true),None);
    mount("room-conversation",|s|room_fixture(s,false),None);
    mount("room-side-by-side",|s|{room_fixture(s,false);s.rooms.side_by_side=true;},None);
    mount("new-room",|s|{team_scene(s);room_screen::open_new(s);},None);
    mount("side-chat",|s|{ledger_transcript_scene(s);s.side_chat=Some(side_chat::presentation_side_fixture("audit-side"));},None);
    mount("terminal-command",terminal_panel::seed_command_scene,None);
    mount("scout-ready-card",scout_fixture,None);
    mount("scout-invite",|s|{scout_fixture(s);s.scout.invite_open=true;},None);
    mount("scout-settings",|s|{scout_fixture(s);pages::show(s,pages::Page::Settings);s.settings_panel.page=Some(settings_pages::SettingsPageId::App);},None);
    mount("group-settings",|s|{org_sidebar_scene(s);if let Some(group)=s.org.groups.first(){let id=group.group_id.clone();group_settings_dialog::open(s,&id);}},None);
    mount("folder-confirmation",|s|{team_scene(s);s.home.folder_path=Some("/".into());folder_confirmation::hold_send(s);},None);
}

#[inline(never)]
fn running_compare()->Box<Runtime<State>>{
    let mut s=crate::working_spark::working_spark_tests::benchmark(true,false);
    s.browser.initialized=true;
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1280.0,1400.0),rune::Env::new(true,1.0),
        rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.poll=Some(poll_fixture);rt.on_key=Some(crate::on_key);
    rt.settle_all();rt.frame(FRAME);rt.frame(FRAME);rt.frame(0.2);
    rt
}
fn compare_spark(rt:&Runtime<State>)->Vec<(String,u32)> {
    rt.elements().into_iter().filter(|e|e.path.contains("/compare-state-a-spark/")
        &&e.key.as_deref().is_some_and(|key|key.starts_with("spark-glyph-")))
        .map(|e|(e.path,e.opacity.to_bits())).collect()
}

#[test]
fn job227_comparison_spark_sleeps_behind_the_real_keyboard_sheet_and_resumes(){
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut rt=running_compare();
    assert_eq!(compare_spark(&rt).len(),6,"actual running comparison spark is present");
    assert!(rt.wake_audit_deadlines()[2].is_some(),"the visible working spark asks for its next slot");
    let before=compare_spark(&rt);rt.frame(0.12);assert_ne!(compare_spark(&rt),before,"its actual lit glyph changes");
    rt.key(rune::KeyEvent{key:rune::Key::Command('/'),mods:rune::Mods{cmd:true,..Default::default()}});
    rt.settle_all();rt.frame(FRAME);rt.frame(0.2);
    assert!(rt.find("keyboard-sheet").is_some(),"real shortcut opened the active modal");
    assert!(rt.elements().iter().any(|e|e.path.contains("/compare-state-a-spark/")&&e.inert));
    assert!(rt.wake_audit_deadlines()[2].is_none(),"no slot deadline while the spark is behind the modal");
    let covered=compare_spark(&rt);
    // A view under the translucent scrim need not be repainted for an
    // empty frame: the normal cache also holds its last pixels. Make the
    // actual same column's visible heading change as a stand-in receipt
    // would. This invalidates its containing paint cache without replacing
    // its stable spark key or changing its activity; the held pose must
    // survive the rebuild and each of the different 120ms glyph slots.
    for n in 0..6 {
        let name=format!("Covered model label {n}");
        let label=name.clone();let commits=rt.stats.commits;
        rt.update(|s,_|{
            let cmp=s.compare.compares.iter_mut().find(|c|c.compare_id=="cmp_origin").expect("same comparison");
            cmp.slots[0].route.label=Some(label);
        });
        rt.frame(0.12);
        assert!(rt.stats.commits>commits,"real covered content change rebuilt the view");
        assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("compare-name-text-a")&&e.text.as_deref()==Some(name.as_str())),"new column heading is actually drawn under the sheet");
        assert!(rt.find("keyboard-sheet").is_some(),"the same covering modal remains");
        assert!(rt.wake_audit_deadlines()[2].is_none(),"the covered repaint itself cannot rearm the spark");
        assert_eq!(compare_spark(&rt),covered,"covered glyphs hold their actually drawn pose at independent slot {n}");
    }
    let (x,y)=rt.find("keyboard-close").expect("the real modal close button");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.settle_all();rt.frame(FRAME);
    assert!(rt.find("keyboard-sheet").is_none());
    assert!(rt.wake_audit_deadlines()[2].is_some(),"the same running comparison resumes without another run");
    let resumed=compare_spark(&rt);rt.frame(0.12);assert_ne!(compare_spark(&rt),resumed);
}

#[test]
fn job227_comparison_spark_does_not_wake_when_window_hidden_or_motion_reduced(){
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut rt=running_compare();
    assert!(rt.wake_audit_deadlines()[2].is_some());
    rt.set_live_visible(false);rt.frame(0.2);
    assert!(rt.wake_audit_deadlines()[2].is_none());
    let held=compare_spark(&rt);rt.frame(0.12);assert_eq!(compare_spark(&rt),held);
    rt.set_live_visible(true);rt.frame(FRAME);
    assert!(rt.wake_audit_deadlines()[2].is_some());
    rt.set_system_reduced_motion(true);rt.settle_all();rt.frame(FRAME);
    assert!(rt.wake_audit_deadlines()[2].is_none());
    let still=compare_spark(&rt);rt.frame(0.12);assert_eq!(compare_spark(&rt),still);
}

#[inline(never)]
fn cover_window(with_watch:bool)->Box<Runtime<State>>{
    let mut s=State::default();home_cover_scene(&mut s);
    s.demo=true;s.browser.initialized=true;
    s.settings_panel.settings.tube="off".into();
    if with_watch {
        use locust_core::scout::types::{ScoutSettings,ScoutState};
        s.scout.state=Some(ScoutState{settings:ScoutSettings{on:true,teammate_id:Some("scout".into()),..Default::default()},cards:vec![],look_ids:vec![],last_look_at:Some(chrono::DateTime::<chrono::Utc>::from_timestamp(1_799_999_880,0).unwrap().to_rfc3339()),model_said:None,today:None,notes:vec![]});
    }
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1215.0,1600.0),rune::Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.poll=Some(poll_fixture);rt.on_key=Some(crate::on_key);
    rt.set_system_reduced_motion(with_watch);rt.settle_all();
    for _ in 0..5 {frame(&mut rt,FRAME);}
    rt
}
fn source_count(requests:&[(&str,u32,bool,std::time::Duration)],file:&str)->usize {
    requests.iter().filter(|(source,_,_,_)|source.ends_with(file)).count()
}
fn keyboard_modal(rt:&mut Runtime<State>){
    rt.key(rune::KeyEvent{key:rune::Key::Command('/'),mods:rune::Mods{cmd:true,..Default::default()}});
    rt.settle_all();frame(rt,FRAME);frame(rt,FRAME);
    assert!(rt.find("keyboard-sheet").is_some());
}
#[test]
#[cfg_attr(not(debug_assertions),ignore="names the file that asked, which a release build does not keep (rune el/tx.rs audit_wakes)")]
fn job227_home_cover_asks_no_own_frames_when_the_real_sheet_covers_it_or_window_is_hidden(){
    let _clock=CoverClock::new();
    let mut rt=cover_window(false);
    assert!(rt.find("home-cover").is_some());
    let (_,awake)=frame(&mut rt,0.1);
    assert!(source_count(&awake,"home_panel.rs")>0,"visible awake cover has a real cadence");
    keyboard_modal(&mut rt);
    let (_,covered)=frame(&mut rt,0.1);
    assert_eq!(source_count(&covered,"home_panel.rs"),0,"covered Home should not ask its own frame");
    let (x,y)=rt.find("keyboard-close").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.settle_all();frame(&mut rt,FRAME);frame(&mut rt,FRAME);
    let (_,uncovered)=frame(&mut rt,0.1);
    assert!(source_count(&uncovered,"home_panel.rs")>0,"same visible Home resumes");
    rt.set_live_visible(false);let (_,hidden)=frame(&mut rt,0.1);
    assert_eq!(source_count(&hidden,"home_panel.rs"),0,"hidden Home should not ask its own frame");
}

#[test]
#[cfg_attr(not(debug_assertions),ignore="names the file that asked, which a release build does not keep (rune el/tx.rs audit_wakes)")]
fn job227_visible_scout_receipts_share_one_minute_wake_and_modal_stops_it(){
    let _clock=CoverClock::new();
    let mut rt=cover_window(true);
    assert!(rt.find("scout-watching-receipt").is_some()||rt.find("home-card-watch").is_some(),"actual timed receipt on Home");
    // Normal interval continues under reduced animation motion because these
    // are words about time, not animation. One owner, not one per label.
    let receipts=|rt:&Runtime<State>|rt.elements().into_iter().filter(|e|matches!(e.key.as_deref(),Some("scout-watching-receipt"|"home-card-watch"))).filter_map(|e|e.text).collect::<Vec<_>>();
    let before=receipts(&rt);assert!(!before.is_empty());
    let (_,minute)=frame(&mut rt,60.0);
    assert_eq!(source_count(&minute,"scout_cards.rs"),1,"visible receipt clock asks exactly once in a minute");
    assert_ne!(receipts(&rt),before,"actual words advance to the next minute");
    keyboard_modal(&mut rt);
    let held=receipts(&rt);
    let (_,covered)=frame(&mut rt,60.0);
    assert_eq!(source_count(&covered,"scout_cards.rs"),0,"a covered receipt does not keep reading time");
    assert_eq!(receipts(&rt),held,"actual receipt words stand while covered");
}

#[test]
#[cfg_attr(not(debug_assertions),ignore="names the file that asked, which a release build does not keep (rune el/tx.rs audit_wakes)")]
fn job227_home_cover_stops_its_cadence_when_a_real_scroll_clips_it(){
    let _clock=CoverClock::new();
    let mut rt=cover_window(false);
    rt.set_viewport((1120.0,720.0),1.0);
    rt.update(|s,_|{
        for n in 0..24 {
            let mut mate=s.teammates[0].clone();
            mate.id=format!("audit-teammate-{n}");mate.name=format!("Fixture {n}");mate.busy=false;
            s.teammates.push(mate);
        }
    });rt.settle_all();frame(&mut rt,FRAME);frame(&mut rt,FRAME);
    let (_,before)=frame(&mut rt,0.1);
    assert!(source_count(&before,"home_panel.rs")>0);
    let pane=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("home-pane")).unwrap().rect;
    rt.wheel(pane[0]+pane[2]/2.0,pane[1]+pane[3]/2.0,-10000.0);
    rt.settle_all();frame(&mut rt,FRAME);frame(&mut rt,FRAME);
    let cover=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("home-cover")).expect("cover still mounted");
    assert!(cover.visible[2]<=0.5||cover.visible[3]<=0.5,"actual scroll clips cover: {:?}",cover.visible);
    let (_,after)=frame(&mut rt,0.1);
    assert_eq!(source_count(&after,"home_panel.rs"),0,"offscreen cover asks no own frames");
    rt.wheel(pane[0]+pane[2]/2.0,pane[1]+pane[3]/2.0,10000.0);
    rt.settle_all();frame(&mut rt,FRAME);frame(&mut rt,FRAME);
    let (_,back)=frame(&mut rt,0.1);
    assert!(source_count(&back,"home_panel.rs")>0,"same cover visible again resumes");
}

#[test]
#[cfg_attr(not(debug_assertions),ignore="names the file that asked, which a release build does not keep (rune el/tx.rs audit_wakes)")]
fn job227_working_roster_faces_hold_their_actual_pose_and_ask_no_wake_behind_a_modal(){
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut s=State::default();s.demo=true;s.browser.initialized=true;s.layout_pref="wide".into();
    crate::apply_team(&mut s,["audit-working-one","audit-working-two"].into_iter().map(|id|Teammate{
        id:id.into(),name:id.into(),role:String::new(),runtime:Some("codex".into()),model:None,account:None,busy:true,runs_in:"ask".into(),folder:None,
    }).collect());
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1215.0,800.0),rune::Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.poll=Some(poll_fixture);rt.on_key=Some(crate::on_key);rt.window_focus(true);
    rt.settle_all();for _ in 0..6 {frame(&mut rt,FRAME);}
    let poses=|rt:&Runtime<State>|["roster-audit-working-one","roster-audit-working-two"].map(|key|{
        assert!(rt.presented(&format!("bot-{key}")).is_some());
        format!("{:?}",rt.state.bot_stage.drawn_pose(key).expect("actual mounted face"))
    });
    let before=poses(&rt);let (_,moving)=frame(&mut rt,0.1);
    assert!(source_count(&moving,"bot_stage.rs")>0,"actual working face asks its cadence");
    assert_ne!(poses(&rt),before);
    keyboard_modal(&mut rt);
    let held=poses(&rt);let (_,covered)=frame(&mut rt,0.1);
    assert_eq!(source_count(&covered,"bot_stage.rs"),0,"covered face stage asks nothing");
    assert_eq!(poses(&rt),held,"actual held rigs do not advance while the foreground redraws");
    let (x,y)=rt.find("keyboard-close").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.settle_all();frame(&mut rt,FRAME);frame(&mut rt,FRAME);
    let (_,back)=frame(&mut rt,0.1);assert!(source_count(&back,"bot_stage.rs")>0);
}

// Unlike the ordinary mode transition measurement, this starts from the
// actual system preference before the first draw. The rail only mounts
// after measurements land, so the ordinary entrance and the no-fade
// reduced entrance must both go through that real late mount.
#[inline(never)]
fn job164_fresh_rail(fixture:fn(&mut State),reduced:bool) -> Walk {
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let _clock=CoverClock::new();
    let mut s=State::default();fixture(&mut s);s.demo=true;s.browser.initialized=true;
    let _saved=SampleWork::quiet(&mut s);
    let dark=s.appearance.unwrap_or(true);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1120.0,720.0),rune::Env::new(dark,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.set_system_reduced_motion(reduced);rt.poll=Some(poll_fixture);rt.settle_all();
    frame(&mut rt,FRAME);frame(&mut rt,FRAME);frame(&mut rt,FRAME);frame(&mut rt,FRAME);
    for key in ["prompt-rail","prompt-rail-mark-0","prompt-rail-mark-1","prompt-rail-mark-2","prompt-rail-mark-3"] {
        assert!(rt.presented(key).is_some(),"the measured rail really mounted: {key}");
    }
    let walk=walk_minute(&mut rt,if reduced{"job164-fresh-reduced"}else{"job164-fresh-ordinary"},if reduced{"reduced"}else{"entrance"});
    if reduced {
        assert_eq!(walk.draws,0,"fresh reduced motion leaves the rail paint unchanged");
        assert!(walk.tracks.is_empty(),"fresh reduced motion starts no rail presence track: {:?}",walk.tracks);
        assert_eq!(walk.frames,0,"fresh reduced motion asks no frame");
        assert!(!walk.dense&&walk.asks.is_empty()&&!rt.animating&&rt.wake_deadline().is_none(),
            "fresh reduced quiet leaves no timer/track: {:?}",walk.animations);
        assert!(walk.geometry_changes.is_empty(),"fresh reduced must not move actual drawn positions: {:?}",walk.geometry_changes);
    }
    walk
}
#[test]
fn job227_job164_fresh_reduced_motion_does_not_start_a_track(){
    job164_fresh_rail(crate::scenes::thread_busy_164_scene::dark,true);
    job164_fresh_rail(crate::scenes::thread_busy_164_scene::light,true);
}
#[test]
fn job227_job164_ordinary_motion_keeps_the_measured_rail_entrance(){
    for fixture in [crate::scenes::thread_busy_164_scene::dark as fn(&mut State),crate::scenes::thread_busy_164_scene::light] {
        let walk=job164_fresh_rail(fixture,false);
        assert!(walk.draws>0,"ordinary entrance changes painted instances");
        for key in ["prompt-rail","prompt-rail-mark-0","prompt-rail-mark-1","prompt-rail-mark-2","prompt-rail-mark-3"] {
            assert!(walk.tracks.keys().any(|(path,prop)|path.ends_with(&format!("/{key}"))&&*prop==10),
                "ordinary rail entrance still samples Presence: {key}, {:?}",walk.tracks);
        }
    }
}

/// What still moves between two arrivals while the open conversation's reply is written, ten words a second for three
/// seconds, looked at 240 times a second as a fast screen would.
#[inline(never)]
fn moved_while_words_arrive(writing: bool) -> BTreeMap<String, usize> {
    let _families = rune::text::with_families(look::FAMILIES.0, look::FAMILIES.1);
    let _clock = CoverClock::new();
    let mut s = State::default();
    crate::scenes::ledger_live_scene(&mut s);
    s.demo = true;
    s.browser.initialized = true;
    if !writing { s.ledger.as_mut().unwrap().snapshot.live.as_mut().unwrap().register = "working".into(); }
    let mut rt = Box::new(Runtime::with_text(s, crate::view, (1120.0, 720.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(look::BASE_FONTS, look::FAMILIES)));
    rt.settle_all();
    for _ in 0..8 { frame(&mut rt, 0.25); }
    let mut moved = BTreeMap::new();
    let tall = |rt: &Runtime<State>| rt.elements().iter().filter(|e| e.path.contains("/messages/")).map(|e| e.rect[3]).fold(0.0f32, f32::max);
    let before = tall(&rt);
    for n in 0..30 {
        rt.update(|s, _| {
            let pane = s.ledger.as_mut().unwrap();
            for items in [&mut pane.items, &mut pane.snapshot.items] {
                let words = items.iter_mut().rev().find_map(|item| match item {
                    ledger::Item::Assistant { text, .. } => Some(text), _ => None,
                }).expect("a reply being written");
                words.push_str(&format!(" and then the {n}th thing it found in the folder"));
            }
        });
        for _ in 0..24 {
            frame(&mut rt, 1.0 / 240.0);
            for (track, node, _) in rt.scene.store().touched_tracks() {
                if !rt.scene.store().is_active(track) { continue; }
                if let Some((path, _)) = rt.element_path(node) && path.contains("/messages/") {
                    *moved.entry(path.to_owned()).or_default() += 1;
                }
            }
        }
    }
    assert!(tall(&rt) > before + 40.0, "the reply really grew: {before} to {}", tall(&rt));
    moved
}

#[test]
fn a_reply_being_written_glides_nothing_between_its_words() {
    let moved = moved_while_words_arrive(true);
    assert!(moved.is_empty(), "still moving at the screen's own rate: {moved:#?}");
    assert!(!moved_while_words_arrive(false).is_empty(), "the look this counts is there when no words arrive");
}

// Job235: the working teammate is on Home, but its turn is elsewhere. Follow
// only real frame requests, counting the CSS lift and rest independently. No
// provider, wall clock, synthetic display-link ticks while sleeping, or change
// to the existing glyph/face presentation path.
#[derive(Default, Debug)]
struct HomeWorkWakes {
    frames: usize,
    paints: usize,
    stage: usize,
    /// Steps the working face was drawn at, whoever asked for the picture.
    faces: usize,
    shimmer: usize,
    loop_deadlines: usize,
    span: f64,
}

#[inline(never)]
fn job235_home_work_window() -> Box<Runtime<State>> {
    let mut s = State::default();
    home_cover_scene(&mut s);
    s.demo = true;
    s.browser.initialized = true;
    s.layout_pref = "wide".into();
    s.settings_panel.settings.tube = "off".into();
    s.home.cover_lit_count = 1;
    let mate = s.teammates.iter_mut().find(|t| t.id == "argon").unwrap();
    mate.busy = true;
    s.recent.iter_mut().find(|r| r.id == "sample-2").unwrap().state = "running".into();
    let mut rt = Box::new(Runtime::with_text(s, crate::view, (1215.0, 800.0),
        rune::Env::new(true, 1.0), rune::text::TextSystem::new(look::BASE_FONTS, look::FAMILIES)));
    rt.pointer_leave();
    rt.window_focus(true);
    rt.poll = Some(poll_fixture);
    rt.settle_all();
    for _ in 0..8 { frame(&mut rt, FRAME); }
    assert!(rt.find("home-card-argon").is_some(), "the working Home teammate is drawn");
    assert!(crate::sidebar::shimmering_as_built(&rt.state), "the work elsewhere is drawn in the sidebar");
    rt
}

#[inline(never)]
fn job235_home_work_sample(rt: &mut Runtime<State>) -> [HomeWorkWakes; 3] {
    let mut counted: [HomeWorkWakes; 3] = Default::default();
    let finish = rt.clock + 4.5;
    let mut previous = paint_signature(rt);
    let phase = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| !e.exiting && e.path.contains("/home-card-argon/") && e.loop_phase.is_some())
        .and_then(|e| e.loop_phase);
    let mut before = phase(rt);
    while rt.clock < finish && counted.iter().map(|c| c.frames).sum::<usize>() < 400 {
        let Some(target) = rt.wake_deadline().into_iter()
            .chain((rt.animating || rt.live_pending()).then_some(rt.clock + FRAME))
            .min_by(f64::total_cmp) else { break; };
        let next = target.max(rt.clock + FRAME);
        if next > finish { break; }
        let duration = next - rt.clock;
        let loop_due = rt.wake_audit_deadlines()[2].is_some_and(|at| at <= next + 1e-8);
        let band_wake = rt.state.band_wake;
        let face = rt.state.bot_stage.newest_drawing_s();
        let (_, requests) = frame(rt, duration);
        let after = phase(rt);
        // 46%–100% is the exact stationary interval (shell.css:5495–5500).
        // Count a boundary-crossing wake separately, rather than credit the
        // whole interval to either the lift or the rest.
        let bucket = match (before, after) {
            (Some(a), Some(b)) if a <= b && b < 0.46 => 0,
            (Some(a), Some(b)) if a <= b && a >= 0.46 => 1,
            _ => 2,
        };
        let c = &mut counted[bucket];
        c.frames += 1;
        let signature = paint_signature(rt);
        c.paints += usize::from(signature != previous);
        previous = signature;
        c.stage += source_count(&requests, "bot_stage.rs");
        c.faces += usize::from(rt.state.bot_stage.newest_drawing_s() != face);
        // The real band request comes from poll_visual_tail in main.rs.
        if rt.state.band_wake.is_some() && rt.state.band_wake != band_wake {
            assert!(requests.iter().any(|(source,_,paint,delay)|
                source.ends_with("main.rs") && *paint && delay.as_secs_f64() <= 0.050001),
                "the band's new stepped deadline must actually be asked");
            c.shimmer += 1;
        }
        c.loop_deadlines += usize::from(loop_due);
        c.span += duration;
        before = after;
    }
    counted
}

#[test]
#[cfg_attr(not(debug_assertions),ignore="names the wake source (the release build omits it)")]
fn job235_home_work_elsewhere_counts_moving_and_still_wakes_and_shimmer_without_face_motion() {
    let _clock = CoverClock::new();
    let mut rt = job235_home_work_window();
    let focused = job235_home_work_sample(&mut rt);
    eprintln!("JOB235_HOME_FOCUSED moving={:?} still={:?} edges={:?}", focused[0], focused[1], focused[2]);
    assert!(focused[0].frames > 0 && focused[1].frames > 0, "sample includes actual lift and long rest");
    // The shimmer's own wake serves the face: it steps 20 times a second, and asks for no picture of its own.
    let steps = focused[1].faces as f64 / focused[1].span;
    assert!((17.0..=21.0).contains(&steps), "the working rig still steps during the CSS wrapper's rest: {steps:.1} a second");
    assert_eq!(focused.iter().map(|c| c.stage).sum::<usize>(), 0, "the shimmer's wake serves the face");
    rt.window_focus(false);
    rt.settle_all();
    for _ in 0..4 { frame(&mut rt, FRAME); }
    assert!(!rt.state.window_focused);
    let held = job235_home_work_sample(&mut rt);
    eprintln!("JOB235_HOME_UNFOCUSED moving={:?} still={:?} edges={:?}", held[0], held[1], held[2]);
    let total = |f: fn(&HomeWorkWakes) -> usize| held.iter().map(f).sum::<usize>();
    assert_eq!(total(|c| c.stage), 0, "the unfocused face stage asks no frame");
    assert_eq!(total(|c| c.faces), 0, "an unfocused window's faces stand still");
    assert_eq!(total(|c| c.loop_deadlines), 0, "declarative loops are held");
    assert!(total(|c| c.shimmer) > 10, "the unchanged visible sidebar band asks repeatedly without the face");
    assert!(total(|c| c.paints) > 10, "the still-visible band's actual glyph paint moves");
    rt.set_system_reduced_motion(true);
    rt.settle_all();
    for _ in 0..4 { frame(&mut rt, FRAME); }
    let reduced = job235_home_work_sample(&mut rt);
    eprintln!("JOB235_HOME_REDUCED {reduced:?}");
    assert_eq!(reduced.iter().map(|c| c.shimmer + c.stage + c.loop_deadlines).sum::<usize>(), 0,
        "reduced motion asks no frame for these three owners");
}

// The same real clock-driven scenes, with owner-specific attribution rather
// than attributing every request while a wrapper is still to the wrapper.
#[derive(Default, Debug)]
struct Job236Rates {
    frames: usize,
    paints: usize,
    commits: u64,
    span: f64,
    sources: BTreeMap<(&'static str, u32, bool), usize>,
    loop_drawn: BTreeMap<String, usize>,
    loop_due: usize,
    live_due: usize,
    animating: usize,
    still_span: f64,
    still_frames: usize,
    still_sources: BTreeMap<(&'static str, u32, bool), usize>,
    still_loops: BTreeMap<String, usize>,
    still_live_due: usize,
    still_animating: usize,
    clock_changes: usize,
    clock_commits: u64,
    animation_lanes: BTreeMap<&'static str, usize>,
    still_animation_lanes: BTreeMap<&'static str, usize>,
    loop_owners: BTreeMap<(String, &'static str), usize>,
    still_loop_owners: BTreeMap<(String, &'static str), usize>,
    track_owners: BTreeMap<(String, u16), usize>,
    still_track_owners: BTreeMap<(String, u16), usize>,
    publishers: BTreeMap<(String, String, &'static str, u32), usize>,
    still_publishers: BTreeMap<(String, String, &'static str, u32), usize>,
    still_pending_publishers: BTreeMap<(String, String, &'static str, u32), usize>,
    still_pending_after: usize,
    // A Rect/Offset notification may be a different raw float yet the
    // retained rectangle may round to the same drawing grid. Count both.
    presented_changes: BTreeMap<(String, String, &'static str, u32, bool), usize>,
    still_presented_changes: BTreeMap<(String, String, &'static str, u32, bool), usize>,
}
#[inline(never)]
fn job236_thread_window(thinking: bool) -> Box<Runtime<State>> {
    let mut s = State::default();
    crate::scenes::ledger_live_scene(&mut s);
    s.demo = true;
    s.browser.initialized = true;
    s.layout_pref = "wide".into();
    if thinking {
        // The runtime's real projection, not an invented thinking register.
        crate::scenes::live_from(&mut s, &[
            crate::scenes::live_event("run.started", serde_json::json!({})),
        ], 23);
    }
    // The elapsed caption previously followed real wall seconds while this
    // measurement advanced virtual animation time. A slower test run would
    // count more caption rebuilds for the same nominal 3.5 seconds.
    let started = chrono::DateTime::parse_from_rfc3339(
        &s.ledger.as_ref().unwrap().snapshot.live.as_ref().unwrap().started_at
    ).unwrap().timestamp_millis();
    s.scene_live_now_ms = Some(started + 23_000);
    let mut rt = Box::new(Runtime::with_text(s, crate::view, (1215.0, 800.0),
        rune::Env::new(true, 1.0), rune::text::TextSystem::new(look::BASE_FONTS, look::FAMILIES)));
    rt.pointer_leave();
    rt.window_focus(true);
    rt.poll = Some(poll_fixture);
    rt.settle_all();
    for _ in 0..8 { frame(&mut rt, FRAME); }
    rt
}
#[inline(never)]
fn job236_count_rate(rt: &mut Runtime<State>, incoming: bool) -> Job236Rates {
    let start = rt.clock;
    let end = start + 3.5;
    let initially = rt.stats.commits;
    let mut out = Job236Rates::default();
    rt.audit_live_publications(true);
    let presentation = |rt: &Runtime<State>| rt.elements().into_iter()
        .map(|e|(e.path, (e.rect, e.opacity))).collect::<BTreeMap<_,_>>();
    let mut previous_rects = presentation(rt);
    let mut previous = paint_signature(rt);
    let mut next_arrival = start + 0.10;
    let live_clock = rt.state.scene_live_now_ms;
    let bounce_phase = |rt: &Runtime<State>| rt.elements().into_iter()
        .find(|e| !e.exiting && e.path.contains("/home-card-argon/") && e.loop_phase.is_some())
        .and_then(|e| e.loop_phase);
    let mut previous_phase = bounce_phase(rt);
    while rt.clock < end && out.frames < 350 {
        let live = rt.live_pending();
        let moving = rt.animating;
        let next = rt.wake_deadline().into_iter()
            .chain((moving || live).then_some(rt.clock + FRAME))
            .chain(incoming.then_some(next_arrival))
            .min_by(f64::total_cmp);
        let Some(target) = next else { break; };
        let next = target.max(rt.clock + FRAME);
        if next > end { break; }
        if incoming && next >= next_arrival {
            rt.update(|s, _| {
                let pane = s.ledger.as_mut().unwrap();
                for items in [&mut pane.items, &mut pane.snapshot.items] {
                    let text = items.iter_mut().rev().find_map(|item| match item {
                        ledger::Item::Assistant { text, .. } => Some(text), _ => None,
                    }).expect("a reply being written");
                    text.push_str(" and another word");
                }
            });
            next_arrival += 0.10;
        }
        out.live_due += usize::from(live);
        out.animating += usize::from(moving);
        out.loop_due += usize::from(rt.wake_audit_deadlines()[2].is_some_and(|at| at <= next + 1e-8));
        let delta = next - rt.clock;
        if let Some(at) = live_clock {
            rt.state.scene_live_now_ms = Some(at + ((next - start) * 1000.0).round() as i64);
        }
        let before_second = rt.state.live_clock_shown;
        let before_commits = rt.stats.commits;
        let (_, requests) = frame(rt, delta);
        if before_second != rt.state.live_clock_shown {
            out.clock_changes += 1;
            out.clock_commits += rt.stats.commits - before_commits;
        }
        let phase = bounce_phase(rt);
        let still = matches!((previous_phase, phase), (Some(a), Some(b)) if a <= b && a >= 0.46);
        previous_phase = phase;
        out.frames += 1;
        if still {
            out.still_span += delta;
            out.still_frames += 1;
            out.still_live_due += usize::from(live);
            out.still_animating += usize::from(moving);
        }
        let pending_after = rt.live_pending();
        if still && pending_after { out.still_pending_after += 1; }
        let current_rects = presentation(rt);
        let publications = rt.take_live_publication_audit();
        // Keep the per-frame receipt, not only the totals, when the diagnostic
        // is explicitly requested. A shared source may be bound to two keys.
        if still && std::env::var_os("JOB238_B_FRAME_TRACE").is_some() {
            eprintln!("JOB238_STILL_FRAME {} time={:.9} had_pending={live} pending_after={pending_after} publications={:?}",
                out.frames, rt.clock-start, publications.iter().map(|(path, property, file, line, count)| {
                    let file=file.split_once("apps/native/").map_or_else(|| file.split_once("vendor/rune/").map_or(*file,|(_,p)|p),|(_,p)|p);
                    (path,property,file,line,count)
                }).collect::<Vec<_>>());
        }
        for (path,property,file,line,count) in publications {
            let suffix = file.split_once("apps/native/").map_or_else(|| file.split_once("vendor/rune/").map_or(file,|(_,p)|p),|(_,p)|p);
            if let Some((previous, current)) = previous_rects.get(&path).zip(current_rects.get(&path)) {
                let changed = match property.as_str() {
                    "Rect" | "Offset" => Some(previous.0 != current.0),
                    "Opacity" => Some(previous.1 != current.1),
                    _ => None,
                };
                if let Some(changed) = changed {
                    let at = (path.clone(),property.clone(),suffix,line,changed);
                    *out.presented_changes.entry(at.clone()).or_default() += count;
                    if still { *out.still_presented_changes.entry(at).or_default() += count; }
                }
            }
            let key = (path,property,suffix,line);
            *out.publishers.entry(key.clone()).or_default() += count;
            if still {
                *out.still_publishers.entry(key.clone()).or_default() += count;
                if pending_after { *out.still_pending_publishers.entry(key).or_default() += count; }
            }
        }
        previous_rects = current_rects;
        for lane in rt.wake_audit_animations() {
            *out.animation_lanes.entry(lane).or_default() += 1;
            if still { *out.still_animation_lanes.entry(lane).or_default() += 1; }
        }
        for (path, lane) in rt.wake_audit_loop_owners() {
            *out.loop_owners.entry((path.to_owned(), lane)).or_default() += 1;
            if still { *out.still_loop_owners.entry((path.to_owned(), lane)).or_default() += 1; }
        }
        if rt.wake_audit_animations().contains(&"tracks") {
            for (track,node,prop) in rt.scene.store().touched_tracks() {
                if !rt.scene.store().is_active(track) { continue; }
                if let Some((path,_)) = rt.element_path(node) {
                    *out.track_owners.entry((path.to_owned(), prop.0)).or_default() += 1;
                    if still { *out.still_track_owners.entry((path.to_owned(), prop.0)).or_default() += 1; }
                }
            }
        }
        for (file,line,paint,delay) in requests {
            let suffix = file.split_once("apps/native/").map_or_else(|| file.split_once("vendor/rune/").map_or(file,|(_,p)|p),|(_,p)|p);
            *out.sources.entry((suffix,line,paint)).or_default() += 1;
            if still { *out.still_sources.entry((suffix,line,paint)).or_default() += 1; }
            if std::env::var_os("JOB236_B_MEASURE_BASELINE").is_none() &&
                file.ends_with("bot_stage.rs") && paint && sidebar::shimmering_as_built(&rt.state)
                && !rt.state.reduced_motion.get() {
                let at = rt.clock + delay.as_secs_f64();
                let band = at * 20.0;
                assert!((band - band.round()).abs() > 1e-6,
                    "the main window's stage asked again for the band's own slot: {at}");
            }
        }
        for e in rt.elements().into_iter().filter(|e| e.loop_phase.is_some() && !e.inert && !e.exiting &&
            e.visible[2] > 0.5 && e.visible[3] > 0.5 && e.opacity > 1.0/255.0) {
            *out.loop_drawn.entry(e.path.clone()).or_default() += 1;
            if still { *out.still_loops.entry(e.path).or_default() += 1; }
        }
        let painted = paint_signature(rt);
        out.paints += usize::from(painted != previous);
        previous = painted;
    }
    out.span = rt.clock - start;
    out.commits = rt.stats.commits - initially;
    rt.audit_live_publications(false);
    out
}

#[test]
#[cfg_attr(not(debug_assertions),ignore="names the wake source (the release build omits it)")]
fn job236_count_every_working_window_owner_at_real_deadlines() {
    let _clock = CoverClock::new();
    {
        let mut rt = job235_home_work_window();
        let out = job236_count_rate(&mut rt, false);
        eprintln!("JOB236_HOME {out:?}");
        assert!(out.span > 1.0 && out.paints > 10);
        assert!(out.still_span > 0.5 && out.still_frames > 0, "the working wrapper's actual stationary interval was measured");
        if std::env::var_os("JOB237_C_MEASURE_BASELINE").is_none() {
            assert!(out.still_loop_owners.keys().any(|(path,lane)| path.contains("home-cover-bot-wren") && *lane == "authored-step"),
                "the actual cover character sleeps to its next authored float step");
            assert!(!out.still_loop_owners.keys().any(|(path,lane)| path.contains("home-cover-bot-wren") && *lane == "display"),
                "the cover staircase cannot own a display-link frame");
        }
    }
    {
        let mut rt = job236_thread_window(true);
        let out = job236_count_rate(&mut rt, false);
        eprintln!("JOB236_THINKING {out:?}");
        assert!(out.span > 1.0 && out.paints > 10);
        assert!(out.clock_changes >= 2 && out.clock_changes <= 5, "the actual caption follows the test's virtual seconds");
        assert!(out.clock_commits >= out.clock_changes as u64, "a visible second changing is a legitimate rebuild");
    }
    {
        let mut rt = job236_thread_window(false);
        let out = job236_count_rate(&mut rt, true);
        eprintln!("JOB236_REPLY {out:?}");
        assert!(out.span > 1.0 && out.paints > 10 && out.commits > 10);
    }
}

#[test]
fn job238_same_time_home_drawn_shapes_and_paint_signatures() {
    // A comparison, not a locked picture: run the exact same mounted
    // timestamps on the prior and new wake policy. The real app fixture,
    // not a fabricated rig, supplies the moving face and the cover.
    let _clock = CoverClock::new();
    let mut rt = job235_home_work_window();
    let mut signatures = Vec::new();
    for n in 1..=120 {
        frame(&mut rt, FRAME);
        if n % 12 != 0 { continue; }
        let pose = rt.state.bot_stage.drawn_pose("home-card-face-argon").expect("actual mounted face");
        let mut shape = std::collections::hash_map::DefaultHasher::new();
        format!("{:?}", crate::look::faces::drawn_shape("home-card-face-argon").unwrap()).hash(&mut shape);
        signatures.push((n, paint_signature(&rt), shape.finish(), format!("{pose:?}")));
    }
    assert!(signatures.windows(2).any(|w| w[0].1 != w[1].1 && w[0].2 != w[1].2),
        "this is moving actual Home paint and its rig, not a static control");
    for (n,paint,shape,pose) in signatures { eprintln!("JOB238_HOME_SAME_TIME {n} {paint} {shape} {pose}"); }
}

// Bot.tsx:2012–2029 and frameBeat.ts:43–51: the active thread's
// full-sized rig must not double the painted rate of the faces beside
// names. Count actual published shape changes in the mounted window.
#[test]
fn job240_thread_full_face_does_not_double_the_side_face_drawing_rate() {
    use locust_core::bot_rig::{BotMotionLevel, FaceActivity};
    let _clock = CoverClock::new();
    let mut rt = job236_thread_window(false);
    let mut side = Vec::new();
    for e in rt.elements() {
        if e.inert || e.exiting || e.visible[2] <= 0.5 || e.visible[3] <= 0.5 { continue; }
        let Some(slot) = e.key.as_deref().and_then(|k| k.strip_prefix("bot-")) else { continue; };
        if matches!(rt.state.bot_stage.desired_activity(slot),
            Some(FaceActivity::Working | FaceActivity::Responding | FaceActivity::Thinking))
            && crate::look::faces::take_drawn_motion(slot) == Some(BotMotionLevel::Subtle)
        {
            side.push(slot.to_owned());
        }
    }
    assert!(!side.is_empty(), "a real working face beside a name is drawn");
    let mut slots = vec!["thread-live".to_owned()];
    slots.extend(side);
    let shape = |slot: &str| format!("{:?}", crate::look::faces::drawn_shape(slot).expect("real face shape"));
    let mut previous: Vec<_> = slots.iter().map(|slot| shape(slot)).collect();
    let mut changes = vec![0usize; slots.len()];
    for _ in 0..120 {
        frame(&mut rt, FRAME);
        for (index, slot) in slots.iter().enumerate() {
            let next = shape(slot);
            if previous[index] != next {
                changes[index] += 1;
                previous[index] = next;
            }
        }
    }
    eprintln!("JOB240_FACE_RATE {:?} {:?}", slots, changes);
    assert!(changes[0] > 35, "the full conversation face keeps its live 30 Hz drawing beat: {:?}", changes);
    for n in &changes[1..] {
        assert!((10..=32).contains(n), "a side canvas draws on its own 15 Hz beat, not the active face's beat: {:?}", changes);
    }
}

// Bot.tsx:2012: the cover rigs and sleeping marks share one paint wake,
// retaining the existing banked cover-clock cadence. The sleeping CSS
// marks still sample the actual cover age at
// every real frame (shell.css:5204–5232), including a non-beat frame.
#[test]
#[cfg_attr(not(debug_assertions), ignore="names the paint request site")]
fn job240_cover_uses_one_window_beat_and_does_not_turn_motion_into_data_poll() {
    let _clock = CoverClock::new();
    let mut rt = job235_home_work_window();
    let now = 1000.0 + rt.clock;
    rt.state.home.cover_clock = locust_core::cover_script::CoverClock::at(0.013);
    rt.state.home.cover_clock.set_playing(true, now);
    let mut asked = 0;
    let mut short_data = 0;
    for _ in 0..90 {
        let (_, requests) = frame(&mut rt, FRAME);
        let elapsed = rt.state.home.cover_clock.elapsed(1000.0 + rt.clock);
        if let Some(since) = rt.state.home.cover_zzz.since {
            for i in 0..3 {
                let expected=locust_core::home_cover::zzz_frame(i, elapsed-since, false);
                assert_eq!(rt.state.home.cover_zzz.opacity[i].get(), expected.opacity as f32,
                    "sleeping marks keep the authored cover age, not a capped copy");
            }
        }
        for (file, _, paint, duration) in requests {
            if !file.ends_with("home_panel.rs") || duration.as_secs_f64() > 0.034 { continue; }
            if paint {
                asked += 1;
                let slot = (elapsed + duration.as_secs_f64()) * 30.0;
                assert!((slot-slot.round()).abs()<1e-4, "cover paint must retain the original banked-clock beat");
            } else { short_data += 1; }
        }
    }
    eprintln!("JOB240_COVER_REQUESTS paint={asked} data={short_data}");
    assert!((40..=46).contains(&asked), "one cover paint request per existing cover drawing beat: {asked}");
    // A finite beat or sleeper transition can land close to its endpoint;
    // the per-frame animation itself must never start another data chain.
    assert!(short_data <= 2, "animation-only clock repeatedly requests data: {short_data}");
}

// Job248 A2: the same settled, focused Home used for the measurement, with
// an actual compact Routines page variant where the active teammate is
// below the rail's viewport. No face or band owns that variant's paint.
#[inline(never)]
fn job248_a2_fixture(working:bool,playing:bool,dot_only:bool)->Box<Runtime<State>>{
    let mut s=State::default();
    home_cover_scene(&mut s);
    s.demo=true;s.browser.initialized=true;s.layout_pref="wide".into();
    s.settings_panel.settings.tube="off".into();s.home.cover_lit_count=1;
    if working{
        s.teammates.iter_mut().find(|t|t.id=="argon").unwrap().busy=true;
        s.recent.iter_mut().find(|r|r.id=="sample-2").unwrap().state="running".into();
    }
    if dot_only{
        assert!(working&&!playing);
        // The compact rail still has the real teammates' faces. Put idle
        // rows in front of Argon so its running face is actually clipped.
        let idle=s.teammates.iter().find(|t|!t.busy).unwrap().clone();
        let mut rows=Vec::new();
        for n in 0..16{
            let mut mate=idle.clone();mate.id=format!("tm_job248_idle_{n}");mate.name=format!("Idle {n}");
            rows.push(mate);
        }
        rows.append(&mut s.teammates);s.teammates=rows;
        s.layout_pref="compact".into();
        crate::pages::show(&mut s,crate::pages::Page::Routines);
    }
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1215.0,800.0),rune::Env::new(true,1.0),
        rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.pointer_leave();rt.window_focus(true);rt.poll=Some(poll_fixture);
    rt.settle_all();for _ in 0..8{frame(&mut rt,FRAME);}
    let past=rt.clock-if playing{0.0}else{60.0};
    rt.state.cover=None;
    crate::cover_watch::observe(&mut rt.state,past,rune::last_input());
    rt.settle_all();for _ in 0..8{frame(&mut rt,FRAME);}
    let until=rt.clock+4.0;
    while let Some(next)=job248_a2_next(&rt){
        if next>until{break;}
        let dt=next-rt.clock;frame(&mut rt,dt);
    }
    assert_eq!(crate::cover_watch::away(&rt.state,rt.clock),!playing);
    assert_eq!(rt.find("titlebar-working-dot").is_some(),working);
    assert_eq!(crate::sidebar::shimmering_as_built(&rt.state),working&&!dot_only);
    if dot_only{
        assert!(crate::pages::is(&rt.state,crate::pages::Page::Routines));
        assert!(rt.find("rail").is_some(),"the real compact rail is drawn");
        let elements=rt.elements();
        let argon=elements.iter().find(|e|!e.exiting&&e.key.as_deref()==Some("rail-argon"))
            .expect("the real rail row of the working teammate is mounted");
        assert!(argon.visible[3]<=0.5,"the running face is outside the rail viewport: {:?}",argon.visible);
        assert_eq!(rt.state.bot_stage.active_count(),0,"no visible active face owns this window");
    }else{
        assert!(rt.find("home-card-argon").is_some());
    }
    rt
}

fn job248_a2_next(rt:&Runtime<State>)->Option<f64>{
    rt.wake_deadline().into_iter().chain((rt.animating||rt.live_pending()).then_some(rt.clock+FRAME))
        .min_by(f64::total_cmp).map(|t|t.max(rt.clock+FRAME))
}

#[test]
fn job248_a2_dot_does_not_ask_between_the_shimmer_and_face_deadlines(){
    let _clock=CoverClock::new();
    let mut rt=job248_a2_fixture(true,false,false);
    let until=rt.clock+4.0;
    let mut requests=0;let mut changed=0;let mut previous=paint_signature(&rt);
    while let Some(next)=job248_a2_next(&rt){
        if next>until{break;}
        let [_,paint,dot]=rt.wake_audit_deadlines();
        let paint=paint.expect("the real visible shimmer asks for the next step");
        let dot=dot.expect("the actual running dot remains mounted");
        assert!(dot+1e-7>=paint,"dot asked at {dot:.6} before the next existing paint {paint:.6}");
        let dt=next-rt.clock;frame(&mut rt,dt);requests+=1;
        let now=paint_signature(&rt);changed+=usize::from(previous!=now);previous=now;
    }
    // On two rates, 15 and 20, the face and the shimmer met on only some steps and made 30 pictures a second.
    assert!(requests>60&&requests<=84,"the face takes the shimmer's 20 steps a second while it runs: {requests} pictures in 4 s");
    assert!(changed>60,"real paint is still changing");
}

#[test]
fn job248_a2_dot_alone_keeps_asking_and_follows_its_wall_clock_curve(){
    let _clock=CoverClock::new();
    let mut rt=job248_a2_fixture(true,false,true);
    let mark=|rt:&Runtime<State>|rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("titlebar-working-dot")).unwrap();
    let first=mark(&rt);let started=rt.clock;let phase0=first.loop_phase.expect("the mounted pulse has a phase");
    let until=started+3.2;
    let mut requests=0;let mut lo=first.opacity;let mut hi=first.opacity;
    let ease=rune::Easing::cubic(0.25,0.1,0.25,1.0);
    // Electron shell.css:479,7632–7635. The cap changes only which
    // pictures it asks for, not the 1.6s opacity curve between samples.
    while let Some(next)=job248_a2_next(&rt){
        if next>until{break;}
        let [_,paint,dot]=rt.wake_audit_deadlines();
        assert!(paint.is_none()&&!rt.animating&&!rt.live_pending(),"the mounted compact page has no other paint owner");
        assert!(dot.is_some(),"the dot still owns a repaint with no face/band");
        let dt=next-rt.clock;frame(&mut rt,dt);requests+=1;
        let point=mark(&rt);let phase=point.loop_phase.unwrap();
        let expected=(phase0+(rt.clock-started)/1.6).rem_euclid(1.0);
        let error=(phase-expected).abs();
        assert!(error.min(1.0-error)<0.002,"wall phase {phase:.5} expected {expected:.5}");
        let value=if phase<0.5{1.0+(0.28-1.0)*ease.eval((phase*2.0)as f32)}
            else{0.28+(1.0-0.28)*ease.eval(((phase-0.5)*2.0)as f32)};
        assert!((point.opacity-value).abs()<0.035,"same CSS ease curve");
        assert_eq!(point.rect,first.rect,"opacity only, no moving dot");
        lo=lo.min(point.opacity);hi=hi.max(point.opacity);
    }
    assert!((60..=66).contains(&requests),"20Hz pulse must keep drawing on its own: {requests}");
    assert!(lo<0.32&&hi>0.95,"the visible dot reaches both ends: {lo}..{hi}");
}

/// Normal debug/test build, no frame-profile feature needed for the amended
/// request's five frame counts. The scratch one-hot restores the previous
/// cap for an identical baseline run of this same mounted selector.
#[test]
fn job248_a2_count_all_five_states(){
    let _clock=CoverClock::new();
    for (name,working,playing,dot_only) in [
        ("rest",false,false,false),("playing",false,true,false),("playing-working",true,true,false),
        ("rest-working",true,false,false),("dot-only",true,false,true)
    ]{
        let mut rt=job248_a2_fixture(working,playing,dot_only);
        let until=rt.clock+8.0;let start_commits=rt.stats.commits;
        let mut count=0;let mut changed=0;let mut previous=paint_signature(&rt);
        let mut due=[0usize;3];let mut sources=BTreeMap::<String,usize>::new();
        while let Some(next)=job248_a2_next(&rt){
            if next>until{break;}
            for (i,at) in rt.wake_audit_deadlines().into_iter().enumerate(){
                due[i]+=usize::from(at.is_some_and(|d|d<=next+1e-7));
            }
            let dt=next-rt.clock;let (_,requests)=frame(&mut rt,dt);count+=1;
            for (file,line,paint,_) in requests{
                let file=file.split_once("apps/native/").map_or(file,|(_,p)|p);
                *sources.entry(format!("{file}:{line}:{}",if paint{"paint"}else{"data"})).or_default()+=1;
            }
            let now=paint_signature(&rt);changed+=usize::from(previous!=now);previous=now;
        }
        eprintln!("JOB248_A2 {name} virtual_seconds=8 requested={count} changed={changed} commits={} due={due:?}",rt.stats.commits-start_commits);
        for (where_,n) in sources{eprintln!("JOB248_A2_ASK {name} {n} {where_}");}
    }
}
