//! A guarded agent transport, distinct from Locust's own GitHub operations.
//! Electron cloud-computer.ts:341–355,481–510. The provider's protocol travels
//! through ssh's input/output; no local runtime, local server config or local
//! process environment is handed to the remote agent.
//!
//! Being able to open this transport is NOT run admission. Only a prepared
//! mission's engine-owned worker may launch it. In particular, the window must
//! not construct a native turn alongside the separate engine.

use super::{CloudComputerHost, agent_line, lines::cloud_serve_args, runner};
use crate::{
    approval::Mode,
    cloud_turn_dispatch::CloudTarget,
    cloud_turns::{CloudAgent, CLOUD_TASK_ROOT, cloud_task_dir},
    runtime,
};
use std::{path::Path, time::Duration};

/// Not Debug, not serialized into the local command ledger: the OpenCode
/// command may carry a generated password for its forwarded server.
pub struct AgentTransport {
    argv: Vec<String>,
    target: CloudTarget,
    open_code_password: Option<String>,
    open_code_port: Option<u16>,
    agent: Option<CloudAgent>,
}

impl AgentTransport {
    pub fn server_password(&self) -> Option<&str> {
        self.open_code_password.as_deref()
    }

    fn direct(target: &CloudTarget, agent: CloudAgent, bin: &str, args: &[String]) -> Result<Self, String> {
        let line = agent_line(&target.dir, bin, args, &[])?;
        Ok(Self {
            argv: vec![
                "codespace".into(), "ssh".into(), "-c".into(),
                target.codespace.clone(), "--".into(), line,
            ],
            target: target.clone(),
            open_code_password: None,
            open_code_port: None,
            agent: Some(agent),
        })
    }

    /// Use the ordinary Codex app-server driver on the guarded ssh pipes.
    /// This is a transport seam, not admission or a proof that dropping the
    /// local connection leaves the remote child alive.
    #[allow(dead_code)] // Unmounted until engine admission and shutdown own this connection.
    pub(crate) fn start_codex(
        self,
        host: &CloudComputerHost<'_>,
        gh: &Path,
    ) -> Result<runtime::codex::Codex, String> {
        host.reload_receipts()?;
        host.require_owned(&self.target.codespace, None)?;
        if self.agent != Some(CloudAgent::Codex) {
            return Err("That is not a Codex connection.".into());
        }
        let mut command = runner::gh_command(gh, &self.argv);
        runtime::codex::Codex::spawn_cloud(&mut command, self.target.dir.into())
            .map_err(|_| "The connection to your cloud computer could not be started.".into())
    }

    /// Claude uses its ordinary stream-json driver on the same guarded SSH pipes.
    pub(crate) fn start_claude(
        self, host: &CloudComputerHost<'_>, gh: &Path,
    ) -> Result<runtime::claude::Claude, String> {
        host.reload_receipts()?;
        host.require_owned(&self.target.codespace, None)?;
        if self.agent != Some(CloudAgent::Claude) {
            return Err("That is not a Claude Code connection.".into());
        }
        let mut command = runner::gh_command(gh, &self.argv);
        runtime::claude::Claude::spawn_cloud(&mut command, self.target.dir.into())
            .map_err(|_| "The connection to your cloud computer could not be started.".into())
    }

    /// The ordinary legacy server driver, using ONLY the exact forwarded
    /// loopback port and the generated server password (cloud-computer.ts:482–503).
    /// It starts its transport after native admission, never a local OpenCode.
    pub(crate) fn start_open_code(
        self,
        host: &CloudComputerHost<'_>,
        gh: &Path,
    ) -> Result<runtime::opencode_serve::Serve, String> {
        host.reload_receipts()?;
        host.require_owned(&self.target.codespace, None)?;
        let (Some(port), Some(password)) = (self.open_code_port, self.open_code_password) else {
            return Err("That is not an OpenCode connection.".into());
        };
        let mut argv = self.argv;
        // A released "free" port can be claimed by another process before
        // ssh binds it. Fail the forward rather than connect to that other
        // process with this computer's authentication header and prompt.
        // Keep the Electron argv builder itself unchanged; this is the
        // actual host-side transport's extra fail-closed SSH option.
        argv.splice(7..7, ["-o".to_owned(), "ExitOnForwardFailure=yes".to_owned()]);
        let mut command = runner::gh_command(gh, &argv);
        command.env_remove("OPENCODE_CONFIG_CONTENT").env_remove("OPENCODE_SERVER_PASSWORD");
        Ok(runtime::opencode_serve::Serve::new_cloud(
            command, port, password, self.target.dir.into(),
        ))
    }

