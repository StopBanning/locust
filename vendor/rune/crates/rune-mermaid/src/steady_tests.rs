use std::collections::HashMap;
use std::rc::Rc;

use crate::canvas::Scene;
use crate::scenes::{Cache, SCENES, growing as growing_scene};
use crate::{DiagramStyle, scene};

/// A reply's flowchart whose fourth line pulls `On` a rank further, which used to leave the
/// diagram shorter for one line (119, 90, 119, 156 tall).
const RETRIES: &str = "flowchart LR
  Drop[Socket drops] --> R1[Retry at once]
  R1 -->|ok| On[Online]
  R1 -->|fails| R2[Back off 1 s]
  R2 -->|ok| On
  R2 -->|fails| Off[Offline]
  Off -->|retry| R2
";

/// Each node's centre, before the scene shrinks to fit.
fn centres(s: &Scene) -> HashMap<String, [f32; 2]> {
    s.pieces
        .iter()
        .filter(|p| p.key.starts_with("n:") && !p.key.contains('.'))
        .map(|p| (p.key.clone(), [p.at[0] + p.size[0] / 2.0, p.at[1] + p.size[1] / 2.0]))
        .collect()
}

/// Each prefix of `src`, a line longer each time, built as it streams in.
fn stream(src: &str) -> Vec<Rc<Scene>> {
    let lines: Vec<&str> = src.lines().collect();
    (2..=lines.len())
        .filter_map(|k| growing_scene(&(lines[..k].join("\n") + "\n"), &DiagramStyle::neutral(true), None))
        .collect()
}

/// How far any node moves back along an axis it has already moved along the other way.
fn worst_reversal(scenes: &[&Scene]) -> (f32, String) {
    let mut paths: HashMap<String, Vec<[f32; 2]>> = HashMap::new();
    for s in scenes {
        for (k, c) in centres(s) {
            paths.entry(k).or_default().push(c);
        }
    }
    let mut worst = (0.0, String::new());
    for (k, path) in &paths {
        for axis in 0..2 {
            let (mut lo, mut hi, mut up, mut down) = (f32::MAX, f32::MIN, 0.0f32, 0.0f32);
            for p in path {
                let v = p[axis];
                // Back from the furthest point either way.
                up = up.max(hi - v);
                down = down.max(v - lo);
                lo = lo.min(v);
                hi = hi.max(v);
            }
            let back = up.min(down);
            if back > worst.0 {
                worst = (back, format!("{k} axis {axis}: {path:?}"));
            }
        }
    }
    worst
}

/// A top-down chart with a subgraph, a merge and a loop back.
const DEPLOY: &str = "flowchart TD
  A[Push] --> B{Tests pass?}
  B -->|no| C[Fix]
  C --> A
  B -->|yes| D[Build image]
  subgraph Ship
    D --> E[Canary]
    E --> F[Roll out]
  end
  E -->|errors| G[Roll back]
  G --> C
  F --> H([Done])
";

/// A state diagram whose later lines add states beside and before the first ones.
const CONNECTION: &str = "stateDiagram-v2
  [*] --> Idle
  Idle --> Connecting: open
  Connecting --> Open: ok
  Connecting --> Backoff: fail
  Backoff --> Connecting: timer
  Open --> Closing: close
  Open --> Backoff: drop
  Closing --> [*]
";

#[test]
fn a_streaming_diagram_only_grows() {
    for src in [RETRIES, DEPLOY, CONNECTION] {
        let scenes = stream(src);
        assert!(scenes.len() >= 2, "multiple prefixes draw: {src}");
        assert!(!centres(scenes.last().unwrap()).is_empty(), "the final prefix has nodes: {src}");
        let sizes: Vec<[f32; 2]> = scenes.iter().map(|s| s.size).collect();
        assert!(sizes.windows(2).all(|w| w[1][0] >= w[0][0] - 0.01 && w[1][1] >= w[0][1] - 0.01), "it never shrinks: {sizes:?}\n{src}");
        let (back, which) = worst_reversal(&scenes.iter().map(|s| &**s).collect::<Vec<_>>());
        assert!(back <= 1.0, "no node doubles back more than a point: {back} at {which}\n{src}");
    }
}

#[test]
fn a_finished_stream_lays_out_as_if_it_never_streamed() {
    let paint = DiagramStyle::neutral(true);
    let before = scene(RETRIES, &paint, None).unwrap();
    let streamed = stream(RETRIES);
    let after = scene(RETRIES, &paint, None).unwrap();
    assert_eq!(centres(&before), centres(&after), "a streaming build leaves nothing behind for the next build");
    assert_eq!(before.size, after.size);
    assert!(!streamed.is_empty());
}

#[test]
fn a_growing_build_is_the_same_however_many_lines_arrived_at_once() {
    let paint = DiagramStyle::neutral(true);
    let by_line = stream(RETRIES).pop().unwrap();
    SCENES.with_borrow_mut(|c| *c = Cache::default());
    let at_once = growing_scene(RETRIES, &paint, None).unwrap();
    assert_eq!(centres(&by_line), centres(&at_once));
    assert_eq!(by_line.size, at_once.size);
}

