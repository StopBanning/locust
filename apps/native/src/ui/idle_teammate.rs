use super::*;
use serde_json::Value;

// The role defaults and empty-folder variants are IdleTeammate.tsx's words.
fn role_starters(role: &str) -> Vec<String> {
    let words: &[&str] = match role {
        "Code & Migrations" => &[
            "Read this project and tell me what it does, in one paragraph.",
            "Find the riskiest file in this repo and explain why.",
            "What would break first if traffic doubled?",
        ],
        "Research & Briefs" => &[
            "Summarize what is in this folder, for someone seeing it for the first time.",
            "List the decisions already made here that would be expensive to reverse.",
            "What would you want to know before you started on anything here?",
        ],
        "Ops & Scheduling" => &[
            "What work here repeats, and which of it could run on a schedule?",
            "Which failures here would nobody notice for a week?",
            "Make me a checklist for the routine work this folder seems to need.",
        ],
        "Docs & QA" => &[
            "Find anything written here that no longer matches what it describes.",
            "What here is unchecked that would hurt most if it were wrong?",
            "Read the main document here and tell me what a new reader would still get wrong.",
        ],
        "Data & Reporting" => &[
            "Find the numbers in this folder and say where each one comes from.",
            "What would a weekly summary of the work here contain?",
            "Which figure here would you check first, and why?",
        ],
        "Chief of Staff" => &[
            "Look at the team and tell me who should take what.",
            "Ask each teammate for one thing they would do first, and bring me the list.",
            "What is the state of the work here? Delegate the reading and report back.",
        ],
        _ => &[
            "What can you help me with? Give me three concrete examples.",
            "Ask me three questions about what I need, then suggest where to start.",
            "Look at the files in this folder and tell me what you could do with them.",
        ],
    };
    words.iter().map(|s| (*s).into()).collect()
}
fn fresh_role_starters(role: &str) -> Vec<String> {
    let words: &[&str] = match role {
        "Code & Migrations" => &[
            "Make a small web page here that shows today's date and a quote, and tell me how to open it.",
            "Ask me what I want to build, then set up its first files here.",
            "Write a small script here that renames photos by the date they were taken, and explain how to run it.",
        ],
        "Research & Briefs" => &[
            "Ask me what I am researching, then write a one-page brief on it, with sources.",
            "Compare three ways to make a simple website today: what each costs and how hard it is, with sources.",
            "What should I know before I start a project like mine? Ask me two questions first.",
        ],
        "Ops & Scheduling" => &[
            "Ask me what I do every week, then say which of it could run on a schedule.",
            "Write a weekly plan I can fill in each Monday, as a file here.",
            "Make me a checklist for the routine work of a small business, as a file here.",
        ],
        "Docs & QA" => &[
            "Write me a checklist for testing a website before I share it.",
            "Ask me about a project of mine, then write the README it should have.",
            "Explain what a careful review looks for, with one short example of each point.",
        ],
        "Data & Reporting" => &[
            "Make me a monthly budget spreadsheet here, with categories, totals and a line for savings.",
            "Make a spreadsheet here to track hours worked, with a weekly total.",
            "Ask me what I want to keep track of, then set up a spreadsheet for it here.",
        ],
        "Chief of Staff" => &[
            "Look at the team and tell me who should take what.",
            "Ask each teammate for one thing they would do first, and bring me the list.",
            "Ask me what I am working on, then split it between the team.",
        ],
        _ => &[
            "What can you help me with? Give me three concrete examples.",
            "Ask me three questions about what I need, then suggest where to start.",
            "Make something small here that shows what you can do, and tell me how to open it.",
        ],
    };
    words.iter().map(|s| (*s).into()).collect()
}

