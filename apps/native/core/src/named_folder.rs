//! A message that names its project starts there — port of `main/named-folder.ts`.

use std::path::{Path, PathBuf};

const MOST_PATHS: usize = 12;
const MOST_LEVELS: usize = 64;

pub trait NamedFolderFiles {
    fn exists(&self, path: &Path) -> bool;
    fn is_directory(&self, path: &Path) -> bool;
    fn read(&self, path: &Path) -> Result<String, String>;
}

pub struct RealFiles;

impl NamedFolderFiles for RealFiles {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
    fn is_directory(&self, path: &Path) -> bool {
        path.is_dir()
    }
    fn read(&self, path: &Path) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }
}

fn push_path(found: &mut Vec<String>, raw: &str) {
    let path =
        raw.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
    if path.len() > 3 && !found.iter().any(|p| p == path) {
        found.push(path.to_owned());
    }
}

fn bare_ok_before(text: &str, at: usize, windows: bool) -> bool {
    if at == 0 {
        return true;
    }
    let Some(prev) = text[..at].chars().next_back() else {
        return true;
    };
    if windows {
        !prev.is_ascii_alphanumeric() && prev != '_' && prev != '"' && prev != '\'' && prev != '`'
    } else {
        !matches!(
            prev,
            'a'..='z'
                | 'A'..='Z'
                | '0'..='9'
                | '_'
                | ':'
                | '.'
                | '/'
                | '~'
                | '"'
                | '\''
                | '`'
        )
    }
}

