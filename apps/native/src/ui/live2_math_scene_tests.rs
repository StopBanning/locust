//! LIVE2 #1: `--scene math` draws the question, prose, and math equations visibly inside the conversation viewport.
use super::*;
use rune::{Env, Runtime};
use std::sync::Arc;

#[test]
fn math_scene_draws_question_answer_and_equations_on_screen() {
    let mut s = State::default();
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    crate::scenes::math_scene(&mut s);

    let mut rt = Runtime::new(s, crate::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);

    let elements = rt.elements();
    let msgs_rect = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("messages"))
        .map(|e| e.rect)
        .expect("messages viewport");
    let visible = |r: [f32; 4]| {
        r[2] > 0.0
            && r[3] > 0.0
            && r[1] + r[3] > msgs_rect[1]
            && r[1] < msgs_rect[1] + msgs_rect[3]
    };

    let question = elements
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("Show the linear algebra.")));
    assert!(
        question.is_some_and(|e| visible(e.rect)),
        "question must be visible in viewport {:?}, got {:?}",
        msgs_rect,
        question.map(|e| e.rect)
    );

    let prose = elements
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("The first coefficient")));
    assert!(
        prose.is_some_and(|e| visible(e.rect)),
        "answer prose must be visible in viewport {:?}, got {:?}",
        msgs_rect,
        prose.map(|e| e.rect)
    );

    let tail = elements
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("Money like $5 and $10 stays prose.")));
    assert!(
        tail.is_some_and(|e| visible(e.rect)),
        "trailing prose must be visible in viewport {:?}, got {:?}",
        msgs_rect,
        tail.map(|e| e.rect)
    );

    let reply_item = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("synthetic-ledger/ledger-item-1"))
        .expect("assistant reply item");
    assert!(
        reply_item.rect[3] < 450.0,
        "reply item must not inflate with phantom blank height, got {:?}",
        reply_item.rect
    );

    let math_imgs: Vec<_> = elements
        .iter()
        .filter(|e| {
            e.role == "image"
                && e.label
                    .as_deref()
                    .is_some_and(|l| l.contains("c_1") || l.contains("pmatrix"))
        })
        .collect();
    assert_eq!(math_imgs.len(), 2, "both inline and display math images must be present");
    for img in &math_imgs {
        assert!(visible(img.rect), "math image {:?} must be visible in viewport {:?}", img.rect, msgs_rect);
    }
    // 2x retina PNGs are drawn at half their pixel dimensions, not double size.
    assert!(math_imgs[0].rect[2] < 70.0 && math_imgs[0].rect[3] < 24.0, "inline math too large: {:?}", math_imgs[0].rect);

    // MathTex.tsx:31–33, shell.css:22392–22398: wide display equations scroll in their own line,
    // so keep the same glyph dimensions. Zero dimensions still refuse.
    assert_eq!(crate::reply_actions::math_image_size([0, 40], 840.0), None);
    assert_eq!(crate::reply_actions::math_image_size([40, 0], 840.0), None);
    assert_eq!(crate::reply_actions::math_image_size([200, 100], 840.0), Some((100.0, 50.0)));
    assert_eq!(crate::reply_actions::math_image_size([2000, 200], 500.0), Some((500.0, 50.0)));
    assert_eq!(crate::reply_actions::math_image_size([2000, 200], f32::INFINITY), Some((1000.0, 100.0)));
}

// MathTex.tsx:31–33, shell.css:22392–22398. The equation keeps its retina
// dimensions and has an actual local horizontal viewport.
#[test]
fn job232_long_display_math_scrolls_without_shrinking_or_moving_the_reply(){
    let mut s=State::default();
    s.image_cache=Some(Arc::new(rune::ImageCache::new(Arc::new(||{}))));
    crate::scenes::math_scene(&mut s);
    let equation=format!("{}x","x + ".repeat(55));
    let expected = s.image_cache.as_ref().unwrap().load(crate::math_tex::render_png(&equation,true,true).expect("valid display TeX"));
    let _ = expected.wait();
    let [pw,ph]=expected.size().expect("display pixels");
    s.ledger.as_mut().unwrap().items=vec![ledger::Item::Assistant{
        item_id:"fixture-wide-math".into(),r#final:true,text:format!("Before.\n\n$$ {equation} $$\n\nAfter.")
    }];
    let mut rt=Box::new(Runtime::new(s,crate::view,(1200.,800.),Env::new(true,1.)));
    rt.frame(0.);rt.frame(0.016);
    let all=rt.elements();
    let img=all.iter().find(|e|e.role=="image"&&e.label.as_ref().is_some_and(|l|l.contains("x + x"))).unwrap();
    let port=&all[img.parent.unwrap()];
    assert!(img.rect[2]>port.rect[2]+50.,"equation retains its natural width");
    assert_eq!([img.rect[2],img.rect[3]],[pw as f32/2.,ph as f32/2.],"the displayed glyphs never scale down");
    assert!(rt.layout_audit().iter().any(|node|node.path==port.path&&node.scroll_x));
    let before=img.rect;
    let [x,y,w,h]=port.visible;
    rt.wheel_xy(x+w/2.,y+h/2.,-100.,0.);
    for _ in 0..12{rt.frame(0.05);}
    let after=rt.elements().into_iter().find(|e|e.path==img.path).unwrap().rect;
    assert!(after[0]<before[0]-10.);
    assert_eq!([after[1],after[2],after[3]],[before[1],before[2],before[3]]);
}

// MathTex.tsx:31–34; shell.css:22400–22402. Math inherits the reply
// size via em units. Native keeps its existing standard raster (different
// renderer), but both visible equation boxes follow the prose size.
#[test]
fn job237_inline_and_display_equations_scale_with_the_replys_own_size() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=job237_size_math_window();
    let measured=|rt:&Runtime<State>|{
        let els=rt.elements();
        let inline=els.iter().find(|e|e.role=="image"&&e.label.as_deref()==Some("x^2")).expect("visible inline formula");
        let displayed=els.iter().find(|e|e.role=="image"&&e.label.as_deref().is_some_and(|l|l.contains("y^2"))).expect("visible displayed formula");
        for image in [inline,displayed] {assert!(image.rect[2]>1.0&&image.rect[3]>1.0&&image.visible[2]>0.0&&image.visible[3]>0.0);}
        [inline.rect[2],inline.rect[3],displayed.rect[2],displayed.rect[3]]
    };
    let standard=measured(&rt);
    for size in ["large","largest"] {
        rt.update(|s,_|s.settings_panel.settings.reply_size=size.to_owned());
        for _ in 0..8 {rt.frame(0.05);}
        let actual=measured(&rt);
        let ratio=type_::prose_px(size)/type_::prose_px("standard");
        for (i,(got,base)) in actual.into_iter().zip(standard).enumerate() {
            assert!((got-base*ratio).abs()<0.1,"{size}, equation dimension {i}: actual {got}, expected {}",base*ratio);
        }
        eprintln!("equation dimensions at {size}: {actual:?}, standard {standard:?}, ratio {ratio}");
    }
}

#[inline(never)]
fn job237_size_math_window()->Box<Runtime<State>> {
    let mut s=State::default();
    s.image_cache=Some(Arc::new(rune::ImageCache::new(Arc::new(||{}))));
    s.settings_panel.settings.reply_size="standard".into();
    let mut rt=Box::new(Runtime::with_text(s,|s,_|crate::reply_actions::reply_markdown_for_tests(s,
        "The value is $x^2$ here.\n\n$$ y^2+1 $$\n\nDone.",&Palette::new(true)),
        (800.0,900.0),Env::new(true,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);rt.frame(0.016);
    rt
}
