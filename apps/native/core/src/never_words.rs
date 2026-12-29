//! What a command runs, for a "never" rule only.
//!
//! A rule that says `rm` or `git push` is never run means the program, however the line spells it: by its path
//! (`/bin/rm`), with a quote or a backslash in its name (`r\m`), with the program's own options before the word that
//! matters (`git -C . push`), or handed to another program that runs it (`xargs rm`, `find … -exec rm`, `eval`).
//! Everything here only adds commands for a "never" rule to look at. An allow rule never reads it.
//!
//! The cases were checked against the public tests of xai-org/grok-build's `xai-grok-permission-rules` (Apache-2.0); no
//! code of theirs is here. A command put together while it runs (`R=rm; $R x`) cannot be seen from its words.

use crate::approval_rules::{flat, without_redirects};
use crate::command_reach::{command_words, program_name, split_chain, tokens, wrapped};

#[derive(Default)]
pub(crate) struct Found {
    /// Commands as a rule names them: the program's bare name, then its words.
    pub parts: Vec<String>,
    /// Text another shell reads: it is opened like a command of its own.
    pub inside: Vec<String>,
}

/// How many programs of one command are followed, each handing over to the next: `sudo nice xargs …`.
const MOST_HANDED_ON: usize = 100;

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
    (&["npm", "pnpm", "yarn", "bun"], &["-C", "-w", "-F", "--prefix", "--dir", "--cwd", "--filter", "--workspace", "--userconfig", "--registry"]),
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
    let joined = text.replace("\\\r\n", "").replace("\\\n", "");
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
    let mut waiting = vec![words];
    for _ in 0..MOST_HANDED_ON {
        let Some(words) = waiting.pop() else { return };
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
                waiting.push(words[1..].to_vec());
                continue;
            }
            _ => {}
        }
        // `script -c "rm x"`, `flock file -c "rm x"`, `su -c "rm x"`
        if matches!(name.as_str(), "script" | "flock" | "su" | "runuser" | "sg")
            && let Some(at) = words.iter().position(|word| word == "-c" || word == "--command")
        {
            found.inside.extend(words.get(at + 1).cloned());
        }
        let Some(hands) = HANDS_OVER.iter().find(|one| one.names.contains(&name.as_str())) else { continue };
        // `env -S "rm x"`: one word holds the whole command.
        if name == "env" {
            for (nth, word) in words.iter().enumerate() {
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
            waiting.push(rest);
        }
    }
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
    matches!(program_name(&words[0]).as_str(), "bash" | "sh" | "zsh" | "dash" | "ksh" | "fish")
        && words[1..].iter().all(|word| word.starts_with('-') && !word.contains('c'))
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
    if !matches!(program_name(words.first()?).as_str(), "echo" | "printf") {
        return None;
    }
    Some(words[past_options(&words, 1, &[])..].join(" ").replace("\\n", "\n"))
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
