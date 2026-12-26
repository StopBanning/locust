//! Electron's `code-in-a-reply-is-coloured.test.tsx` (cases 1, 3, 4, 5 on `reply_actions::highlight_reply_code`
//! and `rune_kit::syntax::highlight`), with Electron's exact values.
//! Note: `rune_kit::syntax` does not carry `ps1` fences, unlike Electron's Shiki.
use crate::reply_actions::{highlight_reply_code, language_of_path};

// case: knows an opened file’s language by its name
#[test]
fn reply_actions_knows_an_opened_files_language_by_its_name() {
    assert_eq!(language_of_path(r"C:\work\shop\cart.py").as_deref(), Some("py"));
    assert_eq!(language_of_path("src/App.TSX").as_deref(), Some("tsx"));
    assert_eq!(language_of_path("deploy/Dockerfile").as_deref(), Some("dockerfile"));
    assert_eq!(language_of_path("notes.txt"), None);
    assert_eq!(language_of_path(".env"), None);
    assert_eq!(language_of_path(".ts"), None);
    assert_eq!(language_of_path("README"), None);
}

#[test]
fn knows_a_fence_by_the_words_people_write_on_it() {
    assert!(!highlight_reply_code(false, Some("ts"), "const x = 1;").is_empty());
    assert!(!highlight_reply_code(false, Some("Python"), "def f(): pass").is_empty());
    assert!(!highlight_reply_code(false, Some("bash"), "echo hi").is_empty());
    assert!(highlight_reply_code(false, Some("brainfudge"), "++++").is_empty());
    assert!(highlight_reply_code(false, None, "const x = 1;").is_empty());
}

#[test]
fn is_coloured_and_keeps_every_character() {
    let code = "const total = items.reduce((sum, item) => sum + item.price, 0) // the cart\nexport default \"done\"";
    let spans = highlight_reply_code(false, Some("ts"), code);
    assert!(!spans.is_empty());
    for (range, _) in spans {
        assert!(code.get(range).is_some());
    }
}

#[test]
fn stays_plain_in_a_language_it_does_not_carry_or_when_too_large() {
    assert!(highlight_reply_code(false, Some("brainfudge"), "++++[>++<-]").is_empty());
    let too_large = "x".repeat(60_001);
    assert!(highlight_reply_code(false, Some("ts"), &too_large).is_empty());
}

// case: draws plain first, and coloured at once when it was coloured before; never while it is being written
#[test]
fn reply_actions_never_colours_while_it_is_being_written() {
    let code = "def total(items):\n    return sum(items)";
    assert!(highlight_reply_code(true, Some("py"), code).is_empty());
    let spans = highlight_reply_code(false, Some("py"), code);
    assert!(!spans.is_empty());
    assert_eq!(highlight_reply_code(false, Some("py"), code), spans);
}

// ColouredCode.tsx:12–29, codeColors.ts:25–57 and :60–112. The reply
// callback is also called by file_code_view::code_view; a declared grammar
// must actually colour a language-specific word, not merely name the file.
#[test]
fn job230_new_grammar_names_and_aliases_colour_real_reply_code() {
    use rune_kit::syntax::{Paint, Syntax, known};
    let fixtures = [
        (&["c", "h"][..], "int main(void) { return 1; }", "return", Syntax::Keyword),
        (&["cpp", "c++", "cc", "hpp"][..], "constexpr int n = 2;", "constexpr", Syntax::Keyword),
        (&["csharp", "cs", "c#"][..], "using System; record Item(string name);", "record", Syntax::Keyword),
        (&["java"][..], "public class Paper { int read() { return 1; } }", "public", Syntax::Keyword),
        (&["kotlin", "kt"][..], "suspend fun work() { val n = 2 }", "suspend", Syntax::Keyword),
        (&["toml"][..], "name = 'paper'\nactive = true", "'paper'", Syntax::String),
        (&["ini", "cfg", "conf"][..], "[core]\neditor = vim", "vim", Syntax::String),
        (&["dockerfile", "docker"][..], "FROM alpine:3\nRUN echo done", "FROM", Syntax::Keyword),
        (&["powershell", "ps1", "pwsh", "ps"][..], "Get-Item -Path 'somewhere'", "Get-Item", Syntax::Function),
        (&["markdown", "md"][..], "# Heading\n- list", "# Heading", Syntax::Keyword),
        (&["php"][..], "$item = new Item();", "$item", Syntax::Property),
        (&["ruby", "rb"][..], "def save(item)\n  @item = item\nend", "@item", Syntax::Property),
        (&["lua"][..], "local s = [=[text]=]", "local", Syntax::Keyword),
        (&["bat", "cmd", "batch"][..], "echo %USERPROFILE%", "%USERPROFILE%", Syntax::Property),
        (&["shellscript", "console"][..], "echo done", "echo", Syntax::Function),
    ];
    for (aliases, source, word, kind) in fixtures {
        for alias in aliases {
            assert!(known(alias), "the shared scanner recognizes {alias}");
            let actual = highlight_reply_code(false, Some(alias), source);
            assert!(actual.iter().any(|(range, paint)| &source[range.clone()] == word && *paint == Paint::Kind(kind)), "{alias}: {actual:?}");
            assert_eq!(actual, highlight_reply_code(false, Some(&format!(" {alias} ")), source));
            assert!(highlight_reply_code(true, Some(alias), source).is_empty(), "{alias}: live reply remains plain");
            let path = format!("made-up.{alias}");
            assert_eq!(language_of_path(&path).as_deref(), Some(*alias));
            assert!(actual.windows(2).all(|w| w[0].0.end <= w[1].0.start));
        }
    }
    for unsupported in ["brainfudge"] {
        assert!(highlight_reply_code(false, Some(unsupported), "if x = 'y' # note").is_empty(), "do not pretend to know {unsupported}");
    }
}

