use super::*;
use std::cell::Cell;
use std::collections::VecDeque;

const NAME: &str = "locust-hearth-x7q9";
const REPO: &str = "acme/hearth";
const CLAUDE: &str = "https://claude.com/cai/oauth/authorize?code=true&client_id=00000000-0000-4000-8000-000000000000&response_type=code&redirect_uri=http%3A%2F%2Flocalhost%3A42233%2Fcallback&scope=user%3Ainference&code_challenge=X&code_challenge_method=S256&state=X";
const CODEX: &str = "https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_example&redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback&code_challenge=X&code_challenge_method=S256&state=X&scope=openid+profile";

fn never_gh(_: GhRequest<'_>) -> CommandAnswer {
    panic!("unexpected gh port")
}
fn never_git(_: GitRequest<'_>) -> CommandAnswer {
    panic!("unexpected git port")
}
fn host<'a>(gh: &'a GhRun<'a>) -> CloudComputerHost<'a> {
    CloudComputerHost::new(gh, &never_git, [(NAME.into(), REPO.into())])
}
fn output(text: &str) -> SignInEvent {
    SignInEvent::Output {
        process: 1,
        bytes: text.as_bytes().to_vec(),
    }
}
fn err(out: Result<(), CloudComputerError>) -> String {
    error_text(out.expect_err("the fake sign-in is refused"))
}
fn answer(code: i32, stdout: &str, stderr: &str) -> CommandAnswer {
    CommandAnswer {
        code,
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}
struct Ports {
    events: VecDeque<SignInEvent>,
    calls: Vec<Vec<String>>,
    stopped: Vec<u64>,
    probes: Vec<u16>,
    waits: Vec<Duration>,
    free: bool,
    through: bool,
}
impl Ports {
    fn new(events: impl IntoIterator<Item = SignInEvent>) -> Self {
        Self {
            events: events.into_iter().collect(),
            calls: Vec::new(),
            stopped: Vec::new(),
            probes: Vec::new(),
            waits: Vec::new(),
            free: true,
            through: true,
        }
    }
}
impl SignInIo for Ports {
    fn start(&mut self, argv: &[String]) -> Result<u64, ()> {
        self.calls.push(argv.to_vec());
        Ok(self.calls.len() as u64)
    }

    fn next_event(&mut self, left: Duration) -> SignInEvent {
        assert!(left <= WAIT);
        self.waits.push(left);
        self.events
            .pop_front()
            .expect("all fixture events were explicit")
    }

    fn port_free(&mut self, port: u16) -> bool {
        self.probes.push(port);
        self.free
    }

    fn reaches(&mut self, relay: u64, forward: u64, port: u16, max_wait: Duration) -> bool {
        assert_eq!((relay, forward, max_wait), (1, 2, FORWARD_WAIT));
        self.probes.push(port);
        self.through
    }

    fn stop(&mut self, process: u64) {
        self.stopped.push(process);
    }
}
fn sign(
    ports: &mut Ports,
    agent: CloudAgent,
    opened: &mut Vec<String>,
) -> Result<(), CloudComputerError> {
    host(&never_gh).sign_in(
        NAME,
        agent,
        ports,
        &mut |url| {
            opened.push(url.into());
            Ok(())
        },
        &mut || {},
        &|| false,
    )
}

// case: is opened only when it is that agent's own, coming back to a port on localhost
#[test]
fn accepts_only_the_agents_maker_and_loopback_page() {
    let claude = sign_in_page(CloudAgent::Claude, CLAUDE).unwrap();
    assert_eq!((claude.url, claude.port), (CLAUDE, 42233));
    let wrapped = format!("  {CODEX}\n");
    let codex = sign_in_page(CloudAgent::Codex, &wrapped).unwrap();
    assert_eq!((codex.url, codex.port), (CODEX, 1455));
}

// case: is never opened from another host, over plain http, with a name in it, or for another agent
#[test]
fn rejects_untrusted_makers_userinfo_and_wrong_agent() {
    const BACK: &str = "redirect_uri=http%3A%2F%2Flocalhost%3A42233%2Fcallback";
    for origin in [
        "https://invalid.example",
        "https://claude.com.invalid.example",
        "http://claude.com",
        "https://fixture:unused@claude.com", // public-guard: allow
        "https://claude.com:8080",
    ] {
        let page = format!("{origin}/cai/oauth/authorize?{BACK}");
        assert!(
            sign_in_page(CloudAgent::Claude, &page).is_none(),
            "non-maker origin did not refuse"
        );
    }
    assert!(sign_in_page(CloudAgent::Claude, CODEX).is_none());
    assert!(sign_in_page(CloudAgent::Claude, "not a page at all").is_none());
}

// case: is never opened when its answer goes anywhere but a port here: not to a web page, another host or a low port
#[test]
fn rejects_non_loopback_low_port_and_ambiguous_redirects() {
    for back in [
        "https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback",
        "http%3A%2F%2Finvalid.example%3A42233%2Fcallback",
        "http%3A%2F%2Flocalhost%3A80%2Fcallback",
        "http%3A%2F%2Flocalhost%2Fcallback",
        "http%3A%2F%2Ffixture%40localhost%3A42233%2Fcallback",
        "http%3A%2F%2Flocalhost%3A42233%2Fcallback%23fragment",
    ] {
        let page = format!("https://claude.com/cai/oauth/authorize?redirect_uri={back}");
        assert!(sign_in_page(CloudAgent::Claude, &page).is_none());
    }
    assert!(
        sign_in_page(
            CloudAgent::Claude,
            "https://claude.com/cai/oauth/authorize?code=true"
        )
        .is_none()
    );
    assert!(
        sign_in_page(
            CloudAgent::Claude,
            &format!("{CLAUDE}&redirect_uri=http%3A%2F%2Flocalhost%3A9999")
        )
        .is_none()
    );
}

// case: relays the page the agent opens, its last words and its end, and gives it no terminal or input
#[cfg(unix)]
#[test]
fn real_local_script_relays_only_the_page_and_classified_words() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};
    if !Path::new("/bin/bash").is_file() {
        return;
    }
    let tmp = ScratchIndex::new().unwrap();
    let home = &tmp.0;
    let bin = home.join(".locust/npm/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let agent = bin.join("claude");
    let fake = format!(
        "#!/bin/sh\n[ \"$*\" = 'auth login' ] || exit 7\n[ ! -t 0 ] || exit 8\n[ -z \"$(cat)\" ] || exit 9\n[ -z \"${{GH_TOKEN+x}}${{GITHUB_TOKEN+x}}${{GITHUB_CODESPACE_TOKEN+x}}${{SSH_CONNECTION+x}}\" ] || exit 10\n\"$BROWSER\" '{CLAUDE}'\nprintf '%s\\n' 'invented-provider-secret-not-for-output' '{SAFE_REASON}'\n"
    );
    std::fs::write(&agent, fake).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o700)).unwrap();
    let timeout = bin.join("timeout");
    std::fs::write(
        &timeout,
        "#!/bin/sh\n[ \"$1\" = 900 ] || exit 11\nshift\nexec \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&timeout, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = Command::new("/bin/bash")
        .env_clear()
        .env("TMPDIR", home)
        .env("HOME", home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .envs(
            [
                "GH_TOKEN",
                "GITHUB_TOKEN",
                "GITHUB_CODESPACE_TOKEN",
                "SSH_CONNECTION",
            ]
            .map(|key| (key, "invented-not-a-credential")),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args(["-c", &sign_in_script(CloudAgent::Claude)])
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() >= Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("local fake sign-in relay did not finish");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(
        output.stderr.is_empty(),
        "the local script should not log errors"
    );
    let observed = String::from_utf8(output.stdout).unwrap();
    let exact = format!("LOCUST_OPEN {CLAUDE}\nLOCUST_SAID {SAFE_REASON}\nLOCUST_DONE 0\n");
    assert!(
        observed == exact,
        "expected only the fixture page, the classified reason, and a zero status"
    );
    assert_eq!(
        std::fs::read_dir(home).unwrap().count(),
        1,
        "only the fake install remains"
    );
}

// case: goes as base64 on its command line, so none of it is a word a shell there reads
#[test]
fn emits_only_the_base64_of_the_fixed_script() {
    let script = sign_in_script(CloudAgent::Codex);
    let wrapped = script_line(&script);
    let base64 = wrapped
        .strip_prefix("bash -c \"$(printf %s ")
        .unwrap()
        .strip_suffix(" | base64 -d)\"")
        .unwrap();
    let url = base64
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_");
    assert_eq!(
        crate::relay_crypto::from_base64url(&url).unwrap(),
        script.as_bytes()
    );
    assert!(script.contains("timeout 900 ~/.locust/npm/bin/codex login"));
    assert!(!wrapped.contains("codex login"));
}

// case: installs the agent at the version here, and says the home it is under
#[test]
fn installs_an_exact_version_and_only_launches_a_whole_path() {
    let line = agent_install_line(CloudAgent::Claude, "2.1.296").unwrap();
    assert!(line.contains("npm i -g --prefix ~/.locust/npm @anthropic-ai/claude-code@2.1.296"));
    assert!(line.ends_with("echo \"LOCUST_HOME=$HOME\""));
    assert!(agent_install_line(CloudAgent::Codex, "0.162.1; false").is_err());
    let path = "/home/codespace/.locust/npm/bin/claude";
    assert_eq!(cloud_launch_of(CloudAgent::Claude, path).unwrap(), path);
    assert!(cloud_launch_of(CloudAgent::Claude, "~/.locust/npm/bin/claude").is_err());
    assert!(cloud_launch_of(CloudAgent::Claude, "/home/a b/claude").is_err());
}

// case: opens the page here once its answer can come back, and is done when the agent says so
#[test]
fn opens_after_ready_once_and_stops_both_at_done() {
    let mut ports = Ports::new([
        output("Opening browser\nLOCUST_OP"),
        output(&format!("EN {CLAUDE}\r\n")),
        output(&format!("LOCUST_OPEN {CODEX}\nLOCUST_DONE 0\n")),
    ]);
    let mut opened = Vec::new();
    let mut waited = 0;
    host(&never_gh)
        .sign_in(
            NAME,
            CloudAgent::Claude,
            &mut ports,
            &mut |page| {
                opened.push(page.to_owned());
                Ok(())
            },
            &mut || waited += 1,
            &|| false,
        )
        .unwrap();
    assert!(opened == [CLAUDE]);
    assert_eq!(waited, 1);
    assert_eq!(
        ports.calls[0],
        [
            "codespace",
            "ssh",
            "-c",
            NAME,
            "--",
            &script_line(&sign_in_script(CloudAgent::Claude))
        ]
    );
    assert_eq!(
        ports.calls[1],
        [
            "codespace",
            "ssh",
            "-c",
            NAME,
            "--",
            "-N",
            "-L",
            "127.0.0.1:42233:127.0.0.1:42233",
            "-o",
            "ExitOnForwardFailure=yes"
        ]
    );
    assert_eq!(ports.probes, [42233, 42233]);
    assert_eq!(ports.stopped, [1, 2]);
}

// case: opens nothing that is not its sign-in, and says so
#[test]
fn untrusted_page_never_reaches_the_forward_or_the_open_callback() {
    let mut ports = Ports::new([output(
        "LOCUST_OPEN https://invalid.example/login?redirect_uri=http%3A%2F%2Flocalhost%3A42233%2Fcallback\n",
    )]);
    let mut opened = Vec::new();
    assert!(
        err(sign(&mut ports, CloudAgent::Claude, &mut opened))
            .contains("not Claude Code's sign-in, so Locust did not open it")
    );
    assert!(opened.is_empty());
    assert_eq!(ports.calls.len(), 1);
    assert_eq!(ports.stopped, [1]);
}

// case: says which port is taken here, and opens nothing
#[test]
fn occupied_port_names_only_the_port_and_opens_nothing() {
    let mut ports = Ports::new([output(&format!("LOCUST_OPEN {CODEX}\n"))]);
    ports.free = false;
    let mut opened = Vec::new();
    assert!(
        err(sign(&mut ports, CloudAgent::Codex, &mut opened))
            .contains("port 1455 on this computer, and something here is using it — perhaps Codex signing in here.")
    );
    assert!(opened.is_empty());
    assert_eq!(ports.calls.len(), 1);
    assert_eq!(ports.stopped, [1]);
}

// case: opens nothing when the way back cannot be reached
#[test]
fn unreachable_tunnel_never_opens_and_both_processes_stop() {
    let mut ports = Ports::new([output(&format!("LOCUST_OPEN {CLAUDE}\n"))]);
    ports.through = false;
    let mut opened = Vec::new();
    assert!(
        err(sign(&mut ports, CloudAgent::Claude, &mut opened))
            .contains("could not reach Claude Code's sign-in on your cloud computer")
    );
    assert!(opened.is_empty());
    assert_eq!(ports.stopped, [1, 2]);
}

// case: says the agent's own reason when it ends without signing in -- never a page's address
#[test]
fn says_only_the_classified_reason_and_never_echoes_agent_output() {
    let mut ports = Ports::new([output(&format!(
        "LOCUST_SAID If the browser didn't open, visit: {CLAUDE}\nLOCUST_SAID Paste code here if prompted >\nLOCUST_SAID {SAFE_REASON}\nLOCUST_SAID \nLOCUST_DONE 1\n"
    ))]);
    assert_eq!(
        err(sign(&mut ports, CloudAgent::Claude, &mut Vec::new())),
        format!("Claude Code was not signed in: {SAFE_REASON}")
    );
    let mut ports = Ports::new([output(
        "LOCUST_SAID invented-provider-secret-not-for-output\nLOCUST_DONE 1\n",
    )]);
    assert_eq!(
        err(sign(&mut ports, CloudAgent::Claude, &mut Vec::new())),
        "Claude Code was not signed in: it did not say why."
    );
}

// case: ends when it is stopped, and when the connection ends first
#[test]
fn cancellation_or_disconnect_stops_the_protocol_once() {
    let mut ports = Ports::new([
        output(&format!("LOCUST_OPEN {CODEX}\n")),
        SignInEvent::Cancelled,
    ]);
    assert_eq!(
        err(sign(&mut ports, CloudAgent::Codex, &mut Vec::new())),
        "Signing Codex in was stopped."
    );
    assert_eq!(ports.stopped, [1, 2]);
    let mut ports = Ports::new([SignInEvent::Exited {
        process: 1,
        permission_denied: false,
    }]);
    assert!(
        err(sign(&mut ports, CloudAgent::Codex, &mut Vec::new()))
            .contains("Codex's sign-in on your cloud computer ended before it was done")
    );
    assert_eq!(ports.stopped, [1]);
    let mut ports = Ports::new([
        output(&format!("LOCUST_OPEN {CODEX}\n")),
        SignInEvent::Exited {
            process: 2,
            permission_denied: false,
        },
    ]);
    assert!(
        err(sign(&mut ports, CloudAgent::Codex, &mut Vec::new()))
            .contains("The connection for Codex's sign-in closed")
    );
    assert_eq!(ports.stopped, [1, 2]);
}

// case: reads whether an agent is signed in from its own words, and a failed connection as no answer at all
#[test]
fn provider_reads_agent_status_without_misreading_a_connection_failure() {
    let next = Mutex::new(VecDeque::from([
        answer(0, "{\n\"loggedIn\": true\n}\nLOCUST_STATUS=0\n", ""),
        answer(0, "{\n\"loggedIn\": false\n}\nLOCUST_STATUS=0\n", ""),
        answer(0, "Not logged in\nLOCUST_STATUS=1\n", ""),
        answer(0, "Logged in using ChatGPT\nLOCUST_STATUS=0\n", ""),
        answer(1, "", "shell closed: exit status 1"),
    ]));
    let gh = |req: GhRequest<'_>| {
        assert!(req.args.last().unwrap().contains(AGENT_GUARD));
        next.lock().unwrap().pop_front().unwrap()
    };
    let computer = host(&gh);
    assert!(computer.agent_signed_in(NAME, CloudAgent::Claude).unwrap());
    assert!(!computer.agent_signed_in(NAME, CloudAgent::Claude).unwrap());
    assert!(!computer.agent_signed_in(NAME, CloudAgent::Codex).unwrap());
    assert!(computer.agent_signed_in(NAME, CloudAgent::Codex).unwrap());
    assert!(
        computer
            .agent_signed_in(NAME, CloudAgent::Codex)
            .unwrap_err()
            .contains("did not say whether Codex is signed in")
    );
}

// case: finds the agent by its whole path there, at the version that answers
#[test]
fn uses_the_authenticated_workstation_home_and_exact_version() {
    let gh = |req: GhRequest<'_>| {
        assert!(req.args.last().unwrap().contains(AGENT_GUARD));
        answer(
            0,
            "2.1.296 (Claude Code)\nLOCUST_HOME=/home/codespace\n",
            "",
        )
    };
    let computer = host(&gh);
    let agent = computer
        .ensure_agent(NAME, CloudAgent::Claude, "2.1.296")
        .unwrap();
    assert_eq!(agent.version, "2.1.296");
    assert_eq!(agent.bin, "/home/codespace/.locust/npm/bin/claude");
    assert!(
        computer
            .ensure_agent(NAME, CloudAgent::Claude, "2.1.290")
            .unwrap_err()
            .contains("Claude Code could not be installed")
    );
}

