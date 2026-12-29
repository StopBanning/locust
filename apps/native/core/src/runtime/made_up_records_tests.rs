//! Made-up input for every reader of what an agent sends (Kilo's runs are read by OpenCode's reader): the records each agent wrote in a recorded run (the
//! Electron adapters' fixtures), then the same run with its lines cut in the middle, records twice, in the wrong
//! order, with values of the wrong type, very long and very deep values. Whatever comes, a reader must not panic, must
//! answer each record with a bounded number of events of bounded size, must end its turn exactly once when told the
//! process is gone, and must read nothing after that.
use serde_json::{Value, json};

use super::Event;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../packages/runtime-adapters/test/fixtures");

/// A small fixed random sequence, so a failure names its case and repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

/// One reader, fed one line at a time and told at the end that the process is gone.
trait Reader {
    fn line(&mut self, raw: &str) -> Vec<Event>;
    fn end(&mut self) -> Vec<Event>;
}

struct Claude(super::claude_events::ClaudeNormalizer);
impl Reader for Claude {
    fn line(&mut self, raw: &str) -> Vec<Event> { self.0.accept(&super::records::claude_record(raw)) }
    fn end(&mut self) -> Vec<Event> {
        self.0.evidence.exit_code = Some(0);
        vec![self.0.finish(false, "")]
    }
}

struct Copilot(super::copilot_events::CopilotNormalizer);
impl Reader for Copilot {
    fn line(&mut self, raw: &str) -> Vec<Event> { self.0.accept_line(raw) }
    fn end(&mut self) -> Vec<Event> { vec![self.0.finish(false, Some(0))] }
}

struct Cursor(super::cursor_events::CursorNormalizer);
impl Reader for Cursor {
    fn line(&mut self, raw: &str) -> Vec<Event> { self.0.accept_line(raw) }
    fn end(&mut self) -> Vec<Event> { vec![self.0.finish(false, Some(0))] }
}

struct Muse(super::muse_events::MuseNormalizer);
impl Reader for Muse {
    fn line(&mut self, raw: &str) -> Vec<Event> { self.0.accept_line(raw) }
    fn end(&mut self) -> Vec<Event> { self.0.finish(false, Some(0)) }
}

struct Agy(super::agy_events::AgyNormalizer);
impl Reader for Agy {
    fn line(&mut self, raw: &str) -> Vec<Event> { self.0.accept_line(raw) }
    fn end(&mut self) -> Vec<Event> { self.0.finish(false, Some(0)) }
}

struct OpenCode(super::opencode_events::Normalizer);
impl Reader for OpenCode {
    fn line(&mut self, raw: &str) -> Vec<Event> {
        match serde_json::from_str::<Value>(raw) {
            Ok(v) => self.0.accept(&v),
            Err(_) => Vec::new(),
        }
    }
    fn end(&mut self) -> Vec<Event> { self.0.finish(false, Some(0), "", false) }
}

/// ACP: the `session/update` notifications the agent sent, as the client hands them on.
struct Acp(super::acp_events::AcpNormalizer);
impl Reader for Acp {
    fn line(&mut self, raw: &str) -> Vec<Event> {
        let Ok(v) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
        let update = if v["message"]["method"] == "session/update" { &v["message"]["params"]["update"] } else { &v };
        if update.is_object() { self.0.update(update) } else { Vec::new() }
    }
    fn end(&mut self) -> Vec<Event> { self.0.finish("end_turn", Value::Null, false, None, false) }
}

/// Codex's app server: the notifications it sent (no id), as the runtime hands them on.
struct Codex(super::events::Normalizer);
impl Reader for Codex {
    fn line(&mut self, raw: &str) -> Vec<Event> {
        let Ok(v) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
        let m = if v["dir"] == "in" { &v["message"] } else { &v };
        match m["method"].as_str() {
            Some(method) if m.get("id").is_none() => self.0.accept(method, &m["params"]),
            _ => Vec::new(),
        }
    }
    // codex.rs calls `finish` only for a run the server did not end itself.
    fn end(&mut self) -> Vec<Event> { if self.0.ended { Vec::new() } else { vec![self.0.finish(false, "")] } }
}

fn reader(agent: &str) -> Box<dyn Reader> {
    match agent {
        "claude" => Box::new(Claude(Default::default())),
        "copilot" => Box::new(Copilot(Default::default())),
        "cursor" => Box::new(Cursor(Default::default())),
        "muse" => Box::new(Muse(Default::default())),
        "agy-2026-12-16" => Box::new(Agy(Default::default())),
        "opencode" => Box::new(OpenCode(super::opencode_events::Normalizer::new(None))),
        "acp" => Box::new(Acp(Default::default())),
        "codex" => Box::new(Codex(Default::default())),
        _ => unreachable!("{agent}"),
    }
}

const AGENTS: [&str; 8] = ["claude", "copilot", "cursor", "muse", "agy-2026-12-16", "opencode", "acp", "codex"];

/// Every recorded run of `agent`: its file name and its lines.
fn runs(agent: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut names: Vec<_> = std::fs::read_dir(format!("{FIXTURES}/{agent}")).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    for path in names {
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<String> = text.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect();
        out.push((path.file_name().unwrap().to_string_lossy().into_owned(), lines));
    }
    assert!(!out.is_empty(), "{agent} has recorded runs");
    out
}

