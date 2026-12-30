//! The steps fold (missionView.ts `buildThread`, the `pieces` loop): what a teammate said breaks the turn, and the
//! steps taken between are one line. A thought that says something starts a new line (0.492); a thought with no words
//! folds into the line it sits in and still shows there (0.571, Antigravity thinks before every call).
use crate::ledger::{Item, Status};

/// One steps line: the indices (into the thread's items) of the thoughts and calls it holds, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepsGroup {
    pub items: Vec<usize>,
    pub position: GroupPosition,
}

/// In the currently running turn only (missionView.ts:4201–4222).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupPosition {
    #[default]
    Ordinary,
    Live,
    Superseded,
}

fn says_something(item: &Item) -> bool {
    matches!(item, Item::Thought { text, .. } if !text.trim().is_empty())
}

fn is_step(item: &Item) -> bool {
    matches!(item, Item::Thought { .. } | Item::Tool { .. })
}

/// Group a turn's items into steps lines. While `running`, a call still going is the live line's and is left out.
pub fn fold_steps(items: &[Item], running: bool) -> Vec<StepsGroup> {
    let mut out = Vec::new();
    let mut group: Vec<usize> = Vec::new();
    let flush = |group: &mut Vec<usize>, out: &mut Vec<StepsGroup>| {
        let shown: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&i| !(running && matches!(&items[i], Item::Tool { status: Status::Running, .. })))
            .collect();
        if !shown.is_empty() {
            out.push(StepsGroup { items: shown, position: GroupPosition::Ordinary });
        }
        group.clear();
    };
    for (index, item) in items.iter().enumerate() {
        match item {
            Item::Assistant { .. } | Item::User(_) | Item::Handoff { .. } | Item::CarryOn { .. } => flush(&mut group, &mut out),
            _ if says_something(item) => {
                flush(&mut group, &mut out);
                group.push(index);
            }
            _ if is_step(item) => group.push(index),
            _ => {}
        }
    }
    flush(&mut group, &mut out);
    out
}

/// What the thread draws for a turn, in the order it happened (missionView.ts `buildThread`, 0.491): each thing said,
/// then the steps taken before the next thing said as lines, the way Claude Code draws a turn, while it runs and after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// An item drawn as itself: a message, the person's words, a note, the turn's foot.
    Item(usize),
    /// A steps line; `run` is the index the run of steps it belongs to began at (its place, kept as it grows).
    Steps { run: usize, group: StepsGroup },
}

