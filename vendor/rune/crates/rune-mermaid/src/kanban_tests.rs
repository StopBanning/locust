use super::*;
use crate::canvas::Op;

const SOURCE:&str="kanban\n  todo[Todo]\n    first[Read changes]\n      second[\"Run tests\"]\n  done[Done]\n    third[Ship it]";

fn parsed(src:&str)->Board{
    match crate::parse(src).map(|p|p.diagram){Some(crate::Diagram::Kanban(b))=>b,_=>panic!("not a Kanban: {src}")}
}

#[test]
fn job240_kanban_real_section_levels_and_card_names(){
    let b=parsed(SOURCE);
    assert_eq!(b.sections.len(),2);
    assert_eq!(b.sections[0].label,"Todo");
    assert_eq!(b.sections[0].cards,["Read changes","Run tests"]);
    assert_eq!(b.sections[1].label,"Done");
    assert_eq!(b.sections[1].cards,["Ship it"]);
    let b=parsed("kanban\nTodo\n  Read files\nDone");
    assert_eq!(b.sections[0].cards,["Read files"]);
    assert!(b.sections[1].cards.is_empty());
    assert!(crate::render("kanban\n  Todo",&DiagramStyle::neutral(true)).is_some());
}

#[test]
fn job240_kanban_scene_exact_section_width_pitch_card_gap_and_palette_in_both_themes(){
    for dark in [true,false]{
        // The cards are the reader's theme's, so each theme here has its own.
        let (ground,border,words)=if dark{("#191c1d","#454b4c","#f2efe9")}else{("#ffffff","#d8d6d0","#1c1b19")};
        let p=DiagramStyle{max_width:1000.0,surface:color(ground),node_border:color(border),text:color(words),..DiagramStyle::neutral(dark)};
        let scene=crate::scene(SOURCE,&p,None).unwrap();
        assert_eq!(scene.scale,1.0);
        let label=|name:&str|scene.labels.iter().find(|l|l.text==name).expect("real labels");
        let fills=scene.ops.iter().filter_map(|op|match op{Op::Fill(points,c)=>{
            let mut b=[f32::MAX,f32::MAX,f32::MIN,f32::MIN];
            for v in points{b=[b[0].min(v[0]),b[1].min(v[1]),b[2].max(v[0]),b[3].max(v[1])];}
            Some((b,*c))
        },_=>None}).collect::<Vec<_>>();
        let section=|ink|fills.iter().find(|(_,c)|*c==ink).expect("painted section").0;
        let one=section(color("#e3a71c"));
        let two=section(color("#dd3f31"));
        assert_eq!(one[..3],[0.0,0.0,200.0]);
        assert_eq!(two[..3],[205.0,0.0,405.0]);
        let cards=fills.iter().filter(|(_,c)|*c==color(ground)).map(|(b,_)|*b).collect::<Vec<_>>();
        assert_eq!(cards.len(),3);
        assert!((cards[0][0]-7.5).abs()<0.01 && (cards[0][2]-cards[0][0]-185.0).abs()<0.01);
        assert_eq!(cards[0][1],25.0);
        assert!((cards[1][1]-cards[0][3]-5.0).abs()<0.01);
        assert!((cards[2][0]-cards[0][0]-205.0).abs()<0.01);
        assert_eq!(cards[2][1],cards[0][1]);
        assert!((one[3]-cards[1][3]-10.0).abs()<0.01,"section bottom follows the pinned height equation");
        assert!(scene.ops.iter().filter(|op|matches!(op,Op::Stroke{width,color:c,..} if *width==1.0&&*c==color(border))).count()==3);
        assert_eq!(label("Todo").color,color("#0b0d0e"));
        assert_eq!(label("Read changes").color,color(words));
        assert_eq!(label("Read changes").font.size,14.0);
        assert!((label("Run tests").at[1]-label("Read changes").at[1]-label("Read changes").size[1]-25.0).abs()<0.01);
        let picture=crate::picture(SOURCE,&p).unwrap();
        assert_eq!(picture.kind,"kanban");
        for w in ["Todo","Read changes","Run tests","Done","Ship it"]{assert!(picture.svg.contains(w));}
    }
}

#[test]
fn job240_kanban_refuses_a_shallower_node_unsupported_metadata_and_configuration(){
    for src in [
        "kanban\n  Todo\nNo section\n  Another",
        "kanban\n  Todo\n    first[unclosed",
        "kanban unexpected\nTodo",
        "kanban\nTodo\n  **Bold bare**",
        "kanban\n  Todo\n    first[\"**Bold**\"]",
        "kanban\n  Todo\n    Todo",
        "---\nconfig:\n  kanban:\n    sectionWidth: 500\n---\nkanban\nTodo",
    ]{
        assert!(crate::render(src,&DiagramStyle::neutral(false)).is_none(),"{src}");
        assert!(crate::unreadable_reason(src).unwrap().contains("could not read"),"{src}");
    }
}

