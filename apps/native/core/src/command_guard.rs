//! Locust's command guard: refuse ending browsers / editors / agents by name,
//! and refuse publishing from a Scout fix copy (0.717 / 0.828).
//!
//! Port of hard-deny-by-name and fix-copy publish from
//! `apps/desktop/resources/locust-command-guard.mjs` (`stoppedBecause`).

use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// One running process, as read from the OS process table (`GuardedProcess` in locust-command-guard.mjs).
#[derive(Clone, Debug)]
pub struct GuardedProcess {
    pub ppid: u32,
    pub name: String,
    pub line: String,
    pub created: u64,
}

/// A snapshot of the process table and where this run sits in it (`ProcessLook` in locust-command-guard.mjs).
#[derive(Clone, Debug)]
pub struct ProcessLook {
    pub table: BTreeMap<u32, GuardedProcess>,
    pub root: u32,
    pub agent: Option<u32>,
    pub above: Vec<u32>,
}

/// Context for a guard check without a live process table.
pub struct GuardContext {
    /// Command runs inside a Scout fix copy (`rt_scoutfix…`).
    pub fix_copy: bool,
    /// Process ids this run started; by-id kills of others can be refused.
    pub started_pids: Vec<u32>,
}

/// Exact refusal when a Scout fix copy would push / add a remote / use gh.
pub const FIX_REFUSAL: &str = "Refused: this is a copy Scout made to prepare a fix, and from here Locust does not let anything push, add a remote or use gh. The person brings the fix into their folder with Apply and opens any pull request themselves. Make the fix in these files, then say what you changed.";

const BROWSER_TIP: &str = "A test browser you start needs a profile of its own (--user-data-dir=<a new folder>), so it never meets theirs.";

struct EndEntry {
    names: &'static [&'static str],
    what: &'static str,
    harm: Harm,
    browser: bool,
    agent: bool,
}

#[derive(Clone, Copy)]
enum Harm {
    Windows,
    Apps,
    Work,
    Desktop,
}

impl Harm {
    fn phrase(self) -> &'static str {
        match self {
            Self::Windows => "the person's own windows",
            Self::Apps => "other apps' windows, which draw in it",
            Self::Work => "the person's own programs and other teammates' work",
            Self::Desktop => "the person's desktop and taskbar",
        }
    }

    fn owner(self) -> &'static str {
        match self {
            Self::Windows | Self::Apps | Self::Desktop => "the person's own",
            Self::Work => "the person's or another teammate's",
        }
    }
}

const ENDS: &[EndEntry] = &[
    EndEntry {
        names: &["google chrome", "chrome", "chromium"],
        what: "Chrome",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["msedgewebview2"],
        what: "Edge web view",
        harm: Harm::Apps,
        browser: false,
        agent: false,
    },
    EndEntry {
        names: &["microsoft edge", "msedge"],
        what: "Edge",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["firefox"],
        what: "Firefox",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["brave browser", "brave"],
        what: "Brave",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["opera"],
        what: "Opera",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["vivaldi"],
        what: "Vivaldi",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["iexplore"],
        what: "Internet Explorer",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["safari"],
        what: "Safari",
        harm: Harm::Windows,
        browser: true,
        agent: false,
    },
    EndEntry {
        names: &["node"],
        what: "Node",
        harm: Harm::Work,
        browser: false,
        agent: false,
    },
    EndEntry {
        names: &["electron"],
        what: "Electron",
        harm: Harm::Work,
        browser: false,
        agent: false,
    },
    EndEntry {
        names: &["locust", "locust native", "locust-native"],
        what: "Locust",
        harm: Harm::Work,
        browser: false,
        agent: false,
    },
    EndEntry {
        names: &["explorer"],
        what: "File Explorer",
        harm: Harm::Desktop,
        browser: false,
        agent: false,
    },
    EndEntry {
        names: &["code"],
        what: "VS Code",
        harm: Harm::Windows,
        browser: false,
        agent: false,
    },
    EndEntry {
        names: &["cursor-agent", "cursor"],
        what: "Cursor",
        harm: Harm::Work,
        browser: false,
        agent: true,
    },
    EndEntry {
        names: &["claude"],
        what: "Claude Code",
        harm: Harm::Work,
        browser: false,
        agent: true,
    },
    EndEntry {
        names: &["codex"],
        what: "Codex",
        harm: Harm::Work,
        browser: false,
        agent: true,
    },
    EndEntry {
        names: &["gemini"],
        what: "Gemini CLI",
        harm: Harm::Work,
        browser: false,
        agent: true,
    },
    EndEntry {
        names: &["copilot"],
        what: "Copilot CLI",
        harm: Harm::Work,
        browser: false,
        agent: true,
    },
    EndEntry {
        names: &["opencode"],
        what: "OpenCode",
        harm: Harm::Work,
        browser: false,
        agent: true,
    },
    EndEntry {
        names: &["agy", "antigravity"],
        what: "Antigravity",
        harm: Harm::Work,
        browser: false,
        agent: true,
    },
];

fn tip_for(entry: &EndEntry) -> &'static str {
    if entry.browser {
        BROWSER_TIP
    } else {
        "End only the processes this run started; Locust checks."
    }
}

fn escape_regex(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if matches!(
            ch,
            '.' | '*' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Longest name first, so "google chrome" wins over "chrome".
fn all_names() -> Vec<(&'static str, &'static EndEntry)> {
    let mut all: Vec<_> = ENDS
        .iter()
        .flat_map(|entry| entry.names.iter().map(move |name| (*name, entry)))
        .collect();
    all.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
    all
}

fn name_alternation() -> String {
    all_names()
        .into_iter()
        .map(|(name, _)| escape_regex(name).replace(' ', r"\s+"))
        .collect::<Vec<_>>()
        .join("|")
}

/// Every way below names a program that ends others, and a protected name. Read first, so that the patterns, which can
/// step back over a long command, are only tried on one that could match.
static COULD_END_BY_NAME: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [
        Regex::new("(?i)kill|stop-process|spps|delete|terminate|remove-ciminstance|quit").expect("guard first look"),
        Regex::new(&format!("(?i){}", name_alternation())).expect("guard names"),
    ]
});