/// A message with nothing on screen once its blocks are taken out, and nothing handed over or refused (`shownText`
/// empty, no `handedNow`, no `refused`): it does not split the steps around it, and is not drawn.
pub fn says_nothing_on_screen(item: &Item, running: bool) -> bool {
    let Item::Assistant { text, r#final, .. } = item else { return false };
    let settled = *r#final || !running;
    crate::protocol_tags::shown_text_shared(text).trim().is_empty()
        && !(settled && !crate::protocol_tags::parse_file_blocks(text).is_empty())
        && !(settled && !crate::protocol_tags::refused_file_lines(text).is_empty())
}

/// Whether the message at `index` asks something and its turn said more afterwards. Only a turn's last finished message
/// becomes the question card, so this one keeps its question as words
/// ([`crate::protocol_tags::shown_text_question_kept`]), even when the question is all it says.
pub fn went_on_after_asking(items: &[Item], index: usize) -> bool {
    matches!(&items[index], Item::Assistant { text, .. } if text.contains("<locust-ask"))
        && items[index + 1..]
            .iter()
            .take_while(|item| !matches!(item, Item::User(_) | Item::CheckFix { .. }))
            .any(|item| matches!(item, Item::Assistant { r#final: true, text, .. } if !text.trim().is_empty()))
}

/// A row the host added after the run ended: in no steps line, only in the foot's files.
fn after_end(item: &Item) -> bool {
    matches!(item, Item::Tool { detail, .. } if detail.after_end)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static THREAD_PIECE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn take_thread_piece_calls() -> usize { THREAD_PIECE_CALLS.with(|count| count.replace(0)) }

/// The turn's items as the thread draws them. A message stands where it BEGAN (the ledger holds it at its first piece),
/// so narration restated after the next call stays before it; a message with nothing on screen neither splits the steps
/// nor draws; a row born after the run ended is left to the foot; and a call still going is the live line's.
pub fn thread_pieces(items: &[Item], running: bool) -> Vec<Piece> {
    #[cfg(any(test, feature = "test-hooks"))]
    THREAD_PIECE_CALLS.with(|count| count.set(count.get() + 1));
    thread_pieces_inner(items, running, running)
}

fn thread_pieces_inner(items: &[Item], running: bool, mark_live: bool) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    let flush = |run: &mut Vec<usize>, out: &mut Vec<Piece>| {
        if let Some(&start) = run.first() {
            let held: Vec<Item> = run.iter().map(|&i| items[i].clone()).collect();
            for group in fold_steps(&held, running) {
                out.push(Piece::Steps { run: start, group: StepsGroup { items: group.items.iter().map(|&i| run[i]).collect(), position: group.position } });
            }
        }
        run.clear();
    };
    for (index, item) in items.iter().enumerate() {
        if after_end(item) || (says_nothing_on_screen(item, running) && !went_on_after_asking(items, index)) {
            continue;
        }
        if is_step(item) {
            run.push(index);
            continue;
        }
        flush(&mut run, &mut out);
        out.push(Piece::Item(index));
    }
    flush(&mut run, &mut out);
    limit_first(items, &mut out);
    if mark_live {
        // Ignore preceding turns and the activity foot; only a later spoken reply ends
        // the newest group's live phase. A file-only reply is not an agent-message.
        let start = items.iter().rposition(|item| matches!(item, Item::User(_) | Item::CheckFix { .. })).map_or(0, |at| at + 1);
        let in_current_turn = |piece: &Piece| matches!(piece, Piece::Steps { group, .. } if group.items[0] >= start);
        if let Some(last) = out.iter().rposition(in_current_turn) {
            let talking = out[last + 1..].iter().any(|piece| match piece {
                Piece::Item(i) => matches!(&items[*i], Item::Assistant { text, .. } if !crate::protocol_tags::shown_text_shared(text).is_empty()),
                _ => false,
            });
            for (at, piece) in out.iter_mut().enumerate().take(last + 1) {
                if let Piece::Steps { group, .. } = piece
                    && group.items[0] >= start
                {
                    group.position = if at < last {
                        GroupPosition::Superseded
                    } else if talking {
                        GroupPosition::Ordinary
                    } else {
                        GroupPosition::Live
                    };
                }
            }
        }
    }
    out
}

/// Immutable step groups and their drawing indexes for one logical turn.
struct PreparedRows {
    pieces: Vec<Piece>,
    alone: std::collections::HashSet<usize>,
    steps: std::collections::HashMap<usize, Vec<StepsGroup>>,
}
impl PreparedRows {
    fn new(items: &[Item], start: usize, running: bool, mark_live: bool) -> Self {
        let mut pieces = if running == mark_live {
            thread_pieces(items, running)
        } else {
            thread_pieces_inner(items, running, mark_live)
        };
        let mut alone = std::collections::HashSet::new();
        let mut steps = std::collections::HashMap::<usize, Vec<StepsGroup>>::new();
        for piece in &mut pieces {
            match piece {
                Piece::Item(index) => { *index += start; alone.insert(*index); }
                Piece::Steps { run, group } => {
                    *run += start;
                    for index in &mut group.items { *index += start; }
                    steps.entry(*run).or_default().push(group.clone());
                }
            }
        }
        Self { pieces, alone, steps }
    }
}

struct PreparedTurn {
    start: usize,
    end: usize,
    resting: PreparedRows,
    running: PreparedRows,
}

/// Held by a Session, shared with its window while the reader is away at
/// work. User and CheckFix are the fold/limit/live-position boundaries;
/// Handoff is deliberately NOT a boundary for live positions. Old turns
/// have both running and resting variants because historical stale tools and
/// finality of file-only replies are affected by the displayed running flag.
pub struct HistoryProjection {
    turns: Vec<std::sync::Arc<PreparedTurn>>,
}

impl HistoryProjection {
    /// The prefix is known unchanged by Session's projection boundary, not
    /// inferred from a tip name or a length. Never reuse its final logical
    /// turn: an extension can join that turn (including a stitched handoff).
    pub fn update(previous: Option<&Self>, known_prefix: usize, items: &[Item]) -> Self {
        let mut turns = previous.into_iter().flat_map(|prev| {
            prev.turns.iter().take(prev.turns.len().saturating_sub(1))
        }).take_while(|turn| turn.end < known_prefix && turn.end < items.len()).cloned().collect::<Vec<_>>();
        let mut start = turns.last().map_or(0, |turn| turn.end);
        let append = |turns: &mut Vec<std::sync::Arc<PreparedTurn>>, start, end| {
            let turn = &items[start..end];
            let last = end == items.len();
            turns.push(std::sync::Arc::new(PreparedTurn {
                start, end,
                resting: PreparedRows::new(turn, start, false, false),
                running: PreparedRows::new(turn, start, true, last),
            }));
        };
        // The first item in each new slice is its own boundary. A prefix
        // whose last turn has no following User/CheckFix is rebuilt above.
        for index in start.saturating_add(1)..items.len() {
            if matches!(items[index], Item::User(_) | Item::CheckFix { .. }) {
                append(&mut turns, start, index);
                start = index;
            }
        }
        if start < items.len() { append(&mut turns, start, items.len()); }
        Self { turns }
    }

    pub fn view(&self, running: bool) -> HistoryRows<'_> { HistoryRows { projection: Some(self), cold: None, running } }
}

pub struct HistoryRows<'a> {
    projection: Option<&'a HistoryProjection>,
    cold: Option<PreparedRows>,
    running: bool,
}

impl<'a> HistoryRows<'a> {
    /// Synthetic or provisional transcript: no installed worker receipt.
    pub fn cold(items: &[Item], running: bool) -> Self {
        Self { projection: None, cold: Some(PreparedRows::new(items, 0, running, running)), running }
    }
    fn rows<'b>(&self, turn: &'b PreparedTurn) -> &'b PreparedRows {
        if self.running { &turn.running } else { &turn.resting }
    }
    fn rows_at(&self, index: usize) -> Option<&PreparedRows> {
        if let Some(rows) = &self.cold { return Some(rows); }
        let turns = &self.projection?.turns;
        let turn = turns.get(turns.partition_point(|turn| turn.end <= index))?;
        (turn.start <= index).then(|| self.rows(turn))
    }
    pub fn pieces(&self) -> impl DoubleEndedIterator<Item = &Piece> + '_ {
        self.cold.iter().flat_map(|rows| rows.pieces.iter()).chain(
            self.projection.iter().flat_map(|projection| projection.turns.iter())
                .flat_map(move |turn| self.rows(turn).pieces.iter())
        )
    }
    pub fn drawn_alone(&self, index: usize) -> bool {
        self.rows_at(index).is_some_and(|rows| rows.alone.contains(&index))
    }
    pub fn steps_at(&self, index: usize) -> Option<&[StepsGroup]> {
        self.rows_at(index)?.steps.get(&index).map(Vec::as_slice)
    }
}

