//! Read-only folder diffs. Commands and bounds ported from main/folder-commit.ts.
use std::{path::Path, process::Command};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub kind: char,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hunk {
    pub old: usize,
    pub new: usize,
    pub heading: String,
    pub rows: Vec<Row>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub status: String,
    pub hunks: Vec<Hunk>,
}
impl File {
    /// This file's change followed by a later one in the same turn: every edit of a file counts, not only its first.
    /// A new file stays new, with the later edit made in it wherever its lines are where that edit says they are, so
    /// it still reads as the file it became; otherwise the later lines follow the earlier ones.
    pub fn then(&mut self, later: File) {
        let status = self.status_after(&later.status);
        match later.status.as_str() {
            // Written whole again, or gone: what came before is no longer in it.
            "DELETED" => *self = later,
            "ADDED" if self.status != "DELETED" => *self = later,
            "ADDED" => self.hunks.extend(later.hunks),
            _ => {
                if self.status == "ADDED" && let Some(whole) = self.new_file_after(&later.hunks) {
                    self.hunks = vec![whole];
                } else {
                    self.hunks.extend(later.hunks);
                }
            }
        }
        self.status = status;
    }

    /// What became of the file after a later step: one removed and made again was changed, a new one stays new.
    pub fn status_after(&self, later: &str) -> String {
        match (self.status.as_str(), later) {
            (_, "DELETED") => "DELETED",
            ("DELETED", "ADDED") => "MODIFIED",
            (_, "ADDED") => "ADDED",
            (was, _) => was,
        }
        .into()
    }

    /// A new file's one hunk with `later` made in it; None when a line is not where `later` says it is.
    fn new_file_after(&self, later: &[Hunk]) -> Option<Hunk> {
        let [first] = self.hunks.as_slice() else { return None };
        if first.rows.iter().any(|r| r.kind != '+') {
            return None;
        }
        let was: Vec<&str> = first.rows.iter().map(|r| r.text.as_str()).collect();
        let (mut out, mut at): (Vec<&str>, usize) = (Vec::new(), 0);
        for hunk in later {
            // `@@ -3,0 +4 @@` adds after line 3; every other hunk starts at its first line.
            let adds_only = hunk.rows.iter().all(|r| r.kind == '+');
            let start = if adds_only { hunk.old } else { hunk.old.checked_sub(1)? };
            out.extend(was.get(at..start)?);
            at = start;
            for row in &hunk.rows {
                match row.kind {
                    '+' => out.push(&row.text),
                    ' ' | '-' => {
                        if *was.get(at)? != row.text {
                            return None;
                        }
                        if row.kind == ' ' {
                            out.push(&row.text);
                        }
                        at += 1;
                    }
                    _ => return None,
                }
            }
        }
        out.extend(was.get(at..)?);
        let rows = out.into_iter().enumerate()
            .map(|(i, text)| Row { kind: '+', old: None, new: Some(first.new + i), text: text.to_owned() })
            .collect();
        Some(Hunk { old: first.old, new: first.new, heading: first.heading.clone(), rows })
    }

