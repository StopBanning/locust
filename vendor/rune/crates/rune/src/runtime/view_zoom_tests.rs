//! Whole-view zoom: actual logical layout and effective backing raster, not a second image.
use super::*;
use crate::{Color, Key, ScrollSpec, TextEdit, TextStyle, col, el, text, text_input};

fn plain(_: &(), _: &mut Cx<()>) -> El {
    col().key("whole").w_full().h_full().padding(8.0)
        .child(el().key("box").w_full().h(30.0).fill(Color::WHITE))
        .child(text("A readable reply").key("words"))
}
fn rect<S:'static>(rt:&Runtime<S>, key:&str)->[f32;4] {
    rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap().rect
}
fn instance_bytes<S:'static>(rt:&Runtime<S>)->Vec<u8>{
    bytemuck::cast_slice::<_,u8>(&rt.instances).to_vec()
}

#[test]
fn job245_zoom_reflows_the_view_and_rasterizes_at_effective_dpi() {
    let mut a=Runtime::new((),plain,(360.,210.),Env::new(true,2.));
    a.set_view_zoom(1.5);
    a.frame(0.);
    assert_eq!(a.window_viewport(),(360.,210.));
    assert_eq!(a.viewport,(240.,140.));
    assert_eq!(a.env.scale,3.);
    assert_eq!(a.device_scale(),2.);
    let physical=a.logical_to_window(rect(&a,"box"));
    assert_eq!(physical,[12.,12.,336.,45.]);
    // Cold reference: the exact layout and glyph raster Rune produces at this resolution.
    let mut reference=Runtime::new((),plain,(240.,140.),Env::new(true,3.));
    reference.frame(0.);
    assert_eq!(instance_bytes(&a),instance_bytes(&reference));
    assert!(a.instances.iter().any(|i|i.params[1]==crate::render::KIND_GLYPH));
    a.set_viewport((480.,240.),1.);
    a.frame(0.);
    assert_eq!(a.view_zoom(),1.5);
    assert_eq!(a.viewport,(320.,160.));
    assert_eq!(a.env.scale,1.5);
    assert_eq!(a.device_scale(),1.);
    a.set_view_zoom(1.);
    a.frame(0.);
    assert_eq!(a.viewport,(480.,240.));
    assert_eq!(a.env.scale,1.);
}

#[test]
fn job245_a_hundred_percent_is_the_exact_old_tree_and_paint_no_extra_commit() {
    let mut a=Runtime::new((),plain,(360.,210.),Env::new(true,2.));
    a.frame(0.);
    let before=instance_bytes(&a);
    let geometry=a.elements().iter().map(|e|(e.path.clone(),e.rect)).collect::<Vec<_>>();
    let commits=a.stats.commits;
    a.set_view_zoom(1.);
    a.set_view_zoom(f32::NAN);
    a.set_view_zoom(0.);
    a.set_view_zoom(f32::INFINITY);
    a.frame(0.);
    assert_eq!(a.stats.commits,commits);
    assert_eq!(before,instance_bytes(&a));
    assert_eq!(geometry,a.elements().iter().map(|e|(e.path.clone(),e.rect)).collect::<Vec<_>>());
}

#[derive(Default)]
struct State { edit:TextEdit, presses:usize, drag:Vec<(Phase,f32,bool)>, screen:Option<[f32;4]> }
fn view(s:&State,_:&mut Cx<State>)->El {
    let rows=(0..30).fold(col().w_full(),|c,i|c.child(el().key(format!("row{i}")).w_full().h(36.).fill(Color::WHITE)));
    col().key("main").w_full().h_full().padding(10.).gap(8.)
        .child(el().key("button").size(80.,30.).fill(Color::WHITE)
            .on_press_tx(|s:&mut State,tx|{s.presses+=1;tx.set_view_zoom(tx.view_zoom()*1.5);})
            .on_screen_layout(|s:&mut State,r|s.screen=Some(r)))
        .child(text_input(&s.edit,TextStyle::new(14.,400.)).key("field").size(140.,30.).on_edit(|s:&mut State|&mut s.edit))
        .child(el().key("drag").size(100.,30.).fill(Color::WHITE)
            .on_drag(|s:&mut State,d,_|s.drag.push((d.phase,d.dx,d.cancelled()))))
        .child(col().key("scroll").size(160.,90.).scroll(ScrollSpec{stick_bottom:false}).child(rows))
}
fn pixel_click(rt:&mut Runtime<State>, x:f32,y:f32) {
    let (x,y)=rt.pixel_to_logical((x,y));
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.);
}
fn physical_center(rt:&Runtime<State>,key:&str)->(f32,f32){
    let (x,y)=rt.find(key).unwrap();(x*rt.env.scale,y*rt.env.scale)
}

