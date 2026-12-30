//! The person's own commands in the window (Electron App.tsx's `ownCommandMenu` effect over
//! `own-command-host.ts`): the Markdown files in `<profile>/commands` and in the conversation folder's
//! `.locust/commands`, read in a job whenever the conversation, its teammate or the open folder changes, never while
//! drawing.
use super::*;
use locust_core::own_commands::{self, Expanded, Source, StoredCommand};
use std::path::PathBuf;

#[path = "settings_chat_commands.rs"]
mod settings_chat_commands;
pub(super) use settings_chat_commands::{settings_commands, settings_syntax};

/// Who a command is read for: the profile its own folder is in, the conversation's teammate, and the folder Locust has
/// open (App.tsx's context: the run's mission, the picked teammate, else the workspace).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Context {
    pub profile: PathBuf,
    pub teammate: Option<Teammate>,
    pub open: Option<String>,
}

impl Context {
    /// The conversation's folder, found as its terminal and its `!` commands find it (`terminal_panel::folder`): the
    /// teammate's own, else the folder Locust has open. Reads the disk, so only in a job or on a press.
    pub fn folder(&self) -> Option<PathBuf> {
        self.teammate
            .as_ref()
            .and_then(|teammate| native::folder_for(teammate, &self.profile).ok())
            .or_else(|| self.open.as_ref().map(PathBuf::from))
    }
}

#[derive(Default)]
pub(super) struct Own {
    /// What the `/` menu offers of the person's own, in readTree's order: theirs, then the folder's.
    pub listed: Vec<StoredCommand>,
    /// The context the list was last asked for.
    pub read_for: Option<Context>,
    /// A folder's command waiting for Allow or Not now.
    pub ask: Option<Ask>,
    settings: settings_chat_commands::SettingsCommands,
}

/// The context now, or nothing before Locust has a data folder.
pub(super) fn context(s: &State) -> Option<Context> {
    let profile = s
        .data
        .as_ref()
        .map(|store| store.electron().to_path_buf())
        .or_else(|| native::store().map(|store| store.electron().to_path_buf()))?;
    Some(Context {
        profile,
        teammate: selected_conversation(s).map(|(teammate, _)| teammate.clone()),
        open: s.home.folder_path.clone(),
    })
}

/// Take a finished read, and ask again when the context has changed; and take a chosen command once it is expanded.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = settings_chat_commands::poll(s, tx);
    if let Some((chosen, answer)) = s.own_commands_expand_job.take() {
        landed(s, tx, chosen, answer);
        changed = true;
    }
    if let Some(listed) = s.own_commands_job.take() {
        s.own_commands.listed = listed;
        changed = true;
    }
    // The job reads only the profile and folders. Busy/face/model changes neither change its
    // destination nor warrant a fresh snapshot of a whole teammate to compare on every poll.
    let fallback;
    let store = match s.data.as_ref() {
        Some(store) => store,
        None => {
            fallback = native::store();
            let Some(store) = fallback.as_ref() else { return changed };
            store
        }
    };
    let profile = store.electron();
    let teammate = selected_conversation(s).map(|(t, _)| t);
    let already_read = s.own_commands.read_for.as_ref().is_some_and(|last| {
        profile == last.profile.as_path()
            && last.open == s.home.folder_path
            && match (last.teammate.as_ref(), teammate) {
                (None, None) => true,
                (Some(old), Some(new)) => old.id == new.id && old.folder == new.folder,
                _ => false,
            }
    });
    if !already_read {
        let wanted = Context { profile: profile.to_path_buf(), teammate: teammate.cloned(), open: s.home.folder_path.clone() };
        s.own_commands.read_for = Some(wanted.clone());
        s.own_commands_job.request(wanted, |context| own_commands::commands_in(&context.profile, context.folder().as_deref()));
    }
    changed
}

/// A folder's command waiting for the person's yes before its `!` lines run (App.tsx `commandAsk`): what to expand
/// again once allowed, and the lines the card names.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Ask {
    pub name: String,
    pub source: Source,
    pub args: String,
    pub lines: Vec<String>,
    pub target: Option<composer::DraftTarget>,
    /// What the box said when the command was chosen.
    pub at_press: String,
    pub context: Option<Context>,
}

