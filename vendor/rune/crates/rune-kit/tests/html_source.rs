//! The optional HTML source scope palette differs from the default HTML fence palette.
use rune_kit::syntax::{self, Paint, Syntax};

#[test]
fn html_source_marks_tags_attributes_assignments_and_comments_but_not_delimiters() {
    let html = "<title lang=\"fr\">Café &amp; thé</title><!-- café -->";
    let tokens = |highlights: Vec<syntax::Highlight>| {
        highlights.into_iter().map(|(range, paint)| (&html[range], paint)).collect::<Vec<_>>()
    };
    assert_eq!(tokens(syntax::html_source(html)), [
        ("title", Syntax::String.into()),
        ("lang", Syntax::Function.into()),
        ("=", Syntax::Keyword.into()),
        ("\"fr\"", Syntax::String.into()),
        ("title", Syntax::String.into()),
        ("<!-- café -->", Syntax::Comment.into()),
    ]);
    let fence = tokens(syntax::builtin(Some("html"), html));
    assert!(fence.contains(&("title", Paint::Kind(Syntax::Keyword))));
    assert!(fence.contains(&("lang", Paint::Kind(Syntax::Property))));
}

#[test]
fn html_source_keeps_the_markup_profile_out_of_embedded_script() {
    let html = "<script>const count = 123; if (count < 9) {};</script>";
    let kinds: Vec<_> = syntax::html_source(html).into_iter().map(|(range, p)| (&html[range], p)).collect();
    assert!(kinds.contains(&("script", Syntax::String.into())));
    assert!(kinds.contains(&("const", Syntax::Keyword.into())));
    assert!(kinds.contains(&("123", Syntax::Number.into())));
    assert!(kinds.contains(&("<", Syntax::Punctuation.into())), "embedded JS is still scanned as JS");
}
