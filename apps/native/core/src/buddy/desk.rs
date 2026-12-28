//! What is on the buddy's desk: what Claude is doing right now, for the computer's screen, and the helpers (subagents)
//! at work beside it. Claude Code names the helper on every event one sends, and lists the ones still running when a
//! turn ends, so a missed event is put right by the next turn's end. Pure: hook payloads and times in, the desk out.
use serde_json::Value;

/// What the computer's screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Thinking,
    Command,
    Edit,
    Read,
    Web,
    /// Any other tool.
    Tool,
    /// Its helpers are at work and it waits on them.
    Team,
    /// The conversation is being compacted.
    Packing,
    Asking,
    Stuck,
    Done,
}

/// The screen for a tool, by its name alone: what it was asked to do is never looked at.
pub fn screen_for(tool: &str) -> Screen {
    match tool {
        "Bash" | "PowerShell" | "BashOutput" | "KillShell" | "Monitor" => Screen::Command,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Screen::Edit,
        "Read" | "Glob" | "Grep" | "LS" | "LSP" | "ToolSearch" | "Skill" => Screen::Read,
        "WebFetch" | "WebSearch" => Screen::Web,
        "Agent" | "Task" | "Workflow" => Screen::Team,
        "AskUserQuestion" | "ExitPlanMode" | "TodoWrite" => Screen::Thinking,
        _ => {
            let name = tool.to_ascii_lowercase();
            let browser = ["browser", "chrome", "safari", "claufari", "playwright"].iter().any(|word| name.contains(word));
            if name.starts_with("mcp__") && browser { Screen::Web } else { Screen::Tool }
        }
    }
}

/// How long a finished tool stays on the screen before it goes back to thinking: many take a few milliseconds.
pub const LINGERS_MS: u64 = 1_500;
/// How long a helper that is done stays, for its hop and to leave.
pub const LEAVES_MS: u64 = 1_500;
/// A compaction still going after this long was given up.
const PACKS_AT_MOST_MS: u64 = 10 * 60_000;
/// The most helpers kept for one session.
const MOST: usize = 64;
/// How many helpers that have gone are remembered, so a late event does not bring one back.
const GONE: usize = 64;

/// A subagent at work.
#[derive(Debug, Clone, PartialEq)]
pub struct Helper {
    pub id: String,
    /// What it was sent to do, in Claude's few words; its kind until that is known.
    pub name: String,
    /// Counts the session's helpers from 0, so each keeps its own look while others come and go.
    pub number: u32,
    pub began_ms: u64,
    /// It waits for the person's yes.
    pub asks: bool,
    pub done_ms: Option<u64>,
}

/// One session's desk.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Desk {
    pub helpers: Vec<Helper>,
    /// The main conversation's tools under way, oldest first.
    running: Vec<(String, Screen, u64)>,
    /// The last one to end, and when.
    last: Option<(Screen, u64, u64)>,
    began_ms: u64,
    packing_ms: Option<u64>,
    gone: Vec<String>,
    /// Those of `gone` that nobody said were done: the turn was cut off with no word of them.
    unsaid: Vec<String>,
    born: u32,
}

fn text<'a>(body: &'a Value, field: &str) -> &'a str {
    body.get(field).and_then(Value::as_str).unwrap_or_default()
}

