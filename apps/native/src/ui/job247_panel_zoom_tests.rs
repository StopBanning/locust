//! Job247 D: mount the existing real window fixtures. No hosts, providers, terminal children.
use super::*;
use rune::{Env, Key, Runtime};
use std::collections::BTreeSet;

const SCALES:[f32;5]=[1.,1.2,1.44,1.728,2.0736];

#[inline(never)]
fn seeded(name:&str)->State {
    let mut s=State::default();
    match name {
        "browser-held"|"browser-held-light"=>{
            crate::browser_panel::scene(&mut s);
            crate::scenes::ledger_transcript_scene(&mut s);
            if name.ends_with("-light"){s.appearance=Some(false);}
        },
        "terminal-held"|"terminal-held-light"=>{
            crate::terminal_panel::scene(&mut s);
            crate::scenes::ledger_transcript_scene(&mut s);
            if name.ends_with("-light"){s.appearance=Some(false);}
        },
        "activity"|"activity-light"=>{
            crate::scenes::ledger_transcript_scene(&mut s);
            s.inspector_open=true;
            if name.ends_with("-light"){s.appearance=Some(false);}
        },
        _=>{
            let (_,seed)=crate::SCENES.iter().find(|(scene,_)|*scene==name).unwrap();
            seed(&mut s);
        }
    }
    s.demo=true;s.browser.initialized=true;s.layout_pref="auto".into();
    s
}
#[inline(never)]
fn window(name:&str,zoom:f32)->Box<Runtime<State>>{
    let dark=!name.ends_with("-light");
    let mut rt=Box::new(Runtime::with_text(seeded(name),crate::view,(1120.,720.),Env::new(dark,1.),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.on_key=Some(crate::on_key);
    rt.set_view_zoom(zoom);
    rt.set_system_reduced_motion(true);
    rt.set_full_keyboard_access(true);
    land(&mut rt);
    rt
}
fn land(rt:&mut Runtime<State>){for _ in 0..12{rt.frame(0.05);}}
fn item(rt:&Runtime<State>,k:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(k)).unwrap_or_else(||panic!("missing {k}"))
}
fn encloses(a:[f32;4],b:[f32;4])->bool{
    let d=0.6;
    b[0]>=a[0]-d&&b[1]>=a[1]-d&&b[0]+b[2]<=a[0]+a[2]+d&&b[1]+b[3]<=a[1]+a[3]+d
}
fn intersects(a:[f32;4],b:[f32;4])->bool{
    (a[0]+a[2]).min(b[0]+b[2])-a[0].max(b[0])>0.6 &&
        (a[1]+a[3]).min(b[1]+b[3])-a[1].max(b[1])>0.6
}
fn inside(e:&rune::ElementInfo,p:&rune::ElementInfo)->bool{e.path.starts_with(&(p.path.clone()+"/"))}
fn visible(e:&rune::ElementInfo)->bool{!e.exiting&&!e.inert&&e.opacity>0.01&&e.visible[2]>0.5&&e.visible[3]>0.5}
fn picked(rt:&Runtime<State>,e:&rune::ElementInfo)->bool{
    let [x,y,w,h]=e.visible;
    let r=rt.logical_to_window([x+w/2.,y+h/2.,0.,0.]);
    let (x,y)=rt.window_to_logical((r[0],r[1]));
    rt.element_at(x,y).is_some_and(|p|p.path()==e.path||p.path().starts_with(&(e.path.clone()+"/")))
}
const SCENES_D:[&str;16]=["browser","browser-light","terminal","terminal-light","file-viewer","file-viewer-light",
    "file-viewer-code","file-viewer-code-light","browser-held","browser-held-light","terminal-held","terminal-held-light","activity","activity-light","compare-two-answers","compare-two-answers-light"];
const GROUPS:[&str;12]=["thread-header","composer-box","composer-footer","browser-head","browser-bar","terminal-panel","inspector-head","inspector-tabs","file-reader/head","compare-heads","compare-feet","compare-bar"];
const MEASURES:[&str;26]=["app-window","app-body","app-panes","conversation-column","thread-header","thread-header-actions",
    "thread-header-who","thread-header-name","thread-header-route","messages","composer-column","composer-box","composer",
    "composer-footer","mode-chip","folder-chip","model-chip","model-chip-name","composer-voice-send","browser-panel","browser-head",
    "browser-bar","terminal-panel","file-reader","inspector-panel","compare-scroll"];

#[test]
#[ignore="Job247 D baseline/after complete geometry and focus census"]
fn job247_d_sweep_panel_geometry_and_tab() {
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for name in SCENES_D {
       for zoom in SCALES {
          if std::env::var("JOB247_D_SCENE").ok().is_some_and(|s|s!=name){continue;}
          let mut rt=window(name,zoom);
          assert_eq!(rt.window_viewport(),(1120.,720.));
          let els=rt.elements();
          for e in els.iter().filter(|e|!e.exiting&&e.key.as_deref().is_some_and(|k|MEASURES.contains(&k))){
              eprintln!("JOB247_D_RECT {name} {zoom:.4} {} rect={:?} visible={:?}",e.key.as_deref().unwrap(),rt.logical_to_window(e.rect),rt.logical_to_window(e.visible));
          }
          for key in ["browser-panel","terminal-panel","file-reader","inspector-panel"] {
              let Some(pane)=els.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key))else{continue};
              let work=els.iter().find(|e|!e.exiting&&e.key.as_deref()==Some("app-panes")).unwrap();
              if !encloses(work.rect,pane.rect){eprintln!("JOB247_D_OUTSIDE_PANEL {name} {zoom:.4} {key}");}
              for e in els.iter().filter(|e|visible(e)&&inside(e,pane)&&(e.focusable||e.text.is_some())) {
                  if !encloses(pane.rect,e.visible){eprintln!("JOB247_D_OUTSIDE_CONTENT {name} {zoom:.4} {key} {}",e.key.as_deref().unwrap_or(&e.path));}
              }
              for key in ["thread-header","composer-box","composer-footer","model-chip-name"] {
                  if let Some(e)=els.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key))&&intersects(e.visible,pane.visible) {
                      eprintln!("JOB247_D_CROSS_PANE {name} {zoom:.4} {key} {:?}",pane.key);
                  }
              }
          }
          if let (Some(chip),Some(words))=(els.iter().find(|e|e.key.as_deref()==Some("model-chip")&&!e.exiting),els.iter().find(|e|e.key.as_deref()==Some("model-chip-name")&&!e.exiting)) {
              if !encloses(chip.rect,words.rect){eprintln!("JOB247_D_MODEL_OUTSIDE_CHIP {name} {zoom:.4}");}
          }
          for group in GROUPS {
             let Some(p)=els.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(group))else{continue};
             let controls:Vec<_>=els.iter().filter(|e|inside(e,p)&&visible(e)&&e.focusable&&matches!(e.role,"button"|"tab"|"textbox")).collect();
             for e in &controls{
                if !encloses(p.rect,e.rect)||!picked(&rt,e){
                    eprintln!("JOB247_D_BAD_CONTROL {name} {zoom:.4} {group} {} contained={} picked={}",e.key.as_deref().unwrap_or(&e.path),encloses(p.rect,e.rect),picked(&rt,e));
                }
             }
             for (i,a) in controls.iter().enumerate(){for b in &controls[i+1..]{
                if !inside(a,b)&&!inside(b,a)&&intersects(a.visible,b.visible){
                    eprintln!("JOB247_D_OVERLAP {name} {zoom:.4} {group} {} {}",a.key.as_deref().unwrap_or(&a.path),b.key.as_deref().unwrap_or(&b.path));
                }
             }}
          }
          let tab_paths:BTreeSet<_>=rt.keyboard_audit().into_iter().filter(|v|v.get("tab").is_some_and(|v|!v.is_null()))
              .filter_map(|v|v["path"].as_str().map(str::to_owned)).collect();
          // A selected tab is the tab-group's only stop; sibling tabs are reached by
          // arrows (Electron's roving groups). Count actual Tab stops, not every tab.
          let want:BTreeSet<_>=els.iter().filter(|e|tab_paths.contains(&e.path)&&visible(e)&&e.focusable&&matches!(e.role,"button"|"tab"|"textbox")
               && GROUPS.iter().any(|key|els.iter().find(|p|p.key.as_deref()==Some(key)&&!p.exiting).is_some_and(|p|inside(e,p))))
              .map(|e|e.path.clone()).collect();
          let mut visited=BTreeSet::new();
          let mut first=None;
          for _ in 0..(els.iter().filter(|e|e.focusable&&!e.inert).count()+6).min(200){
              rt.key(Key::Tab.into());rt.frame(0.);
              if let Some(e)=rt.elements().into_iter().find(|e|e.focused&&!e.exiting){
                  if first.as_ref()==Some(&e.path){break;}
                  if first.is_none(){first=Some(e.path.clone());}
                  visited.insert(e.path);
              }
          }
          for path in want.difference(&visited){eprintln!("JOB247_D_TAB_MISS {name} {zoom:.4} {path}");}
          eprintln!("JOB247_D_CASE {name} {zoom:.4} visible_controls={} visited={}",want.len(),want.intersection(&visited).count());
       }
    }
}

