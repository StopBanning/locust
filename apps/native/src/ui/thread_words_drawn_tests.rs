//! The thread's words as the window draws them: a helper's summary as words
//! (`renderer/src/a-helpers-summary-reads-as-words.test.ts`, 0.625) and the steps line's hover title
//! (`renderer/src/a-turns-steps-read-like-claude-code.test.ts`, 0.604). The rules are `locust_core::thread_words` and
//! `locust_core::steps_line`; these draw `activity_group` headless and read what it put on screen.
use super::*;
use locust_core::activity_entries::Patch;

const LONG: &str = "a-full-rule-store-keeps-every-rule.test.ts";

fn drawn(items: Vec<ledger::Item>, open: &[&str]) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    for key in open {
        s.activity_open.insert((*key).into(), true);
    }
    let mut rt = rune::Runtime::new(
        (s, items),
        |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"),
        (900.0, 400.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements()
}

fn words(all: &[rune::ElementInfo]) -> String {
    all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n")
}

fn edited(id: &str, name: &str) -> ledger::Item {
    let text = format!("diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n@@ -1 +1 @@\n-a\n+b\n");
    ledger::Item::Tool {
        name: "write".into(),
        status: ledger::Status::Done,
        summary: name.into(),
        detail: Box::new(ledger::ToolDetail {
            id: id.into(),
            arguments: name.into(),
            finished: true,
            patch: Some(Patch { text, added: 1, removed: 1, truncated: false }),
            ..Default::default()
        }),
    }
}

// case: is what the helper row says when it reported back
#[test]
fn the_helper_row_the_window_draws_says_its_summary_as_words() {
    let helper = ledger::Item::Tool {
        name: "Agent".into(),
        status: ledger::Status::Done,
        summary: "Count the files".into(),
        detail: Box::new(ledger::ToolDetail {
            id: "h1".into(),
            helper: true,
            finished: true,
            output: "**33** files total in the `current`\nworking directory".into(),
            ..Default::default()
        }),
    };
    let said = words(&drawn(vec![helper], &["conv/group/h1"]));
    assert!(said.contains("reported back \u{b7} 33 files total in the current working directory"), "{said}");
    assert!(!said.contains("**"), "no Markdown marks on the row: {said}");
}

#[test]
fn the_steps_line_the_window_draws_says_every_name_whole_on_hover() {
    let all = drawn(vec![edited("e1", LONG)], &[]);
    // The row cuts the long name in the middle; the hover says it whole.
    assert!(words(&all).contains("Edited a-full-rule-stor\u{2026}very-rule.test.ts"), "{}", words(&all));
    let hover: Vec<&str> = all.iter().filter_map(|e| e.help.as_deref()).collect();
    assert_eq!(hover, [format!("Edited {LONG}").as_str()], "{}", words(&all));
}

#[test]
fn a_steps_line_that_already_says_every_name_has_no_hover() {
    let all = drawn(vec![edited("e1", "short.ts")], &[]);
    assert!(words(&all).contains("Edited short.ts"), "{}", words(&all));
    assert!(all.iter().all(|e| e.help.is_none()), "nothing more to say on hover");
}

fn shell(id: &str, command: &str, status: ledger::Status, title: Option<&str>) -> ledger::Item {
    let exit_code = if status == ledger::Status::Failed { Some(1) } else { Some(0) };
    ledger::Item::Tool {
        name: "bash".into(),
        summary: title.unwrap_or(command).into(),
        status,
        detail: Box::new(ledger::ToolDetail {
            id: id.into(), arguments: command.into(), finished: true, exit_code,
            ..Default::default()
        }),
    }
}

fn fitting_window(items: Vec<ledger::Item>, dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, !dark);
    s.browser.initialized = true;
    s.flight = None;
    let pane = s.ledger.as_mut().unwrap();
    pane.items = std::iter::once(ledger::Item::User("Do this.".into())).chain(items).collect();
    pane.snapshot.items = pane.items.clone();
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = rune::Runtime::with_text(s, |s, cx| {
        let pane = s.ledger.as_ref().unwrap();
        col().w_full().child(crate::messages::message_column(&pane.items, "Locust", &Palette::new(cx.system_dark()), s))
    }, (780.0, 740.0), rune::Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn window_region(rt: &rune::Runtime<State>, prefix: &str) -> rune::ElementInfo {
    rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
        .unwrap_or_else(|| panic!("the actual thread must draw {prefix}"))
}

fn right(e: &rune::ElementInfo) -> f32 { e.rect[0] + e.rect[2] }

// Electron: a-turns-steps-read-like-claude-code.test.ts:136–150;
// ActivityCard.tsx:301–338,503–518 and shell.css:2018–2083.
// case: offers shorter forms: names give way to counts, then the last phrases to "and N more"
#[test]
fn the_actual_steps_row_refits_its_whole_words_after_the_fixed_marks_and_on_resize() {
    let full = "Edited a file, read a file, ran 2 commands, ran a search, listed a folder";
    let forms = [
        full,
        "Edited a file, read a file, ran 2 commands, ran a search and 1 more",
        "Edited a file, read a file, ran 2 commands and 2 more",
        "Edited a file, read a file and 3 more",
        "Edited a file and 4 more",
    ];
    let title = format!("Edited {LONG}, read NOTES.md, ran 2 commands, searched for approval, listed a folder");
    let fixture = || vec![
        edited("e1", LONG),
        shell("e2", "cat NOTES.md", ledger::Status::Done, None),
        shell("e3", "pnpm test", ledger::Status::Done, None),
        shell("e4", "pnpm tsc", ledger::Status::Done, None),
        shell("e5", "rg approval src", ledger::Status::Done, None),
        shell("e6", "ls -la", ledger::Status::Done, None),
    ];
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for (dark, smoothing) in [(true, rune::FontSmoothing::Off), (false, rune::FontSmoothing::On)] {
        let mut rt = fitting_window(fixture(), dark, smoothing);
        let arrow = "fold-arrow/synthetic-ledger/group/e1";
        let key = "fold-words/synthetic-ledger/group/e1";
        let count_key = "fold-counts/synthetic-ledger/group/e1";
        let gap = crate::look::tokens(dark).px("space-3");
        let wide = window_region(&rt, key);
        assert_eq!(wide.text.as_deref(), Some(full), "a wide thread uses the full form");
        assert_eq!(wide.help.as_deref(), Some(title.as_str()), "hover names every step while the line counts them");
        let wide_counts = window_region(&rt, count_key);
        let wide_arrow = window_region(&rt, arrow);
        let count_text: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text)
            .filter(|w| w == "+1" || w == "−1").collect();
        assert_eq!(count_text, ["+1", "−1"], "counts are separate from the fitting sentence");

        let ty = super::step_line_font(&crate::look::controls::Look::new(dark));
        let widths = forms.map(|f| rune::text::measure(f, &[], ty, None).0);
        let mut fitted = 0;
        for viewport in (175u16..=710).step_by(9).rev() {
            rt.set_viewport((viewport as f32, 740.0), 1.0);
            rt.frame(0.0);
            let words = window_region(&rt, key);
            let counts = window_region(&rt, count_key);
            let chevron = window_region(&rt, arrow);
            let group = window_region(&rt, "synthetic-ledger/group/e1");
            let avail = (group.rect[2] - wide_counts.rect[2] - wide_arrow.rect[2] - gap * 2.0).max(0.0);
            // ActivityCard.tsx:325 allows one CSS pixel of slop. Font smoothing/pixel
            // rounding can move the measured boundary slightly; exercise each interior.
            if widths.iter().any(|w| (*w - (avail + 1.0)).abs() < 2.0) { continue; }
            let wanted = widths.iter().position(|w| *w <= avail + 1.0).unwrap_or(widths.len() - 1);
            assert_eq!(words.text.as_deref(), Some(forms[wanted]), "first fitting sentence at width {viewport} (text room {avail})");
            assert_eq!(words.help.as_deref(), Some(title.as_str()), "the full-name tooltip survives shortening");
            assert_eq!(words.rect[3], wide.rect[3], "the summary is still one line");
            assert_eq!(counts.rect[2], wide_counts.rect[2], "counts do not give way");
            assert_eq!(chevron.rect[2], wide_arrow.rect[2], "chevron does not give way");
            assert!((counts.rect[0] - right(&words) - gap).abs() < 1.0, "the counts follow the selected words");
            assert!((chevron.rect[0] - right(&counts) - gap).abs() < 1.0, "the arrow follows the counts");
            assert!(right(&chevron) <= right(&group) + 1.0, "the whole line stays in its group");
            fitted |= 1 << wanted;
        }
        assert_eq!(fitted, 0b1_1111, "the sweep must exercise all five actual choices");
        rt.set_viewport((780.0, 740.0), 1.0);
        rt.frame(0.0);
        assert_eq!(window_region(&rt, key).text.as_deref(), Some(full), "widening retries the full form");
    }
}

// Electron: a-turns-steps-read-like-claude-code.test.ts:153–159;
// ActivityCard.tsx:310–325,503–509 and shell.css:2050–2065.
// case: leaves a thought out of a line with other steps, and has nothing shorter for a lone failure
#[test]
fn the_amber_failure_is_not_replaced_and_the_outcome_reserves_its_own_width() {
    let items = vec![shell("fail", "pnpm test", ledger::Status::Failed, Some("Run the tests"))];
    let mut rt = fitting_window(items, true, rune::FontSmoothing::Off);
    rt.set_viewport((180.0, 740.0), 1.0);
    rt.frame(0.0);
    let failure = window_region(&rt, "fold-words/synthetic-ledger/group/fail");
    let amber = crate::look::tokens(true).color("amber-text");
    assert_eq!(failure.text.as_deref(), Some("Failed to run the tests"), "a lone failure has no replacement sentence");
    assert_eq!(failure.text_color, Some(amber));
    assert_eq!(failure.help, None, "the words, not the ellipsis paint, decide whether there is a title");

    let items = vec![
        edited("e1", LONG),
        shell("e2", "cat NOTES.md", ledger::Status::Done, None),
        shell("e3", "pnpm test", ledger::Status::Failed, None),
        shell("e4", "rg approval src", ledger::Status::Done, None),
        shell("e5", "ls -la", ledger::Status::Done, None),
    ];
    let mut rt = fitting_window(items, true, rune::FontSmoothing::Off);
    let before = window_region(&rt, "fold-extra/synthetic-ledger/group/e1/");
    rt.set_viewport((250.0, 740.0), 1.0);
    rt.frame(0.0);
    let after = window_region(&rt, "fold-extra/synthetic-ledger/group/e1/");
    let word = window_region(&rt, "fold-words/synthetic-ledger/group/e1");
    assert_ne!(word.text.as_deref(), Some("Edited a file, read a file, ran a command, ran a search, listed a folder"),
        "the sentence gives way while the outcome stays");
    assert_eq!(after.rect[2], before.rect[2], "the failure outcome does not give way");
    assert!(after.rect[0] > right(&word), "the failure outcome follows the visible words");
    let amber_count = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("1 failed")).expect("the failure count is not hidden");
    assert_eq!(amber_count.text_color, Some(amber));
}

