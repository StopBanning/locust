//! Enforces the drawing surface of the design tokens without counting words in
//! comments, strings or test-only code. A timeout is not an animation.
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, Debug)]
struct Token<'a> {
    word: &'a str,
    line: usize,
}

fn tokens(s: &str) -> Vec<Token<'_>> {
    let bytes = s.as_bytes();
    let mut at = 0;
    let mut line = 1;
    let mut out = vec![];
    while at < bytes.len() {
        let start = at;
        let rest = &bytes[at..];
        let keep = if rest.starts_with(b"//") {
            at += rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len());
            false
        } else if rest.starts_with(b"/*") {
            at += 2;
            let mut depth = 1;
            while at < bytes.len() && depth > 0 {
                if bytes[at..].starts_with(b"/*") { depth += 1; at += 2; }
                else if bytes[at..].starts_with(b"*/") { depth -= 1; at += 2; }
                else { at += 1; }
            }
            false
        } else if let Some(end) = raw_string(rest) {
            at += end;
            false
        } else if rest[0] == b'"' {
            at += 1;
            while at < bytes.len() {
                let next = bytes[at];
                at += 1;
                if next == b'\\' { at = (at + 1).min(bytes.len()); }
                else if next == b'"' { break; }
            }
            false
        } else if rest[0] == b'\'' && let Some(end) = character(&s[at..]) {
            at += end;
            false
        } else if rest[0].is_ascii_digit() {
            at += 1;
            while at < bytes.len() && (
                bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_' ||
                (bytes[at] == b'.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)) ||
                (matches!(bytes[at], b'-' | b'+') && matches!(bytes[at - 1], b'e' | b'E'))
            ) { at += 1; }
            true
        } else if rest[0].is_ascii_alphabetic() || rest[0] == b'_' {
            at += 1;
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') { at += 1; }
            true
        } else if rest.starts_with(b"::") {
            at += 2;
            true
        } else {
            at += s[at..].chars().next().unwrap().len_utf8();
            !rest[0].is_ascii_whitespace()
        };
        if keep { out.push(Token { word: &s[start..at], line }); }
        line += bytes[start..at].iter().filter(|b| **b == b'\n').count();
    }
    out
}

fn raw_string(rest: &[u8]) -> Option<usize> {
    let lead = if rest.starts_with(b"br") || rest.starts_with(b"cr") { 2 }
        else if rest.starts_with(b"r") { 1 } else { return None };
    let hashes = rest[lead..].iter().take_while(|b| **b == b'#').count();
    let quote = lead + hashes;
    if rest.get(quote) != Some(&b'"') { return None; }
    for end in quote + 1..rest.len() {
        if rest[end] == b'"' && rest.get(end + 1..end + 1 + hashes) == Some(&rest[lead..quote]) {
            return Some(end + 1 + hashes);
        }
    }
    Some(rest.len())
}

fn character(rest: &str) -> Option<usize> {
    let body = rest.strip_prefix('\'')?;
    let first = body.chars().next()?;
    let size = if first != '\\' {
        first.len_utf8()
    } else if let Some(tail) = body.strip_prefix("\\u{") {
        4 + tail.find('}')?
    } else if body.starts_with("\\x") {
        4
    } else {
        2
    };
    (body.as_bytes().get(size) == Some(&b'\'')).then_some(size + 2)
}

fn words<'a, 's>(ts: &'s [Token<'a>]) -> impl Iterator<Item = &'a str> + 's {
    ts.iter().map(|t| t.word)
}

fn at(ts: &[Token<'_>], i: usize, needle: &[&str]) -> bool {
    ts.get(i..i + needle.len()).is_some_and(|tail| words(tail).eq(needle.iter().copied()))
}

fn closing(word: &str) -> Option<&str> {
    match word { "(" => Some(")"), "{" => Some("}"), "[" => Some("]"), _ => None }
}

fn block_end(ts: &[Token<'_>], start: usize) -> usize {
    let mut stack = vec![];
    for (i, t) in ts.iter().enumerate().skip(start) {
        if let Some(close) = closing(t.word) { stack.push(close); }
        else if stack.last() == Some(&t.word) {
            stack.pop();
            if stack.is_empty() { return i + 1; }
        }
    }
    ts.len()
}

fn production<'s>(ts: &[Token<'s>]) -> Vec<Token<'s>> {
    let mut out = vec![];
    let mut i = 0;
    while i < ts.len() {
        let len = if at(ts, i, &["#", "[", "cfg", "(", "test", ")", "]"]) { 7 }
            else if at(ts, i, &["#", "[", "test", "]"]) { 4 } else { 0 };
        if len == 0 { out.push(ts[i]); i += 1; continue; }
        // A test-only item, field or body. Follow balanced signatures and
        // attributes, and stop at its body or the declaration terminator.
        i += len;
        while i < ts.len() {
            match ts[i].word {
                "{" => { i = block_end(ts, i); break; }
                ";" | "," => { i += 1; break; }
                "}" => break,
                "(" | "[" => i = block_end(ts, i),
                _ => i += 1,
            }
        }
    }
    out
}

