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
    assert_eq!(rt.wake_deadline(),None,"still caret schedules no wake once the reply has settled");
    rt.update(|s,_|{s.reduced_motion.set(true);});rt.frame(0.0);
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
    for body in ["```text\nhello\nthere", ""] {
        let rt=reply_window(body,true,460.0);
        let marks=rules(&rt);
        assert_eq!(marks.len(),1,"arriving body {body:?}: {marks:?}");
        assert!(reply_window(body,false,460.0).instances.iter().all(|i| {
            i.params[1]!=rune::render::KIND_RECT || (i.rect[2]-7.0).abs()>0.1 || (i.rect[3]-1.5).abs()>0.1
        }));
    }
}

#[test]
fn job234_caret_stays_at_the_wrapped_end_and_not_each_disjoint_reply_chunk() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let rt=reply_window("one two three four five six seven eight nine ten eleven twelve lastword",true,160.0);
    let marks=rules(&rt);
    assert_eq!(marks.len(),1);
    let words=rt.elements().into_iter().find(|e| e.text.as_ref().is_some_and(|t|t.ends_with("lastword"))).unwrap();
    assert!(marks[0][1]>words.rect[1]+words.text_style.unwrap().line_px(),"the caret follows the wrapped lines");
    assert!(marks[0][0]+marks[0][2]<=words.rect[0]+words.rect[2]+1.0,"not past the paragraph edge");
    let split=reply_window("before\n<truncated 10 bytes>\nafter",true,460.0);
    assert_eq!(rules(&split).len(),1,"reported gap cannot make a second caret");
}

#[test]
fn job234_static_markdown_does_not_accept_a_stream_rule_opt_in() {
    let mut rt=Box::new(rune::Runtime::new(State::default(),|_,_| {
        let p=Palette::new(true);
        rune_kit::Markdown::new("static").streaming(false)
            .streaming_tail_rule(Some((7.0,2.0,1.5,crate::look::controls::Look::of(&p).c("lime"))))
            .render(&reply_style(&p,"default"))
    },(460.0,600.0),rune::Env::new(true,1.0)));
    rt.frame(0.0);
    assert!(rules(&rt).is_empty(),"opt-in cannot put a stream mark on settled text");
}

#[test]
fn job234_stream_code_rule_uses_the_actual_last_code_line_at_rest() {
    let rt=reply_window("```text\nhello\nthere",true,460.0);
    let marks=rules(&rt);
    assert_eq!(marks.len(),1,"the code path gets its own single rule");
    let code=rt.elements().into_iter().find(|e|e.text.as_ref().is_some_and(|words|words.contains("hello\nthere"))).expect("actual code text");
    assert!(marks[0][1]>code.rect[1]+code.text_style.unwrap().line_px(),"rule is on its second line: {marks:?}, {code:?}");
    assert!(marks[0][1]+marks[0][3]<=code.rect[1]+code.rect[3]+1.0);
    assert!(rules(&reply_window("```text\nhello\nthere",false,460.0)).is_empty());
}
