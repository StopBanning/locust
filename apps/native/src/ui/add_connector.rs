//! Settings › Connectors › "Add a connector" (Electron `AddConnector.tsx`, 0.716; core/src/connector_add.rs says why): a
//! name, how it runs (a command on this computer or a web address) and which agents get it. Locust runs each agent's
//! own `mcp add` and says what each answered: added, had one by that name already (kept as it was), or why not. Undo,
//! right after, runs each one's own `mcp remove`. Only agents installed here are offered, and all of them are chosen
//! until one is turned off.

use super::*;
use locust_core::connector_add::{self, AgentResult, Kind, Launch, Outcome};

/// What came back from the agents, off the window's thread.
pub(super) enum Answer {
    Added(String, Result<Vec<AgentResult>, String>),
    Removed(Vec<AgentResult>),
}

/// A row of what came back; `undo` marks one that Undo's answer replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub result: AgentResult,
    pub undo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Busy {
    Adding,
    Undoing,
}

pub(super) struct Form {
    pub open: bool,
    pub name: TextEdit,
    pub kind: Kind,
    pub value: TextEdit,
    /// Turned OFF, not on: an agent whose check lands after this opened is chosen too.
    pub left: Vec<String>,
    pub busy: Option<Busy>,
    pub problem: Option<String>,
    pub results: Option<(String, Vec<Row>)>,
    /// The agents installed here that can take one, once looked for.
    pub installed: Option<Vec<String>>,
    pub job: Latest<Answer>,
    pub installed_job: Latest<Vec<String>>,
    #[cfg(test)]
    test_agents: Option<std::sync::Arc<dyn Agents>>,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            open: false,
            name: TextEdit::new("").max_utf16(64),
            kind: Kind::Command,
            value: TextEdit::new("").max_utf16(2000),
            left: Vec::new(),
            busy: None,
            problem: None,
            results: None,
            installed: None,
            job: Latest::default(),
            installed_job: Latest::default(),
            #[cfg(test)]
            test_agents: None,
        }
    }
}

impl Form {
    pub(super) fn set_waker(&self, waker: &rune::Waker) {
        self.job.set_waker(waker.clone());
        self.installed_job.set_waker(waker.clone());
    }
}

/// The agents and the runner the form uses: the real CLIs, or a test's own.
pub(super) trait Agents: Send + Sync {
    fn launch(&self, agent: &str) -> Option<Launch>;
    fn runner(&self) -> &dyn connector_add::Runner;
    fn installed(&self) -> Vec<String> {
        connector_add::AGENTS.iter().filter(|agent| self.launch(agent).is_some()).map(|a| (*a).to_owned()).collect()
    }
}

#[cfg_attr(test, allow(dead_code))]
struct Real;

impl Agents for Real {
    fn launch(&self, agent: &str) -> Option<Launch> {
        connector_add::real_launch(agent)
    }
    fn runner(&self) -> &dyn connector_add::Runner {
        &connector_add::RealRunner
    }
}

/// A stand-in belongs only to the window which supplied it. Discovery,
/// Add and Undo capture that same owner when they start a worker.
fn agents_for(_form: &Form) -> Option<std::sync::Arc<dyn Agents>> {
    #[cfg(test)]
    return _form.test_agents.clone();
    #[cfg(not(test))]
    Some(std::sync::Arc::new(Real))
}

/// Look for the installed agents off the window's thread. The last answer stays until the new one lands, so an agent
/// installed since is found when the page is opened again.
pub(super) fn request_installed(s: &mut State) {
    let form = &mut s.connectors.add;
    if form.installed_job.is_pending() {
        return;
    }
    let Some(agents) = agents_for(form) else { return };
    form.installed_job.request((), move |()| agents.installed());
}