fn starters(entry: &Value, role: &str, fresh: bool) -> Vec<String> {
    let own = entry["starters"].as_array().map(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    if fresh {
        if let Some(own) = &own {
            let refs: Vec<_> = own.iter().map(String::as_str).collect();
            if let Some(words) = crate::starters::fresh_starters_for(&refs) {
                return words.iter().map(|s| (*s).into()).collect();
            }
        } else {
            return fresh_role_starters(role);
        }
    }
    own.unwrap_or_else(|| role_starters(role))
}
/// The existing freshness window is opportunistic, not a new idle timer.
/// Electron refreshes on opening a folder/after history changes (App.tsx
/// 7465–7476); the old draw also noticed the first file another app wrote.
const FOLDER_EMPTY_FRESH: std::time::Duration = std::time::Duration::from_secs(2);
type FolderAnswer = (std::path::PathBuf, Option<bool>);

#[derive(Default)]
pub(super) struct FolderEmptyRead {
    asked: std::cell::RefCell<Option<(std::path::PathBuf, std::time::Instant)>>,
    pub(super) job: Latest<FolderAnswer>,
    #[cfg(test)]
    pub(super) read: Option<std::sync::Arc<dyn Fn(&std::path::Path) -> Option<bool> + Send + Sync>>,
}

fn folder_of(s: &State, mate: &Teammate) -> Option<std::path::PathBuf> {
    mate.folder.as_deref().filter(|f| !f.is_empty()).or(s.home.folder_path.as_deref()).map(Into::into)
}

/// A draw only looks at the last known answer and schedules a bounded-key
/// worker if needed. Repainting cannot rewalk a directory; while the worker
/// holds, the same-folder starters remain where they were.
pub(super) fn folder_holds_nothing_yet(s: &State, mate: &Teammate) -> bool {
    let Some(folder) = folder_of(s, mate) else { return false; };
    let now = std::time::Instant::now();
    let mut asked = s.folder_empty_read.asked.borrow_mut();
    let due = asked.as_ref().is_none_or(|(path, at)| path != &folder
        || (!s.folder_empty_read.job.is_pending() && now.saturating_duration_since(*at) >= FOLDER_EMPTY_FRESH));
    if due {
        *asked = Some((folder.clone(), now));
        #[cfg(test)]
        let read = s.folder_empty_read.read.clone();
        s.folder_empty_read.job.request(folder.clone(), move |path| {
            #[cfg(test)]
            let empty = read.as_ref().map_or_else(|| locust_core::folders::checked_holds_nothing_yet(&path), |read| read(&path));
            #[cfg(not(test))]
            let empty = locust_core::folders::checked_holds_nothing_yet(&path);
            (path, empty)
        });
    }
    s.folder_empty_seen.borrow().as_ref().is_some_and(|(path, _, empty)| path == &folder && *empty)
}

/// Only land an answer for the still-shown idle folder, not an abandoned
/// conversation/page. None is unknown; the held state never becomes empty
/// or nonempty merely because the directory could not be read.
pub(super) fn poll_folder(s: &mut State) -> bool {
    let current = if crate::pages::is(s, crate::pages::Page::Conversation) && s.ledger.is_none() {
        composer_target(s).filter(|target| target.conversation.is_none_or(|c| c.turns.is_empty()))
            .and_then(|target| folder_of(s, target.teammate))
    } else { None };
    if s.folder_empty_read.asked.borrow().as_ref().is_some_and(|(path, _)| Some(path) != current.as_ref()) {
        s.folder_empty_read.job.cancel();
        *s.folder_empty_read.asked.borrow_mut() = None;
        return false;
    }
    let Some((path, Some(empty))) = s.folder_empty_read.job.take() else { return false; };
    if Some(&path) != current.as_ref() { return false; }
    let seen = s.folder_empty_seen.get_mut();
    let changed = seen.as_ref().is_none_or(|(old, _, was_empty)| old != &path || *was_empty != empty);
    *seen = Some((path, std::time::Instant::now(), empty));
    changed
}

#[cfg(test)]
pub(super) fn folder_due_for_test(s: &mut State) {
    let (_, at) = s.folder_empty_read.asked.get_mut().as_mut().expect("the worker was asked");
    *at = at.checked_sub(std::time::Duration::from_secs(3)).unwrap();
}

fn description(role: &str) -> Option<&'static str> {
    Some(match role {
        "Code & Migrations" => "Repo work, refactors, test runs",
        "Research & Briefs" => "Reading, comparing, summarising",
        "Ops & Scheduling" => "Routine jobs and reminders",
        "Docs & QA" => "Written output and checking",
        "Data & Reporting" => "Spreadsheets, figures, digests",
        "Chief of Staff" => "Routes work to the team, reports back",
        _ => return None,
    })
}
/// App.tsx:9966 (3f8b2e0b2) `canStart={busyRun === undefined}`, and `busyRun` is the run on screen (7363): a teammate
/// at work in another conversation can be given a second one.
fn can_start(s: &State) -> bool {
    !turn_running(s)
}

