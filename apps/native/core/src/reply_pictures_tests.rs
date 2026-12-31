use super::*;

const PNG: &str = "file:///Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png";

#[test]
fn a_link_names_the_path_of_a_local_picture_and_nothing_else() {
    // case: turns a link into the path of a local picture, and nothing else
    // a-reply-shows-the-pictures-it-links.test.tsx:32-42 on Electron main (3dd0bca).
    assert_eq!(local_image_path(PNG).as_deref(), Some("/Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png"));
    assert_eq!(local_image_path("file://localhost/tmp/My%20Shot.PNG").as_deref(), Some("/tmp/My Shot.PNG"));
    assert_eq!(local_image_path("file:///C:/work/shot.jpg").as_deref(), Some("C:/work/shot.jpg"));
    // Both drive spellings survive decoding unchanged (Electron local-image-link.ts:35–43).
    // Narrowing the drive pattern to only slash would leave a leading slash on the backslash spelling.
    assert_eq!(local_image_path("file:///C:%5Cwork%5Cshot.jpg").as_deref(), Some("C:\\work\\shot.jpg"));
    assert_eq!(local_image_path("rounds/round-4.png").as_deref(), Some("rounds/round-4.png"));
    assert_eq!(local_image_path("/abs/round-5.webp").as_deref(), Some("/abs/round-5.webp"));
    assert_eq!(local_image_path("C:\\work\\shot.gif").as_deref(), Some("C:\\work\\shot.gif"));
    for refused in [
        "https://example.com/a.png",
        "http://localhost/a.png",
        "file://server/share/a.png",
        "//server/share/a.png",
        "\\\\server\\share\\a.png",
        "data:image/png;base64,AAAA",
        "javascript:alert(1)//.png",
        "file:///tmp/a.svg",
        "file:///tmp/notes.md",
        "file:///tmp/a.png?x=1",
        "file:///tmp/%E0%A4%A.png",
        "file:///tmp/%A.png",
        "chart.png?x=1",
        "",
    ] {
        assert_eq!(local_image_path(refused), None, "{refused}");
    }
}

#[test]
fn a_reply_names_each_linked_local_picture_once_in_order_never_in_code_or_an_image_span() {
    // case: finds each linked local picture once, in order, and never one in code or an image span
    let body = [
        &format!("Lineup: [lineup-2.png]({PNG})"),
        "- **Round:** [round 4](rounds/round-4.png) and again [same](rounds/round-4.png)",
        "`[in code](rounds/code.png)` and ![inline](rounds/inline.png) and [notes](notes.md) and [web](https://example.com/w.png)",
        "```",
        "[fenced](rounds/fenced.png)",
        "```",
        "> quoted [round 5](rounds/round-5.png)",
    ]
    .join("\n");
    let found: Vec<(String, String)> = reply_picture_links(&body).into_iter().map(|l| (l.caption, l.path)).collect();
    assert_eq!(
        found,
        vec![
            ("lineup-2.png".into(), "/Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png".into()),
            ("round 4".into(), "rounds/round-4.png".into()),
            ("round 5".into(), "rounds/round-5.png".into()),
        ]
    );
}

#[test]
fn a_reply_with_many_renders_draws_at_most_twelve() {
    assert_eq!(MAX_REPLY_PICTURES, 12);
    let body: String = (0..20).map(|n| format!("[r{n}](rounds/r{n}.png) ")).collect();
    assert_eq!(reply_picture_links(&body).len(), MAX_REPLY_PICTURES);
}

// case (O38): reading a reply's picture links, done for every reply on every rebuild, hands out no regex clone (each
// clone starts with an empty search cache; with the longest conversation open they were 2.8% of a rebuild)
#[test]
fn reading_a_replys_picture_links_hands_out_no_regex() {
    let body = "See [the shot](file:///tmp/o38-shot.png) and `[not this](file:///tmp/o38-code.png)`.\n```\n[nor this](file:///tmp/o38-fenced.png)\n```\nand ![drawn](file:///tmp/o38-drawn.png).";
    let before = crate::invariants::regexes_handed_out();
    let links = reply_picture_links(body);
    let again = reply_picture_links(body);
    assert_eq!(crate::invariants::regexes_handed_out(), before, "no regex handed out for a reply's picture links");
    assert_eq!(links.iter().map(|l| l.path.as_str()).collect::<Vec<_>>(), ["/tmp/o38-shot.png"], "code, fences and drawn images are not links");
    assert_eq!(links.len(), again.len());
}


#[test]
fn job251_local_file_picture_urls_are_platform_independent_but_never_name_a_share_or_control(){
    for (href,path) in [
        ("file:///C:/made%20up/%E2%98%83.png","C:/made up/☃.png"),
        ("FILE://LOCALHOST/C:/made-up/plus+sign.png","C:/made-up/plus+sign.png"),
        ("file:///C:%5Cmade-up%5C%25shot.png",r"C:\made-up\%shot.png"),
        ("file:///made-up/a.png","/made-up/a.png"),
    ]{assert_eq!(local_image_path(href).as_deref(),Some(path),"{href}");}
    for refused in [
        "file://server/share/shot.png","file://user@localhost/shot.png","file://localhost:9/shot.png",
        "file:///C:/made-up/shot.png#x","file:///C:/made-up/shot.png?x",
        "file:///C:/made-up/no.txt?pretend.png","file:///C:/made-up/no.txt#pretend.png",
        "file:///%2Fserver/share/shot.png","file:///%5Cserver/share/shot.png",
        "file:///%5C%5Cserver/share/shot.png","file:///C:/made-up/%00shot.png",
        "file:///C:/made-up/%7Fshot.png","file:///C:/made-up/%FFshot.png",
        "file:///C:/made-up/%E2%98.png","file:///C:/made-up/%G0shot.png",
        "file:///C:/made-up/%2shot.png","file:/C:/made-up/shot.png",
        "https://localhost/shot.png","C:/made-up/shot.svg",
    ]{assert_eq!(local_image_path(refused),None,"{refused}");}
}

/// Most replies are asked nothing (`reply_picture_links` stops at once). One whose link is parted by a code span is still
/// read, because the span is taken out before the link is looked for.
#[test]
fn a_reply_with_no_link_is_not_searched_and_one_parted_by_code_still_is() {
    let paths = |words: &str| reply_picture_links(words).into_iter().map(|l| l.path).collect::<Vec<_>>();
    assert_eq!(paths("Plain words [in brackets] (and these), `code`, no link."), [""; 0]);
    assert_eq!(paths("See [the shot](/tmp/a.png)."), ["/tmp/a.png"]);
    assert_eq!(paths("See [the shot]`x`(/tmp/a.png)."), ["/tmp/a.png"]);
}
