//! THE BODY IS SAMPLED ONLY WHERE IT LANDS: the warp skips the empty ground of its overscanned square, and draws every
//! pose exactly as sampling the whole square does (the buddy's ghost moves its big lit body at 30 steps a second).

use super::*;
use crate::look::bot_stage::BotSnapshot;
use locust_core::bot_rig::{rest_pose, BotAvatarPose, BotAvatarState};

fn snap_at(yaw: f64, pitch: f64, roll: f64, x: f64, y: f64, sx: f64, sy: f64, hop: bool) -> BotSnapshot {
    let mut snap = still_snapshot(true, true);
    snap.pose = BotAvatarPose { yaw, pitch, roll, x, y, sx, sy, ..rest_pose(BotAvatarState::Default) };
    snap.hop = hop;
    snap
}

#[test]
fn every_pose_is_drawn_exactly_as_the_whole_square_draws_it() {
    let poses = [
        snap_at(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, false),
        snap_at(0.35, -0.12, 0.08, 3.0, -6.0, 1.0, 1.0, false),
        snap_at(-0.4, 0.2, -0.15, -4.0, 2.0, 1.12, 0.86, false),
        snap_at(0.1, 0.05, 0.3, 8.0, -12.0, 0.9, 1.1, true),
        snap_at(0.6, 0.3, 0.0, 0.0, 0.0, 1.0, 1.0, false),
    ];
    for (i, snap) in poses.iter().enumerate() {
        for size in [56.0, 96.0] {
            let spec = BotDrawSpec { shape: "ghost", face: BotFace::Eyes, hue: "pearl", size, light_theme: false, presence: None, ring: false, snap };
            let lit = lit_body_for(&spec, BODY_SCALE);
            let vt = view_of(&spec);
            let count = |only: bool| {
                SAMPLES.with(|n| n.set(0));
                let frame = warp_body_within(&lit, &vt, BODY_SCALE, true, only);
                (frame, SAMPLES.with(std::cell::Cell::get))
            };
            let (boxed, boxed_samples) = count(true);
            let (whole, whole_samples) = count(false);
            assert!(boxed_samples * 2 < whole_samples, "pose {i} at {size}: {boxed_samples} of {whole_samples} samples");
            assert_eq!(boxed.side, whole.side);
            let drawn = whole.rgba.chunks(4).filter(|px| px[3] > 0).count();
            assert!(drawn > 1000, "pose {i} at {size}: the body is drawn ({drawn} px)");
            let differ = boxed.rgba.chunks(4).zip(whole.rgba.chunks(4)).filter(|(a, b)| a != b).count();
            assert_eq!(differ, 0, "pose {i} at {size}: {differ} pixels differ from the whole square's");
        }
    }
}

#[test]
fn the_turn_worked_out_once_lands_every_pixel_where_the_per_pixel_turn_did() {
    for snap in [
        snap_at(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, false),
        snap_at(0.35, -0.12, 0.08, 3.0, -6.0, 1.0, 1.0, true),
        snap_at(-1.3, 1.1, -0.9, -4.0, 2.0, 1.12, 0.86, false),
    ] {
        let spec = BotDrawSpec { shape: "ghost", face: BotFace::Eyes, hue: "pearl", size: 96.0, light_theme: false, presence: None, ring: false, snap: &snap };
        let vt = view_of(&spec);
        let um = vt.unmapper();
        for (nx, ny, z) in [(0.0, 0.0, 0.0), (50.0, 50.0, -2.1), (-20.0, 120.0, -4.2), (77.7, 13.3, 0.0)] {
            let (a, b) = (vt.unmap(nx, ny, z), um.at(nx, ny, z));
            assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{a:?} vs {b:?} at {nx},{ny},{z}");
        }
    }
}

