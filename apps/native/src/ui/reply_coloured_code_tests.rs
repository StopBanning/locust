//! Sample paint from the production reply, not just the highlighter's token names.

use super::*;
use rune::{Env, FontSmoothing, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn css_ink(name: &str, dark: bool) -> Color {
    let key = SHELL.split_once(&format!("--shiki-{name}: var(--lc-")).unwrap().1.split(')').next().unwrap();
    let (dark_css, light_css) = TOKENS.split_once(":root[data-theme='light'] {").unwrap();
    let appearance = if dark { dark_css } else { light_css };
    let value = appearance.split_once(&format!("--lc-{key}: ")).unwrap().1.split(';').next().unwrap();
    color(value)
}

fn own_ink(on_dark: &str, on_light: &str, dark: bool) -> Color {
    color(if dark { on_dark } else { on_light })
}

fn reply_code_glyphs(line: &str, dark: bool, live: bool, language: &str, smoothing: FontSmoothing) -> Vec<[f32; 4]> {
    let body = format!("\x60\x60\x60{language}\n{line}\n\x60\x60\x60");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(
        (State::default(), body, live),
        |(s, body, live), cx| reply_in_thread(s, body, *live, false, &Palette::new(cx.system_dark())),
        (720.0, 400.0), Env::new(dark, 1.0), fonts,
    );
    rt.frame(0.0);
    rt.frame(0.016);
    let [x, y, w, h] = rt.elements().into_iter()
        .find(|e| e.text.as_deref().is_some_and(|s| s.trim_end() == line))
        .unwrap_or_else(|| panic!("no code line {line:?} rendered: {:?}", rt.elements()))
        .rect;
    let mut glyphs: Vec<_> = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
        && i.rect[0] + i.rect[2] * 0.5 >= x && i.rect[0] + i.rect[2] * 0.5 < x + w
        && i.rect[1] + i.rect[3] * 0.5 >= y && i.rect[1] + i.rect[3] * 0.5 < y + h).collect();
    glyphs.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    assert_eq!(glyphs.len(), line.chars().filter(|c| !c.is_whitespace()).count(), "{line}: actual painted code glyphs");
    glyphs.into_iter().map(|i| i.fill).collect()
}

fn expect(glyphs: &[[f32; 4]], want: Color, label: &str) {
    let colors = [want.premul(1.0), want.premul_srgb(1.0)];
    assert!(!glyphs.is_empty(), "{label} was not drawn");
    assert!(glyphs.iter().all(|got| colors.iter().any(|ink| ink.iter().zip(got).all(|(w, g)| (w - g).abs() < 2e-3))),
        "{label} expected {want:?} but painted {glyphs:?}");
}

// case: ColouredCode.tsx and shell.css:1544–1561, a reply uses the same locust Shiki tokens as a file's diff.
#[test]
fn a_finished_replys_code_reaches_the_window_with_its_keyword_function_and_number_inks() {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            expect(&reply_code_glyphs("const", dark, false, "ts", smoothing), css_ink("token-keyword", dark), "keyword");
            let call = reply_code_glyphs("pick(10)", dark, false, "ts", smoothing);
            expect(&call[..4], css_ink("token-function", dark), "function");
            // KNOWN-DIFFERENCES, 23 Dec: teal, where Electron has amber.
            expect(&call[5..7], own_ink("#74d3cf", "#075f5d", dark), "number");
        }
    }
}

#[test]
fn a_finished_replys_comments_and_strings_use_the_shiki_css_inks() {
    for dark in [true, false] {
        expect(&reply_code_glyphs("// note", dark, false, "ts", FontSmoothing::default()),
            css_ink("token-comment", dark), "comment");
        expect(&reply_code_glyphs("\"date\"", dark, false, "ts", FontSmoothing::default()),
            css_ink("token-string-expression", dark), "string");
    }
}

// KNOWN-DIFFERENCES, 23 Dec: a type has an orange of its own, built in or named; Electron's grammar scopes a built-in
// one as a constant (codeColors.ts:26–27,59–63,140–143).
#[test]
fn types_are_orange_in_the_drawn_reply() {
    for dark in [true, false] {
        let declaration = reply_code_glyphs("type Size = number", dark, false, "ts", FontSmoothing::default());
        let orange = own_ink("#f0a875", "#8f3f0c", dark);
        expect(&declaration[declaration.len() - "number".len()..], orange, "built-in number type");
        expect(&declaration[4..8], orange, "the type it names");
    }
}

#[test]
fn a_live_replys_known_code_and_a_finished_replys_unknown_fence_use_foreground_ink() {
    for dark in [true, false] {
        for (live, lang) in [(true, "ts"), (false, "brainfudge")] {
            let ink = css_ink("foreground", dark);
            expect(&reply_code_glyphs("const", dark, live, lang, FontSmoothing::default()), ink,
                if live { "live keyword stays plain" } else { "unknown grammar stays plain" });
        }
    }
}

