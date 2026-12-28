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

// Exact, original 31-language corpus and Shiki 4.4.3's actual answer from
// Electron 3f8b2e0b2 (codeColors.ts:25–57,60–96,134–143,158–181;
// shell.css:1549–1561; tokens.css dark/light palette). Compare ink, not
// syntax names, since some names have the same ink and Native's two
// deliberate Type/Number colours differ. Floors are measured strict
// agreement, not an invented expectation of perfect classification.
#[test]
fn job239_all_original_grammars_keep_the_measured_strict_ink_agreement() {
    use crate::look::{code_ink::code_theme,parse_color,tokens};
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/look/code_ink_fixtures/oracle.json");
    let fixture=std::fs::read_to_string(path).expect("missing original grammar fixture");
    let oracle:serde_json::Value=serde_json::from_str(&fixture).expect("unreadable original grammar fixture");
    assert_eq!(oracle["commit"],"3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f");
    assert_eq!(oracle["shiki"],"4.4.3");
    let rows=oracle["languages"].as_array().unwrap();
    // language, visible characters, strict visible, all characters,
    // strict all. Three improved grammars use measured *after* counts.
    let floors=[
        ("typescript",749,350,901,501),("tsx",691,293,907,509),
        ("javascript",701,429,860,587),("jsx",724,350,945,571),
        ("json",345,309,509,473),("jsonc",395,359,571,535),
        ("python",568,371,741,541),("shellscript",485,323,623,456),
        ("powershell",521,313,759,551),("bat",423,211,541,329),
        ("css",506,104,626,213),("html",535,481,678,624),
        ("markdown",346,230,439,316),("yaml",361,144,509,268),
        ("toml",320,219,394,291),("rust",601,318,781,498),
        ("go",454,293,646,485),("java",581,318,869,601),
        ("kotlin",524,312,714,499),("swift",504,293,669,441),
        ("c",520,317,711,503),("cpp",465,302,650,487),
        ("csharp",535,250,757,468),("ruby",446,241,549,344),
        ("php",550,358,737,512),("sql",473,355,615,492),
        ("diff",401,401,474,474),("xml",522,522,693,688),
        ("dockerfile",640,327,743,413),("ini",307,50,381,124),
        ("lua",506,398,717,607),
    ];
    assert_eq!(rows.len(),floors.len());
    let mut aliases=0;
    for (row,(language,visible,min_visible,all,min_all)) in rows.iter().zip(floors) {
        assert_eq!(row["language"].as_str(),Some(language));
        let lines=row["lines"].as_array().unwrap();
        // Source is reconstructed from every exact authored oracle span.
        let mut source=String::new();
        let mut expected_roles=Vec::new();
        for (index,line) in lines.iter().enumerate() {
            if index!=0 {source.push('\n');expected_roles.push("--shiki-foreground");}
            for token in line.as_array().unwrap() {
                let word=token["content"].as_str().unwrap();
                let role=token["color"].as_str()
                    .map(|s|s.strip_prefix("var(").unwrap().strip_suffix(')').unwrap())
                    .unwrap_or("--shiki-foreground");
                source.push_str(word);
                expected_roles.extend(std::iter::repeat_n(role,word.chars().count()));
            }
        }
        assert_eq!(source.chars().count(),all);
        assert_eq!(source.chars().filter(|c|!c.is_whitespace()).count(),visible);
        let actual=highlight_reply_code(false,Some(language),&source);
        assert!(actual.windows(2).all(|w|w[0].0.end<=w[1].0.start));
        assert!(actual.iter().all(|(range,_)|source.get(range.clone()).is_some()));
        for alias in row["aliases"].as_array().unwrap() {
            let alias=alias.as_str().unwrap();
            assert_eq!(highlight_reply_code(false,Some(alias),&source),actual,"{language} alias {alias}");
            assert_eq!(highlight_reply_code(false,Some(&format!(" {alias} ")),&source),actual,"trimmed {alias}");
            aliases+=1;
        }
        for dark in [true,false] {
            let appearance=if dark {"dark"} else {"light"};
            let plain=tokens(dark).color("text-secondary");
            let theme=code_theme(dark,plain);
            let mut visible_same=0;
            let mut all_same=0;
            let mut next=actual.iter().peekable();
            for ((at,c),role) in source.char_indices().zip(&expected_roles) {
                while next.peek().is_some_and(|(r,_)|r.end<=at) {next.next();}
                let ink=next.peek().filter(|(r,_)|r.contains(&at)).map(|(_,p)|theme.paint(*p)).unwrap_or(plain);
                let wanted=parse_color(oracle["themeMap"][*role][appearance].as_str().unwrap()).unwrap();
                if ink==wanted {all_same+=1;if !c.is_whitespace(){visible_same+=1;}}
            }
            if matches!(language,"html"|"xml"|"diff") {
                assert_eq!((visible_same,all_same),(min_visible,min_all),"{language} measured corrected strict score, {appearance}");
            } else {
                assert!(visible_same>=min_visible&&all_same>=min_all,
                    "{language} {appearance} regressed: visible {visible_same}/{visible}, all {all_same}/{all}; floors {min_visible}/{min_all}");
            }
        }
    }
    assert_eq!(aliases,35);
}

#[test]
fn job239_every_original_stream_prefix_is_plain_while_live() {
    // ColouredCode.tsx:12–30 keeps the entire arriving block plain. The
    // actual completed-prefix ink comparison is a separate oracle table;
    // do not pretend a live prefix has the settled scope.
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/look/code_ink_fixtures/streaming.json");
    let words=std::fs::read_to_string(path).expect("missing original streaming fixture");
    let fixture:serde_json::Value=serde_json::from_str(&words).expect("unreadable original streaming fixture");
    assert_eq!(fixture["commit"],"3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f");
    assert_eq!(fixture["shiki"],"4.4.3");
    let rows=fixture["streaming"].as_array().unwrap();
    assert_eq!(rows.len(),3);
    let mut total=0;
    for (row,(language,expected_count)) in rows.iter().zip([("typescript",91),("python",75),("shellscript",63)]) {
        assert_eq!(row["language"],language);
        let prefixes=row["prefixes"].as_array().unwrap();
        assert_eq!(prefixes.len(),expected_count);
        let mut previous=String::new();
        for (i,prefix) in prefixes.iter().enumerate() {
            let text=prefix["lines"].as_array().unwrap().iter().map(|line|
                line.as_array().unwrap().iter().map(|token|token["content"].as_str().unwrap()).collect::<String>()
            ).collect::<Vec<_>>().join("\n");
            let count=prefix["count"].as_u64().unwrap() as usize;
            assert_eq!(text.chars().count(),count);
            assert!(text.starts_with(&previous));
            if i+1!=prefixes.len(){assert_eq!(count,(i+1)*10);}
            assert!(highlight_reply_code(true,Some(language),&text).is_empty(),"{language} prefix {count} is live");
            previous=text;
            total+=1;
        }
    }
    assert_eq!(total,229);
}