/// One command chosen from the menu, as App.tsx's `chooseOwnCommand` and `allowCommandAsk` send it to be expanded.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chosen {
    pub name: String,
    pub source: Source,
    pub args: String,
    target: composer::DraftTarget,
    at_press: String,
    context: Context,
}

/// The person's own commands as `/` menu rows (Composer.tsx's `ownRows`), in readTree's order.
pub(super) fn menu_rows(s: &State) -> Vec<composer::SlashCommand> {
    composer::own_slash_commands(&s.own_commands.listed)
}

/// Choosing one of the person's commands (App.tsx `chooseOwnCommand`): its prompt is expanded off the window's thread
/// and lands in the box; nothing is sent.
pub(super) fn choose(s: &mut State, name: &str, source: Source, args: &str) {
    let Some(context) = context(s) else { return };
    let Some(target) = composer_wiring::capture_draft_key(s) else { return };
    let chosen = Chosen { name: name.to_owned(), source, args: args.to_owned(), target, at_press: s.draft.text.clone(), context: context.clone() };
    s.own_commands_expand_job.request((context, chosen), |(context, chosen)| {
        let answer = own_commands::expand_here(&context.profile, context.folder().as_deref(), &chosen.name, chosen.source, &chosen.args);
        (chosen, answer)
    });
}

/// Allow, on the card (App.tsx `allowCommandAsk`): the folder is allowed for good, then the command is expanded again.
/// A folder that could not be allowed leaves the card as it was.
pub(super) fn allow_ask(s: &mut State) {
    let Some(ask) = s.own_commands.ask.clone() else { return };
    let (Some(target), Some(context)) = (ask.target, ask.context) else { return };
    let chosen = Chosen { name: ask.name, source: ask.source, args: ask.args, target, at_press: ask.at_press, context: context.clone() };
    s.own_commands_expand_job.request((context, chosen), |(context, chosen)| {
        let folder = context.folder();
        let answer = match own_commands::allow(&context.profile, folder.as_deref()) {
            Ok(()) => own_commands::expand_here(&context.profile, folder.as_deref(), &chosen.name, chosen.source, &chosen.args),
            Err(refused) => Expanded::Refused(refused),
        };
        (chosen, answer)
    });
}

/// Not now, on the card or Escape in the box: the card goes and the box stays as it was.
pub(super) fn not_now(s: &mut State) {
    s.own_commands.ask = None;
}

/// An expanded command lands (App.tsx's `.then`): a refusal changes nothing in the box and says why under it (Electron
/// says nothing); the folder's lines wait on the card; a prompt goes into the box.
fn landed(s: &mut State, tx: &mut Tx, chosen: Chosen, answer: Expanded) {
    match answer {
        Expanded::Refused(why) => s.composer_note = Some(why),
        Expanded::Ask(lines) => s.own_commands.ask = Some(Ask { name: chosen.name, source: chosen.source, args: chosen.args, lines, target: Some(chosen.target), at_press: chosen.at_press, context: Some(chosen.context) }),
        Expanded::Text { text, mode, teammate } => {
            let text = composer_wiring::with_words_typed_since(s, &chosen.target, &chosen.at_press, text);
            apply(s, tx, &chosen.target, text, mode, teammate);
        }
    }
}

