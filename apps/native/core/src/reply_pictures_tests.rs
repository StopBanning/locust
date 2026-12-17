use super::*;

const PNG: &str = "file:///Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png";

#[test]
fn a_link_names_the_path_of_a_local_picture_and_nothing_else() {
    // case: turns a link into the path of a local picture, and nothing else
    // a-reply-shows-the-pictures-it-links.test.tsx:32-42 on Electron main (3dd0bca).
    assert_eq!(local_image_path(PNG).as_deref(), Some("/Users/locust/work/locust-wt/style-anything-logos/experiments/retro-logos/rounds/lineup-2.png"));
    assert_eq!(local_image_path("file://localhost/tmp/My%20Shot.PNG").as_deref(), Some("/tmp/My Shot.PNG"));
    assert_eq!(local_image_path("file:///C:/work/shot.jpg").as_deref(), Some("C:/work/shot.jpg"));
    // The drive's backslash form too: a `\` left raw is read as `/` by the URL parser, so `%5C` is the one that reaches
    // the drive pattern, as `/C:\work\shot.jpg` (dot 139's break: `[\\/]` narrowed to `[/]` was caught by nothing).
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