fn press(rt:&mut Runtime<State>,key:&str){
    let e=item(rt,key);
    assert!(picked(rt,&e),"{key} cannot be hit at {:?}",rt.logical_to_window(e.visible));
    let [x,y,w,h]=e.visible;
    rt.pointer_down(x+w/2.0,y+h/2.0);
    rt.pointer_up(x+w/2.0,y+h/2.0);
    land(rt);
}
fn assert_drawer_and_thread(rt:&Runtime<State>,pane:&str){
    let work=item(rt,"app-panes");
    let drawer=item(rt,pane);
    let column=item(rt,"conversation-column");
    assert!(encloses(work.rect,drawer.rect),"{pane} escapes the workroom");
    assert!(column.rect[2]>0.0,"conversation must not have zero width");
    for key in ["thread-header","composer-box","composer-footer","model-chip-name"] {
        let e=item(rt,key);
        assert!(!intersects(drawer.visible,e.visible),"{key} obscured by {pane}: {:?} vs {:?}",e.visible,drawer.visible);
        assert!(encloses(work.rect,e.visible),"{key} escapes workroom");
    }
    let name=item(rt,"model-chip-name");
    let chip=item(rt,"model-chip");
    assert!(encloses(chip.rect,name.rect),"model words outside their chip");
    assert!(encloses(item(rt,"composer-footer").rect,chip.rect),"model chip outside its own footer");
}
#[test]
fn job247_d_zoomed_browser_leaves_a_real_composer_and_close_control(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for name in ["browser","browser-light"] {for zoom in SCALES {
        let mut rt=window(name,zoom);
        assert_drawer_and_thread(&rt,"browser-panel");
        // A selected folder may reduce to its icon, but the *missing*
        // folder's warning words are information, not an expendable label
        // (shell.css:25233, thread_view::folder_chip).
        let missing=item(&rt,"folder-chip-name");
        assert_eq!(missing.text.as_deref(),Some("No folder"),"fixture must retain missing folder words");
        let width=rune::text::advance("No folder",crate::look::type_::COMPOSER_CHIP);
        assert!(missing.visible[2]>=width-0.75,
            "missing-folder words clipped: width {} needs {width}",missing.visible[2]);
        let pane=item(&rt,"browser-panel");
        let viewport=item(&rt,"browser-viewport");
        assert!(encloses(pane.rect,viewport.rect),"native page rectangle leaves browser pane at {zoom}");
        let host_rect=crate::invariants::lock(&rt.state.browser.host).rect;
        assert!(encloses(pane.rect,host_rect),"actual native page placement leaves pane");
        for words in rt.elements().iter().filter(|e|inside(e,&viewport)&&e.text.is_some()&&visible(e)) {
            assert!(encloses(pane.rect,words.visible),"placeholder words leave browser pane");
        }
        // The measured field is an actual editable input, not an invisible
        // clipped text seat behind the native browser panel.
        let composer=item(&rt,"composer");
        assert!(composer.visible[2]>1.0&&picked(&rt,&composer),"composer invisible/covered at {zoom}");
        let close=item(&rt,"browser-hide");
        assert!(rt.keyboard_audit().iter().any(|v|v["path"].as_str()==Some(&close.path)&&!v["tab"].is_null()),"close is not in the Tab ring");
        press(&mut rt,"browser-hide");
        assert!(!crate::invariants::lock(&rt.state.browser.host).open);
    }}
}
#[test]
fn job247_d_zoomed_terminal_keeps_a_composer_and_close_control(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for zoom in SCALES {
        let mut rt=window("terminal",zoom);
        assert_drawer_and_thread(&rt,"terminal-panel");
        assert!(item(&rt,"messages").visible[3]>1.0,"command log left no viewport for the conversation at {zoom}");
        let log=item(&rt,"command-log");
        assert!(log.visible[3]>1.0,"the existing command log remains visible and scrollable");
        assert!(encloses(item(&rt,"app-panes").rect,log.visible),"command log escaped the workroom");
        press(&mut rt,"terminal-hide");
        assert!(!rt.state.terminal.open);
    }
}
#[test]
fn job247_d_zoomed_file_keeps_its_close_and_model_inside(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for zoom in SCALES {
        let mut rt=window("file-viewer",zoom);
        assert_drawer_and_thread(&rt,"file-reader");
        press(&mut rt,"file-reader/close");
        assert!(rt.state.file_view.is_none());
    }
}

