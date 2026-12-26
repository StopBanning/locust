//! Mermaid 11.17.2 treeView-beta, default, icon-free layout.
//! Exact name/branch/description/highlight rules from the pinned package's
//! src/diagrams/treeView/{parser,db,renderer,styles,boxDrawingPreprocessor}.ts.

use rune::{Align, Color, LineCap, TextStyle};

use super::canvas::{Canvas, Measured, Op, Scene, measure_wrap, rounded_rect};
use super::parts::{Kind, Part};
use super::{DiagramStyle, MAX_DEPTH, MAX_ITEMS, Rejected};

const PAD_X: f32 = 5.0;
const PAD_Y: f32 = 5.0;
const INDENT: f32 = 10.0;
const LINE: f32 = 1.0;
const DESC_GAP: f32 = 16.0;
const FONT: f32 = 16.0;

#[derive(Debug)]
pub(crate) struct Node {
    pub name: String,
    pub directory: bool,
    pub description: Option<String>,
    pub highlight: bool,
    pub parent: Option<usize>,
    pub depth: usize,
    pub last_child: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct Tree {
    pub nodes: Vec<Node>,
}

fn metadata(l: &str) -> bool {
    l == "title" || l.starts_with("title ") || l.starts_with("title\t") || l.starts_with("accTitle:") || l.starts_with("accDescr:") || l.starts_with("accDescr {")
}

fn branch(c: char) -> bool { matches!(c, '└' | '┗' | '├' | '┣') }
fn box_char(c: char) -> bool { branch(c) || matches!(c,'─'|'━'|'│'|'┃') }
fn decor(l: &str) -> bool { l.chars().all(|c| c.is_whitespace() || box_char(c)) }
fn vertical_only(l: &str) -> bool {l.chars().all(|c|c.is_whitespace()||matches!(c,'│'|'┃'))}

// The original indentation is needed for the same box-drawing preprocessor
// column math (tabs become four spaces there, but not in ordinary grammar).
fn prefix<'a>(src: &'a str, line: &str, indent: usize) -> &'a str {
    let offset = line.as_ptr() as usize - src.as_ptr() as usize;
    &src[offset - indent..offset]
}

fn first_branch_column(src: &str, body: &[&str], indents: &[usize]) -> usize {
    // boxDrawingPreprocessor.ts:37–45: first nonzero branch column or 4.
    for (&line, &indent) in body.iter().zip(indents) {
        if metadata(line) { continue; }
        if let Some(at) = line.find(branch) {
            let before = prefix(src,line,indent).chars().chain(line[..at].chars());
            let col = before.map(|c| if c == '\t' {4} else {c.len_utf16()}).sum::<usize>();
            if col > 0 { return col; }
        }
    }
    4
}

// Read the AST's default visual annotations without allowing HTML/icon URLs.
// Explicit icon packs need their own trusted renderer, not approximate glyphs.
fn name_and_annotations(l: &str) -> Option<(String, bool, Option<String>, bool)> {
    let (name, mut rest) = if let Some(q) = l.chars().next().filter(|c| matches!(c,'\''|'"')) {
        let end = l[1..].find(q)? + 1;
        (&l[1..end], &l[end+1..])
    } else {
        if l.starts_with(":::") || l.starts_with("icon(") || l.starts_with("##") { return None; }
        let mut whitespace=false;
        let end = l.char_indices().find_map(|(i,c)| {
            let is_space=matches!(c,' '|'\t');
            let starts_space=is_space&&!whitespace;
            whitespace=is_space;
            if !starts_space {return None;}
            let tail=l[i..].trim_start_matches([' ','\t']);
            (tail.starts_with(":::")||tail.starts_with("icon(")||tail.starts_with("##")).then_some(i)
        }).unwrap_or(l.len());
        (l[..end].trim_end_matches([' ','\t']), &l[end..])
    };
    if name.is_empty() { return None; }
    let mut highlight = false;
    let mut description = None;
    while !rest.is_empty() {
        // The annotations require separating whitespace in the pinned grammar.
        if !rest.starts_with([' ','\t']) {return None;}
        rest = rest.trim_start_matches([' ','\t']);
        if let Some(tail) = rest.strip_prefix("##") {
            let value = tail.trim();
            // The Electron parser sanitizes description markup. Rather than
            // treating it as raw visible text, refuse non-plain description
            // markup here until a matching sanitizer exists.
            if value.contains(['<','>']) { return None; }
            description = (!value.is_empty()).then(|| value.to_owned());
            break;
        } else if let Some(tail) = rest.strip_prefix(":::") {
            let tail = tail.trim_start_matches([' ','\t']);
            let end = tail.find(|c:char| !(c.is_ascii_alphanumeric()||matches!(c,'_'|'-'))).unwrap_or(tail.len());
            let class = &tail[..end];
            if !class.chars().next().is_some_and(|c| c.is_ascii_alphabetic()||c=='_') { return None; }
            // The AST keeps the last class annotation; only highlight has
            // special default styling (renderer.ts:98 and styles.ts:50).
            highlight = class == "highlight";
            rest = &tail[end..];
        } else if let Some(tail) = rest.strip_prefix("icon(") {
            let end = tail.find(')')?;
            if !tail[..end].is_empty() { return None; }
            rest = &tail[end+1..]; // icon() suppresses default icons (already off)
        } else if rest.trim().is_empty() { break; }
        else { return None; }
    }
    let directory = name.ends_with('/');
    let name = name.strip_suffix('/').unwrap_or(name).to_owned();
    Some((name,directory,description,highlight))
}

