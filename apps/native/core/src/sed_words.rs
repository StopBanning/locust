//! Whether a `sed` command writes a file or runs a program besides printing. The script is read command by command, as
//! sed reads it: in `/w two/p` the `w` is a letter that is looked for, in `/x/w out` it writes.

/// `words` are the ones after `sed` itself, as they stand in the command, quotes and all.
pub(crate) fn acts(words: &str) -> bool {
    let mut words = in_words(words).into_iter();
    let (mut scripts, mut first) = (Vec::new(), None);
    while let Some(word) = words.next() {
        if word == "--" {
            first = first.or_else(|| words.next());
            break;
        }
        if let Some(long) = word.strip_prefix("--") {
            match long.split_once('=') {
                Some(("expression", script)) => scripts.push(script.to_owned()),
                // What is in the file isn't known, so it isn't said to only read.
                Some(("file", _)) => return true,
                None if long == "expression" => scripts.extend(words.next()),
                None if long == "file" => return true,
                _ => {}
            }
        } else if let Some(short) = word.strip_prefix('-').filter(|short| !short.is_empty()) {
            // `-ne '…'`: the last of several takes what follows it, in the same word or the next.
            for (at, flag) in short.char_indices() {
                let rest = &short[at + 1..];
                match flag {
                    'e' if rest.is_empty() => scripts.extend(words.next()),
                    'e' => scripts.push(rest.to_owned()),
                    'f' => return true,
                    'l' if rest.is_empty() => drop(words.next()),
                    'l' | 'i' => {}
                    _ => continue,
                }
                break;
            }
        } else {
            first = first.or(Some(word));
        }
    }
    if scripts.is_empty() { scripts.extend(first); }
    script_acts(&scripts.join("\n"))
}

