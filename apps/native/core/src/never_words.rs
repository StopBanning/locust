//! What a command runs, for a "never" rule only.
//!
//! A rule that says `rm` or `git push` is never run means the program, however the line spells it: by its path
//! (`/bin/rm`), with a quote or a backslash in its name (`r\m`), with the program's own options before the word that
//! matters (`git -C . push`), or handed to another program that runs it (`xargs rm`, `find … -exec rm`, `eval`).
//! Everything here only adds commands for a "never" rule to look at. An allow rule never reads it.
//!
//! The cases were checked against the public tests of xai-org/grok-build's `xai-grok-permission-rules` (Apache-2.0); no
//! code of theirs is here.
//!
//! What cannot be seen from a line's words: a command put together while it runs (`R=rm; $R x`), one inside a file or a
//! package's own script (`source x`, `npm run x`), one in another language's code (`python3 -c`, `make --eval`), and one
//! inside a container.

use crate::approval_rules::{flat, without_redirects};
use crate::command_reach::{command_words, program_name, split_chain, tokens, wrapped};

#[derive(Default)]
pub(crate) struct Found {
    /// Commands as a rule names them: the program's bare name, then its words.
    pub parts: Vec<String>,
    /// Text another shell reads: it is opened like a command of its own.
    pub inside: Vec<String>,
}

/// How many words of one command are read again as each program hands over to the next: `sudo nice xargs …`.
const MOST_HANDED_ON: usize = 400_000;

/// The options that take the next word as their value. An option written `--name=value` takes none.
struct HandsOver {
    names: &'static [&'static str],
    valued: &'static [&'static str],
    /// Words of its own before the command: the lock file of `flock`, the host of `ssh`.
    own: usize,
    /// Its words are read by a shell again.
    shell: bool,
}

const HANDS_OVER: &[HandsOver] = &[
    HandsOver { names: &["builtin", "command", "nohup", "setsid", "busybox", "toybox", "unbuffer"], valued: &[], own: 0, shell: false },
    HandsOver { names: &["exec"], valued: &["-a"], own: 0, shell: false },
    HandsOver { names: &["sudo", "doas"], valued: &["-u", "-g", "-p", "-C", "-D", "-R", "-T", "-U", "-h", "--user", "--group", "--prompt", "--chdir"], own: 0, shell: false },
    HandsOver { names: &["env"], valued: &["-u", "-C", "-P", "--unset", "--chdir"], own: 0, shell: false },
    HandsOver { names: &["nice", "gnice"], valued: &["-n", "--adjustment"], own: 0, shell: false },
    HandsOver { names: &["ionice"], valued: &["-c", "-n", "--class", "--classdata"], own: 0, shell: false },
    HandsOver { names: &["stdbuf", "gstdbuf"], valued: &["-i", "-o", "-e"], own: 0, shell: false },
    HandsOver { names: &["time", "gtime"], valued: &["-f", "-o", "--format", "--output"], own: 0, shell: false },
    HandsOver { names: &["timeout", "gtimeout"], valued: &["-s", "-k", "--signal", "--kill-after"], own: 1, shell: false },
    HandsOver { names: &["caffeinate"], valued: &["-t", "-w"], own: 0, shell: false },
    HandsOver { names: &["arch"], valued: &["-e", "-d"], own: 0, shell: false },
    // zsh: `repeat 3 rm x`
    HandsOver { names: &["repeat"], valued: &[], own: 1, shell: false },
    HandsOver { names: &["chroot"], valued: &[], own: 1, shell: false },
    HandsOver { names: &["flock"], valued: &["-w", "-E", "--timeout", "--wait", "--conflict-exit-code"], own: 1, shell: false },
    HandsOver { names: &["script"], valued: &["-t", "-T"], own: 1, shell: false },
    HandsOver {
        names: &["xargs", "gxargs"],
        valued: &["-n", "-I", "-J", "-L", "-P", "-R", "-S", "-s", "-E", "-a", "-d", "--max-args", "--max-procs", "--max-lines", "--max-chars", "--arg-file", "--delimiter"],
        own: 0,
        shell: false,
    },
    HandsOver { names: &["eval"], valued: &[], own: 0, shell: true },
    HandsOver { names: &["watch", "gwatch"], valued: &["-n", "--interval"], own: 0, shell: true },
    HandsOver { names: &["parallel"], valued: &["-j", "-n", "-N", "-L", "-S", "-a", "--jobs", "--joblog", "--delay", "--timeout", "--retries", "--colsep"], own: 0, shell: true },
    HandsOver {
        names: &["ssh"],
        valued: &["-B", "-b", "-c", "-D", "-E", "-e", "-F", "-I", "-i", "-J", "-L", "-l", "-m", "-O", "-o", "-P", "-p", "-Q", "-R", "-S", "-W", "-w"],
        own: 1,
        shell: true,
    },
];