// missionView.ts:3092–3101,3442–3468; ActivityCard.tsx:771–818.
// The recorded typed tool, not a guess made from its label, decides the
// actual expanded command row and its terminal mark.
#[test]
fn job230_a_recorded_typed_commands_open_with_their_own_terminal_marks() {
    let case:serde_json::Value=include_str!("../../parity/recorded/steps.jsonl").lines()
        .map(|line|serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|case|case["name"]=="typed-command-not-name"&&case["running"]==false).unwrap();
    let mut t=ledger::Transcript::default();
    t.metadata=Some(ledger::Metadata{mission_id:"mission_fixture".into(),runtime:"codex".into(),..Default::default()});
    t.apply(case["events"].as_array().unwrap().iter().map(|event|serde_json::json!({"event":event})).collect());
    let items=t.items.into_iter().filter(|i|matches!(i,ledger::Item::Tool{..})).collect::<Vec<_>>();
    assert_eq!(items.len(),2);
    let first=activity_id(&items[0]).to_owned();
    let second=activity_id(&items[1]).to_owned();
    let fold=format!("recorded/group/{first}");
    let mut state=State::default();
    crate::scenes::ledger_scene(&mut state,false,false);
    state.browser.initialized=true;
    state.ledger.as_mut().unwrap().items=items;
    let mut rt=Box::new(rune::Runtime::new(state,
        |s,_|activity_group(&s.ledger.as_ref().unwrap().items,&Palette::new(true),s,"recorded"),
        (900.0,600.0),rune::Env::new(true,1.0)));
    rt.frame(0.0);
    for _ in 0..25 { rt.frame(0.016); }
    let elements=rt.elements();
    let fold_key=format!("fold/{fold}");
    let header=elements.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(fold_key.as_str()))
        .unwrap_or_else(||panic!("the recorded disclosure {fold_key}; drawn {:?}",elements.iter().map(|e|(&e.key,&e.text)).collect::<Vec<_>>()));
    let expected=case["groups"][0]["closed"]["segments"][0]["text"].as_str();
    assert!(elements.iter().any(|e|!e.exiting&&e.path.starts_with(&header.path)&&e.text.as_deref()==expected),
        "the visible disclosure says the recorded oracle's full words; drawn {:?}",elements.iter().map(|e|(&e.key,&e.text)).collect::<Vec<_>>());
    let (x,y)=rt.find(&fold_key).expect("recorded step disclosure");
    rt.pointer_down(x,y);rt.pointer_up(x,y);
    for _ in 0..25{rt.frame(0.016);}
    let all=rt.elements();
    let exact=|key:&str|all.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"));
    assert_eq!(exact(&format!("fold/{fold}")).expanded,Some(true));
    let a=exact(&format!("recorded/{first}/command"));
    let b=exact(&format!("recorded/{second}/command"));
    assert_eq!(a.text.as_deref(),Some("git status"));
    assert_eq!(b.text.as_deref(),Some("rg --files"));
    assert!(a.rect[1]<b.rect[1],"the command rows retain admission order");
    for (id,command) in [(&first,a),(&second,b)]{
        let terminal=exact(&format!("recorded/{id}/command-terminal"));
        assert!(terminal.rect[2]>0.0&&terminal.rect[0]<command.rect[0],"the real terminal icon is drawn beside {id}");
    }
}