#[test]
fn nodes_keep_their_places_by_name_when_one_before_them_becomes_a_subgraph() {
    // `S` starts as a node and turns into a frame, so `W` and `Y` each move up the node list.
    let scenes = stream("graph TD\n  X -->|in| S\n  S --> W\n  W -->|out| Y\n  subgraph S\n    D\n  end\n");
    assert!(scenes.len() >= 2, "multiple prefixes draw");
    assert!(!centres(scenes.last().unwrap()).is_empty(), "the final prefix has nodes");
    let (back, which) = worst_reversal(&scenes.iter().map(|s| &**s).collect::<Vec<_>>());
    assert!(back <= 1.0, "no node doubles back more than a point: {back} at {which}");
}

/// Streams `src` a line at a time from line `from` (the lines before it arrive at once), as a reply brings it, and
/// counts the sources read and the diagrams drawn up to the first line it is refused at and after it; then the
/// lines from `from` to that refusal that left it drawn as it was.
fn steps(src: &str, from: impl Fn(usize) -> usize) -> ([usize; 2], [usize; 2], usize) {
    let style = DiagramStyle::neutral(false);
    let lines: Vec<&str> = src.lines().collect();
    let prefix = |k: usize| lines[..k].join("\n") + "\n";
    let refused = (2..=lines.len()).find(|&k| !crate::supported(&prefix(k))).expect("refused for its size");
    let from = from(refused).max(2);
    assert!(growing_scene(&prefix(from - 1), &style, None).is_some() || from == 2);
    let unchanged = (from.max(3)..refused).filter(|&k| format!("{:?}", crate::parse(&prefix(k)).map(|p| (p.title, p.diagram)))
        == format!("{:?}", crate::parse(&prefix(k - 1)).map(|p| (p.title, p.diagram)))).count();
    let count = || (crate::READS.with(|n| n.get()), crate::DRAWS.with(|n| n.get()));
    let (r0, d0) = count();
    for k in from..refused {
        assert!(growing_scene(&prefix(k), &style, None).is_some(), "line {k} draws");
    }
    let (r1, d1) = count();
    for k in refused..=lines.len() {
        assert!(growing_scene(&prefix(k), &style, None).is_none(), "line {k} is refused");
    }
    let (r2, d2) = count();
    ([r1 - r0, r2 - r1], [d1 - d0, d2 - d1], unchanged)
}

#[test]
fn a_big_diagram_streaming_in_draws_only_lines_that_change_it_and_stops_reading_once_too_big() {
    // A gitGraph of 450 commits, an erDiagram of 200 entities ten attributes wide, and a treeView that goes deeper
    // than it may, each with lines (a checkout, a closing brace, a comment) that leave the drawing as it was.
    let mut git = String::from("gitGraph\n");
    for i in 0..450 {
        if i % 40 == 5 {
            git += &format!("branch b{i}\ncheckout b{i}\n");
        }
        if i % 40 == 25 {
            git += "checkout main\n%% back on main\n";
        }
        git += &format!("commit id: \"c{i}\"\n");
    }
    let mut er = String::from("erDiagram\n");
    for i in 0..200 {
        er += &format!("E{i} {{\n");
        for a in 0..10 {
            er += &format!("  string attribute_with_a_long_name_{a} \"a comment that makes it wide\"\n");
        }
        er += "}\n%% next\n";
        if i > 0 {
            er += &format!("E{} ||--o{{ E{i} : has\n", i - 1);
        }
    }
    let mut tree = String::from("treeView-beta\n");
    for depth in 0..12 {
        for j in 0..25 {
            tree += &format!("{}n{depth}_{j}\n", "  ".repeat(depth));
            if j % 5 == 0 {
                tree += "%% more\n";
            }
        }
    }
    // Each line of the erDiagram lays all 160 entities it draws out again, so only its last 40 lines arrive one by one.
    let from_start = |_| 2;
    let near_the_end = |refused: usize| refused - 40;
    for (kind, src, from) in [("gitGraph", &git, &from_start as &dyn Fn(usize) -> usize), ("erDiagram", &er, &near_the_end), ("treeView", &tree, &from_start)] {
        let (reads, draws, unchanged) = steps(src, from);
        let lines = src.lines().count();
        eprintln!("{kind}: {lines} lines, reads {reads:?}, draws {draws:?}, {unchanged} lines changed nothing");
        assert!(unchanged >= 3, "{kind}: the stream has lines that change nothing");
        // Each line read once up to the refusal; none read after it.
        assert_eq!(reads[1], 1, "{kind}: read once more, at the line it is refused at, and never again");
        // A line that leaves the diagram as it was is not laid out again.
        assert!(draws[0] + unchanged <= reads[0], "{kind}: {draws:?} drawn, {unchanged} unchanged, {reads:?} read");
        assert_eq!(draws[1], 0, "{kind}");
    }
}

/// Past its size with the dates it reads so far, a Gantt chart is read again: a later `dateFormat` drops them.
#[test]
fn a_gantt_chart_refused_for_its_size_is_read_again_as_its_date_format_changes() {
    let mut src = String::from("gantt\ndateFormat DD-MM-YYYY\n");
    for i in 0..crate::MAX_ITEMS + 5 {
        src += &format!("Task {i} :25-02-2026, 3d\n");
    }
    assert!(growing_scene(&src, &DiagramStyle::neutral(true), None).is_none(), "too many tasks");
    src += "dateFormat HH:mm\nLast :12:30, 5m\n";
    assert!(crate::scene(&src, &DiagramStyle::neutral(true), None).is_some(), "the finished chart draws");
    assert!(growing_scene(&src, &DiagramStyle::neutral(true), None).is_some(), "and so does the arriving one");
}