#[test]
fn job245_real_zoom_press_focus_caret_selection_and_native_geometry_agree() {
    let mut rt=Runtime::new(State::default(),view,(500.,400.),Env::new(true,2.));
    rt.set_window_origin((70.,80.));
    rt.frame(0.);
    rt.frame(0.);
    let (x,y)=physical_center(&rt,"button");
    pixel_click(&mut rt,x,y);
    assert_eq!(rt.state.presses,1);
    assert_eq!(rt.view_zoom(),1.5);
    rt.frame(0.);
    assert_eq!(rt.state.screen,Some([85.,95.,120.,45.]));
    let (x,y)=physical_center(&rt,"field");
    pixel_click(&mut rt,x,y);
    rt.key(Key::Text("hello".into()).into());rt.frame(0.);
    assert_eq!(rt.state.edit.text,"hello");
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("field")&&e.focused));
    rt.key(Key::Command('a').into());rt.frame(0.);
    assert_eq!(rt.state.edit.selected(),"hello");
    rt.update(|_,tx|tx.set_view_zoom(0.75));rt.frame(0.);
    assert_eq!(rt.state.edit.selected(),"hello");
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("field")&&e.focused));
    rt.key(Key::Text("replacement".into()).into());rt.frame(0.);
    assert_eq!(rt.state.edit.text,"replacement");
}

#[test]
fn job245_drag_and_precise_wheel_follow_the_zoom_and_old_capture_is_cancelled() {
    let mut rt=Runtime::new(State::default(),view,(500.,400.),Env::new(true,2.));
    rt.set_view_zoom(1.5);rt.frame(0.);
    let (px,py)=physical_center(&rt,"drag");
    let (x,y)=rt.pixel_to_logical((px,py));rt.pointer_down(x,y);
    let (x,y)=rt.pixel_to_logical((px+30.,py));rt.pointer_move(x,y);
    rt.frame(0.);
    assert!(rt.state.drag.iter().any(|(_,dx,_)| (*dx-10.).abs()<0.01));
    rt.set_view_zoom(0.75);rt.frame(0.);
    assert!(rt.state.drag.iter().any(|(phase,_,cancelled)| *phase==Phase::Up && *cancelled));
    let (x,y)=rt.pixel_to_logical((px+30.,py));rt.pointer_up(x,y);rt.frame(0.);
    assert_eq!(rt.state.drag.iter().filter(|(phase,_,_)|*phase==Phase::Up).count(),1);
    let (x,y)=rt.find("scroll").unwrap();
    let before=rect(&rt,"row2")[1];
    let (_,dy)=crate::runtime::wheel_delta(winit::event::MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.,-60.)),rt.env.scale,false);
    assert_eq!(dy,-40.);
    rt.wheel(x,y,dy);
    for _ in 0..30 { rt.frame(1./60.); }
    let after=rect(&rt,"row2")[1];
    assert!((after-before).abs()>5.,"a real scroll changes the drawn rows");
}

#[test]
fn job245_two_queued_zoom_keys_use_the_current_window_local_factor() {
    let mut rt=Runtime::new((),plain,(360.,210.),Env::new(true,2.));
    let other=Runtime::new((),plain,(360.,210.),Env::new(true,2.));
    rt.on_key=Some(|_,ev,tx|if ev.key==Key::Command('+') {tx.set_view_zoom(tx.view_zoom()*1.2);true}else{false});
    rt.frame(0.);
    rt.key(Key::Command('+').into());
    rt.key(Key::Command('+').into());
    rt.frame(0.);
    assert!((rt.view_zoom()-1.44).abs()<0.00001);
    assert_eq!(other.view_zoom(),1.);
}

#[test]
fn job245_modal_and_a11y_follow_the_zoomed_view_without_reaching_underneath() {
    fn modal(_: &usize,_:&mut Cx<usize>)->El{
        el().w_full().h_full()
            .child(el().key("behind").size(80.,40.).pin(Some(20.),Some(20.),None,None)
                .label("Behind").role("button").on_press(|s:&mut usize|*s+=100))
            .child(col().key("dialog").size(140.,90.).pin(Some(90.),Some(70.),None,None)
                .modal(false, |_:&mut usize|{}).fill(Color::WHITE)
                .child(el().key("inside").size(60.,30.).label("Inside").role("button")
                    .on_press(|s:&mut usize|*s+=1)))
    }
    let mut rt=Runtime::new(0usize,modal,(500.,400.),Env::new(true,2.));
    rt.set_view_zoom(1.5);rt.frame(0.);
    let [x,y,w,h]=rt.logical_to_window(rect(&rt,"dialog"));
    assert_eq!([x,y,w,h],[135.,105.,210.,135.]);
    for key in ["behind","inside"] {
        let [x,y,w,h]=rt.logical_to_window(rect(&rt,key));
        let (x,y)=rt.window_to_logical((x+w/2.,y+h/2.));
        rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.);
    }
    assert_eq!(rt.state,1);
    let tree=rt.accessibility_tree();
    let root=tree.tree.as_ref().unwrap().root;
    let root=tree.nodes.iter().find(|(id,_)|*id==root).unwrap();
    assert_eq!(root.1.transform().unwrap().as_coeffs(),accesskit::Affine::scale(3.).as_coeffs());
    assert!(tree.nodes.iter().any(|(_,n)|n.label()==Some("Inside")));
    assert!(!tree.nodes.iter().any(|(_,n)|n.label()==Some("Behind")));
}