#[test]
fn job240_kanban_bounds_rows_and_source_before_layout(){
    let source=format!("kanban\nTodo\n{}",(0..MAX_ITEMS-1).map(|i|format!("  task{i}\n")).collect::<String>());
    let scene=crate::scene(&source,&DiagramStyle::neutral(true),None).unwrap();
    assert_eq!(scene.labels.len(),MAX_ITEMS);
    assert!(scene.size.iter().all(|n|n.is_finite()&&*n<20_000.0));
    let more=format!("{source}  too many");
    assert!(crate::unreadable_reason(&more).unwrap().contains("too big"));
    let huge=format!("kanban\nTodo\n  {}", "a".repeat(40_000));
    assert!(crate::render(&huge,&DiagramStyle::neutral(true)).is_none());
    assert!(crate::unreadable_reason(&huge).unwrap().contains("too big"));
}

#[test]
fn a_card_or_section_with_no_id_is_its_own_label(){
    // Mermaid's own example: `[Create Documentation]` has no id, and its label is its id.
    let b=parsed("kanban\n  Todo\n    [Create Documentation]\n    docs[Write the blog]\n  [In progress]\n    [\"Draw it\"]");
    assert_eq!(b.sections.iter().map(|s|s.label.as_str()).collect::<Vec<_>>(),["Todo","In progress"]);
    assert_eq!(b.sections[0].cards,["Create Documentation","Write the blog"]);
    assert_eq!(b.sections[1].cards,["Draw it"]);
    assert!(crate::render("kanban\nTodo\n  [Card]",&DiagramStyle::neutral(false)).is_some());
    // An id is a word; a label standing in for one may say more.
    assert_eq!(parsed("kanban\nTodo\n  [Ship v1.0, today!]").sections[0].cards,["Ship v1.0, today!"]);
    // Its label is still read as strictly as any other, and two cards with one id are still one too many.
    for src in ["kanban\nTodo\n  [**Bold**]","kanban\nTodo\n  []","kanban\nTodo\n  [Card]\n  [Card]","kanban\nTodo\n  [open"]{
        assert!(crate::unreadable_reason(src).unwrap().contains("could not read"),"{src}");
    }
}

#[test]
fn a_card_with_a_priority_draws_its_coloured_bar(){
    // kanbanItem.ts: a 4 px line 2 px in from the card's left edge, from 2 px below its top to 2 px above its
    // bottom (half the corner's 5 px radius, rounded down); Very High red, High orange, Low blue, Very Low
    // light blue; Medium or any other word, none.
    let src="kanban\n  Todo\n    first[Read]@{ priority: 'High' }\n    second[Run]@{priority: \"Very High\"}\n    third[Ship]@{ priority: Medium }\n    [Plain]\n    low[Low one]@{ priority: 'Low' }\n    lower[Lower]@{ priority: 'Very Low' }\n    odd[Odd]@{ priority: 'Urgent' }\n  done[Done]@{ priority: 'High' }";
    let b=parsed(src);
    assert_eq!(b.sections[0].cards,["Read","Run","Ship","Plain","Low one","Lower","Odd"]);
    assert_eq!(b.sections[1].label,"Done");
    for dark in [false,true]{
        let p=DiagramStyle{max_width:1000.0,..DiagramStyle::neutral(dark)};
        let scene=crate::scene(src,&p,None).unwrap();
        let cards=scene.ops.iter().filter_map(|op|match op{Op::Fill(points,c) if *c==p.surface=>{
            let mut b=[f32::MAX,f32::MAX,f32::MIN,f32::MIN];
            for v in points{b=[b[0].min(v[0]),b[1].min(v[1]),b[2].max(v[0]),b[3].max(v[1])];}
            Some(b)
        },_=>None}).collect::<Vec<_>>();
        assert_eq!(cards.len(),7);
        let bars=scene.ops.iter().filter_map(|op|match op{Op::Stroke{points,width,color,..} if *width==4.0=>Some((points.clone(),*color)),_=>None}).collect::<Vec<_>>();
        let want=[(0,"#ffa500"),(1,"#ff0000"),(4,"#0000ff"),(5,"#add8e6")];
        assert_eq!(bars.len(),want.len(),"{bars:?}");
        for ((points,ink),(card,hex)) in bars.iter().zip(want){
            let c=cards[card];
            assert_eq!(*ink,color(hex));
            assert_eq!(points.as_slice(),[[c[0]+2.0,c[1]+2.0],[c[0]+2.0,c[3]-2.0]]);
        }
        assert!(crate::picture(src,&p).unwrap().svg.contains("Odd"));
    }
    // Metadata Locust does not draw still leaves the board as source rather than lose it.
    for src in [
        "kanban\n  Todo\n    first[Read]@{ assigned: 'someone' }",
        "kanban\n  Todo\n    first[Read]@{ priority: 'High', ticket: MC-1 }",
        "kanban\n  Todo\n    first[Read]@{ priority: 'High'",
        "kanban\n  Todo\n    first[Read]@{ priority: 'High', priority: 'Low' }",
        "kanban\n  Todo\n    first[Read]@{ priority: 'High' } more",
    ]{
        assert!(crate::unreadable_reason(src).unwrap().contains("could not read"),"{src}");
    }
}