/// Why this teammate cannot start at all, as App.tsx:9979-9996 (3f8b2e0b2) words it (`blocked`): a route on an added
/// account that is not signed in names the account; otherwise a teammate whose status is blocked says its AI agent is
/// not signed in, with the line to run where the agent has one. Before discovery answers, the boot sweep's proven
/// outcomes stand for that status, as the Team cards read them (home_panel `runtime_blocked_label`).
pub(super) fn blocked_sentence(s: &State, mate: &Teammate) -> Option<String> {
    if let Some(account) = mate.account.as_deref() {
        // Not read yet, or not readable: that is not an account taken away. The send itself says if it is signed out.
        if !s.agent_accounts.known() { return None; }
        let accounts = &s.agent_accounts.accounts;
        if accounts.iter().any(|a| a.id == account && a.state == locust_core::agent_accounts::AccountState::Ready) {
            return None;
        }
        // agentAccounts.ts:28 `accountName`: the added account's name, or "Removed account".
        let name = accounts.iter().find(|a| a.id == account).map_or("Removed account", |a| a.name.as_str());
        return Some(format!("Sign in to {name} in Settings > AI agents before {} starts.", mate.name));
    }
    let blocked = match s.settings_panel.agents {
        Some(_) => crate::teammate_faces::views(s).get(&mate.id).is_some_and(|v| v.status == locust_core::face_status::TeammateStatus::Blocked),
        None => s
            .home
            .boot
            .probes
            .iter()
            .any(|probe| Some(probe.id.as_str()) == mate.runtime.as_deref() && matches!(probe.outcome, Some("missing") | Some("needs-signin"))),
    };
    if !blocked {
        return None;
    }
    let theirs = crate::home_panel::runtime_of_teammate(s, &mate.id, mate.runtime.as_deref());
    let named = match theirs {
        Some(id) if locust_core::route_at_start::is_mission_runtime(id) => locust_core::carry_on::display_name(id),
        _ => "Their AI agent",
    };
    let first = format!("{named} is not signed in, so {} cannot start yet.", mate.name);
    Some(match theirs.and_then(|id| locust_core::agents::sign_in_command(id, false)) {
        Some(command) => format!("{first} Sign in from Settings > AI agents, or {command} in a terminal."),
        None => first,
    })
}