/// Options a program takes BEFORE the word that says what it does. Those with a value are listed.
const OWN_OPTIONS: &[(&[&str], &[&str])] = &[
    (&["git"], &["-C", "-c", "--git-dir", "--work-tree", "--namespace", "--super-prefix", "--config-env", "--attr-source"]),
    (&["npm", "pnpm", "yarn", "bun"], &["-C", "-w", "-F", "--prefix", "--dir", "--cwd", "--filter", "--workspace", "--userconfig", "--registry", "--cache", "--loglevel", "--tag", "--otp", "--access"]),
    (&["cargo"], &["-C", "-Z", "--config", "--color"]),
    (&["docker", "podman"], &["-H", "-c", "-l", "--host", "--context", "--config", "--log-level"]),
    (&["kubectl", "helm"], &["-n", "-s", "--namespace", "--context", "--kube-context", "--cluster", "--kubeconfig", "--user", "--server"]),
    (&["aws"], &["--profile", "--region", "--output", "--endpoint-url", "--query"]),
    (&["terraform", "tofu"], &[]),
    (&["make", "gmake"], &["-C", "-f", "-I", "-o", "-W", "--directory", "--file"]),
];

/// Every command `text` runs that its plain words do not show.
pub(crate) fn also_run(text: &str) -> Found {
    let mut found = Found::default();
    // A line that ends in a backslash goes on in the next one.
    let joined = without_documents(&text.replace("\\\r\n", "").replace("\\\n", ""), &mut found.inside);
    let pieces = split_chain(&joined);
    for (at, piece) in pieces.iter().enumerate() {
        let bare = piece.text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '(' | '{'));
        let said = without_redirects(bare);
        // Read as a shell reads it, and once more with a backslash as part of a Windows path.
        follow(shell_words(&said), &mut found);
        follow(tokens(&said), &mut found);
        let shell = last_program(&said).is_some_and(|words| reads_its_input(&words));
        if shell {
            found.inside.extend(here_string(bare));
            if piece.after == "|" && at > 0 {
                found.inside.extend(printed(&pieces[at - 1].text));
            }
        }
    }
    found.parts.retain(|part| !part.is_empty());
    found.inside.retain(|text| !text.trim().is_empty());
    found
}