fn is_end(e: &Event) -> bool {
    matches!(e.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled")
}

/// Feeds `lines`, then the end; checks what must hold whatever the input was, and gives the events.
fn run(agent: &str, what: &str, lines: &[String]) -> Vec<Event> {
    let mut r = reader(agent);
    let mut events = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.line(l)))
            .unwrap_or_else(|_| panic!("{agent} {what}: line {i} panicked: {}", super::events::text(l, 300)));
        assert!(out.len() <= 64, "{agent} {what}: line {i} gave {} events", out.len());
        for e in &out {
            let size = e.payload.to_string().len();
            assert!(size <= 4 * 1024 * 1024, "{agent} {what}: line {i} gave a {} event of {size} bytes", e.kind);
        }
        events.extend(out);
    }
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.end()))
        .unwrap_or_else(|_| panic!("{agent} {what}: the end panicked"));
    let ends = events.iter().chain(&ended).filter(|e| is_end(e)).count();
    assert_eq!(ends, 1, "{agent} {what}: the turn ends once, not {ends} times: {:?}",
        events.iter().chain(&ended).filter(|e| is_end(e)).map(|e| &e.kind).collect::<Vec<_>>());
    assert!(r.line(lines.first().map_or("{}", |l| l.as_str())).is_empty(), "{agent} {what}: a line after the end is read");
    events.extend(ended);
    events
}

#[test]
fn every_recorded_run_reads_and_ends_once() {
    for agent in AGENTS {
        for (name, lines) in runs(agent) {
            run(agent, &name, &lines);
        }
    }
}

/// `v` with one value somewhere in it (picked by `pick`) replaced by `with`.
fn replace_one(v: &mut Value, pick: &mut usize, with: &dyn Fn(&Value) -> Value) -> bool {
    if *pick == 0 {
        *v = with(v);
        return true;
    }
    *pick -= 1;
    match v {
        Value::Object(m) => m.values_mut().any(|c| replace_one(c, pick, with)),
        Value::Array(a) => a.iter_mut().any(|c| replace_one(c, pick, with)),
        _ => false,
    }
}

fn count(v: &Value) -> usize {
    1 + match v {
        Value::Object(m) => m.values().map(count).sum(),
        Value::Array(a) => a.iter().map(count).sum(),
        _ => 0,
    }
}

/// A value of another type than `v`.
fn other_type(v: &Value, k: usize) -> Value {
    let all = [json!(null), json!(true), json!(-1.5e300), json!(""), json!("x"), json!([]), json!({}), json!([1, "a", null]), json!({"type": 7})];
    let mut i = k % all.len();
    while std::mem::discriminant(&all[i]) == std::mem::discriminant(v) {
        i = (i + 1) % all.len();
    }
    all[i].clone()
}

fn deep(n: usize) -> Value {
    (0..n).fold(json!("bottom"), |v, _| json!([v]))
}

#[test]
fn made_up_records_neither_panic_nor_flood_and_the_turn_ends_once() {
    let mut rng = Rng(0x5eed_0f_a6e47);
    for agent in AGENTS {
        for (name, lines) in runs(agent) {
            let n = lines.len();
            // Lines cut in the middle (by bytes, so a character may be cut too), and only their first halves.
            let cut: Vec<String> = lines.iter().map(|l| {
                let at = l.len() / 2;
                String::from_utf8_lossy(&l.as_bytes()[..at]).into_owned()
            }).collect();
            run(agent, &format!("{name}, every line cut"), &cut);
            // A few lines picked through the run, each made up in turn (every line of every run would take hours).
            let picked: Vec<usize> = (0..8).map(|_| rng.below(n)).collect();
            for &i in &picked {
                let mut ls = lines.clone();
                ls[i] = cut[i].clone();
                run(agent, &format!("{name}, line {i} cut"), &ls);
            }
            // Each record twice, and the whole run twice.
            let twice: Vec<String> = lines.iter().flat_map(|l| [l.clone(), l.clone()]).collect();
            run(agent, &format!("{name}, each record twice"), &twice);
            run(agent, &format!("{name}, the run twice"), &[lines.clone(), lines.clone()].concat());
            // In the wrong order: backwards, and shuffled.
            run(agent, &format!("{name}, backwards"), &lines.iter().rev().cloned().collect::<Vec<_>>());
            for k in 0..3 {
                let mut ls = lines.clone();
                for i in (1..ls.len()).rev() {
                    let j = rng.below(i + 1);
                    ls.swap(i, j);
                }
                run(agent, &format!("{name}, shuffle {k}"), &ls);
            }
            // Wrong types, very long and very deep values, one at a time.
            for &i in &picked {
                let Ok(v) = serde_json::from_str::<Value>(&lines[i]) else { continue };
                let size = count(&v);
                for k in 0..6 {
                    let mut m = v.clone();
                    let mut pick = rng.below(size);
                    let at = pick;
                    let how = match k % 3 { 0 => "wrong type", 1 => "very long", _ => "very deep" };
                    replace_one(&mut m, &mut pick, &|old: &Value| match k % 3 {
                        0 => other_type(old, k),
                        1 => json!("long words ".repeat(60_000)),
                        _ => deep(120),
                    });
                    let mut ls = lines.clone();
                    ls[i] = m.to_string();
                    run(agent, &format!("{name}, line {i}, value {at} {how}"), &ls);
                }
            }
        }
    }
}

