//! Carries `apps/desktop/src/main/a-phone-shows-an-answer-as-the-window-does.test.ts` (all 6 cases)
//! and the page-level checks of `scouts-cards-are-on-your-phone.test.ts` and `a-phone-is-paired-by-its-code.test.ts`.

use super::*;
use serde_json::Value;
use std::process::Command;

/// What node says to `script`. These tests run the pages' own scripts, so without node they have checked nothing: they
/// fail, and say what is missing.
fn node(script: &str) -> std::process::Output {
    node_with(script, &[])
}

fn node_with(script: &str, environment: &[(&str, &str)]) -> std::process::Output {
    let out = match Command::new("node").arg("-e").arg(script).envs(environment.iter().copied()).output() {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            panic!("node is not on this computer's PATH, and the phone page's scripts are checked by running them with it")
        }
        Err(e) => panic!("node failed: {e}"),
    };
    assert!(out.status.success(), "node exited with {:?}: {}", out.status.code(), String::from_utf8_lossy(&out.stderr));
    out
}

fn run_phone_answer_js(expr: &str) -> Value {
    let script = format!(
        r#"
function el(tag, attrs, children) {{
  const made = {{
    tag,
    ...(attrs && typeof attrs.class === 'string' ? {{ className: attrs.class }} : {{}}),
    ...(attrs && typeof attrs.text === 'string' ? {{ text: attrs.text }} : {{}}),
    children: [],
    append(child) {{ this.children.push(child); }},
    get lastChild() {{ return this.children[this.children.length - 1]; }}
  }};
  for (const child of children || []) if (child) made.children.push(child);
  return made;
}}
const txt = (text) => ({{ tag: '#text', text, children: [] }});
{PHONE_ANSWER}
const shape = (made) =>
  made.tag === '#text' ? (made.text || '') : `<${{made.tag}}${{made.className === undefined ? '' : '.' + made.className}}>${{made.text || ''}}${{made.children.map(shape).join('')}}</${{made.tag}}>`;
const tags = (made) => [made.tag, ...made.children.flatMap(tags)];
const out = (() => {{ {expr} }})();
process.stdout.write(JSON.stringify(out));
"#
    );
    serde_json::from_slice(&node(&script).stdout).expect("valid JSON from node")
}

#[test]
fn draws_the_bullets_kit_sent_the_phone_as_a_list_with_bold_names() {
    let kit = "- **Plan header**: The weekend name and proposed dates set by the host.\n- **Availability grid**: A day-by-day time grid.\n- **Share prompt**: An \"Invite friends\" button.";
    let res = run_phone_answer_js(&format!(
        "return shape(answerOf({}));",
        serde_json::to_string(kit).unwrap()
    ));
    assert_eq!(
        res,
        "<div.answer><ul><li><strong>Plan header</strong>: The weekend name and proposed dates set by the host.</li><li><strong>Availability grid</strong>: A day-by-day time grid.</li><li><strong>Share prompt</strong>: An \"Invite friends\" button.</li></ul></div>"
    );
}

#[test]
fn draws_paragraphs_a_heading_a_numbered_list_code_and_emphasis() {
    let source = "## Steps\nFirst, run `npm test`\nand read it.\n\n1. Open *it*\n2. Close __it__\n\n```js\nnpm run build\n  --watch\n```\nDone.";
    let res = run_phone_answer_js(&format!(
        "return shape(answerOf({}));",
        serde_json::to_string(source).unwrap()
    ));
    assert_eq!(
        res,
        "<div.answer><p.h>Steps</p><p>First, run <code>npm test</code>\nand read it.</p><ol><li>Open <em>it</em></li><li>Close <strong>it</strong></li></ol><pre><code>npm run build\n  --watch</code></pre><p>Done.</p></div>"
    );
}

#[test]
fn carries_an_item_on_over_a_line_indented_under_it_and_shows_an_unclosed_fence_as_code() {
    let res = run_phone_answer_js(
        r#"return [shape(answerOf("- one\n  more of one\n- two")), shape(answerOf("Run this:\n```\nls -la"))];"#,
    );
    assert_eq!(res[0], "<div.answer><ul><li>one more of one</li><li>two</li></ul></div>");
    assert_eq!(res[1], "<div.answer><p>Run this:</p><pre><code>ls -la</code></pre></div>");
}

