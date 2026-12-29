//! A steps line in words (missionView.ts `stepsLine`): what a stretch of steps did, counted by kind ("ran 3 commands,
//! read 2 files"), a thought's headline in place of all of it (0.492, 0.610), and the amber outcomes behind it.
//!
//! Actual normalized ledger events retain the typed ActivityDetail projection
//! of missionView.ts:3092–3101,3442–3468,3525–3557. Older synthetic Item
//! fixtures without an event retain the legacy display fallback.
use crate::ledger::{Item, Status};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub key: &'static str,
    pub text: String,
    pub amber: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepsLine {
    pub segments: Vec<Segment>,
    /// The sentence in shorter forms, each shorter than the last, for a row too narrow for it (0.604).
    pub shorter: Vec<String>,
    /// The whole sentence with every name whole, for the hover.
    pub title: String,
}

impl StepsLine {
    /// The segments as one line, joined as the window draws them.
    pub fn text(&self) -> String {
        self.segments.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" · ")
    }
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a fixed pattern"))
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max { format!("{}\u{2026}", text.chars().take(max - 1).collect::<String>()) } else { text.to_owned() }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn pluralize(count: usize, singular: &str) -> String {
    format!("{count} {singular}{}", if count == 1 { "" } else { "s" })
}

fn times(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// "Run the tests" -> "run the tests", keeping a word that is capitalised on its own (`README`).
fn lower_first(text: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    if re(&R, r"^[A-Z][a-z]").is_match(text) {
        let mut chars = text.chars();
        chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default()
    } else {
        text.to_owned()
    }
}

fn last_part(path: &str) -> Option<String> {
    path.split(['/', '\\']).rfind(|p| !p.is_empty()).map(str::to_owned)
}

/// The line that names a command: its first, past the set-up in front of it. Electron starts at the command's first
/// character, so a Codex command read "ran export CARGO_TARGET_DIR=…" (docs: known differences, 29 Dec).
pub(crate) fn first_line(command: &str) -> String {
    let command = crate::shell_words::displayed_command(command);
    crate::shell_words::without_setup(&command).lines().next().unwrap_or("").trim().to_owned()
}

/// A model's phrase in place of a command ("Running the tests").
pub(crate) fn is_a_phrase(line: &str) -> bool {
    static ING: OnceLock<Regex> = OnceLock::new();
    re(&ING, r"^[A-Z][a-z]+ing\b").is_match(line)
}

/// The program whose script a long line carries (`python3 -c "…"`), said in its place.
pub(crate) fn script_in_line(line: &str) -> Option<String> {
    static INLINE: OnceLock<Regex> = OnceLock::new();
    if line.chars().count() <= 40 || !re(&INLINE, r#"\s-(?:e|c|-eval|-command|Command)\s+["'`]"#).is_match(line) {
        return None;
    }
    let head = command_head(line);
    Some(head.strip_suffix(".exe").or_else(|| head.strip_suffix(".EXE")).unwrap_or(&head).to_owned())
}

/// The word that says what a command is: its first, past any `cd <folder> &&` in front of it (`commandHead`).
pub fn command_head(name: &str) -> String {
    static HOP: OnceLock<Regex> = OnceLock::new();
    let hop = re(&HOP, r#"(?i)^(?:cd|pushd|chdir|set-location|sl)\s+(?:"[^"]*"|'[^']*'|\S+)\s*(?:&&|;)\s*"#);
    let mut line = first_line(name);
    while let Some(found) = hop.find(&line) {
        line = line[found.end()..].to_owned();
    }
    line.split_whitespace().next().unwrap_or("").to_owned()
}

/// What a command only looks at, from its first word (`commandLooksAt`). One that writes or removes something anywhere in
/// it looks at nothing: Electron says "read notes.md" of `cat > notes.md`, and "listed a folder" of `ls; rm notes.md`.
pub fn command_looks_at(command: &str) -> Option<&'static str> {
    looks_at_by_its_first_word(command).filter(|_| !crate::shell_words::writes_a_file(&crate::shell_words::displayed_command(command)))
}

fn looks_at_by_its_first_word(command: &str) -> Option<&'static str> {
    static FILES: OnceLock<Regex> = OnceLock::new();
    let head = command_head(command).to_lowercase();
    let head = head.strip_suffix(".exe").unwrap_or(&head);
    if ["cat", "head", "tail", "less", "more", "type", "get-content", "gc", "bat", "nl", "sed"].contains(&head) {
        return Some("read");
    }
    if head == "rg" && re(&FILES, r"\s--files\b").is_match(command) {
        return Some("list");
    }
    if ["rg", "grep", "egrep", "fgrep", "findstr", "select-string", "sls", "ag", "ack"].contains(&head) {
        return Some("search");
    }
    static ACTS: OnceLock<Regex> = OnceLock::new();
    let acts = head == "find" && re(&ACTS, r"\s-(?:delete|exec|execdir|ok|okdir|fprint0?|fprintf|fls)\b").is_match(&first_line(command));
    (!acts && ["ls", "dir", "tree", "find", "fd", "get-childitem", "gci", "ll", "la"].contains(&head)).then_some("list")
}