pub(crate) fn parse<'a>(
    src: &'a str, rest: &'a str, body: &[&'a str], indents: &[usize], rejected: &mut Option<Rejected<'a>>,
) -> Option<Tree> {
    if !rest.trim().is_empty() {
        *rejected = Some(Rejected::Statement(rest));
        return None;
    }
    if src.encode_utf16().take(40_001).count()>40_000 {
        *rejected=Some(Rejected::Limit(body.first().copied().unwrap_or(src)));
        return None;
    }
    // No silent non-default config, theme CSS or icon pack emulation.
    let mut front=false;
    let mut first=true;
    for raw in src.lines() {
        let l=raw.trim();
        if first && (l.is_empty() || l.starts_with("%%")&&!l.starts_with("%%{")) {continue;}
        if first && l=="---" {first=false;front=true;continue;}
        first=false;
        if front && l=="---" {front=false;continue;}
        if l.starts_with("%%{") || (front&&!l.is_empty()&&!l.starts_with("title:")) {
            *rejected=Some(Rejected::Statement(l));return None;
        }
    }
    let box_mode=body.iter().any(|l|!metadata(l) && !vertical_only(l) && l.chars().any(box_char));
    let segment=first_branch_column(src,body,indents);
    // db.ts:22–33 creates the root '/', level -1; renderer.ts:182 draws it.
    let mut out=Tree{nodes:vec![Node{name:"/".into(),directory:true,description:None,highlight:false,parent:None,depth:0,last_child:None}]};
    let mut levels:Vec<(usize,usize)>=Vec::new(); // (source indent, node index)
    let mut acc_description=false;
    for (&original,&indent) in body.iter().zip(indents) {
        if acc_description {
            acc_description=!original.ends_with('}');
            continue;
        }
        if metadata(original) && out.nodes.len()==1 {
            acc_description=original.starts_with("accDescr {")&&!original.ends_with('}');
            continue;
        }
        let (level, line)=if box_mode {
            if decor(original) && !original.chars().any(branch) {continue;}
            if let Some(at)=original.find(branch) {
                let col=prefix(src,original,indent).chars().chain(original[..at].chars())
                    .map(|c|if c=='\t'{4}else{c.len_utf16()}).sum::<usize>();
                let depth=(col+segment/2)/segment+1;
                let content=original[at+original[at..].chars().next()?.len_utf8()..]
                    .trim_start_matches(['─','━']).trim_start_matches(' ');
                (depth*4,content)
            } else if decor(original) {continue;}
            else if indent>0 && !original.chars().any(box_char) {
                *rejected=Some(Rejected::Statement(original));return None;
            } else {(indent,original)}
        } else {(indent,original)};
        let Some((name,directory,description,highlight))=name_and_annotations(line) else {
            *rejected=Some(Rejected::Statement(original));return None;
        };
        // db.ts:60–74: pop while the new level is no deeper. Actual depth
        // comes from the parent chain, never from a guessed fixed indent.
        while levels.last().is_some_and(|(old,_)| *old>=level) {levels.pop();}
        let parent=levels.last().map_or(0,|(_,node)|*node);
        let depth=out.nodes[parent].depth+1;
        if depth>MAX_DEPTH || out.nodes.len()>=MAX_ITEMS {
            *rejected=Some(Rejected::Limit(original));return None;
        }
        let id=out.nodes.len();
        out.nodes[parent].last_child=Some(id);
        out.nodes.push(Node{name,directory,description,highlight,parent:Some(parent),depth,last_child:None});
        levels.push((level,id));
    }
    if acc_description || out.nodes.len()<2 {return None;}
    Some(out)
}