impl Desk {
    /// Takes one hook payload of this session's.
    pub fn heard(&mut self, body: &Value, now: u64) {
        let (agent, kind, tool) = (text(body, "agent_id"), text(body, "agent_type"), text(body, "tool_name"));
        let from_helper = !agent.is_empty();
        match text(body, "hook_event_name") {
            "SubagentStart" if from_helper => {
                self.back(agent);
                self.join(agent, kind, now);
            }
            "SubagentStop" if from_helper => self.leave(agent, now),
            "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" if from_helper => {
                // It starts something, so it outlived the turn; a tool ending may be only what was cut off.
                if text(body, "hook_event_name") == "PreToolUse" && self.unsaid.iter().any(|id| id == agent) {
                    self.back(agent);
                }
                if let Some(helper) = self.join(agent, kind, now) {
                    helper.asks = false;
                }
            }
            "PermissionRequest" if from_helper => {
                if let Some(helper) = self.join(agent, kind, now) {
                    helper.asks = true;
                }
            }
            _ if from_helper => {}
            "UserPromptSubmit" => {
                (self.running, self.last, self.packing_ms, self.began_ms) = (Vec::new(), None, None, now);
            }
            "PreToolUse" => self.running.push((text(body, "tool_use_id").to_owned(), screen_for(tool), now)),
            "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
                self.ended(text(body, "tool_use_id"), now);
                if matches!(tool, "Agent" | "Task") {
                    self.sent(body, now);
                }
            }
            "PreCompact" => self.packing_ms = Some(now),
            "PostCompact" => self.packing_ms = None,
            "Stop" | "StopFailure" | "Interrupt" => {
                (self.running, self.last, self.packing_ms) = (Vec::new(), None, None);
                self.only(body.get("background_tasks").and_then(Value::as_array), now);
            }
            _ => {}
        }
    }

    /// The helper `id`, here from now on if it was not; `None` for one that has gone, or with no room.
    fn join(&mut self, id: &str, kind: &str, now: u64) -> Option<&mut Helper> {
        if self.gone.iter().any(|gone| gone == id) {
            return None;
        }
        let at = match self.helpers.iter().position(|helper| helper.id == id) {
            Some(at) => at,
            None if self.helpers.len() >= MOST => return None,
            None => {
                let number = self.born;
                self.born += 1;
                self.helpers.push(Helper { id: id.to_owned(), name: kind.to_owned(), number, began_ms: now, asks: false, done_ms: None });
                self.helpers.len() - 1
            }
        };
        // Sent off again while it was still leaving.
        self.helpers[at].done_ms = None;
        Some(&mut self.helpers[at])
    }

    /// The person has answered: no helper waits any more.
    pub fn answered(&mut self) {
        for helper in &mut self.helpers {
            helper.asks = false;
        }
    }

    /// `id` is at work after all.
    fn back(&mut self, id: &str) {
        self.gone.retain(|gone| gone != id);
        self.unsaid.retain(|gone| gone != id);
    }

    fn leave(&mut self, id: &str, now: u64) {
        if self.gone.iter().any(|gone| gone == id) {
            return;
        }
        self.gone.push(id.to_owned());
        if self.gone.len() > GONE {
            let oldest = self.gone.remove(0);
            self.unsaid.retain(|id| *id != oldest);
        }
        if let Some(helper) = self.helpers.iter_mut().find(|helper| helper.id == id) {
            (helper.asks, helper.done_ms) = (false, Some(now));
        }
    }

    /// Claude's Agent tool came back: with a helper just sent off (and what for), or with one that is done.
    fn sent(&mut self, body: &Value, now: u64) {
        let Some(response) = body.get("tool_response") else { return };
        let id = text(response, "agentId");
        if id.is_empty() {
            return;
        }
        if text(response, "status") != "async_launched" {
            return self.leave(id, now);
        }
        let kind = body.get("tool_input").map(|input| text(input, "subagent_type")).unwrap_or_default();
        let name = text(response, "description");
        if let Some(helper) = self.join(id, kind, now)
            && !name.is_empty()
        {
            helper.name = name.to_owned();
        }
    }

    /// A turn ended: only the helpers Claude Code lists as running are still at it. With no list they all leave, and one
    /// that goes on comes back with its next tool.
    fn only(&mut self, tasks: Option<&Vec<Value>>, now: u64) {
        let running: Vec<(&str, &str)> = tasks
            .into_iter()
            .flatten()
            .filter(|task| matches!(text(task, "type"), "subagent" | "teammate") && text(task, "status") == "running")
            .map(|task| (text(task, "id"), text(task, "agent_type")))
            .collect();
        let over: Vec<String> = self.helpers.iter().filter(|h| h.done_ms.is_none() && !running.iter().any(|(id, _)| *id == h.id)).map(|h| h.id.clone()).collect();
        for id in over {
            self.leave(&id, now);
            if tasks.is_none() {
                self.unsaid.push(id);
            }
        }
        for (id, kind) in running {
            self.back(id);
            self.join(id, kind, now);
        }
    }

    fn ended(&mut self, id: &str, now: u64) {
        if let Some(at) = self.running.iter().position(|(running, _, _)| running == id) {
            let (_, screen, began) = self.running.remove(at);
            self.last = Some((screen, began, now));
        }
    }

    /// Lets the helpers go that have had their hop, and a compaction that never said it was over.
    pub fn prune(&mut self, now: u64) {
        self.packing_ms.take_if(|since| now.saturating_sub(*since) >= PACKS_AT_MOST_MS);
        self.helpers.retain(|helper| helper.done_ms.is_none_or(|done| now.saturating_sub(done) < LEAVES_MS));
    }

    /// Whether something is going on with no turn under way: helpers sent to the background, or the conversation packed.
    pub fn busy(&self) -> bool {
        self.packing_ms.is_some() || !self.helpers.is_empty()
    }

    /// What the screen shows while a turn is under way, and since when.
    pub fn working(&self, now: u64) -> (Screen, u64) {
        if let Some(since) = self.packing_ms {
            return (Screen::Packing, since);
        }
        if let Some((_, screen, since)) = self.running.last() {
            return (*screen, *since);
        }
        match self.last {
            Some((screen, began, ended)) if now.saturating_sub(ended) < LINGERS_MS => (screen, began),
            Some((_, _, ended)) => (Screen::Thinking, ended + LINGERS_MS),
            None => (Screen::Thinking, self.began_ms),
        }
    }

    /// The same between turns.
    pub fn between_turns(&self) -> Option<(Screen, u64)> {
        match self.packing_ms {
            Some(since) => Some((Screen::Packing, since)),
            None => self.helpers.first().map(|first| (Screen::Team, first.began_ms)),
        }
    }

    /// When the screen changes by itself: a finished tool gives way to thinking, a helper has had its hop.
    pub fn next_change(&self, now: u64) -> Option<u64> {
        let lingers = self.last.filter(|_| self.running.is_empty()).map(|(_, _, ended)| ended + LINGERS_MS).filter(|at| *at > now);
        self.helpers.iter().filter_map(|h| h.done_ms).map(|done| (done + LEAVES_MS).max(now + 1)).chain(lingers).min()
    }
}

#[cfg(test)]
#[path = "the_desk_shows_the_work_and_the_helpers_tests.rs"]
mod the_desk_shows_the_work_and_the_helpers_tests;
