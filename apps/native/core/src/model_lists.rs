//! Which routes a launch may start runs on (Electron `main/free-routes.ts`): a window a test drive opened may start runs
//! on free routes only. Which routes are free is `scout::host::is_free_route`; this is whether the launch is held to them.
//!
//! The rule for every drive of the app is "spend nothing you were not given". Every script that drives the app takes
//! the window over with `--remote-debugging-port` (`agent_updates::may_update_agents` reads the same switch), and nobody
//! using Locust launches it that way; the drive harness also sets `LOCUST_FREE_ONLY=1`. `LOCUST_SPEND=1`, set by the
//! person running a drive that is meant to spend, lifts it. It only ever takes something away.
//!
//! The start gate is in `native::send_from` (codex-mission.ts and antigravity-mission.ts in Electron): when
//! `free_routes_only_now` says so, a route `scout::host::is_free_route` does not call free is refused with
//! `FREE_ONLY_REFUSAL` before anything is recorded or spawned. Antigravity has no free route, and starts there too.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) const CATALOG_TTL: Duration = Duration::from_secs(600);

struct Offered {
    at: Instant,
    agent: String,
    ids: Vec<String>,
}

#[derive(Default)]
struct Offers {
    local: HashMap<String, Offered>,
    acp: HashMap<String, Offered>,
}

static OFFERS: std::sync::LazyLock<Mutex<Offers>> = std::sync::LazyLock::new(Default::default);

fn offered(at: Instant, agent: &str, ids: impl Iterator<Item = String>) -> Offered {
    Offered { at, agent: agent.into(), ids: ids.filter(|id| !id.is_empty()).collect() }
}

fn local_offers(listed: &crate::models::Listed, at: Instant) -> HashMap<String, Offered> {
    use serde_json::Value;
    let rows = |hints: Option<&Value>| hints.and_then(|v| v["models"].as_array()).cloned().unwrap_or_default();
    let opencode = if listed.opencode_acp.is_empty() {
        rows(listed.opencode.as_ref())
    } else if listed.opencode_acp.len() < crate::opencode_acp_models::MAX_AGENT_MODELS {
        listed.opencode_acp.clone()
    } else {
        Vec::new()
    };
    [
        ("cursor", rows(listed.cursor.as_ref())),
        ("opencode", opencode),
        ("antigravity", rows(listed.antigravity.as_ref())),
    ].into_iter().map(|(runtime, rows)| {
        let ids = rows.into_iter().filter_map(|row| row["id"].as_str().map(str::to_owned));
        (runtime.to_owned(), offered(at, crate::failure_words::runtime_display_name(runtime), ids))
    }).collect()
}

pub(crate) fn remember_catalog(listed: &crate::models::Listed, at: Instant) {
    let local = local_offers(listed, at);
    crate::invariants::lock(&OFFERS).local = local;
}

pub(crate) fn remember_acp_lists(agents: &[crate::acp_agents::AcpAgent]) {
    let lists = acp_offers(agents, chrono::Utc::now(), Instant::now());
    crate::invariants::lock(&OFFERS).acp = lists;
}

fn acp_offers(agents: &[crate::acp_agents::AcpAgent], now: chrono::DateTime<chrono::Utc>, at: Instant) -> HashMap<String, Offered> {
    agents.iter().filter_map(|agent| {
        let tested = chrono::DateTime::parse_from_rfc3339(agent.tested_at.as_deref()?).ok()?;
        let age = (now - tested.with_timezone(&chrono::Utc)).to_std().ok()?;
        let tested_at = at.checked_sub(age)?;
        let list = agent.answer.as_ref()?.model_option.as_ref()?;
        if list.models.is_empty() || list.models.len() >= crate::opencode_acp_models::MAX_AGENT_MODELS { return None; }
        let ids = list.models.iter().map(|model| model.value.clone()).chain(list.current.clone());
        Some((agent.id.clone(), offered(tested_at, &agent.name, ids)))
    }).collect()
}

