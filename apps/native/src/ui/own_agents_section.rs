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
// AcpAgentsSettings.tsx:91,121: a rejected call is not the agent's ordinary refusal.
const ADD_FAILED: &str = "That agent could not be added. Your list is as it was.";
const TEST_FAILED: &str = "That agent could not be tested. Nothing was added.";
/// ArmedButton's `SETTLE_MS`: the second click of a double-click is not a second decision.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(400);

/// What a Test or an Add came back with, off the window's thread.
pub(crate) enum Done {
    Tested(Result<AcpAgentAnswer, String>),
    Rejected(&'static str),
    Added { name: String, command_line: String, saved: Result<Vec<AcpAgent>, String> },
}

pub(crate) struct Card {
    /// The saved agents, read when the page is shown; None until then.
    agents: Option<Vec<AcpAgent>>,
    name: TextEdit,
    command_line: TextEdit,
    busy: bool,
    show_answer: bool,
    /// The answer came while another page was up: it and the form wait to be seen.
    unseen: bool,
    more_hover: bool,
    /// What the last Test or Add said, and whether it went well.
    said: Option<(String, bool)>,
    /// The agent whose Remove was pressed once, and when.
    armed: Option<(AcpAgent, std::time::Instant)>,
    job: Latest<Done>,
    #[cfg(test)]
    test_scratch: Option<fn() -> std::io::Result<std::path::PathBuf>>,
    #[cfg(test)]
    before_remove_for_test: Option<Box<dyn FnOnce() + Send>>,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            agents: None,
            name: name_edit(),
            command_line: command_edit(),
            busy: false,
            show_answer: false,
            unseen: false,
            more_hover: false,
            said: None,
            armed: None,
            job: Latest::default(),
            #[cfg(test)]
            test_scratch: None,
            #[cfg(test)]
            before_remove_for_test: None,
        }
    }
}

// AcpAgentsSettings.tsx:97,104. Chromium limits the edit, not the resulting suffix.
fn name_edit() -> TextEdit { TextEdit::default().html_input_max_length(40) }
fn command_edit() -> TextEdit { TextEdit::default().html_input_max_length(1000) }

fn reset_form(card: &mut Card) {
    card.name = name_edit();
    card.command_line = command_edit();
}

/// Unmount a page's local form, but do not cancel something the person already sent to the store. Until its answer has
/// been seen, what was typed for it and what it said stay (Electron forgets both).
pub(super) fn leave(s: &mut State) {
    let card = &mut s.own_agents;
    card.agents = None;
    card.armed = None;
    card.more_hover = false;
    if !card.busy && !card.unseen {
        card.said = None;
        if !card.name.text.is_empty() || !card.command_line.text.is_empty() {
            reset_form(card);
        }
    }
    if s.settings_panel.folds.is_open("acp-agents") {
        s.settings_panel.folds.toggle("acp-agents");
    }
}

pub(crate) fn models_changed(s: &mut State) {
    // AcpAgentsSettings.tsx:60,89 rereads the model list. Invalidate even an in-flight list; the picker
    // requests fresh models on open (main.rs request_models).
    s.model_job.cancel();
    let ids: Vec<_> = s.models.keys().cloned().collect();
    for id in ids {
        s.models.remove(&id);
    }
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
    format!("{}{} \u{b7} {models} model{}", agent.command_line, who.unwrap_or_default(), if models == 1 { "" } else { "s" })
}

/// Whether the section is on screen: the AI agents page is shown, and a search draws the whole page (Screens.tsx:2831,
/// `shownPage === 'runtimes'` alone).
fn shown(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings) && shown_page(s) == Some(crate::settings_pages::SettingsPageId::Runtimes)
}

/// Reads the list once the page is up, takes a Test's or an Add's answer, and forgets the list when Settings closes so
/// it is read again next time (the component's `useEffect(load)`).
pub(crate) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if let Some(done) = s.own_agents.job.take() {
        s.own_agents.busy = false;
        let mounted = shown(s);
        let show_answer = std::mem::take(&mut s.own_agents.show_answer);
        s.own_agents.unseen = show_answer && !mounted;
        if let Done::Added { saved: Ok(agents), .. } = &done {
            models_changed(s);
            if mounted {
                s.own_agents.agents = Some(agents.clone());
            }
        }
        if show_answer {
            match done {
                Done::Tested(Ok(answer)) => s.own_agents.said = Some((answer_sentence(&answer), true)),
                Done::Tested(Err(why)) => s.own_agents.said = Some((why, false)),
                Done::Rejected(words) => s.own_agents.said = Some((words.to_owned(), false)),
                Done::Added { saved: Err(why), .. } => {
                    // Electron's store write throws on I/O errors. Domain refusals still carry their own words.
                    let persistence_failed = ["Could not save custom agents:", "Could not encode custom agents:",
                        "Could not write custom agents:", "Could not replace custom agents:"]
                        .into_iter().any(|start| why.starts_with(start));
                    s.own_agents.said = Some((if persistence_failed { ADD_FAILED.to_owned() } else { why }, false));
                }
                Done::Added { name, command_line, saved: Ok(_) } => {
                    s.own_agents.said = Some((format!("{name} is in every teammate's model list, in a group of its own. It runs in Approve each."), true));
                    // Another agent typed while this one was tried stays.
                    if s.own_agents.name.text.trim() == name && s.own_agents.command_line.text.trim() == command_line {
                        reset_form(&mut s.own_agents);
                    }
                }
            }
        }
        changed = true;
    }
    if shown(s) { s.own_agents.unseen = false; }
    if shown(s) && s.own_agents.agents.is_none() {
        if let Some(listed) = store(s).map(|store| store.list()) {
            // A list that does not read is not an empty one: no agents are shown, and the card says why.
            s.own_agents.agents = Some(listed.unwrap_or_else(|why| {
                s.own_agents.said = Some((why, false));
                Vec::new()
            }));
            changed = true;
        }
    } else if !shown(s) {
        leave(s);
    }
    changed
}

