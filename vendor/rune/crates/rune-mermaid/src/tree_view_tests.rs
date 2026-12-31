use super::*;

const SOURCE:&str="treeView-beta\nsrc/\n  lib.rs :::highlight ## library\n  ui/\n    main.rs ## entry\nREADME.md";
const BOX:&str="treeView-beta\nsrc/\n├── lib.rs :::highlight ## library\n└── ui/\n    └── main.rs ## entry\nREADME.md";

fn parsed(src:&str)->Tree{
    match crate::parse(src).map(|p|p.diagram){Some(crate::Diagram::TreeView(t))=>t,_=>panic!("not a tree: {src}")}
}

#[test]
fn job239_tree_view_indent_and_box_drawing_keep_the_same_hierarchy(){
    for src in [SOURCE,BOX]{
        let t=parsed(src);
        assert_eq!(t.nodes.iter().map(|n|(n.name.as_str(),n.depth,n.parent,n.last_child,n.directory)).collect::<Vec<_>>(),[
            ("/",0,None,Some(5),true),
            ("src",1,Some(0),Some(3),true),
            ("lib.rs",2,Some(1),None,false),
            ("ui",2,Some(1),Some(4),true),
            ("main.rs",3,Some(3),None,false),
            ("README.md",1,Some(0),None,false)
        ]);
        assert!(t.nodes[2].highlight);
        assert_eq!(t.nodes[2].description.as_deref(),Some("library"));
        assert_eq!(t.nodes[4].description.as_deref(),Some("entry"));
        assert!(crate::render(src,&DiagramStyle::neutral(true)).is_some());
    }
    let heavy="treeView-beta\nroot/\n┣━━ a/\n┃   ┗━━ \"a file.txt\"\n┗━━ b";
    let t=parsed(heavy);
    assert_eq!(t.nodes.iter().map(|n|n.depth).collect::<Vec<_>>(),[0,1,2,3,2]);
    assert_eq!(t.nodes[3].name,"a file.txt");
    // Ordinary indentation is a stack of comparable levels, not depth/4.
    let t=parsed("treeView-beta\na/\n  b/\n   c/\n d");
    assert_eq!(t.nodes.iter().map(|n|n.depth).collect::<Vec<_>>(),[0,1,2,3,2]);
}