#[test]
fn job245_zoom_invalidates_memos_even_when_backing_and_viewport_end_up_the_same() {
    fn view(_: &(),cx:&mut Cx<()>) -> El {
        let zoom=cx.view_zoom();
        crate::memo("zoom",0,||text(format!("Zoom {zoom}")).key("zoomed"))
    }
    let mut rt=Runtime::new((),view,(240.,140.),Env::new(true,3.));
    rt.frame(0.);
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Zoom 1")));
    rt.set_view_zoom(1.5);
    // Zoom and the display change before the next frame. The effective DPI and layout
    // extent are *identical* to those of the previous frame, so scale alone can't tell.
    rt.set_viewport((360.,210.),2.);
    rt.frame(0.);
    assert_eq!(rt.env.scale,3.);assert_eq!(rt.viewport,(240.,140.));
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Zoom 1.5")));
}

#[test]
fn job245_caption_buttons_keep_their_native_window_points_and_zoomed_body_reflows() {
    let mut rt=Runtime::new((),plain,(500.,400.),Env::new(true,2.));
    rt.set_caption(Some(crate::titlebar::Caption::new(40.)));
    rt.frame(0.);
    let old=rt.logical_to_window(rect(&rt,"rune-caption-close"));
    rt.set_view_zoom(1.5);rt.frame(0.);
    let new=rt.logical_to_window(rect(&rt,"rune-caption-close"));
    for (a,b) in old.into_iter().zip(new){assert!((a-b).abs()<0.51,"caption keeps its native window size");}
    assert_eq!(rt.window_viewport(),(500.,400.));
}


#[test]
fn job245_touch_end_after_zoom_cannot_click_the_new_layout() {
    let mut rt=Runtime::new(State::default(),view,(500.,400.),Env::new(true,2.));
    rt.frame(0.);
    let (x,y)=rt.find("button").unwrap();
    rt.touch(1,crate::TouchPhase::Started,x,y,0.);
    assert!(rt.touching());
    rt.set_view_zoom(1.5);rt.frame(0.);
    assert!(rt.touching(),"suppress promoted mouse events until the old finger lifts");
    let (x,y)=rt.find("button").unwrap();
    rt.touch(1,crate::TouchPhase::Moved,x+20.,y,0.02);
    rt.touch(1,crate::TouchPhase::Ended,x+20.,y,0.03);
    rt.frame(0.);
    assert!(!rt.touching());
    assert_eq!(rt.state.presses,0);
    rt.touch(2,crate::TouchPhase::Started,x,y,0.04);
    rt.touch(2,crate::TouchPhase::Ended,x,y,0.05);rt.frame(0.);
    assert_eq!(rt.state.presses,1,"a new touch can be admitted");
}

#[test]
fn job245_old_pan_cannot_scroll_the_newly_zoomed_view_but_next_finger_can() {
    fn list(_: &(),_: &mut Cx<()>) -> El {
        col().key("list").size(200.,200.).scroll(ScrollSpec{stick_bottom:false})
            .children((0..24).map(|i|el().key(format!("item{i}")).w_full().h(40.).fill(Color::WHITE)))
    }
    let mut rt=Runtime::new((),list,(500.,400.),Env::new(true,2.));
    rt.frame(0.);
    // A physical touch pan starts and moves the actual rows while the old zoom holds.
    let initial=rect(&rt,"item5")[1];
    let (x,y)=rt.window_to_logical((100.,145.));
    rt.touch(1,crate::TouchPhase::Started,x,y,0.);
    let (x,y)=rt.window_to_logical((100.,105.));
    rt.touch(1,crate::TouchPhase::Moved,x,y,0.04);
    rt.frame(0.);
    let panned=rect(&rt,"item5")[1];
    assert!((initial-panned-40.).abs()<1.,"first finger really panned the list");
    rt.set_view_zoom(1.5);rt.frame(0.);
    let held=rect(&rt,"item5")[1];
    // Same finger moves farther in real window space after the scale changed. No
    // second pan, and in particular no fling after the old finger lifts.
    let (x,y)=rt.window_to_logical((100.,45.));
    rt.touch(1,crate::TouchPhase::Moved,x,y,0.08);rt.frame(0.);
    assert!((rect(&rt,"item5")[1]-held).abs()<0.1,"the old pan cannot move the new layout");
    rt.touch(1,crate::TouchPhase::Ended,x,y,0.09);
    for _ in 0..12 {rt.frame(1./60.);}
    assert!((rect(&rt,"item5")[1]-held).abs()<0.1,"no fling from the cancelled finger");
    // A genuinely new touch on the same list is usable immediately.
    let (x,y)=rt.window_to_logical((120.,180.));
    rt.touch(2,crate::TouchPhase::Started,x,y,0.3);
    let (x,y)=rt.window_to_logical((120.,127.5));
    rt.touch(2,crate::TouchPhase::Moved,x,y,0.34);
    rt.frame(0.);
    assert!((held-rect(&rt,"item5")[1]-35.).abs()<1.,"a fresh finger pans at the new zoom");
    rt.touch(2,crate::TouchPhase::Ended,x,y,0.5);rt.frame(0.);
}