fn run(s: &mut State, rejection: &'static str, work: impl FnOnce(AcpAgentsStore) -> Done + Send + 'static) {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let Some(store) = store(s) else { return };
    #[cfg(test)]
    let store = match s.own_agents.test_scratch {
        Some(scratch) => store.with_scratch(scratch),
        None => store,
    };
    s.own_agents.busy = true;
    s.own_agents.show_answer = true;
    s.own_agents.said = Some((TESTING.to_owned(), true));
    if let Some(waker) = s.pet_faces.waker.borrow().clone() {
        s.own_agents.job.set_waker(waker);
    }
    // Latest drops a panicked job without waking the UI. Convert a rejected
    // call into the same finite completion as an ordinary reply.
    s.own_agents.job.request(store, move |store| {
        catch_unwind(AssertUnwindSafe(|| work(store))).unwrap_or(Done::Rejected(rejection))
    });
}

fn test(s: &mut State) {
    let command_line = s.own_agents.command_line.text.trim().to_owned();
    if command_line.is_empty() || s.own_agents.busy || !shown(s) {
        return;
    }
    run(s, TEST_FAILED, move |store| Done::Tested(store.test(&command_line)));
}

fn add(s: &mut State) {
    let (name, command_line) = (s.own_agents.name.text.trim().to_owned(), s.own_agents.command_line.text.trim().to_owned());
    if name.is_empty() || command_line.is_empty() || s.own_agents.busy || s.data.is_none() || !shown(s) {
        return;
    }
    run(s, ADD_FAILED, move |store| {
        let saved = store.save(&name, &command_line);
        Done::Added { name, command_line, saved }
    });
}