// Exact default renderer from pinned source-map treeView/renderer.ts:81–109,
// 140–212 and styles.ts:5–13,30–53. Check actual scene rather than constants.
#[test]
fn job239_tree_view_scene_measures_names_branches_and_one_description_column(){
    for dark in [false,true]{
        let p=DiagramStyle{// Solid, so finishing the drawing does not mix them with the card.
            node_border:rune::color::hex("#445566").unwrap(),line:rune::color::hex("#778899").unwrap(),
            max_width:2000.0,..DiagramStyle::neutral(dark)};
        let scene=crate::scene(SOURCE,&p,None).unwrap();
        assert_eq!(scene.scale,1.0);
        let label=|name:&str|scene.labels.iter().find(|l|l.text==name).unwrap();
        let root=label("/");
        for (name,offset,weight) in [("src",15.0,700.0),("lib.rs",30.0,400.0),("ui",30.0,700.0),("main.rs",45.0,400.0),("README.md",15.0,400.0)]{
            let l=label(name);
            assert!((l.at[0]-root.at[0]-offset).abs()<0.01,"{name}");
            assert_eq!(l.font.size,16.0);
            assert_eq!(l.font.weight,weight);
            assert_eq!(l.color,p.text);
        }
        let rows=["/","src","lib.rs","ui","main.rs","README.md"].map(|name|label(name).at[1]);
        assert!(rows.windows(2).all(|w|w[1]>w[0]),"rows stack from top to bottom");
        let (a,b)=(label("library"),label("entry"));
        let center_y=|l:&crate::canvas::Label|l.at[1]+l.size[1]/2.0;
        assert!((center_y(a)-center_y(label("lib.rs"))).abs()<0.01);
        assert!((center_y(b)-center_y(label("main.rs"))).abs()<0.01);
        assert!((a.at[0]-b.at[0]).abs()<0.01,"one description column");
        let right=scene.labels.iter().filter(|l|l.text!="library"&&l.text!="entry").map(|l|l.at[0]+l.size[0]).fold(0.0,f32::max);
        assert!((a.at[0]-right-16.0).abs()<0.01);
        assert!(a.font.italic&&b.font.italic);
        assert_eq!(a.color,p.muted);
        assert_eq!(scene.ops.iter().filter(|op|matches!(op,Op::Fill(_,c) if *c==rune::color::hex("#ffc107").unwrap().alpha(0.15))).count(),1);
        // Raw lines: five rows (none beside the root) and one vertical connector for root,
        // src and ui. The src vertical stops at its last *immediate* child
        // (ui), not that child's descendant main.rs.
        let lines=scene.ops.iter().filter_map(|op|match op{
            Op::Stroke{points,width,color,closed:false,..} if *width==1.0&&*color==p.line=>Some(&points[..]),
            _=>None,
        }).collect::<Vec<_>>();
        assert_eq!(lines.len(),8);
        let vert=lines.iter().find(|pts|pts[0][0]==20.0 && pts[1][0]==20.0).expect("src vertical lane");
        let horiz=lines.iter().filter(|pts|pts[0][1]==pts[1][1]&&pts[0][0]==20.0).collect::<Vec<_>>();
        assert_eq!(horiz.len(),2,"src children have the same branch lane");
        assert!(vert[1][1]>vert[0][1]);
        assert!((vert[1][1]-horiz[1][0][1]-0.5).abs()<0.01);
        let pic=crate::picture(SOURCE,&p).unwrap();
        assert_eq!(pic.kind,"treeView");
        for name in ["src","lib.rs","ui","main.rs","README.md","library","entry"]{
            assert!(pic.svg.contains(name));
        }
    }
}

#[test]
fn job239_tree_view_refuses_unsupported_configuration_and_bad_box_source(){
    for bad in [
        "treeView-beta\nroot/\n├── ",
        "treeView-beta\nroot/\n├── file\n    mixed",
        "treeView-beta\nroot/\n  node icon(fa:globe)",
        "treeView-beta\nroot/\n  node ## <strong>markup</strong>",
        "treeView-beta\nroot/\n  \"unclosed",
        "---\nconfig:\n  treeView:\n    showIcons: true\n---\ntreeView-beta\nroot/",
    ]{
        assert!(!crate::supported(bad),"{bad}");
        assert!(crate::render(bad,&DiagramStyle::neutral(true)).is_none());
        let why=crate::unreadable_reason(bad).unwrap();
        assert!(why.starts_with("Line ")&&why.contains("could not read"),"{why}");
    }
}

#[test]
fn job239_tree_view_largest_tree_draws_and_more_nodes_or_depth_is_refused(){
    let src=format!("treeView-beta\n{}",(0..MAX_ITEMS-1).map(|i|format!("file{i}.rs\n")).collect::<String>());
    let scene=crate::scene(&src,&DiagramStyle::neutral(false),None).expect("largest admitted tree draws");
    assert_eq!(scene.labels.len(),MAX_ITEMS);
    assert!(scene.size.iter().all(|n|n.is_finite()&&*n<20_000.0));
    let large=format!("{src}last.rs");
    assert!(crate::render(&large,&DiagramStyle::neutral(true)).is_none());
    assert!(crate::unreadable_reason(&large).unwrap().contains("the diagram is too big to draw here"));
    let deep=format!("treeView-beta\n{}",(0..=MAX_DEPTH).map(|i|format!("{}d/\n"," ".repeat(i))).collect::<String>());
    assert!(crate::unreadable_reason(&deep).unwrap().contains("the diagram is too big to draw here"));
}