pub(super) fn view(s: &State, mate: &Teammate, p: &Palette, max_width: f32) -> El {
    let l = crate::look::controls::Look::of(p);
    let entry = s.people_panel.team["teammates"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|e| e["teammateId"].as_str() == Some(&mate.id))
        })
        .unwrap_or(&Value::Null);
    let role = entry["role"].as_str().unwrap_or(&mate.role);
    let label = if role == "Custom" {
        entry["roleTitle"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(role)
    } else {
        role
    };
    let about = description(role)
        .map(|d| format!(" · {d}"))
        .unwrap_or_default();
    // IdleTeammate.tsx uses a plain h1: Chromium's 2em bold heading with .67em block
    // margins. Its face stays on the preceding line, against the same left edge.
    let space = l.t.px("space-5");
    let body = col()
        .key("idle-column")
        .w_full()
        .max_w(max_width)
        .items_start()
        .gap(space)
        // The face you are about to talk to: it listens as you type, and is itself meanwhile (IdleTeammate.tsx:163-164).
        .child(crate::look::faces::bot_face(
            s,
            "idle-teammate",
            &mate.id,
            56.0,
            crate::look::faces::BotFaceOpts {
                motion: locust_core::bot_rig::BotMotionLevel::Subtle,
                hears: true,
                ..Default::default()
            },
            &l,
        ))
        .child(text(mate.name.clone())
            .key("idle-name")
            .role("heading")
            .level(1)
            .font(type_::IDLE_GREETING)
            .my(0.67 * type_::IDLE_GREETING.size)
            .color(p.text)
            .wrap())
        .child(
            text(format!(
                "{label}{about}. {}",
                locust_core::mode_facts::mode_sentence(s.composer_mode.as_deref().unwrap_or(&mate.runs_in))
            ))
            .key("idle-description")
            .font(type_::BODY)
            .color(l.c("text-muted"))
            .wrap(),
        );
    let blocked = blocked_sentence(s, mate);
    let able = can_start(s);
    let mut choices = col().key("idle-starters").w_full().gap(l.t.px("space-4"));
    for (i, prompt) in starters(entry, role, folder_holds_nothing_yet(s, mate))
        .into_iter()
        .enumerate()
    {
        // IdleTeammate.tsx:177 `disabled={!canStart || blocked !== undefined}`.
        let enabled = able && blocked.is_none();
        let mut button = row()
            .w_full()
            // Rune draws its border without taking space; CSS includes it in the inset.
            .padding(space + 1.0)
            .radius(l.t.px("radius-card"))
            .border(1.0, l.c("border-card"))
            .fill(l.c("bg-raised"))
            .opacity(if enabled { 1.0 } else { 0.5 })
            .focusable(enabled)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .role("button")
            .label(prompt.clone())
            .key(format!("idle-starter-{i}"))
            .child(
                text(prompt.clone())
                    .key(format!("idle-words-{i}"))
                    .font(type_::BODY)
                    .color(l.c("text-secondary"))
                    .group_color(l.c("text-primary"))
                    .w_full()
                    .wrap(),
            );
        if enabled {
            // `.lc-starter:hover:not(:disabled)` (shell.css:15479-15483): the control ground, the hover edge and the words
            // in primary, all three.
            button = button.hover(l.c("bg-control")).hover_border(l.c("hover-border")).hover_group();
            let teammate_id = mate.id.clone();
            button = button.on_press_tx(move |s: &mut State, tx: &mut Tx| {
                // The drawn button may be a frame old: a run that started, or a sign-in that lapsed, since it was drawn
                // leaves it disabled in Electron (`disabled` is re-rendered with the state), so it does nothing here.
                let Some(mate) = s.teammates.iter().find(|t| t.id == teammate_id).cloned() else { return };
                if !can_start(s) || blocked_sentence(s, &mate).is_some() {
                    return;
                }
                // App.tsx:10062 starts it without touching the box. Held or refused, it waits in the box only if that is empty.
                if let Some(words) = send_beside_the_box(s, tx, prompt.clone())
                    && s.draft.text.is_empty() && s.attached.is_empty()
                {
                    s.draft.replace_text(words);
                }
            });
        }
        choices = choices.child(button);
    }
    let body = body.child(choices).child(
        row().w_full().justify_center().child(
            // IdleTeammate.tsx:185-191: the reason it cannot start, in `lc-tone-red` (`--lc-red-text`, shell.css:19132);
            // else the invitation while it can start. The only unblocked refusal here is a running turn.
            text(match &blocked {
                Some(why) => why.clone(),
                None if able => crate::starters::PICK_ONE.to_owned(),
                None => "A turn is already running.".to_owned(),
            })
                .key("idle-hint")
                .font(type_::IDLE_HINT)
                .color(if blocked.is_some() { l.c("red-text") } else { l.c("text-muted") })
                .align(Align::Center)
                .wrap(),
        )
    );
    // Equal flexible spacers match the two auto margins of lc-empty__inner.
    // They vanish in a short window so the top stays reachable and the rest scrolls.
    // Its own key, not the thread's "messages": Rune keeps a scroller's state by key, and this one never sticks to the
    // bottom, so a thread that loads in its place took that state and opened above its newest message (the dot's job 36
    // full run, window_drive_tests::scrolling_up_shows_way_down_working_says_so_and_pressing_returns_to_bottom).
    col().key("idle-teammate-scroll").w_full().grow(1.0).min_h(0.0)
        .px(crate::home_panel::empty_side_inset(&l))
        .py(l.t.px("space-8"))
        .items_center()
        .scroll(ScrollSpec { stick_bottom: false })
        .child(el().grow(1.0))
        .child(body)
        .child(el().grow(1.0))
}