/// ArmedButton: the first press arms it and says what the second will do; the second, a settle later, removes.
fn remove(s: &mut State, drawn: &AcpAgent, tx: &Tx) {
    // The row can disappear or change between the last frame and a queued press.
    if !shown(s) || !s.own_agents.agents.as_ref().is_some_and(|agents| agents.contains(drawn)) {
        disarm_remove(s, &drawn.id);
        return;
    }
    let now = tx.input_time().unwrap_or_else(std::time::Instant::now);
    match &s.own_agents.armed {
        Some((armed, at)) if armed == drawn => {
            if now.saturating_duration_since(*at) < SETTLE {
                return;
            }
            s.own_agents.armed = None;
            if let Some(store) = store(s) {
                // Do not confirm against a different saved row with the same slug.
                match store.list() {
                    Ok(agents) if agents.contains(drawn) => {}
                    Ok(_) => { s.own_agents.agents = None; return; }
                    Err(why) => { s.own_agents.said = Some((why, false)); return; }
                }
                // AcpAgentsSettings.tsx:57–61 leaves the list alone if the write fails, and says nothing; the reason
                // is said here.
                #[cfg(test)]
                if let Some(done) = s.own_agents.before_remove_for_test.take() { done(); }
                match store.remove_checked(drawn) {
                    Ok(agents) => {
                        s.own_agents.agents = Some(agents);
                        models_changed(s);
                    }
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
    // AcpAgentsSettings.tsx:101–110 and shell.css:24–29,10821–10828.
    // Chromium centers the inherited 21.7px line inside a 34px input with
    // a 1px border. Rune lays out input text at its content inset.
    let control = l.ty.control.lh(l.ty.control.size * type_::LEADING);
    let control = if mono { control.mono() } else { control };
    let line_inset = (34.0 - control.line_px()) * 0.5 - 1.0;
    col()
        .gap(l.t.px("space-2"))
        .min_w(0.0)
        .child(text(label.to_owned()).font(rune::TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-secondary")))
        .child(
            text_input(edit, control)
                .key(key.to_owned())
                .single_line()
                .label(label.to_owned())
                // Chromium's ::placeholder is its UA gray: .lc-input does not override it.
                .placeholder(placeholder, rune::color::hex("#757575").unwrap())
                .w_full()
                .h(34.0)
                .px(11.0).py(line_inset)
                .radius(l.t.px("radius-button"))
                .border(1.0, l.c("border-card"))
                .border_layout()
                .fill(l.c("bg-raised"))
                // .lc-input:focus-visible (shell.css:10846–10862): the inside edge and a separate glow.
                .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
                .focus_within_glow(3.0, l.c("focus-glow"))
                .color(l.c("text-primary"))
                .on_edit(pick)
                .on_submit(|s: &mut State, _| add(s)),
        )
}

/// Screens.tsx:2831–2854 and shell.css:25620–25636,25727–25778.
pub(crate) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let content = col().w_full()
        .child(section_heading(HEADING, p).px(0.0))
        .child(components::setting_lede(&l, "acp-agents-lede", LEDE).pretty_lines().mb(10.0))
        .child(acp_more(s, &l))
        .child(rows(s, &l));
    components::settings_box(&l, "acp-agents", content).mb(20.0)
}

fn acp_more(s: &State, l: &crate::look::controls::Look) -> El {
    const FOLD: &str = "acp-agents";
    let open = s.settings_panel.folds.is_open(FOLD);
    // shell.css:12440–12469,13126–13130,25770–25778: the pane overrides the mono uppercase summary.
    let style = type_::LABEL;
    let ink = l.c(if s.own_agents.more_hover { "text-secondary" } else { "text-muted" });
    let summary = row()
        .key("how-it-works-acp-agents")
        .role("button")
        .label("How it works")
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .on_hover_change(|s: &mut State, over, _| s.own_agents.more_hover = over)
        .gap(6.0)
        .h(style.line_px())
        .center_y()
        .child(text("›").font(style).color(ink).w(10.0).rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 }))
        .child(text("How it works").font(style).color(ink))
        .on_press(|s: &mut State| {
            if shown(s) {
                s.settings_panel.folds.toggle(FOLD);
            }
        });

    // The block margins collapse: the lede's 10px wins over summary's 6px (shell.css:25752–25773).
    // A summary is inline-flex inside the details' 13px description line, not a full-width flex item.
    // Its 12px text has its own line box. shell.css:24–29,12435–12451,25770–25778.
    let mut body = col().w_full()
        .child(row().w_full().h(type_::BODY.line_px()).center_y().child(summary));
    if open {
        let mut paragraphs = col().w_full().mt(l.t.px("space-3")).gap(l.t.px("space-3")).key("how-it-works-acp-agents-text");
        for words in crate::how_it_works::words(FOLD) {
            let spans: Vec<_> = ["goose acp", "qwen --acp"].into_iter().filter_map(|literal| {
                words.find(literal).map(|at| rune::Span::new(at, at + literal.len()).mono())
            }).collect();
            paragraphs = paragraphs.child(text(*words).font(type_::BODY).color(l.c("text-muted")).wrap().pretty_lines().spans(spans));
        }
        body = body.child(paragraphs);
    }
    body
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
            let mut remove_button = button(l, &shown, Tone::Neutral, false)
                .border_layout()
                .key(format!("acp-agent-remove-{}", agent.id));
            if armed {
                // ArmedButton.tsx:50–52 uses the armed name for both the title and accessible label.
                remove_button = remove_button.help(label.clone());
            }
            kept = kept.child(listing
                .child(col().grow(1.0).min_w(0.0).shrink().gap(2.0)
                    .child(text(agent.name.clone()).font(rune::TextStyle { weight: 600.0, ..l.ty.control }.lh(control_size * type_::LEADING))
                        .color(l.c("text-primary")))
                    .child(text(meta(agent)).font(l.ty.mono.lh(meta_size * type_::LEADING))
                        .color(l.c("text-muted")).truncate().key(format!("acp-agent-meta-{}", agent.id))))
                .child(remove_button.label(label)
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
    let mut test_button = button(l, "Test", Tone::Neutral, !can_test).border_layout().key("acp-agent-test");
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
    // CSS 12665–12672: the border is inside Rune's box; add its point to the inset.
    let mut form = col().w_full().gap(l.t.px("space-3")).px(l.t.px("space-5") + 1.0).py(l.t.px("space-4") + 1.0)
        .key("acp-agent-form").radius(l.t.px("radius-card")).border(1.0, l.c("border-card")).fill(l.c("bg-raised"))
        .child(row().w_full().child(col().w_frac(0.5).pr(l.t.px("space-4") * 0.5).child(name)))
        .child(command)
        .child(row().w_full().justify_end().gap(l.t.px("space-3")).child(test_button).child(add_button));
    if let Some((words, good)) = &card.said {
        form = form.child(text(words.clone()).font(type_::BODY)
            .color(if *good { l.c("text-secondary") } else { l.c("amber-text") })
            .wrap().role("status").live_region(rune::LiveRegion::Polite).key("acp-agent-said"));
    }
    body.child(form)
}

#[cfg(test)]
#[path = "own_agents_alignment_tests.rs"]
mod alignment_tests;

#[cfg(test)]
#[path = "own_agents_section_tests.rs"]
mod tests;