/// A turn's limit card stands above the turn's work: missionView.ts `buildThread` pushes the `limit` item while it reads
/// the turn's events (:3803-3836 at 3f8b2e0b2), and the plan (:3958), the steps lines (:4071) and the messages (:4115)
/// only after that loop. So each limit moves up to before its turn's first steps line, message or plan, in its own order;
/// the person's words (or a fix Locust sent, or a handoff) begin the next turn and nothing crosses them.
fn limit_first(items: &[Item], out: &mut Vec<Piece>) {
    let mut first_work: Option<usize> = None;
    for at in 0..out.len() {
        let item = match out[at] {
            Piece::Item(i) => Some(&items[i]),
            Piece::Steps { .. } => None,
        };
        match item {
            Some(Item::User(_) | Item::CheckFix { .. } | Item::Handoff { .. }) => first_work = None,
            Some(Item::Limit { .. }) => {
                if let Some(to) = first_work {
                    let limit = out.remove(at);
                    out.insert(to, limit);
                    first_work = Some(to + 1);
                }
            }
            None | Some(Item::Assistant { .. } | Item::Plan { .. }) => {
                first_work.get_or_insert(at);
            }
            Some(_) => {}
        }
    }
}

/// The line's own words when one of its thoughts leads with a headline (`stepsLine`: `headline ??= thoughtHeadline(..)`,
/// the first one wins, and it is the whole line, 0.610). None leaves the counts line to the caller.
pub fn group_headline(items: &[Item], group: &StepsGroup) -> Option<String> {
    group.items.iter().find_map(|&i| match &items[i] {
        Item::Thought { text, .. } => crate::thread_words::thought_headline(text),
        _ => None,
    })
}

/// A turn that only planned (`touchedNothing`): it had no activity at all, so its plan is the answer and draws as a
/// plain list; with any call or thought in the turn the plan's outcomes are drawn.
pub fn touched_nothing(items: &[Item]) -> bool {
    !items.iter().any(is_step)
}

/// How many of a plan's steps finished (`doneCount`).
pub fn plan_done_count(steps: &[crate::ledger::PlanStep]) -> usize {
    steps.iter().filter(|step| step.state == "done").count()
}

#[cfg(test)]
#[path = "limit_above_steps_tests.rs"]
mod limit_above_steps_tests;

#[cfg(test)]
mod prepared_history_tests {
    use super::*;
    use crate::ledger::{Metadata, PlanStep, ToolDetail};

