//! Default Kanban cards: Mermaid 11.17.2 kanbanRenderer.ts, kanbanDb.ts,
//! rendering-elements/shapes/kanbanItem.ts, clusters.js and styles.ts.
//
//! The pinned Jison grammar accepts an id, id[label] or [label]. A first-level line
//! begins a section, and every deeper line belongs to that section (no nested
//! cards). Refuse unimplemented metadata and inline formatting, not an
//! approximate board that loses it. The one metadata drawn is a card's `@{ priority: … }`.

use rune::{Align, Color, LineCap, TextStyle};

use super::canvas::{Canvas, Op, Scene, measure_wrap, rounded_rect};
use super::parts::{Kind, Part};
use super::{DiagramStyle, MAX_ITEMS, Rejected};

const WIDTH:f32=200.0;
const PAD:f32=10.0;
const ITEM_WIDTH:f32=WIDTH-1.5*PAD;

#[derive(Debug)]
pub(crate) struct Board {
    pub(crate) sections: Vec<Section>,
}
#[derive(Debug)]
pub(crate) struct Section {
    pub(crate) label:String,
    pub(crate) cards:Vec<String>,
    /// Per card, the colour of its priority bar.
    pub(crate) bars:Vec<Option<Color>>,
}

/// kanbanItem.ts colorFromPriority: Medium, and any other word, draw no bar.
fn priority_bar(word:&str)->Option<Color>{
    let hex=match word{"Very High"=>"#ff0000","High"=>"#ffa500","Low"=>"#0000ff","Very Low"=>"#add8e6",_=>return None};
    Some(color(hex))
}

/// `@{ … }` after a node: its priority bar, or `None` when it holds anything else (or does not read).
fn metadata(data:&str)->Option<Option<Color>>{
    let inner=data.trim_end().strip_suffix('}')?;
    if inner.contains(['{','}','@']){return None;}
    let mut bar=None;
    let mut seen=false;
    for pair in inner.split(',').map(str::trim).filter(|p|!p.is_empty()){
        let (key,value)=pair.split_once(':')?;
        if key.trim()!="priority"||seen||!value.starts_with(char::is_whitespace){return None;}
        seen=true;
        let value=value.trim();
        let word=match value.as_bytes().first(){
            Some(q@(b'\''|b'"'))=>value.strip_prefix(*q as char)?.strip_suffix(*q as char)?,
            _=>value,
        };
        if word.is_empty()||word.contains(['\'','"']){return None;}
        bar=priority_bar(word);
    }
    Some(bar)
}

fn plain(s:&str)->bool {
    !s.is_empty() && !s.contains(":::") && !s.contains(['<','>','`','*','_','&','\\','@','{','}','[',']','(',')','"']) &&
        !s.starts_with(['#','-','+']) && !s.chars().any(char::is_control)
}

fn node(line:&str)->Option<(&str,&str,Option<Color>)> {
    // kanban.jison: a node, then its shape data in `@{ … }`.
    let (line,bar)=match line.split_once("@{"){Some((node,data))=>(node.trim_end(),metadata(data)?),None=>(line,None)};
    let (id,label)=bare_node(line)?;
    Some((id,label,bar))
}

fn bare_node(line:&str)->Option<(&str,&str)> {
    // The actual Jison nodeWithId production uses the node's ID and
    // separately cleaned descriptor; a bare node is its own ID and label.
    if let Some((id,label))=line.split_once('[') {
        let label=label.strip_suffix(']')?.trim();
        let label=if label.starts_with('"') {label.strip_prefix('"')?.strip_suffix('"')?}else{label};
        // kanban.jison nodeWithoutId: `[label]` alone is its own id, however it reads.
        let id=match id.trim(){""=>label,id if id.chars().all(|c| c.is_alphanumeric()||matches!(c,'_'|'-'|' '))=>id,_=>return None};
        if !plain(label){return None;}
        Some((id,label))
    }else{
        if !plain(line)||line.contains(":::") {return None;}
        Some((line,line))
    }
}

pub(crate) fn parse<'a>(src:&'a str,rest:&'a str,body:&[&'a str],indents:&[usize],rejected:&mut Option<Rejected<'a>>)->Option<Board>{
    if !rest.trim().is_empty(){*rejected=Some(Rejected::Statement(rest));return None;}
    if src.encode_utf16().take(40_001).count()>40_000 {
        *rejected=Some(Rejected::Limit(body.first().copied().unwrap_or(src)));return None;
    }
    // Kanban sections depend on config (width, theme, labels, ticket links,
    // look); do not silently discard source config/metadata.
    let mut front=false;
    let mut first=true;
    for raw in src.lines(){
        let l=raw.trim();
        if first&&(l.is_empty()||l.starts_with("%%")&&!l.starts_with("%%{")){continue;}
        if first&&l=="---"{front=true;first=false;continue;}
        first=false;
        if front&&l=="---"{front=false;continue;}
        if front&&!l.is_empty()||l.starts_with("%%{"){
            *rejected=Some(Rejected::Statement(l));return None;
        }
    }
    let level=*indents.first()?;
    let mut sections:Vec<Section>=vec![];
    let mut ids=std::collections::HashSet::new();
    for (&line,&indent) in body.iter().zip(indents){
        // kanbanDb.ts getSection: only the first line's indentation is
        // a section. A shallower line is an item without section, not
        // a new set of columns. All deeper lines share the last section.
        if indent<level{*rejected=Some(Rejected::Statement(line));return None;}
        let Some((id,label,bar))=node(line) else{*rejected=Some(Rejected::Statement(line));return None;};
        // IDs are SVG DOM identities in the original. Repeated IDs would
        // leave ambiguous parents/positions, so don't invent a second card.
        if !ids.insert(id){*rejected=Some(Rejected::Statement(line));return None;}
        if ids.len()>MAX_ITEMS{*rejected=Some(Rejected::Limit(line));return None;}
        if indent==level{
            // A column is drawn as a group, never as a card: Mermaid draws no bar for it either.
            sections.push(Section{label:label.to_owned(),cards:vec![],bars:vec![]});
        }else{
            let section=sections.last_mut()?;
            section.cards.push(label.to_owned());
            section.bars.push(bar);
        }
    }
    if sections.is_empty(){return None;}
    Some(Board{sections})
}