#[test]
fn sign_in_refuses_a_machine_without_a_receipt_before_process_start() {
    let mut ports = Ports::new([output("LOCUST_DONE 0\n")]);
    let computer = CloudComputerHost::new(&never_gh, &never_git, []);
    let out = computer.sign_in(
        NAME,
        CloudAgent::Codex,
        &mut ports,
        &mut |_| panic!("no page"),
        &mut || {},
        &|| false,
    );
    assert!(err(out).contains("not a cloud computer Locust made"));
    assert!(ports.calls.is_empty());
}

#[test]
fn cancellation_while_forwarding_cannot_reach_the_browser() {
    let mut ports = Ports::new([output(&format!("LOCUST_OPEN {CLAUDE}\n"))]);
    let calls = Cell::new(0);
    let out = host(&never_gh).sign_in(
        NAME,
        CloudAgent::Claude,
        &mut ports,
        &mut |_| panic!("cancelled before the callback"),
        &mut || {},
        &|| {
            calls.set(calls.get() + 1);
            calls.get() == 4
        },
    );
    assert_eq!(err(out), "Signing Claude Code in was stopped.");
    assert_eq!(ports.stopped, [1, 2]);
}

#[test]
fn oversized_protocol_line_does_not_open_or_echo() {
    let mut ports = Ports::new([SignInEvent::Output {
        process: 1,
        bytes: vec![b'a'; MAX_LINE + 1],
    }]);
    assert!(err(sign(&mut ports, CloudAgent::Codex, &mut Vec::new())).contains("did not open it"));
    assert_eq!(ports.stopped, [1]);
}

