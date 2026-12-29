//! The foot of a finished turn (Thread.tsx `TurnFoot`, `filesHeading`; missionView.ts `pathInWorkspace`, 0.491 /
//! 0.494 / 0.672 / 2026-10-05): the files the turn changed, one row each, headed by what the runtime edited apart
//! from what only changed in the folder while it ran. Paths outside the folder (a scratch tree a resumed run wrote
//! into) are not the turn's files, unless every edit is outside, when they are all there is to show.
use crate::activity_entries::{FileEntry, net_entries, path_key, unreported};
use crate::ledger::{Item, Status};

/// One row of the foot's files card: a file with its patch, or a file the turn named with no diff to show.
#[derive(Clone, Debug)]
pub enum Row {
    File { at: usize, entry: FileEntry, observed: bool },
    Unreported { at: usize, path: String, observed: bool },
}

impl Row {
    #[cfg(test)]
    fn path(&self) -> &str {
        match self {
            Row::File { entry, .. } => &entry.file.path,
            Row::Unreported { path, .. } => path,
        }
    }
    fn observed(&self) -> bool {
        matches!(self, Row::File { observed: true, .. } | Row::Unreported { observed: true, .. })
    }
}

#[derive(Clone, Debug)]
pub struct Foot {
    /// `filesHeading`: "Edited 1 file · 2 more changed in the folder", or "2 files changed in the folder while it ran".
    pub heading: String,
    /// Indices of the turn's items the card is drawn from.
    pub edits: Vec<usize>,
    pub rows: Vec<Row>,
    pub edited: usize,
    pub seen: usize,
}

/// missionView.ts `pathInWorkspace`: inside the folder, already relative to it, or a copy of it that maps inside.
pub fn path_in_workspace(path: &str, workspace: Option<&str>) -> bool {
    let Some(folder) = workspace.filter(|w| !w.is_empty()) else { return true };
    let normalise = |v: &str| crate::invariants::regex(r"[\\/]+").replace_all(v, "/").trim_end_matches('/').to_lowercase();
    let (root, full) = (normalise(folder), normalise(path));
    if full == root || full.starts_with(&format!("{root}/")) {
        return true;
    }
    let absolute = crate::invariants::regex(r"^(?:[a-z]:)?/");
    if !absolute.is_match(&full) {
        return true;
    }
    let relative = crate::path_words::relative_path(path, Some(folder));
    relative != path && !crate::invariants::regex(r"^(?:[a-zA-Z]:)?[\\/]").is_match(&relative)
}

/// Thread.tsx `filesHeading`.
pub fn files_heading(edited: usize, seen: usize, undone: bool) -> String {
    let files = |n: usize| if n == 1 { "1 file".to_owned() } else { format!("{n} files") };
    let said = if edited > 0 {
        format!("Edited {}{}", files(edited), if seen > 0 { format!(" \u{b7} {seen} more changed in the folder") } else { String::new() })
    } else {
        format!("{} changed in the folder while it ran", files(seen))
    };
    if undone { format!("{said} \u{b7} undone") } else { said }
}

fn observed_status(item: &Item) -> &str {
    match item {
        Item::Tool { detail, .. } => &detail.runtime_status,
        _ => "",
    }
}

/// The foot of one finished turn, from that turn's items; None when nothing changed.
pub fn turn_foot(items: &[Item], workspace: Option<&str>) -> Option<Foot> {
    let named: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| crate::activity_summary::is_edit(item) && !matches!(item, Item::Tool { status: Status::Failed, .. }))
        // Late new runtime tools are not this finished turn’s work; the host can still record what it saw.
        .filter(|(_, item)| !matches!(item, Item::Tool { detail, .. } if detail.after_end && !detail.observed_edit))
        .map(|(i, _)| i)
        .collect();
    let path_of = |i: usize| match &items[i] {
        Item::Tool { summary, .. } => summary.clone(),
        _ => String::new(),
    };
    let in_folder: Vec<usize> = named.iter().copied().filter(|&i| path_in_workspace(&path_of(i), workspace)).collect();
    let edits = if in_folder.is_empty() { named } else { in_folder };
    let picked: Vec<Item> = edits.iter().map(|&i| items[i].clone()).collect();
    // Keep the projected file identity separate from the words on screen.
    // In Electron, an unnamed edit is one empty identity (missionView.ts:
    // 3441–3447,512–527,599–602). Its tool is only a display fallback.
    let mut rows: Vec<(Row, Option<String>)> = net_entries(&picked, workspace)
        .into_iter()
        .map(|(at, entry)| {
            let key = Some(path_key(&entry.file.path, workspace));
            (Row::File { at: edits[at], observed: observed_status(&picked[at]) == "observed on disk", entry }, key)
        })
        .collect();
    for (at, item) in picked.iter().enumerate() {
        let Some((name, _, _)) = unreported(item) else { continue };
        let many = crate::activity_summary::unreported_paths(item);
        let unnamed = many.is_empty()
            && matches!(item, Item::Tool { summary, .. } if summary.is_empty());
        let paths = if many.is_empty() { vec![name.to_owned()] } else { many };
        let observed = crate::invariants::regex(r"on disk|from disk").is_match(observed_status(item));
        for path in paths {
            let key = (!unnamed).then(|| path_key(&path, workspace));
            // A FILE THE HOST SAW CHANGE BUT COULD NOT READ (netFileEntries, 0.672): ONE step that changed it is its
            // net change and stands in for the host's row; several are not (each is part of it), so the host's word
            // stays and the steps' rows give way to it.
            let is_step = |(row, identity): &(Row, Option<String>)| matches!(row, Row::File { observed: false, .. }) && *identity == key;
            let steps = rows.iter().filter(|r| is_step(r)).count();
            if observed && steps > 1 {
                rows.retain(|r| !is_step(r));
            } else if rows.iter().any(|(_, identity)| *identity == key) {
                continue;
            }
            rows.push((Row::Unreported { at: edits[at], path, observed }, key));
        }
    }
    // netFileEntries only filters, leaving the original details' order (missionView.ts:625–632).
    rows.sort_by_key(|(r, _)| match r { Row::File { at, .. } | Row::Unreported { at, .. } => *at });
    // One row per file, with every edit of it. Electron keeps the first one's lines alone, so a file edited three times
    // said what its first edit did; the host's own look (`observed`) is already the whole change.
    let mut place = std::collections::HashMap::<Option<String>, usize>::new();
    let mut kept: Vec<Row> = Vec::new();
    for (row, key) in rows {
        match place.entry(key) {
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert(kept.len());
                kept.push(row);
            }
            std::collections::hash_map::Entry::Occupied(held) => {
                if let (Row::File { entry, observed: false, .. }, Row::File { entry: later, observed: false, .. }) = (&mut kept[*held.get()], row) {
                    entry.then(later);
                }
            }
        }
    }
    let rows = kept;
    let seen = rows.iter().filter(|r| r.observed()).count();
    let edited = rows.len() - seen;
    (edited + seen > 0).then(|| Foot { heading: files_heading(edited, seen, false), edits, rows, edited, seen })
}

#[cfg(test)]
#[path = "step_change_tests.rs"]
mod step_change_tests;

#[cfg(test)]
#[path = "turn_foot_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "turn_foot_order_tests.rs"]
mod order_tests;