/// Follows `words` from program to program, noting each command on the way.
fn follow(words: Vec<String>, found: &mut Found) {
    let mut waiting = std::collections::VecDeque::from([words]);
    let mut read = 0;
    while let Some(words) = waiting.pop_front() {
        read += words.len();
        if read > MOST_HANDED_ON { return; }
        let words = from_its_program(&words);
        let Some(first) = words.first().cloned() else { continue };
        let name = program_name(&first);
        note(&first, &name, &words[1..], found);
        found.inside.extend(wrapped(&words));
        match name.as_str() {
            "find" | "gfind" | "fd" => {
                waiting.extend(found_and_run(&words[1..]));
                continue;
            }
            // `trap 'rm x' EXIT`
            "trap" => {
                found.inside.extend(words.iter().skip(1).find(|word| !word.starts_with('-')).cloned());
                continue;
            }
            // `coproc rm x`, and `coproc NAME { rm x; }`
            "coproc" => {
                waiting.push_back(words[1..].to_vec());
                continue;
            }
            // `su me -c "rm x"`: what it does not know goes to the shell it starts.
            "su" | "runuser" => {
                let at = words.iter().position(|word| word == "-c" || word == "--command");
                found.inside.extend(at.and_then(|at| words.get(at + 1)).cloned());
                continue;
            }
            // `sg group -c "rm x"`
            "sg" => {
                found.inside.extend(given_text(&words, &[], 1));
                continue;
            }
            // `command -v rm` only says where the program is.
            "command" if words[1..past_options(&words, 1, &[])].iter().any(|word| word.contains(['v', 'V'])) => continue,
            _ => {}
        }
        let Some(hands) = HANDS_OVER.iter().find(|one| one.names.contains(&name.as_str())) else { continue };
        // `script -c "rm x"`, `flock file -c "rm x"`
        if matches!(name.as_str(), "script" | "flock")
            && let Some(text) = given_text(&words, hands.valued, hands.own)
        {
            found.inside.push(text);
            continue;
        }
        // `env -S "rm x"`: one word holds the whole command.
        if name == "env" {
            let own = &words[..past_options(&words, 1, hands.valued)];
            for (nth, word) in own.iter().enumerate() {
                if word == "-S" || word == "--split-string" {
                    found.inside.extend(words.get(nth + 1).cloned());
                } else if let Some(rest) = word.strip_prefix("--split-string=").or_else(|| word.strip_prefix("-S")) {
                    found.inside.push(rest.to_owned());
                }
            }
        }
        let mut at = past_options(&words, 1, hands.valued) + hands.own;
        // `ssh host -t rm x`, `flock file -n rm x`
        if hands.own > 0 {
            at = past_options(&words, at, hands.valued);
        }
        let rest: Vec<String> = words.get(at..).unwrap_or_default().to_vec();
        if hands.shell {
            // `parallel rm ::: a b`: what follows are its values.
            let end = rest.iter().position(|word| word.starts_with(":::")).unwrap_or(rest.len());
            found.inside.push(rest[..end].join(" "));
        } else {
            waiting.push_back(rest);
        }
    }
}

/// The text after a program's own `-c`: among its first options, or after the words of its own (`flock file -c "rm x"`).
/// A `-c` further on belongs to the program it starts.
fn given_text(words: &[String], valued: &[&str], own: usize) -> Option<String> {
    let mut at = 1;
    for _ in 0..2 {
        while let Some(word) = words.get(at).filter(|word| word.starts_with('-')) {
            if let Some(text) = word.strip_prefix("--command=") {
                return Some(text.to_owned());
            }
            if word == "--command" || (!word.starts_with("--") && word.ends_with('c')) {
                return words.get(at + 1).cloned();
            }
            at += if valued.contains(&word.as_str()) { 2 } else { 1 };
        }
        at += own;
    }
    None
}

/// `text` without its here-documents. What `cat <<EOF` is given is data; what a shell is given is opened like a command.
fn without_documents(text: &str, inside: &mut Vec<String>) -> String {
    let starts = crate::invariants::regex(r#"(?:^|[^<])<<-?[ \t]*(?:'([^']+)'|"([^"]+)"|\\?([A-Za-z0-9_.]+))"#);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut kept = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        kept.push(line);
        at += 1;
        for name in starts.captures_iter(line).filter_map(|one| one.get(1).or(one.get(2)).or(one.get(3))) {
            // No line ends it: a `<<` of another kind.
            let Some(end) = lines[at..].iter().position(|line| line.trim() == name.as_str()) else { continue };
            let read = split_chain(line).iter().any(|piece| {
                let said = without_redirects(piece.text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '(' | '{')));
                last_program(&said).is_some_and(|words| {
                    reads_its_input(&words) || matches!(program_name(&words[0]).as_str(), "ssh" | "docker" | "podman" | "kubectl")
                })
            });
            if read {
                inside.push(lines[at..at + end].join("\n"));
            }
            at += end + 1;
        }
    }
    kept.join("\n")
}