#[test]
fn keeps_every_word_from_a_run_as_text_never_as_html_and_a_link_as_its_words() {
    let source = "<img src=x onerror=alert(1)> **<b>bold</b>** [click](javascript:alert(1)) 2 * 3 * 4";
    let res = run_phone_answer_js(&format!(
        "const made = answerOf({}); return {{ tags: tags(made), shape: shape(made) }};",
        serde_json::to_string(source).unwrap()
    ));
    assert_eq!(
        res["tags"],
        serde_json::json!(["div", "p", "#text", "strong", "#text", "#text", "#text"])
    );
    assert_eq!(
        res["shape"],
        "<div.answer><p><img src=x onerror=alert(1)> <strong><b>bold</b></strong> click 2 * 3 * 4</p></div>"
    );
}

#[test]
fn gives_the_list_of_conversations_the_words_without_the_marks() {
    let source = "- **Plan header**: The `weekend` name\n## Next\n```\ncode\n```\n[docs](https://example.com) __done__";
    let res = run_phone_answer_js(&format!(
        "return plainOf({});",
        serde_json::to_string(source).unwrap()
    ));
    assert_eq!(res, "Plan header: The weekend name Next code docs done");
}

#[test]
fn is_in_the_page_both_ways_drawing_the_thread_and_the_snippets() {
    for via in [PhonePageVia::Lan, PhonePageVia::Relay] {
        let page = phone_page(via, None);
        assert!(page.contains(PHONE_ANSWER));
        assert!(page.contains("said.append(answerOf(turn.answer))"));
        assert!(page.contains("text: plainOf(c.snippet)"));
        assert!(!page.contains("el('div', { class: 'answer', text: turn.answer })"));
        assert!(page.contains("Pair this phone with Locust"));
        assert!(page.contains("el('h2', { text: 'Scout found' })"));
    }
    assert!(phone_page(PhonePageVia::Relay, None).contains("el('h2', { text: 'While your computer is off' })"));
    assert!(!phone_page(PhonePageVia::Lan, None).contains("manifest.webmanifest"));
    assert!(phone_page(PhonePageVia::Relay, None).contains("manifest.webmanifest"));
}

// THE PAGES A BROWSER RUNS ARE WHOLE (`main/the-pages-a-browser-runs-are-whole.test.ts`, 0.830). Electron's pages are
// scripts inside template strings, where `\/` came out as `/`; Rust's raw strings keep every character, but the page
// must still parse as the browser receives it. Run with node, as the tests above are.

fn script_of(html: &str) -> &str {
    let start = html.find("<script>").expect("the page has a script");
    let end = html.rfind("</script>").expect("the script is closed");
    assert!(start > 0);
    &html[start + "<script>".len()..end]
}

/// Whether node parses `script` as a function body, as `new Function` does.
fn parses(script: &str) -> bool {
    let probe = format!("try {{ new Function({}); process.stdout.write('true') }} catch (e) {{ process.stdout.write('false') }}", serde_json::to_string(script).unwrap());
    node(&probe).stdout == b"true"
}

// case: parses as the browser receives it: the phone page both ways, its service worker, and the way in
#[test]
fn parses_as_the_browser_receives_it_the_phone_page_both_ways_its_service_worker_and_the_way_in() {
    // The way in is `desk_page` (Electron's deskPage), which the relay serves at /desk/.
    for (name, script) in [
        ("the home Wi-Fi page", script_of(&phone_page(PhonePageVia::Lan, None)).to_owned()),
        ("the relay page", script_of(&phone_page(PhonePageVia::Relay, Some(&"k".repeat(87)))).to_owned()),
        ("the service worker", PHONE_SERVICE_WORKER.to_owned()),
        ("the way in", script_of(&crate::desk_page::desk_page(false)).to_owned()),
        ("the way in, with GitHub", script_of(&crate::desk_page::desk_page(true)).to_owned()),
    ] {
        assert!(parses(&script), "{name} does not parse as the browser receives it");
    }
    // And a page that does not parse is caught, so the check is not always yes.
    assert!(!parses("var a = /Edg//; }"));
}