fn missing(offers: &Offers, now: Instant, runtime: &str, model: &str, shown: &str) -> Option<String> {
    if model.is_empty() || model == crate::models::ACCOUNT_DEFAULT || model.starts_with("own-") {
        return None;
    }
    let (list, model) = match runtime {
        "acp" => {
            let route = crate::acp_agents::parsed_acp_route_model(model)?;
            (offers.acp.get(&route.agent_id)?, route.model?)
        }
        _ => (offers.local.get(runtime)?, model.to_owned()),
    };
    if now.saturating_duration_since(list.at) >= CATALOG_TTL || list.ids.is_empty() {
        return None;
    }
    let found = list.ids.iter().any(|id| id == &model
        || runtime == "cursor" && crate::models::split_cursor_model_id(id).0 == model
        // `agy models` ends each name with its level; the list keeps the name and its levels apart.
        || runtime == "antigravity" && model.strip_prefix(id.as_str()).is_some_and(|level| level.starts_with('-')));
    (!found).then(|| no_longer_offers(&list.agent, if shown.is_empty() { &model } else { shown }))
}

/// Said beside the box when the agent's own recent list has the model no more. Never a reason to refuse a send: the
/// agent decides that. Claude Code and Codex are not asked about, for they run models they do not list. This read never
/// launches an agent.
/// `shown` is the name the chip gives the model.
pub fn missing_model(runtime: &str, model: &str, shown: &str) -> Option<String> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(answer) = FIXTURE.with_borrow(|fixture| fixture.as_ref().map(|lists| missing(lists, Instant::now(), runtime, model, shown))) {
        return answer;
    }
    missing(&crate::invariants::lock(&OFFERS), Instant::now(), runtime, model, shown)
}

fn no_longer_offers(agent: &str, model: &str) -> String {
    format!("{agent} no longer offers {model}.")
}

/// A selection refusal from the actual agent is useful even before it has listed models. Temporary outages,
/// inference limits and an unsupported effort on its own do not say the model has gone.
pub fn model_selection_failure(runtime: &str, model: &str, message: &str) -> Option<String> {
    if model.is_empty() || model == crate::models::ACCOUNT_DEFAULT { return None; }
    let acp_route = (runtime == "acp").then(|| crate::acp_agents::parsed_acp_route_model(model)).flatten();
    let acp_name = acp_route.as_ref().map(|route| {
        crate::invariants::lock(&OFFERS).acp.get(&route.agent_id)
            .map(|offered| offered.agent.clone()).unwrap_or_else(|| format!("ACP agent {}", route.agent_id))
    });
    let agent = acp_name.as_deref().unwrap_or_else(|| crate::failure_words::runtime_display_name(runtime));
    let model = acp_route.as_ref().and_then(|route| route.model.as_deref()).unwrap_or(model);
    let re = crate::invariants::regex;
    if runtime == "antigravity"
        && let Some(requested) = re(r#"(?i)invalid model selection \(\s*--model\s+"([^"]+)""#).captures(message)
    {
        let requested = &requested[1];
        if message.contains("not recognized as a known model") {
            return Some(no_longer_offers(agent, requested));
        }
        if message.contains("--effort is not supported") {
            return Some(format!("{agent} rejected {requested} with its saved effort level."));
        }
    }
    let missing = crate::connectors_off::model_retired(message)
        || re(r#"(?i)\b(?:model_not_found|unknown model|no such model|invalid model (?:id|name)|cannot use this model|issue with the selected model)\b|\bmodel(?:\s+['"\x60]?[\w./:-]+['"\x60]?)?\s+(?:does not exist|could not be found|not found|is not supported when using Codex|from --model flag is not available)\b"#).is_match(message);
    if !missing && matches!(runtime, "acp" | "kilo" | "opencode")
        && (message.contains("did not offer the required model setting") || message.contains("would not set model to "))
    {
        return Some(format!("{agent} did not accept {model}."));
    }
    missing.then(|| no_longer_offers(agent, model))
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static FIXTURE: std::cell::RefCell<Option<Offers>> = const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn use_model_list_for_test(listed: &crate::models::Listed, age: Duration) -> impl Drop + use<> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) { FIXTURE.with_borrow_mut(|fixture| *fixture = None); }
    }
    let at = Instant::now() - age;
    FIXTURE.with_borrow_mut(|fixture| *fixture = Some(Offers { local: local_offers(listed, at), ..Offers::default() }));
    Reset
}

/// What the drive harness sets to hold a launch to free routes.
pub const FREE_ONLY_ENVIRONMENT: &str = "LOCUST_FREE_ONLY";