/// Without what stands before a program: `do`, `!`, `X=1`.
fn from_its_program(words: &[String]) -> Vec<String> {
    let set = crate::invariants::regex(r"^[A-Za-z_][A-Za-z0-9_]*\+?=");
    let at = words
        .iter()
        .position(|word| {
            !set.is_match(word) && !matches!(word.as_str(), "if" | "while" | "until" | "do" | "then" | "else" | "elif" | "{" | "!" | "&")
        })
        .unwrap_or(words.len());
    words[at..].to_vec()
}

/// The command by its program's bare name, and once more without the options before its own first word.
fn note(first: &str, name: &str, args: &[String], found: &mut Found) {
    let written = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let args_said = args.join(" ");
    found.parts.push(flat(&format!("{written} {args_said}")));
    found.parts.push(flat(&format!("{name} {args_said}")));
    if let Some((_, valued)) = OWN_OPTIONS.iter().find(|(names, _)| names.contains(&name)) {
        // `cargo +nightly publish`
        let from = usize::from(name == "cargo" && args.first().is_some_and(|word| word.starts_with('+')));
        let at = past_options(args, from, valued);
        if at > 0 {
            found.parts.push(flat(&format!("{name} {}", args.get(at..).unwrap_or_default().join(" "))));
        }
    }
}

fn past_options(words: &[String], mut at: usize, valued: &[&str]) -> usize {
    while let Some(word) = words.get(at) {
        if word == "--" {
            return at + 1;
        }
        if !word.starts_with('-') || word == "-" {
            break;
        }
        at += if valued.contains(&word.as_str()) { 2 } else { 1 };
    }
    at.min(words.len())
}

/// The commands `find` runs: each `-exec rm {} +`, and `fd`'s `-x rm`.
fn found_and_run(args: &[String]) -> Vec<Vec<String>> {
    let mut runs = Vec::new();
    let mut at = 0;
    while at < args.len() {
        if matches!(args[at].as_str(), "-exec" | "-execdir" | "-ok" | "-okdir" | "-x" | "-X" | "--exec" | "--exec-batch") {
            let rest = &args[at + 1..];
            // The line was split at the `;` of `\;`, which leaves its backslash.
            let end = rest.iter().position(|word| matches!(word.as_str(), ";" | "+" | "\\" | "\\;")).unwrap_or(rest.len());
            runs.push(rest[..end].to_vec());
            at += end;
        }
        at += 1;
    }
    runs
}

fn last_program(said: &str) -> Option<Vec<String>> {
    let words = command_words(&shell_words(said));
    (!words.is_empty()).then_some(words)
}

/// A shell with no script of its own reads its commands from what it is given.
fn reads_its_input(words: &[String]) -> bool {
    if !matches!(program_name(&words[0]).as_str(), "bash" | "sh" | "zsh" | "dash" | "ksh" | "fish") {
        return false;
    }
    // `bash -s one two`: told to, whatever follows.
    let mut told = false;
    let mut at = 1;
    while let Some(word) = words.get(at) {
        if word == "--" || word == "-" {
            return told || at + 1 == words.len();
        }
        if !word.starts_with(['-', '+']) {
            return told;
        }
        if !word.starts_with("--") {
            if word.contains('c') { return false; }
            told |= word.contains('s');
        }
        // `-o pipefail`, `--rcfile x`
        at += if matches!(word.as_str(), "--rcfile" | "--init-file") || (!word.starts_with("--") && word.ends_with(['o', 'O'])) { 2 } else { 1 };
    }
    true
}

