//! Command text shared by the offline Codespaces host seams. Based on Electron's
//! main/cloud-computer.ts at 3f8b2e0b2. No shell or process is started here.
use crate::cloud_turns::{
    CLOUD_TASK_ROOT, CarriedFile, CloudChangeFile, PullRequestTarget, carried_path, cloud_task_dir,
    safe_branch_name,
};
use regex::Regex;
use std::sync::OnceLock;

pub const CLOUD_TOOLS: &str = "~/.locust/npm";
pub const CLOUD_OPENCODE: &str = "~/.locust/npm/bin/opencode";

const WORD_REFUSAL: &str = "That cannot be sent to the cloud computer as it is.";

fn single_quoted(text: &str) -> Result<String, String> {
    if text.chars().any(|ch| ch == '\'' || ch.is_control()) {
        return Err(WORD_REFUSAL.into());
    }
    Ok(format!("'{text}'"))
}

/// One caller-supplied POSIX word, never a fragment of shell syntax.
pub fn shell_word(text: &str) -> Result<String, String> {
    // Electron cloud-computer.ts:96–99: a double quote is data inside the single-quoted word.
    single_quoted(text)
}

/// Turn the already available no-pad URL alphabet into the padded standard alphabet
/// that a POSIX host's base64 decoder reads (the bytes themselves are unchanged).
fn base64(bytes: &[u8]) -> String {
    let mut text = crate::relay_crypto::to_base64url(bytes)
        .replace('-', "+")
        .replace('_', "/");
    while !text.len().is_multiple_of(4) {
        text.push('=');
    }
    text
}

fn protected_environment_name(name: &str) -> bool {
    matches!(
        name,
        "GITHUB_TOKEN"
            | "GH_TOKEN"
            | "GITHUB_CODESPACE_TOKEN"
            | "SSH_CONNECTION"
            | "SSH_CLIENT"
            | "SSH_TTY"
            | "BASH_ENV"
            | "ENV"
            | "GIT_TERMINAL_PROMPT"
    ) || name.starts_with("GIT_CONFIG")
}

/// Electron encodes values as bytes, not shell syntax. Never encode a token variable or
/// a name that could reinstall the credential helper, including in an error message.
pub fn env_assignment(name: &str, value: &str) -> Result<String, String> {
    let mut bytes = name.bytes();
    let first = bytes
        .next()
        .is_some_and(|b| b.is_ascii_uppercase() || b == b'_');
    if !first || !bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
        return Err("That is not a variable name.".into());
    }
    if protected_environment_name(name) {
        return Err("That variable cannot be sent to an agent on the cloud computer.".into());
    }
    Ok(format!(
        "{name}=$(printf %s {} | base64 -d)",
        base64(value.as_bytes())
    ))
}

/// Electron main/cloud-computer.ts:112–115. Never let the agent inherit the Codespace
/// token, its SSH-based loader, or Git's prompting and credential helper.
pub const AGENT_GUARD: &str = concat!(
    "GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=credential.helper GIT_CONFIG_VALUE_0= ",
    "env -u GITHUB_TOKEN -u GH_TOKEN -u GITHUB_CODESPACE_TOKEN -u SSH_CONNECTION -u SSH_CLIENT -u SSH_TTY"
);

/// Only the app's generated OpenCode fields may be added, not an inherited environment.
/// The caller must generate their values, never copy them from a local process environment.
pub fn agent_line(
    dir: &str,
    executable: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<String, String> {
    let mut command = executable.bytes();
    if !matches!(command.next(), Some(b'~' | b'/'))
        || !command.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'))
    {
        return Err("That is not a program Locust installed there.".into());
    }
    let dir = shell_word(dir)?;
    let mut words = Vec::with_capacity(env.len() + args.len() + 2);
    for (name, value) in env {
        if !matches!(
            name.as_str(),
            "OPENCODE_CONFIG_CONTENT" | "OPENCODE_SERVER_PASSWORD" | "OPENCODE_PURE"
        ) {
            return Err("That variable cannot be sent to an agent on the cloud computer.".into());
        }
        words.push(env_assignment(name, value)?);
    }
    words.push(AGENT_GUARD.into());
    words.push(executable.into());
    for arg in args {
        words.push(shell_word(arg)?);
    }
    Ok(format!("cd {dir} && {}", words.join(" ")))
}

/// Login shell for Locust’s private GitHub steps only. Its double quotes are *our shell syntax*,
/// never caller words: use only the fixed builders below, not an agent or user-supplied script.
pub fn own_line(steps: &[String]) -> Result<String, String> {
    Ok(format!("bash -lc {}", single_quoted(&steps.join(" && "))?))
}

fn check_base(base: &str) -> Result<(), String> {
    if base.len() == 40
        && base
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err("That is not a commit Locust made.".into())
    }
}