#[test]
fn job247_d_zoomed_browser_keeps_address_and_held_header_actions_reachable(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for zoom in [1.728,2.0736] {
        let mut rt=window("browser-held",zoom);
        assert_drawer_and_thread(&rt,"browser-panel");
        let bar=item(&rt,"browser-bar");
        let address=item(&rt,"browser-address");
        let go=item(&rt,"browser-go");
        assert!(address.rect[2]>1.0&&encloses(bar.rect,address.rect)&&picked(&rt,&address),"address outside browser bar");
        assert!(encloses(bar.rect,go.rect)&&picked(&rt,&go),"Go outside browser bar");
        let header=item(&rt,"thread-header");
        let actions=item(&rt,"thread-header-actions");
        assert!(encloses(header.rect,actions.visible),"header actions outside header");
        // At the largest factor the old one-row header reserved no width
        // at all for these actual name/model words, even though More was hit.
        for key in ["thread-header-name","thread-header-route"] {
            let words=item(&rt,key);
            assert!(words.text.as_deref().is_some_and(|t|!t.is_empty())
                &&words.visible[2]>1.0&&encloses(header.rect,words.visible),
                "{key} lost its visible width to header actions: {:?}",words.visible);
            assert!(!intersects(words.visible,actions.visible),"{key} covered by header actions");
        }
        let more=item(&rt,"thread-header-more");
        let path=more.path.clone();
        let mut reached=false;
        for _ in 0..100 {
            rt.key(Key::Tab.into());rt.frame(0.);
            if rt.elements().into_iter().any(|e|e.path==path&&e.focused&&!e.exiting){
                reached=true;break;
            }
        }
        assert!(reached,"held header More not reached by Tab");
        land(&mut rt);
        let more=item(&rt,"thread-header-more");
        assert!(encloses(header.rect,more.visible)&&more.visible[2]>1.0&&picked(&rt,&more),"focused More not revealed inside header");
    }
}

