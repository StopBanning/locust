//! Carries `apps/desktop/src/main/a-phone-shows-an-answer-as-the-window-does.test.ts` (all 6 cases)
//! and the page-level checks of `scouts-cards-are-on-your-phone.test.ts` and `a-phone-is-paired-by-its-code.test.ts`.

use super::*;
use serde_json::Value;
use std::{io::Write,process::{Command,Stdio}};

/// What node says to `script`. These tests run the pages' own scripts, so without node they have checked nothing: they
/// fail, and say what is missing.
fn node(script: &str) -> std::process::Output {
    node_with(script, &[])
}

fn node_with(script: &str, environment: &[(&str, &str)]) -> std::process::Output {
    // A generated page can exceed Windows' CreateProcess command-line
    // limit. Run exactly the same JavaScript over stdin, not a shell or a
    // truncated command argument.
    let mut child = match Command::new("node").arg("-").envs(environment.iter().copied())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            panic!("node is not on this computer's PATH, and the phone page's scripts are checked by running them with it")
        }
        Err(e) => panic!("node failed: {e}"),
    };
    child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    let out=child.wait_with_output().unwrap();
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
    // Node's Windows default locale follows the system rather than LC_ALL.
    // The browser fixture supplies its chosen default locale to the same
    // Date formatting API, and requires the page to ask for that default.
    let native_locale=if cfg!(windows) { serde_json::to_string(language).unwrap() } else { "null".into() };
    let script = format!(
        r#"
const Real = Date;
const browserLocale = {native_locale};
function browserLocales(locales) {{
  if (!Array.isArray(locales) || locales.length !== 0) throw new Error('the phone must use the browser default locale');
  return browserLocale === null ? locales : [browserLocale];
}}
class Now extends Real {{
  constructor(...at) {{ super(...(at.length ? at : ['2026-11-22T10:00:00Z'])); }}
  toLocaleTimeString(locales, options) {{ return super.toLocaleTimeString(browserLocales(locales), options); }}
  toLocaleDateString(locales, options) {{ return super.toLocaleDateString(browserLocales(locales), options); }}
}}
const clock = (function (Date) {{
{}
  return clock;
}})(Now);
const set = Intl.DateTimeFormat(browserLocale === null ? undefined : [browserLocale]).resolvedOptions();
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

// THE SAME PAGES AS ELECTRON'S. The relay serves the TypeScript pages and this app the Rust ones, so each Rust page is
// the text `phone-page.ts` and `desk-page.ts` in this repository produce, letter for letter. When a page changes there,
// the same change is made here.

/// What `phone-page.ts` and `desk-page.ts` produce: each page by its name.
fn electrons_pages() -> serde_json::Map<String, Value> {
    let main = concat!(env!("CARGO_MANIFEST_DIR"), "/../../desktop/src/main/");
    // Node runs TypeScript by leaving its types out, from 22.18; `./phone-page.js`, as Electron's build names it, is
    // the .ts file here.
    let script = format!(
        r#"
if (!process.features.typescript) {{
  console.error('node ' + process.version + ' does not run TypeScript; the phone pages are compared with 22.18 or later');
  process.exit(1);
}}
const {{ registerHooks }} = require('node:module');
const {{ pathToFileURL }} = require('node:url');
registerHooks({{ resolve: (name, from, next) => next(name === './phone-page.js' ? './phone-page.ts' : name, from) }});
const main = {};
(async () => {{
  const {{ phonePage, phoneManifest, PHONE_SERVICE_WORKER }} = await import(pathToFileURL(main + 'phone-page.ts'));
  const {{ deskPage, deskNotePage }} = await import(pathToFileURL(main + 'desk-page.ts'));
  process.stdout.write(JSON.stringify({{
    'the home Wi-Fi page': phonePage({{ via: 'lan' }}),
    'the relay page': phonePage({{ via: 'relay' }}),
    'the relay page with the alerts key': phonePage({{ via: 'relay', alertsKey: 'k'.repeat(87) }}),
    'the relay page with a key that is not one': phonePage({{ via: 'relay', alertsKey: "k'" }}),
    'the service worker': PHONE_SERVICE_WORKER,
    'the manifest': phoneManifest(),
    'the way in': deskPage(),
    'the way in, with GitHub': deskPage({{ github: true }}),
    'a note page': deskNotePage({{ title: `A & <b> "q" 'a'`, words: 'w’s <x>', links: [{{ label: 'One & two', href: '/a?b="c"&d' }}, {{ label: 'T', href: '/t' }}] }}),
    'a note page with no links': deskNotePage({{ title: 't', words: 'w' }}),
  }}));
}})().catch((why) => {{ console.error(why); process.exit(1); }});
"#,
        serde_json::to_string(main).unwrap(),
    );
    serde_json::from_slice(&node(&script).stdout).expect("the pages, from node")
}

/// The first line at which two texts differ, said with both; None when they are the same.
fn first_difference(ours: &str, electrons: &str) -> Option<String> {
    if ours == electrons {
        return None;
    }
    let (mut a, mut b) = (ours.split('\n'), electrons.split('\n'));
    let mut line = 1;
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x == y => line += 1,
            (x, y) => {
                let shown = |text: Option<&str>| text.map_or("(the page has ended)".to_owned(), |text| format!("{:?}", text.chars().take(300).collect::<String>()));
                return Some(format!("line {line}\n  Rust's:     {}\n  Electron's: {}", shown(x), shown(y)));
            }
        }
    }
}