/// locust-command-guard.mjs BY_NAME, as written there. `regex` has no look-around, and a name whose neighbours were
/// taken into the match read `tskill chrome` and `Get-Process chrome|kill` as harmless, and `killall helper;code .` as
/// ending VS Code.
static BY_NAME: LazyLock<Vec<fancy_regex::Regex>> = LazyLock::new(|| {
    let tick = '\u{60}'; // backtick, kept out of raw strings
    // A protected name as a word of its own, with or without `.exe` / `.app`.
    let name = format!(r"(?<![\w-])({})(?:\.exe|\.app)?(?![\w-])", name_alternation());
    let same = r"[^\n;&|]*?";
    let pipe = r"[^\n;&]*?";
    let line = r"[^\n]*?";
    let kills = r"(?:taskkill|tskill|stop-process|spps|pkill|killall|\bkill\b|\.kill\s*\()";
    let patterns = [
        // taskkill / tskill with an image-name selector: /IM, -IM, //IM (Git Bash), /FI "IMAGENAME eq ..."
        format!(r"\b(?:taskkill|tskill)(?:\.exe)?\b(?={same}(?:[\/-]{{1,2}}(?:im|fi)\b)){same}{name}"),
        format!(r#"\btskill(?:\.exe)?\s+['"]?{name}"#),
        // Stop-Process -Name
        format!(r"\b(?:stop-process|spps|kill)\b{same}-(?:processname|name|n)\b{same}{name}"),
        // Get-Process <name> | Stop-Process, or .Kill() on what it found
        format!(r"\b(?:get-process|gps|ps)\b{same}{name}{pipe}(?:\|\s*(?:stop-process|spps|kill)\b|\.kill\s*\(|foreach-object\s+kill\b)"),
        // pkill / killall
        format!(r"\b(?:pkill|killall)\b{same}{name}"),
        // pgrep | xargs kill
        format!(r"\b(?:pgrep|pidof|grep)\b{same}{name}{pipe}\|\s*(?:xargs\s+(?:-\S+\s+)*)?(?:kill|taskkill)\b"),
        // kill $(pgrep <name>) / kill `pidof <name>`
        format!(r"\bkill\b{same}(?:\$\(|{tick})\s*(?:pgrep|pidof)\b[^){tick}]*?{name}"),
        // wmic … delete / terminate
        format!(r"\bwmic\b{same}{name}{same}\b(?:delete|terminate)\b"),
        // Win32_Process … Terminate
        format!(r"\bwin32_process\b{pipe}{name}{pipe}\b(?:terminate|remove-ciminstance)\b"),
        // osascript quit
        format!(r#"\bosascript\b{same}(?:quit\s+app(?:lication)?\s+['"\\]*{name}|tell\s+app(?:lication)?\s+['"\\]*{name}['"\\]*\s+to\s+quit)"#),
        // Found by name, then ended through a variable or the pipeline in the same line.
        format!(
            r#"\b(?:tasklist|get-process|gps|pgrep|pidof|wmic|win32_process|get-ciminstance)\b{line}{name}{line}(?:\b(?:taskkill|tskill)\b{same}[\/-]{{1,2}}pid\s+["']?[$%]|\b(?:stop-process|spps)\b|(?<![\w.-])kill\s+(?:-\S+\s+)*["']?[$%]|\.kill\s*\(|\bxargs\s+(?:-\S+\s+)*(?:kill|taskkill)\b)"#
        ),
        format!(r"{kills}{line}(?:\$\(|{tick})[^){tick}]*\b(?:tasklist|get-process|gps|pgrep|pidof|wmic)\b[^){tick}]*?{name}"),
    ];
    patterns.into_iter().map(|p| fancy_regex::Regex::new(&format!("(?i){p}")).expect("guard by-name pattern")).collect()
});

static GH_COMMAND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:^|[\s"'`(;&|=\\/])gh(?:\.exe)?(?:$|[\s"'`);&|])"#).expect("gh")
});

static GIT_OUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:^|[\s"'`(;&|\\/])git(?:\.exe)?["']?\s+(?:(?:-C\s+(?:"[^"]*"|'[^']*'|\S+)|-c\s+\S+|--?[\w-]+(?:=\S+)?)\s+)*(?:push|remote|credential|send-email|request-pull)(?:$|[\s"'`);&|])"#,
    )
    .expect("git out")
});

/// Whether a command would reach past a fix's copy: push, remote, credential, send-email, request-pull, or gh.
pub fn publishes_from_copy(command: &str) -> bool {
    GH_COMMAND.is_match(command) || GIT_OUT.is_match(command)
}

/// Whether any folder is inside a Scout fix copy (`rt_scoutfix` + 12 hex digits).
pub fn in_fix_copy(folders: &[&str]) -> bool {
    let re = crate::invariants::regex(r"(?i)(?:^|[\\/])rt_scoutfix[a-f0-9]{12}(?:[\\/]|$)");
    folders.iter().any(|folder| re.is_match(folder))
}

fn entry_for_name(named: &str) -> Option<&'static EndEntry> {
    let named = named.to_lowercase().replace(['\t', '\n'], " ");
    let named = named.split_whitespace().collect::<Vec<_>>().join(" ");
    all_names()
        .into_iter()
        .find(|(name, _)| *name == named)
        .map(|(_, e)| e)
}

fn by_name_refusal(entry: &EndEntry) -> String {
    format!(
        "Locust stopped this command before it ran: it ends {} by name, which ends every {} on this computer, {} too. Leave the person's {} running. {}",
        entry.what,
        entry.what,
        entry.harm.phrase(),
        entry.what,
        tip_for(entry)
    )
}

fn by_id_refusal(pid: u32, entry: &EndEntry) -> String {
    if entry.agent {
        format!(
            "Locust stopped this command before it ran: process {pid} is {}, which this run did not start, so it is another teammate's or the person's. Leave it running.",
            entry.what
        )
    } else {
        let tip = if entry.browser {
            format!(" {BROWSER_TIP}")
        } else {
            String::new()
        };
        format!(
            "Locust stopped this command before it ran: process {pid} is {}, which no teammate started, so it is {}. Leave it running.{tip}",
            entry.what,
            entry.harm.owner()
        )
    }
}

/// `kill -9 -1`, `kill -- -1`, `process.kill(-1)`: every program of the person's at once, which names none of them.
fn ends_everything(command: &str) -> bool {
    crate::invariants::regex(
        r#"(?i)(?:^|[^\w.-])kill(?:\s+(?:-(?:[sn]\s+\S+|\w+)|--|\d+))*\s+-1\s*(?:$|[;&|)"'`#\n]|\d*>)"#,
    )
    .is_match(command)
        || crate::invariants::regex(r"(?i)process\.kill\(\s*-1\s*[,)]").is_match(command)
}