/// What a tool other than a command did, by the runtime's own name for it (`toolLooksAt`).
pub(crate) fn tool_looks_at(tool: &str) -> Option<&'static str> {
    static WEB: OnceLock<Regex> = OnceLock::new();
    static FETCH: OnceLock<Regex> = OnceLock::new();
    static PLAN: OnceLock<Regex> = OnceLock::new();
    static WAIT: OnceLock<Regex> = OnceLock::new();
    static LIST: OnceLock<Regex> = OnceLock::new();
    static GLOB: OnceLock<Regex> = OnceLock::new();
    static SEARCH: OnceLock<Regex> = OnceLock::new();
    static READ: OnceLock<Regex> = OnceLock::new();
    let name = tool.to_lowercase();
    let name = name.as_str();
    if re(&WEB, r"web_?search|search_?web").is_match(name) {
        Some("web")
    } else if re(&FETCH, r"fetch|read_?url|url_?content|browser").is_match(name) {
        Some("fetch")
    } else if re(&PLAN, r"todo|update_?plan|task_?boundary").is_match(name) {
        Some("plan")
    } else if name == "manage_task" || name == "schedule" {
        Some("wait")
    } else if name.contains("repl") {
        Some("code")
    } else if re(&WAIT, r"^(await|wait|await_?shell)$").is_match(name) {
        Some("wait")
    } else if re(&LIST, r"^(ls|list|list_?dir|list_?directory|listdir|dir)$").is_match(name) {
        Some("list")
    } else if re(&GLOB, r"^glob$|glob_?tool|find_?by_?name|file_?search").is_match(name) {
        Some("glob")
    } else if re(&SEARCH, r"grep|glob|search|find|codebase|semsearch|ripgrep").is_match(name) {
        Some("search")
    } else if re(&READ, r"^(read|read_?file|readfile|view|view_?file|open_?file|notebook_?read|cat|readtoolcall)$").is_match(name) {
        Some("read")
    } else {
        None
    }
}

fn path_word(word: &str) -> String {
    word.trim_start_matches(['"', '\'']).trim_end_matches(['"', '\'', ',', ';']).to_owned()
}

fn is_line_range(word: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^\d+,\d+p?").is_match(word)
}

fn segments(line: &str, pipe_too: bool) -> Vec<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let split = re(&R, r"\|\||&&|;");
    split
        .split(line)
        .map(|part| if pipe_too { part.split('|').next().unwrap_or("").to_owned() } else { part.to_owned() })
        .collect()
}