/// F501: Colin approved precisely this difference from Electron: questions
/// remain on the desktop. Keep comparing every byte of every other page,
/// and of these pages after applying the two exact edits to the referee.
fn phone_question_difference(page: &str) -> String {
    let button = "    var buttons = [\n      el('button', { class: 'act yes', type: 'button', text: 'Allow once' }),";
    let extra = "    if (item.answerOnComputer === true) {\n      card.append(el('div', { class: 'who', text: (item.name ? item.name + ' asks' : 'An agent asks') + ' · ' + when(item.requestedAt) }),\n        el('div', { class: 'what', text: item.summary }),\n        el('div', { class: 'note', text: 'Answer this one in Locust on your computer.' }));\n      return card;\n    }\n";
    let toast = "toast(r.ok ? (index === 0 ? 'Allowed once.' : 'Denied.') : 'That card was already answered.');";
    let question_toast = "toast(r.ok ? (index === 0 ? 'Allowed once.' : 'Denied.') : r.message === 'Answer this one in Locust on your computer.' ? r.message : 'That card was already answered.');";
    assert_eq!(page.matches(button).count(), 1, "the exact approval row");
    assert_eq!(page.matches(toast).count(), 1, "the exact approval toast");
    page.replacen(button, &format!("{extra}{button}"), 1).replacen(toast, question_toast, 1)
}

#[test]
fn each_page_is_the_same_text_as_electrons() {
    use crate::desk_page::{DeskNoteLink, desk_note_page, desk_page};
    let link = |label: &str, href: &str| DeskNoteLink { label: label.into(), href: href.into() };
    let ours = [
        ("the home Wi-Fi page", phone_page(PhonePageVia::Lan, None)),
        ("the relay page", phone_page(PhonePageVia::Relay, None)),
        ("the relay page with the alerts key", phone_page(PhonePageVia::Relay, Some(&"k".repeat(87)))),
        ("the relay page with a key that is not one", phone_page(PhonePageVia::Relay, Some("k'"))),
        ("the service worker", PHONE_SERVICE_WORKER.to_owned()),
        ("the manifest", phone_manifest()),
        ("the way in", desk_page(false)),
        ("the way in, with GitHub", desk_page(true)),
        ("a note page", desk_note_page("A & <b> \"q\" 'a'", "w’s <x>", &[link("One & two", "/a?b=\"c\"&d"), link("T", "/t")])),
        ("a note page with no links", desk_note_page("t", "w", &[])),
    ];
    let electrons = electrons_pages();
    assert_eq!(electrons.len(), ours.len());
    let differ: Vec<String> = ours
        .iter()
        .filter_map(|(name, page)| {
            let raw = electrons[*name].as_str().expect(name);
            let adjusted;
            let expected = if matches!(*name, "the home Wi-Fi page" | "the relay page" | "the relay page with the alerts key" | "the relay page with a key that is not one") {
                adjusted = phone_question_difference(raw);
                adjusted.as_str()
            } else { raw };
            first_difference(page, expected).map(|at| format!("{name}, {at}"))
        })
        .collect();
    assert!(differ.is_empty(), "not the same text as apps/desktop/src/main/phone-page.ts and desk-page.ts:\n{}", differ.join("\n"));
}