fn check_repo_dir(repo_dir: &str) -> Result<(), String> {
    if repo_dir.strip_prefix("/workspaces/").is_some_and(|repo| {
        !matches!(repo, "" | "." | "..")
            && repo
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    }) {
        Ok(())
    } else {
        Err("That is not a repository folder Locust can use there.".into())
    }
}

pub fn bring_steps(repo_dir: &str, task_id: &str, base: &str) -> Result<Vec<String>, String> {
    check_base(base)?;
    check_repo_dir(repo_dir)?;
    let dir = cloud_task_dir(task_id)?;
    let bundle = format!("/tmp/locust-{task_id}.bundle");
    Ok(vec![
        format!("cd {repo_dir}"),
        "git fetch -q origin".into(),
        format!("mkdir -p {CLOUD_TASK_ROOT}"),
        format!("cat > {bundle}"),
        format!("git bundle verify -q {bundle}"),
        format!("git fetch -q {bundle} refs/locust/{task_id}:refs/locust/{task_id}"),
        format!("rm -f {bundle}"),
        format!("git worktree add -q --detach {dir} {base}"),
    ])
}

pub fn change_line(task_id: &str, base: &str, patch: bool) -> Result<String, String> {
    check_base(base)?;
    let dir = shell_word(&cloud_task_dir(task_id)?)?;
    let kind = if patch { "--binary" } else { "--numstat" };
    Ok(format!(
        "cd {dir} && git add -A -N . && git diff {kind} {base}"
    ))
}

pub fn change_files_of(numstat: &str) -> Vec<CloudChangeFile> {
    fn count(text: &str) -> Option<u64> {
        if text == "-" {
            Some(0)
        } else if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
            text.parse().ok()
        } else {
            None
        }
    }
    numstat
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '\t');
            let added = fields.next()?;
            let removed = fields.next()?;
            let path = fields.next().filter(|p| !p.is_empty())?.into();
            Some(CloudChangeFile {
                path,
                added: count(added)?,
                removed: count(removed)?,
                binary: added == "-",
            })
        })
        .collect()
}

pub fn open_code_install_line(version: &str) -> Result<String, String> {
    let mut parts = version.split('.');
    let exact = (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }) && parts.next().is_none();
    if !exact {
        return Err("That is not an OpenCode version.".into());
    }
    Ok(format!(
        "test \"$({CLOUD_OPENCODE} --version 2>/dev/null)\" = {version} || {{ mkdir -p {CLOUD_TOOLS} && npm i -g --prefix {CLOUD_TOOLS} opencode-ai@{version} > /tmp/locust-opencode-install.log 2>&1; }}; {CLOUD_OPENCODE} --version"
    ))
}

// Electron cloud-computer.ts:361–364. This encoder is only for validated
// attachment paths written into the stdin script, never for agent arguments.
fn script_word(text: &str) -> Result<String, String> {
    if text.chars().any(char::is_control) {
        return Err(WORD_REFUSAL.into());
    }
    Ok(format!("'{}'", text.replace('\'', "'\\''")))
}

/// Attachments arrive as stdin, not argv.
pub fn carry_script(files: &[CarriedFile]) -> Result<String, String> {
    let mut script = String::from(concat!(
        "set -e\n",
        "common=$(git rev-parse --git-common-dir)\n",
        "mkdir -p \"$common/info\"\n",
        "grep -qxF .locust/ \"$common/info/exclude\" 2>/dev/null || echo .locust/ >> \"$common/info/exclude\"\n",
    ));
    for file in files {
        if !carried_path(&file.path) {
            return Err("That is not a file Locust attached.".into());
        }
        let path = script_word(&file.path)?;
        let (folder, _) = file
            .path
            .rsplit_once('/')
            .expect("a carried path has a folder");
        script.push_str(&format!(
            "mkdir -p {}\nbase64 -d > {path} <<'LOCUST_FILE'\n",
            script_word(folder)?
        ));
        let encoded = base64(&file.bytes);
        for from in (0..encoded.len()).step_by(76) {
            script.push_str(&encoded[from..(from + 76).min(encoded.len())]);
            script.push('\n');
        }
        script.push_str("LOCUST_FILE\n");
    }
    script.push_str("echo LOCUST_CARRIED\n");
    Ok(script)
}

