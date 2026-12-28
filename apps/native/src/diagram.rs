//! Mermaid diagrams in replies — port of `shared/diagram.ts` and the ReplyDiagram chrome words.
//!
//! Drawing uses Rune's `rune-mermaid` via `rune-kit`'s `mermaid` feature (no WebView, no network).
//! Types `rune-mermaid` does not know (architecture, radar, treemap, …), empty
//! sources, or sources past its size bounds fall back to the source fence; this module adds
//! the failure caption when that happens, with Rune's own reason for known diagrams.

use std::collections::HashMap;

/// Why a diagram is text when Locust itself is at fault (`shared/diagram.ts`).
pub const DIAGRAM_UNDRAWN: &str = "Locust could not draw it";

/// Fence languages that mean Mermaid (`shared/diagram.ts`).
const LANGUAGES: &[&str] = &["mermaid", "mmd"];

/// Longest diagram Locust draws (`shared/diagram.ts` MAX_DIAGRAM_CHARS).
pub const MAX_DIAGRAM_CHARS: usize = 40_000;

/// Electron ReplyDiagram tab / wait / failure words.
pub const TAB_DIAGRAM: &str = "Diagram";
pub const TAB_CODE: &str = "Code";
pub const WAITING: &str = "Drawing the diagram…";
pub const TABS_ARIA: &str = "Show the diagram or its text";

/// Figcaption when a diagram stays text (`ReplyDiagram.tsx`).
pub fn not_drawn_caption(message: &str) -> String {
    format!("Not drawn as a diagram ({message}). Its text is above, as written.")
}

/// Whether a code block is a diagram to draw (`shared/diagram.ts` `isDiagram`).
pub fn is_diagram(code: &str, language: Option<&str>) -> bool {
    let Some(language) = language else {
        return false;
    };
    let lang = language.trim().to_ascii_lowercase();
    LANGUAGES.iter().any(|l| *l == lang)
        && !code.trim().is_empty()
        && code.len() <= MAX_DIAGRAM_CHARS
}

/// Kind label from Mermaid's diagram name (`shared/diagram.ts` `diagramKindWords`).
pub fn diagram_kind_words(kind: Option<&str>) -> &'static str {
    match kind {
        Some("flowchart" | "flowchart-v2" | "flowchart-elk" | "graph") => "Flowchart",
        Some("sequence" | "sequenceDiagram") => "Sequence diagram",
        Some("class" | "classDiagram" | "classDiagram-v2") => "Class diagram",
        Some("state" | "stateDiagram" | "stateDiagram-v2") => "State diagram",
        Some("er" | "erDiagram") => "Entity relationships",
        Some("gantt") => "Gantt chart",
        Some("pie") => "Pie chart",
        Some("journey") => "User journey",
        Some("gitGraph") => "Git graph",
        Some("mindmap") => "Mind map",
        Some("timeline") => "Timeline",
        Some("quadrantChart") => "Quadrant chart",
        Some("xychart" | "xychart-beta") => "Chart",
        Some("sankey" | "sankey-beta") => "Sankey diagram",
        Some("block" | "block-beta") => "Block diagram",
        Some("architecture") => "Architecture",
        Some("packet" | "packet-beta") => "Packet diagram",
        Some("kanban") => "Kanban board",
        Some("radar") => "Radar chart",
        Some("treemap") => "Treemap",
        Some("requirement" | "requirementDiagram") => "Requirements",
        Some("c4" | "C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment") => {
            "C4 diagram"
        }
        Some("info") => "Diagram",
        _ => "Diagram",
    }
}

/// First diagram-type token in a Mermaid source (skips `%%` comments).
pub fn diagram_kind_of(source: &str) -> Option<&str> {
    source
        .split_whitespace()
        .find(|w| !w.starts_with("%%"))
        .map(|w| w.split_once(';').map_or(w, |(kind, _)| kind))
}

/// Whether `rune-mermaid` can draw this source (closed fence body only).
pub fn can_draw(source: &str) -> bool {
    is_diagram(source, Some("mermaid")) && rune_kit::mermaid::supported(source)
}