// case: names a computer’s browser by its name and system, as Settings lists it
#[test]
fn names_a_computers_browser_by_its_name_and_system_as_settings_lists_it() {
    let page = phone_page(PhonePageVia::Relay, None);
    let script = script_of(&page);
    let named = &script[script.find("function deviceName()").unwrap()..script.find("function readCode()").unwrap()];
    let agents = [
        ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36", "Chrome on Windows"),
        ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36 Edg/141.0.0.0", "Edge on Windows"),
        ("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15", "Safari on Mac"),
        ("Mozilla/5.0 (X11; Linux x86_64; rv:131.0) Gecko/20100101 Firefox/131.0", "Firefox on Linux"),
        ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1", "iPhone"),
        ("Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Mobile Safari/537.36", "Android phone"),
    ];
    let uas = serde_json::to_string(&agents.iter().map(|(ua, _)| *ua).collect::<Vec<_>>()).unwrap();
    let probe = format!(
        "const named = new Function('navigator', {} + '; return deviceName();'); process.stdout.write(JSON.stringify({uas}.map((userAgent) => named({{ userAgent }}))));",
        serde_json::to_string(named).unwrap()
    );
    let names: Vec<String> = serde_json::from_slice(&node(&probe).stdout).unwrap();
    assert_eq!(names, agents.iter().map(|(_, n)| n.to_string()).collect::<Vec<_>>());
}

/// What the page's own clock says at each of `times` (UTC), on a phone set to `language` in New York at 5 AM on 22
/// November. The language and the time zone are given to node alone, never to this process, and node says which it took.
fn phone_clock_says(language: &str, times: &[&str]) -> Vec<String> {
    let script = format!(
        r#"
const Real = Date;
class Now extends Real {{ constructor(...at) {{ super(...(at.length ? at : ['2026-11-22T10:00:00Z'])); }} }}
const clock = (function (Date) {{
{}
  return clock;
}})(Now);
const set = Intl.DateTimeFormat().resolvedOptions();
process.stdout.write(JSON.stringify([set.locale, set.timeZone, ...{}.map((at) => clock(at))]));
"#,
        phone_clock_script(),
        serde_json::to_string(times).unwrap(),
    );
    let out = node_with(&script, &[("LC_ALL", &format!("{}.UTF-8", language.replace('-', "_"))), ("TZ", "America/New_York")]);
    let mut said: Vec<String> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(said[..2], [language, "America/New_York"], "node took the language and time zone it was given");
    // Newer language data puts a narrow no-break space before AM and PM.
    said.drain(2..).map(|words| words.replace(['\u{202f}', '\u{a0}'], " ")).collect()
}

/// Electron's clock is `then.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit', hour12: true })`
/// (phone-page.ts:917). German writes 17:34 when it is not asked for AM and PM, so it shows that the page asks.
#[test]
fn the_phone_conversation_uses_am_and_pm_despite_a_twenty_four_hour_setting() {
    let times = ["2026-11-22T22:34:00Z", "2026-11-22T14:05:00Z", "2026-11-22T05:00:00Z", "2026-11-22T17:00:00Z"];
    assert_eq!(phone_clock_says("de-DE", &times), ["5:34 PM", "9:05 AM", "12:00 AM", "12:00 PM"]);
}

#[test]
fn the_phone_clock_is_in_the_phones_own_language() {
    let times = ["2026-11-22T22:34:00Z", "2026-11-22T14:05:00Z"];
    assert_eq!(phone_clock_says("en-GB", &times), ["5:34 pm", "9:05 am"]);
    assert_eq!(phone_clock_says("ja-JP", &times), ["午後5:34", "午前9:05"]);
}

fn phone_clock_script() -> String {
    let html = phone_page(PhonePageVia::Lan, None);
    let (_, after_start) = html.split_once("  function clock(at) {").expect("phone page has a conversation clock");
    let (body, _) = after_start.split_once("\n  }").unwrap();
    assert!(after_start.matches("clock(").count() >= 1, "phone UI calls its clock");
    format!("function clock(at) {{{body}\n}}")
}

// apps/desktop/src/main/scouts-cards-are-on-your-phone.test.ts:48
// case: has the page show them, and what the away looks found with the computer off
#[test]
fn the_rendered_phone_page_mounts_scout_cards_and_the_relay_away_receipt() {
    // No server/relay instance or live phone: inspect the exact offline/online page program.
    for via in [PhonePageVia::Lan, PhonePageVia::Relay] {
        let page = phone_page(via, None);
        assert!(page.contains("var scouted = scoutSection(state.scout || []);\n      if (scouted) main.append(scouted);"));
        assert!(page.contains("return el('section', null, [el('h2', { text: 'Scout found' }), stack]);"));
    }
    let relay = phone_page(PhonePageVia::Relay, None);
    assert!(relay.contains("var seen = awaySection();\n      if (seen) main.append(seen);"));
    assert!(relay.contains("var parts = [el('h2', { text: 'While your computer is off' })];"));
    assert!(relay.contains("var seen = transport.away ? transport.away() : null;"));
    assert!(relay.contains("seen.found.forEach(function (one)"));
    assert!(relay.contains("el('div', { class: 'what', text: one.said })"));
}