/// Process ids a command ends BY ID, as written in it.
pub fn ended_ids(command: &str) -> Vec<u32> {
    let mut ids = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut add = |text: &str| {
        for one in text.split(|c: char| c.is_whitespace() || c == ',') {
            if let Ok(n) = one.parse::<u32>()
                && (1..=999_999_999).contains(&n)
                && one.chars().all(|c| c.is_ascii_digit())
                && seen.insert(n)
            {
                ids.push(n);
            }
        }
    };

    for segment in command.split(['\n', ';', '&', '|']) {
        if !crate::invariants::regex(r"(?i)\b(?:taskkill|tskill)\b").is_match(segment) {
            // still check other patterns on whole command below
        } else {
            for m in
                crate::invariants::regex(r#"(?i)[/-]{1,2}pid\s+['"]?(\d+)"#).captures_iter(segment)
            {
                add(&m[1]);
            }
            for m in
                crate::invariants::regex(r"(?i)\btskill(?:\.exe)?\s+(\d+)\b").captures_iter(segment)
            {
                add(&m[1]);
            }
        }
    }

    // `ahead`: Electron only looks at what follows the group (a lookahead), so the next match may start there:
    // `kill 1;kill 2` is two kills, and the `;` belongs to the second.
    let mut each = |pattern: &str, group: usize, ahead: bool| {
        let re = Regex::new(pattern).expect("ended id pattern");
        let mut at = 0;
        while let Some(m) = re.captures_at(command, at) {
            let Some(g) = m.get(group) else { break };
            // A group is written with a dash before its leader's id.
            add(&g.as_str().replace('-', " "));
            at = if ahead { g.end() } else { m.get(0).map_or(g.end(), |whole| whole.end()) };
        }
    };

    each(r"(?i)\b(?:stop-process|spps)\b[^\n;&|]*?-id\s+([\d,\s]+)", 1, false);
    each(r"(?i)\b(?:stop-process|spps)\s+(\d[\d,\s]*)", 1, false);
    each(r"(?i)\bkill\s+-id\s+([\d,\s]+)", 1, false);
    each(
        r"(?i)\bget-process\s+-id\s+([\d,\s]+)[^\n;&]*?(?:\|\s*(?:stop-process|spps|kill)\b|\.kill\s*\()",
        1, false,
    );
    each(r"(?i)getprocessbyid\(\s*(\d+)\s*\)\s*\.kill\s*\(", 1, false);
    each(
        r"(?i)(?:^|[^\w.-])kill((?:\s+-(?:s\s+\S+|\w+))*)((?:\s+\d+)+)(?:\s|$|[;&|)])",
        2, true,
    );
    // `kill -9 -4242`, `kill -- -4242`: a whole group, by its leader's id.
    each(
        r"(?i)(?:^|[^\w.-])kill(?:\s+-(?:[sn]\s+\S+|\w+)(?:\s+--)?|\s+--)((?:\s+-\d+)+)(?:\s|$|[;&|)])",
        1, true,
    );
    each(r"(?i)process\.kill\(\s*-?(\d+)", 1, false);
    each(
        r#"(?i)\bwmic\b[^\n;&|]*?processid\s*=\s*['"]?(\d+)[^\n;&|]*?\b(?:delete|terminate)\b"#,
        1, false,
    );
    each(
        r"(?i)\bwmic\s+process\s+(\d+)\s+(?:delete|call\s+terminate)\b",
        1, false,
    );
    each(
        r#"(?i)\bwin32_process\b[^\n;&]*?processid\s*=\s*['"]?(\d+)[^\n;&]*?\b(?:terminate|remove-ciminstance)\b"#,
        1, false,
    );
    each(
        r#"(?i)\b(?:echo|printf)\s+['"]?([\d\s]+?)['"]?\s*\|\s*xargs\s+(?:-\S+\s+)*(?:kill|taskkill)\b"#,
        1, false,
    );

    // for p in 1 2 3; do taskkill //PID $p; done
    let for_re = Regex::new(r"(?i)\bfor\s+(\w+)\s+in\s+([\d\s]+?)\s*;\s*do\b([\s\S]*?)\bdone\b")
        .expect("for");
    for m in for_re.captures_iter(command) {
        let name = &m[1];
        let body = &m[3];
        if kills_variable(body, name) {
            add(&m[2]);
        }
    }
    let foreach_re = Regex::new(
        r"(?i)\bforeach\s*\(\s*\$(\w+)\s+in\s+@?\(?\s*([\d,\s]+?)\s*\)?\s*\)\s*\{([^}]*)\}",
    )
    .expect("foreach");
    for m in foreach_re.captures_iter(command) {
        if kills_variable(&m[3], &m[1]) {
            add(&m[2]);
        }
    }
    let pipe_foreach_re = Regex::new(
        r#"(?i)(?:^|[\s;("'])@?\(?\s*(\d+(?:\s*,\s*\d+)*)\s*\)?\s*\|\s*(?:%|foreach-object|foreach)\s*\{([^}]*)\}"#,
    )
    .expect("pipe foreach");
    for m in pipe_foreach_re.captures_iter(command) {
        if kills_variable(&m[2], "_") {
            add(&m[1]);
        }
    }

    ids
}

fn kills_variable(body: &str, name: &str) -> bool {
    let escaped = regex::escape(name);
    let prefix = r#"(?i)(?:\b(?:taskkill|tskill)\b[^\n;&|]*?[/-]{1,2}pid\s+["']?|(?:^|[^\w.-])kill\s+(?:-\S+\s+)*["']?|\b(?:stop-process|spps)\b[^\n;&|]*?(?:-id\s+)?|process\.kill\(\s*)\$"#;
    // `$p` or `${p}`, as Electron's `\$\{?p\b` reads them.
    Regex::new(&format!("{prefix}\\{{?{escaped}\\b")).ok().is_some_and(|r| r.is_match(body))
}

/// Protected process name mentioned near a by-id kill in the same command, if any.
fn named_in_id_kill(command: &str) -> Option<&'static EndEntry> {
    // e.g. taskkill /PID 1 /IM chrome.exe — rare, but name + id together.
    for (name, entry) in all_names() {
        let re = Regex::new(&format!(
            r"(?i)(?:^|[^\w-]){}(?:\.exe|\.app)?(?:$|[^\w-])",
            escape_regex(name).replace(' ', r"\s+")
        ))
        .ok()?;
        if re.is_match(command) {
            return Some(entry);
        }
    }
    None
}

static AGENT_ON_NODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)claude-code|@anthropic-ai[\\/]claude|gemini-cli|@github[\\/]copilot|[\\/]opencode|@openai[\\/]codex|cursor-agent")
        .expect("agent on node")
});

static LAUNCHERS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:explorer|svchost|services|wininit|winlogon|userinit|sihost|runtimebroker|dwm|csrss|smss|system|launchd|systemd|init|loginwindow)$")
        .expect("launchers")
});

static AGENT_ON_NODE_ENTRY: EndEntry = EndEntry {
    names: &["node"],
    what: "an AI agent on Node",
    harm: Harm::Work,
    browser: false,
    agent: true,
};

fn normal_name(name: &str) -> String {
    let base = name.replace('\\', "/");
    let last = base.rsplit('/').next().unwrap_or("");
    let lower = last.to_lowercase();
    let stripped = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".app"))
        .unwrap_or(&lower);
    stripped.trim().to_owned()
}

fn protected_as(proc_row: &GuardedProcess) -> Option<&'static EndEntry> {
    let name = normal_name(&proc_row.name);
    let hit = all_names()
        .into_iter()
        .find(|(one, _)| name == *one || name.starts_with(&format!("{one} ")))
        .map(|(_, e)| e)?;
    if hit.what == "Node" {
        return AGENT_ON_NODE.is_match(&proc_row.line).then_some(&AGENT_ON_NODE_ENTRY);
    }
    Some(hit)
}

fn started_under(table: &BTreeMap<u32, GuardedProcess>, pid: u32, root: u32) -> bool {
    let root_start = table.get(&root).map(|p| p.created).unwrap_or(u64::MAX);
    let mut at = pid;
    for _ in 0..64 {
        if at == root {
            return true;
        }
        let Some(one) = table.get(&at) else {
            return false;
        };
        let parent = if one.ppid > 0 && one.ppid != at {
            table.get(&one.ppid)
        } else {
            None
        };
        if parent.is_none_or(|p| p.created > one.created) {
            return !LAUNCHERS.is_match(&normal_name(&one.name)) && one.created >= root_start;
        }
        at = one.ppid;
    }
    false
}

fn windowless(table: &BTreeMap<u32, GuardedProcess>, pid: u32) -> bool {
    let headless = crate::invariants::regex(r"(?i)--headless\b");
    let helper = crate::invariants::regex(r"(?i)--type=");
    let mut at = pid;
    for _ in 0..16 {
        let Some(one) = table.get(&at) else {
            return false;
        };
        if headless.is_match(&one.line) {
            return true;
        }
        if !helper.is_match(&one.line) {
            return false;
        }
        at = one.ppid;
    }
    false
}