#[test]
fn job247_d_zoomed_inspector_receipt_is_revealed_by_roving_keys(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let mut rt=window("activity",2.0736);
    assert_drawer_and_thread(&rt,"inspector-panel");
    let activity=item(&rt,"inspector-tab-activity");
    let mut reached=false;
    for _ in 0..100 {
        rt.key(Key::Tab.into());rt.frame(0.);
        if rt.elements().into_iter().any(|e|e.path==activity.path&&e.focused&&!e.exiting){
            reached=true;break;
        }
    }
    assert!(reached,"selected Activity tab not reached by Tab");
    for _ in 0..3 {rt.key(Key::Right.into());land(&mut rt);}
    let receipt=item(&rt,"inspector-tab-receipt");
    let tabs=item(&rt,"inspector-tabs");
    assert_eq!(rt.state.inspector_tab,crate::inspector_panel::Tab::Receipt);
    assert!(receipt.focused);
    assert!(encloses(tabs.rect,receipt.rect)&&picked(&rt,&receipt),
        "selected Receipt not entirely revealed inside tab strip: {:?} vs {:?}",receipt.rect,tabs.rect);
}

#[test]
fn job247_d_zoomed_browser_header_keeps_its_title_partition_and_buttons_separate(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let rt=window("browser",2.0736);
    let header=item(&rt,"browser-head");
    let partition=item(&rt,"browser-partition");
    let new_tab=item(&rt,"browser-new-tab");
    let hide=item(&rt,"browser-hide");
    for e in [&partition,&new_tab,&hide] {
        assert!(encloses(header.rect,e.rect),"header item outside header: {:?}",e.key);
    }
    for (a,b) in [(&partition,&new_tab),(&partition,&hide),(&new_tab,&hide)]{
        assert!(!intersects(a.visible,b.visible),"header controls and partition overlap");
    }
    let title=rt.elements().into_iter().find(|e|inside(e,&header)&&e.text.as_deref()==Some("Browser")&&!e.exiting)
        .expect("real Browser title");
    assert!(encloses(header.rect,title.rect)&&!intersects(title.visible,partition.visible),"title and session label overlap");
    for words in rt.elements().iter().filter(|e|inside(e,&partition)&&e.text.is_some()&&visible(e)) {
        assert!(encloses(partition.rect,words.visible),"session label escapes the shrinking lane");
    }
    assert!(picked(&rt,&new_tab)&&picked(&rt,&hide),"header buttons covered");
}

