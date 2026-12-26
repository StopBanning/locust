use super::*;

fn reply_window(body: &str, live: bool, width:f32) -> Box<rune::Runtime<State>> {
    let mut s=State::default();
    s.draft.text=body.into();
    s.draft.focused=live;
    let fonts = rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    let mut rt=Box::new(rune::Runtime::with_text(s, |s,_| {
        super::reply_in_thread(s,&s.draft.text,s.draft.focused,false,&Palette::new(true))
    },(width,600.0),rune::Env::new(true,1.0),fonts));
    rt.frame(0.0);
    rt
}
fn rules(rt:&rune::Runtime<State>)->Vec<[f32;4]> {
    let lime=crate::look::controls::Look::new(true).c("lime").premul(1.0);
    rt.instances.iter().filter(|i| i.params[1]==rune::render::KIND_RECT
        && (i.rect[2]-7.0).abs()<0.1 && (i.rect[3]-1.5).abs()<0.1
        && i.fill.iter().zip(lime).all(|(a,b)|(*a-b).abs()<1e-3))
        .map(|i|i.rect).collect()
}

// ThreadItems.tsx:592,601; shell.css:1883–1889. Real line placement;
// the rule moves with the last words, not the whole reply's right edge.
#[test]
fn job234_stream_caret_is_the_actual_last_line_endpoint_not_a_timer() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=reply_window("A settled paragraph.\n\nlast words",true,460.0);
    let first=rules(&rt);
    assert_eq!(first.len(),1,"one caret on the last block: {first:?}");
    let a=first[0];
    let last=rt.elements().into_iter().find(|e|e.text.as_deref()==Some("last words")).expect("last text");
    let prev=rt.elements().into_iter().find(|e|e.text.as_deref()==Some("A settled paragraph.")).expect("previous text");
    let end=last.rect[0]+rune::text::advance("last words",last.text_style.unwrap());
    assert!((a[0] - end - 2.0).abs()<1.5,"caret {a:?} after endpoint {end}");
    assert!(a[1]>=last.rect[1] && a[1]+a[3]<=last.rect[1]+last.rect[3]+1.0);
    assert!(a[1]>prev.rect[1]+prev.rect[3],"last line only");
    for _ in 0..4 { rt.frame(1.0); assert_eq!(rules(&rt),first,"no blink"); }
    rt.update(|s,_|s.reduced_motion.set(true));rt.frame(0.0);
    assert_eq!(rules(&rt),first,"reduced motion keeps the still marker");
    rt.update(|s,_|s.draft.text.push_str(" arriving now"));rt.frame(0.0);
    let b=rules(&rt);
    assert_eq!(b.len(),1);
    assert!(b[0][0]>a[0]+10.0,"the actual endpoint advances with text");
    rt.update(|s,_|s.draft.focused=false);rt.frame(0.0);
    assert!(rules(&rt).is_empty(),"finished reply has no caret");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("last words arriving now")),"no marker byte");
}

#[test]
fn job234_stream_code_and_empty_reply_have_one_caret_but_settled_code_has_none() {
    for body in ["", "```text\nhello\nthere"] {
        let rt=reply_window(body,true,460.0);
        let marks=rules(&rt);
        assert_eq!(marks.len(),1,"arriving body {body:?}: {marks:?}");
        assert!(reply_window(body,false,460.0).instances.iter().all(|i| {
            i.params[1]!=rune::render::KIND_RECT || (i.rect[2]-7.0).abs()>0.1 || (i.rect[3]-1.5).abs()>0.1
        }));
    }
}
