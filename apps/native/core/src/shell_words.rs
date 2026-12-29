//! How a command is written on a row (Electron `missionView.ts` `shellCommandText`, `railLabel`).
//!
//! A row is one line wide. A Windows run hands over its command wrapped in the host that ran it
//! (`powershell.exe -Command "npm test"`, `cmd.exe /d /s /c "..."`); with the host in front every command read as the
//! same truncated path and the work itself was cut off. So the row shows what ran: the host taken off, one layer of
//! its quoting undone, and the doubling that quoting introduced undone too.


/// The command as the shell got it, without the Windows host that ran it. A command that was never wrapped is
/// returned as it is.
pub fn shell_command_text(command: &str) -> String {
    let host = crate::static_regex!(
        r#"(?is)^\s*"?[^"]*(?:powershell|pwsh|cmd)\.exe"?\s+(?:-NoProfile\s+|-NonInteractive\s+|/d\s+|/s\s+)*(?:-Command|/c)\s+(.+)$"#,
    );
    let Some(caps) = host.captures(command) else {
        return command.to_owned();
    };
    let inner = caps[1].trim();
    // The host quotes the whole command: unwrap one matched layer.
    let double_quoted = inner.starts_with('"') && inner.ends_with('"');
    let single_quoted = inner.starts_with('\'') && inner.ends_with('\'');
    // A lone quote is both ends at once and unwraps to nothing, as Electron's `slice(1, -1)` does.
    let unquoted = if double_quoted || single_quoted { inner.get(1..inner.len().saturating_sub(1)).unwrap_or("") } else { inner };
    // AND THE BACKSLASHES (0.610). Codex reports a Windows command with every backslash escaped, its own
    // powershell.exe path included. When every backslash in the quoted payload is half of an escape pair, the payload
    // was escaped as a whole and is shown as the shell got it; one lone backslash means it was not.
    if double_quoted && let Some(unescaped) = without_escapes(unquoted) {
        return unescaped.replace("''", "'").trim().to_owned();
    }
    unquoted.replace("\\\"", "\"").replace("\"\"", "\"").replace("''", "'").trim().to_owned()
}

/// Draw the shell detail from missionView.ts:3441–3446 followed by the
/// activity entry's shellCommandText (:410–415). Leave the ledger text intact:
/// its cancellation receipt intentionally says what the runtime recorded.
pub fn displayed_command(command: &str) -> String {
    let windows = shell_command_text(command);
    if windows == command { without_shell_wrapper(command) } else { windows }
}

/// A running step names the command, not the thing that launched it (Electron `missionView.ts` `withoutShellWrapper`):
/// `cmd /c`, `powershell -Command`, `bash -lc`, `/bin/sh -c` come off the front, and one pair of quotes comes off only
/// when it encloses the whole rest. Anything else comes back trimmed and otherwise untouched; a wrapper with nothing
/// after it is kept, since a strange row beats an empty one.
pub fn without_shell_wrapper(command: &str) -> String {
    let trimmed = command.trim();
    let wrapper = crate::static_regex!(
        r"^(?:cmd(?:\.exe)?\s+/[cCkK]|powershell(?:\.exe)?(?:\s+-\w+)*\s+-[cC]ommand|pwsh(?:\s+-\w+)*\s+-[cC]ommand|(?P<posix>(?:/bin/)?(?:ba|z)?sh\s+-[lic]*c))\s+",
    );
    let Some(wrapper) = wrapper.captures(trimmed) else {
        return trimmed.to_owned();
    };
    let rest = trimmed[wrapper.get(0).unwrap().end()..].trim();
    if rest.is_empty() {
        return trimmed.to_owned();
    }
    if wrapper.name("posix").is_some() && let Some(word) = whole_posix_word(rest) {
        return word.trim().to_owned();
    }
    for quote in ['"', '\''] {
        if rest.len() > 1 && rest.starts_with(quote) && rest.ends_with(quote) {
            let inner = &rest[1..rest.len() - 1];
            // Only when the quotes wrap the whole thing: an inner quote is punctuation inside a larger line.
            if !inner.contains(quote) {
                return inner.trim().to_owned();
            }
            // A POSIX shell can splice a double-quoted apostrophe into a single-quoted argument.
            // Decode it only when every inner apostrophe is part of that splice.
            const APOSTROPHE: &str = "'\"'\"'";
            if quote == '\'' && wrapper.name("posix").is_some()
                && inner.split(APOSTROPHE).all(|part| !part.contains('\''))
            {
                return inner.replace(APOSTROPHE, "'").trim().to_owned();
            }
        }
    }
    rest.to_owned()
}