#[test]
fn job247_d_zoomed_compare_scroll_reveals_the_clipped_keep_control(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for zoom in [1.728,2.0736] {
        let mut rt=window("compare-two-answers",zoom);
        let port=item(&rt,"compare-scroll");
        let feet=item(&rt,"compare-feet");
        let [x,y,w,h]=port.rect;
        rt.wheel_xy(x+w/2.0,y+h/2.0,-100_000.0,0.0);
        land(&mut rt);
        let keep=item(&rt,"compare-keep-b");
        assert!(encloses(feet.rect,keep.rect)&&picked(&rt,&keep),
            "horizontal comparison scroll did not reveal Keep B at {zoom}");
    }
}

// CompareView.tsx:577–625 places actual retry/keep buttons after the
// scroll body. Focus must reveal the footer's own button by moving the
// sibling column viewport. Never press Keep in this geometry fixture.
fn tab_compare_footer(retry:bool){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let mut rt=window("compare-two-answers",2.0736);
    let next=if retry {
        rt.update(|s,_|s.compare.snapshots.get_mut("m_release_b").unwrap().failed=true);
        land(&mut rt);
        "compare-retry-b"
    } else { "compare-keep-b" };
    let first=item(&rt,"compare-keep-a");
    let mut reached=false;
    for _ in 0..100 {
        rt.key(Key::Tab.into());rt.frame(0.);
        if rt.elements().iter().any(|e|e.path==first.path&&e.focused&&!e.exiting){
            reached=true;break;
        }
    }
    assert!(reached,"actual Keep A is a keyboard stop");
    // Put the shared scroller at its left edge while A retains focus.
    let port=item(&rt,"compare-scroll");
    let [x,y,w,h]=port.rect;
    rt.wheel_xy(x+w/2.0,y+h/2.0,100_000.0,0.0);
    land(&mut rt);
    assert!(item(&rt,"compare-keep-a").focused);
    let feet=item(&rt,"compare-feet");
    let b=item(&rt,next);
    assert!(!encloses(feet.rect,b.rect),"the actual next button is clipped before Tab");
    rt.key(Key::Tab.into());land(&mut rt);
    let b=item(&rt,next);
    assert!(b.focused&&b.focus_visible,"the next actual keyboard stop is the second footer action");
    let feet=item(&rt,"compare-feet");
    assert!(encloses(feet.rect,b.rect)&&picked(&rt,&b),
        "focused second footer action must be entirely visible/hittable: {:?} vs {:?}",b.rect,feet.rect);
    // Going back once reveals the earlier control in the same road.
    let [x,y,w,h]=port.rect;
    rt.wheel_xy(x+w/2.0,y+h/2.0,-100_000.0,0.0);
    land(&mut rt);
    // At this width A can already be visible even at the far edge;
    // in either case back-Tab returns to its real hit-testable button.
    rt.key(rune::KeyEvent{key:Key::Tab,mods:rune::Mods{shift:true,..Default::default()}});land(&mut rt);
    let a=item(&rt,"compare-keep-a");
    assert!(a.focused&&a.focus_visible&&encloses(feet.rect,a.rect)&&picked(&rt,&a),
        "back-Tab must reveal Keep A and keep it focused");
}