#[cfg(test)]
#[path = "idle_teammate_layout_tests.rs"]
mod layout_tests;

#[cfg(test)]
#[path = "new_person_tests.rs"]
mod new_person_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::starters::{TEAM_TEMPLATES, TemplateTeammate};
    fn made(m: &TemplateTeammate) -> Value {
        serde_json::json!({"teammateId": format!("tm_{}", m.name.to_lowercase()), "name":m.name,
            "hue":m.hue,"role":m.role,"roleTitle":m.role_title,"starters":m.starters,"createdAt":"2026-09-26T09:00:00.000Z"})
    }
    fn state(entry: Value) -> State {
        let mut s = State::default();
        s.demo = true;
        s.teammates = vec![Teammate {
            id: entry["teammateId"].as_str().unwrap().into(),
            name: entry["name"].as_str().unwrap().into(),
            role: entry["role"].as_str().unwrap().into(),
            runtime: None,
            model: None,
            account: None,
            busy: false,
            runs_in: "accept-edits".into(),
            folder: None,
        }];
        s.selected = 0;
        s.conversations
            .insert(s.teammates[0].id.clone(), Conversation::default());
        s.people_panel.team = serde_json::json!({"teammates":[entry]});
        s
    }
    fn draw(entry: Value) -> Vec<(Option<String>, Option<String>)> {
        let mut rt = rune::Runtime::new(
            state(entry),
            |s, _| crate::thread_view::thread_view(s, &Palette::new(true)),
            (1200.0, 1800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements().into_iter().map(|e| (e.key, e.text)).collect()
    }
    fn words(entry: Value) -> String {
        draw(entry)
            .into_iter()
            .filter_map(|e| e.1)
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn no_code(s: &str) {
        assert!(
            !regex::Regex::new(r"(?i)\b(code|codebase|repo|repository|pull request|README)\b")
                .unwrap()
                .is_match(s),
            "{s}"
        );
    }
    // case: offers a template teammate's own first messages
    #[test]
    fn offers_a_template_teammates_own_first_messages() {
        for template in &TEAM_TEMPLATES {
            for mate in template.teammates {
                let shown = words(made(mate));
                for starter in mate.starters {
                    assert!(shown.contains(starter), "{}: {shown}", mate.name);
                }
            }
        }
    }
    // case: never offers code to the money or the writing team
    #[test]
    fn never_offers_code_to_the_money_or_the_writing_team() {
        for template in TEAM_TEMPLATES
            .iter()
            .filter(|t| t.template_id != "software")
        {
            for mate in template.teammates {
                for starter in mate.starters {
                    no_code(starter);
                }
                let shown = words(made(mate));
                assert!(
                    !shown.contains("codebase") && !shown.contains("reads this workspace"),
                    "{shown}"
                );
            }
        }
    }
    // case: never asks a non-coder for a page the app would only show as code
    #[test]
    fn never_asks_a_non_coder_for_a_page_the_app_would_only_show_as_code() {
        let pattern = regex::Regex::new(r"(?i)\b(HTML|CSS|JavaScript|website|web page)\b").unwrap();
        for template in TEAM_TEMPLATES
            .iter()
            .filter(|t| t.template_id != "software")
        {
            for mate in template.teammates {
                for starter in mate.starters {
                    assert!(!pattern.is_match(starter), "{starter}");
                }
            }
        }
    }
    // case: says what the role is for, not that every role reads the workspace
    #[test]
    fn says_what_the_role_is_for_not_that_every_role_reads_the_workspace() {
        assert!(
            words(made(&TEAM_TEMPLATES[1].teammates[0]))
                .contains("Research & Briefs · Reading, comparing, summarising.")
        );
        assert!(words(made(&TEAM_TEMPLATES[2].teammates[0])).contains("Writer. Edit is on"));
    }
    // case: offers a hand-made teammate its role's, and speaks of code only for the roles that are code
    #[test]
    fn offers_a_hand_made_teammate_its_roles_and_speaks_of_code_only_for_the_roles_that_are_code() {
        let hand = |role| serde_json::json!({"teammateId":"tm_hand","name":"Hand","hue":"lime","role":role,"createdAt":"2026-09-26T09:00:00.000Z"});
        assert!(words(hand("Code & Migrations")).contains("Find the riskiest file in this repo"));
        for role in [
            "Research & Briefs",
            "Ops & Scheduling",
            "Docs & QA",
            "Data & Reporting",
            "Chief of Staff",
            "Custom",
        ] {
            let elements = draw(hand(role));
            let buttons: Vec<_> = elements
                .iter()
                .filter(|e| {
                    e.0.as_deref()
                        .is_some_and(|k| k.starts_with("idle-starter-"))
                })
                .collect();
            assert_eq!(buttons.len(), 3, "{role}");
            for prompt in role_starters(role) {
                no_code(&prompt);
                assert!(elements.iter().any(|e| e.1.as_deref() == Some(&prompt)));
            }
        }
    }
    #[test]
    fn the_idle_sentence_uses_the_composers_mode_instead_of_a_stale_global_mode() {
        let mut s = state(made(&TEAM_TEMPLATES[1].teammates[0]));
        s.composer_mode = Some("ask".into());
        let mut rt = rune::Runtime::new(
            s,
            |s, _| crate::thread_view::thread_view(s, &Palette::new(true)),
            (1200.0, 1800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let shown = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            shown.contains("In Ask mode nothing is changed: every write is refused."),
            "{shown}"
        );
        assert!(!shown.contains("Auto is on:"), "{shown}");
    }
    #[test]
    fn roster_refresh_keeps_the_template_starters_before_the_team_screen_is_opened() {
        let root =
            std::env::temp_dir().join(format!("idle-roster-{}", crate::composer::new_queue_id()));
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let mut entry = made(&TEAM_TEMPLATES[2].teammates[0]);
        entry.as_object_mut().unwrap().remove("teammateId");
        let id = people::save_teammate_id(&store, entry).unwrap();
        let mut s = State::default();
        s.demo = true;
        s.data = Some(store.clone());
        s.composer_mode = Some("accept-edits".into());
        s.teammates = native::roster_in(&store).unwrap();
        s.selected = s.teammates.iter().position(|t| t.id == id).unwrap();
        s.conversations.insert(id, Conversation::default());
        assert!(s.people_panel.team.is_null());
        sync_teammate_connectors(&mut s);
        let mut rt = rune::Runtime::new(
            s,
            |s, _| crate::thread_view::thread_view(s, &Palette::new(true)),
            (1200.0, 1800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let shown = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(shown.contains("Writer. Edit is on"), "{shown}");
        for prompt in TEAM_TEMPLATES[2].teammates[0].starters {
            assert!(shown.contains(prompt), "{shown}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[path = "folder_holds_nothing_tests.rs"]
mod folder_holds_nothing_tests;
#[cfg(test)]
#[path = "idle_starters_tests.rs"]
mod idle_starters_tests;
