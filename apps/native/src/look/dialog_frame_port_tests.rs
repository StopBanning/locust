use super::*;
#[derive(Default)]
struct Probe(bool);

fn draw(s: &Probe, _: &mut rune::Cx<Probe>) -> El {
    let l=Look::new(true);
    row().w_full().h_full().center().child(dialog(&l,"A dialog",Some(text("A subtitle")),
        col().w_full().child(text("Body").key("probe-body")),
        row().w_full().child(text("Foot").key("probe-foot")),
        |close| close.key("probe-close").on_press(|s:&mut Probe|s.0=true))
        .key("probe-dialog").label(if s.0 {"Closed"} else {"A dialog"}))
}

fn runtime(w:f32) -> rune::Runtime<Probe> {
    let mut rt=rune::Runtime::new(Probe::default(),draw,(w,600.0),rune::Env::new(true,1.0));
    rt.frame(0.0);rt
}

fn info(rt:&rune::Runtime<Probe>,key:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"))
}

#[test]
fn the_shared_dialog_uses_the_electron_card_and_head_metrics() {
    // shell.css:10705–10753, no Electron test for the shared frame's box.
    let rt=runtime(800.0);let dialog=info(&rt,"probe-dialog");
    assert_eq!(dialog.rect[2],560.0);
    assert_eq!(dialog.radius,14.0);
    assert_eq!(dialog.fill,Look::new(true).c("bg-raised-2"));
    assert_eq!(dialog.border,Look::new(true).c("dialog-edge"));
    assert_eq!(info(&rt,"dialog-head").rect[3],56.0);
    assert_eq!(&info(&rt,"probe-close").rect[2..],&[28.0,28.0]);
    assert_eq!(info(&rt,"dialog-title").text_color,Some(Look::new(true).c("text-name")));
    assert_eq!(info(&runtime(320.0),"probe-dialog").rect[2],288.0);
}

#[test]
fn the_body_and_foot_keep_their_electron_padding_and_different_surfaces() {
    // shell.css:10785–10795,11262–11270.
    let rt=runtime(800.0);
    assert_eq!(info(&rt,"probe-body").rect[0]-info(&rt,"dialog-body").rect[0],18.0);
    assert_eq!(info(&rt,"probe-foot").rect[0]-info(&rt,"dialog-foot").rect[0],20.0);
    assert_eq!(info(&rt,"dialog-foot").fill,Look::new(true).c("bg-raised"));
}
#[test]
fn the_frame_close_uses_the_live_callers_handler() {
    let mut rt=runtime(800.0);let (x,y)=rt.find("probe-close").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.0);
    assert!(rt.state.0);
}


#[test]
fn a_constrained_dialog_scrolls_the_body_without_moving_its_footer() {
    // shell.css:10785–10795; only the body's scroll offset changes.
    let mut rt = rune::Runtime::new(Probe::default(), |_,_| {
        let l=Look::new(true);
        let body=col().w_full().children((0..24).map(|i|text(format!("Row {i}")).h(24.0).key(format!("long-row-{i}"))));
        row().w_full().h_full().center().child(dialog(&l,"Long dialog",None,body,
            row().w_full().child(text("Foot").key("probe-foot")),|close|close).max_h(180.0))
    },(700.0,220.0),rune::Env::new(true,1.0));
    rt.frame(0.0);
    let head=info(&rt,"dialog-head").rect;
    let foot=info(&rt,"probe-foot").rect;
    let first=info(&rt,"long-row-0").rect;
    rt.update(|_,tx|tx.scroll_to_instant("dialog-body",0.0,48.0));
    rt.frame(0.0);
    assert_eq!(info(&rt,"dialog-head").rect,head);
    assert_eq!(info(&rt,"probe-foot").rect,foot);
    assert!(info(&rt,"long-row-0").rect[1]<first[1],"only the body scrolls");
}

// Only the parent frame owns its overflow clip (shell.css:10705–10753,
// 11262–11270). A plain footer must not paint across the outer edge.
#[test]
fn job236_dialog_footer_is_square_and_its_real_parent_clips_inside_the_ring() {
    let rt=runtime(800.0);
    let card=info(&rt,"probe-dialog");
    let foot=info(&rt,"dialog-foot");
    let [x,y,w,h]=card.rect;
    let ink=foot.fill;
    let band=rt.instances.iter().find(|i|i.params[1]==rune::render::KIND_RECT
        && [ink.premul(1.0),ink.premul_srgb(1.0)].contains(&i.fill)
        && i.rect.into_iter().zip(foot.rect).all(|(a,b)|(a-b).abs()<=1.0)).expect("painted footer");
    assert_eq!(band.radii,[0.0;4]);
    assert_eq!(band.clip,[x.round()+1.0,y.round()+1.0,(x+w).round()-1.0,(y+h).round()-1.0]);
    assert_eq!(rune::render::unpack_clip_radii(band.fade[3]),[13.0;4]);
    assert!(rt.instances.iter().any(|i|i.params[0]==1.0 && i.radii==[14.0;4]
        && [card.border.premul(1.0),card.border.premul_srgb(1.0)].contains(&i.border)),
        "the parent's own outer border still paints its original radii");
}