pub fn pull_request_steps(
    repo_dir: &str,
    task_id: &str,
    base: &str,
    target: &PullRequestTarget,
) -> Result<Vec<String>, String> {
    check_base(base)?;
    check_repo_dir(repo_dir)?;
    let valid = match target {
        PullRequestTarget::New { from, wanted } => {
            safe_branch_name(wanted) && from.as_deref().is_none_or(safe_branch_name)
        }
        PullRequestTarget::Add { branch } => safe_branch_name(branch),
    };
    if !valid {
        return Err("That is not a branch name Locust will pass to git.".into());
    }
    let dir = cloud_task_dir(task_id)?;
    let scratch = format!("{dir}-pr");
    let patch = format!("/tmp/locust-{task_id}.patch");
    let message = format!("/tmp/locust-{task_id}.message");
    let mut steps = vec![
        format!("cat > {message}"),
        format!("cd {dir}"),
        "git add -A -N .".into(),
        format!("git diff --binary {base} > {patch}"),
        format!("test -s {patch}"),
        format!("cd {repo_dir}"),
        format!("rm -rf {scratch}"),
        "git worktree prune".into(),
    ];
    let fetch = "git fetch -q origin \"$into\"".into();
    let worktree = format!("git worktree add -q --detach {scratch} \"origin/$into\"");
    match target {
        PullRequestTarget::New { from, wanted } => steps.extend([
            format!("into={}", from.as_deref().unwrap_or_default()),
            "{ { test -n \"$into\" && git ls-remote --exit-code -q --heads origin \"$into\" > /dev/null; } || into=$(git symbolic-ref --short refs/remotes/origin/HEAD | sed s@^origin/@@); }".into(),
            fetch,
            worktree,
            format!("b={wanted}"),
            "n=1".into(),
            format!("while git ls-remote --exit-code -q --heads origin \"$b\" > /dev/null; do n=$((n+1)); b={wanted}-$n; done"),
        ]),
        PullRequestTarget::Add { branch } => steps.extend([
            format!("into={branch}"),
            fetch,
            worktree,
            "b=\"$into\"".into(),
        ]),
    }
    steps.extend([
        format!("cd {scratch}"),
        format!("git apply --3way --binary {patch}"),
        "git add -A".into(),
        format!("git commit -q -F {message}"),
        "git push -q origin \"HEAD:refs/heads/$b\"".into(),
        format!("cd {repo_dir}"),
        format!("git worktree remove --force {scratch}"),
        format!("rm -f {patch} {message}"),
        "echo \"LOCUST_BRANCH=$b\"".into(),
        "echo \"LOCUST_INTO=$into\"".into(),
    ]);
    Ok(steps)
}

pub fn needs_codespace_permission(said: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(
        r"(?i)codespace[^\r\n\u{2028}\u{2029}]{0,40}scope|scope[^\r\n\u{2028}\u{2029}]{0,40}codespace|must have[^\r\n\u{2028}\u{2029}]{0,40}codespace|admin:org|HTTP 403"
    ).expect("Codespaces permission error pattern")).is_match(said)
}

/// The argv only. The host chooses an owned Codespace and supplies the start seam.
pub fn cloud_serve_args(
    codespace: &str,
    dir: &str,
    port: u16,
    args: &[String],
    env: &[(String, String)],
) -> Result<Vec<String>, String> {
    if codespace.is_empty()
        || codespace.starts_with('-')
        || !codespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("That is not a cloud computer Locust can use.".into());
    }
    if port == 0 {
        return Err("No port was free.".into());
    }
    let mut remote = args.to_owned();
    let given = remote
        .iter()
        .position(|arg| arg == "--port")
        .and_then(|at| remote.get_mut(at + 1))
        .ok_or("The OpenCode server was not given a port.")?;
    *given = port.to_string();
    let line = agent_line(dir, CLOUD_OPENCODE, &remote, env)?;
    Ok(vec![
        "codespace".into(),
        "ssh".into(),
        "-c".into(),
        codespace.into(),
        "--".into(),
        "-L".into(),
        format!("{port}:127.0.0.1:{port}"),
        line,
    ])
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
