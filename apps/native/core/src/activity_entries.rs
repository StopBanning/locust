//! The change card counts the patch it can draw, not the runtime's header.
use crate::{changes, ledger::{Item, Status}};
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patch { pub text: String, pub added: usize, pub removed: usize, pub truncated: bool }
#[derive(Clone, Debug)]
pub struct FileEntry { pub key: String, pub file: changes::File, pub counts: (usize, usize), pub reported: Option<(usize, usize)>, pub large: bool, pub truncated: bool }
impl FileEntry {
    /// diff.ts `fileRowCounts`: the counts a file's row may say. The tool's own record when there is one; none when
    /// the excerpt was cut (its lines are not the change's), so "large" says it; else the lines drawn.
    pub fn row_counts(&self) -> Option<(usize, usize)> {
        if let Some(reported) = self.reported {
            return Some(reported);
        }
        (!self.truncated).then_some(self.counts)
    }

    /// A later edit of the same file in the same turn, on this file's row.
    pub fn then(&mut self, later: FileEntry) {
        let replaced = matches!(later.file.status.as_str(), "DELETED") || (later.file.status == "ADDED" && self.file.status != "DELETED");
        let both = self.row_counts().zip(later.row_counts()).map(|((a, d), (x, y))| (a + x, d + y));
        let cut = self.truncated || later.truncated;
        if replaced {
            *self = FileEntry { key: std::mem::take(&mut self.key), ..later };
            return;
        }
        if cut {
            // Lines are missing from one of them, so nothing can be placed: the counts are the two steps' own.
            self.file.status = self.file.status_after(&later.file.status);
            self.file.hunks.extend(later.file.hunks);
        } else {
            self.file.then(later.file);
        }
        self.counts = self.file.counts();
        self.reported = both.filter(|_| cut);
        self.truncated = cut;
        let total = self.reported.unwrap_or(self.counts);
        self.large = total.0 + total.1 > 200 || cut;
    }
}
pub fn files(item: &Item) -> Vec<FileEntry> {
    let Item::Tool { detail, .. } = item else { return vec![] };
    let Some(patch) = &detail.patch else { return vec![] };
    let parsed = changes::parse(&patch.text);
    let single = parsed.len() == 1;
    parsed.into_iter().enumerate().map(|(i, file)| {
        let counts = file.counts();
        let reported = (patch.truncated && single).then_some((patch.added, patch.removed));
        let total = reported.unwrap_or(counts);
        FileEntry { key: format!("{}/file/{i}", detail.id), file, counts, reported, large: total.0 + total.1 > 200 || patch.truncated, truncated: patch.truncated }
    }).collect()
}
/// File identity uses the displayed path, status and every hunk/row. Restatements fold;
/// a later real edit to the same path has different hunks and stays visible.
pub fn path_key(path: &str, workspace: Option<&str>) -> String {
    crate::static_regex!(r"[\\/]+").replace_all(&crate::path_words::relative_path(path, workspace), "/").trim_start_matches("./").to_lowercase()
}
pub fn entries(items: &[Item], workspace: Option<&str>) -> Vec<(usize, FileEntry)> {
    let mut seen = std::collections::HashSet::new();
    items.iter().enumerate().flat_map(|(i,item)| files(item).into_iter().map(move |f|(i,f))).filter(|(_,f)| {
        let signature = format!("{}|{}|{:?}", path_key(&f.file.path, workspace), f.file.status, f.file.hunks);
        seen.insert(signature)
    }).collect()
}
pub fn counts(items: &[Item]) -> (usize, usize) { counts_in(items, None) }
pub fn counts_in(items: &[Item], workspace: Option<&str>) -> (usize, usize) {
    net_entries(items, workspace).iter().fold((0,0), |(a,d), (_,f)| (a+f.counts.0,d+f.counts.1))
}
/// ActivityCard.tsx: the card's line counts are its file rows' own (`row_counts`) added up, and none when any row has
/// none (a cut excerpt), so a header never says what its rows could not.
pub fn header_counts(items: &[Item], workspace: Option<&str>) -> Option<(usize, usize)> {
    header_counts_of(&net_entries(items, workspace))
}
/// [`header_counts`] from a group's [`net_entries`] already made: a window builds them once per group of steps.
pub fn header_counts_of(entries: &[(usize, FileEntry)]) -> Option<(usize, usize)> {
    if entries.is_empty() {
        return None;
    }
    entries.iter().map(|(_, f)| f.row_counts()).try_fold((0, 0), |(a, d), c| c.map(|(x, y)| (a + x, d + y)))
}
pub fn changed_paths(items: &[Item]) -> Vec<String> {
    items.iter().flat_map(|item| {
        let files = files(item);
        if !files.is_empty() { return files.into_iter().map(|f| f.file.path).collect(); }
        match item {
            Item::Tool { summary, name, status, .. } if crate::activity_summary::is_edit(item) && *status != Status::Failed => {
                (if summary.is_empty() {name} else {summary}).lines().map(str::trim).filter(|p|!p.is_empty()).map(str::to_owned).collect()
            },
            _ => vec![],
        }
    }).collect()
}
pub fn file_count(paths: &[String], workspace: Option<&str>) -> usize {
    paths.iter().map(|p|path_key(p,workspace)).collect::<std::collections::HashSet<_>>().len()
}
pub fn default_open(entries: &[FileEntry]) -> Option<&str> {
    let first = entries.first()?;
    let path = first.file.path.to_lowercase();
    let page = first.file.status == "ADDED" && (path.ends_with(".html") || path.ends_with(".htm"));
    (!first.large || page).then_some(first.key.as_str())
}
/// ActivityCard.tsx `newPageEntry` (0.580): the turn's files card opens a new web page, wherever it sits in the
/// list, and nothing else; a changed page and any other new file stay folded.
pub fn new_page_entry(entries: &[FileEntry]) -> Option<&str> {
    entries.iter().find(|e| crate::changes::new_document(&e.file) == Some(crate::changes::NewDocument::Page)).map(|e| e.key.as_str())
}
pub fn unreported(item: &Item) -> Option<(&str, bool, bool)> {
    let Item::Tool { name, summary, status, detail } = item else { return None };
    (crate::activity_summary::is_edit(item) && files(item).is_empty()).then_some((if summary.is_empty() { name } else { summary }, *status != Status::Running, detail.runtime_status == "result too large to keep"))
}
pub fn tool_name<'a>(name: &'a str, target: &str) -> Option<&'a str> { (name != target).then_some(name) }
/// The word beside a row, in Claude Code's own tool words (ActivityCard.tsx `fileToolWord`, 0.545): every runtime's
/// read, search, listing, fetch and Antigravity's write and edit say what Claude Code's would; Codex's `file_change`
/// says "changed"; a word with no counterpart stays its own.
pub fn file_tool_word(tool: &str) -> &str {
    if tool == "file_change" {
        return "changed";
    }
    let words: [(&regex::Regex, &str); 8] = [
        (crate::static_regex!(r"(?i)^(read|read_?file|readfile|view|view_?file|view_?file_?outline|view_?code_?item|open_?file|readtoolcall)$"), "Read"),
        (crate::static_regex!(r"(?i)^(write_file|write_?to_?file)$"), "Write"),
        (crate::static_regex!(r"(?i)^(edit_file|replace_file_content|multi_replace_file_content)$"), "Edit"),
        (crate::static_regex!(r"(?i)^(grep|grep_?search|ripgrep|codebase_?search|semsearch)$"), "Grep"),
        (crate::static_regex!(r"(?i)^(glob|find_?by_?name|file_?search|list_?dir|list_?directory|listdir|ls)$"), "Glob"),
        (crate::static_regex!(r"(?i)^(web_?search|search_?web|websearch)$"), "WebSearch"),
        (crate::static_regex!(r"(?i)^(fetch|web_?fetch|read_?url(_?content)?|url_?content)$"), "WebFetch"),
        (crate::static_regex!(r"(?i)^(image_?generation|image_?gen|generate_?image)$"), "Image"),
    ];
    words.iter().find(|(pattern, _)| pattern.is_match(tool)).map_or(tool, |(_, word)| *word)
}
#[cfg(test)]
#[path = "activity_entries_tests.rs"] mod tests;

