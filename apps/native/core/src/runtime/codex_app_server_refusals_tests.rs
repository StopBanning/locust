//! codex-app-server-refusals.test.ts (the exec tree's packages/runtime-adapters/src; not on Electron main 3dd0bca):
//! "a Codex run with no handler refuses each request in its own shape", Codex 0.172.0's generated result shapes. The
//! stand-in server keeps the whole JSON-RPC envelope Locust writes back.
use super::codex_stand_in::*;
use super::*;

/// The turn's ids, as the test's `turn` spreads them into every request.
fn with_turn(mut params: Value) -> Value {
    if let Some(map) = params.as_object_mut()
        && !map.is_empty()
    {
        map.insert("threadId".into(), json!("thread_1"));
        map.insert("turnId".into(), json!("turn_1"));
    }
    params
}

/// The one reply Locust wrote to `method`, read off the wire, and what the run said about it.
fn answered(method: &str, params: Value, approvals: Option<Arc<Channel>>) -> (Value, Vec<Event>) {
    let (mut codex, told) = stand_in(json!({
        "answer": [{"send": {"method": "turn/completed",
            "params": {"threadId": "thread_1", "turn": {"id": "turn_1", "status": "completed"}}}}],
    }));
    codex.normal.thread = Some("thread_1".into());
    codex.normal.turn = Some("turn_1".into());
    codex.mission_id = "refusal-test-mission".into();
    codex.run_id = "turn_1".into();
    codex.approvals = approvals;
    codex.notification(json!({"jsonrpc": "2.0", "id": "server-request", "method": method, "params": params})).unwrap();
    let events = to_the_end(&mut codex);
    let replies: Vec<Value> = told.written().into_iter().filter(|m| m["id"] == "server-request").collect();
    assert_eq!(replies.len(), 1, "{method}: one reply, got {replies:?}");
    (replies.into_iter().next().unwrap(), events)
}

/// Every key `expected` names is in `got` with the same value, as vitest's toMatchObject reads it (an object in
/// `expected` matches any object holding at least its keys; an array matches only the same array).
fn matches_object(got: &Value, expected: &Value) -> bool {
    match (got, expected) {
        (Value::Object(g), Value::Object(e)) => e.iter().all(|(k, v)| g.get(k).is_some_and(|gv| matches_object(gv, v))),
        _ => got == expected,
    }
}

fn said(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter(|e| e.kind == "adapter.diagnostic")
        .filter_map(|e| e.payload["message"].as_str().map(str::to_owned))
        .collect()
}

// case: answers %s
#[test]
fn a_codex_run_with_no_handler_refuses_each_request_in_its_own_shape() {
    // codex-app-server-refusals.test.ts:12-26, row by row: the method, its params, and the envelope Locust answers with.
    let table = [
        (
            "item/tool/requestUserInput",
            json!({"itemId": "item_1", "isBlocking": true, "questions": [
                {"id": "q", "header": "Continue", "question": "Continue?", "options": null}]}),
            json!({"result": {"answers": {}}}),
        ),
        (
            "mcpServer/elicitation/request",
            json!({"serverName": "example", "mode": "url", "message": "Review this link.",
                "elicitationId": "elicitation_1", "url": "https://example.com"}),
            json!({"result": {"action": "decline"}}),
        ),
        (
            "item/permissions/requestApproval",
            json!({"itemId": "item_1", "startedAtMs": 1, "cwd": "/work", "permissions": {"network": {"enabled": true}}}),
            json!({"result": {"permissions": {}, "scope": "turn"}}),
        ),
        (
            "item/tool/call",
            json!({"callId": "call_1", "tool": "lookup", "arguments": {}}),
            json!({"result": {"success": false, "contentItems": []}}),
        ),
        ("attestation/generate", json!({}), json!({"error": {"code": -32601}})),
        ("account/chatgptAuthTokens/refresh", json!({"reason": "unauthorized"}), json!({"error": {"code": -32601}})),
        ("unknown/request", json!({}), json!({"error": {"code": -32601}})),
    ];
    for (method, params, expected) in table {
        let (reply, events) = answered(method, with_turn(params), None);
        let mut whole = json!({"jsonrpc": "2.0", "id": "server-request"});
        whole.as_object_mut().unwrap().extend(expected.as_object().unwrap().clone());
        assert!(matches_object(&reply, &whole), "{method}: answered {reply}, Electron answers {whole}");
        if let Some(expected_result) = expected.get("result") {
            if expected_result.get("permissions") == Some(&json!({})) {
                assert_eq!(reply["result"]["permissions"], json!({}), "{method}: {reply}");
            }
            if expected_result.get("answers") == Some(&json!({})) {
                assert!(
                    reply["result"]["answers"]
                        .as_object()
                        .is_some_and(|a| a.values().all(|v| v["answers"] == json!([]))),
                    "{method}: {reply}"
                );
            }
        }
        // A result, or an error, never both (`Object.hasOwn(response, 'result')`).
        assert_eq!(reply.get("result").is_some(), expected.get("result").is_some(), "{method}: {reply}");
        assert_eq!(reply.get("error").is_some(), expected.get("error").is_some(), "{method}: {reply}");
        if expected.get("error").is_some() {
            // The handler's own error, carried as its message (app-server.ts:166-176), and the failed answer said.
            let words = format!("Locust does not handle Codex's {method} request.");
            assert_eq!(reply["error"]["message"], words.as_str(), "{method}");
            assert!(
                said(&events).contains(&format!("Answering {method} failed: {words}")),
                "{method}: the failed answer is not said: {:?}",
                said(&events)
            );
        } else if method != "item/tool/requestUserInput" {
            // A refusal in its own shape is an answer, and a run with no card host has nothing more to say about it.
            assert!(said(&events).is_empty(), "{method}: said {:?}", said(&events));
        }
    }
}

// The same refusals where the run has a card host (approval-channel.ts `requestHandlerFor`): a request it cannot
// describe is never put on a card, the person is told it was denied, and the answer is still the request's own shape.
#[test]
fn a_codex_run_with_a_card_host_says_it_denied_what_it_could_not_describe_and_answers_in_its_shape() {
    for (method, params, shaped) in [
        ("mcpServer/elicitation/request", json!({"serverName": "example", "mode": "url", "message": "Review this link.",
            "elicitationId": "elicitation_1", "url": "https://example.com"}), Some(json!({"action": "decline"}))),
        ("item/tool/call", json!({"callId": "call_1", "tool": "lookup", "arguments": {}}),
            Some(json!({"success": false, "contentItems": []}))),
        ("attestation/generate", json!({}), None),
    ] {
        let channel = Channel::new();
        let (reply, events) = answered(method, with_turn(params), Some(channel.clone()));
        assert!(channel.waiting().is_empty(), "{method}: put on a card");
        let notice = format!(
            "Locust denied a request it does not recognise ({method}) because it could not say what would happen. This build is older than the runtime's protocol."
        );
        assert!(said(&events).contains(&notice), "{method}: {:?}", said(&events));
        match shaped {
            Some(result) => assert_eq!(reply["result"], result, "{method}"),
            None => assert_eq!(reply["error"]["code"], -32601, "{method}: {reply}"),
        }
    }
}
