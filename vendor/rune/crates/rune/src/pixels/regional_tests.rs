use super::*;

#[derive(Default)]
struct Mirror {
    // GPU texture lifetime and bytes, independently of the CPU shelf.
    pages: Vec<Option<((u32,u32), Vec<u8>)>>,
    bytes: u64,
    commands: u64,
}

impl Mirror {
    fn upload(&mut self, atlas: &mut ImageAtlas, enabled: bool, lost: bool) {
        if lost { atlas.invalidate(); }
        self.pages.resize_with(atlas.pages.len(), || None);
        for (i, page) in atlas.pages.iter_mut().enumerate() {
            if page.data.is_empty() { self.pages[i] = None; continue; }
            let size = (page.width,page.height);
            if self.pages[i].as_ref().is_none_or(|(s,_)| *s != size) {
                self.pages[i] = Some((size, vec![0;page.data.len()]));
                page.invalidate_upload();
            }
            let Some(plan) = page.take_upload(enabled) else { continue; };
            let rects = match plan {
                ImageUpload::Rows(rect) => vec![rect],
                ImageUpload::Regions(rects) => rects,
            };
            let (_, texture) = self.pages[i].as_mut().unwrap();
            for rect @ [x,y,w,h] in rects {
                self.bytes += upload_bytes(rect);
                self.commands += 1;
                for row in y..y+h {
                    let start = ((row * page.width + x)*4) as usize;
                    let finish = start + (w*4) as usize;
                    texture[start..finish].copy_from_slice(&page.data[start..finish]);
                }
            }
        }
    }
}

fn set(p: &Pixels, w: u32, h: u32, frame: usize) {
    p.set(w,h,(0..w*h).flat_map(|i| [
        (i as usize + frame) as u8, (i/3) as u8, (frame*13+i as usize/5) as u8, (i%223+32) as u8,
    ]).collect());
}

#[test]
fn job244_regional_dirty_mirrors_keep_whole_textures_identical() {
    // Synthetic stress complements the separate actual Locust fixture run. Every frame takes
    // the actual renderer's plan from the atlas that placed the changing pixel handles.
    for case in 0..4 {
        let mut old = ImageAtlas::with_regional(false);
        let mut new = ImageAtlas::with_regional(true);
        let p: Vec<_> = (0..14).map(|_| Pixels::new()).collect();
        let (mut a,mut b) = (Mirror::default(),Mirror::default());
        for frame in 0..220 {
            let mut draws = Vec::new();
            for (i, px) in p.iter().enumerate() {
                if frame == 0 || i <= case + 1 && frame % (i+1) == 0 {
                    set(px, [70,149,33,99][i%4], [77,49,113,41][i%4], frame);
                }
                // A stable neighbour, changed non-zero x/y origins, wide rows and gaps.
                if i < 10 || frame % 17 < 10 { draws.push((i,[100.0;2])); }
            }
            // Exercise standalone growth, removal and texture recreation at the same index.
            if frame % 40 < 15 {
                set(&p[12], 1025 + (frame%2) as u32, 2, frame);
                draws.push((12,[1026.0,2.0]));
            }
            for (i,size) in draws {
                assert_eq!(old.place(&p[i],size),new.place(&p[i],size));
            }
            old.end_frame(); new.end_frame();
            // A lost submission invalidates the *whole* page, regardless of dirty regions.
            let lost = frame == 117;
            if lost {
                for mirror in [&mut a,&mut b] {
                    for (_, data) in mirror.pages.iter_mut().flatten() { data.fill(0xa3); }
                }
            }
            a.upload(&mut old,false,lost); b.upload(&mut new,true,lost);
            assert_eq!(a.pages.len(), b.pages.len());
            for (i,(left,right)) in a.pages.iter().zip(&b.pages).enumerate() {
                assert!(left == right, "case {case}, frame {frame}, entire page {i}");
            }
        }
        assert!(b.bytes < a.bytes, "case {case} saves actual staged payload");
        eprintln!("JOB244_ATLAS_SYNTH case={case} old_bytes={} regional_bytes={} old_commands={} regional_commands={}", a.bytes,b.bytes,a.commands,b.commands);
    }
}