pub(super) fn poll(s: &mut State) -> bool {
    let form = &mut s.connectors.add;
    let mut changed = false;
    if let Some(found) = form.installed_job.take() {
        form.installed = Some(found);
        changed = true;
    }
    if let Some(answer) = form.job.take() {
        changed = true;
        form.busy = None;
        match answer {
            Answer::Added(_, Err(message)) => form.problem = Some(message),
            Answer::Added(name, Ok(results)) => {
                // All of it done: the form goes, and what each said stays. Anything not done keeps the form as
                // typed, to change and try again.
                if results.iter().all(|one| matches!(one.outcome, Outcome::Added | Outcome::Had)) {
                    form.open = false;
                    form.name = TextEdit::new("").max_utf16(64);
                    form.value = TextEdit::new("").max_utf16(2000);
                }
                let added = results.iter().any(|one| one.outcome == Outcome::Added);
                // Those given it on an earlier press of Add keep their row, so Undo still takes it back from them.
                let mut rows: Vec<Row> = form.results.take().filter(|(shown, _)| *shown == name).map(|(_, rows)| rows).unwrap_or_default();
                rows.retain(|row| row.result.outcome == Outcome::Added && !results.iter().any(|one| one.agent == row.result.agent));
                rows.extend(results.into_iter().map(|result| Row { result, undo: false }));
                form.results = Some((name, rows));
                if added {
                    crate::connectors_section::request(s, true);
                }
            }
            Answer::Removed(back) => {
                // What came back replaces the added rows; the rest stay as they were said.
                if let Some((_, rows)) = form.results.as_mut() {
                    for row in rows.iter_mut() {
                        if let Some(now) = back.iter().find(|one| one.agent == row.result.agent) {
                            *row = Row { result: now.clone(), undo: true };
                        }
                    }
                }
                crate::connectors_section::request(s, true);
            }
        }
    }
    changed
}

fn offered(form: &Form) -> Vec<String> {
    let installed = form.installed.clone().unwrap_or_default();
    connector_add::AGENTS.iter().filter(|agent| installed.iter().any(|one| one == *agent)).map(|a| (*a).to_owned()).collect()
}

fn picked(form: &Form) -> Vec<String> {
    offered(form).into_iter().filter(|agent| !form.left.contains(agent)).collect()
}

fn add(s: &mut State) {
    let form = &mut s.connectors.add;
    if !form.open || form.busy.is_some() || form.job.is_pending() {
        return;
    }
    let (name, kind, value) = (form.name.text.clone(), form.kind, form.value.text.clone());
    let connector = match connector_add::connector_from(&name, kind, &value) {
        Ok(connector) => connector,
        Err(problem) => {
            form.problem = Some(problem);
            return;
        }
    };
    let mut chosen = picked(form);
    if chosen.is_empty() {
        form.problem = Some("Choose at least one agent.".into());
        return;
    }
    // Those just given it are not asked again: they would say they already have one, and Undo would forget them.
    if let Some((_, rows)) = form.results.as_ref().filter(|(shown, _)| *shown == connector.name) {
        chosen.retain(|agent| !rows.iter().any(|row| row.result.outcome == Outcome::Added && row.result.agent == *agent));
    }
    if chosen.is_empty() {
        form.problem = Some("They already have it. Press Undo first to change it.".into());
        return;
    }
    let Some(agents) = agents_for(form) else { return };
    form.problem = None;
    form.busy = Some(Busy::Adding);
    form.job.request((), move |()| {
        let launch = |agent: &str| agents.launch(agent);
        Answer::Added(connector.name.clone(), connector_add::add(&name, kind, &value, &chosen, &launch, agents.runner()))
    });
}

fn undo(s: &mut State, shown: &(String, Vec<Row>)) {
    let form = &mut s.connectors.add;
    if form.results.as_ref() != Some(shown) {
        return;
    }
    let (name, rows) = shown.clone();
    let given: Vec<String> = rows.iter().filter(|row| row.result.outcome == Outcome::Added).map(|row| row.result.agent.clone()).collect();
    if given.is_empty() || form.busy.is_some() || form.job.is_pending() {
        return;
    }
    let Some(agents) = agents_for(form) else { return };
    form.problem = None;
    form.busy = Some(Busy::Undoing);
    form.job.request((), move |()| {
        let launch = |agent: &str| agents.launch(agent);
        Answer::Removed(connector_add::remove(&name, &given, &launch, agents.runner()))
    });
}

/// The words a result row draws: its state, its tone and what to say under it.
pub(super) fn row_words(row: &Row) -> (&'static str, &'static str, Option<String>) {
    let (state, tone, detail) = match row.result.outcome {
        Outcome::Added => ("Added", "good", None),
        Outcome::Had => ("Had one", "muted", Some("It already has a connector by this name, and keeps its own.")),
        Outcome::Failed => ("Not added", "amber", None),
        Outcome::Removed => ("Taken back", "muted", None),
        Outcome::Kept => ("Still has it", "amber", None),
    };
    let state = if row.result.outcome == Outcome::Failed && row.undo { "Not taken back" } else { state };
    (state, tone, row.result.said.clone().or(detail.map(str::to_owned)))
}

