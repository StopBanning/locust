//! Electron's `a-commands-card-says-unknown-once.test.tsx` (both cases) and `a-commands-card-says-what-it-is-for.test.tsx`
//! (3 of 5 cases, plus `command_plain::plain_command`'s `careful` flag), drawn headless through `approval_card`.
//! Not checked in Rust: Electron's `phone-page.ts` is not in native.
use super::*;
use locust_core::approval::{Kind, Request};
use locust_core::command_plain::plain_command;
use rune::{Env, Runtime};

fn view(s: &State, _: &mut Cx<State>) -> El {
    col().w_full().child(approval_card(s, &Palette::new(true)))
}
fn asked(detail: &str) -> Request {
    Request {
        approval_id: "ap_1".into(),
        mission_id: "mission_1".into(),
        runtime: "copilot".into(),
        kind: Kind::Command,
        summary: "Run a command".into(),
        detail: detail.into(),
        cwd: Some("C:\\work".into()),
        requested_at: "2026-10-10T22:00:00.000Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false, answer_in: None, claude_input: None,
        questions: vec![],
    }
}
fn drawn(req: Request) -> String {
    let mut state = State::default();
    state.pending_approvals = vec![req];
    let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    receipt_words(&rt.elements())
}

/// The card as words: each receipt row as its label says it ("In short: ..."), the way a screen reader reads Electron's
/// `<dt>`/`<dd>` pair, and every other text as drawn.
fn receipt_words(els: &[rune::ElementInfo]) -> String {
    let row = |e: &rune::ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("approval-row-"));
    let in_row = |mut i: usize| {
        while let Some(up) = els[i].parent {
            if row(&els[up]) {
                return true;
            }
            i = up;
        }
        false
    };
    els.iter()
        .enumerate()
        .filter_map(|(i, e)| if row(e) { e.label.clone() } else if in_row(i) { None } else { e.text.clone() })
        .collect::<Vec<_>>()
        .join("\n")
}

// case: are one row when Locust can tell nothing about them
// Deliberate difference (REVIEW-ui-changes-2026-11-26.md change 5, Colin's yes 26 Nov): Electron keeps a single "Effects:
// Unknown…" row on every command (ApprovalCard.tsx:416–433); here an ordinary command about which nothing is known draws
// no Effects row at all, and a careful one keeps the single "Unknown…" row (the next test).
#[test]
fn draw_no_effects_row_when_nothing_is_known_and_nothing_is_risky() {
    let said = drawn(asked("touch hello.txt"));
    assert!(!said.contains("Effects:"), "{said}");
    assert!(!said.contains("Data sent:"));
    assert!(!said.contains("Reversible:"));
    assert!(!said.contains("Unknown"), "{said}");
}

#[test]
fn keep_the_one_unknown_row_for_a_careful_command() {
    let said = drawn(asked("rm -rf build"));
    assert!(said.contains("Effects: Unknown. Locust cannot tell what a command sends or undo what it does; it can do anything the sandbox allows."), "{said}");
    assert_eq!(said.matches("Unknown").count(), 1);
}

// case: stay two rows whenever either row knows something
#[test]
fn stay_two_rows_whenever_either_row_knows_something() {
    let network = drawn(asked("curl https://example.com -o page.html"));
    assert!(network.contains("Data sent: This command can reach the network."), "{network}");
    assert!(network.contains("Reversible:"));
    assert!(!network.contains("Effects:"));

    let mut said_req = asked("echo LOCUST-ACP-OK > approved.txt");
    said_req.reversible_says = Some("Nothing on this machine is changed by a fetch.".into());
    let said = drawn(said_req);
    assert!(said.contains("Reversible: Nothing on this machine is changed by a fetch."), "{said}");
    assert!(said.contains("Data sent:"));

    let mut edit_req = asked("cart.py");
    edit_req.kind = Kind::FileChange;
    edit_req.summary = "Edit a file".into();
    let edit = drawn(edit_req);
    assert!(edit.contains("Data sent: Nothing. The change is written to this machine and sent nowhere."), "{edit}");
    assert!(edit.contains("Reversible:"));
    assert!(!edit.contains("Effects:"));
}

// case: says what a forced push does, under the command, in amber
#[test]
fn says_what_a_forced_push_does_under_the_command() {
    let mut req = asked("git push --force origin main");
    req.runtime = "claude".into();
    req.cwd = Some("C:\\work\\shop".into());
    let said = drawn(req);
    assert!(said.contains("In short: Replaces main on origin with this computer’s version: commits there that are not on this computer are lost."), "{said}");
    let exact = said.find("Exact:").expect("Exact");
    let in_short = said.find("In short:").expect("In short");
    let where_at = said.find("Where:").expect("Where");
    assert!(exact < in_short && in_short < where_at);
    assert!(plain_command("git push --force origin main").unwrap().careful);
}

// case: says it plainly, without amber, for one that only looks
#[test]
fn says_it_plainly_for_one_that_only_looks() {
    let said = drawn(asked("git status"));
    assert!(said.contains("In short: Shows which files have changed. It only looks."), "{said}");
    assert!(!plain_command("git status").unwrap().careful);
}

// case: has no such row for a command it cannot read all of, or for a file change
#[test]
fn has_no_such_row_for_a_command_it_cannot_read_all_of_or_for_a_file_change() {
    assert!(!drawn(asked("npm test && ./deploy.sh")).contains("In short:"));
    let mut edit = asked("rm -rf dist");
    edit.kind = Kind::FileChange;
    edit.summary = "Edit a file".into();
    assert!(!drawn(edit).contains("In short:"));
}

// case: is amber on the card as a reach is
#[test]
fn is_amber_on_the_card_as_a_reach_is() {
    let draw_els = |req: Request| {
        let mut state = State::default();
        state.pending_approvals = vec![req];
        let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements()
    };

    let forced = draw_els(asked("git push --force origin main"));
    // `.lc-receipt dd.lc-approval__plain[data-careful]`: amber text; otherwise the receipt's own secondary.
    let l = crate::look::controls::Look::new(true);
    let plain_careful = forced.iter().find(|e| e.key.as_deref() == Some("approval-plain")).expect("approval-plain");
    assert_eq!(plain_careful.text_color, Some(l.c("amber-text")));

    let reach_els = draw_els(asked("shutdown /r /t 0"));
    let reach = reach_els.iter().find(|e| e.key.as_deref() == Some("approval-reach")).expect("approval-reach");
    assert_eq!(plain_careful.text_color, reach.text_color);

    let status = draw_els(asked("git status"));
    let plain_safe = status.iter().find(|e| e.key.as_deref() == Some("approval-plain")).expect("approval-plain");
    assert_eq!(plain_safe.text_color, Some(l.c("text-secondary")));
    assert_ne!(plain_safe.text_color, Some(l.c("amber-text")));
}

// case: goes to the phone with the command itself
#[test]
fn goes_to_the_phone_with_the_command_itself() {
    let waiting = locust_core::phone_calls::phone_waiting(&asked("git push --force origin main"), Some("Wren".into()));
    assert_eq!(waiting.exact.as_deref(), Some("git push --force origin main"));
    let plain = waiting.plain.expect("plain summary on phone");
    assert_eq!(plain.said, "Replaces main on origin with this computer’s version: commits there that are not on this computer are lost.");
    assert!(plain.careful);

    let mut q = asked("Which branch?");
    q.kind = Kind::Question;
    let q_waiting = locust_core::phone_calls::phone_waiting(&q, Some("Wren".into()));
    assert!(q_waiting.exact.is_none());
    assert!(q_waiting.plain.is_none());
}