#[test]
fn job244_regional_planner_handles_ties_gaps_overflow_invalidation_and_unknown() {
    let mut page = ImagePage::new(10,10,true);
    page.invalidate_upload();
    assert!(matches!(page.take_upload(true), Some(ImageUpload::Rows([0,0,1024,1024]))));
    let mut check = |rects:&[[u32;4]], expected:Vec<[u32;4]>| {
        for &r in rects { page.record_upload(r); }
        let got = match page.take_upload(true).unwrap() {
            ImageUpload::Rows(r) => vec![r], ImageUpload::Regions(r) => r,
        };
        assert_eq!(got,expected);
        assert!(page.take_upload(true).is_none());
    };
    check(&[[11,5,12,7],[20,5,9,7]], vec![[11,5,18,7]]);
    check(&[[1,12,7,9],[700,90,5,9]], vec![[1,12,7,9],[700,90,5,9]]);
    check(&[[0,0,1024,2]], vec![[0,0,1024,2]]);
    check(&[[7,9,8,9],[7,9,8,9]], vec![[7,9,8,9]]);
    // Equal payload: retain the original one-row command, not the regional road.
    page.record_upload([0,0,1024,3]);
    assert!(matches!(page.take_upload(true), Some(ImageUpload::Rows([0,0,1024,3]))));
    // Repeated same-slot publishes in one frame must not exhaust the bounded receipt.
    for _ in 0..80 { page.record_upload([90,7,8,4]); }
    assert!(matches!(page.take_upload(true), Some(ImageUpload::Regions(rects)) if rects==vec![[90,7,8,4]]));
    // Private proof missing or inconsistent: the public row receipt wins.
    page.dirty = Some((0,99));
    page.record_upload([10,10,10,10]);
    assert!(matches!(page.take_upload(true), Some(ImageUpload::Rows([0,0,1024,99]))));
    page.record_upload([10,4,10,11]);
    page.dirty = Some((0,90));
    assert!(matches!(page.take_upload(true), Some(ImageUpload::Rows([0,0,1024,90]))));
    for x in 0..65 { page.record_upload([x,5,1,4]); }
    page.record_upload([100,2,1,1]);
    assert!(matches!(page.take_upload(true), Some(ImageUpload::Rows([0,2,1024,7]))));
    // A narrow full-height patch cannot certify the entire invalidated texture.
    page.record_upload([10,0,10,1024]);
    page.invalidate_upload();
    page.record_upload([11,6,10,11]);
    assert!(matches!(page.take_upload(true), Some(ImageUpload::Rows([0,0,1024,1024]))));
    page.record_upload([11,6,10,11]);
    assert!(matches!(page.take_upload(false), Some(ImageUpload::Rows([0,6,1024,11]))));
    page.dirty = Some((100,99));
    assert!(page.take_upload(true).is_none());
    let mut off = ImagePage::new(10,10,false);
    off.record_upload([11,6,10,11]);
    assert!(off.regions.is_none(), "the disabled atlas makes no regional receipt");
    assert!(matches!(off.take_upload(false), Some(ImageUpload::Rows([0,6,1024,11]))));
}

#[test]
fn job244_recycled_shelf_and_growing_page_keep_exact_pixels() {
    let mut old=ImageAtlas::with_regional(false);
    let mut new=ImageAtlas::with_regional(true);
    let (mut a,mut b)=(Mirror::default(),Mirror::default());
    let px:Vec<_>=(0..5).map(|_| Pixels::new()).collect();
    for (i,p) in px[..4].iter().enumerate() { set(p,512,512,i); }
    set(&px[4],64,64,88);
    for atlas in [&mut old,&mut new] {
        for p in &px[..4] { atlas.place(p,[512.;2]); }
        atlas.end_frame();
    }
    a.upload(&mut old,false,false); b.upload(&mut new,true,false);
    for atlas in [&mut old,&mut new] { atlas.end_frame(); }
    assert_eq!(old.place(&px[4],[64.;2]),new.place(&px[4],[64.;2]));
    assert_eq!(new.pages.len(),1,"recycle rather than adding a page");
    a.upload(&mut old,false,false); b.upload(&mut new,true,false);
    assert!(a.pages==b.pages);
    set(&px[4],1200,8,89);
    assert_eq!(old.place(&px[4],[1200.,8.]),new.place(&px[4],[1200.,8.]));
    old.end_frame();new.end_frame();
    a.upload(&mut old,false,false); b.upload(&mut new,true,false);
    assert!(a.pages==b.pages);
    assert_eq!(new.pages.len(),2);
}


