//! Electron's `main/approvals-come-only-from-the-window.test.ts` (A2.16): an approval is answered only by a person,
//! never by anything a teammate writes. In the native app every answer goes through `Channel::decide`, and this keeps
//! the places that call it to: the channel itself (`approval.rs`), the window's two funnels in `native.rs`
//! (`decide_approval`, `answer_approval`), the engine wire the window drives (`engine_process.rs`, `engine_api.rs`),
//! and the window's own presses (`src/ui`, `src/quick.rs`). A new caller (a relay path, a block parser) fails here and
//! has to say why it may. The phone on the home Wi-Fi (`phone_calls.rs`) and the opted-in editor's own turn
//! (`door.rs`, only `Editors::answer`) and the browser the person paired (`desk_actions.rs`) say why below; Electron's chat-app callers
//! are a networked feature native does not have.

use std::path::{Path, PathBuf};

/// `text` without its inline test modules. Only a module that opens at the margin is left out, to its closing brace: a
/// line gated for tests in the middle of a file (door.rs's `before_accept`) once hid everything after it from this check.
fn live(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let (mut kept, mut at) = (String::new(), 0);
    while at < lines.len() {
        if lines[at].starts_with("#[cfg(test)]") || lines[at].starts_with("#[cfg(all(test") {
            let item = (at + 1..lines.len()).find(|n| !lines[*n].starts_with("#[")).unwrap_or(at);
            if lines[item].contains("mod ") && lines[item].ends_with('{') {
                at = (item..lines.len()).find(|n| lines[*n] == "}").expect("the test module's end") + 1;
                continue;
            }
        }
        kept.push_str(lines[at]);
        kept.push('\n');
        at += 1;
    }
    kept
}

/// Every `.rs` file under `dir`, with its text outside any inline test module, test files left out.
fn sources(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name == "tests.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        out.push((path, live(&text)));
    }
}

// case: is only the approval holders and the window handler
#[test]
fn only_the_channel_the_windows_funnels_and_a_persons_press_answer_an_approval() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut all = Vec::new();
    sources(&root.join("core/src"), &mut all);
    sources(&root.join("src"), &mut all);
    let allowed = |path: &Path| {
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        // phone_calls.rs: a phone paired by its code is the person, answering a card as the window's press does
        // (Electron's phoneCalls.decide); a page or a teammate's words never reach it (PHONE-NOTES.md).
        // door.rs: an editor's session answering its own current turn's card, once, only while the person has turned on
        // "Let editors answer cards for their own turns" (locust-cli-sessions.ts `answer`); held below to that one place.
        // desk_actions.rs: the person's own press in a browser they paired, over the sealed link; Electron's desk sends it
        // to the same handler as the window's (desk-calls.ts:276), Allow once or Deny, never Always; held below.
        matches!(rel.as_str(), "core/src/approval.rs" | "core/src/native.rs" | "core/src/engine_process.rs" | "core/src/engine_api.rs" | "src/quick.rs" | "core/src/phone_calls.rs" | "core/src/door.rs" | "core/src/desk_actions.rs")
            || rel.starts_with("src/ui/")
    };
    let callers: Vec<String> = all
        .iter()
        .filter(|(_, text)| text.contains(".decide("))
        .filter(|(path, _)| !allowed(path))
        .map(|(path, _)| path.display().to_string())
        .collect();
    assert_eq!(callers, Vec::<String>::new(), "a new caller of decide has to say why it may");

    // In door.rs, the editors' own answer and nothing else: none of the door's tools for other apps answers a card.
    let door = &all.iter().find(|(p, _)| p.ends_with("core/src/door.rs")).unwrap().1;
    let lines: Vec<&str> = door.lines().collect();
    let in_door: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.contains(".decide("))
        .map(|(at, _)| lines[..=at].iter().rev().find_map(|l| l.trim_start().strip_prefix("fn ").and_then(|f| f.split('(').next())).unwrap_or(""))
        .collect();
    assert_eq!(in_door, vec!["answer"], "in door.rs only an editor's session answers its own card");

    // In desk_actions.rs, one place, and "always" is turned away before it: a browser never makes a standing grant.
    let desk = &all.iter().find(|(p, _)| p.ends_with("core/src/desk_actions.rs")).unwrap().1;
    assert_eq!(desk.matches(".decide(").count(), 1, "one road from a paired browser");
    let its = &desk[desk.find("\nfn decide(engine").expect("the browser's answer")..];
    let refused = its.find(r#"if request["decision"] == "approve-always" { return Err("#).expect("always is refused");
    assert!(refused < its.find("engine.answer(").unwrap() && refused < its.find("engine.decide(").expect("in that function"));
    // Only the desk's own registration hands it a call, and that table is reached through desk_host's pairing.
    let hands: Vec<_> = all.iter().filter(|(_, text)| text.contains("desk_actions::answer(")).map(|(p, _)| p.file_name().unwrap().to_owned()).collect();
    assert_eq!(hands, ["desk_reads.rs"]);

    // In native.rs, the window's two funnels and nothing else.
    let native = &all.iter().find(|(p, _)| p.ends_with("core/src/native.rs")).unwrap().1;
    let lines: Vec<&str> = native.lines().collect();
    let funnels: Vec<String> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.contains(".decide("))
        .map(|(at, _)| {
            lines[..=at].iter().rev().find_map(|l| l.trim_start().strip_prefix("pub fn ").and_then(|f| f.split('(').next())).unwrap_or("").to_owned()
        })
        .collect();
    assert_eq!(funnels, ["answer_approval", "decide_approval"]);
}

#[test]
fn a_gate_in_the_middle_of_a_file_hides_nothing_after_it() {
    let text = "struct Door {\n    #[cfg(all(test, unix))]\n    hook: (),\n}\n#[cfg(test)]\nmod tests {\n    fn t() {\n        ch.decide(1);\n    }\n}\nfn later() {\n    api().decide(2);\n}\n#[cfg(test)]\n#[path = \"x_tests.rs\"]\nmod x_tests;\n";
    let live = live(text);
    assert!(live.contains("api().decide(2);") && !live.contains("ch.decide(1);"), "{live}");
}