/// A helper's target is its assignment; a bare launcher is never a file path.
pub fn helper_description<'a>(tool: &str, target: &'a str) -> &'a str {
    if !target.is_empty() && target != tool { return target; }
    match tool.to_lowercase().as_str() {
        "subagent:wait" | "subagent:wait_agent" => "waiting for a subagent to report",
        "subagent:send_input" => "a message to a subagent",
        "subagent:close_agent" | "subagent:close" => "closing a subagent",
        _ => "a subagent, unnamed",
    }
}

thread_local! {
    static NET_ENTRIES_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times [`net_entries`] ran on this thread. Each run parses every patch of its items again, so a build of
/// the window makes them once per group of steps: tests read this before and after a build.
pub fn net_entries_made() -> usize {
    NET_ENTRIES_MADE.with(std::cell::Cell::get)
}

/// The host's net patch replaces step patches on the files card, while the
/// steps keep their own evidence. Without an observation, every real edit stays.
pub fn net_entries(items: &[Item], workspace: Option<&str>) -> Vec<(usize, FileEntry)> {
    NET_ENTRIES_MADE.with(|made| made.set(made.get() + 1));
    let rows: Vec<_> = items.iter().enumerate().flat_map(|(i,item)| files(item).into_iter().map(move |f|(i,f))).collect();
    let observed = rows.iter().filter(|(i,_)| matches!(&items[*i], Item::Tool {detail,..} if detail.observed_edit))
        .map(|(_,f)| path_key(&f.file.path, workspace)).collect::<std::collections::HashSet<_>>();
    let mut seen = std::collections::HashSet::new();
    rows.into_iter().filter(|(i,f)| !observed.contains(&path_key(&f.file.path, workspace))
        || matches!(&items[*i], Item::Tool {detail,..} if detail.observed_edit)).filter(|(_,f)| {
            let identity = format!("{:?}", (path_key(&f.file.path, workspace), &f.file.status, &f.file.hunks));
            seen.insert(identity)
        }).collect()
}
#[cfg(test)]
#[path = "disk_observation_tests.rs"] mod disk_observation_tests;

#[cfg(test)]
#[path = "two_files_with_one_name_stay_two_tests.rs"]
mod two_files_with_one_name_stay_two_tests;
