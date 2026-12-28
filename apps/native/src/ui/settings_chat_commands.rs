//! Settings > Chat (Screens.tsx:2088–2108 and ChatCommands.tsx).
use super::*;
use crate::look::controls::{Look, Tone, button};
use crate::settings_panel::{components, shown_page};
use crate::settings_pages::SettingsPageId;
#[cfg(test)]
use std::path::Path;

const LEDE: &str = "Markdown files become slash commands in the chat box, next to the agents' own. Yours are on this computer. A folder's are in that folder, and only there.";
const SYNTAX: &str = "The top of the file can name a description, a teammate, and a mode. The rest is the prompt. $ARGUMENTS is everything typed after the name. $1 and $2 are the words, and the last one takes the rest. With none of those, what you type is added after a blank line. A line with !`command` inserts that command's output when you choose it. One in this folder asks before it runs; one of yours runs at once. Choosing a command fills the box. Send is what sends it.";

#[derive(Clone, Debug, PartialEq, Eq)]
struct FolderScope {
    profile: PathBuf,
    project: Option<PathBuf>,
}

type CommandList = Result<Vec<StoredCommand>, String>;
type CommandLists = (CommandList, CommandList);

#[derive(Default)]
pub(super) struct SettingsCommands {
    scope: Option<FolderScope>,
    rows: Option<CommandLists>,
    read: Latest<CommandLists>,
    generation: u64,
    opening: Vec<(u64, Latest<Result<(), String>>)>,
    refusal: Option<String>,
    #[cfg(test)]
    open_for_test: Option<fn(&Path) -> Result<(), String>>,
}

impl Own {
    pub(crate) fn set_settings_commands_waker(&mut self, waker: rune::Waker) {
        self.settings.read.set_waker(waker);
    }
}

fn scope(s: &State) -> Option<FolderScope> {
    if !crate::pages::is(s, crate::pages::Page::Settings) || shown_page(s) != Some(SettingsPageId::Chat) {
        return None;
    }
    let profile = context(s)?.profile;
    // ChatCommands.tsx:13,19 passes {}. terminal-folder.ts:13–23 starts with the host's current project
    // without resolving a selected conversation, teammate, or worktree.
    let project = s.home.folder_path.as_deref().filter(|path| !path.trim().is_empty()).map(PathBuf::from);
    Some(FolderScope { profile, project })
}

pub(super) fn poll(s: &mut State, _: &mut Tx) -> bool {
    let current = scope(s);
    let chat = &mut s.own_commands.settings;
    let mut changed = false;
    if chat.scope != current {
        chat.scope = current.clone();
        chat.rows = None;
        chat.refusal = None;
        chat.read.cancel();
        chat.generation = chat.generation.wrapping_add(1);
        if let Some(current) = current {
            chat.read.request(current, |scope| (
                own_commands::commands_checked_for(&scope.profile, scope.project.as_deref(), Source::Global),
                own_commands::commands_checked_for(&scope.profile, scope.project.as_deref(), Source::Project),
            ));
        }
        changed = true;
    }
    let reading = chat.read.is_pending();
    if !reading && let Some(list) = chat.read.take() {
        chat.rows = Some(list);
        changed = true;
    }
    chat.opening.retain(|(generation, open)| {
        if open.is_pending() {
            return true;
        }
        if *generation == chat.generation && let Some(Err(refusal)) = open.take() {
            chat.refusal = Some(refusal);
            changed = true;
        }
        false
    });
    changed
}

fn press_open(s: &mut State, tx: &mut Tx, shown: Option<&FolderScope>, which: Source) {
    let current = scope(s);
    if current.as_ref() != shown {
        // A press from a previous profile/project must not act on the newly active one.
        return;
    }
    let Some(current) = current else { return };
    if s.own_commands.settings.scope.as_ref() != Some(&current) {
        poll(s, tx);
    }
    #[cfg(test)]
    let open_for_test = s.own_commands.settings.open_for_test;
    let job = s.own_commands.settings.read.sibling();
    job.request(current, move |scope| {
        #[cfg(test)]
        if let Some(open) = open_for_test {
            return own_commands::open_folder(&scope.profile, which, scope.project.as_deref(), &mut |path| open(path));
        }
        own_commands::open_folder_here(&scope.profile, which, scope.project.as_deref())
    });
    let chat = &mut s.own_commands.settings;
    chat.opening.push((chat.generation, job));
}

