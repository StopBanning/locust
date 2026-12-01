//! Settings › AI agents › Your own agents (Electron `Screens.tsx` `data-setting="acp-agents"` and
//! `AcpAgentsSettings.tsx`, 0.777): any program that speaks the Agent Client Protocol, added by the command that starts
//! it. Each saved agent is listed with its command, the name and version it answered with and how many models it
//! offers, and a Remove that asks on the first press. Test opens a session with it and closes it again -- no prompt, so
//! nothing is spent -- and says what it answered; Add agent tests first and keeps only an agent that answered.
//!
//! The engine is `locust_core::acp_agents::AcpAgentsStore` (the window's data folder, reading Electron's list until it
//! has its own). Test and Add run off the window's thread: a first start can take half a minute.

use super::*;
use locust_core::acp_agents::{AcpAgent, AcpAgentAnswer, AcpAgentsStore};

pub(crate) const HEADING: &str = "Your own agents";
const LEDE: &str = "Any agent that speaks the Agent Client Protocol, added by the command that starts it. It joins every teammate\u{2019}s model list, in a group of its own.";
/// `ACP_AGENT_TESTING`.
pub(crate) const TESTING: &str = "Testing\u{2026} An agent that is starting for the first time can take half a minute.";
/// ArmedButton's `SETTLE_MS`: the second click of a double-click is not a second decision.
const ADD_FAILED: &str = "That agent could not be added. Your list is as it was.";
const SETTLE: std::time::Duration = std::time::Duration::from_millis(400);

/// What a Test or an Add came back with, off the window's thread.
pub(crate) enum Done {
    Tested(Result<AcpAgentAnswer, String>),
    Added { name: String, saved: Result<Vec<AcpAgent>, String> },
}

#[derive(Default)]
pub(crate) struct Card {
    /// The saved agents, read when the page is shown; None until then.
    agents: Option<Vec<AcpAgent>>,
    name: TextEdit,
    command_line: TextEdit,
    busy: bool,
    /// What the last Test or Add said, and whether it went well.
    said: Option<(String, bool)>,
    /// The agent whose Remove was pressed once, and when.
    armed: Option<(AcpAgent, std::time::Instant)>,
    job: Latest<Done>,
}

fn store(s: &State) -> Option<AcpAgentsStore> {
    s.data.as_ref().map(AcpAgentsStore::for_store)
}

/// `acpAnswerSentence`: what a Test found, in one sentence.
pub(crate) fn answer_sentence(answer: &AcpAgentAnswer) -> String {
    let who = [answer.agent_name.as_deref(), answer.version.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let models = answer.model_option.as_ref().map_or(0, |o| o.models.len());
    let offers = if models == 0 {
        "It offers no models to pick from, so it runs on its own default.".to_owned()
    } else {
        format!("It offers {models} model{} to pick from.", if models == 1 { "" } else { "s" })
    };
    format!("{} {offers}", if who.is_empty() { "It answered.".to_owned() } else { format!("{who} answered.") })
}

/// The row's second line: the command, who answered, and how many models (`lc-ownmodel__meta`).
fn meta(agent: &AcpAgent) -> String {
    let who = agent.answer.as_ref().and_then(|a| {
        a.agent_name.as_ref().map(|name| match &a.version {
            Some(version) => format!(" \u{b7} {name} {version}"),
            None => format!(" \u{b7} {name}"),
        })
    });
    let models = agent.answer.as_ref().and_then(|a| a.model_option.as_ref()).map_or(0, |o| o.models.len());
    format!("{}{} \u{b7} {models} models", agent.command_line, who.unwrap_or_default())
}

fn shown(s: &State) -> bool {
    use crate::settings_pages::{SettingsPageId, matched_headings, page_by_id};
    if !s.settings_panel.open || shown_page(s) != Some(SettingsPageId::Runtimes) {
        return false;
    }
    let query = s.settings_panel.search.text.trim();
    query.is_empty() || matched_headings(page_by_id(SettingsPageId::Runtimes), query).contains(&HEADING)
}

/// Reads the list once the page is up, takes a Test's or an Add's answer, and forgets the list when Settings closes so
/// it is read again next time (the component's `useEffect(load)`).
pub(crate) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if let Some(done) = s.own_agents.job.take() {
        s.own_agents.busy = false;
        match done {
            Done::Tested(Ok(answer)) => s.own_agents.said = Some((answer_sentence(&answer), true)),
            Done::Tested(Err(why)) => s.own_agents.said = Some((why, false)),
            Done::Added { saved: Err(why), .. } => {
                // Electron's store write throws on I/O errors. Domain refusals still carry their own words.
                let persistence_failed = ["Could not save custom agents:", "Could not encode custom agents:",
                    "Could not write custom agents:", "Could not replace custom agents:"]
                    .into_iter().any(|start| why.starts_with(start));
                s.own_agents.said = Some((if persistence_failed { ADD_FAILED.to_owned() } else { why }, false));
            }
            Done::Added { name, saved: Ok(agents) } => {
                s.own_agents.said = Some((format!("{name} is in every teammate's model list, in a group of its own. It runs in Approve each."), true));
                s.own_agents.name = TextEdit::default();
                s.own_agents.command_line = TextEdit::default();
                s.own_agents.agents = Some(agents);
            }
        }
        changed = true;
    }
    if shown(s) && s.own_agents.agents.is_none() {
        if let Some(agents) = store(s).and_then(|store| store.list().ok()) {
            s.own_agents.agents = Some(agents);
            changed = true;
        }
    } else if !shown(s) {
        s.own_agents.agents = None;
        s.own_agents.armed = None;
    }
    changed
}