/// The files a reading command names, by their own names: `cat README.md LOCUST.md` reads both (`commandTargets`).
fn command_targets(command: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for segment in segments(&first_line(command), true) {
        if command_looks_at(segment.trim()) != Some("read") {
            continue;
        }
        for word in segment.split_whitespace().skip(1).map(path_word) {
            let keep = word.chars().count() > 1
                && !word.starts_with('-')
                && word.contains(['.', '/', '\\'])
                && !word.ends_with(['/', '\\'])
                && !is_line_range(&word);
            if let Some(name) = keep.then(|| last_part(&word)).flatten()
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
    }
    names
}

fn first_command(command: &str) -> String {
    segments(&first_line(command), true).into_iter().next().unwrap_or_default()
}

/// The last path-looking word of the first command, as its file name (`commandTarget`).
pub(crate) fn command_target(command: &str) -> Option<String> {
    let first = first_command(command);
    let last = first
        .split_whitespace()
        .skip(1)
        .map(path_word)
        .filter(|w| w.chars().count() > 1 && !w.starts_with('-') && w.contains(['.', '/', '\\']) && !is_line_range(w))
        .last()?;
    last_part(&last)
}

/// What a search command looked for: its first word that is not a flag (`commandPattern`).
pub(crate) fn command_pattern(command: &str) -> Option<String> {
    let first = first_command(command);
    let word = first.split_whitespace().skip(1).find(|w| !w.starts_with('-') && w.chars().any(|c| c.is_ascii_alphanumeric()))?;
    let bare = word.trim_matches(['"', '\'']);
    (!bare.is_empty()).then(|| bare.to_owned())
}

/// A file name longer than the row can hold, cut in the middle with its extension kept (`shortName`, 0.604).
pub fn short_name(name: &str) -> String {
    static EXT: OnceLock<Regex> = OnceLock::new();
    let max = 34;
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max {
        return name.to_owned();
    }
    let extension = re(&EXT, r"(?:\.[A-Za-z0-9]{1,8}){1,2}$").find(name).map_or("", |m| m.as_str());
    let stem: Vec<char> = chars[..chars.len() - extension.chars().count()].to_vec();
    let room = 6usize.max(max.saturating_sub(extension.chars().count() + 1));
    let head = (room as f64 * 0.64).ceil() as usize;
    let tail = room - head;
    let start: String = stem.iter().take(head).collect();
    let end: String = if tail > 0 { stem[stem.len().saturating_sub(tail)..].iter().collect() } else { String::new() };
    format!("{start}\u{2026}{end}{extension}")
}

/// Locust's git tool, for a run with no shell (`gitToolCommand`): `locust_git_diff` is `git diff`.
fn git_tool_command(tool: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let found = re(&R, r"(?i)^locust_git_(status|diff|log|show|blame|branches)$").captures(tool.trim())?;
    let command = found[1].to_lowercase();
    Some(format!("git {}", if command == "branches" { "branch" } else { &command }))
}

/// A runtime's own tool names said as words while the call is open (`TOOL_WORDS`' `doing`): the live line's
/// "Generating an image" where it read "Using imageGeneration" (0.610).
pub fn tool_doing(tool: &str) -> Option<String> {
    static IMAGE: OnceLock<Regex> = OnceLock::new();
    let tool = tool.trim();
    if re(&IMAGE, r"(?i)^(image_?generation|image_?gen|generate_?image)$").is_match(tool) {
        return Some("Generating an image".into());
    }
    if tool.eq_ignore_ascii_case("invalid") {
        return Some("Making a tool call".into());
    }
    git_tool_command(tool).map(|git| format!("Running {git}"))
}

/// A runtime's own tool names said as words (`TOOL_WORDS`' `did`).
pub fn tool_did(tool: &str, count: usize) -> Option<String> {
    static IMAGE: OnceLock<Regex> = OnceLock::new();
    let tool = tool.trim();
    if re(&IMAGE, r"(?i)^(image_?generation|image_?gen|generate_?image)$").is_match(tool) {
        return Some(if count == 1 { "made an image".into() } else { format!("made {count} images") });
    }
    if tool.eq_ignore_ascii_case("invalid") {
        return Some(if count == 1 { "made a tool call that did not work".into() } else { format!("made {count} tool calls that did not work") });
    }
    git_tool_command(tool).map(|git| if count == 1 { format!("ran {git}") } else { format!("ran {git} {count} times") })
}

/// The skill a Skill call ran (`skillCalled`): None for any other tool, "" when the call named none.
fn skill_called(tool: &str, target: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    (tool.trim().eq_ignore_ascii_case("skill")).then(|| re(&R, r"^(project|personal):").replace(target.trim(), "").into_owned())
}

/// Codex's Windows sandbox never started the command (shared/codex-sandbox.ts): the one check the row uses too.
fn sandbox_did_not_start(output: &str) -> bool {
    crate::codex_failure::sandbox_did_not_start(Some(output))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Reasoning,
    Shell,
    Helper,
    Edit,
    Tool,
}

/// The part of ActivityDetail a step's own event establishes, independently
/// of the ledger's other tool facts. In particular a completion cannot
/// silently rename a tool or replace an already reported target/title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedTool {
    pub kind:Kind,
    pub name:String,
    pub tool:String,
    pub title:Option<String>,
    pub failed:bool,
    /// A call that reaches past this computer's files, by its name or by what the agent says it is: Codex names a
    /// connector's call `tickets.create_issue`, which no name tells from an ordinary tool.
    pub connector:bool,
}
impl RecordedTool{
    pub(crate) fn started(payload:&serde_json::Value,name:&str)->Self{
        let command=payload["command"].as_str();
        let kind=if crate::mission_export::is_shell_tool(name,payload["toolKind"].as_str()){
            if command.is_some_and(crate::mission_export::is_edit_command){Kind::Edit}else{Kind::Shell}
        }else if crate::static_regex!(r"(?i)^(task|agent|subagent|spawn_agent|subagent:[A-Za-z0-9_]+)$").is_match(name){
            Kind::Helper
        }else if crate::mission_export::edit_tool_name(name){Kind::Edit}else{Kind::Tool};
        let connector=crate::mcp_names::mcp_tool_parts(name);
        let is_connector=connector.is_some();
        let target=connector.as_ref().map(|c|c.tool.clone()).or_else(||command.map(crate::shell_words::without_shell_wrapper)).unwrap_or_else(||name.into());
        Self{kind,name:crate::ledger::scrub(&target),tool:connector.map(|c|crate::ledger::scrub(&c.server)).unwrap_or_else(||name.into()),
            title:payload["title"].as_str().filter(|s|!s.is_empty()).map(crate::ledger::scrub),failed:false,
            connector:is_connector||crate::mcp_names::is_bare_connector_tool(name)||matches!(payload["toolKind"].as_str(),Some("mcpToolCall"|"dynamicToolCall"))}
    }
    pub(crate) fn completed(&mut self,payload:&serde_json::Value,failed:bool){
        self.failed=failed;
        if payload.get("patch").is_some(){self.kind=Kind::Edit;}
        if self.name==self.tool&&let Some(command)=payload["command"].as_str(){self.name=crate::ledger::scrub(command);}
        if self.title.is_none(){self.title=payload["title"].as_str().filter(|s|!s.is_empty()).map(crate::ledger::scrub);}
    }
}