#[test]
fn a_difference_between_two_pages_is_said_by_its_line() {
    assert_eq!(first_difference("a\nb", "a\nb"), None);
    assert_eq!(first_difference("a\nb\nc", "a\nB\nc").unwrap(), "line 2\n  Rust's:     \"b\"\n  Electron's: \"B\"");
    assert_eq!(first_difference("a", "a\n").unwrap(), "line 2\n  Rust's:     (the page has ended)\n  Electron's: \"\"");
}

/// The page's own controls run in a local DOM and transport stand-in.
/// Both served variants include this exact UI; byte parity is checked separately.
fn phone_ui_case(name: &str) {
    let source = format!("{PHONE_ANSWER}{UI}");
    let fixture = include_str!("phone_page_ui_fixture.js");
    let script = format!("{fixture}\n{name}({}).catch(why => {{ console.error(why); process.exitCode = 1; }});", serde_json::to_string(&source).unwrap());
    node(&script);
}

/// The computer says one word both for a note it could not send and for one whose start it never heard about.
#[test]
fn a_note_that_may_have_been_sent_is_not_offered_as_if_it_was_not() {
    phone_ui_case("noteThatMayHaveBeenSentSaysSo");
}

#[test]
fn job255_f2304_periodic_reads_do_not_replace_the_focused_message_box() {
    phone_ui_case("typingSurvivesRefresh");
}

#[test]
fn job255_f2306_back_and_known_new_turn_keep_each_conversations_draft() {
    phone_ui_case("draftsFollowTheirConversations");
}

#[test]
fn job255_f2306_late_send_receipt_never_clears_other_or_newer_draft_words() {
    phone_ui_case("sendReceiptOwnsItsDraft");
}

#[test]
fn job255_f2306_new_pairing_never_inherits_an_old_draft_or_receipt() {
    phone_ui_case("newPairingCannotInheritDrafts");
}

#[test]
fn job255_f2307_a_confirmed_held_note_cannot_offer_send_again_when_cleanup_is_unknown() {
    phone_ui_case("confirmedHeldNoteDoesNotOfferAnotherSend");
}

#[test]
fn job255_f2307_an_unconfirmed_held_note_stays_held_in_the_mounted_page() {
    phone_ui_case("uncertainHeldNoteStaysHeldHere");
}

#[test]
fn job255_f2307_old_pairing_note_receipt_cannot_remove_the_new_pairing_note() {
    phone_ui_case("oldHeldNoteReceiptCannotRemoveNewPairing");
}

#[test]
fn job255_f2307_a_definite_held_note_refusal_still_offers_the_normal_action() {
    phone_ui_case("definiteHeldNoteRefusalCanBeOfferedAgain");
}

#[test]
fn job255_f2306_detached_composer_has_no_current_visit_or_pairing_authority() {
    phone_ui_case("staleComposerDoesNotSubmitOrEditAnotherVisit");
}

#[test]
fn job255_f2307_detached_note_card_has_no_current_visit_or_pairing_authority() {
    phone_ui_case("staleHeldNoteCardCannotActAfterItsVisitOrPairing");
}

#[test]
fn job255_f2307_old_discard_receipt_cannot_speak_for_a_new_pairing() {
    phone_ui_case("discardReceiptCannotSpeakForNewPairing");
}


#[test]
fn job255_f2304_an_older_read_never_reverts_the_current_composer_or_arms_a_second_timer() {
    phone_ui_case("overlappingReadsCannotRevertTheCurrentComposer");
}

#[test]
fn job255_f2304_an_older_list_success_or_refusal_never_replaces_the_latest_list() {
    phone_ui_case("overlappingListReadsLeaveOnlyTheLatestReceipt");
}