#[test]
fn job248_e_tab_reveals_the_next_compare_footer_button(){tab_compare_footer(false);}
#[test]
fn job248_e_tab_reveals_the_retry_footer_button(){tab_compare_footer(true);}

// Job248 E: the four previously surviving guards need different content
// and a more extreme whole-window scale, not assertions on their flags.
// This reports actual geometry/hits and the result of scrolling a blank
// browser's own placeholder, for clean and one-hot mutated builds.
#[inline(never)]
fn extreme_state(kind:&str)->State{
    let mut s=seeded(if kind=="terminal"{"terminal-held"}else{"browser-held"});
    if kind!="terminal" {
        let mut h=crate::invariants::lock(&s.browser.host);
        h.profiles[0].1="Made up teammate with a deliberately much longer session name for layout".into();
        if kind=="empty" {
            for tab in &mut h.tabs {tab.url.clear();tab.title="New tab".into();}
            s.browser.address.text.clear();
            s.demo=false; // mount the actual blank-page words instead of the picture stand-in
        } else {
            s.browser.address.text="https://example.invalid/synthetic/long/address/with/many/segments/never-opened".into();
        }
    }
    s
}
#[inline(never)]
fn extreme_window(kind:&str,zoom:f32,size:(f32,f32))->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::with_text(extreme_state(kind),crate::view,size,Env::new(true,1.),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.on_key=Some(crate::on_key);
    rt.set_view_zoom(zoom);
    rt.set_system_reduced_motion(true);
    rt.set_full_keyboard_access(true);
    land(&mut rt);
    rt
}
fn extreme_read(rt:&Runtime<State>,kind:&str,zoom:f32,size:(f32,f32),stage:&str){
    const KEYS:&[&str]=&["app-panes","conversation-column","thread-header","composer-box","composer",
        "browser-panel","browser-head","browser-partition","browser-new-tab","browser-hide","browser-bar",
        "browser-form","browser-address","browser-go","browser-viewport","browser-empty","browser-empty-open",
        "browser-empty-apart","terminal-panel"];
    let els=rt.elements();
    for key in KEYS{
        if let Some(e)=els.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(*key)){
            eprintln!("JOB248_E_EXTREME {kind} {zoom} {:?} {stage} {key} rect={:?} visible={:?} hit={} focused={} caret={:?} scrolled={:?}",
                size,rt.logical_to_window(e.rect),rt.logical_to_window(e.visible),visible(e)&&picked(rt,e),e.focused,e.caret,e.scrolled);
            if *key=="browser-partition" {
                for word in els.iter().filter(|w|!w.exiting&&w.text.is_some()&&inside(w,e)){
                    eprintln!("JOB248_E_EXTREME {kind} {zoom} {:?} {stage} partition-word rect={:?} visible={:?}",
                        size,rt.logical_to_window(word.rect),rt.logical_to_window(word.visible));
                }
            }
        } else {
            eprintln!("JOB248_E_EXTREME {kind} {zoom} {:?} {stage} {key} absent",size);
        }
    }
}
#[test]
#[ignore="Job248 E high-zoom geometry comparison of previously unproved guards"]
fn job248_e_extreme_drawer_guard_census(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for kind in ["terminal","long-browser","empty"] {
        for size in [(1120.,720.),(1920.,1080.),(2560.,1600.)]{
            for zoom in [3.,5.]{
                let mut rt=extreme_window(kind,zoom,size);
                extreme_read(&rt,kind,zoom,size,"at-rest");
                if kind=="long-browser" {
                    if let Some(address)=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("browser-address")&&visible(e)&&picked(&rt,e)){
                        let [x,y,w,h]=address.visible;
                        rt.pointer_down(x+w/2.,y+h/2.);rt.pointer_up(x+w/2.,y+h/2.);
                        rt.key(Key::End.into());land(&mut rt);
                        extreme_read(&rt,kind,zoom,size,"address-focused");
                    }
                } else if kind=="empty" {
                    if let Some(port)=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("browser-viewport")&&visible(e)){
                        let [x,y,w,h]=port.visible;
                        rt.wheel(x+w/2.,y+h/2.,-100_000.);
                        land(&mut rt);
                        extreme_read(&rt,kind,zoom,size,"placeholder-wheel");
                    }
                }
            }
        }
    }
}