/// Legacy synthetic items have no typed event. Do not infer an actual
/// recorded tool's kind from its label, or a completion's shorthand.
pub fn kind_of(name:&str,detail:&crate::ledger::ToolDetail)->Kind{
    if let Some(recorded)=&detail.recorded_step{return recorded.kind;}
    if name=="file_change"||crate::mission_export::edit_tool_name(name)||(crate::command_outcomes::is_shell(name)&&crate::mission_export::is_edit_command(&detail.arguments)){
        Kind::Edit
    }else if crate::command_outcomes::is_shell(name){Kind::Shell}
    else if detail.helper{Kind::Helper}else{Kind::Tool}
}

struct Detail<'a> {
    item: &'a Item,
    kind: Kind,
    name: String,
    target: Option<&'a str>,
    tool: &'a str,
    title: Option<String>,
    settled: bool,
    failed: bool,
    exit_code: Option<i64>,
    output: &'a str,
    background: bool,
    background_ended: &'a str,
    status: &'a str,
    duration_ms: u64,
}

/// How much of a call the ledger keeps as its one-line summary (ledger.rs `one_line`).
const SUMMARY_CAP: usize = 240;

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn detail_of(item: &Item) -> Option<Detail<'_>> {
    match item {
        Item::Thought { text, duration_ms, .. } => Some(Detail {
            item,
            kind: Kind::Reasoning,
            name: String::new(),
            target: None,
            tool: "",
            title: None,
            settled: true,
            failed: false,
            exit_code: None,
            output: text,
            background: false,
            background_ended: "",
            status: "",
            duration_ms: duration_ms.unwrap_or(0),
        }),
        Item::Tool { name, status, summary, detail } => {
            let arguments = (!detail.arguments.is_empty() && !detail.arguments.starts_with(['{', '['])).then_some(detail.arguments.as_str());
            let target = arguments.or_else(|| (!summary.is_empty()).then_some(summary.as_str()));
            let kind = kind_of(name,detail);
            // A title only when the runtime sent one (missionView.ts:3393). With none, the ledger's summary is the command
            // on one line cut at SUMMARY_CAP characters (ledger.rs `one_line`), so a long command's cut summary is that
            // command, not a title to say in its place, capitalised and whole.
            let title = (kind == Kind::Shell && !summary.is_empty() && arguments.is_some_and(|a| {
                let (whole, said) = (one_line(a), one_line(summary));
                whole != said && whole.chars().take(SUMMARY_CAP).collect::<String>() != said
            }))
                .then(|| summary.clone());
            let recorded=detail.recorded_step.as_ref();
            let target=recorded.map_or(target,|r|(r.name!=r.tool).then_some(r.name.as_str()));
            Some(Detail {
                item,
                kind,
                name: recorded.map_or_else(||target.unwrap_or(name).to_owned(),|r|r.name.clone()),
                target,
                tool: recorded.map_or(name.as_str(),|r|r.tool.as_str()),
                title: recorded.map_or(title,|r|r.title.clone()),
                settled: *status != Status::Running,
                failed: recorded.map_or(*status==Status::Failed,|r|r.failed),
                exit_code: detail.exit_code,
                output: &detail.output,
                background: detail.background,
                background_ended: &detail.background_ended,
                status: &detail.runtime_status,
                duration_ms: detail.duration_ms.unwrap_or(0),
            })
        }
        _ => None,
    }
}