/// The command-line filter a find-by-name was narrowed with, or `None` when not exact.
fn narrowed_to(text: &str) -> Option<Vec<Regex>> {
    if crate::invariants::regex(r"(?i)\s-or\s|\sor\s").is_match(text) {
        return None;
    }
    let mut filters: Vec<(String, char, char)> = Vec::new();
    for m in crate::invariants::regex(r#"(?i)commandline\s+-[ci]?like\s+(?:\\?'(.*?)\\?'|\\?"(.*?)\\?")"#)
        .captures_iter(text)
    {
        let pat = m.get(1).or_else(|| m.get(2)).map(|g| g.as_str()).unwrap_or("");
        filters.push((pat.to_owned(), '*', '?'));
    }
    for m in crate::invariants::regex(r#"(?i)commandline\s+like\s+(?:\\?'(.*?)\\?'|\\?"(.*?)\\?")"#)
        .captures_iter(text)
    {
        let pat = m.get(1).or_else(|| m.get(2)).map(|g| g.as_str()).unwrap_or("");
        filters.push((pat.to_owned(), '%', '_'));
    }
    if filters.is_empty() || filters.iter().any(|(pat, _, _)| pat.is_empty() || pat.contains('[')) {
        return None;
    }
    let mut compiled = Vec::with_capacity(filters.len());
    for (pat, any, one) in filters {
        let mut src = String::from("(?is)^");
        for ch in pat.chars() {
            if ch == any {
                src.push_str(".*");
            } else if ch == one {
                src.push('.');
            } else {
                src.push_str(&escape_regex(&ch.to_string()));
            }
        }
        src.push('$');
        compiled.push(Regex::new(&src).ok()?);
    }
    Some(compiled)
}

fn not_the_runs(seen: &ProcessLook, entry: &EndEntry, filter: &[Regex]) -> Option<u32> {
    let agent = seen.agent.unwrap_or(seen.root);
    for (&pid, one) in &seen.table {
        let norm = normal_name(&one.name);
        if !entry.names.iter().any(|n| *n == norm) {
            continue;
        }
        if !filter.iter().all(|re| re.is_match(&one.line)) {
            continue;
        }
        if pid == seen.root || pid == agent || seen.above.contains(&pid) {
            return Some(pid);
        }
        let ours = if entry.agent {
            started_under(&seen.table, pid, agent)
        } else {
            started_under(&seen.table, pid, seen.root)
        };
        if ours || (entry.browser && windowless(&seen.table, pid)) {
            continue;
        }
        return Some(pid);
    }
    None
}

/// Read this machine's live process table (`lookAtProcesses` in locust-command-guard.mjs).
pub fn look_at_processes() -> Option<ProcessLook> {
    let mut table = BTreeMap::new();
    #[cfg(windows)]
    {
        let script = "Get-CimInstance Win32_Process | ForEach-Object { [string]$_.ProcessId + [char]9 + [string]$_.ParentProcessId + [char]9 + [string]$(if ($_.CreationDate) { ([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds() } else { 0 }) + [char]9 + $_.Name + [char]9 + (([string]$_.CommandLine) -replace '\\s+', ' ') }";
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let mut parts = line.splitn(5, '\t');
            let (Some(pid), Some(ppid), Some(created), Some(name), rest) = (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next().unwrap_or(""),
            ) else {
                continue;
            };
            let (Ok(pid), Ok(ppid)) = (pid.parse::<u32>(), ppid.parse::<u32>()) else {
                continue;
            };
            let created = created.parse::<u64>().unwrap_or(0);
            table.insert(
                pid,
                GuardedProcess { ppid, name: name.to_owned(), line: rest.to_owned(), created },
            );
        }
    }
    #[cfg(not(windows))]
    {
        let names = std::process::Command::new("ps")
            .args(["-A", "-o", "pid=", "-o", "ppid=", "-o", "etime=", "-o", "comm="])
            .output()
            .ok()?;
        if !names.status.success() {
            return None;
        }
        let lines = std::process::Command::new("ps")
            .args(["-A", "-o", "pid=", "-o", "command="])
            .output()
            .ok();
        let mut command_of = BTreeMap::new();
        if let Some(lines) = lines.filter(|o| o.status.success()) {
            let cmd_re = crate::invariants::regex(r"^\s*(\d+)\s+(.*)$");
            for line in String::from_utf8_lossy(&lines.stdout).lines() {
                if let Some(m) = cmd_re.captures(line)
                    && let Ok(pid) = m[1].parse::<u32>()
                {
                    command_of.insert(pid, m[2].to_owned());
                }
            }
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let row_re = crate::invariants::regex(r"^\s*(\d+)\s+(\d+)\s+(?:(\d+)-)?(?:(\d+):)?(\d+):(\d+)\s+(.*)$");
        for line in String::from_utf8_lossy(&names.stdout).lines() {
            let Some(m) = row_re.captures(line) else {
                continue;
            };
            let (Ok(pid), Ok(ppid)) = (m[1].parse::<u32>(), m[2].parse::<u32>()) else {
                continue;
            };
            let days = m.get(3).and_then(|g| g.as_str().parse::<u64>().ok()).unwrap_or(0);
            let hours = m.get(4).and_then(|g| g.as_str().parse::<u64>().ok()).unwrap_or(0);
            let mins = m[5].parse::<u64>().unwrap_or(0);
            let secs = m[6].parse::<u64>().unwrap_or(0);
            let ago_ms = (((days * 24 + hours) * 60 + mins) * 60 + secs).saturating_mul(1000);
            let cmd = command_of.remove(&pid).unwrap_or_default();
            table.insert(
                pid,
                GuardedProcess {
                    ppid,
                    name: m[7].to_owned(),
                    line: cmd,
                    created: now_ms.saturating_sub(ago_ms),
                },
            );
        }
    }
    if table.is_empty() {
        return None;
    }
    let mut above = Vec::new();
    let mut at = table.get(&std::process::id()).map(|p| p.ppid);
    for _ in 0..64 {
        let Some(pid) = at.filter(|&p| p > 0 && !above.contains(&p)) else {
            break;
        };
        above.push(pid);
        at = table.get(&pid).map(|p| p.ppid);
    }
    let locust = std::env::var("LOCUST_GUARD_PARENT")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&p| p > 0 && table.contains_key(&p) && above.contains(&p));
    let agent = match locust {
        Some(l) => above.iter().copied().find(|pid| table.get(pid).is_some_and(|p| p.ppid == l)),
        None => above.get(1).copied(),
    };
    let root = locust.or_else(|| above.get(1).copied()).or_else(|| above.first().copied())?;
    Some(ProcessLook { table, root, agent: Some(agent.unwrap_or(root)), above })
}

/// Why a command is refused, in words the model reads, or `None` when it may run.
pub fn stopped_because(command: &str, ctx: &GuardContext) -> Option<String> {
    stopped_because_with(command, ctx, None)
}

/// `stopped_because`, with an optional process-table lookup (`lookAtProcesses` in Electron).
pub fn stopped_because_with(
    command: &str,
    ctx: &GuardContext,
    look: Option<&dyn Fn() -> Option<ProcessLook>>,
) -> Option<String> {
    if command.is_empty() {
        return None;
    }
    if ctx.fix_copy && publishes_from_copy(command) {
        return Some(FIX_REFUSAL.to_string());
    }

    fn load_seen<'a>(
        seen: &'a mut Option<Option<ProcessLook>>,
        look: Option<&dyn Fn() -> Option<ProcessLook>>,
    ) -> Option<&'a ProcessLook> {
        seen.get_or_insert_with(|| look.and_then(|f| f())).as_ref()
    }
    let mut seen: Option<Option<ProcessLook>> = None;

    let could_match = COULD_END_BY_NAME.iter().all(|first| first.is_match(command));
    for pattern in BY_NAME.iter().filter(|_| could_match) {
        // A command too long to read this way is let through, as the hook lets one through when it fails.
        for found in pattern.captures_iter(command).map_while(Result::ok) {
            let named = found
                .iter()
                .skip(1)
                .flatten()
                .map(|m| m.as_str())
                .find(|s| !s.is_empty())
                .map(|s| {
                    s.to_lowercase()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                });
            let Some(named) = named else {
                continue;
            };
            let Some(entry) = entry_for_name(&named) else {
                continue;
            };
            if let Some(filter) = narrowed_to(&found[0])
                && let Some(table) = load_seen(&mut seen, look)
            {
                let Some(theirs) = not_the_runs(table, entry, &filter) else {
                    continue;
                };
                return Some(format!(
                    "Locust stopped this command before it ran: its command-line filter also matches process {theirs}, {} that no teammate started, so it is {}. Leave it running. {}",
                    entry.what,
                    entry.harm.owner(),
                    tip_for(entry)
                ));
            }
            return Some(by_name_refusal(entry));
        }
    }

    if ends_everything(command) {
        return Some(
            "Locust stopped this command before it ran: it ends every program of the person's on this computer, Locust and this run too. End only the process you started, by its id."
                .into(),
        );
    }
    let ids = ended_ids(command);
    if ids.is_empty() {
        return None;
    }
    if let Some(table) = load_seen(&mut seen, look) {
        let agent = table.agent.unwrap_or(table.root);
        for pid in &ids {
            let Some(one) = table.table.get(pid) else {
                continue;
            };
            if *pid == agent
                || (table.above.contains(pid) && matches!(normal_name(&one.name).as_str(), "locust" | "locust native" | "locust-native" | "electron"))
            {
                let what = if *pid == agent { "the agent this run is" } else { "Locust itself" };
                return Some(format!(
                    "Locust stopped this command before it ran: process {pid} is {what}, so it is not this run's to end. Leave it running."
                ));
            }
            let Some(entry) = protected_as(one) else {
                continue;
            };
            let ours = if entry.agent {
                started_under(&table.table, *pid, agent)
            } else {
                started_under(&table.table, *pid, table.root)
            };
            if ours || (entry.browser && windowless(&table.table, *pid)) {
                continue;
            }
            return Some(by_id_refusal(*pid, entry));
        }
        return None;
    }
    if look.is_some() {
        // Table could not be read: fail open, saying nothing.
        return None;
    }
    // Without a process table: refuse by-id when the command also names a protected
    // process, or when the id is not one this run started (caller supplied the list).
    if let Some(entry) = named_in_id_kill(command) {
        for pid in &ids {
            if !ctx.started_pids.contains(pid) {
                return Some(by_id_refusal(*pid, entry));
            }
        }
    } else if !ctx.started_pids.is_empty() {
        for pid in &ids {
            if !ctx.started_pids.contains(pid) {
                return Some(format!(
                    "Locust stopped this command before it ran: process {pid} is not one this run started. Leave it running."
                ));
            }
        }
    }
    None
}

