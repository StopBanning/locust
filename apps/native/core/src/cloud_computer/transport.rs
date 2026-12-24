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
}

impl AgentTransport {
    pub fn server_password(&self) -> Option<&str> {
        self.open_code_password.as_deref()
    }

    fn direct(target: &CloudTarget, bin: &str, args: &[String]) -> Result<Self, String> {
        let line = agent_line(&target.dir, bin, args, &[])?;
        Ok(Self {
            argv: vec![
                "codespace".into(), "ssh".into(), "-c".into(),
                target.codespace.clone(), "--".into(), line,
            ],
            target: target.clone(),
            open_code_password: None,
        })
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
        AgentTransport::direct(target, bin, &runtime::codex::app_server_args(version))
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
        let options = runtime::claude::PrintOptions {
            mode,
            model: model.filter(|m| *m != "account-default"),
            effort,
            resume,
            ..Default::default()
        };
        let args = runtime::claude::print_args(&options)?;
        AgentTransport::direct(target, bin, &args)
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
            argv, target: target.clone(), open_code_password: Some(password),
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
}
