//! Inert, bounded SVG of the same settled Scene the native card draws.
//! Shape ops, label coordinates and scaling are not reinterpreted.
use crate::{DiagramStyle,canvas::Scene};
use rune::{Align,Color,Span,TextStyle};
use std::fmt::Write;

const MAX_SIDE:f32=20_000.0;
pub const MAX_SVG_CHARS:usize=3_000_000;
const MAX_SOURCE:usize=40_000;

#[derive(Clone,Debug,PartialEq)]
pub struct Picture {
    pub svg:String,
    pub width:u32,pub height:u32,
    pub kind:&'static str,
    pub title:Option<String>,
}

/// The renderer's actual settled scene, not a Mermaid-to-SVG re-parser.
pub fn picture(source:&str,paint:&DiagramStyle)->Option<Picture>{
    if source.trim().is_empty()||source.encode_utf16().take(MAX_SOURCE+1).count()>MAX_SOURCE{return None;}
    let (_,mut lines)=crate::cleaned(source);
    let (_,header)=lines.next()?;
    let kind=match crate::header_parts(header).0{
        "flowchart"|"graph"=>"flowchart-v2","flowchart-elk"=>"flowchart-elk","swimlane-beta"=>"swimlane","sequenceDiagram"=>"sequence","classDiagram"|"classDiagram-v2"=>"class",
        "stateDiagram"|"stateDiagram-v2"=>"state","erDiagram"=>"er","gantt"=>"gantt","pie"=>"pie",
        "mindmap"=>"mindmap","timeline"=>"timeline","journey"=>"journey","gitGraph"|"gitGraph:"=>"gitGraph",
        "quadrantChart"=>"quadrantChart","xychart"|"xychart-beta"=>"xychart","sankey"|"sankey-beta"=>"sankey",
        "block"|"block-beta"=>"block","packet"|"packet-beta"=>"packet","treeView-beta"=>"treeView","requirementDiagram"=>"requirement",
        "kanban"=>"kanban","radar-beta"|"radar-beta:"=>"radar","treemap-beta"|"treemap"=>"treemap","architecture-beta"=>"architecture",
        "C4Context"|"C4Container"|"C4Component"|"C4Dynamic"|"C4Deployment"=>"c4",_=>return None,
    };
    let scene=crate::scenes::built(source,paint,None,None).0?;
    from_scene(&scene,paint,kind)
}

fn escape(out:&mut String,s:&str)->Option<()>{
    for c in s.chars(){
        match c{
            '&'=>out.push_str("&amp;"),'<'=>out.push_str("&lt;"),'>'=>out.push_str("&gt;"),
            '"'=>out.push_str("&quot;"),'\''=>out.push_str("&apos;"),
            // XML 1.0 cannot carry arbitrary C0 controls.
            c if c.is_control()&&!matches!(c,'\t'|'\r'|'\n')=>out.push('\u{fffd}'),
            '\u{fffe}'|'\u{ffff}'=>out.push('\u{fffd}'),
            c=>out.push(c),
        }
        if out.len()>MAX_SVG_CHARS{return None;}
    }
    Some(())
}
fn text(out:&mut String,words:&str,spans:&[Span],font:TextStyle,color:Color,origin:[f32;2],scale:f32,width:f32,wrap:bool,align:Align)->Option<()>{
    let runs=rune::text::measured_text_runs(words,spans,font,width,wrap,align)?;
    for run in runs {
        let advance=run.advance*scale;
        let x=origin[0]+(run.x+if run.rtl{run.advance}else{0.0})*scale;
        let y=origin[1]+run.baseline*scale;
        let font_size=run.font_size*scale;
        if ![x,y,advance,font_size,run.weight].iter().all(|v|v.is_finite()&&v.abs()<=50_000.0)||advance<0.0||font_size<=0.0{return None;}
        let direction=if run.rtl{"rtl"}else{"ltr"};
        // With RTL, x is its right-hand text start. A local font can differ:
        // textLength preserves the measured advance, not the host glyph shape.
        write!(out,"<text x=\"{x:.3}\" y=\"{y:.3}\" direction=\"{direction}\" unicode-bidi=\"isolate\" text-anchor=\"start\" font-family=\"").ok()?;
        // Font preferences are not CSS or HTML. Only a local family list.
        let family=if run.family.chars().all(|c|c.is_alphanumeric()||" ,-'_".contains(c)){run.family.as_str()}else{"sans-serif"};
        escape(out,family)?;
        write!(out,", {}\" font-size=\"{font_size:.3}\" font-weight=\"{:.0}\" font-style=\"{}\" fill=\"{}\"",if run.mono{"monospace"}else{"sans-serif"},run.weight,if run.italic{"italic"}else{"normal"},run.color.unwrap_or(color).hex()).ok()?;
        if advance>0.0{write!(out," textLength=\"{advance:.3}\" lengthAdjust=\"spacingAndGlyphs\"").ok()?;}
        out.push_str(">");
        escape(out,&run.text)?;
        out.push_str("</text>");
        if out.len()>MAX_SVG_CHARS{return None;}
    }
    Some(())
}