// Job248: each of the former survivors now has a separate measured
// witness from the 18-case sweep. These assert real geometry/hits,
// not the presence of a source guard or perfect fit at 500%.
#[test]
fn job248_e_extreme_thread_does_not_cover_the_terminal(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let rt=extreme_window("terminal",5.,(1120.,720.));
    let thread=item(&rt,"conversation-column");
    let terminal=item(&rt,"terminal-panel");
    let work=item(&rt,"app-panes");
    assert!(encloses(work.rect,thread.rect)&&thread.rect[2]>1.0);
    assert!(thread.rect[0]+thread.rect[2]<=terminal.rect[0]+0.6,
        "the actual conversation must end before the held terminal: {:?} vs {:?}",thread.rect,terminal.rect);
}

#[test]
fn job248_e_extreme_address_retains_a_horizontal_lane(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let rt=extreme_window("long-browser",5.,(1120.,720.));
    let pane=item(&rt,"browser-panel");
    let form=item(&rt,"browser-form");
    let address=item(&rt,"browser-address");
    // At 500% the height is exhausted and Go can still overrun. The
    // stacked form preserves a positive width and the actual address
    // begins inside the physical window instead of entirely to its right.
    assert!(form.rect[2]>1.0,"the address form cannot have zero width");
    assert!(address.rect[0]>=pane.rect[0]-0.6&&
        address.rect[0]+address.rect[2]<=pane.rect[0]+pane.rect[2]+0.6,
        "the address escaped the horizontal browser lane: {:?}",address.rect);
    assert!(intersects(address.visible,[0.,0.,1120./5.,720./5.]),
        "at least part of the real address is within the physical window");
}

#[test]
fn job248_e_long_session_retains_real_browser_header_buttons(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let rt=extreme_window("long-browser",3.,(1120.,720.));
    let head=item(&rt,"browser-head");
    let partition=item(&rt,"browser-partition");
    assert!(partition.rect[2]>1.0&&encloses(head.rect,partition.rect));
    for key in ["browser-new-tab","browser-hide"]{
        let button=item(&rt,key);
        assert!(encloses(head.rect,button.rect)&&picked(&rt,&button)&&
            !intersects(partition.visible,button.visible),
            "a long session's name pushed {key} outside the real header: {:?}",button.rect);
    }
}

#[test]
fn job248_e_empty_placeholder_scrolls_in_its_own_browser_viewport(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let mut rt=extreme_window("empty",3.,(1920.,1080.));
    let port=item(&rt,"browser-viewport");
    let before=item(&rt,"browser-empty-apart");
    assert!(picked(&rt,&item(&rt,"browser-hide")));
    let [x,y,w,h]=port.visible;
    assert!(w>1.0&&h>1.0);
    rt.wheel(x+w/2.,y+h/2.,-100_000.);
    land(&mut rt);
    let after=item(&rt,"browser-empty-apart");
    let port=item(&rt,"browser-viewport");
    assert!(after.rect[1]<before.rect[1]-1.0&&after.scrolled[1]>before.scrolled[1],
        "scroll must move the actual blank-page explanation, not the chrome");
    assert!(after.visible[3]>before.visible[3]+1.0&&encloses(port.rect,after.visible),
        "more of the real explanation is visible inside its own clip");
    assert!(picked(&rt,&item(&rt,"browser-hide")),"placeholder cannot cover the close control");
}
