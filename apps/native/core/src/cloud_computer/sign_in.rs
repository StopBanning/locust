//! Offline Cloud Computer sign-in, Electron main/cloud-computer.ts:231–301, 724–785.
//! This module does not choose a process, socket, clock or browser implementation.
use super::*;
use url::Url;

const WAIT: Duration = Duration::from_secs(10 * 60);
const FORWARD_WAIT: Duration = Duration::from_secs(30);
const MAX_LINE: usize = 8192;
const SAFE_REASON: &str = "OAuth error: the request was refused.";

pub struct SignInPage<'a> {
    // An OAuth address belongs to the browser callback, never a diagnostic. Do not derive Debug.
    pub url: &'a str,
    pub port: u16,
}

/// Validate both the agent's HTTPS page and its own loopback return address before any browser call.
pub fn sign_in_page(agent: CloudAgent, input: &str) -> Option<SignInPage<'_>> {
    let raw = input.trim();
    if raw.len() > 4000 || raw.chars().any(char::is_control) {
        return None;
    }
    let page = Url::parse(raw).ok()?;
    let hosts: &[&str] = match agent {
        CloudAgent::Claude => &[
            "claude.com",
            "claude.ai",
            "platform.claude.com",
            "console.anthropic.com",
        ],
        CloudAgent::Codex => &["auth.openai.com"],
    };
    if page.scheme() != "https"
        || !page.username().is_empty()
        || page.password().is_some()
        || page.port().is_some()
        || !hosts.contains(&page.host_str()?)
    {
        return None;
    }
    let mut pairs = page.query_pairs().filter(|(key, _)| key == "redirect_uri");
    let back = Url::parse(&pairs.next()?.1).ok()?;
    if pairs.next().is_some()
        || back.scheme() != "http"
        || !matches!(back.host_str(), Some("localhost" | "127.0.0.1"))
        || !back.username().is_empty()
        || back.password().is_some()
        || back.fragment().is_some()
    {
        return None;
    }
    let port = back.port().filter(|port| *port >= 1024)?;
    Some(SignInPage { url: raw, port })
}

