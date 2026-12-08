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
fn a_finished_replys_code_reaches_the_window_with_electrons_keyword_function_and_number_inks() {
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            expect(&reply_code_glyphs("const", dark, false, "ts", smoothing), css_ink("token-keyword", dark), "keyword");
            let call = reply_code_glyphs("pick(10)", dark, false, "ts", smoothing);
            expect(&call[..4], css_ink("token-function", dark), "function");
            expect(&call[5..7], css_ink("token-constant", dark), "number");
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

// case: codeColors.ts:26–27,59–63,140–143 and shell.css:1552, the TypeScript grammar scopes a built-in type as a constant.
#[test]
fn typescript_builtin_types_are_amber_in_the_drawn_reply() {
    for dark in [true, false] {
        let declaration = reply_code_glyphs("type Size = number", dark, false, "ts", FontSmoothing::default());
        expect(&declaration[declaration.len() - "number".len()..], css_ink("token-constant", dark), "built-in number type");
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