#[derive(Default)]
struct Held {
    count: usize,
    names: Vec<String>,
}

thread_local! {
    static STEPS_LINES_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times [`steps_line`] ran on this thread: tests read it before and after a build, as `net_entries_made`.
pub fn steps_lines_made() -> usize {
    STEPS_LINES_MADE.with(std::cell::Cell::get)
}

/// A steps line's words for its thoughts and calls (`stepsLine`). `open` drops a lone thought's preview: its words are
/// underneath (0.594).
pub fn steps_line(items: &[Item], finished: bool, workspace: Option<&str>, open: bool) -> StepsLine {
    STEPS_LINES_MADE.with(|made| made.set(made.get() + 1));
    static NAMED_SEARCH: OnceLock<Regex> = OnceLock::new();
    static EVERY: OnceLock<Regex> = OnceLock::new();
    let details: Vec<Detail> = items.iter().filter_map(detail_of).collect();
    let mut phrases: Vec<(&'static str, Held)> = Vec::new();
    let mut note = |kind: &'static str, name: Option<String>| {
        let at = phrases.iter().position(|(k, _)| *k == kind).unwrap_or_else(|| {
            phrases.push((kind, Held::default()));
            phrases.len() - 1
        });
        let held = &mut phrases[at].1;
        held.count += 1;
        if let Some(name) = name.filter(|n| !n.is_empty())
            && !held.names.contains(&name)
        {
            held.names.push(name);
        }
    };
    let file_name = |path: &str| -> Option<String> {
        let relative = crate::path_words::relative_path(path, workspace);
        let bare = relative.trim().trim_matches(['"', '\'']);
        if bare.is_empty() || (bare.contains(char::is_whitespace) && !bare.contains(['/', '\\'])) || !bare.contains(['.', '/', '\\']) {
            return None;
        }
        last_part(bare)
    };
    let (mut failed, mut sandbox_failed, mut refused, mut declined, mut silent, mut working) = (0, 0, 0, 0, 0, 0);
    let (mut thought_ms, mut thoughts) = (0u64, 0usize);
    let mut headline: Option<String> = None;
    let mut thought_text: Option<&str> = None;
    for detail in &details {
        if detail.status == "refused" {
            refused += 1;
            continue;
        }
        if detail.status == "declined" {
            declined += 1;
            continue;
        }
        if finished && !detail.settled && !detail.failed {
            silent += 1;
        }
        if detail.background && detail.settled && !detail.failed {
            if detail.background_ended == "failed" {
                failed += 1;
            } else if detail.background_ended.is_empty() {
                if finished { silent += 1 } else { working += 1 }
            }
        }
        match detail.kind {
            Kind::Reasoning => {
                thoughts += 1;
                thought_ms += detail.duration_ms;
                if headline.is_none() {
                    headline = crate::thread_words::thought_headline(detail.output);
                }
                if !detail.output.trim().is_empty() && thought_text.is_none() {
                    thought_text = Some(detail.output);
                }
            }
            Kind::Shell => {
                if detail.failed || detail.exit_code.is_some_and(|c| c != 0) {
                    failed += 1;
                }
                if detail.failed && sandbox_did_not_start(detail.output) {
                    sandbox_failed += 1;
                }
                let looked = command_looks_at(&detail.name);
                let targets = command_targets(&detail.name);
                let pattern = command_pattern(&detail.name);
                if looked == Some("read") && targets.len() > 1 {
                    for name in targets {
                        note("read", Some(name));
                    }
                } else if looked == Some("search") && pattern.as_deref().is_some_and(|p| p.contains(['/', '\\'])) {
                    note("searchedIn", pattern.as_deref().and_then(last_part));
                } else if let Some(looked) = looked {
                    let name = match looked {
                        "read" => command_target(&detail.name),
                        "search" => pattern,
                        _ => None,
                    };
                    note(looked, name);
                } else {
                    note("command", Some(detail.title.clone().unwrap_or_else(|| command_head(&detail.name))));
                }
            }
            Kind::Helper => {
                if detail.failed {
                    failed += 1;
                }
                note("helper", Some(detail.name.clone()));
            }
            Kind::Edit => {
                if detail.failed {
                    failed += 1;
                    continue;
                }
                let files = crate::activity_entries::files(detail.item);
                if files.is_empty() {
                    let paths = crate::activity_summary::unreported_paths(detail.item);
                    if paths.is_empty() {
                        // missionView.ts:2402–2409, 2475–2477 count distinct reported names, not tool IDs.
                        // An edit without a target still contributes an edit, but not a claimed filename.
                        let named = detail.target.filter(|path| !path.trim().is_empty())
                            .map(|path| file_name(path).unwrap_or_else(|| path.to_owned()));
                        note("edited", named);
                    } else {
                        for path in paths {
                            note("edited", Some(file_name(&path).unwrap_or(path)));
                        }
                    }
                } else {
                    for entry in files {
                        let kind = match entry.file.status.as_str() {
                            "ADDED" => "created",
                            "DELETED" => "deleted",
                            _ => "edited",
                        };
                        note(kind, Some(file_name(&entry.file.path).unwrap_or(entry.file.path.clone())));
                    }
                }
            }
            Kind::Tool => {
                if detail.failed {
                    failed += 1;
                }
                let skill_target = if detail.tool == detail.name { "" } else { detail.name.as_str() };
                if let Some(skill) = skill_called(detail.tool, skill_target) {
                    note("skill", Some(skill));
                    continue;
                }
                if let Some(git) = git_tool_command(detail.tool) {
                    note("git", Some(git));
                    continue;
                }
                match tool_looks_at(detail.tool) {
                    Some(looked) => {
                        let searched_in = (looked == "search" && detail.name.contains(['/', '\\'])).then(|| file_name(&detail.name)).flatten();
                        let kind = if searched_in.is_some() { "searchedIn" } else { looked };
                        let name = match looked {
                            "read" | "list" => file_name(&detail.name),
                            "glob" => Some(detail.name.clone()),
                            "code" => Some(detail.tool.to_owned()),
                            _ => searched_in.or_else(|| {
                                (looked == "search" && !re(&NAMED_SEARCH, r"\s{2}|^[A-Z][a-z]+ing\b").is_match(&detail.name)).then(|| detail.name.clone())
                            }),
                        };
                        note(kind, name);
                    }
                    None => note("tool", Some(detail.tool.to_owned())),
                }
            }
        }
    }
    let one = |held: &Held| (held.count == 1).then(|| held.names.first().cloned()).flatten();
    let (mut words, mut briefs, mut longs): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let mut word = |full: String, brief: Option<String>, long: Option<String>| {
        briefs.push(brief.unwrap_or_else(|| full.clone()));
        longs.push(long.unwrap_or_else(|| full.clone()));
        words.push(full);
    };
    let files = |held: &Held| {
        if held.names.len() > 1 {
            format!("read {}", pluralize(held.names.len(), "file"))
        } else if held.count == 1 {
            "read a file".to_owned()
        } else {
            format!("read {}", pluralize(held.count, "file"))
        }
    };
    let searches = |held: &Held| if held.count == 1 { "ran a search".to_owned() } else { format!("ran {}", times(held.count, "search", "searches")) };
    for (kind, held) in &phrases {
        let named = one(held);
        let n = held.count;
        match *kind {
            "read" => word(
                named.as_ref().map_or_else(|| files(held), |n| format!("read {}", short_name(n))),
                Some(files(held)),
                Some(named.as_ref().map_or_else(|| files(held), |n| format!("read {n}"))),
            ),
            "search" => word(
                if n == 1 { named.as_ref().map_or_else(|| "searched the files".into(), |p| format!("searched for {}", clip(p, 32))) } else { format!("ran {}", times(n, "search", "searches")) },
                Some(searches(held)),
                None,
            ),
            "code" => {
                let language = if held.names.iter().all(|n| n.to_lowercase().contains("node") || n.to_lowercase().contains("js")) {
                    "JavaScript"
                } else if { let all = held.names.join(" ").to_lowercase(); all.contains("python") || all.contains("py") } {
                    "Python"
                } else {
                    "code"
                };
                word(if n == 1 { format!("ran {language}") } else { format!("ran {language} {n} times") }, None, None);
            }
            "glob" => word(
                if n > 1 {
                    format!("listed files {n} times")
                } else {
                    match &named {
                        Some(p) if !re(&EVERY, r"^(\*\*[\\/])?\*(\.\*)?$").is_match(p) => format!("listed files matching {}", clip(p, 28)),
                        _ => "listed every file".into(),
                    }
                },
                Some(if n > 1 { format!("listed files {n} times") } else { "listed files".into() }),
                None,
            ),
            "searchedIn" => {
                let many = format!("ran {}", times(n, "search", "searches"));
                word(
                    named.as_ref().filter(|_| n == 1).map_or_else(|| many.clone(), |p| format!("searched {}", short_name(p))),
                    Some(searches(held)),
                    Some(named.as_ref().filter(|_| n == 1).map_or(many.clone(), |p| format!("searched {p}"))),
                );
            }
            "wait" => word(if n == 1 { "waited for a command".into() } else { format!("waited {n} times") }, None, None),
            "list" => {
                let many = format!("listed {}", pluralize(n, "folder"));
                let brief = if n == 1 { "listed a folder".to_owned() } else { many.clone() };
                word(
                    if n == 1 { named.as_ref().map_or_else(|| "listed a folder".into(), |p| format!("listed {}", short_name(p))) } else { many.clone() },
                    Some(brief),
                    Some(if n == 1 { named.as_ref().map_or_else(|| "listed a folder".into(), |p| format!("listed {p}")) } else { many }),
                );
            }
            "web" => word(if n == 1 { "searched the web".into() } else { format!("searched the web {n} times") }, None, None),
            "fetch" => word(if n == 1 { "fetched a page".into() } else { format!("fetched {}", pluralize(n, "page")) }, None, None),
            "plan" => word("updated the plan".into(), None, None),
            "skill" => {
                let only = (held.names.len() == 1).then(|| held.names[0].clone());
                let again = if n == 1 { String::new() } else { format!(" {n} times") };
                let many = format!("used {}", pluralize(held.names.len().max(1), "skill"));
                word(
                    only.as_ref().map_or_else(|| many.clone(), |s| format!("used the {} skill{again}", clip(s, 32))),
                    Some(if n == 1 { "used a skill".into() } else if only.is_some() { format!("used a skill{again}") } else { many.clone() }),
                    Some(only.as_ref().map_or(many.clone(), |s| format!("used the {s} skill{again}"))),
                );
            }
            "helper" => word(
                if n == 1 { format!("asked a helper{}", named.as_ref().map_or_else(String::new, |h| format!(": {}", clip(h, 48)))) } else { format!("asked {}", pluralize(n, "helper")) },
                Some(if n == 1 { "asked a helper".into() } else { format!("asked {}", pluralize(n, "helper")) }),
                None,
            ),
            "git" => {
                let commands: Vec<String> = held.names.iter().map(|n| n.strip_prefix("git ").unwrap_or(n).to_owned()).collect();
                let brief = if n == 1 { "ran git".to_owned() } else { format!("ran git {n} times") };
                let full = match commands.len() {
                    1 if n == 1 => format!("ran git {}", commands[0]),
                    1 => format!("ran git {} {n} times", commands[0]),
                    2 | 3 => format!("ran git {} and {}", commands[..commands.len() - 1].join(", "), commands[commands.len() - 1]),
                    _ => brief.clone(),
                };
                word(full, Some(brief), None);
            }
            "created" | "edited" | "deleted" => {
                let many = format!("{kind} {}", pluralize(held.names.len().max(1), "file"));
                // missionView.ts:3441–3447,512–523 and 2475–2477: an unreported,
                // pathless edit can still *say* its tool name when it is the only
                // kind of work. Keep that name out of the counted file targets.
                let label = if held.names.len() == 1 {
                    held.names.first().map(String::as_str)
                } else if held.names.is_empty() && *kind == "edited" && phrases.len() == 1 {
                    let mut tools = details.iter().filter(|detail| detail.kind == Kind::Edit && !detail.failed)
                        .map(|detail| detail.tool);
                    tools.next().filter(|first| !first.is_empty() && tools.all(|tool| tool == *first))
                } else {
                    None
                };
                word(
                    label.map_or_else(|| many.clone(), |label| format!("{kind} {}", short_name(label))),
                    Some(if label.is_some() { format!("{kind} a file") } else { many.clone() }),
                    Some(label.map_or(many, |label| format!("{kind} {label}"))),
                );
            }
            "tool" => {
                if let Some(known) = (held.names.len() == 1).then(|| tool_did(&held.names[0], n)).flatten() {
                    word(known, None, None);
                } else if held.names.len() == 1 {
                    let tool = &held.names[0];
                    word(
                        if n == 1 { format!("used {tool}") } else { format!("used {tool} {n} times") },
                        Some(if n == 1 { "used a tool".into() } else { format!("used a tool {n} times") }),
                        None,
                    );
                } else {
                    word(pluralize(n, "other tool call"), None, None);
                }
            }
            "command" => {
                let titled: Vec<&Detail> = details.iter().filter(|d| d.kind == Kind::Shell && command_looks_at(&d.name).is_none()).collect();
                let only = (titled.len() == 1).then(|| titled[0]);
                let first = first_line(only.map_or("", |d| d.name.as_str()));
                let full = if n > 1 {
                    format!("ran {}", pluralize(n, "command"))
                } else if let Some(title) = only.and_then(|d| d.title.as_deref()) {
                    lower_first(title)
                } else if is_a_phrase(&first) {
                    lower_first(&clip(&first, 48))
                } else if first.chars().filter(char::is_ascii_alphabetic).count() < 3 {
                    "ran a script".into()
                } else if let Some(program) = script_in_line(&first) {
                    format!("ran a {program} script")
                } else {
                    format!("ran {}", clip(&first, 40))
                };
                word(full, Some(if n == 1 { "ran a command".into() } else { format!("ran {}", pluralize(n, "command")) }), None);
            }
            _ => {}
        }
    }
    if let Some(headline) = headline {
        words = vec![headline.clone()];
        briefs = vec![headline.clone()];
        longs = vec![headline];
    } else if words.is_empty() && thoughts > 0 {
        let thought = if thought_ms >= 1000 { format!("thought for {}", crate::ledger::duration_text(thought_ms)) } else { "thought".into() };
        let said = (!open).then(|| thought_text.map(one_line)).flatten().filter(|s| !s.is_empty());
        words.push(said.map_or_else(|| thought.clone(), |s| format!("{thought}: {}", clip(&s, 70))));
        briefs.push(thought.clone());
        longs.push(words[0].clone());
    }
    let lone_failed = details.len() == 1 && details[0].kind == Kind::Shell && details[0].title.is_some() && failed == 1 && refused == 0 && declined == 0;
    let sentence = if lone_failed {
        format!("Failed to {}", lower_first(details[0].title.as_deref().unwrap_or("")))
    } else if words.is_empty() {
        pluralize(details.len(), "step")
    } else if words.len() > 1 {
        briefs.join(", ")
    } else {
        words[0].clone()
    };
    let mut segments = vec![Segment { key: "what", text: capital(&sentence), amber: lone_failed }];
    let mut push = |key: &'static str, text: String, amber: bool| segments.push(Segment { key, text, amber });
    if failed > 0 && !lone_failed {
        push("failed", format!("{failed} failed"), true);
    }
    if sandbox_failed > 0 && sandbox_failed == failed {
        push("sandbox", "Codex\u{2019}s sandbox did not start".into(), true);
    }
    if working > 0 {
        push("working", format!("{working} working in the background"), false);
    }
    if silent > 0 {
        push("silent", format!("{silent} did not report"), true);
    }
    if refused > 0 {
        push("refused", format!("{refused} refused"), true);
    }
    if declined > 0 {
        push("declined", format!("{declined} declined"), true);
    }
    let whole = if lone_failed || words.is_empty() { sentence.clone() } else { longs.join(", ") };
    StepsLine { shorter: shorter_forms(&words, &briefs, &sentence, lone_failed), segments, title: capital(&whole) }
}

/// The shorter forms of a steps sentence (`shorterForms`, 0.604): the phrases without their names, then with the last
/// phrases given way to "and N more".
fn shorter_forms(words: &[String], briefs: &[String], sentence: &str, lone_failed: bool) -> Vec<String> {
    if lone_failed || words.is_empty() {
        return Vec::new();
    }
    let len = |s: &str| s.encode_utf16().count();
    let mut shorter: Vec<String> = Vec::new();
    let brief = briefs.join(", ");
    if len(&brief) < len(sentence) {
        shorter.push(capital(&brief));
    }
    for keep in (1..briefs.len()).rev() {
        let text = format!("{} and {} more", briefs[..keep].join(", "), briefs.len() - keep);
        if len(&text) < len(shorter.last().map_or(sentence, String::as_str)) {
            shorter.push(capital(&text));
        }
    }
    shorter
}
