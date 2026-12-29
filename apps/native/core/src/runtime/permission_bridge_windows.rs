//! Windows' dedicated local transport for the same Claude permission host.
//! It has no authority to decide: after authentication, plan_write_answer
//! and Channel::ask_claude are the original host's answer road.
use super::{APPROVAL_WAIT, Bridge, bridge_executable, plan_write_answer, settled};
use crate::approval::Channel;
use crate::runtime::windows_pipe::{self, Config, Pipe, Stop};
use serde_json::{Value, json};
use std::{io::{self, BufRead, Read}, path::PathBuf, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
use crate::runtime::permission_wire::{nonce, proof, verified};

const FRAME: usize = super::REQUEST_FRAME_LIMIT;
const HEADER_WAIT: Duration = Duration::from_secs(5);
const TOKEN_ENV: &str = "LOCUST_PERMISSION_TOKEN";
const ACK: &[u8] = b"received\n";

fn denied() -> Value {
    json!({"behavior":"deny","message":"Locust could not ask you: the run ended or the request was invalid."})
}

fn frame(pipe: &Pipe, stop: &Stop, limit: Duration) -> io::Result<Value> {
    let bytes = pipe.read_frame(stop, Instant::now() + limit, FRAME)?;
    Ok(serde_json::from_slice(&bytes)?)
}
fn send(pipe: &Pipe, stop: &Stop, value: &Value) -> io::Result<()> {
    let output = format!("{value}\n");
    if output.len() > FRAME { return Err(io::Error::other("Permission frame was too large.")); }
    pipe.write_frame(stop, Instant::now() + HEADER_WAIT, output.as_bytes())
}
fn bad_proof() -> io::Error { io::Error::other("Permission pipe could not be authenticated.") }


pub(super) fn prepare(channel: Arc<Channel>, mission: &str, run: &str, cwd: &str,
    cancel: Arc<AtomicBool>, plans: Option<PathBuf>) -> io::Result<Bridge> {
    if plans.as_ref().is_some_and(|path| !super::checked_windows_plan_root(path)) {
        return Err(io::Error::other("Claude Code's plans folder could not be determined. Nothing was started."));
    }
    let name = windows_pipe::name()?;
    let token = windows_pipe::token()?;
    let pipe = Pipe::listen(&name)?;
    let stop = Stop::new()?;
    let executable = bridge_executable()?;
    // The capability is in the private configuration's env, never the
    // command-line or endpoint name; the CLI launches the existing binary.
    let body = serde_json::to_vec(&json!({"mcpServers":{"locust":{
        "command":executable,"args":["--permission-bridge",name],
        "env":{(TOKEN_ENV):token}
    }}}))?;
    let config_file = Config::new(&std::env::temp_dir(), &name, &body)?;
    let config = config_file.path().to_str().ok_or_else(|| io::Error::other("Permission config path is not UTF-8"))?.to_owned();
    let ch = channel.clone();
    let ending = stop.clone();
    let mid = mission.to_owned();
    let rid = run.to_owned();
    let folder = cwd.to_owned();
    // The stdio client serves one question at a time. Keep its one pipe
    // instance even after an invalid caller/disconnect; no replacement gap.
    std::thread::Builder::new().name("locust-permission-bridge".into()).spawn(move || {
        while !ending.stopped() {
            if pipe.accept(&ending).is_err() { return; }
            if ending.stopped() { return; }
            let mut peers = None;
            let answer = (|| {
                // The caller first asks this server to prove its capability.
                // It sends no tool input to a pipe that cannot prove it.
                let greeting = frame(&pipe, &ending, HEADER_WAIT).ok()?;
                let client = greeting["challenge"].as_str()?.to_owned();
                if !nonce(&client) { return None; }
                let server = windows_pipe::token().ok()?;
                let receipt = proof(&token, "server", &client, &server, &Value::Null)?;
                send(&pipe, &ending, &json!({"nonce":server,"proof":receipt})).ok()?;
                peers = Some((client, server));
                let (client, server) = peers.as_ref()?;
                let message = frame(&pipe, &ending, HEADER_WAIT).ok()?;
                let request = message.get("request")?;
                if !verified(&token, "request", client, server, request, message["proof"].as_str()?) {
                    return None;
                }
                let name = request["tool_name"].as_str()?;
                if name.is_empty() || !request.is_object() { return None; }
                let deadline = Instant::now() + APPROVAL_WAIT;
                let ended = || ending.stopped() || cancel.load(Ordering::Relaxed) || pipe.peer_closed();
                let cancelled = || ended() || Instant::now() >= deadline;
                if cancelled() { return None; }
                if let Some(answer) = plans.as_deref().and_then(|plan| plan_write_answer(plan, &folder, name, &request["input"])) {
                    return (!cancelled()).then_some(answer);
                }
                let answer = ch.ask_claude(&rid, &mid, request["tool_use_id"].as_str().unwrap_or("permission"),
                    name, &request["input"], &folder, &cancelled).ok();
                settled(answer, ended(), Instant::now() >= deadline)
            })().unwrap_or_else(denied);
            let signed = if let Some((client, server)) = peers {
                proof(&token, "answer", &client, &server, &answer)
                    .map(|p|json!({"answer":answer,"proof":p})).unwrap_or_else(denied)
            } else { answer };
            if !ending.stopped() && send(&pipe, &ending, &signed).is_ok() {
                // DisconnectNamedPipe would discard unread output. The
                // client acknowledges its complete frame before disconnect.
                // No second request is answered on this connection.
                let _ = pipe.read_frame(&ending, Instant::now() + HEADER_WAIT, ACK.len());
            }
            pipe.disconnect();
        }
    })?;
    Ok(Bridge { _config_file: config_file, config, stopped: stop, channel, mission: mission.into() })
}

fn authenticated_request(pipe: &Pipe, stop: &Stop, token: &str, arguments: &Value) -> io::Result<(String,String)> {
    if !nonce(token) { return Err(bad_proof()); }
    let client = windows_pipe::token()?;
    send(pipe, stop, &json!({"challenge":client}))?;
    let greeting = frame(pipe, stop, HEADER_WAIT)?;
    let server = greeting["nonce"].as_str().ok_or_else(bad_proof)?.to_owned();
    if !verified(token, "server", &client, &server, &Value::Null, greeting["proof"].as_str().ok_or_else(bad_proof)?) {
        return Err(bad_proof());
    }
    let receipt = proof(token,"request",&client,&server,arguments).ok_or_else(bad_proof)?;
    send(pipe, stop, &json!({"request":arguments,"proof":receipt}))?;
    Ok((client,server))
}

pub(super) fn ask_with_token(socket: &str, token: &str, arguments: &Value) -> io::Result<Value> {
    if !nonce(token) { return Err(bad_proof()); }
    // Bound the body before making any connection.
    super::checked_request_frame(&json!({"request":arguments,"proof":"0".repeat(64)}))?;
    let pipe = Pipe::connect(socket, Instant::now() + HEADER_WAIT)?;
    let stop = Stop::new()?;
    let (client,server) = authenticated_request(&pipe,&stop,token,arguments)?;
    let reply = frame(&pipe, &stop, APPROVAL_WAIT + Duration::from_secs(10))?;
    let answer = reply.get("answer").ok_or_else(bad_proof)?;
    if !verified(token, "answer", &client, &server, answer, reply["proof"].as_str().ok_or_else(bad_proof)?) ||
        !matches!(answer["behavior"].as_str(), Some("allow" | "deny")) {
        return Err(bad_proof());
    }
    // Reply received complete, so host may close/reuse now. No retry if the
    // receipt fails: this valid answer has already been read once.
    let _ = pipe.write_frame(&stop, Instant::now() + HEADER_WAIT, ACK);
    Ok(answer.clone())
}

pub(super) fn ask(socket: &str, arguments: &Value) -> io::Result<Value> {
    let token = std::env::var(TOKEN_ENV).map_err(|_| io::Error::other("Permission capability is missing."))?;
    ask_with_token(socket, &token, arguments)
}

/// Bound the stdio helper's input too. Oversized/invalid UTF-8 input closes
/// this MCP helper, never receives a partial permission answer.
pub(super) fn bounded_lines(mut input: impl BufRead) -> impl Iterator<Item = io::Result<String>> {
    std::iter::from_fn(move || {
        let mut line = String::new();
        match input.by_ref().take((FRAME+1) as u64).read_line(&mut line) {
            Ok(0) => None,
            Ok(_) if line.len() > FRAME || !line.ends_with('\n') =>
                Some(Err(io::Error::other("Permission request was invalid or too large."))),
            Ok(_) => Some(Ok(line)),
            Err(error) => Some(Err(error)),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approval::{Answer, Decision, Request};
    use std::io::Cursor;

    fn fixture(mission: &str, cancel: Arc<AtomicBool>) -> (Arc<Channel>, Bridge, String, String) {
        let channel = Channel::new();
        let bridge = Bridge::prepare(channel.clone(), mission, &format!("run_{mission}"), "C:\\fixture", cancel).unwrap();
        let config: Value = serde_json::from_slice(&std::fs::read(bridge.config()).unwrap()).unwrap();
        let spec = &config["mcpServers"]["locust"];
        assert_eq!(spec["args"][0], "--permission-bridge");
        let name = spec["args"][1].as_str().unwrap().to_owned();
        let token = spec["env"][TOKEN_ENV].as_str().unwrap().to_owned();
        assert_eq!(token.len(), 64);
        assert!(!name.contains(&token) && !bridge.config().contains(&token));
        (channel, bridge, name, token)
    }
    fn request() -> Value {
        json!({"tool_name":"mcp__fixture__read","input":{"topic":"café"},"tool_use_id":"tool_fixture",
            "mission_id":"not_the_registered_mission", "cwd":"not_the_registered_folder"})
    }
    fn call(name: String, token: String) -> std::thread::JoinHandle<Value> {
        std::thread::spawn(move || {
            let frame = format!("{}\n", json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"approve","arguments":request()}}));
            let mut output = Vec::new();
            super::super::serve_from_with(Cursor::new(frame.into_bytes()), &mut output, |args| ask_with_token(&name, &token, args)).unwrap();
            let response: Value = serde_json::from_slice(&output).unwrap();
            serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
        })
    }
    fn card(ch: &Channel) -> Request {
        let end = Instant::now() + crate::load_waits::UNDER_LOAD;
        loop {
            if let Some(card) = ch.waiting().into_iter().next() { return card; }
            assert!(Instant::now() < end, "no permission card");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn no_card(ch: &Channel) {
        let end = Instant::now() + crate::load_waits::UNDER_LOAD;
        while !ch.waiting().is_empty() {
            assert!(Instant::now() < end, "a closed permission card remained");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn send_raw(name: &str, frame: &[u8]) -> Value {
        let stop = Stop::new().unwrap();
        let pipe = Pipe::connect(name, Instant::now() + HEADER_WAIT).unwrap();
        pipe.write_frame(&stop, Instant::now() + HEADER_WAIT, frame).unwrap();
        let reply = pipe.read_frame(&stop, Instant::now() + HEADER_WAIT, FRAME).unwrap();
        let _ = pipe.write_frame(&stop, Instant::now() + HEADER_WAIT, ACK);
        serde_json::from_slice(&reply).unwrap()
    }

    #[test]
    fn job250_windows_bridge_authenticates_and_only_the_registered_run_asks() {
        let _hook = crate::native::hooks::no_saved_rules();
        let (ch, _bridge, name, token) = fixture("fixture_permission", Arc::new(AtomicBool::new(false)));
        let (_other, _other_bridge, _, other_token) = fixture("fixture_other", Arc::new(AtomicBool::new(false)));
        assert!(ask_with_token(&name, &other_token, &request()).is_err());
        assert!(ch.waiting().is_empty());
        for choice in [Decision::ApproveOnce, Decision::Deny] {
            let wanted = call(name.clone(), token.clone());
            let asked = card(&ch);
            assert_eq!(asked.mission_id, "fixture_permission");
            assert_eq!(asked.cwd.as_deref(), Some("C:\\fixture"));
            assert!(asked.detail.contains("café"));
            let allow = matches!(choice, Decision::ApproveOnce);
            ch.decide(Answer::Decision { approval_id: asked.approval_id, decision: choice, reason: None }).unwrap();
            let answer = wanted.join().unwrap();
            assert_eq!(answer["behavior"], if allow { "allow" } else { "deny" });
            if allow { assert_eq!(answer["updatedInput"], request()["input"]); }
            assert!(ch.waiting().is_empty());
        }
    }

    #[test]
    fn job258_windows_large_complete_request_refuses_before_connecting() {
        // Made-up capability shape, no connection: this must fail at the
        // preflight of the actual authenticated frame, not during pipe I/O.
        let fixture_token = "0".repeat(64); // public-guard: allow
        let huge = json!({"tool_name":"fixture","input":{"text":"x".repeat(FRAME)}});
        let error = ask_with_token("", &fixture_token, &huge).unwrap_err();
        assert!(super::super::is_request_too_large(&error));
    }

    #[test]
    fn job250_windows_bridge_invalid_frames_and_second_instances_are_refused() {
        let _hook = crate::native::hooks::no_saved_rules();
        let (ch, _bridge, name, token) = fixture("fixture_invalid", Arc::new(AtomicBool::new(false)));
        assert!(Pipe::listen(&name).is_err(), "a second host may not claim this pipe");
        assert!(Pipe::connect(r"\\remote\pipe\locust-permission-example", Instant::now() + HEADER_WAIT).is_err());
        assert_eq!(send_raw(&name, b"{not-json}\n")["behavior"], "deny");
        assert_eq!(ask_with_token(&name, &token, &json!({"input":{}})).unwrap()["behavior"], "deny");
        let huge = json!({"tool_name":"mcp__fixture__read","input":{"text":"x".repeat(FRAME)}});
        assert!(ask_with_token(&name, &token, &huge).is_err());
        assert!(ch.waiting().is_empty());
        let mut raw = std::io::Cursor::new(vec![b'x'; FRAME*2]);
        assert!(bounded_lines(&mut raw).next().unwrap().is_err());
        assert_eq!(raw.position(), (FRAME+1) as u64, "the reader may not consume an unbounded line");
    }

    #[test]
    fn job250_windows_client_does_not_send_input_or_accept_an_unproved_answer() {
        for forged_greeting in [true,false] {
            let name = windows_pipe::name().unwrap();
            let token = windows_pipe::token().unwrap();
            let server_token = token.clone();
            let pipe = Pipe::listen(&name).unwrap();
            let host = std::thread::spawn(move || {
                let stop = Stop::new().unwrap();
                pipe.accept(&stop).unwrap();
                let first = frame(&pipe,&stop,HEADER_WAIT).unwrap();
                let client = first["challenge"].as_str().unwrap();
                let server = windows_pipe::token().unwrap();
                let good = proof(&server_token,"server",client,&server,&Value::Null).unwrap();
                let first_proof = if forged_greeting {"0".repeat(64)} else {good};
                send(&pipe,&stop,&json!({"nonce":server,"proof":first_proof})).unwrap();
                if forged_greeting {
                    assert!(frame(&pipe,&stop,HEADER_WAIT).is_err(), "tool input reached a stranger");
                } else {
                    let asked = frame(&pipe,&stop,HEADER_WAIT).unwrap();
                    assert_eq!(asked["request"], request());
                    send(&pipe,&stop,&json!({"answer":{"behavior":"allow","updatedInput":request()["input"]},"proof":"0".repeat(64)})).unwrap();
                    let _ = pipe.read_frame(&stop, Instant::now()+HEADER_WAIT, ACK.len());
                }
            });
            assert!(ask_with_token(&name,&token,&request()).is_err());
            host.join().unwrap();
        }
    }
    #[test]
    fn job250_windows_host_never_raises_a_card_for_an_unproved_request() {
        let _hook = crate::native::hooks::no_saved_rules();
        let (ch, _bridge, name, token) = fixture("fixture_forged_request", Arc::new(AtomicBool::new(false)));
        let pipe = Pipe::connect(&name, Instant::now()+HEADER_WAIT).unwrap();
        let stop = Stop::new().unwrap();
        let client = windows_pipe::token().unwrap();
        send(&pipe,&stop,&json!({"challenge":client})).unwrap();
        let greeting = frame(&pipe,&stop,HEADER_WAIT).unwrap();
        let server = greeting["nonce"].as_str().unwrap();
        assert!(verified(&token,"server",&client,server,&Value::Null,greeting["proof"].as_str().unwrap()));
        send(&pipe,&stop,&json!({"request":request(),"proof":"0".repeat(64)})).unwrap();
        let reply = frame(&pipe,&stop,HEADER_WAIT).unwrap();
        assert_eq!(reply["answer"]["behavior"],"deny");
        assert!(verified(&token,"answer",&client,server,&reply["answer"],reply["proof"].as_str().unwrap()));
        let _ = pipe.write_frame(&stop,Instant::now()+HEADER_WAIT,ACK);
        assert!(ch.waiting().is_empty());
    }

    #[test]
    fn job250_windows_bridge_withdraws_on_disconnect_stop_and_release() {
        let _hook = crate::native::hooks::no_saved_rules();
        let cancel = Arc::new(AtomicBool::new(false));
        let (ch, bridge, name, token) = fixture("fixture_closed", cancel.clone());
        let stop = Stop::new().unwrap();
        let pipe = Pipe::connect(&name, Instant::now() + HEADER_WAIT).unwrap();
        authenticated_request(&pipe, &stop, &token, &request()).unwrap();
        let _ = card(&ch);
        drop(pipe);
        no_card(&ch);
        let wanted = call(name.clone(), token.clone());
        let _ = card(&ch);
        cancel.store(true, Ordering::Relaxed);
        let end = Instant::now()+crate::load_waits::UNDER_LOAD;
        while !wanted.is_finished() {
            assert!(Instant::now()<end, "Stop did not withdraw the permission");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(wanted.join().unwrap()["behavior"], "deny");
        no_card(&ch);
        let config = PathBuf::from(bridge.config());
        drop(bridge);
        assert!(!config.exists());
        // Any remaining listener sees a stop before processing a credential.
        assert!(ask_with_token(&name, &token, &request()).is_err());
        assert!(ch.waiting().is_empty());
    }

    #[test]
    fn job250_windows_bridge_release_refuses_a_waiting_request_and_stale_capability() {
        let _hook = crate::native::hooks::no_saved_rules();
        let (ch, bridge, name, token) = fixture("fixture_released", Arc::new(AtomicBool::new(false)));
        let wanted = call(name.clone(), token.clone());
        let _ = card(&ch);
        drop(bridge);
        assert_eq!(wanted.join().unwrap()["behavior"], "deny");
        no_card(&ch);
        let (_new, _new_bridge, new_name, new_token) = fixture("fixture_reopened", Arc::new(AtomicBool::new(false)));
        assert_ne!(name, new_name);
        assert_ne!(token, new_token);
        assert!(ask_with_token(&new_name, &token, &request()).is_err());
    }
}

#[cfg(test)]
#[test]
fn job250_windows_plan_rejects_junction_escape_and_device_names_through_the_same_bridge() {
    let _hook = crate::native::hooks::no_saved_rules();
    let root = std::env::temp_dir().join(format!("locust-plan-pipe-{}", windows_pipe::token().unwrap()));
    let plans=root.join("config").join("plans");
    let project=root.join("project");
    std::fs::create_dir_all(&plans).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    crate::store_windows_tests::junction(&plans.join("escape"),&project);
    use super::PLAN_DESCENTS;
    PLAN_DESCENTS.with(|seen| seen.borrow_mut().clear());
    let escaped=json!({"file_path":plans.join("escape").join("outside.md"),"content":"Plan"});
    assert_eq!(super::plan_write_answer(&plans,&project.to_string_lossy(),"Write",&escaped).unwrap()["behavior"],"deny");
    PLAN_DESCENTS.with(|seen| assert_eq!(&*seen.borrow(), &[std::ffi::OsString::from("escape")],
        "only the local junction itself was opened, never a name beyond it"));
    PLAN_DESCENTS.with(|seen| seen.borrow_mut().clear());
    let ch=Channel::new();
    assert!(Bridge::prepare_in(ch.clone(),"fixture_missing_plan","run_fixture_missing_plan",&project.to_string_lossy(),
        Arc::new(AtomicBool::new(false)),Some(root.join("missing"))).is_err());
    assert!(Bridge::prepare_in(ch.clone(),"fixture_linked_plan","run_fixture_linked_plan",&project.to_string_lossy(),
        Arc::new(AtomicBool::new(false)),Some(plans.join("escape"))).is_err());
    let bridge=Bridge::prepare_in(ch.clone(),"fixture_plan","run_fixture_plan",&project.to_string_lossy(),
        Arc::new(AtomicBool::new(false)),Some(plans.clone())).unwrap();
    let config:Value=serde_json::from_slice(&std::fs::read(bridge.config()).unwrap()).unwrap();
    let spec=&config["mcpServers"]["locust"];
    let name=spec["args"][1].as_str().unwrap();
    let token=spec["env"][TOKEN_ENV].as_str().unwrap();
    let write=|target:PathBuf|ask_with_token(name,token,&json!({"tool_name":"Write","input":{"file_path":target,"content":"Plan"}})).unwrap();
    assert_eq!(write(plans.join("inside.md"))["behavior"],"allow");
    assert_eq!(write(plans.join("new").join("inside.md"))["behavior"],"allow");
    let climbed=plans.join("escape").join("..").join("inside.md");
    assert_eq!(write(climbed)["behavior"],"deny");
    for path in [plans.join("escape").join("outside.md"),plans.join("NUL"),plans.join("plan.md:other")] {
        let said=write(path);
        assert_eq!(said["behavior"],"deny");
        assert_eq!(said["message"],super::PLAN_WRITE_REFUSED);
    }
    assert!(ch.waiting().is_empty());
    drop(bridge);
    // Remove the test junction itself, not its target.
    std::fs::remove_dir(plans.join("escape")).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
mod job252_plan_start_tests {
    use super::*;
    use std::{fs,path::{Path,PathBuf},sync::atomic::AtomicU64};

    static NEXT:AtomicU64=AtomicU64::new(0);
    struct Fixture{
        root:PathBuf,
        config:PathBuf,
        plans:PathBuf,
        project:PathBuf,
    }
    impl Fixture{
        fn new()->Self{
            let root=std::env::temp_dir().join(format!("locust-plan-start-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            let config=root.join(".claude");
            let plans=config.join("plans");
            let project=root.join("project");
            fs::create_dir_all(&project).unwrap();
            Self{root,config,plans,project}
        }
        fn prepare(&self)->io::Result<(Arc<Channel>,Bridge)>{
            let ch=Channel::new();
            // Use the exact admission road and derived config plans name
            // used before a Claude Plan CLI is launched.
            let bridge=Bridge::prepare_in(ch.clone(),"fixture_first_plan","run_fixture_first_plan",
                &self.project.to_string_lossy(),Arc::new(AtomicBool::new(false)),Some(self.plans.clone()))?;
            Ok((ch,bridge))
        }
    }
    impl Drop for Fixture{
        fn drop(&mut self){let _=fs::remove_dir_all(&self.root);}
    }
    fn request(bridge:&Bridge,target:&Path)->(Value,Value){
        let config:Value=serde_json::from_slice(&fs::read(bridge.config()).unwrap()).unwrap();
        let spec=&config["mcpServers"]["locust"];
        let name=spec["args"][1].as_str().unwrap();
        let token=spec["env"][TOKEN_ENV].as_str().unwrap();
        let input=json!({"file_path":target,"content":"# Fixture plan"});
        let answer=ask_with_token(name,token,&json!({"tool_name":"Write","input":input.clone()})).unwrap();
        (input,answer)
    }
    fn refused(answer:&Value){
        assert_eq!(answer["behavior"],"deny");
        assert_eq!(answer["message"],super::super::PLAN_WRITE_REFUSED);
    }

    #[test]
    fn job252_first_claude_plan_starts_without_a_config_folder_and_does_not_create_it(){
        let f=Fixture::new();
        assert!(!f.config.exists());
        let (ch,bridge)=f.prepare().expect("a first Plan can launch");
        assert!(!f.config.exists(),"the host did not create the person's folder");
        refused(&request(&bridge,&f.plans.join("first.md")).1);
        assert!(!f.config.exists(),"even an early Write cannot make the plan root");
        assert!(ch.waiting().is_empty());
    }

    #[test]
    fn job252_claude_plan_starts_when_only_the_plans_folder_is_missing(){
        let f=Fixture::new();
        fs::create_dir(&f.config).unwrap();
        fs::write(f.config.join("kept"),b"fixture config").unwrap();
        let (ch,bridge)=f.prepare().expect("Plan can launch before Claude creates plans");
        assert!(!f.plans.exists());
        refused(&request(&bridge,&f.plans.join("first.md")).1);
        assert!(!f.plans.exists());
        assert_eq!(fs::read(f.config.join("kept")).unwrap(),b"fixture config");
        assert!(ch.waiting().is_empty());
    }

    #[test]
    fn job252_claude_can_write_when_its_cli_creates_the_ordinary_plans_root_after_start(){
        let f=Fixture::new();
        let (ch,bridge)=f.prepare().unwrap();
        assert!(!f.config.exists());
        refused(&request(&bridge,&f.plans.join("first.md")).1);
        // The stand-in CLI, not the bridge, creates its own directory.
        fs::create_dir_all(&f.plans).unwrap();
        let (input,answer)=request(&bridge,&f.plans.join("first.md"));
        assert_eq!(answer["behavior"],"allow");
        assert_eq!(answer["updatedInput"],input);
        assert!(!f.plans.join("first.md").exists(),"an allow answers the CLI, it does not write the file");
        refused(&request(&bridge,&f.project.join("outside.md")).1);
        assert!(ch.waiting().is_empty());
    }

    #[test]
    fn job252_claude_refuses_a_junction_inserted_as_the_plans_root_after_start(){
        let f=Fixture::new();
        fs::create_dir(&f.config).unwrap();
        let (ch,bridge)=f.prepare().unwrap();
        fs::write(f.project.join("kept.md"),b"project stays").unwrap();
        crate::store_windows_tests::junction(&f.plans,&f.project);
        refused(&request(&bridge,&f.plans.join("kept.md")).1);
        assert_eq!(fs::read(f.project.join("kept.md")).unwrap(),b"project stays");
        assert!(ch.waiting().is_empty());
        drop(bridge);
        fs::remove_dir(&f.plans).unwrap();
    }

    #[test]
    fn job252_claude_refuses_an_existing_file_or_junction_before_start_even_when_plans_is_absent(){
        for at_root in [false,true]{
            for junction in [false,true]{
                let f=Fixture::new();
                let wrong=if at_root{&f.plans}else{&f.config};
                if at_root{fs::create_dir(&f.config).unwrap();}
                if junction{
                    crate::store_windows_tests::junction(wrong,&f.project);
                }else{
                    fs::write(wrong,b"not a folder").unwrap();
                }
                let answer=f.prepare();
                let why=match answer{Ok(_)=>panic!("Plan started through a wrong existing component"),Err(e)=>e.to_string()};
                assert_eq!(why,"Claude Code's plans folder could not be determined. Nothing was started.");
                assert_eq!(fs::read_dir(&f.project).unwrap().count(),0);
                if junction{fs::remove_dir(wrong).unwrap();}
                else{assert_eq!(fs::read(wrong).unwrap(),b"not a folder");}
            }
        }
    }
}