    /// A message that is only a question has nothing on screen beside its card. Once its turn says more there is no card,
    /// and the question has a place of its own in the thread.
    #[test]
    fn a_message_that_only_asks_has_its_place_once_the_turn_went_on() {
        let ask = "<locust-ask>\nWhich file is right?\n- Keep notes.md\n- Keep NOTES.txt\n</locust-ask>";
        let asked = vec![Item::User("Which one?".into()), said("a", ask, true)];
        assert_eq!(thread_pieces(&asked, false), [Piece::Item(0)], "the card asks it");
        let mut went_on = asked.clone();
        went_on.push(said("b", "I will wait.", true));
        assert_eq!(thread_pieces(&went_on, false), [Piece::Item(0), Piece::Item(1), Piece::Item(2)]);
        // The person's next message ends the turn: what is said after it is another turn's.
        let mut answered = asked;
        answered.extend([Item::User("notes.md".into()), said("b", "Kept it.", true)]);
        assert_eq!(thread_pieces(&answered, false), [Piece::Item(0), Piece::Item(2), Piece::Item(3)]);
    }

    fn tool(id: &str, status: Status) -> Item {
        Item::Tool { name: "read_file".into(), status, summary: id.into(), detail: Box::new(ToolDetail { id: id.into(), ..Default::default() }) }
    }
    fn said(id: &str, words: &str, final_: bool) -> Item {
        Item::Assistant { item_id: id.into(), text: words.into(), r#final: final_ }
    }

    fn equal(projection: &HistoryProjection, items: &[Item]) {
        for running in [false, true] {
            let actual = projection.view(running);
            let fresh = thread_pieces(items, running);
            assert_eq!(actual.pieces().cloned().collect::<Vec<_>>(), fresh, "same rows and group positions");
            for index in 0..items.len() {
                assert_eq!(actual.drawn_alone(index), fresh.iter().any(|p| matches!(p, Piece::Item(at) if *at == index)));
                let groups = fresh.iter().filter_map(|p| match p {
                    Piece::Steps { run, group } if *run == index => Some(group.clone()),
                    _ => None,
                }).collect::<Vec<_>>();
                assert_eq!(actual.steps_at(index).unwrap_or(&[]), groups.as_slice());
            }
        }
    }

    #[test]
    fn job207_step_projection_preserves_rows_through_append_handoff_and_backdated_changes() {
        let mut items = vec![
            Item::User("First".into()),
            tool("one", Status::Running), // a stale unfinished call from history
            said("first-answer", "Answer", true),
            Item::Limit { kind: "quota-exhausted".into(), text: "A limit".into() },
            Item::User("Second".into()),
            Item::Thought { id: "thought".into(), text: "Consider the result".into(), duration_ms: Some(3) },
            tool("two", Status::Done),
            Item::Plan { id: "plan".into(), steps: vec![PlanStep { text: "Check it".into(), state: "done".into() }], finished: true, stopped: false, proposed: false },
            Item::User("Second".into()), // sent-again prompt, same item locations
            tool("three", Status::Running),
            Item::Handoff { from: Box::new(Metadata { mission_id: "m_before".into(), ..Default::default() }), to: Box::new(Metadata { mission_id: "m_after".into(), ..Default::default() }) },
            Item::Thought { id: "next".into(), text: "Next step".into(), duration_ms: None },
            tool("four", Status::Running),
        ];
        // Append one ledger item at a time, including the seams and the
        // still-open calls, and compare every intermediate drawing index.
        let mut first = HistoryProjection::update(None, 0, &[]);
        for end in 1..=items.len() {
            first = HistoryProjection::update(Some(&first), end - 1, &items[..end]);
            equal(&first, &items[..end]);
        }
        let before = items.len();
        items.push(said("last-answer", "Streaming", false));
        let appended = HistoryProjection::update(Some(&first), before, &items);
        assert!(std::sync::Arc::ptr_eq(&first.turns[0], &appended.turns[0]));
        assert!(std::sync::Arc::ptr_eq(&first.turns[1], &appended.turns[1]));
        assert!(!std::sync::Arc::ptr_eq(first.turns.last().unwrap(), appended.turns.last().unwrap()));
        equal(&appended, &items);
        items.push(Item::CheckFix { command: "check".into(), fix: 1, of: 2, prompt: "Check again".into() });
        items.push(tool("five", Status::Done));
        let advanced = HistoryProjection::update(Some(&appended), before, &items);
        equal(&advanced, &items);
        items[1] = tool("one", Status::Done);
        let changed = HistoryProjection::update(Some(&advanced), 0, &items);
        assert!(!std::sync::Arc::ptr_eq(&advanced.turns[0], &changed.turns[0]));
        equal(&changed, &items);
        // Rewrite exactly at a formerly known boundary: if the next user
        // bubble disappears, the limit/fold can again span that position.
        items[4] = tool("new seam", Status::Running);
        let rewritten = HistoryProjection::update(Some(&changed), 4, &items);
        equal(&rewritten, &items);
    }
}
