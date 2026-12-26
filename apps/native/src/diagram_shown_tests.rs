//! Electron's `renderer/src/a-diagram-in-a-reply-shows-as-one.test.tsx` (0.770), through the window: a closed Mermaid
//! block is framed as a diagram with its text a tab away; one still being written is text until its fence closes; and
//! every other block is the code it was. Each reply is drawn headless by `reply_markdown`, which prepares it with
//! `diagram::prepare_reply_markdown` (`markdown_prep::prepare_reply`) as the message column does.
//!
//! Electron says "Drawing the diagram…" while a hidden page draws the picture; the window draws it in-process with
//! rune-mermaid, in the same frame, so there is no wait to say.
use crate::{Palette, State};

const FLOW: &str = "Here is how a deploy runs:\n\n```mermaid\ngraph LR\n  A[Push] --> B[Tests] --> C[Staging]\n```\n\nStaging goes first.";

thread_local! {
    /// The reply this test's window draws, and whether it is still arriving (rune's view is a plain `fn`).
    static REPLY: std::cell::Cell<(&'static str, bool)> = const { std::cell::Cell::new(("", false)) };
}

/// A window drawing one reply, finished (`live` false) or still arriving.
fn window(body: &'static str, live: bool) -> rune::Runtime<State> {
    REPLY.with(|r| r.set((body, live)));
    let mut s = State::default();
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    let mut rt = rune::Runtime::new(
        s,
        |s, _| {
            let (body, live) = REPLY.with(|r| r.get());
            let p = Palette::new(false);
            if live {
                crate::reply_actions::live_reply_markdown_for_tests(s, body, &p)
            } else {
                crate::reply_actions::reply_markdown_for_tests(s, body, &p)
            }
        },
        (800.0, 3000.0),
        rune::Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt
}

/// Each drawn element's (key, role, text, label).
fn drawn(rt: &rune::Runtime<State>) -> Vec<(Option<String>, &'static str, String, String)> {
    rt.elements().into_iter().map(|e| (e.key, e.role, e.text.unwrap_or_default(), e.label.unwrap_or_default())).collect()
}

fn has_diagram(rt: &rune::Runtime<State>) -> bool {
    drawn(rt).iter().any(|(_, role, _, label)| *role == "figure" && label == "A diagram in this reply")
}

fn shows(rt: &rune::Runtime<State>, words: &str) -> bool {
    drawn(rt).iter().any(|(_, _, text, _)| text.contains(words))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Two seconds of frames, so what the press took away has finished going.
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

// case: is framed as a diagram once its block has closed, its text a tab away
#[test]
fn is_framed_as_a_diagram_once_its_block_has_closed_its_text_a_tab_away() {
    let mut rt = window(FLOW, false);
    assert!(has_diagram(&rt), "{:?}", drawn(&rt));
    let d = drawn(&rt);
    assert!(d.iter().any(|(_, role, _, label)| *role == "tablist" && label == "Show the diagram or its text"), "{d:?}");
    assert!(d.iter().any(|(key, _, _, _)| key.as_deref() == Some("diagram-0/tab-diagram")), "{d:?}");
    assert!(d.iter().any(|(_, _, text, _)| text == "Diagram") && d.iter().any(|(_, _, text, _)| text == "Code"), "{d:?}");
    // The prose around it is untouched, and the diagram's text is not shown beside its picture.
    assert!(shows(&rt, "Here is how a deploy runs:") && shows(&rt, "Staging goes first."));
    assert!(!shows(&rt, "A[Push] --> B[Tests]"), "{:?}", drawn(&rt));
    // A tab away: its text, as written.
    press(&mut rt, "diagram-0/tab-code");
    assert!(shows(&rt, "A[Push] --> B[Tests] --> C[Staging]"), "{:?}", drawn(&rt));
    press(&mut rt, "diagram-0/tab-diagram");
    assert!(!shows(&rt, "A[Push] --> B[Tests]"), "{:?}", drawn(&rt));
}

// case: is text while it is still being written
#[test]
fn is_text_while_it_is_still_being_written() {
    let rt = window("Here it comes:\n\n```mermaid\ngraph LR\n  A --> B", true);
    assert!(!has_diagram(&rt), "{:?}", drawn(&rt));
    assert!(shows(&rt, "graph LR"), "{:?}", drawn(&rt));
    // Once its fence closes, it is the diagram.
    let rt = window("Here it comes:\n\n```mermaid\ngraph LR\n  A --> B\n```\n", true);
    assert!(has_diagram(&rt), "{:?}", drawn(&rt));
}

// case: leaves every other block as the code it was
#[test]
fn leaves_every_other_block_as_the_code_it_was() {
    let rt = window("```js\nconst a = 1\n```", false);
    assert!(!has_diagram(&rt), "{:?}", drawn(&rt));
    assert!(shows(&rt, "const a = 1"), "{:?}", drawn(&rt));
    // Code, not a diagram it could not draw: no caption under it.
    assert!(!shows(&rt, "Not drawn as a diagram"), "{:?}", drawn(&rt));
}

#[test]
fn a_compact_sequence_stays_text_until_closed_and_draws_both_messages() {
    let open = window("```mermaid\nsequenceDiagram; A->>B: One; B->>A: Two", true);
    assert!(!has_diagram(&open));
    assert!(shows(&open, "A->>B: One; B->>A: Two"));
    let mut closed = window("```mermaid\nsequenceDiagram; A->>B: One; B->>A: Two\n```\n", true);
    assert!(has_diagram(&closed));
    assert!(shows(&closed, "One") && shows(&closed, "Two"));
    press(&mut closed, "diagram-0/tab-code");
    assert!(shows(&closed, "A->>B: One; B->>A: Two"));
}

// ReplyDiagram.tsx:36–39,66–67; shell.css:16263–16308,23198–23204.
// Measure the real mounted code tab: its own borderless viewport is capped
// at 480, the words can scroll horizontally, and the language reserve is
// 96 in addition to the pre's 12-point padding.
#[test]
fn job236_diagram_code_tab_has_its_own_scroll_cap_and_full_language_reserve() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let (mut rt,source)=job236_long_diagram_window();
    assert!(rt.elements().iter().any(|e|e.role=="figure"&&e.label.as_deref()==Some("A diagram in this reply")));
    let (x,y)=rt.find("diagram-0/tab-code").expect("actual diagram Code tab");
    rt.pointer_down(x,y);rt.pointer_up(x,y);
    for _ in 0..40 {rt.frame(0.05);}
    let l=crate::look::controls::Look::new(false);
    let els=rt.elements();
    let frame=els.iter().find(|e|e.key.as_deref()==Some("diagram-0/code")).unwrap();
    let scroll=els.iter().find(|e|e.key.as_deref()==Some("scroll")&&e.path.starts_with(&frame.path)).unwrap();
    let words=els.iter().find(|e|e.text.as_deref().is_some_and(|t|t.trim_end()==source.as_str())).expect("the source as written");
    let lang=els.iter().find(|e|e.text.as_deref()==Some("MERMAID")).expect("language corner");
    let badge=&els[lang.parent.unwrap()];
    assert_eq!((frame.fill,frame.border_width,frame.radius),(l.c("diff-surface"),0.0,0.0));
    assert_eq!((scroll.rect[3],frame.rect[3]),(480.0,480.0));
    assert_eq!(words.text_style,Some(crate::look::type_::REPLY_CODE));
    assert_eq!(words.text_color,Some(l.c("text-secondary")));
    assert!((words.rect[0]-scroll.rect[0]-12.0).abs()<0.75);
    assert!((words.rect[1]-scroll.rect[1]-10.0).abs()<0.75);
    assert!(words.rect[2]>scroll.rect[2]*2.0&&words.rect[3]>scroll.rect[3]);
    assert!((badge.rect[1]-frame.rect[1]-6.0).abs()<0.75);
    assert!((frame.rect[0]+frame.rect[2]-badge.rect[0]-badge.rect[2]-8.0).abs()<0.75);
    assert!((lang.rect[0]-badge.rect[0]-7.0).abs()<0.75&&(lang.rect[1]-badge.rect[1]-2.0).abs()<0.75);
    assert_eq!(lang.text_style,Some(crate::look::type_::REPLY_CODE_BADGE));
    let code_rect=frame.rect;
    let viewport=scroll.rect;
    rt.wheel_xy(viewport[0]+viewport[2]/2.0,viewport[1]+viewport[3]/2.0,-100_000.0,0.0);
    rt.frame(0.032);rt.frame(0.2);
    let els=rt.elements();
    let words=els.iter().find(|e|e.text.as_deref().is_some_and(|t|t.trim_end()==source.as_str())).unwrap();
    let after=viewport[0]+viewport[2]-words.rect[0]-words.rect[2];
    assert!((after-108.0).abs()<1.0,"actual trailing reserve {after}, source {:?}",words.rect);
    assert_eq!(els.iter().find(|e|e.key.as_deref()==Some("diagram-0/code")).unwrap().rect,code_rect);
    eprintln!("diagram source viewport {viewport:?}, actual source {:?}, trailing reserve {after}",words.rect);
}

#[inline(never)]
fn job236_long_diagram_window()->(Box<rune::Runtime<State>>,String) {
    // Valid flowchart with a long comment and enough comment lines to exceed
    // the code viewport vertically. No provider and no hidden webview.
    let mut source=String::from("graph LR\n  A --> B\n");
    source.push_str(&format!("%% {}\n","long comment ".repeat(24).trim_end()));
    for _ in 0..40 {source.push_str("%% Source line\n");}
    let body=format!("Here is a diagram:\n\n```mermaid\n{source}```\n");
    thread_local! {
        static LONG_REPLY: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    LONG_REPLY.with(|held|*held.borrow_mut()=body);
    let s=State::default();
    let mut rt=Box::new(rune::Runtime::with_text(s,|s,_|LONG_REPLY.with(|body|crate::reply_actions::reply_markdown_for_tests(s,&body.borrow(),&Palette::new(false))),
        (800.0,1800.0),rune::Env::new(false,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    (rt,source.trim_end().to_owned())
}