    /// Connect (once) to the agent on the owned computer. The caller retains
    /// the protocol process and has to drive its normal stop/completion path.
    /// The local gh executable is supplied by the service, not the model.
    pub fn start(
        self,
        host: &CloudComputerHost<'_>,
        gh: &Path,
        lifetime: Duration,
    ) -> Result<runner::GhProcess, String> {
        host.reload_receipts()?;
        host.require_owned(&self.target.codespace, None)?;
        runner::start_gh(gh, &self.argv, lifetime)
            .map_err(|_| "The connection to your cloud computer could not be started.".into())
    }
}

fn validate(target: &CloudTarget, agent: CloudAgent, bin: &str) -> Result<(), String> {
    task(target)?;
    // cloud-computer.ts:231–233; ensureAgent's installed per-agent bin (:248).
    // The whole path comes from the installation receipt, never from a prompt.
    let suffix = format!("/.locust/npm/bin/{}", agent.as_str());
    if !bin.starts_with('/') || !bin.ends_with(&suffix)
        || bin.split('/').skip(1).any(|p| p.is_empty() || matches!(p, "." | ".."))
    {
        return Err(format!("That is not where Locust put {} there.", agent.display_name()));
    }
    Ok(())
}

fn task(target: &CloudTarget) -> Result<(), String> {
    let id = target.dir.strip_prefix(CLOUD_TASK_ROOT)
        .and_then(|suffix| suffix.strip_prefix('/'))
        .ok_or("That is not a task Locust made.")?;
    let _ = cloud_task_dir(id)?;
    Ok(())
}