// Shape-independent painter-stream witness for the real renderer. Inspect the
// emitted mask, not the authored corner property or the child's layout alone.
// Unequal border widths snap as CSS border-layout does at device scales 1 and 2.
#[test]
fn job236_rounded_layout_border_clips_only_descendants_at_each_device_scale() {
    #[derive(Clone,Copy)]
    struct Scene { mode:u8, raised:bool, isolated:bool }
    fn draw(s:&Scene,_:&mut rune::Cx<Scene>)->El {
        let child=el().key("overflow-child").absolute(-10.0,-10.0).size(100.0,80.0).fill(Color::WHITE);
        let child=if s.raised {child.raise()}else{child};
        let parent=el().key("clip-parent").size(80.0,48.0).absolute(10.0,8.0)
            .corners([12.0,10.0,8.0,6.0]).clip_rounded(2.0)
            .fill(rune::color::hex("#333333").unwrap());
        let edge=rune::color::hex("#ff0000").unwrap();
        let parent=match s.mode {
            1=>parent.border_layout(),
            2=>parent.border(1.0,edge).border_layout(),
            3=>parent.border_sides([0.5,2.2,3.1,1.6],edge).border_layout(),
            4=>parent.border(1.0,edge), // overlay border: no layout room
            _=>parent,
        };
        let parent=if s.isolated {parent.opacity(0.8)}else{parent};
        el().size(120.0,90.0).child(parent.child(child))
    }
    for scale in [1.0,2.0] {
        for (mode,raised,isolated) in [
            (0,false,false),(1,false,false),(2,false,false),(3,false,false),
            (4,false,false),(3,false,true),(3,true,true),
        ] {
            let mut rt=rune::Runtime::new(Scene{mode,raised,isolated},draw,(120.0,90.0),rune::Env::new(true,scale));
            rt.frame(0.0);
            let outer=[10.0*scale,8.0*scale,90.0*scale,56.0*scale];
            let outer_r=[12.0*scale,10.0*scale,8.0*scale,6.0*scale];
            let [top,right,bottom,left]=match (mode,scale==1.0) {
                (2,_)=>[scale;4],
                (3,true)=>[1.0,2.0,3.0,1.0],
                (3,false)=>[1.0,4.0,6.0,3.0],
                _=>[0.0;4],
            };
            let inner=[outer[0]+left,outer[1]+top,outer[2]-right,outer[3]-bottom];
            let inner_r=[outer_r[0]-top.max(left),outer_r[1]-top.max(right),
                outer_r[2]-bottom.max(right),outer_r[3]-bottom.max(left)];
            if raised {
                // Raised children leave the parent's opacity layer but its
                // inner mask must be restored, not the wider outer one.
                assert!(rt.instances.iter().any(|i|i.params[1]==rune::render::KIND_LAYER
                    && i.clip==inner && rune::render::unpack_clip_radii(i.fade[3])==inner_r),
                    "raised: scale {scale}, expected {inner:?} {inner_r:?}");
            } else {
                let child=rt.instances.iter().find(|i|i.params[1]==rune::render::KIND_RECT
                    && i.fill==[1.0;4]).expect("overflowing child actually paints");
                assert_eq!(child.clip,inner,"mode {mode}, scale {scale}, isolated {isolated}");
                assert_eq!(rune::render::unpack_clip_radii(child.fade[3]),inner_r);
            }
            if (2..=4).contains(&mode) {
                let parent=rt.instances.iter().find(|i|i.params[1]==rune::render::KIND_RECT
                    && i.params[0]>0.0 && i.border==[1.0,0.0,0.0,1.0]).expect("outer border paints");
                assert_eq!(parent.radii,outer_r,"the owner's border has not shrunk");
                assert_eq!(parent.rect,[outer[0],outer[1],80.0*scale,48.0*scale]);
                assert!(parent.clip[0]<=outer[0] && parent.clip[1]<=outer[1]
                    && parent.clip[2]>=outer[2] && parent.clip[3]>=outer[3],
                    "the owner's own border is not cut by its descendant clip: {:?}",parent.clip);
                assert!((parent.clip==outer && rune::render::unpack_clip_radii(parent.fade[3])==outer_r)
                    || rt.instances.iter().any(|i|i.params[1]==rune::render::KIND_LAYER
                        && i.clip==outer && rune::render::unpack_clip_radii(i.fade[3])==outer_r),
                    "the owner's outer rounded mask must still be used");
            }
        }
    }
}

#[test]
fn job236_layout_border_cannot_replace_an_ancestor_round_clip_when_its_own_corners_are_clear() {
    // The larger bordered box's outer corners are outside the ancestor's
    // central strip, so the ordinary painter can discard that outer mask.
    // Its inner clip must not discard the ancestor's still-live round corners.
    let mut rt=rune::Runtime::new((),|_,_|el().size(120.0,90.0)
        .child(el().absolute(20.0,15.0).size(60.0,50.0).clip_rounded(15.0)
            .child(el().absolute(-20.0,-10.0).size(100.0,70.0)
                .radius(4.0).clip_rounded(4.0).border(1.0,Color::BLACK).border_layout()
                .child(el().absolute(-5.0,-5.0).size(110.0,80.0).fill(Color::WHITE)))),
        (120.0,90.0),rune::Env::new(true,1.0));
    rt.frame(0.0);
    let (at,_)=rt.instances.iter().enumerate().find(|(_,i)|i.params[1]==rune::render::KIND_RECT
        && i.fill==[1.0;4]).expect("the overflow child actually paints");
    assert!(rt.instances[..at].iter().any(|i|i.params[1]==rune::render::KIND_LAYER
        && i.clip==[20.0,15.0,80.0,65.0] && rune::render::unpack_clip_radii(i.fade[3])==[15.0;4]),
        "the ancestor's original rounded mask still bounds the descendant");
}