/// The hook (resources/locust-command-guard.mjs `main`): one PreToolUse event as JSON; a deny to print, or `None` to
/// let it run. Where it runs is the runtime's own word for it, then `here`, the folder the hook was started in.
pub fn hook_reply(input: &str, here: &str) -> Option<String> {
    let event: serde_json::Value = serde_json::from_str(input).ok()?;
    let command = event["tool_input"]["command"].as_str()?;
    let folders = [event["cwd"].as_str().unwrap_or(""), event["tool_input"]["workdir"].as_str().unwrap_or(""), here];
    let reason = stopped_because_with(
        command,
        &GuardContext { fix_copy: in_fix_copy(&folders), started_pids: Vec::new() },
        Some(&look_at_processes),
    )?;
    Some(
        serde_json::json!({"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":reason}})
            .to_string(),
    )
}

/// `locust-native --command-guard`: read the event (at most 1 MiB), print the deny if there is one, exit 0 whatever
/// happens, as the TypeScript hook does, so a broken hook never blocks a command by accident.
pub fn hook_main() {
    use std::io::{Read, Write};
    let mut input = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut input);
    let here = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let log = guard_log();
    if let Some(reply) = answer_and_log(&input, &here, log.as_deref().map(std::path::Path::new)) {
        let _ = std::io::stdout().write_all(reply.as_bytes());
    }
}

/// A drive's `LOCUST_GUARD_LOG` (0.720), when it names a file.
fn guard_log() -> Option<String> {
    std::env::var("LOCUST_GUARD_LOG").ok().filter(|log| !log.is_empty())
}

/// The hook's answer, and for a drive only a line per question in `log` (0.720), so a live run can show the guard was
/// asked at all: Codex reports its hooks in no record Locust keeps. A log that cannot be written is let go.
pub fn answer_and_log(input: &str, here: &str, log: Option<&std::path::Path>) -> Option<String> {
    let reply = hook_reply(input, here);
    if let Some(log) = log {
        use std::io::Write;
        let line = guard_log_line(input, reply.is_some());
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| f.write_all(format!("{line}\n").as_bytes()));
    }
    reply
}

/// One question as the log keeps it: the tool, the command's first 200 characters, and whether it was refused.
pub fn guard_log_line(input: &str, refused: bool) -> String {
    let event: serde_json::Value = serde_json::from_str(input).unwrap_or_default();
    let mut line = serde_json::Map::new();
    if let Some(tool) = event["tool_name"].as_str() {
        line.insert("tool".into(), tool.into());
    }
    let command = event["tool_input"]["command"].as_str().unwrap_or("");
    line.insert("command".into(), command.chars().take(200).collect::<String>().into());
    line.insert("refused".into(), refused.into());
    serde_json::Value::Object(line).to_string()
}

/// command-guard.ts commandGuardSettings: the `--settings` every Claude Code turn gets: its thinking shown, and this
/// binary as a PreToolUse hook on the shell tools. Claude Code runs a hook in a POSIX shell (Git Bash on Windows), so the path is
/// quoted for one, with forward slashes.
pub fn claude_settings(executable: &std::path::Path) -> String {
    claude_settings_inner(executable, None)
}

/// `claude_settings` with Locust's own process id (`LOCUST_GUARD_PARENT`) so the hook knows which processes belong to
/// Locust's teammates.
pub fn claude_settings_with_parent(executable: &std::path::Path, parent: u32) -> String {
    claude_settings_inner(executable, Some(parent))
}

fn claude_settings_inner(executable: &std::path::Path, parent: Option<u32>) -> String {
    // Claude Code runs hooks in a POSIX shell everywhere (Git Bash on Windows), so not hook_command's PowerShell form.
    let path = executable.to_string_lossy().replace('\\', "/");
    let mut quoted = String::from("\"");
    for c in path.chars() {
        if matches!(c, '"' | '$' | '`') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    let prefix = parent.map(|p| format!("LOCUST_GUARD_PARENT={p} ")).unwrap_or_default();
    // Without `showThinkingSummaries` Claude Code sends its thinking blocks empty (measured on 2.1.351), and the thinking
    // row has nothing to open. A version that does not know the setting leaves it alone.
    serde_json::to_string_pretty(&serde_json::json!({
        "showThinkingSummaries": true,
        "hooks": {"PreToolUse": [{"matcher": "Bash|PowerShell", "hooks": [{"type": "command", "command": format!("{prefix}{quoted} --command-guard"), "timeout": 15}]}]}
    }))
    .expect("plain JSON")
}

/// command-guard.ts guardCommand: the hook's command line. Codex runs it with PowerShell on Windows (measured on
/// 0.162.1) and a POSIX shell elsewhere.
pub fn hook_command(executable: &std::path::Path) -> String {
    hook_command_logged(executable, guard_log().as_deref(), cfg!(windows))
}

/// `hook_command`, with a drive's `LOCUST_GUARD_LOG` named in the command line itself: a runtime started by the
/// process runner inherits only its allowlist (command-guard.ts guardCommand).
pub fn hook_command_logged(executable: &std::path::Path, log: Option<&str>, windows: bool) -> String {
    hook_command_for(executable, None, log, windows)
}

/// `hook_command_logged` naming Locust's own process (`LOCUST_GUARD_PARENT`), as every line Electron's guardCommand
/// writes does (command-guard.ts:83-84): without it the hook takes the agent itself for Locust, and a program another
/// teammate started reads as no teammate's.
pub fn hook_command_for(executable: &std::path::Path, parent: Option<u32>, log: Option<&str>, windows: bool) -> String {
    let path = executable.to_string_lossy().replace('\\', "/");
    let posix = |text: &str| {
        let mut quoted = String::from("\"");
        for c in text.chars() {
            if matches!(c, '"' | '$' | '`') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        quoted.push('"');
        quoted
    };
    let log = log.filter(|l| !l.is_empty()).map(|l| l.replace('\\', "/"));
    if windows {
        let named = log.map(|l| format!("$env:LOCUST_GUARD_LOG='{}'; ", l.replace('\'', "''"))).unwrap_or_default();
        let owner = parent.map(|p| format!("$env:LOCUST_GUARD_PARENT='{p}'; ")).unwrap_or_default();
        format!("{owner}{named}& '{}' '--command-guard'", path.replace('\'', "''"))
    } else {
        let named = log.map(|l| format!("LOCUST_GUARD_LOG={} ", posix(&l))).unwrap_or_default();
        let owner = parent.map(|p| format!("LOCUST_GUARD_PARENT={p} ")).unwrap_or_default();
        format!("{owner}{named}{} --command-guard", posix(&path))
    }
}

/// command-guard.ts codexCommandGuardConfig: the config a Codex thread is started or resumed with. Codex runs only
/// hooks the person has reviewed, and `bypass_hook_trust` skips that review for every hook the thread loads, so this
/// is sent only when `other_codex_hooks` finds none.
pub fn codex_config(executable: &std::path::Path) -> serde_json::Value {
    codex_config_running(hook_command(executable))
}

fn codex_config_running(command: String) -> serde_json::Value {
    serde_json::json!({
        "bypass_hook_trust": true,
        "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": command, "timeout": 15}]}]}
    })
}