/// The words of one command, without their quotes. What the shell puts in (`$from`, `$((n-5))`) stands as a `1`: in a
/// script it is a line number.
fn in_words(text: &str) -> Vec<String> {
    let (mut out, mut word, mut inside) = (Vec::new(), None::<String>, None);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (inside, c) {
            (Some(quote), c) if c == quote => inside = None,
            (Some('\''), c) => word.get_or_insert_default().push(c),
            (_, '$') if chars.peek().is_some_and(|next| *next == '{' || *next == '(' || *next == '_' || next.is_ascii_alphabetic()) => {
                match chars.peek() {
                    Some('{' | '(') => {
                        let mut deep = 0;
                        for next in chars.by_ref() {
                            deep += i32::from(matches!(next, '{' | '(')) - i32::from(matches!(next, '}' | ')'));
                            if deep == 0 { break }
                        }
                    }
                    _ => while chars.next_if(|next| *next == '_' || next.is_ascii_alphanumeric()).is_some() {},
                }
                word.get_or_insert_default().push('1');
            }
            (Some(_), '\\') => {
                if !chars.peek().is_some_and(|next| "\"\\$`".contains(*next)) { word.get_or_insert_default().push('\\'); }
                word.get_or_insert_default().extend(chars.next());
            }
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => { inside = Some(c); word.get_or_insert_default(); }
            (None, '\\') => word.get_or_insert_default().extend(chars.next()),
            (None, c) if c.is_whitespace() => out.extend(word.take()),
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

/// Past the text up to `end`, which a backslash or a pair of brackets hides. None when it never ends.
fn past(script: &str, end: char, brackets: bool) -> Option<&str> {
    let (mut escaped, mut set) = (false, None::<usize>);
    for (at, c) in script.char_indices() {
        if let Some(from) = set {
            // `[]x]` and `[^]x]`: a bracket that comes first is one of the letters.
            if c == ']' && !matches!(&script[from..at], "" | "^") { set = None; }
        } else if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == end {
            return Some(&script[at + c.len_utf8()..]);
        } else if c == '[' && brackets {
            set = Some(at + 1);
        }
    }
    None
}

fn past_address(script: &str) -> Option<&str> {
    let script = script.trim_start_matches(|c: char| c.is_ascii_digit() || c.is_whitespace() || "$,+~!;{}".contains(c));
    let mut chars = script.chars();
    let after = match chars.next() {
        Some('/') => past(chars.as_str(), '/', true),
        Some('\\') => chars.next().and_then(|mark| past(chars.as_str(), mark, true)),
        _ => return Some(script),
    }?;
    past_address(after.trim_start_matches(['I', 'M']))
}

/// Whether a file of this name is one: sed's own names for what it prints are not.
fn a_file(rest: &str) -> bool {
    !matches!(rest.lines().next().unwrap_or("").trim(), "" | "/dev/stdout" | "/dev/stderr" | "/dev/null")
}

fn script_acts(script: &str) -> bool {
    let mut left = script;
    // One that ends in the middle, cut short or not sed at all, is judged by what could be read of it.
    while let Some(command) = past_address(left) {
        let mut chars = command.chars();
        let Some(name) = chars.next() else { return false };
        let rest = chars.as_str();
        let line = || rest.split_once('\n').map_or("", |(_, next)| next);
        left = match name {
            'w' | 'W' if a_file(rest) => return true,
            'e' => return true,
            's' | 'y' => {
                let Some(mark) = chars.next() else { return false };
                let Some(after) = past(chars.as_str(), mark, name == 's').and_then(|with| past(with, mark, false)) else { return false };
                let flags = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit() || "gpiImMe".contains(c)).len();
                let (flags, next) = after.split_at(if name == 's' { flags } else { 0 });
                if flags.contains('e') { return true }
                match next.strip_prefix('w').filter(|_| name == 's') {
                    Some(file) if a_file(file) => return true,
                    Some(file) => file.split_once('\n').map_or("", |(_, next)| next),
                    None => next,
                }
            }
            // Text, over every line that ends in a backslash and the one after it.
            'a' | 'i' | 'c' => {
                let mut text = rest.split_inclusive('\n');
                let taken: usize = text.by_ref().take_while(|line| line.trim_end_matches('\n').ends_with('\\')).map(str::len).sum();
                rest[taken..].split_once('\n').map_or("", |(_, next)| next)
            }
            // The rest of the line is a file it reads, or a remark.
            'r' | 'R' | '#' | 'w' | 'W' => line(),
            'b' | 't' | 'T' | ':' => rest.trim_start_matches(|c: char| c != ';' && c != '\n' && c != '}'),
            _ => rest,
        };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::acts;

    #[test]
    fn a_letter_that_is_looked_for_is_not_a_command() {
        for reads in [
            "-n '/w two/p' a", "-n '/we/,/e x/p' a", r"-n '\,w out,p' a", "-n '/[/w ]x/p' a", "-n '/[]/]w x/p' a", "-n '1,9p' a", "'s/w out/e/' a",
            "'s|a|w out|g' a", "'y/we/ew/' a", "-n -e '/a/p' -e '/e/p' a", "-ne '5p' a", "'$!d' a", "'/x/{p;q}' a", "'s/[/]w x/b/' a",
            "'1i\\\nw out' a", "'a w out' a", "'# w out' a", "'r w' a", "':w;N;$!bw;s/\\n/ /g' a", "-n \"${from},$((from + 9))p\" a", "-n \"$from,+20p\" a",
            "-n 'w /dev/stdout' a", "'s/a/b/w /dev/stderr' a", "-l 5 'l' a", "--expression='/w x/p' -n a", "-n '/w tw", "", "'='", "-E 's/(a|e)/\\1/' a",
            "-n '1,80p' w", "-n \"/$name/,/^}/p\" a",
        ] {
            assert!(!acts(reads), "{reads}");
        }
        for writes in [
            "-n 'w out.txt' a", "'/x/w out' a", "'/x/ w out' a", "'s/a/b/gw out' a", "'s/a/b/;w out' a", "'s/a/b/e' a", "'1e date' a", "'e' a",
            "-n '1W /tmp/out' a", "-n -e p -e 'w out' a", "-ne 'w out' a", "'p\nw out' a", "'/x/{p;w out\n}' a", r"-n '\,x,w out' a", "'1,/w x/w out' a",
            "-f do.sed a", "-nf do.sed a", "--file=do.sed a", "'s/[/]w/x/w out' a", "-- 'w out' a", "'a words\nw out' a", "\"w $file\" a", "'$!{$!w out\n}' a",
        ] {
            assert!(acts(writes), "{writes}");
        }
    }
}