fn arguments<'a, 's>(ts: &'a [Token<'s>], open: usize) -> Vec<&'a [Token<'s>]> {
    let mut out = vec![];
    let mut first = open + 1;
    let mut i = first;
    let Some(end) = closing(ts[open].word) else { return out };
    while i < ts.len() {
        if ts[i].word == end { out.push(&ts[first..i]); break; }
        if ts[i].word == "," { out.push(&ts[first..i]); first = i + 1; }
        if closing(ts[i].word).is_some() { i = block_end(ts, i); } else { i += 1; }
    }
    out
}

fn number(t: &Token<'_>) -> bool {
    t.word.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

#[derive(Debug, PartialEq, Eq)]
struct Raw {
    line: usize,
    kind: &'static str,
    expression: String,
}

fn raw(out: &mut Vec<Raw>, kind: &'static str, arg: &[Token<'_>]) {
    if let Some((_, n)) = arg.iter().enumerate().find(|(i, t)| {
        number(t) && !(*i != 0 && arg[*i - 1].word == "." && t.word.bytes().all(|b| b.is_ascii_digit()))
    }) {
        out.push(Raw { line: n.line, kind, expression: words(arg).collect::<Vec<_>>().join(" ") });
    }
}

fn scan(path: &str, source: &str) -> Vec<Raw> {
    let lexed = tokens(source);
    let ts = production(&lexed);
    let mut found = vec![];
    for i in 0..ts.len() {
        let method = i > 0 && ts[i - 1].word == ".";
        let qualified = |ty| i >= 2 && at(&ts, i - 2, &[ty, "::"]);
        match ts[i].word {
            "radius" | "clip_rounded" | "corner_radius" if method && at(&ts, i + 1, &["("]) => {
                if let Some(arg) = arguments(&ts, i + 1).first() { raw(&mut found, "corner", arg); }
            }
            "new" if qualified("TextStyle") && at(&ts, i + 1, &["("]) => {
                if let Some(arg) = arguments(&ts, i + 1).first() { raw(&mut found, "text size", arg); }
            }
            "mono" if path == "ui/plan_card.rs" && !method && at(&ts, i + 1, &["("]) => {
                if let Some(arg) = arguments(&ts, i + 1).first() { raw(&mut found, "text size", arg); }
            }
            "TextStyle" | "Cycle" | "LoopSpec" if at(&ts, i + 1, &["{"]) => {
                for arg in arguments(&ts, i + 1) {
                    let first = arg.first().map(|t| t.word);
                    if arg.get(1).is_none_or(|t| t.word != ":") { continue; }
                    if ts[i].word == "TextStyle" && first == Some("size") { raw(&mut found, "text size", &arg[2..]); }
                    if ts[i].word != "TextStyle" && matches!(first, Some("period" | "fps" | "delay")) {
                        raw(&mut found, "motion", &arg[2..]);
                    }
                }
            }
            "tween" | "slide" | "rotation" | "opacity" | "cycle" | "dot"
                if at(&ts, i + 1, &["("]) =>
            {
                let count = match ts[i].word {
                    "tween" if qualified("Curve") => 1,
                    "slide" | "rotation" if qualified("LoopSpec") => 1,
                    "opacity" if qualified("LoopSpec") => 2,
                    "cycle" if path == "ui/boot_screen.rs" && !method => 1,
                    "dot" if path == "ui/jump_to_bottom.rs" && !method => 1,
                    _ => 0,
                };
                if count > 0 {
                    for arg in arguments(&ts, i + 1).into_iter().take(count) { raw(&mut found, "motion", arg); }
                }
            }
            "hover_delays" | "wake_after" if method && at(&ts, i + 1, &["("]) => {
                for arg in arguments(&ts, i + 1) {
                    // Only literal durations here; calculations and clock scheduling
                    // have units/rates which are not themselves a transition time.
                    for (pos, t) in arg.iter().enumerate() {
                        if !matches!(t.word, "from_secs" | "from_secs_f32" | "from_secs_f64" | "from_millis" | "from_micros" | "from_nanos")
                            || pos < 2 || !at(arg, pos - 2, &["Duration", "::"]) || !at(arg, pos + 1, &["("]) { continue; }
                        let parts = arguments(arg, pos + 1);
                        if let Some(v) = parts.first().filter(|v| matches!(*v, [n] if number(n))) {
                            let expression = format!("{}: Duration::{}({})", ts[i].word, t.word, v[0].word);
                            found.push(Raw { line: v[0].line, kind: "motion", expression });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    found
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Raw)>) {
    let excluded = ["look/type_.rs", "look/shape.rs", "look/motion.rs"];
    for e in std::fs::read_dir(dir).expect("native src").map(|e| e.expect("source entry")) {
        let path = e.path();
        if e.file_type().unwrap().is_dir() { walk(root, &path, out); continue; }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") { continue; }
        let file = path.file_name().unwrap().to_str().unwrap();
        let relative = path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/");
        if file.ends_with("_tests.rs") || file == "tests.rs" || excluded.contains(&relative.as_str()) { continue; }
        let source = std::fs::read_to_string(path).expect("Rust source");
        out.extend(scan(&relative, &source).into_iter().map(|hit| (relative.clone(), hit)));
    }
}

#[test]
fn drawing_uses_named_sizes_corners_and_motion_times() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut remaining = BTreeMap::new();
    for line in include_str!("raw_design_allowlist.tsv").lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let parts: Vec<_> = line.split('\t').collect();
        assert_eq!(parts.len(), 5, "invalid design token exception: {line}");
        assert!(!parts[4].trim().is_empty(), "an exception needs a reason: {line}");
        let count: usize = parts[3].parse().expect("exception count is an integer");
        assert!(count > 0, "an exception needs a positive count");
        assert!(remaining.insert((parts[0], parts[1], parts[2]), count).is_none(), "duplicate exception: {line}");
    }
    let mut hits = vec![];
    walk(&root, &root, &mut hits);
    hits.sort_by(|(p, a), (q, b)| (p, a.line, a.kind).cmp(&(q, b.line, b.kind)));
    let mut errors = vec![];
    for (file, hit) in &hits {
        match remaining.get_mut(&(file.as_str(), hit.kind, hit.expression.as_str())) {
            Some(left) if *left > 0 => { *left -= 1; }
            _ => errors.push(format!("src/{file}:{}: raw {}: {}", hit.line, hit.kind, hit.expression)),
        }
    }
    for ((file, kind, value), left) in remaining {
        if left != 0 { errors.push(format!("src/{file}: unused raw {kind} exception ({left}): {value}")); }
    }
    assert!(errors.is_empty(), "use look::type_, look::shape or look::motion:\n{}", errors.join("\n"));
}

#[test]
fn scanner_finds_the_slot_not_unrelated_numbers() {
    let source = r###"
        // el().radius(5.0)
        let help = r##"TextStyle::new(12.0, 400.0)"##;
        let named = TextStyle::new(type_::LABEL_PX, 400.0);
        let described = TextStyle { weight: 600.0, ..named };
        let delay = Duration::from_millis(999); // worker logic is not motion
        #[cfg(test)] mod tests { fn fixture() { el().radius(12.0); } }
        struct Args { #[cfg(test)] fixture: u64, live: u64 }
        let card = el().radius(if wide { 9.0 } else { shape::CARD });
        let t = TextStyle::new(
            13.5,
            400.0,
        );
        let m = LoopSpec::opacity(motion::PERIOD, 0.14, 0.4, 1.0);
        let c = Cycle { period: motion::PERIOD, phase: 0.5, fps: 30.0 };
        tx.wake_after(Duration::from_millis(18));
        let cast = TextStyle { size: 11., ..named };
    "###;
    assert_eq!(scan("drawer.rs", source), [
        Raw { line: 9, kind: "corner", expression: "if wide { 9.0 } else { shape :: CARD }".into() },
        Raw { line: 11, kind: "text size", expression: "13.5".into() },
        Raw { line: 14, kind: "motion", expression: "0.14".into() },
        Raw { line: 15, kind: "motion", expression: "30.0".into() },
        Raw { line: 16, kind: "motion", expression: "wake_after: Duration::from_millis(18)".into() },
        Raw { line: 17, kind: "text size", expression: "11 .".into() },
    ]);
}

/// The line of every `row()`, `col()` or `el()` whose own chain calls `.wrap()`.
fn boxes_told_to_wrap_words(source: &str) -> Vec<usize> {
    let ts = production(&tokens(source));
    let mut found = vec![];
    for (i, t) in ts.iter().enumerate() {
        if !matches!(t.word, "row" | "col" | "el") || !at(&ts, i + 1, &["(", ")"]) || (i > 0 && ts[i - 1].word == ".") { continue; }
        let mut next = i + 3;
        while at(&ts, next, &["."]) && at(&ts, next + 2, &["("]) {
            if matches!(ts[next + 1].word, "wrap" | "wrap_anywhere") { found.push(ts[next + 1].line); }
            next = block_end(&ts, next + 2);
        }
    }
    found
}

/// `El::wrap` wraps a text's words and does nothing to a box, so a row that calls it runs off its column: the button
/// after an edited message's note stood past the window's edge that way. A box wraps its children with `flex_wrap`.
#[test]
fn no_box_calls_the_words_own_wrap() {
    assert_eq!(boxes_told_to_wrap_words("let a = row().w(f(2)).wrap()\n.child(text(x).wrap());\nlet b = col().child(text(y).wrap()).flex_wrap();\nlet c = el()\n.wrap_anywhere();"), [1, 5]);
    fn look(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for path in std::fs::read_dir(dir).expect("native src").map(|e| e.expect("source entry").path()) {
            if path.is_dir() { look(root, &path, out); continue; }
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs") { continue; }
            let source = std::fs::read_to_string(&path).expect("Rust source");
            let file = path.strip_prefix(root).unwrap().display();
            out.extend(boxes_told_to_wrap_words(&source).into_iter().map(|line| format!("src/{file}:{line}")));
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = vec![];
    look(&root, &root, &mut out);
    assert!(out.is_empty(), "use flex_wrap() on a box:\n{}", out.join("\n"));
}