/// `.lc-fieldlabel`, shell.css:10815–10819.
fn field_label(l: &crate::look::controls::Look, words: &str) -> El {
    text(words.to_owned()).font(rune::TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-secondary"))
}

fn hint(l: &crate::look::controls::Look, words: &str) -> El {
    text(words.to_owned()).font(type_::BODY).color(l.c("text-muted")).wrap()
}

// shell.css:10821–10829, 10846–10862.
fn input(l: &crate::look::controls::Look, edit: &TextEdit, key: &str, label: &str, placeholder: &str) -> El {
    // The browser centers the single-line content in .lc-input's 34px border box.
    // shell.css:24–29, 10821–10829. In Rune the content starts after its inset.
    let face = l.ty.control.mono().lh(l.ty.control.size * type_::LEADING);
    let line_inset = (34.0 - face.line_px()) * 0.5 - 1.0;
    text_input(edit, face)
        .key(key.to_owned())
        .label(label.to_owned())
        .w_full()
        .h(34.0)
        .single_line()
        .spellcheck(false)
        .color(l.c("text-primary"))
        .placeholder(placeholder.to_owned(), rune::color::hex("#757575").unwrap())
        .fill(l.c("bg-raised"))
        .px(11.0).py(line_inset)
        .border(1.0, if edit.focused { l.c("focus-edge") } else { l.c("border-card") })
        .border_layout()
        .focus_within_glow(3.0, l.c("focus-glow"))
        .radius(l.t.px("radius-button"))
        .on_submit(|s: &mut State, _: &mut Tx| add(s))
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    use crate::look::controls::{Tone, button, primary_button};
    let l = crate::look::controls::Look::of(p);
    let form = &s.connectors.add;
    let choices = offered(form);
    let mut body = col().w_full().gap(l.t.px("space-4")).key("add-connector");
    if !form.open {
        let none = form.installed.as_ref().is_some_and(|_| choices.is_empty());
        let label = if form.results.is_none() { "Add a connector…" } else { "Add another…" };
        let disabled = choices.is_empty() || form.busy.is_some();
        let mut start = row().gap(l.t.px("space-4")).center_y().child(
            button(&l, label, Tone::Neutral, disabled).border_layout().key("add-connector-start").on_press(move |s: &mut State| {
                if offered(&s.connectors.add).is_empty() || s.connectors.add.busy.is_some() {
                    return;
                }
                s.connectors.add.problem = None;
                s.connectors.add.open = true;
            }),
        );
        if none {
            start = start.child(crate::settings_panel::components::note(&l, "None of the agents that can take one is installed here.").key("add-connector-none"));
        }
        body = body.child(start);
    } else {
        let picked = picked(form);
        let busy = form.busy.is_some();
        let hover_curve = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
        let segment = |label: &str, kind: Kind, key: &str| {
            let on = form.kind == kind;
            let ink = text(label.to_owned()).font(rune::TextStyle { weight: 500.0, ..type_::BODY })
                .color(l.c(if on { "text-primary" } else { "text-muted" }));
            let mut e = row().key(key.to_owned()).role("radio").label(label.to_owned()).checked(on)
                .focusable(true).focus_ring(2.0, 0.0, l.c("focus-ring")).center()
                .min_w(34.0).h(32.0).px(l.t.px("space-5")).radius(crate::look::shape::ADD_CONNECTOR_SECTION_CORNER)
                .child(if on { ink } else { ink.group_color(l.c("text-secondary")) })
                .press_scale(crate::look::motion::SEGMENT_PRESS_SCALE).press_motion(rune::Anim::INSTANT)
                .on_press(move |s: &mut State| s.connectors.add.kind = kind);
            if on {
                e = e.fill(l.c("segment-thumb"));
                for shadow in l.t.shadows("segment-thumb-shadow") {
                    e = e.box_shadow(shadow);
                }
            } else {
                e = e.hover(l.c("hover-surface")).hover_group().hover_motion(hover_curve, hover_curve);
            }
            e
        };
        let mut agents_row = row().key("add-connector-agents").role("group").label("Give it to")
            .gap(l.t.px("space-2")).flex_wrap();
        for agent in &choices {
            let on = !form.left.contains(agent);
            let name = locust_core::carry_on::display_name(agent).to_owned();
            let mark = crate::look::controls::runtime_mark(&l, agent, 13.0,
                l.c(if on { "text-primary" } else { "text-muted" }), None, !on);
            let toggle = agent.clone();
            // The later .is-on rule (shell.css:8544–8548) wins even when a picked button is hovered.
            let hover = |button: El| if on {
                button
            } else {
                button.hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(hover_curve, hover_curve)
            };
            agents_row = agents_row.child(
                hover(row()
                    .gap(7.0)
                    .center_y()
                    .h(28.0)
                    .px(l.t.px("space-4") + 1.0)
                    .radius(l.t.px("radius-control"))
                    .border(1.0, l.c(if on { "lime-border" } else { "border-control" }))
                    .fill(if on { l.c("lime-tint") } else { Color::TRANSPARENT }))
                    .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).checked(on)
                    .children(mark)
                    .child(text(name.clone()).font(type_::BODY).color(if on { l.c("text-primary") } else { l.c("text-muted") }))
                    .key(format!("add-connector-agent-{agent}"))
                    .role("button")
                    .label(format!("{name}{}", if on { ", chosen" } else { "" }))
                    .on_press(move |s: &mut State| {
                        let left = &mut s.connectors.add.left;
                        if let Some(at) = left.iter().position(|one| one == &toggle) {
                            left.remove(at);
                        } else {
                            left.push(toggle.clone());
                        }
                    }),
            );
        }
        let count = picked.len();
        let submit_disabled = busy || count == 0;
        let add_label = if form.busy == Some(Busy::Adding) {
            "Adding…".to_owned()
        } else {
            format!("Add to {count} {}", if count == 1 { "agent" } else { "agents" })
        };
        let command = form.kind == Kind::Command;
        body = body.child(
            col().w_full().gap(l.t.px("space-4"))
                .key("add-connector-form").role("form").label("Add a connector")
                .px(l.t.px("space-5") + 1.0).py(l.t.px("space-4") + 1.0)
                .radius(l.t.px("radius-card")).fill(l.c("bg-raised")).border(1.0, l.c("border-card"))
                .child(row().w_full().items_start().gap(l.t.px("space-5"))
                    .child(col().key("add-connector-name-field").min_w(0.0).grow(1.0).shrink().gap(l.t.px("space-2"))
                        .child(field_label(&l, "Name"))
                        .child(input(&l, &form.name, "add-connector-name", "Name", "rea").on_edit(|s: &mut State| &mut s.connectors.add.name)))
                    .child(col().gap(l.t.px("space-2")).child(field_label(&l, "It runs as")).child(
                        crate::settings_panel::components::segmented(&l, "add-connector-track", "It runs as", [
                            segment("A command", Kind::Command, "add-connector-command"),
                            segment("A web address", Kind::Url, "add-connector-url"),
                        ]).self_start(),
                    )))
                .child(
                    col()
                        .gap(l.t.px("space-2"))
                        .child(field_label(&l, if command { "Command" } else { "Address" }))
                        .child(
                            input(
                                &l,
                                &form.value,
                                "add-connector-value",
                                if command { "Command" } else { "Address" },
                                if command { "npx -y rea-agents@6.3.0 mcp" } else { "https://example.com/mcp" },
                            )
                            .on_edit(|s: &mut State| &mut s.connectors.add.value),
                        )
                        .child(hint(
                            &l,
                            if command {
                                "The command that starts it, as its instructions give it. Each agent starts it itself, on this computer."
                            } else {
                                "Where it answers, starting https://. One that needs a key or a sign-in is added in the agent itself."
                            },
                        )),
                )
                .child(
                    col()
                        .gap(l.t.px("space-2"))
                        .child(field_label(&l, "Give it to"))
                        .child(agents_row)
                        .child(hint(&l, "Cursor Agent has no command for this yet: add it in Cursor.")),
                )
                .child(
                    row().w_full().key("add-connector-actions").justify_end()
                        .gap(l.t.px("space-3"))
                        .child(button(&l, "Cancel", Tone::Neutral, busy).border_layout().key("add-connector-cancel").on_press(|s: &mut State| {
                            if s.connectors.add.busy.is_none() {
                                s.connectors.add.problem = None;
                                s.connectors.add.open = false;
                            }
                        }))
                        .child(primary_button(&l, &add_label, submit_disabled)
                            .opacity(if submit_disabled { 0.38 } else { 1.0 })
                            .border(1.0, Color::TRANSPARENT).border_layout().key("add-connector-add").on_press(add)),
                ),
        );
    }
    if let Some(problem) = &form.problem {
        body = body.child(text(problem.clone()).font(type_::BODY).color(l.c("amber-text")).wrap().key("add-connector-problem").role("alert"));
    }
    if let Some((name, rows)) = &form.results {
        // In Settings these rows lose their cards and become ruled columns (shell.css:7790,7831,13243–13260).
        let mut list = col().w_full().key("add-connector-result-list").pt(1.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"));
        for one in rows {
            let (state, tone, detail) = row_words(one);
            let agent = &one.result.agent;
            let who = locust_core::carry_on::display_name(agent).to_owned();
            // The receipt shares the health list's baseline grid, not a column centered on the status.
            // Only the agent mark and its name share an inline-flex line (shell.css:8567–8573).
            let gap = l.t.px("space-4");
            let body_size = l.t.px("text-body");
            let who = row().gap(7.0).center_y().key(format!("add-connector-who-{agent}"))
                .children(crate::look::controls::runtime_mark(&l, agent, 13.0, l.c("text-primary"), None, false))
                .child(text(who).font(rune::TextStyle { size: body_size, ..type_::BODY }.lh(body_size * type_::LEADING))
                    .exact_lines().color(l.c("text-primary")));
            let status = crate::connectors_section::connector_status(&l, &format!("add-connector-{agent}"), state, tone, true)
                .key(format!("add-connector-state-{agent}"));
            let mut result = col().w_full().gap(2.0).pt(10.0).pb(11.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
                .key(format!("add-connector-result-{agent}")).label(state)
                .child(row().w_full().gap(gap).items_baseline().key(format!("add-connector-receipt-head-{agent}")).child(status).child(who));
            if let Some(detail) = detail {
                result = result.child(col().w_full().pl(112.0 + gap).child(text(detail).font(type_::BODY).exact_lines().color(l.c("text-muted"))
                    .wrap().key(format!("add-connector-detail-{agent}"))));
            }
            list = list.child(result);
        }
        let mut results = col().w_full().gap(l.t.px("space-2")).key("add-connector-results").role("status")
            .label(format!("What each agent said about {name}")).child(field_label(&l, name)).child(list);
        let added = rows.iter().filter(|row| row.result.outcome == Outcome::Added).count();
        if added > 0 {
            let undoing = form.busy == Some(Busy::Undoing);
            let shown = (name.clone(), rows.clone());
            results = results.child(
                row().w_full().justify_between().gap(l.t.px("space-4")).center_y()
                    .key("add-connector-after").mt(l.t.px("space-2"))
                    .child(crate::settings_panel::components::note(&l, if added == 1 { "That agent has it from their next turn." } else { "Those agents have it from their next turn." })
                        .key("add-connector-after-note"))
                    .child(
                        button(&l, if undoing { "Taking it back…" } else { "Undo" }, Tone::Neutral, form.busy.is_some())
                            .border_layout().key("add-connector-undo")
                            .on_press(move |s: &mut State| undo(s, &shown)),
                    ),
            );
        }
        body = body.child(results);
    }
    body
}

#[cfg(any(test, feature = "tooling"))]
/// Settings › Connectors with the form open and filled in, three agents installed and one turned off.
pub(super) fn scene(s: &mut State) {
    crate::settings_panel::scene(s);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Connectors);
    s.connectors.connectors = Some(Vec::new());
    let form = &mut s.connectors.add;
    form.installed = Some(vec!["claude".into(), "codex".into(), "gemini".into()]);
    form.open = true;
    form.name = TextEdit::new("rea").max_utf16(64);
    form.value = TextEdit::new("npx -y rea-agents@6.3.0 mcp").max_utf16(2000);
    form.left = vec!["gemini".into()];
}

#[cfg(any(test, feature = "tooling"))]
/// What each agent said after an add, with Undo.
pub(super) fn added_scene(s: &mut State) {
    scene(s);
    let form = &mut s.connectors.add;
    form.open = false;
    let one = |agent: &str, outcome, said: Option<&str>| Row { result: AgentResult { agent: agent.into(), outcome, said: said.map(str::to_owned) }, undo: false };
    form.results = Some((
        "rea".into(),
        vec![
            one("claude", Outcome::Added, None),
            one("codex", Outcome::Had, None),
            one("gemini", Outcome::Failed, Some("It did not say whether it already has one named rea, so nothing was changed.")),
        ],
    ));
}

#[cfg(test)]
#[path = "add_connector_tests.rs"]
mod add_connector_tests;

#[cfg(test)]
#[path = "add_connector_every_agent_tests.rs"]
mod add_connector_every_agent_tests;

#[cfg(test)]
#[path = "add_connector_process_tests.rs"]
mod add_connector_process_tests;

#[cfg(test)]
#[path = "add_connector_port_tests.rs"]
mod add_connector_port_tests;