/// `bash <<< 'rm x'`
fn here_string(piece: &str) -> Option<String> {
    let words = shell_words(piece);
    let at = words.iter().position(|word| word.starts_with("<<<"))?;
    let said = &words[at]["<<<".len()..];
    if said.is_empty() { words.get(at + 1).cloned() } else { Some(said.to_owned()) }
}

/// What `echo 'rm x'` or `printf 'rm x'` hands to the shell after its pipe.
fn printed(piece: &str) -> Option<String> {
    let words = command_words(&shell_words(piece));
    match program_name(words.first()?).as_str() {
        "echo" => Some(words[past_options(&words, 1, &[])..].join(" ").replace("\\n", "\n")),
        "printf" => {
            let from = 1 + usize::from(words.get(1).is_some_and(|word| word == "--"));
            let (format, values) = words.get(from..)?.split_first()?;
            Some(formatted(format, values))
        }
        _ => None,
    }
}

/// What `printf` makes of its format and values, which it goes through again while values are left.
fn formatted(format: &str, values: &[String]) -> String {
    const MOST: usize = 64 * 1024;
    let mut said = String::new();
    let mut values = values.iter();
    loop {
        let before = values.len();
        let mut chars = format.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '%' if chars.peek() == Some(&'%') => said.extend(chars.next()),
                '%' => {
                    // The width and such, then the letter.
                    while chars.next_if(|c| matches!(c, '0'..='9' | '-' | '+' | ' ' | '#' | '.' | '*')).is_some() {}
                    chars.next();
                    said.push_str(values.next().map_or("", String::as_str));
                }
                '\\' => said.extend(escaped(&mut chars)),
                _ => said.push(ch),
            }
        }
        if values.len() == 0 || values.len() == before || said.len() > MOST {
            return said;
        }
    }
}

/// Words as a POSIX shell reads them: `r\m`, `r''m`, `"rm"` and `$'rm'` are all `rm`.
fn shell_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                started = true;
                word.extend(chars.by_ref().take_while(|c| *c != '\''));
            }
            '"' => {
                started = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' if chars.peek().is_some_and(|next| matches!(next, '"' | '\\' | '$' | '`')) => word.extend(chars.next()),
                        _ => word.push(c),
                    }
                }
            }
            '$' if chars.peek() == Some(&'\'') => {
                started = true;
                chars.next();
                while let Some(c) = chars.next() {
                    match c {
                        '\'' => break,
                        '\\' => word.extend(escaped(&mut chars)),
                        _ => word.push(c),
                    }
                }
            }
            '$' if chars.peek() == Some(&'"') => started = true,
            '\\' => {
                started = true;
                match chars.next() {
                    Some(next) => word.push(next),
                    // Its other half was a `;` the line was split at.
                    None => word.push('\\'),
                }
            }
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            _ => {
                started = true;
                word.push(ch);
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// One escape of `$'…'`, its backslash already read.
fn escaped(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<char> {
    if chars.peek().is_some_and(|c| c.is_digit(8)) {
        return numbered(chars, 8, 3);
    }
    match chars.next()? {
        'x' => numbered(chars, 16, 2),
        'u' => numbered(chars, 16, 4),
        'U' => numbered(chars, 16, 8),
        'n' => Some('\n'),
        't' => Some('\t'),
        'r' => Some('\r'),
        other => Some(other),
    }
}

fn numbered(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, radix: u32, most: usize) -> Option<char> {
    let mut value = 0u32;
    for _ in 0..most {
        let Some(digit) = chars.peek().and_then(|c| c.to_digit(radix)) else { break };
        value = value.wrapping_mul(radix).wrapping_add(digit);
        chars.next();
    }
    char::from_u32(value)
}

#[cfg(test)]
#[path = "never_words_tests.rs"]
mod never_words_tests;