impl CloudComputerHost<'_> {
    /// Codex speaks app-server protocol on the ssh pipes; its folder, model,
    /// effort, permission mode and prompt travel through that protocol, not argv.
    pub fn codex_transport(
        &self, target: &CloudTarget, bin: &str, version: Option<&str>,
    ) -> Result<AgentTransport, String> {
        self.require_owned(&target.codespace, None)?;
        validate(target, CloudAgent::Codex, bin)?;
        AgentTransport::direct(target, CloudAgent::Codex, bin, &runtime::codex::app_server_args(version))
    }

    /// Claude speaks the same stream-json protocol as a local turn. Construct
    /// the existing builder's input here: never copy a local launch's bridge,
    /// plugins, references, guard settings, custom MCP or connector rules.
    pub fn claude_transport(
        &self, target: &CloudTarget, bin: &str, mode: Mode, model: Option<&str>,
        effort: Option<&str>, resume: Option<&str>,
    ) -> Result<AgentTransport, String> {
        self.require_owned(&target.codespace, None)?;
        validate(target, CloudAgent::Claude, bin)?;
        let args = crate::cloud_turn_dispatch::cloud_claude_print_args(mode, model, effort, resume)?;
        AgentTransport::direct(target, CloudAgent::Claude, bin, &args)
    }

    /// OpenCode's *legacy* HTTP server, reached only on a loopback port through
    /// the owned ssh transport. Generate its configuration and credential here
    /// rather than copying a local OpenCode command or its environment.
    pub fn open_code_transport(
        &self, target: &CloudTarget, mode: Mode, port: u16,
    ) -> Result<AgentTransport, String> {
        self.require_owned(&target.codespace, None)?;
        task(target)?;
        let mut bytes = [0; 24];
        getrandom::fill(&mut bytes)
            .map_err(|_| "Locust could not protect the connection to OpenCode.")?;
        let password = crate::relay_crypto::to_base64url(&bytes);
        let env = [
            ("OPENCODE_CONFIG_CONTENT".into(), runtime::opencode_config::legacy_config(mode, None).to_string()),
            ("OPENCODE_SERVER_PASSWORD".into(), password.clone()),
        ];
        let args = ["serve", "--port", "0", "--hostname", "127.0.0.1"].map(str::to_owned);
        let argv = cloud_serve_args(&target.codespace, &target.dir, port, &args, &env)?;
        Ok(AgentTransport {
            argv, target: target.clone(), open_code_password: Some(password), open_code_port: Some(port), agent: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> CloudTarget {
        CloudTarget { codespace: "owned-space".into(), dir: "/workspaces/.locust/t_abcdef".into() }
    }
    fn host() -> CloudComputerHost<'static> {
        CloudComputerHost::new(
            &|_| panic!("this transport fixture never reaches gh"),
            &|_| panic!("this transport fixture never reaches git"),
            [("owned-space".into(), "acme/hearth".into())],
        )
    }

    #[test]
    fn guarded_cloud_transport_refuses_unowned_computers_and_outside_tasks() {
        let host = host();
        let mut target = fixture();
        target.codespace = "somebody-elses-space".into();
        assert!(host.codex_transport(&target, "/home/remote/.locust/npm/bin/codex", None).is_err());
        target.codespace = "owned-space".into();
        target.dir = "/workspaces/hearth".into();
        assert!(host.codex_transport(&target, "/home/remote/.locust/npm/bin/codex", None).is_err());
        target.dir = fixture().dir;
        assert!(host.codex_transport(&target, "/home/remote/.locust/npm/bin/../bin/codex", None).is_err());
        assert!(host.codex_transport(&target, "/usr/bin/codex", None).is_err());
    }

    #[test]
    fn guarded_cloud_transports_use_only_the_remote_agent_and_the_ssh_pipes() {
        let host = host();
        let target = fixture();
        let codex = host.codex_transport(&target, "/home/remote/.locust/npm/bin/codex", None).unwrap();
        // Electron cloud-computer.ts:354, agentLine :118–128.
        assert_eq!(codex.argv[..5], ["codespace", "ssh", "-c", "owned-space", "--"]);
        assert_eq!(codex.argv[5], format!("cd '{}' && {} /home/remote/.locust/npm/bin/codex 'app-server'", target.dir, super::super::AGENT_GUARD));

        let claude = host.claude_transport(&target, "/home/remote/.locust/npm/bin/claude", Mode::Ask, Some("haiku"), Some("low"), Some("session-id")).unwrap();
        let line = &claude.argv[5];
        for word in ["'--input-format' 'stream-json'", "'--output-format' 'stream-json'", "'--model' 'haiku'", "'--resume' 'session-id'", "'--strict-mcp-config'"] {
            assert!(line.contains(word), "{word} was left out");
        }
        for local in ["--settings", "--mcp-config", "--permission-prompt-tool", "--plugin-dir", "--allowedTools", "--add-dir"] {
            assert!(!line.contains(&format!("'{local}'")));
        }
        assert!(line.contains(super::super::AGENT_GUARD));

        let open_code = host.open_code_transport(&target, Mode::Ask, 57033).unwrap();
        assert_eq!(open_code.argv[..7], ["codespace", "ssh", "-c", "owned-space", "--", "-L", "57033:127.0.0.1:57033"]);
        assert!(open_code.argv[7].contains("'serve' '--port' '57033' '--hostname' '127.0.0.1'"));
        assert!(open_code.argv[7].contains(super::super::AGENT_GUARD));
        assert_eq!(open_code.server_password().unwrap().len(), 32);
    }

    #[test]
    fn the_agent_transport_rechecks_that_it_owns_the_computer_before_starting() {
        let host = host();
        let transport = host.codex_transport(&fixture(), "/home/remote/.locust/npm/bin/codex", None).unwrap();
        let foreign = CloudComputerHost::new(&|_| panic!("gh"), &|_| panic!("git"), []);
        assert!(matches!(
            transport.start(&foreign, Path::new("/missing/fake-gh"), Duration::from_secs(30)),
            Err(words) if words == "That is not a cloud computer Locust made for this repository."
        ));
    }

    #[test]
    fn job215_b_claude_rechecks_owned_computer_and_agent_before_opening_ssh() {
        let good = host();
        let target = fixture();
        let other = CloudComputerHost::new(&|_| panic!("gh"), &|_| panic!("git"), []);
        let transport = good.claude_transport(&target, "/home/remote/.locust/npm/bin/claude", Mode::Ask, None, None, None).unwrap();
        assert!(matches!(transport.start_claude(&other, Path::new("/missing/fake-gh")),
            Err(words) if words == "That is not a cloud computer Locust made for this repository."));
        let wrong = good.codex_transport(&target, "/home/remote/.locust/npm/bin/codex", None).unwrap();
        assert!(matches!(wrong.start_claude(&good, Path::new("/missing/fake-gh")),
            Err(words) if words == "That is not a Claude Code connection."));
    }

    #[cfg(unix)]
    #[test]
    fn job215_b_claude_cannot_send_the_prompt_to_a_wrong_or_cancelled_copy() {
        use runtime::Runtime;
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        let flag = Arc::new(AtomicBool::new(false));
        let mut fake = std::process::Command::new("/bin/sh");
        fake.args(["-c","cat >/dev/null"]);
        let mut runtime = runtime::claude::Claude::spawn_cloud(&mut fake, fixture().dir.into()).unwrap().with_cancel(flag.clone());
        let mut wrong = turn();
        wrong.folder = "/workspaces/another-task".into();
        assert!(runtime.start(&wrong).unwrap_err().to_string().contains("cannot use this cloud connection"));
        flag.store(true,Ordering::Release);
        assert!(runtime.start(&turn()).unwrap_err().to_string().contains("stopped before its prompt was sent"));
        assert!(!runtime.close_cloud_connection());
    }

    #[test]
    fn the_guarded_agent_connection_takes_protocol_input_and_stop_closes_it() {
        use std::{fs, os::unix::fs::PermissionsExt, time::Instant};
        let root = std::env::temp_dir().join(format!("locust-cloud-transport-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let gh = root.join("fake-gh");
        // This file, not gh, acts as the local transport. There is no network.
        // It exits if the agent command loses the guard, ownership or protocol.
        fs::write(&gh, format!(r#"#!/bin/sh
test "$1:$2:$3:$4:$5" = "codespace:ssh:-c:owned-space:--" || exit 2
test "$6" = "{}" || exit 3
test "$GH_PROMPT_DISABLED" = "1" || exit 4
while IFS= read -r line; do printf '%s\n' "$line"; done
"#, format!("cd '{}' && {} /home/remote/.locust/npm/bin/codex 'app-server'", fixture().dir, super::super::AGENT_GUARD))).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o700)).unwrap();
        let host = host();
        let mut process = host.codex_transport(&fixture(), "/home/remote/.locust/npm/bin/codex", None).unwrap()
            .start(&host, &gh, Duration::from_secs(30)).unwrap();
        assert_eq!(process.write(b"protocol request\n").unwrap(), 17);
        let until = Instant::now() + Duration::from_secs(30);
        let mut got = Vec::new();
        while !got.ends_with(b"protocol request\n") {
            match process.poll() {
                runner::GhEvent::Output(bytes) => got.extend(bytes),
                runner::GhEvent::Exited(code) => panic!("fake transport ended before its answer: {code}"),
                runner::GhEvent::Pending => std::thread::yield_now(),
            }
            assert!(Instant::now() < until, "fake transport did not answer");
        }
        // The fake is still waiting for its next request.
        process.stop();
        assert!(matches!(process.poll(), runner::GhEvent::Exited(130)));
        assert!(process.write(b"late").is_err());
    }

    fn fake_codex(program: &str, after_answer: &str) -> (runtime::codex::Codex, std::path::PathBuf) {
        use std::{fs, os::unix::fs::PermissionsExt, sync::atomic::{AtomicU64, Ordering}};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("locust-remote-codex-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        let gh = root.join("fake-gh");
        fs::write(&gh, format!(r#"#!/usr/bin/env python3
import json, sys
assert sys.argv[1:6] == ['codespace', 'ssh', '-c', 'owned-space', '--']
assert sys.argv[6] == {}
def emit(v):
    print(json.dumps(v), flush=True)
def end(thread, turn, status):
    emit({{'method':'turn/completed', 'params':{{'threadId':thread, 'turn':{{'id':turn,'status':status}}}}}})
for line in sys.stdin:
    v = json.loads(line)
    m = v.get('method')
    p = v.get('params', {{}})
    if m == 'initialized':
        continue
    if m == 'initialize':
        emit({{'id':v['id'],'result':{{}}}})
    elif m == 'thread/start':
        assert p['cwd'] == '/workspaces/.locust/t_abcdef'
        assert p['sandbox'] == 'workspace-write'
        assert 'config' not in p
        emit({{'id':v['id'],'result':{{'thread':{{'id':'thread'}}}}}})
    elif m == 'turn/start':
        assert p['threadId'] == 'thread'
        assert p['input'][0]['text'] == 'fixture prompt'
        assert p['model'] == 'fixture-model' and p['effort'] == 'high'
        end('thread','old-turn','completed')
        end('foreign-thread','own-turn','completed')
        emit({{'method':'turn/started','params':{{'threadId':'thread','turn':{{'id':'own-turn'}}}}}})
        {}
        emit({{'id':v['id'],'result':{{'turn':{{'id':'own-turn'}}}}}})
        {}
    elif m == 'turn/interrupt':
        assert p == {{'threadId':'thread','turnId':'own-turn'}}
        from pathlib import Path
        Path(sys.argv[0]).with_name('interrupt-received').write_text('once')
        emit({{'id':v['id'],'result':{{}}}})
        end('wrong-thread','own-turn','interrupted')
        end('thread','old-turn','interrupted')
        end('thread','own-turn','interrupted')
    else:
        raise RuntimeError('unexpected request: ' + str(m))
"#, serde_json::to_string(&format!("cd '{}' && {} /home/remote/.locust/npm/bin/codex 'app-server'", fixture().dir, super::super::AGENT_GUARD)).unwrap(), program, after_answer)).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o700)).unwrap();
        let host = host();
        let runtime = host.codex_transport(&fixture(), "/home/remote/.locust/npm/bin/codex", None).unwrap().start_codex(&host, &gh).unwrap();
        (runtime, root)
    }

    fn turn() -> runtime::Turn {
        runtime::Turn {
            prompt: "fixture prompt".into(), folder: fixture().dir.into(), model: Some("fixture-model".into()),
            effort: Some("high".into()), resume: None, mode: Mode::AcceptEdits, approvals: None,
            mission_id: "fixture-mission".into(), run_id: "fixture-run".into(),
        }
    }

    fn terminal(driver: &mut runtime::codex::Codex) -> runtime::Event {
        use runtime::Runtime;
        let until = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(event) = driver.next_event().unwrap()
                && matches!(event.kind.as_str(), "run.completed" | "run.cancelled" | "run.failed") {
                return event;
            }
            assert!(std::time::Instant::now() < until, "fake protocol never ended");
        }
    }

    #[test]
    fn ordinary_codex_driver_accepts_an_early_terminal_only_for_the_acknowledged_turn() {
        use runtime::{Runtime, codex::CloudEnd};
        let (mut driver, folder) = fake_codex("end('thread','own-turn','completed')", "pass");
        driver.start(&turn()).unwrap();
        assert_eq!(driver.cloud_end(), Some(CloudEnd::Confirmed));
        assert_eq!(terminal(&mut driver).kind, "run.completed");
        assert_eq!(driver.close_cloud_connection(), CloudEnd::Confirmed);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn ordinary_cloud_codex_stop_waits_for_its_own_terminal_and_closing_is_not_stop() {
        use runtime::{Runtime, codex::CloudEnd};
        // The fixture sent an old terminal before start's answer; that must
        // not end this run. Interrupt must address the acknowledged turn.
        let (mut driver, folder) = fake_codex("pass", "pass");
        driver.start(&turn()).unwrap();
        assert_eq!(driver.cloud_end(), Some(CloudEnd::Unknown));
        driver.stop().unwrap();
        assert_eq!(terminal(&mut driver).kind, "run.cancelled");
        assert_eq!(driver.close_cloud_connection(), CloudEnd::Confirmed);
        assert!(folder.join("interrupt-received").exists());
        std::fs::remove_dir_all(folder).unwrap();

        let (mut driver, folder) = fake_codex("pass", "pass");
        driver.start(&turn()).unwrap();
        assert_eq!(driver.close_cloud_connection(), CloudEnd::Unknown);
        assert!(!folder.join("interrupt-received").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn lost_cloud_codex_connection_is_not_a_confirmed_remote_end() {
        use runtime::{Runtime, codex::CloudEnd};
        // A local connection exit is indistinguishable from a remote child
        // continuing. Even after a normalizer has produced run.failed, the
        // owner must preserve the Working receipt for startup recovery.
        let (mut driver, folder) = fake_codex("print('fixture-not-a-protocol-line', flush=True)", "sys.exit(7)");
        driver.start(&turn()).unwrap();
        assert_eq!(terminal(&mut driver).kind, "run.failed");
        // EOF with only stale completion cannot certify the remote terminal.
        assert_eq!(driver.close_cloud_connection(), CloudEnd::Unknown);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn job213_remote_stop_without_terminal_receipt_is_not_drawn_as_stopped() {
        use runtime::{Runtime, codex::CloudEnd};
        let (mut driver, folder) = fake_codex("pass", "sys.exit(7)");
        driver.start(&turn()).unwrap();
        driver.stop().unwrap();
        let ended = terminal(&mut driver);
        assert_eq!(ended.kind,"run.failed");
        assert_eq!(driver.close_cloud_connection(),CloudEnd::Unknown);
        std::fs::remove_dir_all(folder).unwrap();
    }

}