#[test]
fn job230_large_new_grammar_blocks_keep_the_existing_plain_limit() {
    let code = "constexpr int answer = 42;\n".repeat(3000);
    assert!(code.encode_utf16().count() > 60_000);
    assert!(highlight_reply_code(false, Some("cpp"), &code).is_empty());
}

// Pinned Shiki codeColors.ts:25–57,134–143; shell.css:1549–1561.
// These scopes were observed in the original 31-language corpus, not
// inferred from a compiler's notion of keyword. Use the real reply entry.
fn measured_scope(language:&str,source:&str,word:&str,expected:Option<rune_kit::syntax::Syntax>) {
    use rune_kit::syntax::Paint;
    let at=source.find(word).expect("the authored word");
    let tokens=highlight_reply_code(false,Some(language),source);
    assert!(tokens.windows(2).all(|w|w[0].0.end<=w[1].0.start));
    assert!(tokens.iter().all(|(range,_)|source.get(range.clone()).is_some()));
    for byte in at..at+word.len() {
        assert_eq!(tokens.iter().find(|(r,_)|r.contains(&byte)).map(|(_,p)|*p),
            expected.map(Paint::Kind),"{language}: {word:?}, byte {byte}");
    }
}
#[test]
fn job239_markup_tags_and_attributes_use_source_scopes() {
    use rune_kit::syntax::Syntax::*;
    for language in ["html","htm","xml","svg"] {
        let example=r#"<task name="paper">ok</task>"#;
        measured_scope(language,example,"task",Some(String));
        measured_scope(language,example,"name",Some(Function));
        measured_scope(language,example,"<",None);
        measured_scope(language,example,">",None);
        measured_scope(language,example,"=",if matches!(language,"xml"|"svg"){None}else{Some(Keyword)});
        measured_scope(language,example,"\"paper\"",Some(String));
    }
}
#[test]
fn job239_diff_header_paths_have_the_change_inks_and_other_metadata_is_plain() {
    use rune_kit::syntax::Syntax::*;
    let source="diff --git a/report b/report\n@@ -1 +1 @@\n--- a/old\n+++ b/new\n-old\n+new";
    for language in ["diff","patch"] {
        measured_scope(language,source,"diff --git a/report b/report",None);
        measured_scope(language,source,"@@ -1 +1 @@",None);
        measured_scope(language,source,"--- a/old",Some(Deleted));
        measured_scope(language,source,"+++ b/new",Some(Inserted));
        measured_scope(language,source,"\n",None);
        measured_scope(language,"-old","-old",Some(Deleted));
        measured_scope(language,"+new","+new",Some(Inserted));
    }
}

#[test]
fn job239_diff_context_separators_plain_comments_and_crlf_ranges() {
    use rune_kit::syntax::{Paint,Syntax::*};
    // Direct pinned Shiki diff grammar scope examples, including the
    // hunk range that is not a deletion just because it begins with '-'.
    let rows=[
        ("---",None),("+++",Some(Inserted)),("--- 1,2 ----",None),
        ("--- old path",Some(Deleted)),("+++ new path",Some(Inserted)),
        ("-",Some(Deleted)),("+",Some(Inserted)),(" context",None),
        ("< old",Some(Deleted)),("> new",Some(Inserted)),("<word",None),(">word",None),("# comment",Some(Comment)),
        ("@@ -1 +1 @@",None),("\\ No newline at end of file",None),
        ("*** 1,2 ****",None),("*** old path",Some(Deleted)),("*** ",None),
        ("--- old ----",None),("--- x ---- no",Some(Deleted)),("--- ----",Some(Deleted)),
        ("+ café",Some(Inserted)),("--- café",Some(Deleted)),
    ];
    let text=rows.iter().map(|(line,_)|*line).collect::<Vec<_>>().join("\r\n");
    for alias in ["diff","patch"] {
        let actual=highlight_reply_code(false,Some(alias),&text);
        let mut at=0;
        let mut expected=Vec::new();
        for (line,kind) in rows {
            if let Some(kind)=kind {expected.push((at..at+line.len(),Paint::Kind(kind)));}
            at+=line.len()+2;
        }
        assert_eq!(actual,expected,"{alias}: exact UTF-8 byte ranges; CR/LF plain");
    }
}
#[test]
fn job239_diff_source_keeps_both_existing_scanner_bounds() {
    let dense="+\n".repeat(9000);
    let spans=highlight_reply_code(false,Some("diff"),&dense);
    assert_eq!(spans.len(),8192,"same token cap as other scanners");
    let wide=format!("+{}\n","x".repeat(78)).repeat(500);
    let spans=highlight_reply_code(false,Some("diff"),&wide);
    assert!(!spans.is_empty());
    assert_eq!(spans.last().unwrap().0.end,wide.as_bytes()[..32768].iter().rposition(|&b|b==b'\n').unwrap());
    assert!(highlight_reply_code(false,Some("diff"),&"+\n".repeat(30001)).is_empty(),"same UTF-16 ceiling");
}
