use super::*;

const EXAMPLES:&[(&str,&str)]=&[
    ("flowchart-v2","flowchart TD\nA[Begin]-->B{Finish}"),
    ("sequence","sequenceDiagram\nAlice->>Bob: Hello"),
    ("state","stateDiagram-v2\n[*] --> Idle\nIdle --> Done"),
    ("class","classDiagram\nA <|-- B"),
    ("er","erDiagram\nCUSTOMER ||--o{ ORDER : places"),
    ("gantt","gantt\n dateFormat YYYY-MM-DD\n section Work\n Task : 2026-01-01, 2d"),
    ("pie","pie\n \"First\" : 1\n \"Second\" : 2"),
    ("mindmap","mindmap\n root\n   Child"),
    ("timeline","timeline\n 2026 : Begin"),
    ("journey","journey\n section Work\n Task: 4: Person"),
    ("gitGraph","gitGraph\n commit id: \"First\"\n commit id: \"Next\""),
    ("quadrantChart","quadrantChart\n First: [0.2, 0.3]"),
    ("xychart","xychart-beta\n x-axis [A, B]\n bar [1, 2]"),
    ("sankey","sankey-beta\n Alpha,Beta,5"),
    ("block","block-beta\n columns 2\n Alpha Beta"),
    ("packet","packet-beta\n0-7: \"Header\"\n+24: \"Data\""),
    ("kanban","kanban\nTodo\n  Read files\nDone"),
    ("treeView","treeView-beta\nsrc/\n  app.rs"),
    ("requirement","requirementDiagram\n requirement test {\n id: 1\n text: Hello\n risk: low\n verifymethod: test\n }"),
    ("c4","C4Context\n Person(user, \"User\")\n System(app, \"App\")\n Rel(user, app, \"Uses\")"),
];
#[test]
fn job224_c_exports_every_supported_scene_in_both_themes(){
    for dark in [false,true]{
        let paint=DiagramStyle::neutral(dark);
        for &(kind,source) in EXAMPLES{
            let scene=crate::scenes::built(source,&paint,None,None).0.unwrap_or_else(||panic!("fixture not drawn {kind}"));
            let p=picture(source,&paint).unwrap_or_else(||panic!("missing exported scene {kind}"));
            assert_eq!(p.kind,kind);
            assert!(p.width as f32>=scene.size[0]&&p.height as f32>=scene.size[1]);
            assert!(p.svg.starts_with("<svg ")&&p.svg.contains("<text ")&&p.svg.contains("textLength="),"{kind}");
            assert!(p.svg.contains(&paint.surface.hex()));
            assert!(p.svg.contains("<polygon")||p.svg.contains("<polyline"));
            assert!(!p.svg.contains("<image")&&!p.svg.contains("<foreignObject")&&!p.svg.contains("<script"));
            // Independently inspect the same scene's measured line and run
            // positions, including wrapped/rich labels and fallback runs.
            let title_font=TextStyle{size:paint.font.size+1.0,line_height:paint.font.line_height+2.0,weight:600.0,..paint.font};
            let (tw,th)=scene.title.as_deref().filter(|t|!t.trim().is_empty()).map(|t|rune::text::measure(t,&[],title_font,None)).unwrap_or((0.0,0.0));
            let shift=(scene.size[0].max(tw)-scene.size[0])*0.5;
            let top=if scene.title.as_deref().is_some_and(|t|!t.trim().is_empty()){th+12.0}else{0.0};
            for piece in &scene.pieces {
                let mut expected=String::new();
                piece.shape.append_svg(&mut expected,[piece.at[0]*scene.scale+shift,piece.at[1]*scene.scale+top],[piece.size[0]*scene.scale,piece.size[1]*scene.scale],MAX_SVG_CHARS).unwrap();
                assert!(p.svg.contains(&expected),"{kind}: missing actual piece {expected}");
            }
            for l in &scene.labels{
                let runs=rune::text::measured_text_runs(&l.text,&l.spans,l.font,l.size[0]+2.0,l.wrap,l.align).unwrap();
                for run in runs{
                    let x=(l.at[0]-1.0)*scene.scale+shift+(run.x+if run.rtl{run.advance}else{0.0})*scene.scale;
                    let y=l.at[1]*scene.scale+top+run.baseline*scene.scale;
                    let start=format!("<text x=\"{x:.3}\" y=\"{y:.3}\"");
                    let mut escaped=String::new();escape(&mut escaped,&run.text).unwrap();
                    let ending=format!(">{escaped}</text>");
                    assert!(p.svg.match_indices(&start).any(|(at,_)|p.svg[at..].split_once("</text>").is_some_and(|(element,_)|format!("{element}</text>").ends_with(&ending))),"{kind}: missing run at {x},{y} {escaped}");
                }
                let expected=l.text.trim();
                if !expected.is_empty()&&!expected.contains('\n')&&l.spans.is_empty(){
                    let mut escaped=String::new();escape(&mut escaped,expected).unwrap();
                    if expected.is_ascii()&&!l.wrap{assert!(p.svg.contains(&escaped),"{kind}: {expected}");}
                }
            }
        }
    }
}
#[test]
fn job224_c_labels_are_actual_measured_text_with_escaped_words_and_ink(){
    let source="flowchart TD\n A[\"\u{60}**Bold** &amp; &lt;script&gt; _Italic_\u{60}\"] -->|Go| B[End]";
    let paint=DiagramStyle::neutral(true);
    let s=crate::scenes::built(source,&paint,None,None).0.unwrap();
    let p=picture(source,&paint).unwrap();
    let label=s.labels.iter().find(|l|l.text.contains("Bold")).unwrap();
    assert!(p.svg.contains("Bold")&&p.svg.contains("Italic")&&p.svg.contains("&amp;")&&p.svg.contains("&lt;script&gt;"));
    assert!(p.svg.contains("font-weight=\"600\"")&&p.svg.contains("font-style=\"italic\""));
    assert!(!p.svg.contains("<script>")&&!p.svg.contains("href="));
    assert!(p.svg.contains(&label.color.hex()));
    let runs=rune::text::measured_text_runs(&label.text,&label.spans,label.font,label.size[0]+2.0,label.wrap,label.align).unwrap();
    let first=&runs[0];
    assert!(p.svg.contains(&format!("x=\"{:.3}\"",(label.at[0]-1.0+first.x)*s.scale)));
    assert!(p.svg.contains(&format!("y=\"{:.3}\"",(label.at[1]+first.baseline)*s.scale)));
}
#[test]
fn job224_c_svg_refuses_unknown_huge_and_unbounded_scene(){
    let paint=DiagramStyle::neutral(true);
    for source in ["","architecture-beta\nservice todo(server)[Todo]","flowchart TD\n"]{assert!(picture(source,&paint).is_none());}
    assert!(picture(&format!("flowchart TD\nA[{}]","a".repeat(MAX_SOURCE)),&paint).is_none());
    let mut scene=crate::scene(EXAMPLES[0].1,&paint,None).unwrap();
    scene.size[0]=MAX_SIDE+1.0;
    assert!(from_scene(&scene,&paint,"flowchart-v2").is_none());
    let shape=rune::Shape::new().fill(vec![[0.0,0.0],[10.0,0.0],[10.0,10.0]],Color::WHITE);
    assert!(shape.append_svg(&mut String::new(),[0.0,0.0],[10.0,10.0],10).is_none());
}