// The frozen reference is specifically the pre-243 covered warp, not only
// the (slower) full-square route. A byte difference names the actual body.
fn same_as_old(lit:&LitBody,vt:&ViewTransform,scale:f32,sides:bool,what:&str) {
    let before=warp_body_referee(lit,vt,scale,sides,true);
    let after=warp_body_within(lit,vt,scale,sides,true);
    assert_eq!(before.side,after.side,"{what}: dimensions");
    if before.rgba!=after.rgba{
        let different=before.rgba.chunks_exact(4).zip(after.rgba.chunks_exact(4)).filter(|(a,b)|a!=b).count();
        let max=before.rgba.iter().zip(&after.rgba).map(|(a,b)|a.abs_diff(*b)).max().unwrap_or(0);
        panic!("{what}: {different} pixels differ, largest channel difference {max}");
    }
}
fn signed_poses(plush:bool)->Vec<BotSnapshot>{
    let mut poses=vec![
        snap_at(0.,0.,0.,0.,0.,1.,1.,false),
        // Just below and above the side-depth threshold, with both signs.
        snap_at(0.0118,0.,0.,0.,0.,1.,1.,false),
        snap_at(-0.0121,0.,0.,0.,0.,1.,1.,false),
        snap_at(0.35,-0.12,0.08,3.,-6.,1.,1.,false),
        snap_at(-0.4,0.2,-0.15,-4.,2.,1.12,0.86,false),
        snap_at(0.1,0.05,0.3,8.,-12.,0.9,1.1,true),
        snap_at(-1.3,1.1,-0.9,-4.,2.,1.12,0.86,false),
    ];
    for (i,snap) in poses.iter_mut().enumerate(){
        snap.plush=plush;
        snap.pose.breath=if i%2==0 {0.7}else{-0.35};
    }
    poses
}
fn real_material_matrix(sizes:&[f32],extended:bool){
    use locust_core::bot_spec::HUES;
    for (shape_index,shape) in BOT_SHAPES.iter().copied().enumerate(){
        for plush in [false,true]{
            let poses=signed_poses(plush);
            for light_theme in [false,true]{
                let hue=HUES[(shape_index+usize::from(light_theme)*3)%HUES.len()];
                for &size in sizes{
                    // The actual material is lit once per material and size,
                    // then both warp functions read precisely the same front.
                    let start=BotDrawSpec{shape,face:BotFace::Eyes,hue,size,light_theme,presence:None,ring:false,snap:&poses[0]};
                    let lit=lit_body_for(&start,BODY_SCALE);
                    for (i,snap) in poses.iter().enumerate(){
                        // Test all signed/threshold cases at the small and
                        // supersampling boundary sizes. On other sizes keep
                        // rest, both signed transforms and hop; enough to
                        // compare every material/size without re-lighting
                        // the same front in each pose.
                        if extended && !matches!(size,20.0|34.0|40.0) && ![0,3,4,5].contains(&i){continue;}
                        let spec=BotDrawSpec{snap,..start.clone()};
                        let vt=view_of(&spec);
                        let what=format!("shape={shape} finish={plush} theme={light_theme} size={size} pose={i}");
                        same_as_old(&lit,&vt,BODY_SCALE,true,&what);
                        if i==3 {
                            same_as_old(&lit,&vt,BODY_SCALE,false,&format!("{what}, front only"));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn job243_real_materials_keep_every_byte_at_signed_poses_and_size_boundaries(){
    // All 23 shapes × both finishes/themes, including actual small
    // supersampling, the supersampling boundary and plush-pile boundary.
    real_material_matrix(&[20.,34.,40.],false);
}

#[test]
#[ignore = "release-only exhaustive material/size sweep; use --ignored"]
fn job243_all_supported_materials_and_draw_sizes_match_the_frozen_warp(){
    // Distinct fixed application sizes (bot_spec::bot_size), the 32→33
    // supersampling and 39→40 short-pile boundaries, and large faces/cover.
    real_material_matrix(&[16.,18.,20.,22.,26.,28.,30.,32.,33.,34.,39.,40.,44.,56.,64.,96.,128.,160.],true);
}

#[test]
fn job243_alpha_taps_keep_the_original_float_bits_at_all_four_edges(){
    // A lit image whose nonzero alpha reaches every edge, unlike most
    // padded body materials. The real warp's coarse and side path calls
    // this sampler: compare its result exactly, including out-of-bounds
    // taps, integer centres and fractional footprints.
    let lit=LitBody{side:3,rgba:(0..9).flat_map(|i|[13+i*23,79,201,(23+i*27).min(255)]).collect(),
        edge:[13.,79.,201.],clear:Default::default()};
    let sampler=LitSampler::new(&lit);
    let unit=lit.unit();
    for i in -8..24{
        for j in -8..24{
            let x=(f64::from(i)/4.+0.5)*unit-bot_material::MARGIN-bot_material::FUR_PAD;
            let y=(f64::from(j)/4.+0.5)*unit-bot_material::MARGIN-bot_material::FUR_PAD;
            let old=sampler.at(x,y)[3];
            assert_eq!(sampler.alpha_at(x,y).to_bits(),old.to_bits(),"tap ({i},{j})");
        }
    }
}

#[test]
fn job243_the_actual_draw_uses_alpha_only_for_its_coarse_and_side_work(){
    let snap=snap_at(0.35,-0.12,0.08,3.,-6.,1.,1.,false);
    let spec=BotDrawSpec{shape:"ghost",face:BotFace::Eyes,hue:"pearl",size:56.,light_theme:false,presence:None,ring:false,snap:&snap};
    let lit=lit_body_for(&spec,BODY_SCALE);
    ALPHA_SAMPLES.with(|n|n.set(0));
    SAMPLES.with(|n|n.set(0));
    let drawn=draw_bot_body(&spec,BODY_SCALE);
    let alpha=ALPHA_SAMPLES.with(std::cell::Cell::get);
    let all=SAMPLES.with(std::cell::Cell::get);
    assert!(alpha>0&&all>alpha,"real draw has a colour-free visibility/side path: {alpha}/{all}");
    let old=warp_body_referee(&lit,&view_of(&spec),BODY_SCALE,true,true);
    assert_eq!(drawn,old,"the same actual picture");
}

/// Real lit materials, same exact input frames read by both routines. This
/// prints timings rather than setting a wall-clock threshold on CI.
#[test]
#[ignore = "release warp timing; --ignored --nocapture"]
fn job243_actual_lit_warp_medians(){
    assert!(!cfg!(debug_assertions),"run in release");
    use std::{hint::black_box,time::Instant};
    for (shape,hue,plush) in [("ghost","pearl",true),("droid","indigo",false),("circle","teal",false)]{
        for size in [16.,34.,56.,96.,160.]{
            let poses=signed_poses(plush);
            let start=BotDrawSpec{shape,face:BotFace::Eyes,hue,size,light_theme:false,presence:None,ring:false,snap:&poses[0]};
            let lit=lit_body_for(&start,BODY_SCALE);
            let _=lit.clear_reach();
            let views:Vec<_>=(0..32).map(|i|{
                let t=i as f64;
                let mut snap=poses[i%poses.len()].clone();
                snap.pose.x+=(t*0.17).sin()*2.;
                snap.pose.yaw+=(t*0.31).sin()*0.12;
                view_of(&BotDrawSpec{snap:&snap,..start.clone()})
            }).collect();
            for (i,v) in views.iter().enumerate(){same_as_old(&lit,v,BODY_SCALE,true,&format!("bench {shape} {size} pose {i}"));}
            let mut before=Vec::new();let mut after=Vec::new();
            for round in 0..3{
                for (i,v) in views.iter().enumerate(){
                    let run=|old:bool|{
                        let at=Instant::now();
                        let frame=if old{warp_body_referee(black_box(&lit),black_box(v),BODY_SCALE,true,true)}
                            else{warp_body_within(black_box(&lit),black_box(v),BODY_SCALE,true,true)};
                        black_box(frame);at.elapsed().as_secs_f64()*1000.
                    };
                    if (i+round)%2==0{before.push(run(true));after.push(run(false));}
                    else{after.push(run(false));before.push(run(true));}
                }
            }
            let med=|mut a:Vec<f64>|{a.sort_by(f64::total_cmp);(a[a.len()/2]+a[(a.len()-1)/2])*0.5};
            let a=med(before);let b=med(after);
            println!("JOB243_REAL_WARP shape={shape} plush={plush} logical_size={size} draw_size={} samples=96 before_wall_ms={a:.6} after_wall_ms={b:.6}",draw_size_for(size));
        }
    }
}
