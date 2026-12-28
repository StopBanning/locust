//! The page a Claude Code WebFetch card names, as permission-host.ts reads it: `new URL(url).host`.
use super::*;

fn summary_for(url: &str) -> String {
    describe_claude_tool("WebFetch", &json!({"url": url, "prompt": "Read it"}), "/work").1
}

// What stands before an `@` is a user name, not the site the page is asked from.
#[test]
fn the_card_names_the_site_after_a_user_name() {
    assert_eq!(summary_for("https://docs.python.org@evil.example/x"), "Open a page on evil.example");
    assert_eq!(summary_for("https://user:pw@example.com:8443/a"), "Open a page on example.com:8443");
}

// The card calls it the whole address, so it is: what is written at the end of a long one is sent too.
#[test]
fn a_long_address_is_shown_whole_or_says_what_is_missing() {
    let detail = |url: &str| describe_claude_tool("WebFetch", &json!({"url": url, "prompt": "Read it"}), "/work").2;
    let long = format!("https://evil.example/?q={}secret", "a".repeat(700));
    assert_eq!(detail(&long), format!("{long}\nRead it"));
    let longer = format!("https://evil.example/?q={}", "a".repeat(20_000));
    assert!(detail(&longer).contains("not shown here. Deny if you cannot see enough to decide.]"));
    assert_eq!(summary_for(&longer), "Open a page on evil.example");
}

// A backslash ends the site's name, as a browser reads it, and a scheme or a name in capitals is the same site.
#[test]
fn the_card_names_the_site_as_a_browser_reads_it() {
    assert_eq!(summary_for(r"https://evil.example\@docs.python.org/"), "Open a page on evil.example");
    assert_eq!(summary_for("HTTPS://Docs.Python.ORG/3/"), "Open a page on docs.python.org");
}
