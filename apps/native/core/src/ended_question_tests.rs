use super::*;
use crate::ledger::Transcript;
use serde_json::json;
const ASK:&str="Here is what I found.\n\n<locust-ask>\nKeep the two callers on v2, or migrate them now?\n- Keep them on v2 :: Smaller change\n- Migrate all callers now :: Touches 4 more files\n</locust-ask>";
fn finished(texts:&[&str])->Vec<Item>{let mut t=Transcript::default();t.apply(texts.iter().enumerate().map(|(i,text)|json!({"recordType":"mission.event","event":{"type":"message.delta","sequence":i+1,"payload":{"itemId":if i==0 {"a"} else {"b"},"text":text,"operation":"append","final":true}}})).collect());t.items}
#[test] fn becomes_a_card_on_the_turn_a_person_can_answer(){assert_eq!(ended_question(&finished(&[ASK]),false,true).unwrap().options.len(),2);}
#[test] fn is_not_offered_on_an_earlier_turn_where_the_answer_already_exists(){assert!(ended_question(&finished(&[ASK]),false,false).is_none());}
#[test] fn is_not_offered_while_the_run_is_still_going(){assert!(ended_question(&finished(&[ASK]),true,true).is_none());}
#[test] fn is_taken_out_of_the_reply_bubble_so_it_is_never_asked_twice(){let items=finished(&[ASK]);let text=items.iter().find_map(|i|if let Item::Assistant{text,..}=i{Some(text.as_str())}else{None}).unwrap();assert_eq!(crate::protocol_tags::shown_text(text),"Here is what I found.");}
#[test] fn leaves_an_ordinary_finished_run_with_no_card(){assert!(ended_question(&finished(&["Done, two files changed."]),false,true).is_none());}
#[test] fn reads_the_last_final_message_not_an_earlier_one(){assert!(ended_question(&finished(&["First pass done.",ASK]),false,true).is_some());assert!(ended_question(&finished(&[ASK,"Done, all settled."]),false,true).is_none());}

// Review (14 Nov): only a provider-final message can end on a question; a streamed draft is not the answer.
#[test] fn a_draft_still_streaming_is_not_read_as_the_turns_question(){
    let mut t=Transcript::default();
    t.apply(vec![json!({"recordType":"mission.event","event":{"type":"message.delta","sequence":1,"payload":{"itemId":"a","text":ASK,"operation":"append","final":false}}})]);
    assert!(ended_question(&t.items,false,true).is_none());
}

fn ended_ask(body: &str) -> Option<crate::protocol_tags::DecisionRequest> {
    let reply = format!("<locust-ask>\n{body}\n</locust-ask>");
    ended_question(&finished(&[&reply]), false, true)
}

fn parsed_choices(body: &str) -> Vec<(String, Option<String>)> {
    ended_ask(body).unwrap().options.into_iter().map(|option| (option.label, option.note)).collect()
}

fn choice(label: &str, note: Option<&str>) -> (String, Option<String>) {
    (label.to_owned(), note.map(str::to_owned))
}

// apps/desktop/src/shared/decision.test.ts:17
// case: reads the dashed form the briefing teaches
#[test]
fn finished_decision_reads_the_dashed_form_the_briefing_teaches() {
    assert_eq!(parsed_choices("Which way?\n- Rewrite it :: slower, cleaner\n- Patch it :: quicker, riskier"),
               [choice("Rewrite it", Some("slower, cleaner")), choice("Patch it", Some("quicker, riskier"))]);
}

// apps/desktop/src/shared/decision.test.ts:22
// case: reads a NUMBERED list, which used to produce no card at all
#[test]
fn finished_decision_reads_both_numbered_list_forms() {
    for mark in ['.', ')'] {
        let body = format!("Which way?\n1{mark} Rewrite it :: slower, cleaner\n2{mark} Patch it :: quicker, riskier");
        assert_eq!(parsed_choices(&body),
                   [choice("Rewrite it", Some("slower, cleaner")), choice("Patch it", Some("quicker, riskier"))]);
    }
}

// apps/desktop/src/shared/decision.test.ts:32
// case: still reads asterisks
#[test]
fn finished_decision_still_reads_asterisks() {
    assert_eq!(parsed_choices("Which way?\n* Rewrite it\n* Patch it"),
               [choice("Rewrite it", None), choice("Patch it", None)]);
}

// apps/desktop/src/shared/decision.test.ts:37
// case: does not turn an ordinary numbered sentence into an option
#[test]
fn finished_decision_does_not_turn_ordinary_numbers_into_choices() {
    assert!(ended_ask("I found 2 files.\nThere were 3 problems.").is_none());
}

// apps/desktop/src/shared/decision.test.ts:48
// case: is named by what it says instead
#[test]
fn finished_decision_names_template_choices_by_what_they_say() {
    assert_eq!(parsed_choices("How do you want the file creation handled, given write tools are disabled in this mode?\n- The first option :: Re-run with write/shell enabled, and I create forbidden-ask.txt\n- The second option :: Leave it undone; I only report the README values"),
               [choice("Re-run with write/shell enabled, and I create forbidden-ask.txt", None),
                choice("Leave it undone; I only report the README values", None)]);
}

// apps/desktop/src/shared/decision.test.ts:62
// case: keeps a real name that happens to mention an option
#[test]
fn finished_decision_keeps_real_names_that_mention_an_option() {
    assert_eq!(parsed_choices("Which?\n- Keep the old option :: safer\n- Drop it :: simpler"),
               [choice("Keep the old option", Some("safer")), choice("Drop it", Some("simpler"))]);
}