// Calculated by executing the pinned package's actual base.getThemeVariables
// and darken(cScale[i],10) (styles.ts:20–34) with Locust's themeVariables.
// section-1 selects cScale2, not cScale0. There are no section CSS rules
// after section-10 (i< THEME_COLOR_LIMIT=12); SVG's unstyled rect is black.
const SECTION_FILLS:[&str;10]=[
    "#e3a71c","#dd3f31","#9678cd","#36a7af","#ee7f3e","#7f8b89","#2a2823","#000000","#000000","#000000"
];
fn color(s:&str)->Color{rune::color::hex(s).expect("pinned Kanban color")}

pub(crate) fn draw(board:&Board,paint:&DiagramStyle)->Option<Scene>{
    let font=TextStyle{size:14.0,line_height:16.8,weight:400.0,italic:false,..paint.font};
    let sections=board.sections.iter().map(|s|measure_wrap(&s.label,font,WIDTH)).collect::<Vec<_>>();
    let heading=sections.iter().map(|m|m.size[1]).fold(25.0f32,f32::max);
    let mut c=Canvas::default();
    // A card is the diagram's own ground with a node's border and words, in the reader's theme: Electron's fixed dark
    // ones are the same in dark and black slabs on a light card.
    let (fill,border,words)=(paint.surface,paint.node_border,paint.text);

    // kanbanRenderer.ts:44–70. Centers are WIDTH*n + ((n-1)*padding)/2;
    // normalize the common initial x=WIDTH to the first box's left edge.
    // The old rect starts at y=-300; normalize the top to zero.
    // All card lists start at max(25, every heading's measured height).
    for (i,(section,label)) in board.sections.iter().zip(&sections).enumerate(){
        let x=i as f32*(WIDTH+PAD/2.0);
        let mut y=heading;
        let cards=section.cards.iter().map(|card|{
            let m=measure_wrap(card,font,ITEM_WIDTH-10.0);
            // kanbanItem.ts:76–88: no metadata => no additional height.
            let h=m.size[1]+PAD*2.0;
            let at=y;
            y+=h+PAD/2.0;
            (m,h,at)
        }).collect::<Vec<_>>();
        let height=(y-heading+3.0*PAD).max(50.0)+(heading-25.0);
        let section_color=SECTION_FILLS.get(i).map(|s|color(s)).unwrap_or(Color::BLACK);
        let caption=if i<6{color("#0b0d0e")}else if i<10{color("#f2efe9")}else{color("#c7c3bc")};
        c.part(Some(Part::Index(Kind::Frame,i)));
        let shape=rounded_rect(x,0.0,x+WIDTH,height,5.0);
        // The section selector sets fill and stroke to the same color.
        if i<SECTION_FILLS.len(){c.shape(shape,section_color,section_color,1.0);}
        else{c.fill(shape,section_color);}
        c.label_at(label,[x+(WIDTH-label.size[0])/2.0,0.0],font,caption,Align::Center);
        for (j,(m,h,at)) in cards.iter().enumerate(){
            let left=x+(WIDTH-ITEM_WIDTH)/2.0;
            // One board-local unique key; bounded count of rows keeps the
            // multiplier distinct for every section.
            c.part(Some(Part::Index(Kind::Node,i*MAX_ITEMS+j)));
            c.shape(rounded_rect(left,*at,left+ITEM_WIDTH,*at+*h,5.0),fill,border,1.0);
            // kanbanItem.ts:89–98: padding 10 from left; label top 10.
            c.label_at(m,[left+PAD,*at+PAD],font,words,Align::Start);
            // kanbanItem.ts: a 4 px line, x+2, from y+⌊rx/2⌋ to y+height−⌊rx/2⌋, with SVG's butt ends.
            if let Some(ink)=section.bars[j]{
                let x=left+2.0;
                c.ops.push(Op::Stroke{points:vec![[x,*at+2.0],[x,*at+*h-2.0]],closed:false,width:4.0,cap:LineCap::Butt,color:ink});
            }
        }
    }
    // Keep the shared scene fitter/card; no second layout for SVG.
    c.finish_fit(paint)
}

#[cfg(test)]
#[path="kanban_tests.rs"]
mod tests;