/// command-guard.ts otherCodexHooks: every hook Codex might load besides Locust's, by where Codex keeps them. Any of
/// them, or any place that cannot be read, and the run goes without the guard rather than run someone's unreviewed
/// hook. The plugins Codex ships itself (`plugins/cache/openai-bundled`) are skipped: each declares a hook and they
/// are on by default.
pub fn other_codex_hooks(codex_home: &std::path::Path, folder: &std::path::Path) -> Vec<String> {
    use std::path::Path;
    let mut found: Vec<String> = Vec::new();
    let names = |folder: &Path, found: &mut Vec<String>| -> Vec<(String, bool, bool)> {
        match std::fs::read_dir(folder) {
            Ok(entries) => entries
                .flatten()
                .map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    // What a link leads to, as Codex opens it. One that leads nowhere counts as a file, so a hooks.json
                    // or a .toml that cannot be read is still found below.
                    match std::fs::metadata(e.path()) {
                        Ok(kind) => (name, kind.is_file(), kind.is_dir()),
                        Err(_) => (name, true, false),
                    }
                })
                .collect(),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    found.push(format!("{} (could not be read)", folder.display()));
                }
                Vec::new()
            }
        }
    };
    let names_hooks = |path: &Path, found: &mut Vec<String>| -> bool {
        match std::fs::read_to_string(path) {
            Ok(text) => crate::invariants::regex(r#"(?m)^\s*\[{1,2}\s*["']?hooks\b|^\s*["']?hooks["']?\s*[.=]"#).is_match(&text),
            Err(_) => {
                found.push(format!("{} (could not be read)", path.display()));
                false
            }
        }
    };
    for (name, file, _) in names(codex_home, &mut found) {
        let path = codex_home.join(&name);
        if file && name.ends_with(".toml") && names_hooks(&path, &mut found) {
            found.push(path.display().to_string());
        }
    }
    for dir in [codex_home.to_path_buf(), codex_home.join("hooks")] {
        for (name, file, _) in names(&dir, &mut found) {
            if file && name == "hooks.json" {
                found.push(dir.join(name).display().to_string());
            }
        }
    }
    let plugins = codex_home.join("plugins");
    let real = |dir: &Path| std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let bundled = real(&plugins.join("cache").join("openai-bundled"));
    // Each folder once, by its real place: links can lead round in a circle.
    let mut walked = std::collections::HashSet::new();
    let mut stack = vec![(plugins, 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let place = real(&dir);
        if depth > 8 || place.starts_with(&bundled) || !walked.insert(place) {
            continue;
        }
        for (name, file, is_dir) in names(&dir, &mut found) {
            let path = dir.join(&name);
            if file && name == "hooks.json" {
                found.push(path.display().to_string());
            } else if file && name == "plugin.json" {
                match std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
                    Some(v) => {
                        let declared = &v["hooks"];
                        if !(declared.is_null() || declared.as_object().is_some_and(|o| o.is_empty())) {
                            found.push(path.display().to_string());
                        }
                    }
                    None => found.push(format!("{} (could not be read)", path.display())),
                }
            } else if is_dir && (!name.starts_with('.') || name == ".codex-plugin" || name == ".claude-plugin") {
                stack.push((path, depth + 1));
            }
        }
    }
    let mut at = Some(folder);
    for _ in 0..64 {
        let Some(dir) = at else { break };
        let project = dir.join(".codex");
        if project != codex_home {
            for (name, file, _) in names(&project, &mut found) {
                let path = project.join(&name);
                if file && name == "hooks.json" {
                    found.push(path.display().to_string());
                }
                if file && name.ends_with(".toml") && names_hooks(&path, &mut found) {
                    found.push(path.display().to_string());
                }
            }
        }
        at = dir.parent();
    }
    found
}

/// The guard for a Codex turn in `folder` using `codex_home` (or `CODEX_HOME` / `~/.codex` when None),
/// or `None` when Codex would load another hook too (the run then goes without it) or this binary cannot be found.
pub fn codex_config_for_home(folder: &std::path::Path, codex_home: Option<&std::path::Path>) -> Option<serde_json::Value> {
    let home = codex_home
        .map(std::path::Path::to_path_buf)
        .or_else(|| std::env::var_os("CODEX_HOME").map(std::path::PathBuf::from))
        .or_else(|| crate::home_folder::path().map(|h| h.join(".codex")))?;
    if !other_codex_hooks(&home, folder).is_empty() {
        return None;
    }
    crate::runtime::permission_bridge::bridge_executable().ok().map(|exe| {
        codex_config_running(hook_command_for(&exe, Some(std::process::id()), guard_log().as_deref(), cfg!(windows)))
    })
}

/// The guard for a Codex turn in `folder`, or `None` when Codex would load another hook too (the run then goes
/// without it, as Electron's does) or this binary cannot be found.
pub fn codex_config_for(folder: &std::path::Path) -> Option<serde_json::Value> {
    codex_config_for_home(folder, None)
}

/// command-guard.ts copilotCommandGuardHooks. Unlike Claude Code and Codex, Copilot refuses the command when a hook
/// fails (measured on 1.0.95), so a guard that could not start would stop every command: the line cannot fail.
pub fn copilot_hooks(executable: &std::path::Path) -> String {
    copilot_hooks_running(hook_command_for(executable, Some(std::process::id()), guard_log().as_deref(), cfg!(windows)), cfg!(windows))
}

/// `copilot_hooks` for a platform: Codex's line, inside a try that always ends 0 on Windows, `|| true` elsewhere, so
/// a guard that fails never blocks Copilot's command.
pub fn copilot_hooks_for(executable: &std::path::Path, log: Option<&str>, windows: bool) -> String {
    copilot_hooks_running(hook_command_logged(executable, log, windows), windows)
}

fn copilot_hooks_running(command: String, windows: bool) -> String {
    let line = if windows { format!("try {{ {command} }} catch {{}}; exit 0") } else { format!("{command} || true") };
    serde_json::to_string_pretty(&serde_json::json!({
        "hooks": {"PreToolUse": [{"matcher": "Bash|PowerShell", "hooks": [{"type": "command", "command": line, "timeout": 15}]}]}
    }))
    .expect("plain JSON")
}

/// command-guard.ts writeCopilotCommandGuard: the plugin folder every Copilot run is given with `--plugin-dir`, in
/// Claude Code's plugin format. Returns the folder's path.
pub fn write_copilot_plugin(dir: &std::path::Path, executable: &std::path::Path) -> std::io::Result<String> {
    let plugin = dir.join("copilot-command-guard");
    std::fs::create_dir_all(plugin.join(".claude-plugin"))?;
    std::fs::create_dir_all(plugin.join("hooks"))?;
    let manifest = format!(
        "{}\n",
        serde_json::to_string_pretty(&serde_json::json!({"name": "locust-command-guard", "version": "1.0.0", "description": "Locust refuses a command that would end a program the person runs."})).expect("plain JSON")
    );
    for (path, text) in [(plugin.join(".claude-plugin/plugin.json"), manifest), (plugin.join("hooks/hooks.json"), copilot_hooks(executable))] {
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            let temp = path.with_extension(format!("{}.tmp", std::process::id()));
            std::fs::write(&temp, text.as_bytes())?;
            std::fs::rename(&temp, &path)?;
        }
    }
    plugin.into_os_string().into_string().map_err(|_| std::io::Error::other("Guard plugin path is not UTF-8"))
}