fn from_scene(s:&Scene,paint:&DiagramStyle,kind:&'static str)->Option<Picture>{
    let k=s.scale;
    if !k.is_finite()||k<=0.0{return None;}
    let title_font=TextStyle{size:paint.font.size+1.0,line_height:paint.font.line_height+2.0,weight:600.0,..paint.font};
    let title=s.title.as_deref().filter(|t|!t.trim().is_empty());
    let (tw,th)=title.map(|t|rune::text::measure(t,&[],title_font,None)).unwrap_or((0.0,0.0));
    let content_w=s.size[0].max(tw);
    let top=if title.is_some(){th+12.0}else{0.0};
    let shift=(content_w-s.size[0])*0.5;
    let mut bounds=[0.0,0.0,content_w,top+s.size[1]];
    let mut include=|x:f32,y:f32,w:f32,h:f32|->Option<()>{
        if ![x,y,w,h].iter().all(|v|v.is_finite())||w<0.0||h<0.0{return None;}
        bounds=[bounds[0].min(x),bounds[1].min(y),bounds[2].max(x+w),bounds[3].max(y+h)];
        Some(())
    };
    for p in &s.pieces{
        let [x,y,right,bottom]=p.shape.svg_bounds([p.at[0]*k+shift,p.at[1]*k+top],[p.size[0]*k,p.size[1]*k])?;
        include(x,y,right-x,bottom-y)?;
    }
    for l in &s.labels{
        include((l.at[0]-1.0)*k+shift,l.at[1]*k+top,(l.size[0]+2.0)*k,l.size[1]*k)?;
    }
    // A point for rounding/ink overhang, retaining complete source artwork
    // even when the mounted reply card's width clips its sides.
    let [x,y,right,bottom]=[bounds[0]-2.0,bounds[1]-2.0,bounds[2]+2.0,bounds[3]+2.0];
    let (w,h)=((right-x).ceil(),(bottom-y).ceil());
    if ![w,h].iter().all(|n|n.is_finite()&&*n>0.0&&*n<=MAX_SIDE){return None;}
    let mut svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x:.3} {y:.3} {w:.0} {h:.0}\" width=\"{w:.0}\" height=\"{h:.0}\" xml:space=\"preserve\">");
    write!(svg,"<rect x=\"{x:.3}\" y=\"{y:.3}\" width=\"{w:.0}\" height=\"{h:.0}\" fill=\"{}\"/>",paint.surface.hex()).ok()?;
    // Scene::el paints each piece then all labels. Same ordering here.
    for p in &s.pieces{
        p.shape.append_svg(&mut svg,[p.at[0]*k+shift,p.at[1]*k+top],[p.size[0]*k,p.size[1]*k],MAX_SVG_CHARS)?;
    }
    for l in &s.labels{
        text(&mut svg,&l.text,&l.spans,l.font,l.color,[(l.at[0]-1.0)*k+shift,l.at[1]*k+top],k,l.size[0]+2.0,l.wrap,l.align)?;
    }
    if let Some(t)=title{text(&mut svg,t,&[],title_font,paint.text,[(content_w-tw)*0.5,0.0],1.0,tw+2.0,false,Align::Start)?;}
    svg.push_str("</svg>");
    if svg.len()>MAX_SVG_CHARS{return None;}
    Some(Picture{svg,width:w as u32,height:h as u32,kind,title:title.map(|t|t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect())})
}

#[cfg(test)]
#[path="svg_tests.rs"]
mod tests;
