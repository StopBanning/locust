//! Cloud computer turn dispatch (`apps/desktop/src/main/codex-mission.ts`):
//! gates cloud-eligible runtimes and models, readies the cloud computer before
//! recording anything, carries `.locust/attachments/` files, briefs the agent
//! with its cloud copy path (`own_folder`), spawns the remote runtime without
//! local guards or local servers, and calls `settled` when the turn ends.

use std::path::Path;

use crate::cloud_turns::{
    CloudAgent, CloudPrepared, CloudSetup, CloudSignIn, CloudStartPhase, carried_path,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudTarget {
    pub codespace: String,
    pub dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudSpawnCall {
    pub path: String,
    pub args: Vec<String>,
    pub cwd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CloudPrepareRequest {
    pub mission_id: String,
    pub folder: String,
    pub follows: Option<String>,
    pub open_code_version: Option<String>,
    pub agent: Option<(CloudAgent, Option<String>)>,
    pub set_up: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudDispatchError {
    RuntimeStartFailed {
        message: String,
    },
    CloudSetupNeeded {
        message: String,
        setup: CloudSetup,
    },
    CloudSignInNeeded {
        message: String,
        sign_in: CloudSignIn,
    },
    /// Preparation already published this mission's cloud receipt. A failed
    /// local admission is not proof that Send can be retried.
    AdmissionUncertain {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudDispatchInput<'a> {
    pub mission_id: &'a str,
    pub folder: &'a Path,
    pub runtime: &'a str,
    pub cli_version: Option<&'a str>,
    pub model: Option<&'a str>,
    pub prompt: &'a str,
    pub follows: Option<&'a str>,
    pub side: bool,
    pub set_up: bool,
}

pub trait CloudTurnHooks {
    fn prepare(
        &self,
        req: CloudPrepareRequest,
        say: &mut dyn FnMut(CloudStartPhase),
    ) -> CloudPrepared;
    fn carry(&self, mission_id: &str, folder: &Path, files: &[String]);
    fn settled(&self, mission_id: &str);
    fn record_mission(&self, mission_id: &str, target: &CloudTarget, prompt: &str) -> Result<(), String>;
    fn brief_hint(&self, own_folder: Option<&str>);
    fn spawn_cloud_claude(&self, target: &CloudTarget, call: CloudSpawnCall);
    fn spawn_cloud_codex(&self, target: &CloudTarget, bin: &str, args: &[String]);
    fn spawn_cloud_opencode(&self, target: &CloudTarget, args: &[String]);
}

/// Only the real composer's leading attachment preamble belongs to this
/// message. Use its shared reader (including "Read these N files"), not a
/// scan of the person's prose. The cloud's anchored carry still validates
/// each path and its bytes at the disk boundary.
pub fn prompt_attachment_files(prompt: &str) -> Vec<String> {
    crate::attachments::split_attachments(prompt).1.into_iter()
        .filter(|path| carried_path(path)).collect()
}

/// A file name with a control character is JSON-quoted by the composer.
/// Recognize that representation too, without granting disk authority to a
/// word in the prompt. Only the actual leading attachment list is checked.
#[cfg(any(unix, test))]
pub(crate) fn has_unplaced_absolute_attachment(prompt: &str) -> bool {
    crate::attachments::split_attachments(prompt).1.iter().any(|file| {
        Path::new(file).is_absolute()
            || serde_json::from_str::<String>(file).ok().is_some_and(|name| Path::new(&name).is_absolute())
    })
}

/// Builds the Claude Code CLI arguments for a cloud turn: never includes local-computer
/// guards (`--settings`, `--mcp-config`, `--permission-prompt-tool`, `--plugin-dir`, `--allowedTools`).
pub fn cloud_claude_args(model: Option<&str>) -> Vec<String> {
    let mut args = vec!["--print".into()];
    if let Some(m) = model
        && !m.is_empty()
        && m != "account-default"
    {
        args.push("--model".into());
        args.push(m.into());
    }
    args
}

/// The native Claude command recorded in the ledger and sent over the guarded
/// transport. Unlike a local command it never has local settings, tools or paths.
pub(crate) fn cloud_claude_print_args(
    mode: crate::approval::Mode, model: Option<&str>, effort: Option<&str>, resume: Option<&str>,
) -> Result<Vec<String>, String> {
    crate::runtime::claude::print_args(&crate::runtime::claude::PrintOptions {
        mode, model: model.filter(|m| !m.is_empty() && *m != "account-default"), effort, resume,
        ..Default::default()
    })
}

/// Dispatches a turn sent with Cloud through the cloud computer seams.
pub fn dispatch_cloud_turn<H: CloudTurnHooks>(
    input: CloudDispatchInput<'_>,
    hooks: &H,
    say: &mut dyn FnMut(CloudStartPhase),
) -> Result<(), CloudDispatchError> {
    if !matches!(input.runtime, "opencode" | "claude" | "codex") {
        return Err(CloudDispatchError::RuntimeStartFailed {
            message: "Your cloud computer runs OpenCode, Claude Code and Codex teammates for now. Pick one of their models, or turn Cloud off.".into(),
        });
    }
    if input.side {
        return Err(CloudDispatchError::RuntimeStartFailed {
            message: "A question on the side is asked on this computer, not on your cloud computer.".into(),
        });
    }
    if input
        .model
        .is_some_and(|m| m.starts_with("own-"))
    {
        return Err(CloudDispatchError::RuntimeStartFailed {
            message: "A model of your own answers from this computer, so it cannot go to your cloud computer. Pick an OpenCode model, or turn Cloud off.".into(),
        });
    }

    let agent = match input.runtime {
        "claude" => Some(CloudAgent::Claude),
        "codex" => Some(CloudAgent::Codex),
        _ => None,
    };

    let prepared = hooks.prepare(
        CloudPrepareRequest {
            mission_id: input.mission_id.to_string(),
            folder: input.folder.to_string_lossy().to_string(),
            follows: input.follows.map(str::to_string),
            open_code_version: input.cli_version.map(str::to_string),
            agent: agent.map(|rt| (rt, input.cli_version.map(str::to_string))),
            set_up: input.set_up,
        },
        say,
    );

    let (dir, codespace, bin) = match prepared {
        CloudPrepared::Ok {
            dir,
            codespace,
            bin,
        } => (dir, codespace, bin),
        CloudPrepared::Err {
            message,
            setup,
            sign_in,
        } => {
            if message == crate::cloud_turns::ALREADY_ADMITTED {
                return Err(CloudDispatchError::AdmissionUncertain { message });
            }
            if let Some(sign_in) = sign_in {
                return Err(CloudDispatchError::CloudSignInNeeded { message, sign_in });
            }
            if let Some(setup) = setup {
                return Err(CloudDispatchError::CloudSetupNeeded { message, setup });
            }
            return Err(CloudDispatchError::RuntimeStartFailed { message });
        }
    };

    if agent.is_some() && bin.is_none() {
        return Err(CloudDispatchError::AdmissionUncertain {
            message: "Your cloud computer did not say where its copy of the agent is. It was not started again.".into(),
        });
    }

    // Carry the message's own files before the agent starts; nothing sent if none.
    let files = prompt_attachment_files(input.prompt);
    if !files.is_empty() {
        hooks.carry(input.mission_id, input.folder, &files);
    }

    // Brief stands in the cloud copy, never this computer's folder.
    hooks.brief_hint(Some(&dir));
    let target = CloudTarget {
        codespace,
        dir: dir.clone(),
    };
    // Electron codex-mission.ts:2986–3069: createMission is awaited, and
    // a persistence failure returns before the provider launch. The cloud
    // receipt already exists; keep it for reconciliation rather than
    // presenting this as a known-unsent draft that can be sent twice.
    if hooks.record_mission(input.mission_id, &target, input.prompt).is_err() {
        return Err(CloudDispatchError::AdmissionUncertain {
            message: "Locust could not confirm the cloud mission in the durable local ledger. It was not started again.".into(),
        });
    }
    match input.runtime {
        "claude" => {
            let call = CloudSpawnCall {
                path: bin.unwrap_or_default(),
                args: cloud_claude_args(input.model),
                cwd: dir,
            };
            hooks.spawn_cloud_claude(&target, call);
        }
        "codex" => {
            hooks.spawn_cloud_codex(&target, &bin.unwrap_or_default(), &["app-server".into()]);
        }
        "opencode" => {
            hooks.spawn_cloud_opencode(&target, &["serve".into(), "--port".into(), "0".into()]);
        }
        _ => unreachable!(),
    }

    hooks.settled(input.mission_id);
    Ok(())
}

#[cfg(test)]
#[path = "cloud_turn_dispatch_tests.rs"]
mod tests;