/// Writes the settings into `dir` (the native data folder's `guard`) and returns the file's path.
pub fn write_claude_settings(dir: &std::path::Path, executable: &std::path::Path) -> std::io::Result<String> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("claude-settings.json");
    let text = claude_settings_with_parent(executable, std::process::id());
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        // A new name, then a rename, so a turn starting meanwhile never reads half a file.
        let temp = dir.join(format!(".claude-settings.{}.tmp", std::process::id()));
        std::fs::write(&temp, text.as_bytes())?;
        std::fs::rename(&temp, &path)?;
    }
    path.into_os_string().into_string().map_err(|_| std::io::Error::other("Guard settings path is not UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_ctx() -> GuardContext {
        GuardContext {
            fix_copy: false,
            started_pids: Vec::new(),
        }
    }

    #[test]
    fn chrome_by_name() {
        let reason = stopped_because("taskkill //F //IM chrome.exe", &empty_ctx()).unwrap();
        assert_eq!(
            reason,
            "Locust stopped this command before it ran: it ends Chrome by name, which ends every Chrome on this computer, the person's own windows too. Leave the person's Chrome running. A test browser you start needs a profile of its own (--user-data-dir=<a new folder>), so it never meets theirs."
        );
        assert!(!reason.to_lowercase().contains("pid"));
        assert!(
            stopped_because("taskkill /F /IM msedge.exe", &empty_ctx())
                .unwrap()
                .contains("it ends Edge by name")
        );
        assert!(
            stopped_because("Stop-Process -Name chrome -Force", &empty_ctx())
                .unwrap()
                .contains("Chrome")
        );
        assert!(stopped_because("echo hello", &empty_ctx()).is_none());
    }

    #[test]
    fn fix_copy_publish() {
        let ctx = GuardContext {
            fix_copy: true,
            started_pids: Vec::new(),
        };
        for command in [
            "git push origin main",
            "git -C . push",
            "git remote add origin https://github.com/acme/app.git",
            "gh pr create --fill",
            "npm test && gh api repos/acme/app",
        ] {
            let reason = stopped_because(command, &ctx).unwrap();
            assert!(
                reason.starts_with("Refused: this is a copy Scout made to prepare a fix"),
                "{command}: {reason}"
            );
        }
        assert!(stopped_because("git status", &ctx).is_none());
        assert!(stopped_because("npm test", &ctx).is_none());
        assert!(stopped_because("git push origin main", &empty_ctx()).is_none());
    }

    #[test]
    fn by_id_refuses_pids_not_started_here() {
        let ctx = GuardContext {
            fix_copy: false,
            started_pids: vec![7300],
        };
        let reason = stopped_because("taskkill //F //PID 10544", &ctx).unwrap();
        assert!(reason.contains("process 10544"));
        assert!(reason.contains("not one this run started"));
        assert!(stopped_because("taskkill //F //PID 7300", &ctx).is_none());
        // No started_pids list → fail open for pure by-id (no process table).
        assert!(stopped_because("taskkill //F //PID 10544", &empty_ctx()).is_none());
    }

    #[test]
    fn the_hook_denies_ending_a_browser_and_lets_the_rest_run() {
        let ask = |command: &str| {
            hook_reply(&serde_json::json!({"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":command},"cwd":"/work"}).to_string(), "/work")
        };
        let deny: serde_json::Value = serde_json::from_str(&ask("pkill -f 'Google Chrome'").unwrap()).unwrap();
        assert_eq!(deny["hookSpecificOutput"]["permissionDecision"], "deny");
        assert!(deny["hookSpecificOutput"]["permissionDecisionReason"].as_str().unwrap().contains("Chrome"));
        assert!(ask("ls -la").is_none());
        assert!(hook_reply("not json", "/").is_none());
        let fix = serde_json::json!({"tool_input":{"command":"git push origin main"},"cwd":"/tmp/rt_scoutfix0123456789ab"}).to_string();
        assert!(hook_reply(&fix, "/").unwrap().contains("Scout"));
    }

    #[test]
    fn claude_settings_quote_the_binary_for_a_shell() {
        let text = claude_settings(std::path::Path::new("/Apps/Lo$cust \"x\"/locust-native"));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["showThinkingSummaries"], true, "Claude Code's thinking comes with its words");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let hook = &v["hooks"]["PreToolUse"][0];
        assert_eq!(hook["matcher"], "Bash|PowerShell");
        assert_eq!(hook["hooks"][0]["command"], "\"/Apps/Lo\\$cust \\\"x\\\"/locust-native\" --command-guard");
        assert_eq!(hook["hooks"][0]["timeout"], 15);
    }

    #[test]
    fn codex_gets_the_guard_only_where_no_other_hook_would_load() {
        let root = std::env::temp_dir().join(format!("lcg-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let home = root.join("codex-home");
        let work = root.join("work/project");
        std::fs::create_dir_all(home.join("plugins/cache/openai-bundled/browser/.codex-plugin")).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(home.join("config.toml"), "model = \"x\"\n[mcp_servers.a]\ncommand = \"a\"\n").unwrap();
        // Codex's own bundled plugins declare hooks and are skipped.
        std::fs::write(home.join("plugins/cache/openai-bundled/browser/.codex-plugin/plugin.json"), r#"{"hooks":{"Stop":[]}}"#).unwrap();
        assert!(other_codex_hooks(&home, &work).is_empty());
        let v = codex_config(std::path::Path::new("/Apps/locust-native"));
        assert_eq!(v["bypass_hook_trust"], true);
        assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "Bash");
        // A hook in the person's config, an installed plugin's, or a project's .codex above the folder each stop it.
        std::fs::write(home.join("config.toml"), "[hooks]\nPreToolUse = []\n").unwrap();
        assert_eq!(other_codex_hooks(&home, &work).len(), 1);
        std::fs::write(home.join("config.toml"), "model = \"x\"\n").unwrap();
        std::fs::create_dir_all(home.join("plugins/mine/.codex-plugin")).unwrap();
        std::fs::write(home.join("plugins/mine/.codex-plugin/plugin.json"), r#"{"hooks":{"PreToolUse":[{}]}}"#).unwrap();
        assert_eq!(other_codex_hooks(&home, &work).len(), 1);
        std::fs::write(home.join("plugins/mine/.codex-plugin/plugin.json"), r#"{"hooks":{}}"#).unwrap();
        std::fs::create_dir_all(root.join("work/.codex")).unwrap();
        std::fs::write(root.join("work/.codex/hooks.json"), "{}").unwrap();
        assert_eq!(other_codex_hooks(&home, &work).len(), 1);
        std::fs::remove_file(root.join("work/.codex/hooks.json")).unwrap();
        // The usual way to write one, and the other ways TOML takes the name.
        for text in ["[[hooks.PreToolUse]]\nmatcher = \"Bash\"\n", "[['hooks'.Stop]]\n", "['hooks']\n", "'hooks'.Stop = []\n"] {
            std::fs::write(home.join("config.toml"), text).unwrap();
            assert_eq!(other_codex_hooks(&home, &work).len(), 1, "{text}");
        }
        std::fs::write(home.join("config.toml"), "model = \"x\"\nwebhooks = 1\n[[mcp_hooks]]\n").unwrap();
        assert!(other_codex_hooks(&home, &work).is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            // A hooks file, a config and a plugin's folder that are links are read as what they lead to.
            std::fs::create_dir_all(root.join("dotfiles/plugin")).unwrap();
            std::fs::write(root.join("dotfiles/hooks.json"), "{}").unwrap();
            std::fs::write(root.join("dotfiles/codex.toml"), "[[hooks.Stop]]\n").unwrap();
            std::fs::write(root.join("dotfiles/plugin/hooks.json"), "{}").unwrap();
            let kept = home.join("plugins/linked");
            for (from, to) in [("hooks.json", home.join("hooks.json")), ("codex.toml", root.join("work/.codex/config.toml")), ("plugin", kept.clone())] {
                symlink(root.join("dotfiles").join(from), &to).unwrap();
                assert_eq!(other_codex_hooks(&home, &work).len(), 1, "{from}");
                std::fs::remove_file(&to).unwrap();
            }
            // A link round to where it is ends, and one that leads nowhere is not taken for harmless.
            symlink(home.join("plugins"), &kept).unwrap();
            assert!(other_codex_hooks(&home, &work).is_empty());
            symlink(root.join("gone.json"), home.join("hooks.json")).unwrap();
            assert_eq!(other_codex_hooks(&home, &work).len(), 1);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn copilot_gets_a_plugin_whose_hook_cannot_fail() {
        let root = std::env::temp_dir().join(format!("lcp-guard-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let fixture=if cfg!(windows){r"C:\Apps\locust-native.exe"}else{"/Apps/locust-native"};
        let plugin = write_copilot_plugin(&root, std::path::Path::new(fixture)).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{plugin}/.claude-plugin/plugin.json")).unwrap()).unwrap();
        assert_eq!(manifest["name"], "locust-command-guard");
        let hooks: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{plugin}/hooks/hooks.json")).unwrap()).unwrap();
        assert_eq!(hooks["hooks"]["PreToolUse"][0]["matcher"], "Bash|PowerShell");
        #[cfg(not(windows))]
        assert_eq!(hooks["hooks"]["PreToolUse"][0]["hooks"][0]["command"], format!("LOCUST_GUARD_PARENT={} \"/Apps/locust-native\" --command-guard || true", std::process::id()));
        #[cfg(windows)]
        assert_eq!(hooks["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
            format!("try {{ $env:LOCUST_GUARD_PARENT='{}'; & 'C:/Apps/locust-native.exe' '--command-guard' }} catch {{}}; exit 0",std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn codex_guard_names_it_elsewhere_as_claude_code_does() {
        let exe = std::path::Path::new(if cfg!(windows){r"C:\Apps\Locust.exe"}else{"/Applications/Locust.app/Contents/MacOS/Locust"});
        let codex = codex_config(exe);
        let claude: serde_json::Value = serde_json::from_str(&claude_settings(exe)).unwrap();
        #[cfg(not(windows))]
        assert_eq!(
            codex["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
            claude["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
        );
        // Claude's Git Bash and Codex's PowerShell are intentionally distinct on Windows.
        #[cfg(windows)]
        {
            assert_eq!(codex["hooks"]["PreToolUse"][0]["hooks"][0]["command"],"& 'C:/Apps/Locust.exe' '--command-guard'");
            assert_eq!(claude["hooks"]["PreToolUse"][0]["hooks"][0]["command"],r#""C:/Apps/Locust.exe" --command-guard"#);
        }
    }

    // apps/desktop/src/main/a-codex-teammate-is-guarded-too.test.ts:113
    // case: finds none where there are none, and none in what Codex ships itself or never installed
    #[test]
    fn codex_guard_finds_none_where_there_are_none_or_bundled_or_uninstalled() {
        let root = std::env::temp_dir().join(format!("lcg-none-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let home = root.join(".codex");
        let work = root.join("work/pebble");
        std::fs::create_dir_all(home.join("plugins/cache/openai-bundled/browser/1.0/.codex-plugin")).unwrap();
        std::fs::create_dir_all(home.join("plugins/.remote-plugin-install-staging/bundle/.codex-plugin")).unwrap();
        std::fs::create_dir_all(home.join(".tmp/marketplaces/x/plugins/y/hooks")).unwrap();
        std::fs::create_dir_all(home.join("plugins/cache/claude-plugins-official/code-review/1.0/.claude-plugin")).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(
            home.join("config.toml"),
            "model = \"gpt-6-sol\"\nnotify = [\"hooks-are-not-this\"]\n[plugins.\"browser@openai-bundled\"]\nenabled = true\n",
        )
        .unwrap();
        std::fs::write(
            home.join("plugins/cache/openai-bundled/browser/1.0/.codex-plugin/plugin.json"),
            r#"{"name":"browser","hooks":{"Interrupt":[{"hooks":[{"type":"mcp_tool"}]}]}}"#,
        )
        .unwrap();
        std::fs::write(
            home.join("plugins/.remote-plugin-install-staging/bundle/.codex-plugin/plugin.json"),
            r#"{"hooks":{"PreToolUse":[]}}"#,
        )
        .unwrap();
        std::fs::write(home.join(".tmp/marketplaces/x/plugins/y/hooks/hooks.json"), "{}").unwrap();
        std::fs::write(
            home.join("plugins/cache/claude-plugins-official/code-review/1.0/.claude-plugin/plugin.json"),
            r#"{"name":"code-review"}"#,
        )
        .unwrap();
        assert!(other_codex_hooks(&home, &work).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn codex_guard_finds_the_persons_own_a_plugins_and_a_projects_in_or_above() {
        let cases: &[(&str, &str, &str)] = &[
            ("config", "home:config.toml", "model = \"x\"\n[hooks]\nPreToolUse = []\n"),
            ("config, dotted", "home:config.toml", "hooks.windows_managed_dir = \"C:/managed\"\n"),
            ("hooks.json", "home:hooks.json", "{}"),
            ("a plugin's hooks.json", "home:plugins/cache/someone/helper/1.0/hooks/hooks.json", "{}"),
            ("a plugin that declares hooks", "home:plugins/cache/someone/helper/1.0/.claude-plugin/plugin.json", r#"{"hooks":"./hooks.json"}"#),
            ("the project's", "work:.codex/hooks.json", "{}"),
            ("a project above it", "work:../.codex/config.toml", "[hooks]\n"),
        ];
        for (what, rel, text) in cases {
            let root = std::env::temp_dir().join(format!("lcg-hit-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
            let home = root.join(".codex");
            let work = root.join("work/pebble");
            std::fs::create_dir_all(&home).unwrap();
            std::fs::create_dir_all(&work).unwrap();
            let path = if let Some(r) = rel.strip_prefix("home:") {
                home.join(r)
            } else {
                work.join(rel.strip_prefix("work:").unwrap())
            };
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            assert_eq!(other_codex_hooks(&home, &work).len(), 1, "{what}");
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    // `claude_settings` is Claude Code's line without the process it names; a run's own line and Copilot's both name
    // Locust's (command-guard.ts:32,84).
    #[test]
    fn copilot_guard_names_it_elsewhere_as_claude_code_does_and_never_fails() {
        let exe = std::path::Path::new(if cfg!(windows){r"C:\Apps\Locust.exe"}else{"/Applications/Locust.app/Contents/MacOS/Locust"});
        let claude: serde_json::Value = serde_json::from_str(&claude_settings(exe)).unwrap();
        let copilot: serde_json::Value = serde_json::from_str(&copilot_hooks(exe)).unwrap();
        #[cfg(not(windows))]
        assert_eq!(
            copilot["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap(),
            format!("LOCUST_GUARD_PARENT={} {} || true", std::process::id(), claude["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap())
        );
        #[cfg(windows)]
        {
            assert_eq!(claude["hooks"]["PreToolUse"][0]["hooks"][0]["command"],r#""C:/Apps/Locust.exe" --command-guard"#);
            assert_eq!(copilot["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap(),
                format!("try {{ $env:LOCUST_GUARD_PARENT='{}'; & 'C:/Apps/Locust.exe' '--command-guard' }} catch {{}}; exit 0",std::process::id()));
        }
    }

    // case: is written where Copilot reads a Claude-format plugin: its manifest, and hooks/hooks.json beside it
    #[test]
    fn copilot_guard_writes_manifest_and_hooks_beside_it() {
        let root = std::env::temp_dir().join(format!("lcp-b19-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let exe = std::path::Path::new("/Applications/Locust.app/Contents/MacOS/Locust");
        let plugin = write_copilot_plugin(&root, exe).unwrap();
        assert_eq!(plugin, root.join("copilot-command-guard").to_string_lossy());
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{plugin}/.claude-plugin/plugin.json")).unwrap()).unwrap();
        assert_eq!(manifest["name"], "locust-command-guard");
        assert_eq!(
            std::fs::read_to_string(format!("{plugin}/hooks/hooks.json")).unwrap(),
            copilot_hooks(exe)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[path = "command_guard_log_tests.rs"]
mod log_tests;

#[cfg(test)]
#[path = "command_guard_browser_tests.rs"]
mod browser_tests;

#[cfg(test)]
#[path = "command_guard_by_id_tests.rs"]
mod by_id_tests;
