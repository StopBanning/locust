//! Finding the app that owns a Claude Code session, and bringing it forward. A session's pid is `claude`, which runs
//! inside a terminal or inside the Claude app's Code tab; the app to bring forward is the first ordinary application
//! up that process chain. Everything but the last two functions is plain logic that tests drive with closures.

/// How many parents the walk climbs before it gives up.
const MAX_PARENTS: usize = 12;

/// The first pid at or above `pid` (at most [`MAX_PARENTS`] parents up) for which `is_app` is true.
pub fn owner_app(pid: i32, parent: &dyn Fn(i32) -> Option<i32>, is_app: &dyn Fn(i32) -> bool) -> Option<i32> {
    let mut at = pid;
    for _ in 0..=MAX_PARENTS {
        if is_app(at) {
            return Some(at);
        }
        match parent(at) {
            Some(up) if up != at => at = up,
            _ => return None,
        }
    }
    None
}

/// Whether `id` is a plain session id (hex and dashes, the length of a UUID), safe to search for and to put in a link.
fn plain_id(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The Claude app's link to the chat a Claude Code session runs in (its Code tab), found in the app's own session files
/// under `root` (`<root>/<account>/<org>/local_<id>.json`, each holding the session's `cliSessionId`, or the one it last
/// answered as after a resume). `None` for a session run in a terminal, or an id that is not a plain one. Only the two
/// id fields are matched, exactly, and the chat's id is the file's own name: nothing else in those files is read.
pub fn chat_link_in(root: &std::path::Path, cli_session_id: &str) -> Option<String> {
    if !plain_id(cli_session_id) {
        return None;
    }
    let needles = [format!(r#""cliSessionId":"{cli_session_id}""#), format!(r#""lastAssistantCliSessionId":"{cli_session_id}""#)];
    let chat_of = |name: &str| name.strip_suffix(".json").filter(|chat| chat.strip_prefix("local_").is_some_and(plain_id)).map(str::to_owned);
    for account in std::fs::read_dir(root).ok()?.flatten() {
        for org in std::fs::read_dir(account.path()).into_iter().flatten().flatten() {
            for file in std::fs::read_dir(org.path()).into_iter().flatten().flatten() {
                let name = file.file_name();
                let Some(chat) = name.to_str().and_then(chat_of) else { continue };
                let Ok(bytes) = std::fs::read(file.path()) else { continue };
                if needles.iter().any(|n| bytes.windows(n.len()).any(|w| w == n.as_bytes())) {
                    return Some(format!("claude://claude.ai/epitaxy/{chat}"));
                }
            }
        }
    }
    None
}

/// The Claude app's own titles for the chats behind `ids` (Claude Code session ids), in one pass over its chat files
/// under `root`: a chat matches as [`chat_link_in`] matches it, and only its `title` is taken. Ids with no chat in the
/// app (a terminal session) are left out; a title longer than [`TITLE_MAX`] is cut.
pub fn chat_titles_in(root: &std::path::Path, ids: &[String]) -> std::collections::HashMap<String, String> {
    let mut found = std::collections::HashMap::new();
    let wanted: Vec<&String> = ids.iter().filter(|id| plain_id(id)).collect();
    if wanted.is_empty() {
        return found;
    }
    let is_chat = |name: &str| name.strip_suffix(".json").and_then(|chat| chat.strip_prefix("local_")).is_some_and(plain_id);
    for account in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for org in std::fs::read_dir(account.path()).into_iter().flatten().flatten() {
            for file in std::fs::read_dir(org.path()).into_iter().flatten().flatten() {
                if !file.file_name().to_str().is_some_and(is_chat) {
                    continue;
                }
                let Ok(bytes) = std::fs::read(file.path()) else { continue };
                let has = |needle: &str| bytes.windows(needle.len()).any(|w| w == needle.as_bytes());
                let matched: Vec<&String> = wanted
                    .iter()
                    .copied()
                    .filter(|id| !found.contains_key(*id) && (has(&format!(r#""cliSessionId":"{id}""#)) || has(&format!(r#""lastAssistantCliSessionId":"{id}""#))))
                    .collect();
                if matched.is_empty() {
                    continue;
                }
                let title = serde_json::from_slice::<serde_json::Value>(&bytes).ok().and_then(|chat| chat.get("title")?.as_str().map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(TITLE_MAX).collect::<String>()));
                if let Some(title) = title {
                    for id in matched {
                        found.insert(id.clone(), title.clone());
                    }
                }
            }
        }
    }
    found
}

/// The longest chat title the list shows.
pub const TITLE_MAX: usize = 80;

/// [`chat_titles_in`] in the Claude app's own folder.
pub fn chat_titles(ids: &[String]) -> std::collections::HashMap<String, String> {
    let Some(home) = std::env::var_os("HOME") else { return Default::default() };
    chat_titles_in(&std::path::Path::new(&home).join("Library/Application Support/Claude/claude-code-sessions"), ids)
}

/// [`chat_link_in`] in the Claude app's own folder.
pub fn chat_link(cli_session_id: &str) -> Option<String> {
    let home = std::env::var_os("HOME")?;
    chat_link_in(&std::path::Path::new(&home).join("Library/Application Support/Claude/claude-code-sessions"), cli_session_id)
}

/// Opens a link the Claude app answers (`claude://`), with the system's `open`, the link one argument, no shell.
pub fn open_link(link: &str) -> bool {
    #[cfg(target_os = "macos")]
    { link.starts_with("claude://") && std::process::Command::new("/usr/bin/open").arg(link).status().is_ok_and(|s| s.success()) }
    #[cfg(not(target_os = "macos"))]
    { let _ = link; false }
}

/// [`owner_app`] with the real process table and the real list of running applications.
pub fn owner_of(pid: i32) -> Option<i32> {
    owner_app(pid, &locust_core::buddy::process::parent, &is_app)
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    /// `NSApplicationActivationPolicyRegular`: an ordinary app with a Dock icon and windows. A helper, an inner
    /// bundle or a background agent is not one, so the walk goes on to the app that holds them.
    const POLICY_REGULAR: isize = 0;
    /// `NSApplicationActivateAllWindows | NSApplicationActivateIgnoringOtherApps`.
    const ACTIVATE: usize = 1 | 2;

    fn running(pid: i32) -> Option<Retained<AnyObject>> {
        if pid <= 0 {
            return None;
        }
        // SAFETY: a class method taking a pid and returning an NSRunningApplication or nil; `Option<Retained<_>>`
        // takes the nil.
        unsafe { msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid] }
    }

    pub fn is_app(pid: i32) -> bool {
        let Some(app) = running(pid) else { return false };
        // SAFETY: `activationPolicy` is an NSInteger property of NSRunningApplication.
        let policy: isize = unsafe { msg_send![&*app, activationPolicy] };
        policy == POLICY_REGULAR
    }

    pub fn bring_forward(pid: i32) -> bool {
        let Some(app) = running(pid) else { return false };
        // SAFETY: `activateWithOptions:` takes an NSUInteger option set and answers whether it was asked to activate.
        unsafe { msg_send![&*app, activateWithOptions: ACTIVATE] }
    }

    pub fn front_app() -> Option<i32> {
        // SAFETY: `sharedWorkspace` and `frontmostApplication` are plain getters; the latter may be nil.
        let workspace: Retained<AnyObject> = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
        let front: Option<Retained<AnyObject>> = unsafe { msg_send![&*workspace, frontmostApplication] };
        let front = front?;
        // SAFETY: `processIdentifier` is a pid_t property of NSRunningApplication.
        let pid: i32 = unsafe { msg_send![&*front, processIdentifier] };
        (pid > 0).then_some(pid)
    }
}

/// Whether `pid` is an ordinary application (not a helper or an inner bundle).
#[cfg(target_os = "macos")]
pub fn is_app(pid: i32) -> bool {
    mac::is_app(pid)
}

/// Brings the application with `pid` forward; false when there is no such application.
#[cfg(target_os = "macos")]
pub fn bring_forward(pid: i32) -> bool {
    mac::bring_forward(pid)
}

/// The pid of the frontmost application.
#[cfg(target_os = "macos")]
pub fn front_app() -> Option<i32> {
    mac::front_app()
}

#[cfg(not(target_os = "macos"))]
pub fn is_app(_pid: i32) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn bring_forward(_pid: i32) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn front_app() -> Option<i32> {
    None
}

#[cfg(test)]
#[path = "open_goes_to_that_exact_chat_tests.rs"]
mod open_goes_to_that_exact_chat_tests;