/// App.tsx `applyOwnCommand`: the mode the file names when the organization allows it (Auto turned on in Settings
/// first, as choosing Auto does), the teammate it names when there is one by that name, and the prompt into the box
/// with nothing attached. Nothing is sent.
fn apply(s: &mut State, tx: &mut Tx, target: &composer::DraftTarget, text: String, mode: Option<&'static str>, teammate: Option<String>) {
    s.own_commands.ask = None;
    let now = composer_wiring::capture_draft_key(s);
    let on_screen = now.is_some_and(|now| composer_wiring::resolve_draft_key(s, &now) == composer_wiring::resolve_draft_key(s, target));
    let current = selected_conversation(s).map(|(t, _)| t.id.clone());
    let other = teammate.filter(|_| on_screen)
        .and_then(|name| s.teammates.iter().find(|one| one.name.to_lowercase() == name.to_lowercase()).map(|one| one.id.clone()))
        .filter(|id| current.as_deref() != Some(id.as_str()));
    if let Some(id) = other {
        // The teammate first, then the words: changing teammate puts this box away as it is, all but the command itself.
        if s.draft.text.trim_start().starts_with('/') { s.draft.clear(); }
        select_teammate(s, &id, tx);
        // A draft already waiting in that teammate's box is the person's, and stays below.
        let words = composer::Drafts::restored_text(&text, &s.draft.text);
        let files = s.attached.clone();
        let Some(theirs) = composer_wiring::capture_draft_key(s) else { return };
        composer_wiring::fill_draft(s, &theirs, words, files);
    } else if !composer_wiring::fill_draft(s, target, text, Vec::new()) {
        return;
    }
    if let Some(mode) = mode
        && !crate::cloud_tasks::in_codex_cloud(s)
        && locust_core::org_policy::mode_allowed(Some(&locust_core::org_policy::current()), mode)
    {
        if mode == "auto" {
            enable_auto_mode(s);
        }
        // Of the screen on view: Home and the Board keep a mode of their own.
        pick_composer_mode(s, mode.to_owned());
    }
}

/// Settings' Auto switch turned on, as App.tsx does before a command's Auto mode (`writeWorkspaceSettings`).
fn enable_auto_mode(s: &mut State) {
    let Some(store) = s.data.clone() else { return };
    if crate::workspace_settings::load(&store).is_ok_and(|settings| !settings.auto_mode)
        && crate::workspace_settings::write_settings(&store, &serde_json::json!({"autoMode": true})).is_ok()
    {
        s.settings_panel.settings.auto_mode = true;
    }
}

/// CommandAsk (OwnCommand.tsx): a folder's `!` lines, named, before they run. Allow is for the folder, once; Not now
/// leaves the box as it was.
pub(super) fn ask_card(s: &State, p: &Palette) -> Option<El> {
    let ask = s.own_commands.ask.as_ref()?;
    let l = crate::look::controls::Look::of(p);
    let mono = l.ty.mono.lh(l.ty.mono.size * crate::look::type_::LEADING);
    let mut lines = col().key("command-ask-lines").w_full().pl(l.t.px("space-6")).role("list");
    for line in &ask.lines {
        lines = lines.child(row().w_full().role("listitem").gap(l.t.px("space-2"))
            .child(text("•").font(mono).color(l.c("text-primary")))
            .child(text(line.clone()).font(mono).color(l.c("text-primary"))
                .shrink().wrap().selectable(true)));
    }
    Some(
        col()
            .key("command-ask")
            .self_stretch()
            .mx(l.t.px("space-2"))
            .mb(l.t.px("space-3"))
            .gap(l.t.px("space-3"))
            .padding(l.t.px("space-4") + 1.0)
            .radius(l.t.px("radius-card"))
            .fill(l.c("bg-raised-2"))
            .border(1.0, l.c("border-strong"))
            .role("dialog")
            .label("Allow this folder's commands")
            .child(
                text("This folder's commands have not been allowed to run yet. Allow them once, and these will run:")
                    .color(p.text)
                    .w_full()
                    .wrap(),
            )
            .child(lines)
            .child(
                row()
                    .gap(l.t.px("space-3"))
                    .child(crate::look::controls::button(&l, "Allow", crate::look::controls::Tone::Neutral, false).key("command-ask-allow").on_press(allow_ask))
                    .child(crate::look::controls::button(&l, "Not now", crate::look::controls::Tone::Neutral, false).key("command-ask-not-now").on_press(not_now)),
            ),
    )
}

#[cfg(test)]
#[path = "own_commands_ui_tests.rs"]
mod own_commands_ui_tests;