#[test]
fn sign_out_is_guarded_and_does_not_confuse_an_unreachable_agent_for_success() {
    let gh = |req: GhRequest<'_>| {
        assert!(req.args.last().unwrap().starts_with(AGENT_GUARD));
        assert!(req.args.last().unwrap().contains("auth logout"));
        answer(0, "LOCUST_STATUS=0\n", "")
    };
    host(&gh).sign_out(NAME, CloudAgent::Claude).unwrap();
    // Keep this a credential-bearing refusal, not safe prose to display.
    // Electron cloud-computer.ts:568–571,654–659,722 uses the last reason.
    let gh = |_: GhRequest<'_>| answer(1, "", "password: invented-fixture-value");
    assert_eq!(
        err(host(&gh).sign_out(NAME, CloudAgent::Codex)),
        "Codex could not be signed out on your cloud computer: It did not say why."
    );
}

#[test]
fn sign_in_reference_bytes_and_explicit_native_differences() {
    let referee: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/electron-sign-in-3f8b2e0b2.json")).unwrap();
    assert_eq!(
        script_line("printf fixed"),
        referee["scriptLine"].as_str().unwrap()
    );
    assert_eq!(referee["machine"], NAME);
    for (agent, port) in [(CloudAgent::Claude, 42233), (CloudAgent::Codex, 1455)] {
        let key = agent.as_str();
        let page = referee["pages"][key].as_str().unwrap();
        let captured_relay: Vec<String> =
            serde_json::from_value(referee["commands"][key]["relay"].clone()).unwrap();
        let captured_forward: Vec<String> =
            serde_json::from_value(referee["commands"][key]["forward"].clone()).unwrap();
        let electron_script = referee["commands"][key]["script"].as_str().unwrap();
        assert_eq!(script_line(electron_script), captured_relay[5]);
        assert!(sign_in_page(agent, page).is_some_and(|validated| validated.port == port));
        let mut ports = Ports::new([output(&format!("LOCUST_OPEN {page}\nLOCUST_DONE 0\n"))]);
        assert!(sign(&mut ports, agent, &mut Vec::new()).is_ok());
        assert_eq!(&ports.calls[0][..5], &captured_relay[..5]);
        assert_eq!(&ports.calls[1][..7], &captured_forward[..7]);
        assert_eq!(
            ports.calls[1][7],
            format!("127.0.0.1:{}", captured_forward[7])
        );
        assert_eq!(&ports.calls[1][8..], ["-o", "ExitOnForwardFailure=yes"]);
        let native_script = sign_in_script(agent);
        assert_eq!(ports.calls[0][5], script_line(&native_script));
        assert!(native_script.contains(AGENT_GUARD));
        assert!(!native_script.contains("tail -n 5 \"$O/said\""));
        assert!(!native_script.contains(r#""$HOME/.locust/open""#));
        // These common fixed control lines compare byte for byte; all script differences are explicit.
        for common in [
            r#"O=$(mktemp -d)"#,
            r#"while kill -0 "$pid" 2>/dev/null; do relay; sleep 0.2; done"#,
            r#"echo "LOCUST_DONE $code""#,
        ] {
            assert!(electron_script.contains(common) && native_script.contains(common));
        }
    }
}

// cloud-computer.ts:633,740: 10 minute browser wait; remote command stays on its own timeout.
#[test]
fn the_sign_in_wait_is_ten_minutes_and_says_so() {
    let mut ports = Ports::new([SignInEvent::TimedOut]);
    let started = Instant::now();
    assert_eq!(
        err(sign(&mut ports, CloudAgent::Claude, &mut Vec::new())),
        "Claude Code was not signed in: the page in your browser was not finished within 10 minutes. Try again when you are ready."
    );
    let elapsed = started.elapsed();
    assert!(ports.waits[0] <= Duration::from_secs(600));
    assert!(
        ports.waits[0].saturating_add(elapsed) >= Duration::from_secs(600),
        "expected next_event wait near 10 minutes, got {:?} after {:?} elapsed",
        ports.waits[0],
        elapsed
    );
    assert_eq!(WAIT, Duration::from_secs(600));
    assert_eq!(ports.stopped, [1]);
    assert!(sign_in_script(CloudAgent::Claude).contains("timeout 900"));
}
