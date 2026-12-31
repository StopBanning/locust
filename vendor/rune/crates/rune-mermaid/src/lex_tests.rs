use super::*;

#[test]
fn words_strings_numbers_and_marks_by_line() {
    let t = tokens(&["axis a[\"Speed \\\"top\\\"\"], b-2, 1.5 %% a comment", "title  My chart %% gone", "accDescr {", "hidden", "} curve c{1}"]);
    let kinds: Vec<(usize, T)> = t.into_iter().map(|t| (t.line, t.kind)).collect();
    assert_eq!(
        kinds,
        [
            (0, T::Word("axis")),
            (0, T::Word("a")),
            (0, T::P('[')),
            (0, T::Str("Speed \"top\"".into())),
            (0, T::P(']')),
            (0, T::P(',')),
            (0, T::Word("b-2")),
            (0, T::P(',')),
            (0, T::Num(1.5)),
            (0, T::Eol),
            (1, T::Title("My chart")),
            (1, T::Eol),
            (2, T::Eol),
            (3, T::Eol),
            (4, T::Word("curve")),
            (4, T::Word("c")),
            (4, T::P('{')),
            (4, T::Num(1.0)),
            (4, T::P('}')),
            (4, T::Eol),
        ]
    );
}

#[test]
fn a_word_never_ends_in_a_dash_and_an_open_quote_is_a_mark() {
    let t: Vec<T> = tokens(&["db--server db-- \"open"]).into_iter().map(|t| t.kind).collect();
    assert_eq!(t[..4], [T::Word("db--server"), T::Word("db"), T::P('-'), T::P('-')]);
    assert_eq!(t[4], T::P('"'));
}