fn list_row(l: &Look, row_id: &'static str, where_: &str, entries: Option<&CommandList>, which: Source, presented: Option<FolderScope>) -> El {
    let (empty, label, key) = match which {
        Source::Global => ("None yet. Add a Markdown file to the folder.", "Open your commands folder", "chat-commands-open-global"),
        Source::Project => ("None in this folder yet.", "Open this folder's commands", "chat-commands-open-project"),
    };
    // ChatCommands.tsx:24–34; shell.css:24–30,54–56,24902–24911,25766–25768; tokens.css:500,570.
    let inherited = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    let mut words = col().grow(1.0).shrink().min_w(0.0).gap(1.0).child(
        text(where_.to_owned()).font(rune::TextStyle { weight: 500.0, ..inherited }).color(l.c("text-primary")).wrap(),
    );
    let entries = match entries {
        None => { words = words.child(components::note(l, "Reading commands…").pretty_lines()); &[][..] }
        Some(Err(why)) => { words = words.child(components::note(l, why.clone()).pretty_lines()); &[][..] }
        Some(Ok(rows)) => {
            if rows.is_empty() { words = words.child(components::note(l, empty).pretty_lines()); }
            rows.as_slice()
        }
    };
    for command in entries.iter().filter(|command| command.source == which) {
        let mut line = row().key(format!("chat-command-{}", command.name)).w_full().min_w(0.0)
            .items_baseline().flex_wrap().gaps(l.t.px("space-2"), l.t.px("space-4"))
            .child(text(format!("/{}", command.name)).font(inherited.family(l.ty.mono.family))
                .color(l.c("text-primary")).shrink().wrap());
        if let Some(description) = &command.description {
            line = line.child(components::note(l, description.clone()).shrink().pretty_lines());
        }
        words = words.child(line);
    }
    // File manager is always local in the native window. This is .lc-button, not .lc-control.
    row().key(row_id).w_full().min_h(44.0).gap(l.t.px("space-6")).center_y().py(11.0)
        .child(words)
        .child(button(l, "Open folder", Tone::Neutral, false).key(key).label(label)
            .on_press_tx(move |s: &mut State, tx| press_open(s, tx, presented.as_ref(), which)))
}

fn heading(l: &Look, label: &'static str) -> El {
    // shell.css:25727–25733, not the first page heading (Chat already has its own page heading).
    text(label).role("heading").level(2).font(rune::TextStyle { weight: 600.0, ..type_::BODY }).color(l.c("text-primary"))
}

pub(in crate) fn settings_commands(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
    let chat = &s.own_commands.settings;
    let current = scope(s);
    let same_scope = chat.scope == current;
    let rows = if same_scope { chat.rows.as_ref() } else { None };
    // shell.css:12945–12972,24913–24915,25789–25807: no nested card, a single inset rule,
    // 11px padding on each row and no hover fill on the row itself. The parent's 8px gap + 12px margin is 20px.
    let list = col().key("chat-commands-list").w_full().mt(4.0)
        .child(list_row(&l, "chat-commands-global", "On this computer", rows.map(|row| &row.0), Source::Global, current.clone()))
        .child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)))
        .child(list_row(&l, "chat-commands-project", "This folder", rows.map(|row| &row.1), Source::Project, current));
    let mut command_list = col().w_full().gap(l.t.px("space-5")).child(list);
    if same_scope && let Some(refusal) = &chat.refusal {
        // ChatCommands.tsx:55 uses a paragraph, whose top margin is one em.
        command_list = command_list.child(components::note(&l, refusal.clone()).pretty_lines().key("chat-commands-refusal").mt(12.0).mb(12.0));
    }
    components::settings_box(&l, "chat-commands", col().w_full()
        .child(heading(&l, "Your commands").mb(4.0))
        .child(components::setting_lede(&l, "chat-commands-lede", LEDE).pretty_lines().mb(10.0))
        .child(command_list)).mb(12.0)
}

pub(in crate) fn settings_syntax(p: &Palette) -> El {
    let l = Look::of(p);
    components::settings_box(&l, "chat-commands-syntax", col().w_full()
        .child(heading(&l, "How to write one").mb(4.0))
        .child(components::note(&l, SYNTAX).pretty_lines().key("chat-commands-help"))).mb(20.0)
}

#[cfg(test)]
#[path = "settings_chat_commands_tests.rs"]
mod tests;