    pub fn counts(&self) -> (usize, usize) {
        self.hunks
            .iter()
            .flat_map(|h| &h.rows)
            .fold((0, 0), |(a, d), r| {
                (
                    a + usize::from(r.kind == '+'),
                    d + usize::from(r.kind == '-'),
                )
            })
    }
    pub fn after(&self) -> Option<String> {
        if self.status == "DELETED" {
            return None;
        }
        let parts: Vec<_> = self
            .hunks
            .iter()
            .map(|h| {
                h.rows
                    .iter()
                    .filter(|r| r.kind != '-')
                    .map(|r| r.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|s| !s.is_empty())
            .collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }
}
impl Hunk {
    pub fn range(&self) -> String {
        let old = self.rows.iter().filter(|r| r.kind != '+').count();
        let new = self.rows.iter().filter(|r| r.kind != '-').count();
        let span = |s, n| {
            if n == 1 {
                format!("{s}")
            } else {
                format!("{s},{n}")
            }
        };
        format!("@@ -{} +{} @@", span(self.old, old), span(self.new, new))
    }
    pub fn sides(&self) -> (String, String) {
        (
            self.rows
                .iter()
                .filter(|r| r.kind != '+')
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            self.rows
                .iter()
                .filter(|r| r.kind != '-')
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}
/// A name as git writes it: one with a quote, a control character or a letter past plain English stands in quotes,
/// with those bytes escaped.
fn written_name(said: &str) -> String {
    let Some(inner) = said.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else { return said.to_owned() };
    let mut bytes = inner.bytes().peekable();
    let mut name = Vec::with_capacity(inner.len());
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            name.push(byte);
            continue;
        }
        match bytes.next() {
            Some(first @ b'0'..=b'7') => {
                let mut value = u32::from(first - b'0');
                for _ in 0..2 {
                    let Some(next) = bytes.next_if(|b| (b'0'..=b'7').contains(b)) else { break };
                    value = value * 8 + u32::from(next - b'0');
                }
                name.push(value as u8);
            }
            Some(b'a') => name.push(7),
            Some(b'b') => name.push(8),
            Some(b't') => name.push(b'\t'),
            Some(b'n') => name.push(b'\n'),
            Some(b'v') => name.push(11),
            Some(b'f') => name.push(12),
            Some(b'r') => name.push(b'\r'),
            Some(other) => name.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&name).into_owned()
}

/// The two names of a `diff --git` line, without their `a/` and `b/`. None when git was told to write no prefixes:
/// the lines after it name the file then.
fn header_names(names: &str) -> Option<(String, String)> {
    let (old, new) = if names.ends_with('"') {
        // Inside quotes a quote is always escaped, so this is where the second name begins.
        let at = names.rfind(" \"b/")?;
        (&names[..at], &names[at + 1..])
    } else if names.starts_with('"') {
        let at = names.rfind("\" b/")?;
        (&names[..=at], &names[at + 2..])
    } else {
        // The same name twice, unless it was renamed: a folder called "x b" is no second name.
        let half = names.len().saturating_sub(1) / 2;
        match (names.get(..half), names.get(half..)) {
            (Some(old), Some(new))
                if new.strip_prefix(" b/").is_some_and(|new| Some(new) == old.strip_prefix("a/")) => (old, &new[1..]),
            _ => {
                let at = names.rfind(" b/")?;
                (&names[..at], &names[at + 1..])
            }
        }
    };
    Some((written_name(old).strip_prefix("a/")?.to_owned(), written_name(new).strip_prefix("b/")?.to_owned()))
}

pub fn parse(text: &str) -> Vec<File> {
    let mut files = Vec::new();
    let mut file: Option<File> = None;
    let mut left = (0usize, 0usize);
    let mut numbers = (0, 0);
    for line in text.split('\n') {
        if (left.0 > 0 || left.1 > 0)
            && let Some(h) = file.as_mut().and_then(|f| f.hunks.last_mut())
        {
            let kind = line.chars().next().unwrap_or('\0');
            if (kind == '+' && left.1 > 0)
                || (kind == '-' && left.0 > 0)
                || (kind == ' ' && left.0 > 0 && left.1 > 0)
            {
                h.rows.push(Row {
                    kind,
                    old: (kind != '+').then_some(numbers.0),
                    new: (kind != '-').then_some(numbers.1),
                    text: line[1..].into(),
                });
                if kind != '+' {
                    numbers.0 += 1;
                    left.0 -= 1;
                }
                if kind != '-' {
                    numbers.1 += 1;
                    left.1 -= 1;
                }
                continue;
            }
        }
        // Every one ends the file before it, however its own names are written.
        if let Some(names) = line.strip_prefix("diff --git ") {
            if let Some(f) = file.take() {
                files.push(f)
            }
            if let Some((old, new)) = header_names(names) {
                file = Some(File {
                    path: new.clone(),
                    status: if old == new { "MODIFIED" } else { "RENAMED" }.into(),
                    hunks: vec![],
                });
            }
            left = (0, 0);
            continue;
        }
        if let Some(old) = line.strip_prefix("--- ") {
            // git ends a name with a space in it with a tab, for patch programs.
            let old = written_name(old.strip_suffix('\t').unwrap_or(old));
            if file.as_ref().is_some_and(|f| !f.hunks.is_empty())
                && let Some(f) = file.take()
            {
                files.push(f)
            }
            let f = file.get_or_insert_with(File::default);
            if old == "/dev/null" {
                f.status = "ADDED".into()
            } else if f.path.is_empty() {
                f.path = old.strip_prefix("a/").unwrap_or(&old).into();
                f.status = "MODIFIED".into()
            }
            continue;
        }
        let Some(f) = file.as_mut() else { continue };
        if let Some(new) = line.strip_prefix("+++ ") {
            let new = written_name(new.strip_suffix('\t').unwrap_or(new));
            if new == "/dev/null" {
                f.status = "DELETED".into()
            } else {
                let next = new.strip_prefix("b/").unwrap_or(&new);
                if f.status == "MODIFIED" && !f.path.is_empty() && f.path != next {
                    f.status = "RENAMED".into();
                }
                f.path = next.into();
            }
        }
        if line.starts_with("new file mode ") {
            f.status = "ADDED".into()
        }
        if line.starts_with("deleted file mode ") {
            f.status = "DELETED".into()
        }
        if let Some(p) = line.strip_prefix("rename to ") {
            f.path = written_name(p);
            f.status = "RENAMED".into()
        }
        if let Some(c) =
            crate::static_regex!(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$")
                .captures(line)
        {
            let n = |i| {
                c.get(i)
                    .and_then(|m| m.as_str().parse::<usize>().ok())
                    .unwrap_or(1)
            };
            numbers = (n(1), n(3));
            left = (n(2), n(4));
            if f.hunks.is_empty() && numbers.0 == 0 && left.0 == 0 && left.1 > 0 {
                f.status = "ADDED".into()
            }
            f.hunks.push(Hunk {
                old: numbers.0,
                new: numbers.1,
                heading: c.get(5).map_or("", |m| m.as_str().trim()).into(),
                rows: vec![],
            });
        }
    }
    if let Some(f) = file {
        files.push(f)
    }
    files
}
/// Why a git command gave no answer: there was nothing to start, or what it said.
enum GitFailed {
    Missing(String),
    Said(String),
}
impl From<String> for GitFailed {
    fn from(why: String) -> Self { Self::Said(why) }
}
impl From<&str> for GitFailed {
    fn from(why: &str) -> Self { Self::Said(why.to_owned()) }
}
pub fn git(folder: &Path, args: &[&str]) -> Result<String, String> {
    git_run(folder, args).map_err(|failed| match failed { GitFailed::Missing(why) | GitFailed::Said(why) => why })
}
fn git_run(folder: &Path, args: &[&str]) -> Result<String, GitFailed> {
    use std::{
        io::Read,
        process::Stdio,
        time::{Duration, Instant},
    };
    let (lock_key, lock_value) = crate::git_quiet::NO_OPTIONAL_LOCKS;
    let mut child = Command::new("git")
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .env(lock_key, lock_value)
        .current_dir(crate::child_paths::ordinary(folder).map_err(|e| e.to_string())?)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { GitFailed::Missing(e.to_string()) } else { GitFailed::Said(e.to_string()) })?;
    let stdout = child.stdout.take().ok_or("No git output")?;
    let stderr = child.stderr.take().ok_or("No git error output")?;
    let out = std::thread::spawn(move || {
        let mut b = Vec::new();
        stdout
            .take(256 * 1024 * 1024)
            .read_to_end(&mut b)
            .map(|_| b)
    });
    let err = std::thread::spawn(move || {
        let mut b = Vec::new();
        stderr.take(1024 * 1024).read_to_end(&mut b).map(|_| b)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Git took longer than 30 s and was stopped.".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let output = out
        .join()
        .map_err(|_| "Git output worker failed")?
        .map_err(|e| e.to_string())?;
    let error = err
        .join()
        .map_err(|_| "Git error worker failed")?
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(String::from_utf8_lossy(&output).into_owned())
    } else {
        // Electron's `printed()` keeps stdout when git exits non-zero (diff/show with changes).
        let out = String::from_utf8_lossy(&output).into_owned();
        if !out.is_empty() {
            Ok(out)
        } else {
            Err(GitFailed::Said(String::from_utf8_lossy(&error).into_owned()))
        }
    }
}

/// Whether the folder is a repository's top, for the Changes button (folder-commit.ts:135 `repository`). Nothing when
/// git cannot say, such as when it is too slow: the button stays then.
pub fn repository(folder: &Path) -> Option<bool> {
    repository_with(folder, &|args| git_run(folder, args))
}
fn repository_with(folder: &Path, git: &dyn Fn(&[&str]) -> Result<String, GitFailed>) -> Option<bool> {
    let asked = git(&["rev-parse", "--is-inside-work-tree"]).and_then(|inside| {
        if inside.trim() != "true" {
            return Ok(false);
        }
        let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
        git(&["rev-parse", "--show-toplevel"]).and_then(|top|{
            if top.trim().is_empty(){return Ok(false);}
            #[cfg(windows)]
            {
                let top=Path::new(top.trim()).canonicalize().map_err(|e|e.to_string())?;
                let folder=folder.canonicalize().map_err(|e|e.to_string())?;
                Ok(top==folder)
            }
            #[cfg(not(windows))]
            {
                let plain=|path:&str|path.trim_end_matches('/').to_lowercase();
                Ok(plain(top.trim())==plain(&folder.to_string_lossy()))
            }
        })
    });
    match asked {
        Ok(top) => Some(top),
        // Git's own answer, or no git on the computer at all: either way there is no repository here.
        Err(GitFailed::Missing(_)) => Some(false),
        Err(GitFailed::Said(why)) => why.to_lowercase().contains("not a git repository").then_some(false),
    }
}
/// A name written the way git writes it with `core.quotePath=false`: one with a quote, a backslash or a control
/// character stands in quotes, with those bytes escaped, so that `parse` reads it back whole.
fn git_written(prefix: &str, path: &str) -> String {
    if !path.bytes().any(|b| b == b'"' || b == b'\\' || b < 0x20 || b == 0x7f) {
        return format!("{prefix}{path}");
    }
    let mut out = String::from("\"");
    out.push_str(prefix);
    for c in path.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\{:03o}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
pub fn new_file(path: &str, bytes: &[u8]) -> String {
    let (old, new) = (git_written("a/", path), git_written("b/", path));
    let head = format!("diff --git {old} {new}\nnew file mode 100644\n");
    if bytes.is_empty() {
        return head;
    }
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return format!("{head}Binary files /dev/null and {new} differ\n");
    }
    let text = String::from_utf8_lossy(bytes);
    let ends_with_newline = text.ends_with('\n');
    let lines: Vec<_> = text
        .strip_suffix('\n')
        .unwrap_or(&text)
        .split('\n')
        .collect();
    let range = if lines.len() == 1 {
        "+1".to_owned()
    } else {
        format!("+1,{}", lines.len())
    };
    let tail = if ends_with_newline {
        ""
    } else {
        "\\ No newline at end of file\n"
    };
    format!(
        "{head}--- /dev/null\n+++ {new}\n@@ -0,0 {range} @@\n{}\n{tail}",
        lines
            .iter()
            .map(|l| format!("+{l}"))
            .collect::<Vec<_>>()
            .join("\n")
    )
}
/// A folder node in the Changes panel's file tree (`ChangesPanel.tsx::treeOf`).
/// Insertion order of subfolders is preserved, and folders are rendered before files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeFolder {
    pub name: String,
    pub folders: Vec<(String, TreeFolder)>,
    pub files: Vec<usize>,
}
impl TreeFolder {
    pub fn folder(&self, name: &str) -> Option<&TreeFolder> {
        self.folders.iter().find(|(n, _)| n == name).map(|(_, f)| f)
    }
    fn folder_mut(&mut self, name: &str) -> &mut TreeFolder {
        if let Some(pos) = self.folders.iter().position(|(n, _)| n == name) {
            return &mut self.folders[pos].1;
        }
        self.folders.push((
            name.to_owned(),
            TreeFolder {
                name: name.to_owned(),
                folders: Vec::new(),
                files: Vec::new(),
            },
        ));
        &mut self.folders.last_mut().unwrap().1
    }
}
/// Groups changed files by folder, each folder's own files under it (`ChangesPanel.tsx::treeOf`).
pub fn tree_of(files: &[File]) -> TreeFolder {
    let mut root = TreeFolder::default();
    for (index, file) in files.iter().enumerate() {
        let parts: Vec<&str> = file.path.split('/').collect();
        let mut at = &mut root;
        for part in &parts[..parts.len().saturating_sub(1)] {
            at = at.folder_mut(part);
        }
        at.files.push(index);
    }
    root
}
#[derive(Clone, Debug, Default)]
pub struct Folder {
    pub base: String,
    pub branch: String,
    pub showing: String,
    pub raw: String,
    pub files: Vec<File>,
    pub truncated: bool,
    pub commits: Vec<(String, String)>,
    pub commit_details: std::collections::HashMap<String, CommitDetail>,
}
#[derive(Clone, Debug)]
pub struct CommitDetail {
    pub short: String,
    pub author: String,
    pub at: String,
}
/// The empty tree, in a repository with no commit yet: what is there has nothing else to be compared with.
pub fn nothing_yet(folder: &Path) -> Option<&'static str> {
    if git(folder, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok() {
        return None;
    }
    ["4b825dc642cb6eb9a060e54bf8d69288fbee4904", "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"]
        .into_iter().find(|tree| git(folder, &["cat-file", "-t", tree]).is_ok())
}
pub fn read(folder: &Path, sha: Option<&str>) -> Result<Folder, String> {
    read_inner(folder,sha,false)
}

/// Browser-only variant: keep the window's established handling of local
/// symlinks, but never send a file from across the project boundary.
pub fn read_for_browser(folder: &Path, sha: Option<&str>) -> Result<Folder,String> {
    let folder=folder.canonicalize().map_err(|_|"The folder could not be read.")?;
    read_inner(&folder,sha,true)
}
fn read_inner(folder: &Path, sha: Option<&str>, browser:bool) -> Result<Folder, String> {
    if repository(folder) != Some(true) {
        return Err("This folder is not a git repository, so there are no changes to show.".into());
    }
    let asked = |a: &[&str]| {
        let mut args = a.to_vec();
        if let Some(at) = args.iter().position(|arg| matches!(*arg, "diff" | "show")) {
            // Named as `parse` reads them, whatever the person set `diff.noprefix` or `diff.mnemonicPrefix` to.
            args.splice(at + 1..at + 1, ["--src-prefix=a/", "--dst-prefix=b/"]);
            // A textconv driver is a program the folder's own settings name. Neither the browser nor the window asks
            // to start one.
            args.insert(at + 1, "--no-textconv");
        }
        git(folder, &args)
    };
    let run = |a: &[&str]| asked(a).unwrap_or_default();
    let branch = run(&["symbolic-ref", "--short", "-q", "HEAD"])
        .trim()
        .to_owned();
    let branch = if branch.is_empty() {
        "HEAD".into()
    } else {
        branch
    };
    let remote = run(&["remote", "get-url", "origin"]);
    let head = run(&["symbolic-ref", "--short", "-q", "refs/remotes/origin/HEAD"]);
    let head = head.trim().trim_start_matches("origin/");
    let known = if remote.trim().is_empty() {
        run(&["branch", "--format=%(refname:short)"])
    } else {
        run(&["branch", "-r", "--format=%(refname:short)"])
    };
    let default = if !head.is_empty() {
        head
    } else if known.lines().any(|l| l == "main" || l == "origin/main") {
        "main"
    } else if known.lines().any(|l| l == "master" || l == "origin/master") {
        "master"
    } else {
        "main"
    };
    let mut base = "HEAD".to_owned();
    let mut since = "HEAD".to_owned();
    if branch != default {
        for r in [
            format!("refs/remotes/origin/{default}"),
            format!("refs/heads/{default}"),
        ] {
            let found = run(&["merge-base", "HEAD", &r]);
            if matches!(found.trim().len(), 40 | 64) {
                base = default.into();
                since = found.trim().into();
                break;
            }
        }
    }
    let mut commit_details = std::collections::HashMap::new();
    let commits = if since == "HEAD" {
        vec![]
    } else {
        run(&[
            "log",
            "--max-count=100",
            "--format=%H%x1f%h%x1f%s%x1f%an%x1f%cI",
            &format!("{since}..HEAD"),
        ])
        .lines()
        .filter_map(|l| {
            let p: Vec<_> = l.split('\u{1f}').collect();
            if p.len() != 5 || !matches!(p[0].len(), 40..=64) || !p[0].bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            commit_details.insert(p[0].into(), CommitDetail {
                short: p[1].to_owned(),
                author: p[3].chars().take(100).collect(),
                at: p[4].to_owned(),
            });
            Some((p[0].into(), p[2].chars().take(200).collect()))
        })
        .collect::<Vec<_>>()
    };
    let one = sha.filter(|s| commits.iter().any(|c| c.0 == *s));
    let changed_since = if since == "HEAD" { nothing_yet(folder).unwrap_or("HEAD") } else { &since };
    let mut text = if let Some(s) = one {
        asked(&[
            "-c",
            "core.quotePath=false",
            "show",
            "--format=",
            "--no-color",
            "--no-ext-diff",
            "-M",
            s,
            "--",
            ".",
            ":(exclude).locust",
        ])
    } else {
        asked(&[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "-M",
            changed_since,
            "--",
            ".",
            ":(exclude).locust",
        ])
    }
    // Nothing read is not nothing changed.
    .map_err(|why| format!("The changes in this folder could not be read. {}", why.trim().chars().take(300).collect::<String>()))?;
    let mut truncated = false;
    if one.is_none() {
        let listed = run(&[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
            ":(exclude).locust",
        ]);
        let paths: Vec<_> = listed.split('\0').filter(|p| !p.is_empty()).collect();
        truncated = paths.len() > 200;
        for p in paths.iter().take(200) {
            if text.len() >= 3 * 1024 * 1024 {
                truncated = true;
                break;
            }
            let full = folder.join(p);
            if browser {
                // Pathnames from git are not browser authority either.
                // A checked descriptor, not stat/readFile across a link.
                if let Ok(file)=crate::file_authority::checked_read(&full.to_string_lossy(),&[folder.to_owned()],|_|false) {
                    if file.len>512*1024 {text.push_str(&new_file(p,b""));}
                    else if let Ok(bytes)=file.bytes(512*1024){text.push_str(&new_file(p,&bytes));}
                }
                continue;
            }
            // Follow symlinks to files like Electron's stat/readFile; skip directories.
            if let Ok(info) = std::fs::metadata(&full) {
                if !info.is_file() {
                    continue;
                }
                if info.len() > 512 * 1024 {
                    text.push_str(&new_file(p, b""));
                } else if let Ok(bytes) = std::fs::read(&full) {
                    text.push_str(&new_file(p, &bytes));
                }
            }
        }
    }
    if text.len() > 3 * 1024 * 1024 {
        let mut at = 3 * 1024 * 1024;
        while !text.is_char_boundary(at) {
            at -= 1
        }
        let cut = text[..at]
            .rfind("\ndiff --git ")
            .map(|i| i + 1)
            .unwrap_or(at);
        text.truncate(cut);
        truncated = true;
    }
    let showing = one.unwrap_or("all").to_owned();
    let files = parse(&text);
    Ok(Folder {
        base,
        branch,
        showing,
        raw: text,
        files,
        truncated,
        commits,
        commit_details,
    })
}
fn hunk_word(count: usize) -> String {
    format!("{count} hunk{}", if count == 1 { "" } else { "s" })
}
pub fn completeness(f: &File, shown: usize, truncated: bool) -> String {
    let shown = shown.min(f.hunks.len());
    let rest = f.hunks.len() - shown;
    if rest > 0 {
        let n = f.hunks[shown..]
            .iter()
            .flat_map(|h| &h.rows)
            .filter(|r| r.kind != ' ')
            .count();
        format!(
            "Expand full file · {} more, {n} line{}",
            hunk_word(rest),
            if n == 1 { "" } else { "s" }
        )
    } else if truncated {
        format!(
            "The runtime reported more than fits here · {} rendered · the rest was not recorded inline",
            hunk_word(shown)
        )
    } else if shown == 1 {
        "The whole change is shown".into()
    } else {
        format!("All {shown} sections shown")
    }
}
/// Empty-diff copy matches Electron: clean branch vs a commit Locust cannot show.
pub fn empty_diff_words(commits: usize) -> &'static str {
    if commits == 0 {
        "Nothing has changed here since the branch left its base."
    } else {
        "This commit changes no files Locust can show."
    }
}
/// A new file that reads better as itself than as its additions (DocPreview.tsx, 0.363 / 0.425).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewDocument {
    Markdown,
    Table,
    Page,
}

/// DocPreview.tsx `isNewDocument`: an ADDED Markdown file, table (csv, tsv) or web page (html, htm); never a changed
/// one, and never code.
pub fn new_document(file: &File) -> Option<NewDocument> {
    // A new file is one hunk; more mean a later edit could not be placed in it, and its lines are not the document's.
    if file.status != "ADDED" || file.hunks.len() > 1 {
        return None;
    }
    if crate::text_files::viewer_mode(&file.path) == crate::text_files::ViewerMode::Markdown {
        return Some(NewDocument::Markdown);
    }
    match crate::text_files::extension_of(&file.path).as_str() {
        "csv" | "tsv" => Some(NewDocument::Table),
        "html" | "htm" => Some(NewDocument::Page),
        _ => None,
    }
}

/// DocPreview.tsx `documentTextOf`: every added line, in order.
pub fn document_text_of(file: &File) -> String {
    file.hunks.iter().flat_map(|h| h.rows.iter().filter(|r| r.kind == '+').map(|r| r.text.as_str())).collect::<Vec<_>>().join("\n")
}

pub fn line_counts(added: usize, removed: usize) -> String {
    let mut parts = vec![];
    if added > 0 {
        parts.push(format!("+{added}"))
    }
    if removed > 0 {
        parts.push(format!("−{removed}"))
    }
    parts.join(" ")
}
pub fn kept_context(rows: &[Row]) -> Vec<bool> {
    rows.iter()
        .enumerate()
        .map(|(k, r)| {
            r.kind != ' '
                || rows
                    .iter()
                    .enumerate()
                    .any(|(q, t)| t.kind != ' ' && q.abs_diff(k) <= 3)
        })
        .collect()
}
/// A piece of a changed line, marked when it is what changed (diff.ts `WordSpan`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub changed: bool,
}
/// diff.ts `wordDiff`: only what changed between a removed line and the added line that replaced it is marked; the
/// common prefix and suffix stay plain. Read by character, so a mark never splits one.
pub fn word_diff(old: &str, new: &str) -> (Vec<Span>, Vec<Span>) {
    let (o, n): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let limit = o.len().min(n.len());
    let mut prefix = 0;
    while prefix < limit && o[prefix] == n[prefix] {
        prefix += 1
    }
    let mut suffix = 0;
    while suffix < limit - prefix && o[o.len() - 1 - suffix] == n[n.len() - 1 - suffix] {
        suffix += 1
    }
    let spans = |t: &[char]| {
        let mut out: Vec<Span> = [(&t[..prefix], false), (&t[prefix..t.len() - suffix], true), (&t[t.len() - suffix..], false)]
            .into_iter()
            .filter(|(part, _)| !part.is_empty())
            .map(|(part, changed)| Span { text: part.iter().collect(), changed })
            .collect();
        if out.is_empty() {
            out.push(Span { text: String::new(), changed: false })
        }
        out
    };
    (spans(&o), spans(&n))
}
/// diff.ts `pairedSpans`: a run of removed lines and the added lines after it pair by position, each pair marked by
/// `word_diff`; a line left unpaired is a whole-line change and has none. One entry per row.
pub fn paired_spans(rows: &[Row]) -> Vec<Option<Vec<Span>>> {
    let mut out = vec![None; rows.len()];
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind != '-' {
            i += 1;
            continue;
        }
        let dels = i;
        while i < rows.len() && rows[i].kind == '-' {
            i += 1
        }
        let adds = i;
        while i < rows.len() && rows[i].kind == '+' {
            i += 1
        }
        for k in 0..(adds - dels).min(i - adds) {
            let (old, new) = word_diff(&rows[dels + k].text, &rows[adds + k].text);
            out[dels + k] = Some(old);
            out[adds + k] = Some(new);
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    pub struct Temp(pub std::path::PathBuf);
    impl Temp {
        pub fn new() -> Self {
            let p = std::env::temp_dir().join(format!("locust-p7-{}-{}", std::process::id(), {
                static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            }));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn counts_only_say_what_changed() {
        assert_eq!(line_counts(299, 0), "+299");
        assert_eq!(line_counts(0, 12), "−12");
        assert_eq!(line_counts(5, 3), "+5 −3");
        assert_eq!(line_counts(0, 0), "");
    }
    #[test]
    fn context_folds_exactly_and_never_hides_changes() {
        let mut rows = vec![
            Row {
                kind: ' ',
                ..Row::default()
            };
            14
        ];
        rows[7].kind = '-';
        rows[8].kind = '+';
        let keep = kept_context(&rows);
        assert_eq!(keep[..4], [false; 4]);
        assert!(keep[4..12].iter().all(|b| *b));
        assert_eq!(keep[12..], [false; 2]);
    }
    #[test]
    fn a_diff_is_not_read_out_of_a_files_content() {
        let content = b"--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-old\n+new\n";
        let f = parse(&new_file("run.sh", content));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].path, "run.sh");
        assert_eq!(f[0].counts(), (5, 0));
        assert_eq!(f[0].status, "ADDED");
    }
    #[test]
    fn header_like_rows_and_next_file() {
        let f = parse(
            "--- a/query.sql\n+++ b/query.sql\n@@ -1,2 +1,2 @@\n--- old comment\n+++ new line\n SELECT 1;\n--- a/two.txt\n+++ b/two.txt\n@@ -1 +1 @@\n-a\n+b\n",
        );
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].counts(), (1, 1));
        assert_eq!(f[0].hunks[0].rows[0].text, "-- old comment");
        assert_eq!(f[1].path, "two.txt");
    }
    #[test]
    fn added_cursor_file_counts_numbers_ranges_and_copy() {
        let f =
            parse("--- /tmp/a.rs\n+++ /tmp/a.rs\n@@ -0,0 +1,2 @@ symbol\n+one\n+two\n").remove(0);
        assert_eq!(f.status, "ADDED");
        assert_eq!(f.hunks[0].rows[1].new, Some(2));
        assert_eq!(f.hunks[0].range(), "@@ -0,0 +1,2 @@");
        assert_eq!(f.after().as_deref(), Some("one\ntwo"));
        assert_eq!(f.counts(), (2, 0));
    }
    #[test]
    fn copies_after_code_with_parts_apart_and_no_deleted_code() {
        let f = parse(
            "--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n@@ -12 +12 @@\n-later\n+next\n",
        )
        .remove(0);
        assert_eq!(f.after().as_deref(), Some("keep\nnew\n\nnext"));
        let d = parse("--- a/a\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n");
        assert!(d[0].after().is_none());
    }
    #[test]
    fn ranges_derive_from_rows_and_completeness_never_silent() {
        let mut f = parse("--- a/a\n+++ b/a\n@@ -10,99 +20,99 @@\n-old\n+new\n").remove(0);
        assert_eq!(f.hunks[0].range(), "@@ -10 +20 @@");
        assert_eq!(completeness(&f, 1, false), "The whole change is shown");
        f.hunks.push(f.hunks[0].clone());
        assert_eq!(
            completeness(&f, 1, false),
            "Expand full file · 1 hunk more, 2 lines"
        );
        for n in 0..5 {
            for cut in [false, true] {
                assert!(!completeness(&f, n, cut).is_empty())
            }
        }
        assert_eq!(
            completeness(&f, 2, true),
            "The runtime reported more than fits here · 2 hunks rendered · the rest was not recorded inline"
        );
        assert_eq!(
            completeness(&f, 1, true),
            "Expand full file · 1 hunk more, 2 lines"
        );
    }
    #[test]
    fn empty_diff_words_split_clean_and_unshowable_commit() {
        assert_eq!(
            empty_diff_words(0),
            "Nothing has changed here since the branch left its base."
        );
        assert_eq!(
            empty_diff_words(1),
            "This commit changes no files Locust can show."
        );
    }
    #[test]
    fn binary_empty_rename_mode_and_unicode_paths_stay_listed() {
        let text = format!(
            "{}{}diff --git a/café b/café\nold mode 100644\nnew mode 100755\ndiff --git a/old b/new\nrename from old\nrename to new\n",
            new_file("empty", b""),
            new_file("picture", b"\0image")
        );
        let f = parse(&text);
        assert_eq!(f.len(), 4);
        assert_eq!(f[0].status, "ADDED");
        assert_eq!(f[2].path, "café");
        assert_eq!(f[3].status, "RENAMED");
    }
    fn init(p: &Path, branch: &str) {
        git(p, &["init", "-q", "-b", branch]).unwrap();
        git(
            p,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-qm",
                "base",
            ],
        )
        .unwrap();
    }
    // case: says no for a plain folder and yes for a repository
    // case: says no for a folder inside a repository that is not its top, as the panel itself does
    #[test]
    fn a_folder_without_git_offers_no_changes() {
        let t = Temp::new();
        assert_eq!(repository(&t.0), Some(false));
        init(&t.0, "main");
        assert_eq!(repository(&t.0), Some(true));
        fs::create_dir(t.0.join("src")).unwrap();
        assert_eq!(repository(&t.0.join("src")), Some(false));
    }
    // case: says no on a computer with no git at all
    // case: cannot say when git fails another way, so the button stays
    #[test]
    fn no_git_is_a_plain_no_and_any_other_failure_says_nothing() {
        let folder = Path::new("/work/shop");
        assert_eq!(repository_with(folder, &|_| Err(GitFailed::Missing("No such file or directory (os error 2)".into()))), Some(false));
        assert_eq!(repository_with(folder, &|_| Err("Git took longer than 30 s and was stopped.".into())), None);
        // The second question failing is no answer either.
        assert_eq!(repository_with(folder, &|args| if args.contains(&"--show-toplevel") { Err("killed".into()) } else { Ok("true\n".into()) }), None);
    }
    #[test]
    fn reads_master_merge_base_commits_untracked_unicode_and_excludes_locust() {
        let t = Temp::new();
        init(&t.0, "master");
        git(&t.0, &["checkout", "-qb", "feature"]).unwrap();
        fs::write(t.0.join("café.txt"), "one\n").unwrap();
        git(&t.0, &["add", "."]).unwrap();
        git(
            &t.0,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qm",
                "first",
            ],
        )
        .unwrap();
        fs::write(t.0.join("new.rs"), "let x = 1;\n").unwrap();
        fs::create_dir(t.0.join(".locust")).unwrap();
        fs::write(t.0.join(".locust/private"), "secret").unwrap();
        let all = read(&t.0, None).unwrap();
        assert_eq!(all.base, "master");
        assert_eq!(all.commits.len(), 1);
        assert_eq!(all.files.len(), 2);
        assert!(all.files.iter().any(|f| f.path == "café.txt"));
        let one = read(&t.0, Some(&all.commits[0].0)).unwrap();
        assert_eq!(one.files.len(), 1);
        assert_eq!(read(&t.0, Some("deadbeef")).unwrap().files.len(), 2);
    }
    #[test]
    fn large_new_files_listed_and_new_file_limit_disclosed() {
        let t = Temp::new();
        init(&t.0, "main");
        fs::write(t.0.join("large"), vec![1; 512 * 1024 + 1]).unwrap();
        for i in 0..201 {
            fs::write(t.0.join(format!("z{i:03}")), "x").unwrap()
        }
        let d = read(&t.0, None).unwrap();
        assert!(d.truncated);
        assert_eq!(d.files.len(), 200);
        assert!(d.files[0].hunks.is_empty());
    }
    #[test]
    fn untracked_symlink_to_file_is_listed() {
        let t = Temp::new();
        init(&t.0, "main");
        fs::write(t.0.join("real.rs"), "let x = 1;\n").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("real.rs", t.0.join("alias.rs")).unwrap();
            let d = read(&t.0, None).unwrap();
            assert!(
                d.files.iter().any(|f| f.path == "alias.rs"),
                "symlink-to-file untracked entries stay listed like Electron"
            );
        }
    }
    #[test]
    fn git_keeps_stdout_when_diff_exits_nonzero() {
        let t = Temp::new();
        init(&t.0, "main");
        fs::write(t.0.join("a.txt"), "one\n").unwrap();
        git(&t.0, &["add", "a.txt"]).unwrap();
        git(
            &t.0,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qm",
                "add a",
            ],
        )
        .unwrap();
        fs::write(t.0.join("a.txt"), "two\n").unwrap();
        // `git diff --exit-code` exits 1 when there are changes but still prints the patch.
        let out = git(
            &t.0,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "--exit-code",
                "--no-color",
                "--no-ext-diff",
                "HEAD",
                "--",
                ".",
            ],
        )
        .unwrap();
        assert!(
            out.contains("a.txt"),
            "stdout must survive a non-zero git exit: {out:?}"
        );
    }

    // ---- Electron main/the-folders-changes-are-read.test.ts --------------------------------------------------------

    // case: adds every line, says when the last has no newline, and calls a binary file binary
    #[test]
    fn adds_every_line_says_when_the_last_has_no_newline_and_calls_a_binary_file_binary() {
        assert_eq!(
            new_file("notes.md", b"# Notes\nsecond\n"),
            "diff --git a/notes.md b/notes.md\nnew file mode 100644\n--- /dev/null\n+++ b/notes.md\n@@ -0,0 +1,2 @@\n+# Notes\n+second\n"
        );
        assert_eq!(
            new_file("a.txt", b"one"),
            "diff --git a/a.txt b/a.txt\nnew file mode 100644\n--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1 @@\n+one\n\\ No newline at end of file\n"
        );
        assert_eq!(
            new_file("empty.txt", b""),
            "diff --git a/empty.txt b/empty.txt\nnew file mode 100644\n"
        );
        assert_eq!(
            new_file("logo.png", &[0x89, 0x50, 0x4e, 0x47, 0, 1]),
            "diff --git a/logo.png b/logo.png\nnew file mode 100644\nBinary files /dev/null and b/logo.png differ\n"
        );
    }

    fn cart_repo(default_branch: &str) -> Temp {
        let t = Temp::new();
        git(&t.0, &["init", "-q", "-b", default_branch]).unwrap();
        git(&t.0, &["config", "user.email", "you@example.test"]).unwrap();
        git(&t.0, &["config", "user.name", "You"]).unwrap();
        git(&t.0, &["config", "commit.gpgsign", "false"]).unwrap();
        git(&t.0, &["config", "core.autocrlf", "false"]).unwrap();
        fs::write(t.0.join("cart.py"), "def total(items):\n    return 0\n").unwrap();
        git(&t.0, &["add", "."]).unwrap();
        git(&t.0, &["commit", "-q", "-m", "first"]).unwrap();
        t
    }

    // case: on a branch: its commits and what is not committed yet, against main, new files whole
    #[test]
    fn on_a_branch_its_commits_and_what_is_not_committed_yet_against_main_new_files_whole() {
        let t = cart_repo("main");
        git(&t.0, &["checkout", "-q", "-b", "fix-totals"]).unwrap();
        fs::write(t.0.join("cart.py"), "def total(items):\n    return sum(items)\n").unwrap();
        git(&t.0, &["commit", "-q", "-am", "Sum the items"]).unwrap();
        fs::write(t.0.join("cart.py"), "def total(items):\n    return sum(items)\n\n# done\n").unwrap();
        fs::write(t.0.join("notes.md"), "# Notes\n").unwrap();
        let got = read(&t.0, None).unwrap();
        assert_eq!((got.base.as_str(), got.branch.as_str(), got.showing.as_str()), ("main", "fix-totals", "all"));
        let subjects: Vec<&str> = got.commits.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(subjects, vec!["Sum the items"]);
        assert!(got.raw.contains("+    return sum(items)"));
        assert!(got.raw.contains("+# done"));
        assert!(got.raw.contains("+# Notes"));
        let one = read(&t.0, Some(&got.commits[0].0)).unwrap();
        assert_eq!(one.showing, got.commits[0].0);
        assert!(one.raw.contains("+    return sum(items)") && !one.raw.contains("# done") && !one.raw.contains("# Notes"));
    }

    // case: on main: what is not committed yet, and nothing when nothing has changed
    #[test]
    fn on_main_what_is_not_committed_yet_and_nothing_when_nothing_has_changed() {
        let t = cart_repo("main");
        let clean = read(&t.0, None).unwrap();
        assert!(clean.files.is_empty());
        fs::write(t.0.join("cart.py"), "def total(items):\n    return 1\n").unwrap();
        let got = read(&t.0, None).unwrap();
        assert_eq!(got.base, "HEAD");
        assert!(got.commits.is_empty());
        assert!(got.raw.contains("+    return 1"));
    }

    // case: shows no commit it was not asked about, and no folder that is not a repository
    #[test]
    fn shows_no_commit_it_was_not_asked_about_and_no_folder_that_is_not_a_repository() {
        let t = cart_repo("main");
        git(&t.0, &["checkout", "-q", "-b", "other"]).unwrap();
        let unknown = "a".repeat(40);
        let got = read(&t.0, Some(&unknown)).unwrap();
        assert!(got.files.is_empty());
        let plain = Temp::new();
        assert!(read(&plain.0, None).unwrap_err().contains("not a git repository"));
    }

    // ---- Electron main/the-changes-panel-reads-every-change.test.ts ------------------------------------------------

    fn panel_repo(default_branch: &str) -> Temp {
        let t = Temp::new();
        git(&t.0, &["init", "-q", "-b", default_branch]).unwrap();
        git(&t.0, &["config", "user.name", "Locust test"]).unwrap();
        git(&t.0, &["config", "user.email", "test@locust.test"]).unwrap();
        git(&t.0, &["config", "commit.gpgsign", "false"]).unwrap();
        git(&t.0, &["config", "core.autocrlf", "false"]).unwrap();
        fs::write(t.0.join("notes.txt"), "one\ntwo\n").unwrap();
        fs::write(t.0.join("café.txt"), "bonjour\n").unwrap();
        git(&t.0, &["add", "-A"]).unwrap();
        git(&t.0, &["commit", "-q", "-m", "base"]).unwrap();
        git(&t.0, &["checkout", "-q", "-b", "feature"]).unwrap();
        t
    }

    // case: names a path with an accented letter as it is, as a change, not a rename (CH2)
    #[test]
    fn names_a_path_with_an_accented_letter_as_it_is_as_a_change_not_a_rename() {
        let t = panel_repo("main");
        fs::write(t.0.join("café.txt"), "bonjour\nsalut\n").unwrap();
        let got = read(&t.0, None).unwrap();
        assert!(got.raw.contains("diff --git a/café.txt b/café.txt"), "{}", got.raw);
        assert!(!got.raw.contains("\\303"), "{}", got.raw);
        assert_eq!(got.files[0].status, "MODIFIED");
    }

    // case: takes master as the base of a repository with no remote and no main (CH3)
    #[test]
    fn takes_master_as_the_base_of_a_repository_with_no_remote_and_no_main() {
        let t = panel_repo("master");
        fs::write(t.0.join("notes.txt"), "one\ntwo\nthree\n").unwrap();
        git(&t.0, &["commit", "-q", "-am", "a third line"]).unwrap();
        let got = read(&t.0, None).unwrap();
        assert_eq!(got.base, "master");
        let subjects: Vec<&str> = got.commits.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(subjects, vec!["a third line"]);
        assert!(got.raw.contains("+three"));
    }

    // case: lists a new file too big to show whole, and says when there are more new files than it shows (CH1)
    #[test]
    fn lists_a_new_file_too_big_to_show_whole_and_says_when_there_are_more_new_files_than_it_shows() {
        let t = panel_repo("main");
        let line = format!("{}\n", "x".repeat(100));
        let reps = (512 * 1024 + 1_000) / line.len() + 1;
        fs::write(t.0.join("big.log"), line.repeat(reps)).unwrap();
        let big = read(&t.0, None).unwrap();
        assert!(big.raw.contains("diff --git a/big.log b/big.log\nnew file mode 100644\n"));
        assert!(!big.truncated);
        for at in 0..=200 {
            fs::write(t.0.join(format!("new-{at:03}.txt")), "n\n").unwrap();
        }
        let many = read(&t.0, None).unwrap();
        assert!(many.truncated);
    }

    // case: shows all the changes for a commit no longer on the branch, and says it shows all (CH4)
    #[test]
    fn shows_all_the_changes_for_a_commit_no_longer_on_the_branch_and_says_it_shows_all() {
        let t = panel_repo("main");
        fs::write(t.0.join("notes.txt"), "one\ntwo\nthree\n").unwrap();
        git(&t.0, &["commit", "-q", "-am", "first try"]).unwrap();
        let gone = git(&t.0, &["rev-parse", "HEAD"]).unwrap().trim().to_owned();
        git(&t.0, &["commit", "-q", "--amend", "-m", "second try"]).unwrap();
        let got = read(&t.0, Some(&gone)).unwrap();
        assert_eq!(got.showing, "all");
        let subjects: Vec<&str> = got.commits.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(subjects, vec!["second try"]);
    }
    /// A file edited and then written whole again in the same turn reads as what it became, not as both.
    #[test]
    fn a_file_written_whole_again_after_an_edit_shows_only_what_it_became() {
        let edited = "diff --git a/notes.md b/notes.md\n--- a/notes.md\n+++ b/notes.md\n@@ -1 +1 @@\n-old line\n+edited line\n";
        let written = "diff --git a/notes.md b/notes.md\nnew file mode 100644\n--- /dev/null\n+++ b/notes.md\n@@ -0,0 +1 @@\n+all new\n";
        let mut file = parse(edited).remove(0);
        file.then(parse(written).remove(0));
        assert_eq!(file.hunks, parse(written)[0].hunks, "the earlier edit's lines are no longer in it");
    }
    /// A change past 3 MB is cut there, and the folder's changes say they were cut.
    #[test]
    fn a_change_past_three_megabytes_is_cut_and_says_so() {
        let t = Temp::new();
        init(&t.0, "main");
        fs::write(t.0.join("rows.csv"), "a\n").unwrap();
        git(&t.0, &["add", "rows.csv"]).unwrap();
        git(&t.0, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "rows"]).unwrap();
        fs::write(t.0.join("rows.csv"), "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde\n".repeat(64 * 1024)).unwrap();
        let d = read(&t.0, None).unwrap();
        assert!(d.raw.len() <= 3 * 1024 * 1024, "{}", d.raw.len());
        assert!(d.truncated, "a cut change says it was cut");
    }
}

