//! Whole-window zoom and the physical Mac overlay of its actual drawn titlebar.
use super::*;
use rune::{Env,Runtime};

#[inline(never)]
fn window(liquid:bool,dark:bool)->Box<Runtime<State>>{
    let mut s=State::default();
    crate::team_scene(&mut s);
    s.mac_glass=true;
    s.appearance=Some(dark);
    s.layout_pref="auto".into();
    s.settings_panel.liquid_offered=true;
    s.settings_panel.look=if liquid {LookChoice::Liquid}else{LookChoice::Standard};
    s.demo=true;
    s.browser.initialized=true;
    // Exercise the real titlebar with more than a short "Locust" title.
    s.home.folder_path=Some("example-project-with-a-very-long-workspace-name-for-a-narrow-titlebar".into());
    crate::pages::show(&mut s,crate::pages::Page::Home);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1120.,720.),Env::new(dark,1.),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.on_key=Some(crate::on_key);
    rt.set_system_reduced_motion(true);
    rt.set_full_keyboard_access(true);
    rt
}
fn land(rt:&mut Runtime<State>){for _ in 0..12{rt.frame(0.04);}}
fn near(a:f32,b:f32)->bool{(a-b).abs()<0.1}
fn intersects(a:[f32;4],b:[f32;4])->bool{
    a[0]<b[0]+b[2]-0.1 && a[0]+a[2]>b[0]+0.1
        && a[1]<b[1]+b[3]-0.1 && a[1]+a[3]>b[1]+0.1
}

#[test]
fn job248_c_native_buttons_stay_on_actual_titlebar_at_every_zoom(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    for liquid in [false,true] {
      for dark in [false,true] {
        let mut rt=window(liquid,dark);
        let mut factors:Vec<f32>=(-15..=18).map(|half|1.2_f32.powf(half as f32*0.5))
            .filter(|z|*z>0.25&&*z<5.0).collect();
        factors.extend([0.25,5.0,1.0]); // both real clamp endpoints and reset
        for zoom in factors {
            rt.set_view_zoom(zoom);
            land(&mut rt);
            let bar=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("titlebar")).unwrap();
            let rect=rt.logical_to_window(bar.rect);
            let base=if liquid {50.0}else{38.0};
            // In Liquid glass the first light stays 12 points inside the panel, whose own 8-point inset grows with the view.
            let origin=if liquid {(12.0+8.0*zoom.max(1.0),18.0)}else{(14.0,13.0)};
            assert!(near(rect[3],base*zoom.max(1.0)),"drawn bar has wrong physical height: {liquid} {zoom} {rect:?}");
            // Same Runtime receipt consumed by --chrome for each captured frame.
            let lights=rt.traffic_light_rects(crate::WINDOW_CHROME,Some(standard_titlebar())).unwrap();
            for (i, light) in lights.iter().enumerate() {
                assert!(near(light[0],origin.0+i as f32*23.0));
                assert!(near(light[1],origin.1+(rect[3]-base)*0.5),"light outside approved centre at {zoom}: {light:?} vs {rect:?}");
                assert_eq!((light[2],light[3]),(14.0,14.0));
                assert!(light[1]>=rect[1]&&light[1]+light[3]<=rect[1]+rect[3],"native button outside actual titlebar");
                if zoom==1.0 {assert_eq!(light[1],origin.1);assert_eq!(light[0],if liquid {20.0}else{14.0}+i as f32*23.0);}
            }
            // Check actual clipped bounds of visible content, not the old
            // unscaled static chrome inset or a guessed sidebar width.
            let zone=[lights[0][0]-4.0,lights[0][1]-4.0,lights[2][0]+14.0-lights[0][0]+8.0,22.0];
            let elements=rt.elements();
            for e in elements.iter().filter(|e|!e.exiting&&!e.inert&&e.opacity>0.01&&
                (e.text.is_some()||matches!(e.role,"icon"|"button"|"textbox"))&&e.visible[2]>0.5&&e.visible[3]>0.5) {
                let actual=rt.logical_to_window(e.visible);
                assert!(!intersects(zone,actual),"content {} under native buttons at {liquid} {zoom}: {actual:?}",e.key.as_deref().unwrap_or(&e.path));
            }
        }
      }
    }
}

#[test]
fn job248_c_measured_native_inset_wins_over_projected_button_metrics(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let mut rt=window(false,true);
    rt.set_view_zoom(5.0);
    // This is the native shell's actual trailing edge, not a guessed
    // headless pitch. The large stand-in makes a forgotten receipt visible.
    rt.set_titlebar_inset(180.0);
    land(&mut rt);
    let all=rt.elements();
    let bar=all.iter().position(|e|!e.exiting&&e.key.as_deref()==Some("titlebar")).unwrap();
    let left=all.iter().find(|e|!e.exiting&&e.parent==Some(bar)).expect("drawn empty leading seat");
    let actual=rt.logical_to_window(left.rect);
    assert!(actual[0]+actual[2]>=184.0-0.1,"drawn leading clearance did not reserve the measured native edge: {actual:?}");
    let measured_zone=[0.0,0.0,184.0,rt.logical_to_window(all[bar].rect)[3]];
    for e in all.iter().filter(|e|!e.exiting&&!e.inert&&e.path.starts_with(&all[bar].path)&&
        (e.text.is_some()||matches!(e.role,"icon"|"button"|"textbox"))&&e.visible[2]>0.5&&e.visible[3]>0.5) {
        let actual=rt.logical_to_window(e.visible);
        assert!(!intersects(measured_zone,actual),"drawn control crosses the actual native clearance: {}",e.path);
    }
}

#[test]
fn job248_c_zoomed_header_controls_never_paint_outside_their_own_lane(){
    let _families=rune::text::with_families("Figtree","Geist Mono");
    let mut rt=window(false,true);
    let mut saw_overflow=false;
    for zoom in [1.728,2.0736,2.48832,2.985984,3.5831808,4.299817,5.0] {
        rt.set_view_zoom(zoom);
        land(&mut rt);
        let all=rt.elements();
        let bar=all.iter().position(|e|!e.exiting&&e.key.as_deref()==Some("titlebar")).unwrap();
        let children:Vec<_>=all.iter().filter(|e|!e.exiting&&e.parent==Some(bar)).collect();
        let lane=children.last().expect("actual right controls lane");
        assert!(children.len()==3,"the existing three titlebar seats");
        let contents=all.iter().filter(|e|!e.exiting&&!e.inert&&e.opacity>0.01&&
            e.path.starts_with(&(lane.path.clone()+"/"))&&matches!(e.role,"button"|"icon"|"textbox")).collect::<Vec<_>>();
        assert!(contents.iter().any(|e|e.key.as_deref()==Some("browser-toggle")),"the real Browser button belongs to this lane");
        let within=|a:[f32;4],b:[f32;4]| b[0]>=a[0]-0.6&&b[1]>=a[1]-0.6&&
            b[0]+b[2]<=a[0]+a[2]+0.6&&b[1]+b[3]<=a[1]+a[3]+0.6;
        for e in contents {
            if !within(lane.rect,e.rect){saw_overflow=true;}
            if e.visible[2]>0.5&&e.visible[3]>0.5 {
                assert!(within(lane.visible,e.visible),
                    "visible {} leaves its actual right lane at {zoom}: {:?} vs {:?}",
                    e.key.as_deref().unwrap_or(&e.path),e.visible,lane.visible);
            }
        }
    }
    // If the whole row fit at every level this would be a vacuous test of
    // clipping. There must be genuine authored overflow in this fixture.
    assert!(saw_overflow,"long workspace fixture did not exercise right-lane overflow");
}