/// What a held launch says when a run on a route that is not free is asked for.
pub const FREE_ONLY_REFUSAL: &str =
    "This window was opened by a test drive that may only use free routes, and this route is not one. Nothing was started.";

/// Whether this launch is held to free routes (Electron's `freeRoutesOnly`): set by the harness, implied by the switch
/// every drive launches with, and lifted only by `LOCUST_SPEND=1`.
pub fn free_routes_only(argv: &[String], environment: &dyn Fn(&str) -> Option<String>) -> bool {
    if environment("LOCUST_SPEND").as_deref() == Some("1") {
        return false;
    }
    if environment(FREE_ONLY_ENVIRONMENT).as_deref() == Some("1") {
        return true;
    }
    argv.iter().any(|argument| argument.starts_with("--remote-debugging-port"))
}

/// Whether THIS launch is held to free routes: `free_routes_only` over its own arguments and environment, which is
/// what a start asks. A test holds or frees its own thread instead (`hold_free_routes_for_test`), never the process's.
pub fn free_routes_only_now() -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(held) = HELD_FOR_TEST.with(std::cell::Cell::get) {
        return held;
    }
    free_routes_only(&std::env::args().collect::<Vec<_>>(), &|key| std::env::var(key).ok())
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static HELD_FOR_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Until the returned guard is dropped, `free_routes_only_now` on this thread answers `held` (tests only).
#[cfg(any(test, feature = "test-hooks"))]
pub fn hold_free_routes_for_test(held: bool) -> HeldForTest {
    HELD_FOR_TEST.with(|cell| cell.set(Some(held)));
    HeldForTest(())
}

#[cfg(any(test, feature = "test-hooks"))]
pub struct HeldForTest(());

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for HeldForTest {
    fn drop(&mut self) {
        HELD_FOR_TEST.with(|cell| cell.set(None));
    }
}

#[cfg(test)]
mod model_choice_tests {
    use super::*;
    use crate::models::Listed;
    use serde_json::json;

    #[test]
    fn each_live_catalog_checks_its_own_model_ids() {
        let hints = || json!({"models":[{"id":"replacement"}]});
        let now = Instant::now();
        let mut offers = Offers {
            local: local_offers(&Listed {
                cursor: Some(hints()), opencode: Some(hints()), antigravity: Some(hints()),
                ..Listed::default()
            }, now),
            ..Offers::default()
        };
        offers.acp.insert("acp_pebble".into(), offered(now, "Pebble", ["replacement".into()].into_iter()));
        for runtime in ["cursor", "opencode", "antigravity"] {
            let agent = crate::failure_words::runtime_display_name(runtime);
            assert_eq!(missing(&offers, now, runtime, "old", ""), Some(format!("{agent} no longer offers old.")));
            assert_eq!(missing(&offers, now, runtime, "replacement", ""), None);
        }
        assert_eq!(missing(&offers, now, "antigravity", "replacement-high", ""), None, "its level is part of the name");
        assert_eq!(missing(&offers, now, "antigravity", "old", "Old One").as_deref(), Some("Antigravity no longer offers Old One."), "as the chip names it");
        assert_eq!(missing(&offers, now, "acp", "acp_pebble::old", "").as_deref(), Some("Pebble no longer offers old."));
        assert_eq!(missing(&offers, now, "acp", "acp_other::old", ""), None);
        assert_eq!(missing(&offers, now, "acp", "acp_pebble", ""), None);
    }

    #[test]
    fn empty_stale_and_partial_model_lists_prove_no_absence() {
        let now = Instant::now();
        let offers = Offers {
            local: local_offers(&Listed {
                codex: Some(json!({"data":[{"id":"replacement"}]})),
                cursor: Some(json!({"models":[]})),
                claude: Some(json!({"aliases":["sonnet"]})),
                antigravity: Some(json!({"models":[{"id":"replacement"}]})),
                ..Listed::default()
            }, now),
            ..Offers::default()
        };
        for runtime in ["codex", "cursor", "opencode", "claude", "copilot"] {
            assert_eq!(missing(&offers, now, runtime, "old", ""), None, "{runtime}");
        }
        assert_eq!(missing(&offers, now + CATALOG_TTL, "antigravity", "old", ""), None);
        assert_eq!(missing(&offers, now, "antigravity", "account-default", ""), None);
        assert_eq!(missing(&offers, now, "opencode", "own-my-model", ""), None);
    }