struct Row {
    x:f32,y:f32,h:f32,
    label:Measured,font:TextStyle,
    desc:Option<Measured>,highlight_width:Option<f32>,
}

fn line(c:&mut Canvas, a:[f32;2], b:[f32;2], color:Color) {
    c.ops.push(Op::Stroke{points:vec![a,b],closed:false,width:LINE,cap:LineCap::Butt,color});
}

pub(crate) fn draw(tree:&Tree, paint:&DiagramStyle)->Option<Scene>{
    // Figtree (the pinned diagramPage font) hhea metrics are ascent950,
    // descent250 in 1000 units, lineGap0. The SVG text bbox is measured
    // for each name; Rune measures its own font at that nominal line height.
    let font=TextStyle{size:FONT,weight:400.0,line_height:FONT*1.2,..paint.font};
    let df=TextStyle{italic:true,..font};
    // styles.ts:5–13 has one fixed set (black names and branches, green notes) and no ground of its own: on a dark card
    // the names cannot be read. The colours are the ones every other kind here is drawn in.
    let mut rows=Vec::with_capacity(tree.nodes.len());
    let (mut y,mut total_w,mut label_right)=(0.0f32,0.0f32,0.0f32);
    for node in &tree.nodes{
        let f=TextStyle{weight:if node.directory{700.0}else{400.0},..font};
        let label=measure_wrap(&node.name,f,f32::MAX);
        let h=label.size[1]+2.0*PAD_Y;
        let x=node.depth as f32*(INDENT+PAD_X);
        label_right=label_right.max(x+PAD_X+label.size[0]);
        total_w=total_w.max(x+2.0*PAD_X+label.size[0]);
        rows.push(Row{x,y,h,label,font:f,desc:node.description.as_ref().map(|d|measure_wrap(d,df,f32::MAX)),highlight_width:None});
        y+=h;
    }
    // renderer.ts:184–200: all descriptions share one column.
    let desc_x=label_right+DESC_GAP;
    for row in &rows{
        if let Some(m)=&row.desc {total_w=total_w.max(desc_x+m.size[0]+PAD_X);}
    }
    // renderer.ts:202–212: highlights go to the then-current right edge
    // plus eight, and add two more points to the canvas for their outline.
    for (node,row) in tree.nodes.iter().zip(&mut rows){
        if node.highlight{
            row.highlight_width=Some(total_w-row.x+8.0);
            total_w+=10.0;
        }
    }

    let mut c=Canvas::default();
    c.fill(rounded_rect(0.0,0.0,total_w,y,0.0),Color::TRANSPARENT);
    for (idx,(node,row)) in tree.nodes.iter().zip(&rows).enumerate(){
        c.part(Some(Part::Index(Kind::Node,idx)));
        if let Some(w)=row.highlight_width{
            let bg=rune::color::hex("#ffc107").unwrap().alpha(0.15);
            c.shape(rounded_rect(row.x,row.y+1.0,row.x+w,row.y+row.h-1.0,3.0),bg,rune::color::hex("#ffc107").unwrap(),1.0);
        }
        let center=row.y+row.h/2.0;
        c.label_at(&row.label,[row.x+PAD_X,center-row.label.size[1]/2.0],row.font,paint.text,Align::Start);
        if let Some(m)=&row.desc{
            c.label_at(m,[desc_x,center-m.size[1]/2.0],df,paint.muted,Align::Start);
        }
        // renderer.ts:140–161. The synthetic root's own line lies outside the picture but for half a point: a speck
        // beside the "/", so it is left out.
        if node.parent.is_some(){line(&mut c,[row.x-INDENT,center],[row.x,center],paint.line);}
        if let Some(last)=node.last_child{
            // :169–178 reaches the centre of the last immediate child,
            // not the deepest descendant of that child.
            let child=&rows[last];
            line(&mut c,[row.x+PAD_X,row.y+row.h],[row.x+PAD_X,child.y+child.h/2.0+LINE/2.0],paint.line);
        }
    }
    c.finish_fit(paint)
}

#[cfg(test)]
#[path="tree_view_tests.rs"]
mod tests;