/// Absolute paths a message names (quoted first, then bare).
/// Lookbehind from the TypeScript source is done by hand — the `regex` crate has none.
pub fn paths_named_in(text: &str, windows: bool) -> Vec<String> {
    let mut found = Vec::new();
    if windows {
        let quoted = regex::Regex::new(r#"["'`]([A-Za-z]:[\\/][^"'`\r\n]*)["'`]"#).expect("re");
        for m in quoted.captures_iter(text) {
            push_path(&mut found, m.get(1).map(|m| m.as_str()).unwrap_or(""));
            if found.len() == MOST_PATHS {
                return found;
            }
        }
        let bare = regex::Regex::new(r#"([A-Za-z]:[\\/][^\s"'`<>|*?]*)"#).expect("re");
        for m in bare.find_iter(text) {
            if !bare_ok_before(text, m.start(), true) {
                continue;
            }
            push_path(&mut found, m.as_str());
            if found.len() == MOST_PATHS {
                return found;
            }
        }
    } else {
        let quoted = regex::Regex::new(r#"["'`](/[^"'`\r\n]+)["'`]"#).expect("re");
        for m in quoted.captures_iter(text) {
            push_path(&mut found, m.get(1).map(|m| m.as_str()).unwrap_or(""));
            if found.len() == MOST_PATHS {
                return found;
            }
        }
        let bare = regex::Regex::new(r#"(/[^\s"'`<>|*?]+)"#).expect("re");
        for m in bare.find_iter(text) {
            if !bare_ok_before(text, m.start(), false) {
                continue;
            }
            push_path(&mut found, m.as_str());
            if found.len() == MOST_PATHS {
                return found;
            }
        }
    }
    found
}

pub fn checkout_of(path: &Path, files: &dyn NamedFolderFiles) -> Option<PathBuf> {
    if !files.exists(path) {
        return None;
    }
    let mut folder = if files.is_directory(path) {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    for _ in 0..MOST_LEVELS {
        if files.exists(&folder.join(".git")) {
            return Some(folder);
        }
        let up = folder.parent()?.to_path_buf();
        if up == folder {
            return None;
        }
        folder = up;
    }
    None
}

pub fn repository_of(checkout: &Path, files: &dyn NamedFolderFiles) -> Option<PathBuf> {
    let dot_git = checkout.join(".git");
    if files.is_directory(&dot_git) {
        return Some(dot_git);
    }
    let text = files.read(&dot_git).ok()?;
    let named = text.lines().find_map(|line| {
        line.strip_prefix("gitdir:")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })?;
    let git_dir = checkout.join(named);
    let as_str = git_dir.to_string_lossy();
    if regex::Regex::new(r#"[\\/]worktrees[\\/][^\\/]+[\\/]?$"#)
        .ok()?
        .is_match(&as_str)
    {
        git_dir.parent()?.parent().map(|p| p.to_path_buf())
    } else {
        Some(git_dir)
    }
}

pub struct NamedFolderContext<'a> {
    pub current: &'a Path,
    pub is_no_project: &'a dyn Fn(&Path) -> bool,
    pub same: &'a dyn Fn(&Path, &Path) -> bool,
    pub windows: bool,
    pub files: &'a dyn NamedFolderFiles,
}

pub fn project_named_in(text: &str, context: &NamedFolderContext<'_>) -> Option<PathBuf> {
    let nowhere = (context.is_no_project)(context.current);
    let here = if nowhere {
        None
    } else {
        checkout_of(context.current, context.files)
    };
    if !nowhere && here.is_none() {
        return None;
    }
    let ours = here
        .as_ref()
        .and_then(|h| repository_of(h, context.files));
    for path in paths_named_in(text, context.windows) {
        let Some(project) = checkout_of(Path::new(&path), context.files) else {
            continue;
        };
        if (context.is_no_project)(&project) {
            continue;
        }
        if (context.same)(&project, context.current) {
            continue;
        }
        if let Some(here) = &here
            && (context.same)(&project, here)
        {
            continue;
        }
        if nowhere {
            return Some(project);
        }
        let theirs = repository_of(&project, context.files);
        if let (Some(ours), Some(theirs)) = (ours.as_ref(), theirs.as_ref())
            && (context.same)(ours, theirs)
        {
            return Some(project);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fixture_path(suffix:&str)->String {
        let home=if cfg!(windows){"C:/fixture"}else{"/Users/fixture"};
        format!("{home}{suffix}")
    }
    fn fixture_key(path:&Path)->String {
        if cfg!(windows){path.to_string_lossy().replace('\\',"/")}
        else{path.to_string_lossy().into_owned()}
    }

    struct MapFiles {
        dirs: HashMap<String, bool>,
        files: HashMap<String, String>,
    }

    impl NamedFolderFiles for MapFiles {
        fn exists(&self, path: &Path) -> bool {
            let key = fixture_key(path);
            self.dirs.contains_key(&key) || self.files.contains_key(&key)
        }
        fn is_directory(&self, path: &Path) -> bool {
            self.dirs
                .get(&fixture_key(path))
                .copied()
                .unwrap_or(false)
        }
        fn read(&self, path: &Path) -> Result<String, String> {
            self.files
                .get(&fixture_key(path))
                .cloned()
                .ok_or_else(|| "missing".into())
        }
    }

    fn map_files() -> MapFiles {
        let mut dirs = HashMap::new();
        let mut files = HashMap::new();
        for suffix in ["/work/app","/work/app/src","/work/other","","/scratch","/work/app/.git","/work/other/.git"] {
            dirs.insert(fixture_path(suffix), true);
        }
        files.insert(fixture_path("/work/app/src/main.rs"),"fn main() {}".into());
        MapFiles { dirs, files }
    }

    // case: reads the paths a message names, without quotes or end punctuation, and not a web address
    #[test]
    fn paths_named_in_quoted_and_bare() {
        let text = "look at `/Users/colin/work/app/src/main.rs` and /Users/colin/work/other/README.md.";
        let paths = paths_named_in(text, false);
        assert_eq!(paths_named_in(r#"See `D:\My Projects\app\notes.md`, then C:/work/app."#,true),
            [r"D:\My Projects\app\notes.md","C:/work/app"]);
        assert!(paths_named_in("Open https://example.com/a/b and ~/x",false).is_empty());
        assert!(paths_named_in("Open https://example.com/a/b",true).is_empty());
        assert_eq!(
            paths,
            vec![
                "/Users/colin/work/app/src/main.rs",
                "/Users/colin/work/other/README.md"
            ]
        );
    }

    #[test]
    fn checkout_and_project_from_no_project_window() {
        let files = map_files();
        let source=fixture_path("/work/app/src/main.rs");
        let checkout=fixture_path("/work/app");
        let home=fixture_path("");
        assert_eq!(checkout_of(Path::new(&source), &files),Some(PathBuf::from(&checkout)));
        let scratch=fixture_path("/scratch");
        let is_no = |p: &Path| p == Path::new(&home) || p == Path::new(&scratch);
        let same = |a: &Path, b: &Path| a == b;
        let ctx = NamedFolderContext {
            current: Path::new(&home), is_no_project: &is_no, same: &same,
            windows: cfg!(windows), files: &files,
        };
        assert_eq!(
            project_named_in(&format!("please open `{source}`"),&ctx),
            Some(PathBuf::from(&checkout))
        );
        let ctx_in_project = NamedFolderContext {
            current: Path::new(&checkout), is_no_project: &is_no, same: &same,
            windows: cfg!(windows), files: &files,
        };
        let other=fixture_path("/work/other/README.md");
        assert!(project_named_in(&format!("see `{other}`"),&ctx_in_project).is_none());
    }

    // case: finds the checkout a path is in, and the repository a worktree shares
    #[test]
    fn worktree_repository_resolves_shared_git() {
        let mut files = map_files();
        let checkout=fixture_path("/work/app-wt");
        let git=fixture_path("/work/app/.git");
        let private=fixture_path("/work/app/.git/worktrees/app-wt");
        files.dirs.insert(checkout.clone(), true);
        files.files.insert(format!("{checkout}/.git"),format!("gitdir: {private}\n"));
        files.dirs.insert(private,true);
        assert_eq!(repository_of(Path::new(&checkout),&files),Some(PathBuf::from(git)));
        let source=files.files.keys().find(|path|path.ends_with("/src/main.rs")).unwrap();
        let source=Path::new(source);
        assert_eq!(checkout_of(source, &files),source.parent().and_then(Path::parent).map(Path::to_owned));
        assert!(checkout_of(&source.with_file_name("missing.md"),&files).is_none());
        let _ = RealFiles;

        // Also exercise the actual path reader on this host.
        // The .git file written by Git names a real absolute path;
        // a leading slash alone is drive-relative on Windows.
        let root = std::env::temp_dir().join(format!("named-worktree-{}", crate::invariants::unique_nanos()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(root.clone());
        let worktree = root.join("app-wt");
        let shared = root.join("app/.git");
        let gitdir = shared.join("worktrees/app-wt");
        let source = root.join("app/src/main.rs");
        std::fs::create_dir_all(&gitdir).unwrap();
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, "fn main() {}").unwrap();
        assert!(gitdir.is_absolute());
        std::fs::write(worktree.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
        assert_eq!(repository_of(&worktree, &RealFiles), Some(shared));
        assert_eq!(checkout_of(&source, &RealFiles), source.parent().and_then(Path::parent).map(Path::to_owned));
        assert!(checkout_of(&source.with_file_name("missing.md"), &RealFiles).is_none());
    }
}