/// The command without the set-up in front of it: `cd`, `export`, `set -e` and `X=…`, each ended by `&&`, `;` or a new
/// line, and `X=…` straight before a program. Only for a line that names the command: the step it opens shows all of
/// it. It stops at a value that runs something (`X=$(make key)`), and a command that is all set-up stays whole.
pub fn without_setup(command: &str) -> &str {
    let whole = command.trim();
    let mut rest = whole;
    while let Some(after) = past_setup(rest) {
        rest = after.trim_start();
        if rest.is_empty() {
            return whole;
        }
    }
    rest
}

/// Where the first word that begins at `from` ends. None when it runs something, or its quote never closes.
fn end_of_word(text: &str, from: usize) -> Option<usize> {
    let mut chars = text[from..].char_indices().peekable();
    let mut inside = None;
    while let Some((at, c)) = chars.next() {
        let runs = c == '`' || c == '$' && chars.peek().is_some_and(|(_, next)| *next == '(');
        match (inside, c) {
            (Some(quote), c) if c == quote => inside = None,
            (Some('\''), _) => {}
            _ if runs => return None,
            (_, '\\') => { chars.next(); }
            (Some(_), _) => {}
            (None, '"' | '\'') => inside = Some(c),
            (None, c) if c.is_whitespace() || ";&|<>()".contains(c) => return Some(from + at),
            (None, _) => {}
        }
    }
    inside.is_none().then_some(text.len())
}

/// What follows the one piece of set-up `text` begins with; None when it begins with anything else.
fn past_setup(text: &str) -> Option<&str> {
    let assigns = |word: &str| word.split_once('=').is_some_and(|(name, _)| {
        let name = name.strip_suffix('+').unwrap_or(name);
        !name.starts_with(|c: char| c.is_ascii_digit()) && !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    });
    let mut words: Vec<&str> = Vec::new();
    let mut at = 0;
    loop {
        let left = &text[at..];
        if let Some(c) = left.chars().next() && (c == ' ' || c == '\t') {
            at += 1;
            continue;
        }
        if left.starts_with("\\\n") {
            at += 2;
            continue;
        }
        let ended = if left.is_empty() { Some(0) }
            else if left.starts_with("&&") { Some(2) }
            else if left.starts_with([';', '\n', '\r']) { Some(1) }
            else { None };
        if let Some(mark) = ended {
            let sets_up = match words.first()?.to_ascii_lowercase().as_str() {
                "cd" | "pushd" | "chdir" | "set-location" | "sl" => true,
                "export" => words.len() > 1,
                "set" => words.get(1).is_some_and(|flag| flag.starts_with(['-', '+'])),
                _ => assigns(words[0]),
            };
            return sets_up.then_some(&left[mark..]);
        }
        let end = end_of_word(text, at)?;
        let word = &text[at..end];
        if word.is_empty() {
            return None;
        }
        // `X=1 npm test`: the program starts here.
        if words.first().is_some_and(|first| assigns(first)) && !assigns(word) {
            return Some(left);
        }
        words.push(word);
        at = end;
    }
}