// Rooms, Quick Ask and the activity drawer draw their Markdown with the app's own style: the same colours as a reply.
#[test]
fn markdown_outside_the_thread_colours_code_as_a_reply_does() {
    use rune_kit::syntax::Syntax;
    for dark in [true, false] {
        let p = Palette::new(dark);
        let code = "let total: Bool = true";
        let drawn = |style: MarkdownStyle| {
            let body = format!("\x60\x60\x60swift\n{code}\n\x60\x60\x60");
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            let mut rt = Runtime::with_text((body, style), |(body, style), _| rune_kit::Markdown::new(body.as_str()).render(style),
                (720.0, 400.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            rt.frame(0.016);
            rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).map(|i| i.fill).collect::<Vec<_>>()
        };
        let room = drawn(markdown_style(&p));
        for kind in [Syntax::Keyword, Syntax::Type, Syntax::Number] {
            let ink = crate::look::code_ink::code_ink(dark, kind).unwrap();
            assert!(room.iter().any(|got| [ink.premul(1.0), ink.premul_srgb(1.0)].iter()
                .any(|want| want.iter().zip(got).all(|(w, g)| (w - g).abs() < 2e-3))), "{kind:?}, dark={dark}");
        }
    }
}

// ColouredCode.tsx:12–30: while arriving, the original text is plain;
// after the fence settles, the same glyphs get their colours. Exercise
// every tenth authored character in three real reply fences, not a
// saved token count. Each test window holds one actual runtime.
#[test]
fn job239_three_streamed_code_fences_keep_the_words_and_positions_when_colour_arrives() {
    for (lang,source) in [
        ("typescript","const total = sum(items.map(item => item.price));"),
        ("python","def total(items): return sum(item.price for item in items)"),
        ("shellscript",r#"printf '%s\n' "$root" | sort -u"#),
    ] {job239_stream_one_code_fence(lang,source);}
}
#[inline(never)]
fn job239_stream_one_code_fence(lang:&str,source:&str) {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut s=State::default();
    s.draft.replace_text(format!("```{lang}\n"));
    // The held fixture's input is the reply body, not a real composer;
    // actual reply_in_thread is the same renderer as a live ledger row.
    s.demo=true;
    let mut rt=Box::new(Runtime::with_text(s,|s,_|reply_in_thread(s,&s.draft.text,s.demo,false,&Palette::new(true)),
        (800.0,400.0),Env::new(true,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    let foreground=css_ink("foreground",true);
    let mut boundaries:Vec<_>=source.char_indices().enumerate().filter_map(|(n,(at,_))|(n>0&&n%10==0).then_some(at)).collect();
    boundaries.push(source.len());
    for end in boundaries {
        let prefix=&source[..end];
        rt.update(|s,_|s.draft.replace_text(format!("```{lang}\n{prefix}")));
        rt.settle_all();rt.frame(0.016);
        let (_,glyphs)=job239_drawn_code(&rt,lang,prefix);
        expect(&glyphs.iter().map(|g|g.1).collect::<Vec<_>>(),foreground,"live streamed code");
        assert!(highlight_reply_code(true,Some(lang),prefix).is_empty());
    }
    rt.update(|s,_|s.draft.replace_text(format!("```{lang}\n{source}\n```")));
    rt.settle_all();rt.frame(0.016);
    let (before,bare)=job239_drawn_code(&rt,lang,source);
    expect(&bare.iter().map(|g|g.1).collect::<Vec<_>>(),foreground,"a closed fence in a live reply is still plain");
    rt.update(|s,_|{s.demo=false;});
    rt.settle_all();rt.frame(0.016);
    let (after,colored)=job239_drawn_code(&rt,lang,source);
    assert_eq!(before,after,"{lang} source glyph box stays put");
    assert_eq!(bare.iter().map(|g|g.0).collect::<Vec<_>>(),colored.iter().map(|g|g.0).collect::<Vec<_>>(),"{lang}: no glyph moves on colouring");
    assert_ne!(bare.iter().map(|g|g.1).collect::<Vec<_>>(),colored.iter().map(|g|g.1).collect::<Vec<_>>(),"{lang}: colours arrive on completion");
}

fn job239_drawn_code(rt:&Runtime<State>,lang:&str,words:&str)->([f32;4],Vec<([f32;4],[f32;4])>) {
        let e=rt.elements().into_iter().find(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.trim_end()==words.trim_end()))
            .unwrap_or_else(||panic!("{lang}: missing streamed {words:?}"));
        let [x,y,w,h]=e.rect;
        let mut glyphs:Vec<_>=rt.instances.iter().filter(|i|i.params[1]==rune::render::KIND_GLYPH
            &&i.rect[0]+i.rect[2]*0.5>=x&&i.rect[0]+i.rect[2]*0.5<x+w
            &&i.rect[1]+i.rect[3]*0.5>=y&&i.rect[1]+i.rect[3]*0.5<y+h)
            .map(|i|(i.rect,i.fill)).collect();
        glyphs.sort_by(|a,b|a.0[0].total_cmp(&b.0[0]));
        assert_eq!(glyphs.len(),words.chars().filter(|c|!c.is_whitespace()).count(),"actual glyph count {lang}: {words}");
        (e.rect,glyphs)
}

// Also seed the cache with a *finished* block first. A subsequent live
// reply with identical words must not borrow a settled scope answer.
#[test]
fn job239_finished_fence_does_not_colour_the_same_words_while_live() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let lang="typescript";
    let source="const kept = sum([4, 8]);";
    let mut s=State::default();
    s.draft.replace_text(format!("```{lang}\n{source}\n```"));
    s.demo=false;
    let mut rt=Box::new(Runtime::with_text(s,|s,_|reply_in_thread(s,&s.draft.text,s.demo,false,&Palette::new(true)),
        (800.0,400.0),Env::new(true,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);rt.settle_all();rt.frame(0.016);
    let (before,colored)=job239_drawn_code(&rt,lang,source);
    expect(&colored[..5].iter().map(|g|g.1).collect::<Vec<_>>(),css_ink("token-keyword",true),"finished keyword");
    rt.update(|s,_|s.demo=true);rt.settle_all();rt.frame(0.016);
    let (after,bare)=job239_drawn_code(&rt,lang,source);
    assert_eq!(before,after,"same source box stays put");
    assert_eq!(colored.iter().map(|g|g.0).collect::<Vec<_>>(),bare.iter().map(|g|g.0).collect::<Vec<_>>());
    expect(&bare.iter().map(|g|g.1).collect::<Vec<_>>(),css_ink("foreground",true),"a new live block cannot inherit finished ink");
}

#[test]
fn job239_xml_tag_attributes_and_diff_headers_paint_the_actual_fences() {
    for dark in [true,false] {
        let xml = r#"<task name="paper">"#;
        let actual = reply_code_glyphs(xml,dark,false,"xml",FontSmoothing::default());
        expect(&actual[..1],css_ink("foreground",dark),"XML tag opening");
        expect(&actual[1..5],css_ink("token-string",dark),"XML tag name");
        expect(&actual[5..9],css_ink("token-function",dark),"XML attribute");
        expect(&actual[9..10],css_ink("foreground",dark),"XML assignment");
        expect(&actual[10..17],css_ink("token-string",dark),"XML attribute value");
        expect(&actual[17..],css_ink("foreground",dark),"XML tag closing");
        for (line,role) in [("--- a/old","token-deleted"),("+++ b/new","token-inserted"),("@@ -1 +1 @@","foreground")] {
            expect(&reply_code_glyphs(line,dark,false,"diff",FontSmoothing::default()),css_ink(role,dark),line);
        }
    }
}

// codeColors.ts:25–57 and :108–115: all 31 pinned named grammars reach
// the production reply painter. This is a lexical witness per grammar,
// not a claim that every TextMate scope in Shiki matches our scanner.
#[test]
fn job244_every_pinned_named_grammar_paints_one_representative_fence() {
    let examples = [
        ("typescript", "// note"), ("tsx", "// note"),
        ("javascript", "// note"), ("jsx", "// note"),
        ("json", "\"note\""), ("jsonc", "// note"),
        ("python", "# note"), ("shellscript", "# note"),
        ("powershell", "# note"), ("bat", "REM note"),
        ("css", "/* note */"), ("html", "<!-- note -->"),
        ("markdown", "# Note"), ("yaml", "# note"),
        ("toml", "# note"), ("rust", "// note"),
        ("go", "// note"), ("java", "// note"),
        ("kotlin", "// note"), ("swift", "// note"),
        ("c", "// note"), ("cpp", "// note"),
        ("csharp", "// note"), ("ruby", "# note"),
        ("php", "# note"), ("sql", "-- note"),
        ("diff", "+note"), ("xml", "<!-- note -->"),
        ("dockerfile", "# note"), ("ini", "; note"),
        ("lua", "-- note"),
    ];
    for dark in [true, false] {
        let plain = css_ink("foreground", dark);
        let foreground = [plain.premul(1.0), plain.premul_srgb(1.0)];
        for (grammar, line) in examples {
            let glyphs = reply_code_glyphs(line, dark, false, grammar, FontSmoothing::default());
            assert!(glyphs.iter().any(|got| !foreground.iter().any(|ink|
                ink.iter().zip(got).all(|(w, g)| (w - g).abs() < 2e-3))),
                "{grammar} fell back to plain text: {line:?}");
        }
    }
}