fn run(s: &mut State, work: impl FnOnce(AcpAgentsStore) -> Done + Send + 'static) {
    let Some(store) = store(s) else { return };
    s.own_agents.busy = true;
    s.own_agents.said = Some((TESTING.to_owned(), true));
    if let Some(waker) = s.pet_faces.waker.borrow().clone() {
        s.own_agents.job.set_waker(waker);
    }
    s.own_agents.job.request(store, work);
}

fn test(s: &mut State) {
    let command_line = s.own_agents.command_line.text.trim().to_owned();
    if command_line.is_empty() || s.own_agents.busy || !shown(s) {
        return;
    }
    run(s, move |store| Done::Tested(store.test(&command_line)));
}

fn add(s: &mut State) {
    let (name, command_line) = (s.own_agents.name.text.trim().to_owned(), s.own_agents.command_line.text.trim().to_owned());
    if name.is_empty() || command_line.is_empty() || s.own_agents.busy || s.data.is_none() || !shown(s) {
        return;
    }
    run(s, move |store| {
        let saved = store.save(&name, &command_line);
        Done::Added { name, saved }
    });
}

/// ArmedButton: the first press arms it and says what the second will do; the second, a settle later, removes.
fn remove(s: &mut State, drawn: &AcpAgent, tx: &Tx) {
    // The row can disappear or change between the last frame and a queued press.
    if !shown(s) || !s.own_agents.agents.as_ref().is_some_and(|agents| agents.contains(drawn)) {
        disarm_remove(s, &drawn.id);
        return;
    }
    let id = drawn.id.as_str();
    let now = tx.input_time().unwrap_or_else(std::time::Instant::now);
    match &s.own_agents.armed {
        Some((armed, at)) if armed == drawn => {
            if now.saturating_duration_since(*at) < SETTLE {
                return;
            }
            s.own_agents.armed = None;
            if let Some(store) = store(s) {
                // Do not confirm against a different saved row with the same slug.
                if !store.list().is_ok_and(|agents| agents.contains(drawn)) {
                    s.own_agents.agents = None;
                    return;
                }
                match store.remove(id) {
                    Ok(agents) => s.own_agents.agents = Some(agents),
                    Err(why) => s.own_agents.said = Some((why, false)),
                }
            }
        }
        _ => s.own_agents.armed = Some((drawn.clone(), now)),
    }
}

fn disarm_remove(s: &mut State, id: &str) -> bool {
    if s.own_agents.armed.as_ref().is_some_and(|(armed, _)| armed.id == id) {
        s.own_agents.armed = None;
        true
    } else {
        false
    }
}