/// Rewrite reply Markdown so `mmd` fences become `mermaid`, and undrawable closed Mermaid
/// fences keep their text with Electron's failure caption beneath (as a plain paragraph).
pub fn prepare_reply_markdown(body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 64);
    let mut rest = body;
    while let Some(start) = find_fence_open(rest) {
        out.push_str(&rest[..start.byte]);
        let after_open = &rest[start.byte + start.open_len..];
        let lang = start.lang.as_str();
        let is_diag = start.mark == b'`' && LANGUAGES.iter().any(|l| lang.eq_ignore_ascii_case(l));
        if !is_diag {
            // The enclosed source is literal, even if a nested sample looks like a diagram.
            let Some(close_at) = find_fence_close(after_open, start.mark, start.ticks) else {
                out.push_str(&rest[start.byte..]);
                return out;
            };
            let after = &after_open[close_at..];
            let close_line_end = after.find('\n').map(|i| i + 1).unwrap_or(after.len());
            let end = start.byte + start.open_len + close_at + close_line_end;
            out.push_str(&rest[start.byte..end]);
            rest = &rest[end..];
            continue;
        }
        match find_fence_close(after_open, start.mark, start.ticks) {
            None => {
                // Still being written: its text, as a plain fence, until the fence closes (Electron's ReplyDiagram). A
                // half-written diagram drawn as it streams flashes Mermaid's parse errors at every line.
                out.push_str(&rest[start.byte..start.byte + start.ticks]);
                out.push('\n');
                out.push_str(after_open);
                return out;
            }
            Some(close_at) => {
                let code = &after_open[..close_at];
                let after = &after_open[close_at..];
                let close_line_end = after.find('\n').map(|i| i + 1).unwrap_or(after.len());
                let after_fence = &after[close_line_end..];
                if can_draw(code) {
                    out.push_str(&rest[start.byte..start.byte + start.ticks]);
                    out.push_str("mermaid");
                    if let Some(tail) = start.lang_tail.as_deref() {
                        out.push_str(tail);
                    }
                    out.push('\n');
                    out.push_str(code);
                    out.push_str(&after[..close_line_end]);
                } else {
                    // A plain fence with no language: rune-kit lowercases the info word, so `Mermaid`
                    // was still a diagram fence, drawn as source without the code frame, and the
                    // caption below never showed. The caption names what it was.
                    out.push_str(&rest[start.byte..start.byte + start.ticks]);
                    out.push('\n');
                    out.push_str(code);
                    out.push_str(&after[..close_line_end]);
                    let reason = is_diagram(code, Some("mermaid"))
                        .then(|| rune_kit::mermaid::unreadable_reason(code))
                        .flatten();
                    let message = if code.trim().is_empty() {
                        "it is not a diagram Locust draws".into()
                    } else {
                        reason_of(reason.as_deref().unwrap_or(DIAGRAM_UNDRAWN))
                    };
                    // Marker the reply renderer turns into ReplyDiagram's figcaption chrome.
                    out.push('\n');
                    out.push_str("<!--locust-diagram-undrawn:");
                    out.push_str(&message);
                    out.push_str("-->\n");
                }
                rest = after_fence;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Pull undrawn markers out of prepared Markdown so Markdown itself never shows them; the
/// reply view draws the caption under the preceding code fence.
pub fn take_undrawn_markers(body: &str) -> (String, HashMap<usize, String>) {
    let mut markers = HashMap::new();
    let mut clean = String::with_capacity(body.len());
    let mut fence_index = 0usize;
    let mut rest = body;
    let marker_prefix = "<!--locust-diagram-undrawn:";
    while let Some(at) = rest.find(marker_prefix) {
        let before = &rest[..at];
        fence_index += count_framed_blocks(before);
        clean.push_str(before);
        let after_prefix = &rest[at + marker_prefix.len()..];
        let Some(end) = after_prefix.find("-->") else {
            clean.push_str(&rest[at..]);
            return (clean, markers);
        };
        let message = after_prefix[..end].trim();
        // The undrawn fence is the one just before this marker.
        let idx = fence_index.saturating_sub(1);
        markers.insert(idx, message.to_owned());
        let mut next = &after_prefix[end + 3..];
        if next.starts_with('\n') {
            next = &next[1..];
        }
        rest = next;
    }
    clean.push_str(rest);
    (clean, markers)
}

// Rune numbers Code and Mermaid frames together. A Diff block is drawn by a
// different renderer and never takes a frame index. Reuse the real Markdown
// parser so indented code, tilde fences and nested code also count correctly.
pub(super) fn count_framed_blocks(text: &str) -> usize {
    use rune_kit::markdown::Block;
    fn count(blocks: &[Block]) -> usize {
        blocks.iter().map(|block| match block {
            Block::Code(_) | Block::Mermaid(_) => 1,
            Block::Quote(children) => count(children),
            Block::List { items, .. } => items.iter().map(|item| count(item)).sum(),
            _ => 0,
        }).sum()
    }
    count(&rune_kit::markdown::parse_cached(text))
}

/// The code blocks of `text` that are `wanted`, each with its place among the framed ones as `count_framed_blocks`
/// counts them. Only those are copied: this runs on every build of a reply.
pub(super) fn framed_code(text: &str, wanted: impl Fn(&str) -> bool) -> Vec<(usize, std::sync::Arc<str>)> {
    use rune_kit::markdown::Block;
    fn walk(blocks: &[Block], next: &mut usize, wanted: &dyn Fn(&str) -> bool, out: &mut Vec<(usize, std::sync::Arc<str>)>) {
        for block in blocks {
            match block {
                Block::Code(code) => {
                    if wanted(code) { out.push((*next, (**code).into())); }
                    *next += 1;
                }
                Block::Mermaid(_) => *next += 1,
                Block::Quote(children) => walk(children, next, wanted, out),
                Block::List { items, .. } => for item in items.iter() { walk(item, next, wanted, out); },
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&rune_kit::markdown::parse_cached(text), &mut 0, &wanted, &mut out);
    out
}

struct FenceOpen {
    byte: usize,
    mark: u8,
    ticks: usize,
    open_len: usize,
    lang: String,
    lang_tail: Option<String>,
}

fn find_fence_open(text: &str) -> Option<FenceOpen> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i == 0 || bytes[i - 1] == b'\n' {
            let mark = bytes[i];
            if !matches!(mark, b'`' | b'~') {
                i += 1;
                continue;
            }
            let mut ticks = 0usize;
            while i + ticks < bytes.len() && bytes[i + ticks] == mark {
                ticks += 1;
            }
            if ticks >= 3 {
                let after_ticks = i + ticks;
                let line_end = text[after_ticks..]
                    .find('\n')
                    .map(|n| after_ticks + n)
                    .unwrap_or(text.len());
                let info = text[after_ticks..line_end].trim();
                let mut parts = info.splitn(2, char::is_whitespace);
                let lang = parts.next().unwrap_or("").to_owned();
                let lang_tail = parts.next().map(|s| {
                    let mut t = String::from(" ");
                    t.push_str(s);
                    t
                });
                let open_len = if line_end < text.len() {
                    line_end + 1 - i
                } else {
                    line_end - i
                };
                return Some(FenceOpen {
                    byte: i,
                    mark,
                    ticks,
                    open_len,
                    lang,
                    lang_tail,
                });
            }
        }
        i += 1;
    }
    None
}

fn find_fence_close(text: &str, mark: u8, ticks: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i == 0 || bytes[i - 1] == b'\n' {
            let mut n = 0usize;
            while i + n < bytes.len() && bytes[i + n] == mark {
                n += 1;
            }
            if n >= ticks {
                let after = i + n;
                let rest_line = text[after..]
                    .split('\n')
                    .next()
                    .unwrap_or("");
                if rest_line.trim().is_empty() {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Mermaid's reason as one plain phrase (`shared/diagram.ts` `reasonOf`).
pub fn reason_of(error: &str) -> String {
    let line = error
        .split(['\r', '\n'])
        .map(str::trim)
        .find(|p| !p.is_empty())
        .unwrap_or("");
    let plain = line.replace(['\t'], " ");
    let plain = {
        let mut s = String::new();
        for word in plain.split_whitespace() {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(word);
        }
        s.trim_end_matches([':', '.']).to_owned()
    };
    if plain.is_empty() {
        return "Mermaid could not read it".into();
    }
    if plain.len() > 160 {
        format!("{}...", &plain[..157])
    } else {
        plain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_diagram_matches_electron() {
        assert!(is_diagram("graph TD\n  A --> B", Some("mermaid")));
        assert!(is_diagram("graph TD\n  A --> B", Some("Mermaid ")));
        assert!(is_diagram("graph TD\n  A --> B", Some("mmd")));
        assert!(!is_diagram("graph TD\n  A --> B", Some("js")));
        assert!(!is_diagram("graph TD\n  A --> B", None));
        assert!(!is_diagram("   \n", Some("mermaid")));
        let huge = format!("graph TD\n{}", "  A --> B\n".repeat(MAX_DIAGRAM_CHARS / 10));
        assert!(!is_diagram(&huge, Some("mermaid")));
    }

    #[test]
    fn kind_words_match_electron() {
        assert_eq!(diagram_kind_words(Some("flowchart-v2")), "Flowchart");
        assert_eq!(diagram_kind_words(Some("sequence")), "Sequence diagram");
        assert_eq!(diagram_kind_words(Some("somethingNew")), "Diagram");
        assert_eq!(diagram_kind_words(None), "Diagram");
    }

    #[test]
    fn reason_of_matches_electron() {
        assert_eq!(
            reason_of("Parse error on line 3:\n...A --> \n-------^\nExpecting 'NODE_STRING', got 'EOF'"),
            "Parse error on line 3"
        );
        assert_eq!(reason_of(""), "Mermaid could not read it");
        let long = reason_of(&"x".repeat(400));
        assert_eq!(long.len(), 160);
    }

    #[test]
    fn prepare_rewrites_mmd_and_captions_undrawable() {
        let body = "Before\n\n```mmd\ngraph LR\n  A --> B\n```\n\nAfter";
        let prepared = prepare_reply_markdown(body);
        assert!(prepared.contains("```mermaid\n"));
        assert!(can_draw("graph LR\n  A --> B\n"));

        let bad = "```mermaid\narchitecture-beta\n  service todo(server)[Todo]\n```\n";
        let prepared = prepare_reply_markdown(bad);
        assert!(prepared.contains("<!--locust-diagram-undrawn:"));
        let (clean, markers) = take_undrawn_markers(&prepared);
        assert!(!clean.contains("<!--locust-diagram-undrawn:"));
        assert_eq!(
            markers.get(&0).map(String::as_str),
            Some(DIAGRAM_UNDRAWN)
        );
        assert_eq!(
            not_drawn_caption(DIAGRAM_UNDRAWN),
            "Not drawn as a diagram (Locust could not draw it). Its text is above, as written."
        );
    }

    #[test]
    fn literal_markdown_examples_are_not_diagram_fences() {
        for outer in ["````", "~~~~"] {
            let example = format!("{outer}markdown\n```mmd\ngraph LR\n  A --> B\n```\n{outer}\n");
            assert_eq!(prepare_reply_markdown(&example), example);
            let open = format!("{outer}markdown\n```mmd\ngraph LR\n  A --> B\n```\n");
            assert_eq!(prepare_reply_markdown(&open), open);
            let real = "\n```mmd\ngraph LR\n  A --> B\n```\n";
            let prepared = prepare_reply_markdown(&format!("{example}{real}"));
            assert_eq!(prepared, format!("{example}{}", real.replacen("```mmd", "```mermaid", 1)));
        }
    }

    #[test]
    fn a_rejected_known_diagram_preserves_source_and_reports_its_line() {
        let body = "```mermaid\n%% comment\ngraph TD\n  A -->> ??\n```\n";
        let (clean, markers) = take_undrawn_markers(&prepare_reply_markdown(body));
        assert!(clean.contains("%% comment\ngraph TD\n  A -->> ??\n"));
        assert_eq!(markers.get(&0).map(String::as_str), Some("Line 3: could not read ‘A --›› ??’"));
    }

    #[test]
    fn flowchart_is_supported_by_rune_mermaid() {
        assert!(can_draw("graph LR\n  A[Push] --> B[Tests]\n"));
        assert!(!can_draw("architecture-beta\n  service todo(server)[Todo]\n"));
    }

    #[test]
    fn reply_diagram_words_match_electron() {
        assert_eq!(TAB_DIAGRAM, "Diagram");
        assert_eq!(TAB_CODE, "Code");
        assert_eq!(WAITING, "Drawing the diagram…");
        assert_eq!(TABS_ARIA, "Show the diagram or its text");
        assert_eq!(DIAGRAM_UNDRAWN, "Locust could not draw it");
    }
}

#[cfg(test)]
mod caption_index_tests {
    #[test]
    fn an_undrawable_diagram_after_a_drawn_one_keeps_its_caption_on_its_own_fence() {
        let body = "Here is how a deploy runs:\n\n```mermaid\ngraph LR\n  A[Push] --> B[Tests]\n```\n\nStaging goes first.\n\n```mermaid\narchitecture-beta\n  service todo(server)[Todo]\n```\n";
        let prepared = super::prepare_reply_markdown(body);
        let (clean, markers) = super::take_undrawn_markers(&prepared);
        assert!(!clean.contains("```Mermaid") && !clean.contains("```mermaid\narchitecture-beta"), "{clean}");
        assert_eq!(markers.keys().copied().collect::<Vec<_>>(), vec![1], "{markers:?}");
    }
}

#[cfg(test)]
#[path = "diagram_drawn_tests.rs"]
mod diagram_drawn_tests;

#[cfg(test)]
#[path = "diagram_shown_tests.rs"]
mod diagram_shown_tests;

#[cfg(test)]
#[path = "diagram_fallback_window_tests.rs"]
mod diagram_fallback_window_tests;

/// The same DiagramPaint that MarkdownStyle::neutral builds
/// (rune-kit markdown/style.rs:308–323), with reply_style's sole diagram
/// override (reply_actions.rs:1601). Kept here because Rune Kit's private
/// DiagramPaint cannot be accessed by the app. A painted comparison test
/// checks the two roads in both themes.
fn browser_diagram_paint(dark:bool)->rune_mermaid::DiagramStyle{
    let k=rune_kit::Kit::neutral(dark);
    let c=&k.c;
    let p=crate::Palette::new(dark);
    let t=crate::look::tokens(dark);
    let mut s=rune_mermaid::DiagramStyle::neutral(dark).min_scale(0.6);
    s.text=c.text_base;
    s.muted=c.text_muted;
    s.node_fill=c.layer_01;
    s.node_border=k.alpha(c.text_base,0.2);
    s.line=k.alpha(c.text_base,0.42);
    s.surface=t.color("bg-raised");
    s.surface_border=t.color("border-card");
    s.cluster_fill=p.text.alpha(if dark{0.04}else{0.025});
    s.note_fill=c.warning.bg;
    s.note_border=c.warning.border;
    s.font=rune::TextStyle{size:crate::look::type_::REPLY_DIAGRAM.size,line_height:crate::look::type_::REPLY_DIAGRAM.line_height,..k.ty.body};
    s.max_width=680.0;
    s
}

/// Electron main/index.ts:6973–6976, main/diagrams.ts:15–34,
/// shared/diagram.ts:23–71. The browser supplies source only; the real
/// settled reply scene and the window's last actual theme supply the rest.
pub(super) fn browser_picture(args:&[locust_core::desk_host::DeskValue],dark:Option<bool>)->locust_core::desk_host::DeskValue{
    use locust_core::desk_host::DeskValue;
    use serde_json::json;
    let fail=|message:&str|DeskValue::Json(json!({"ok":false,"message":message}));
    let [DeskValue::Json(serde_json::Value::String(source))]=args else{return fail("there was no diagram to draw");};
    if source.trim().is_empty()||source.len()>MAX_DIAGRAM_CHARS{
        return fail("it is not a diagram Locust draws");
    }
    let Some(dark)=dark else{return DeskValue::Json(json!({"ok":false,"message":DIAGRAM_UNDRAWN,"again":true}));};
    let paint=browser_diagram_paint(dark);
    let Some(picture)=rune_mermaid::picture(source,&paint) else {
        return fail(&reason_of(rune_kit::mermaid::unreadable_reason(source).as_deref().unwrap_or(DIAGRAM_UNDRAWN)));
    };
    let mut response=json!({"ok":true,"svg":picture.svg,"width":picture.width,"height":picture.height,"kind":picture.kind});
    if let Some(title)=picture.title.filter(|s|!s.is_empty()){response["title"]=json!(title);}
    DeskValue::Json(response)
}


#[cfg(test)]
#[test]
fn job224_c_export_and_card_use_the_same_mounted_theme() {
    for dark in [false,true] {
        let scene = "flowchart TD\n subgraph Group\n A[Begin] -->|Pass| B[Finish]\n end";
        let mut native=rune::Runtime::new((scene,dark), |(scene,dark),_| {
            rune_kit::mermaid::render(scene,&crate::reply_actions::reply_style(&crate::Palette::new(*dark),"normal")).unwrap()
        },(800.0,600.0),rune::Env::new(dark,1.0));
        let mut export=rune::Runtime::new((scene,dark), |(scene,dark),_| {
            rune_mermaid::render(scene,&browser_diagram_paint(*dark)).unwrap()
        },(800.0,600.0),rune::Env::new(dark,1.0));
        native.frame(0.0);export.frame(0.0);
        let paint=|e:rune::ElementInfo|(e.key,e.rect,e.text,e.fill,e.border,e.border_width,e.text_color);
        let native=native.elements().into_iter().map(paint).collect::<Vec<_>>();
        let export=export.elements().into_iter().map(paint).collect::<Vec<_>>();
        assert!(native.iter().any(|e|e.2.as_deref()==Some("Begin")));
        assert_eq!(export,native);
    }
}