    #[test]
    fn agent_selection_failures_name_the_model_and_leave_transient_failures_alone() {
        let agy = "invalid model selection (--model \"gemini-4-argon\" --effort \"high\"): model gemini-4-argon is not recognized as a known model or custom model in settings";
        assert_eq!(model_selection_failure("antigravity", "gemini-4-argon", agy).as_deref(),
            Some("Antigravity no longer offers gemini-4-argon."));
        let effort = "invalid model selection (--model \"gemini-4-argon\" --effort \"high\"): --effort is not supported";
        assert_eq!(model_selection_failure("antigravity", "gemini-4-argon", effort).as_deref(),
            Some("Antigravity rejected gemini-4-argon with its saved effort level."));
        for (runtime, words) in [
            ("codex", r#"{"code":"model_not_found"}"#),
            ("claude", "There's an issue with the selected model (old)."),
            ("cursor", "Cannot use this model: old. Available models: auto"),
            ("opencode", "Model old has been deprecated."),
        ] {
            assert!(model_selection_failure(runtime, "old", words).unwrap().ends_with("no longer offers old."));
        }
        for error in ["model is unavailable", "missing file: model.rs", "rate limited", "effort is not supported"] {
            assert_eq!(model_selection_failure("antigravity", "old", error), None, "{error}");
        }
    }

    #[test]
    fn the_ledger_draws_a_model_selection_failure_without_the_command_line() {
        let mut transcript = crate::ledger::Transcript::default();
        let prompt = "Keep my words with the failed turn.";
        let error = "invalid model selection (--model \"gemini-4-argon\" --effort \"high\"): model gemini-4-argon is not recognized as a known model";
        transcript.apply(vec![
            json!({"recordType":"mission.created","metadata":{"missionId":"m_model","runtime":"antigravity",
                "model":"gemini-4-argon","prompt":prompt}}),
            json!({"recordType":"mission.event","event":{"sequence":1,"type":"run.failed",
                "payload":{"message":"Antigravity stopped.","process":{"stderr":error}}}}),
        ]);
        assert!(transcript.failed);
        assert!(transcript.items.iter().any(|item| matches!(item, crate::ledger::Item::User(words) if words == prompt)));
        assert!(transcript.items.iter().any(|item| matches!(item, crate::ledger::Item::Note { text, .. }
            if text == "Antigravity no longer offers gemini-4-argon.")));
        assert!(!transcript.items.iter().any(|item| matches!(item, crate::ledger::Item::Note { text, .. }
            if text.contains("--effort"))));
    }

    /// An ACP agent's model list that was cut off at the most Locust reads proves nothing missing; a whole one does.
    #[test]
    fn a_cut_off_acp_model_list_says_no_model_is_gone() {
        use crate::acp_agents::{AcpAgent, AcpAgentAnswer};
        use crate::opencode_acp_models::{AcpAgentModel, MAX_AGENT_MODELS, ModelOption};
        let (now, at) = (chrono::Utc::now(), Instant::now());
        let agent = |count: usize| AcpAgent {
            id: "acp_pebble".into(), name: "Pebble".into(), command_line: "pebble acp".into(),
            answer: Some(AcpAgentAnswer {
                model_option: Some(ModelOption { id: "model".into(), current: None, models: (0..count)
                    .map(|i| AcpAgentModel { value: format!("m{i}"), name: format!("Model {i}") }).collect() }),
                agent_name: None, version: None, sign_in: vec![],
            }),
            tested_at: Some(now.to_rfc3339()),
        };
        let whole = Offers { acp: acp_offers(&[agent(2)], now, at), ..Offers::default() };
        assert_eq!(missing(&whole, at, "acp", "acp_pebble::later", "later").as_deref(), Some("Pebble no longer offers later."));
        let cut = Offers { acp: acp_offers(&[agent(MAX_AGENT_MODELS)], now, at), ..Offers::default() };
        assert_eq!(missing(&cut, at, "acp", "acp_pebble::later", "later"), None);
        assert_eq!(missing(&cut, at, "acp", "acp_pebble::m0", "m0"), None);
    }
}