#[cfg(test)]
mod new_document_tests {
    // a-new-document-reads-as-one.test.tsx: the core of it.
    use super::*;
    const NEW_GUIDE: &str = "diff --git a/brand-guide.md b/brand-guide.md\nnew file mode 100644\n--- /dev/null\n+++ b/brand-guide.md\n@@ -0,0 +1,5 @@\n+# Small Bakery Brand Guide\n+\n+## Colour Palette\n+\n+- **Crust** `#6B4226` for headlines";
    const EDITED_GUIDE: &str = "diff --git a/brand-guide.md b/brand-guide.md\n--- a/brand-guide.md\n+++ b/brand-guide.md\n@@ -1,3 +1,3 @@\n # Small Bakery Brand Guide\n-Warm and plain.\n+Warm, plain and proud.\n ## Colour Palette";
    const NEW_SCRIPT: &str = "--- /dev/null\n+++ b/build.ts\n@@ -0,0 +1,1 @@\n+export const x = 1";

    // case: previews a new page, and only a new one
    #[test]
    fn previews_a_new_page_and_only_a_new_one() {
        // a-page-opens-running.test.tsx, the card of the turn that made it.
        assert_eq!(new_document(&parse("--- /dev/null\n+++ b/site/index.html\n@@ -0,0 +1 @@\n+<h1>Corner Shop</h1>")[0]), Some(NewDocument::Page));
        assert_eq!(new_document(&parse("--- a/site/index.html\n+++ b/site/index.html\n@@ -1 +1 @@\n-<h1>Old</h1>\n+<h1>New</h1>")[0]), None);
    }
    #[test]
    fn is_known_a_new_markdown_file_and_nothing_else() {
        assert_eq!(new_document(&parse(NEW_GUIDE)[0]), Some(NewDocument::Markdown));
        assert_eq!(new_document(&parse(EDITED_GUIDE)[0]), None);
        assert_eq!(new_document(&parse(NEW_SCRIPT)[0]), None);
        // DocPreview's other two: a new table and a new page.
        assert_eq!(new_document(&parse("--- /dev/null\n+++ b/a.csv\n@@ -0,0 +1 @@\n+a,b")[0]), Some(NewDocument::Table));
        assert_eq!(new_document(&parse("--- /dev/null\n+++ b/a.html\n@@ -0,0 +1 @@\n+<p>")[0]), Some(NewDocument::Page));
    }

    #[test]
    fn is_its_written_text_every_added_line_in_order() {
        assert_eq!(
            document_text_of(&parse(NEW_GUIDE)[0]),
            "# Small Bakery Brand Guide\n\n## Colour Palette\n\n- **Crust** `#6B4226` for headlines"
        );
        // Added lines only: what stayed and what went are not written text.
        assert_eq!(document_text_of(&parse(EDITED_GUIDE)[0]), "Warm, plain and proud.");
    }
}
#[cfg(test)]
#[path = "changes_diff_tests.rs"]
mod changes_diff_tests;

#[cfg(test)]
#[path = "changes_commit_details_port_tests.rs"]
mod changes_commit_details_port_tests;