#[test]
fn job224_c_view_box_includes_non_scaling_stroke_ink(){
    let shape=rune::Shape::new().stroke(vec![[0.0,0.0],[10.0,10.0]],30.0,Color::WHITE).view_box(10.0,10.0);
    let mut scene=crate::scene(EXAMPLES[0].1,&DiagramStyle::neutral(true),None).unwrap();
    scene.scale=0.6;
    scene.pieces[0].shape=shape;
    scene.pieces[0].at=[0.0,0.0];
    scene.pieces[0].size=[10.0,10.0];
    let p=from_scene(&scene,&DiagramStyle::neutral(true),"flowchart-v2").unwrap();
    assert!(p.svg.contains("viewBox=\"-17.000 -17.000 "), "{}",p.svg);
    assert!(p.svg.contains("<polyline fill=\"none\" stroke=\"#ffffffff\" stroke-width=\"30.000\" stroke-linecap=\"round\" points=\"0.000,0.000 6.000,6.000 \"/>"),"{}",p.svg);
}


#[test]
fn job224_c_multiline_rich_labels_preserve_words_and_measured_style_in_both_themes(){
    let source="flowchart TD\n A[\"`**First** &amp; second<br/>_Third_ line`\"] --> B[End]";
    for dark in [false,true]{
        let paint=DiagramStyle::neutral(dark);
        let scene=crate::scenes::built(source,&paint,None,None).0.unwrap();
        let picture=picture(source,&paint).unwrap();
        let label=scene.labels.iter().find(|l|l.text.contains("First")).unwrap();
        let runs=rune::text::measured_text_runs(&label.text,&label.spans,label.font,label.size[0]+2.0,label.wrap,label.align).unwrap();
        assert!(runs.iter().any(|r|r.text.contains("First")&&r.weight==600.0));
        assert!(runs.iter().any(|r|r.text.contains("Third")&&r.italic));
        assert!(runs.iter().any(|r|r.baseline>runs[0].baseline));
        for run in runs{
            let x=(label.at[0]-1.0)*scene.scale+(run.x+if run.rtl{run.advance}else{0.0})*scene.scale;
            let y=(label.at[1]+run.baseline)*scene.scale;
            let start=format!("<text x=\"{x:.3}\" y=\"{y:.3}\"");
            let mut words=String::new();escape(&mut words,&run.text).unwrap();
            assert!(picture.svg.match_indices(&start).any(|(at,_)|picture.svg[at..].split_once("</text>").is_some_and(|(tag,_)|tag.ends_with(&format!(">{words}")))));
        }
    }
}