fn field(l: &crate::look::controls::Look, edit: &TextEdit, key: &str, label: &str, placeholder: &str, mono: bool, pick: fn(&mut State) -> &mut TextEdit) -> El {
    let control = if mono { l.ty.control.mono().lh(0.0) } else { l.ty.control };
    col()
        .gap(l.t.px("space-2"))
        .min_w(0.0)
        .child(text(label.to_owned()).font(rune::TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-secondary")))
        .child(
            text_input(edit, control)
                .key(key.to_owned())
                .single_line()
                .label(label.to_owned())
                .placeholder(placeholder, l.c("text-muted"))
                .w_full()
                .h(34.0)
                .px(11.0)
                .radius(l.t.px("radius-button"))
                .border(1.0, l.c("border-card"))
                .border_layout()
                .fill(l.c("bg-raised"))
                // .lc-input:focus-visible (shell.css:10846–10862): the inside edge and a separate glow.
                .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
                .focus_within_glow(3.0, l.c("focus-glow"))
                .color(l.c("text-primary"))
                .on_edit(pick)
                .on_submit(|s: &mut State, _| add(s))
                .on_input_change(move |s: &mut State, _| {
                    let edit = pick(s);
                    let mut units = 0;
                    let max = if mono { 1000 } else { 40 }; // AcpAgentsSettings.tsx:97,105, DOM maxLength.
                    if let Some(end) = edit.text.char_indices().find_map(|(i, c)| {
                        units += c.len_utf16();
                        (units > max).then_some(i)
                    }) {
                        edit.replace_text(edit.text[..end].to_owned());
                    }
                }),
        )
}

/// The section: heading, lede and How it works, the saved agents, and the form that tests and adds one.
pub(crate) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let out = col()
        .w_full()
        .key("acp-agents")
        .child(section_heading(HEADING, p))
        .child(text(LEDE).font(type_::LABEL).color(p.secondary).wrap().padding(10.0))
        .child(more(s, p, "acp-agents"));
    out.child(rows(s, &l))
}

fn rows(s: &State, l: &crate::look::controls::Look) -> El {
    use crate::look::controls::{button, primary_button, Tone};

    let card = &s.own_agents;
    // AcpAgentsSettings.tsx:40–44 and shell.css:12627–12656,12945–12970,25775–25794.
    // The Settings-specific rules override the generic raised .lc-settingrows treatment.
    let mut body = col().w_full().gap(l.t.px("space-4")).key("acp-agent-fields");
    if let Some(agents) = &card.agents
        && !agents.is_empty()
    {
        let mut kept = col().w_full().mt(4.0).key("acp-agent-kept");
        for (i, agent) in agents.iter().enumerate() {
            let armed = card.armed.as_ref().is_some_and(|(drawn, _)| drawn == agent);
            let (label, shown) = if armed {
                (format!("Remove {}?", agent.name), format!("Remove {}?", agent.name))
            } else {
                (format!("Remove {}", agent.name), "Remove".to_owned())
            };
            let drawn = agent.clone();
            let blur = agent.id.clone();
            let escape = agent.id.clone();
            let control_size = l.ty.control.size;
            let meta_size = l.t.px("text-mono-caption");
            let mut listing = row().w_full().min_h(44.0).py(11.0).gap(l.t.px("space-3")).center_y()
                .key(format!("acp-agent-{}", agent.id));
            if i != 0 {
                listing = listing.border_sides([1.0, 0.0, 0.0, 0.0], l.c("text-primary").alpha(0.08)).border_layout();
            }
            kept = kept.child(listing
                .child(col().grow(1.0).min_w(0.0).shrink().gap(2.0)
                    .child(text(agent.name.clone()).font(rune::TextStyle { weight: 600.0, ..l.ty.control }.lh(control_size * type_::LEADING))
                        .color(l.c("text-primary")))
                    .child(text(meta(agent)).font(l.ty.mono.lh(meta_size * type_::LEADING))
                        .color(l.c("text-muted")).truncate().key(format!("acp-agent-meta-{}", agent.id))))
                .child(button(l, &shown, Tone::Neutral, false)
                    .key(format!("acp-agent-remove-{}", agent.id))
                    .label(label)
                    .on_physical_input(move |s: &mut State, event, _| {
                        matches!(event, rune::PhysicalInput::FocusLost) && disarm_remove(s, &blur)
                    })
                    .on_key(move |s: &mut State, key, _| key.key == Key::Escape && disarm_remove(s, &escape))
                    .on_press_tx(move |s: &mut State, tx| remove(s, &drawn, tx))));
        }
        body = body.child(kept);
    }
    let filled = !card.name.text.trim().is_empty() && !card.command_line.text.trim().is_empty();
    let can_test = !card.command_line.text.trim().is_empty() && !card.busy && s.data.is_some();
    let mut test_button = button(l, "Test", Tone::Neutral, !can_test).key("acp-agent-test");
    if can_test {
        test_button = test_button.on_press(test);
    }
    let mut add_button = primary_button(l, "Add agent", !filled || card.busy).key("acp-agent-add");
    if filled && !card.busy {
        add_button = add_button.on_press(add);
    }

    // .lc-ownmodel__form: two columns of equal width, but Command spans both on its own row.
    let name = field(l, &card.name, "acp-agent-name", "Name", "Goose", false, |s| &mut s.own_agents.name);
    let command = field(l, &card.command_line, "acp-agent-command", "Command", "goose acp", true, |s| {
        &mut s.own_agents.command_line
    });
    // The Settings-wide no-box rule is owned by another lane. Keep the source's inset, not its outer paint.
    let mut form = col().w_full().gap(l.t.px("space-3")).px(l.t.px("space-5") + 1.0).py(l.t.px("space-4") + 1.0)
        .key("acp-agent-form")
        .child(row().w_full().child(col().w_frac(0.5).pr(l.t.px("space-4") * 0.5).child(name)))
        .child(command)
        .child(row().w_full().justify_end().gap(l.t.px("space-3")).child(test_button).child(add_button));
    if let Some((words, good)) = &card.said {
        form = form.child(text(words.clone()).font(type_::BODY)
            .color(if *good { l.c("text-secondary") } else { l.c("amber-text") })
            .wrap().role("status").key("acp-agent-said"));
    }
    body.child(form)
}

#[cfg(test)]
#[path = "own_agents_section_tests.rs"]
mod tests;