/// Whether a sed script writes a file or runs a command: `1w out`, `s/a/b/w out`, `s/a/b/e`, `1e date`.
fn sed_writes(piece: &str) -> bool {
    static ACTS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    // After an address, a flag of `s`, a brace, a semicolon or the script's own quote.
    ACTS.get_or_init(|| crate::invariants::regex(r#"(?:^|[;{}'"!$\d/|,#])\s*[gpiIM\d]*(?:[wW]\s+[^\s'"/]|[wW]\s+/(?:[^d]|d[^e])|e(?:['";}]|\s+[^\s'"]))"#).clone())
        .is_match(piece)
}

/// Whether one command of a line is there to change something: `rm`, `xargs rm`, PowerShell's `Set-Content`.
fn changes_something(piece: &str) -> bool {
    if crate::mission_export::is_edit_command(piece) {
        return true;
    }
    let runs_another = |word: &str| matches!(word, "sudo" | "xargs" | "env" | "command" | "nohup" | "time");
    let mut words = piece.split_whitespace().map(|word| word.trim_matches(['"', '\'', '(', ')', '{', '}']).to_ascii_lowercase()).filter(|word| !word.is_empty());
    let Some(mut word) = words.next() else { return false };
    if runs_another(&word) {
        // The program after it, past its own options: `xargs -0 rm`, `sudo rm`.
        match words.find(|word| !runs_another(word) && !word.starts_with('-') && !word.contains('=') && !word.bytes().all(|b| b.is_ascii_digit())) {
            Some(next) => word = next,
            None => return false,
        }
    }
    let name = word.rsplit(['/', '\\']).next().unwrap_or("");
    if matches!(name, "sed" | "gsed") && sed_writes(piece) {
        return true;
    }
    matches!(name.strip_suffix(".exe").unwrap_or(name),
        "rm" | "rmdir" | "unlink" | "shred" | "mv" | "cp" | "ln" | "mkdir" | "touch" | "chmod" | "chown" | "truncate" | "dd" | "install" | "rsync"
        | "del" | "erase" | "rd" | "ren" | "rename" | "move" | "copy" | "xcopy" | "robocopy" | "md"
        | "set-content" | "add-content" | "clear-content" | "out-file" | "tee-object" | "export-csv" | "export-clixml"
        | "remove-item" | "new-item" | "move-item" | "copy-item" | "rename-item" | "set-item" | "clear-item" | "ri" | "ni" | "mi" | "ci" | "rni")
}

/// Whether a command writes a file or changes one: `> notes.md`, `2> errors`, `sed -i`, `tee`, `rm`. What is sent to
/// nowhere (`2>/dev/null`) is not a file.
pub fn writes_a_file(line: &str) -> bool {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let (mut inside, mut piece, mut i) = (None, 0, 0);
    while i < chars.len() {
        let (at, c) = chars[i];
        i += 1;
        match (inside, c) {
            (Some(quote), c) if c == quote => inside = None,
            (Some('\''), _) => {}
            (_, '\\') => i += 1,
            (Some(_), _) => {}
            (None, '"' | '\'') => inside = Some(c),
            (None, '|' | ';' | '&' | '\n') => {
                if changes_something(&line[piece..at]) {
                    return true;
                }
                piece = at + 1;
            }
            (None, '>') => {
                let to = line[at + 1..].trim_start_matches(['>', '|']);
                while chars.get(i).is_some_and(|(_, c)| matches!(c, '>' | '|')) { i += 1; }
                let (to, joined) = to.strip_prefix('&').map_or((to, false), |to| { i += 1; (to, true) });
                let target = to.trim_start().split(|c: char| c.is_whitespace() || ";&|<>".contains(c)).next().unwrap_or("").trim_matches(['"', '\'']);
                let nowhere = target.is_empty() || target.starts_with('(') || target.starts_with("/dev/")
                    || target.eq_ignore_ascii_case("$null") || target.eq_ignore_ascii_case("nul")
                    || joined && target.bytes().all(|b| b.is_ascii_digit() || b == b'-');
                if !nowhere {
                    return true;
                }
            }
            (None, _) => {}
        }
    }
    changes_something(&line[piece..])
}

/// The text of one quoted word, as a POSIX shell reads it, when the whole of `rest` is that word: Codex writes
/// `/bin/zsh -lc "sed -n '1,9p' a; rg \"x\" b"`. A long command is cut before its closing quote; what is left is read
/// the same way. None when more follows the word, or it does not begin with a quote.
fn whole_posix_word(rest: &str) -> Option<String> {
    if !rest.starts_with(['"', '\'']) {
        return None;
    }
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.chars().peekable();
    let mut inside = None;
    while let Some(c) = chars.next() {
        match (inside, c) {
            (Some(q), c) if c == q => inside = None,
            (Some('"'), '\\') => match chars.peek() {
                Some('"' | '\\' | '$' | '`') => out.extend(chars.next()),
                Some('\n') => { chars.next(); }
                _ => out.push('\\'),
            },
            (Some(_), c) => out.push(c),
            (None, '"' | '\'') => inside = Some(c),
            (None, '\\') => out.extend(chars.next()),
            (None, c) if c.is_whitespace() || "|&;<>()$`".contains(c) => return None,
            (None, c) => out.push(c),
        }
    }
    (!out.trim().is_empty()).then_some(out)
}

/// A doubled backslash to one, and an escaped quote to a quote, when every backslash in the text is half of such a
/// pair; otherwise nothing.
fn without_escapes(text: &str) -> Option<String> {
    if !text.contains('\\') {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(next @ ('\\' | '"')) => out.push(next),
            _ => return None,
        }
    }
    Some(out)
}

/// The most characters a rail line takes.
pub const RAIL_LABEL_LIMIT: usize = 72;

/// One line, whitespace collapsed, bounded with an ellipsis: a multi-line command never becomes several rail lines.
pub fn rail_label(value: &str) -> String {
    let single = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= RAIL_LABEL_LIMIT {
        return single;
    }
    let mut out: String = single.chars().take(RAIL_LABEL_LIMIT - 1).collect();
    out.push('\u{2026}');
    out
}

#[cfg(test)]
#[path = "shell_words_tests.rs"]
mod tests;