// The exact relay transport against local transaction, crypto and socket
// stand-ins. A promise left forever pending is a failing fixture, not green.
fn phone_relay_cache_case(name: &str) {
    let fixture = include_str!("phone_page_cache_fixture.js");
    let script = format!("{fixture}\nlet completed = false; process.on('beforeExit', () => {{ if (!completed) {{ console.error('fixture never completed'); process.exitCode = 1; }} }}); {name}({}).then(() => {{ completed = true; }}, why => {{ completed = true; console.error(why); process.exitCode = 1; }});", serde_json::to_string(RELAY).unwrap());
    node(&script);
}

#[test]
fn job255_d_replacement_keeps_old_unsent_note_in_its_own_cache() {
    phone_relay_cache_case("replacementKeepsOldUnsentNoteOnlyInOldCache");
}

#[test]
fn job255_d_failed_replacement_keeps_old_local_cache_and_link() {
    phone_relay_cache_case("failedReplacementRetainsOldCacheAndLink");
}

#[test]
fn job255_d_late_cache_read_and_view_write_cannot_cross_pairings() {
    phone_relay_cache_case("lateCacheReadAndViewWriteCannotCrossPairings");
}

#[test]
fn job255_d_stale_note_operations_stay_in_their_own_cache() {
    phone_relay_cache_case("staleNoteOperationsStayInTheirOwnCache");
}

#[test]
fn job255_d_legacy_cache_is_preserved_but_not_assumed_owned() {
    phone_relay_cache_case("legacyCacheIsPreservedButNeverAssumedOwned");
}

#[test]
fn job255_d_old_sequence_save_cannot_replace_new_pairing() {
    phone_relay_cache_case("oldSequenceSaveCannotReplaceNewPairing");
}

#[test]
fn job255_d_unreadable_note_cache_is_not_overwritten() {
    phone_relay_cache_case("unreadableNoteCacheIsNotOverwritten");
}

#[test]
fn job255_d_old_sync_receipt_does_not_change_held_old_notes() {
    phone_relay_cache_case("oldSyncReceiptDoesNotChangeHeldOldNotes");
}

#[test]
fn job255_d_concurrent_first_key_creation_reuses_exact_key() {
    phone_relay_cache_case("concurrentFirstKeyCreationKeepsBothCacheParts");
}

#[test]
fn job255_d_new_pairing_cannot_lose_acknowledged_note_after_failed_local_write() {
    phone_relay_cache_case("newPairingCannotLoseAnAcknowledgedNoteWhoseLocalWriteFailed");
}

#[test]
fn job255_d_unpaired_old_view_retires_only_after_later_pairing() {
    phone_relay_cache_case("unpairedCacheRetiresOnlyAfterLaterSuccess");
}

#[test]
fn job255_d_malformed_note_sync_is_not_empty() {
    phone_relay_cache_case("malformedNoteSyncDoesNotEraseWaitingNotes");
}

#[test]
fn job255_d_superseded_pairing_answers_cannot_replace_latest_pairing() {
    phone_relay_cache_case("supersededPairingAnswersCannotReplaceLatestPairing");
}

#[test]
fn job255_d_old_note_list_cannot_erase_a_newer_acknowledged_note() {
    phone_relay_cache_case("oldNoteListCannotEraseANewerAcknowledgedNote");
}

#[test]
fn f501_a_phone_question_has_no_approval_buttons_and_keeps_ordinary_approvals() {
    phone_ui_case("questionWaitsForTheComputer");
}

#[test]
fn f501_an_older_phone_decision_receipt_says_the_question_still_waits_on_the_computer() {
    phone_ui_case("olderPhoneDecisionReceiptNamesTheStillWaitingQuestion");
}

#[test]
fn job257_phone_says_a_read_failed_or_the_conversation_is_gone() {
    phone_ui_case("job257PhoneReadErrors");
}

#[test]
fn job257_phone_keeps_the_start_number_of_separated_ordered_steps() {
    phone_ui_case("job257PhoneOrderedSteps");
}


#[test]
fn job258_f2305_expanded_approval_stays_open_only_for_its_exact_words_and_pairing() {
    phone_ui_case("expandedApprovalKeepsItsExactWordsAcrossReads");
}