#[test]
fn job244_a_cpu_frame_discarded_before_presentation_cannot_claim_a_regional_base() {
    let mut old=ImageAtlas::with_regional(false);
    let mut new=ImageAtlas::with_regional(true);
    let (mut a,mut b)=(Mirror::default(),Mirror::default());
    let full=Pixels::new();set(&full,1024,1024,1);
    let moving=Pixels::new();set(&moving,512,512,2);
    let far=Pixels::new();set(&far,1200,1,3);
    let small=Pixels::new();set(&small,32,32,4);
    for atlas in [&mut old,&mut new] {
        atlas.place(&full,[1024.;2]);
        assert_eq!(atlas.place(&moving,[512.;2]).unwrap().page,1);
        atlas.place(&far,[1200.,1.]);
        atlas.end_frame();
    }
    a.upload(&mut old,false,false);b.upload(&mut new,true,false);
    // A first CPU frame copied an update but was never presented.
    set(&moving,512,512,99);
    for atlas in [&mut old,&mut new] {
        atlas.place(&full,[1024.;2]);atlas.place(&moving,[512.;2]);atlas.place(&far,[1200.,1.]);
        atlas.end_frame();
    }
    // The next CPU frame moves the only slot off page 1, so end_frame discards
    // its pending row receipt. CPU bytes still contain that unsent picture.
    set(&moving,1201,2,100);
    for atlas in [&mut old,&mut new] {
        atlas.place(&full,[1024.;2]);atlas.place(&moving,[1201.,2.]);atlas.place(&far,[1200.,1.]);
        atlas.end_frame();
        assert!(atlas.pages[1].dirty.is_none());
        assert_eq!(atlas.place(&small,[32.;2]).unwrap().page,1);
        atlas.end_frame();
    }
    a.upload(&mut old,false,false);b.upload(&mut new,true,false);
    assert!(a.pages==b.pages,"only old full rows are safe without an established CPU/GPU base");
}

#[test]
fn job244_a_recreated_same_size_page_without_a_presentation_has_no_base() {
    let mut old=ImageAtlas::with_regional(false);
    let mut new=ImageAtlas::with_regional(true);
    let (mut a,mut b)=(Mirror::default(),Mirror::default());
    let full=Pixels::new();set(&full,1024,1024,1);
    let gone=Pixels::new();set(&gone,512,512,2);
    let small=Pixels::new();set(&small,32,32,3);
    for atlas in [&mut old,&mut new] {
        atlas.place(&full,[1024.;2]);
        assert_eq!(atlas.place(&gone,[512.;2]).unwrap().page,1);
        atlas.end_frame();
    }
    a.upload(&mut old,false,false);b.upload(&mut new,true,false);
    for atlas in [&mut old,&mut new] {
        // No renderer between these frames. The renderer still holds the same sized
        // texture at index 1, but the new CPU page is zeroed.
        atlas.place(&full,[1024.;2]);atlas.end_frame();
        assert_eq!(atlas.pages.len(),1);
        atlas.place(&full,[1024.;2]);
        assert_eq!(atlas.place(&small,[32.;2]).unwrap().page,1);
        atlas.end_frame();
    }
    a.upload(&mut old,false,false);b.upload(&mut new,true,false);
    assert!(a.pages==b.pages,"do not mistake same dimensions for a proven matching CPU/GPU base");
}