/// The remote browser shim passes the page over the private protocol but does not launch it.
/// The agent gets no terminal or input; only a fixed, classified error can leave its output pipe.
pub fn sign_in_script(agent: CloudAgent) -> String {
    let login = match agent {
        CloudAgent::Claude => "auth login",
        CloudAgent::Codex => "login",
    };
    [
        "set -u".into(),
        "umask 077".into(),
        "O=$(mktemp -d) || exit 1".into(),
        r#"D="$O/open""#.into(),
        "pid= filter=".into(),
        r#"cleanup() { if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; fi; if [ -n "$filter" ]; then kill "$filter" 2>/dev/null || true; fi; rm -rf "$O"; }"#.into(),
        "trap cleanup EXIT".into(),
        "trap 'exit 1' HUP INT TERM".into(),
        r#"mkdir -p "$D" || exit 1"#.into(),
        r#"printf '%s\n' '#!/bin/sh' 'f=$(mktemp "$LOCUST_OPENED/page.XXXXXXXX") || exit 1' 'printf "%s\n" "$1" > "$f" && mv "$f" "$f.url"' > "$D/open""#.into(),
        r#"chmod +x "$D/open" || exit 1"#.into(),
        r#"ln -sf "$D/open" "$D/xdg-open" || exit 1"#.into(),
        r#"mkfifo "$O/stream" || exit 1"#.into(),
        format!(r#"(grep -m 1 -xF '{SAFE_REASON}' > "$O/reason"; cat <&0 >/dev/null) < "$O/stream" &"#),
        "filter=$!".into(),
        format!(r#"LOCUST_OPENED="$O" PATH="$D:$PATH" BROWSER="$D/open" {AGENT_GUARD} timeout 900 {CLOUD_TOOLS}/bin/{} {login} > "$O/stream" 2>&1 < /dev/null &"#, agent.as_str()),
        "pid=$!".into(),
        r#"relay() { for f in "$O"/*.url; do [ -e "$f" ] || continue; printf 'LOCUST_OPEN %s\n' "$(head -c 4000 "$f" | tr -d '\r\n')"; rm -f "$f"; done; }"#.into(),
        "while kill -0 \"$pid\" 2>/dev/null; do relay; sleep 0.2; done".into(),
        r#"wait "$pid"; code=$?; pid=; wait "$filter"; filter="#.into(),
        "relay".into(),
        format!(r#"if [ -s "$O/reason" ]; then printf '%s\n' 'LOCUST_SAID {SAFE_REASON}'; fi"#),
        "echo \"LOCUST_DONE $code\"".into(),
    ].join("\n")
}

/// Encode only a Locust-owned script. No browser reply, URL, or credential belongs here.
pub fn script_line(script: &str) -> String {
    let mut encoded = crate::relay_crypto::to_base64url(script.as_bytes())
        .replace('-', "+")
        .replace('_', "/");
    while !encoded.len().is_multiple_of(4) {
        encoded.push('=');
    }
    format!(r#"bash -c "$(printf %s {encoded} | base64 -d)""#)
}

/// Match the whole-path launch of Electron cloud-computer.ts:231–235.
pub fn cloud_launch_of(agent: CloudAgent, bin: &str) -> Result<String, String> {
    if bin
        .strip_prefix('/')
        .is_none_or(|tail| tail.is_empty() || !tail.bytes().all(path_byte))
    {
        return Err(format!(
            "That is not where Locust put {} there.",
            agent.display_name()
        ));
    }
    Ok(bin.to_owned())
}

/// No Debug: a process event can transiently carry an OAuth page.
pub enum SignInEvent {
    Output {
        process: u64,
        bytes: Vec<u8>,
    },
    Exited {
        process: u64,
        permission_denied: bool,
    },
    Cancelled,
    TimedOut,
}

pub trait SignInIo {
    fn start(&mut self, argv: &[String]) -> Result<u64, ()>;
    /// Wait no longer than max_wait, and classify the exit without surfacing CLI output.
    fn next_event(&mut self, max_wait: Duration) -> SignInEvent;
    /// Host adapters must bind/probe only 127.0.0.1. There is no default adapter.
    fn port_free(&mut self, port: u16) -> bool;
    /// Return true only while both processes are still live and the loopback request answered.
    fn reaches(&mut self, relay: u64, forward: u64, port: u16, max_wait: Duration) -> bool;
    fn stop(&mut self, process: u64);
}

impl CloudComputerHost<'_> {
    pub fn sign_in(
        &self,
        name: &str,
        agent: CloudAgent,
        io: &mut dyn SignInIo,
        open: &mut dyn FnMut(&str) -> Result<(), ()>,
        waiting: &mut dyn FnMut(),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), CloudComputerError> {
        self.require_owned(name, None)
            .map_err(CloudComputerError::Other)?;
        let who = agent.display_name();
        let stopped = || CloudComputerError::Other(format!("Signing {who} in was stopped."));
        if cancelled() {
            return Err(stopped());
        }
        let started = Instant::now();
        let relay = io
            .start(&words(&[
                "codespace",
                "ssh",
                "-c",
                name,
                "--",
                &script_line(&sign_in_script(agent)),
            ]))
            .map_err(|_| {
                CloudComputerError::Other(format!(
                    "{who}'s sign-in on your cloud computer ended before it was done."
                ))
            })?;
        let mut forward = None;
        let mut pending = Vec::<u8>::new();
        let mut offered = false;
        let mut safe_reason = false;
        let timed_out = || {
            CloudComputerError::Other(format!(
                "{who} was not signed in: the page in your browser was not finished within {} minutes. Try again when you are ready.", WAIT.as_secs() / 60
            ))
        };
        let bad_page = || {
            CloudComputerError::Other(format!(
                "Your cloud computer asked to open a page that is not {who}'s sign-in, so Locust did not open it."
            ))
        };
        let finish = (|| {
            loop {
                if cancelled() {
                    return Err(stopped());
                }
                let Some(left) = WAIT.checked_sub(started.elapsed()) else {
                    return Err(timed_out());
                };
                match io.next_event(left) {
                    SignInEvent::TimedOut => return Err(timed_out()),
                    SignInEvent::Cancelled => return Err(stopped()),
                    SignInEvent::Exited { process, .. } if forward == Some(process) => {
                        return Err(CloudComputerError::Other(format!(
                            "The connection for {who}'s sign-in closed before it was done. Try again."
                        )));
                    }
                    SignInEvent::Exited {
                        process,
                        permission_denied,
                    } if process == relay => {
                        return Err(if permission_denied {
                            CloudComputerError::Permission("GitHub has not let Locust use your codespaces yet. Allow it once in your browser, then try again.".into())
                        } else {
                            CloudComputerError::Other(format!(
                                "{who}'s sign-in on your cloud computer ended before it was done. Try again."
                            ))
                        });
                    }
                    SignInEvent::Output { process, bytes } if process == relay => {
                        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
                            if pending.len().saturating_add(part.len()) > MAX_LINE {
                                return Err(bad_page());
                            }
                            pending.extend_from_slice(part);
                            if !part.ends_with(b"\n") {
                                continue;
                            }
                            let line = std::str::from_utf8(&pending)
                                .map_err(|_| bad_page())?
                                .trim_end_matches(['\r', '\n']);
                            if let Some(text) = line.strip_prefix("LOCUST_OPEN ") {
                                if !offered {
                                    offered = true;
                                    let page = sign_in_page(agent, text).ok_or_else(bad_page)?;
                                    if !io.port_free(page.port) {
                                        return Err(CloudComputerError::Other(format!(
                                            "{who}'s sign-in comes back to port {} on this computer, and something here is using it -- perhaps {who} signing in here. Finish or close that, then try again.",
                                            page.port
                                        )));
                                    }
                                    if cancelled() {
                                        return Err(stopped());
                                    }
                                    let port = page.port;
                                    let tunnel = io.start(&words(&["codespace", "ssh", "-c", name, "--", "-N", "-L",
                                        &format!("127.0.0.1:{port}:127.0.0.1:{port}"), "-o", "ExitOnForwardFailure=yes"]))
                                        .map_err(|_| CloudComputerError::Other(format!("The connection for {who}'s sign-in could not start. Try again.")))?;
                                    if tunnel == relay {
                                        return Err(CloudComputerError::Other(format!(
                                            "The connection for {who}'s sign-in could not start. Try again."
                                        )));
                                    }
                                    forward = Some(tunnel);
                                    let remaining = WAIT
                                        .checked_sub(started.elapsed())
                                        .ok_or_else(timed_out)?;
                                    if !io.reaches(relay, tunnel, port, FORWARD_WAIT.min(remaining))
                                    {
                                        return Err(CloudComputerError::Other(format!(
                                            "Locust could not reach {who}'s sign-in on your cloud computer from here. Try again."
                                        )));
                                    }
                                    if cancelled() {
                                        return Err(stopped());
                                    }
                                    if started.elapsed() >= WAIT {
                                        return Err(timed_out());
                                    }
                                    open(page.url).map_err(|_| {
                                        CloudComputerError::Other(format!(
                                            "{who}'s sign-in page could not be opened here."
                                        ))
                                    })?;
                                    waiting();
                                }
                            } else if let Some(text) = line.strip_prefix("LOCUST_SAID ") {
                                safe_reason |= text.trim() == SAFE_REASON;
                            } else if let Some(code) = line.strip_prefix("LOCUST_DONE ") {
                                let reason = match code.trim() {
                                    "0" => return Ok(()),
                                    _ if safe_reason => SAFE_REASON,
                                    "124" => "it waited too long for the page in your browser.",
                                    _ => "it did not say why.",
                                };
                                return Err(CloudComputerError::Other(format!(
                                    "{who} was not signed in: {reason}"
                                )));
                            }
                            pending.clear();
                        }
                    }
                    _ => {}
                }
            }
        })();
        io.stop(relay);
        if let Some(process) = forward {
            if process != relay {
                io.stop(process);
            }
        }
        finish
    }

    pub fn sign_out(&self, name: &str, agent: CloudAgent) -> Result<(), CloudComputerError> {
        let who = agent.display_name();
        let what = format!("{who} could not be signed out on your cloud computer");
        let logout = match agent {
            CloudAgent::Claude => "auth logout",
            CloudAgent::Codex => "logout",
        };
        let line = format!(
            "{AGENT_GUARD} {CLOUD_TOOLS}/bin/{} {logout}; echo \"LOCUST_STATUS=$?\"",
            agent.as_str()
        );
        let answer = self
            .there(name, line, None, 60)
            .map_err(CloudComputerError::Other)?;
        if answer.code != 0 {
            return Err(refusal(&answer, &what));
        }
        if last_line(&answer.stdout()) != "LOCUST_STATUS=0" {
            return Err(CloudComputerError::Other(generic(&what)));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "sign_in_tests.rs"]
mod tests;
