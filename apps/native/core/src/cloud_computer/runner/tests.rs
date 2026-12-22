use super::*;

const SH: &str = "/bin/sh";
fn args(code: &str) -> Vec<String> {
    vec!["-c".into(), code.into()]
}
fn gh(code: &str, input: Option<&[u8]>, timeout: Duration) -> CommandAnswer {
    run_gh(
        Path::new(SH),
        GhRequest {
            args: &args(code),
            input,
            timeout,
        },
    )
}

#[test]
fn gh_passes_the_input_without_a_terminal_or_prompts() {
    let bytes = b"fixture\0\xff";
    let answer = gh(
        r#"test "$GH_PROMPT_DISABLED:$GH_NO_UPDATE_NOTIFIER:$NO_COLOR:$GH_HOST" = "1:1:1:github.com" || exit 9; cat"#,
        Some(bytes),
        Duration::from_secs(3),
    );
    assert_eq!(answer.code, 0);
    assert_eq!(answer.stdout, bytes);
}
#[test]
fn git_keeps_bytes_the_working_folder_and_index_override() {
    // By its own name: on a Mac /tmp is a link, and the shell says where it leads.
    let cwd = std::fs::canonicalize("/tmp").unwrap();
    let here = format!("0:/tmp/fixture-index:{}", cwd.display());
    let answer = run_git(
        Path::new(SH),
        GitRequest {
            args: &args(&format!(
                r#"test "$GIT_TERMINAL_PROMPT:$GIT_INDEX_FILE:$PWD" = "{here}" || exit 9; printf '\377\000'"#
            )),
            folder: &cwd,
            env: &[("GIT_INDEX_FILE", Path::new("/tmp/fixture-index"))],
        },
    );
    assert_eq!(answer.code, 0);
    assert_eq!(answer.stdout, [255, 0]);
}
#[test]
fn overflowing_command_is_not_a_successful_partial_answer() {
    let mut command = Command::new(SH);
    let answer = once(
        command.args(args("printf '1234567890'")),
        &[],
        Duration::from_secs(3),
        8,
    );
    assert_eq!(answer.code, 125);
    assert!(answer.stdout.is_empty());
}
#[test]
fn deadline_reaps_the_command_and_kills_its_descendant() {
    let answer = gh("sleep 30 & echo $!; wait", None, Duration::from_secs(1));
    assert_eq!(answer.code, 124);
    let pid = String::from_utf8(answer.stdout)
        .unwrap()
        .trim()
        .parse::<i32>()
        .unwrap();
    #[cfg(unix)]
    {
        let started = Instant::now();
        loop {
            // A zombie is already dead and can wait for init to adopt/reap it.
            #[cfg(target_os = "linux")]
            let live = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|stat| {
                    stat.rsplit_once(") ")
                        .map(|(_, rest)| !rest.starts_with("Z "))
                })
                .unwrap_or(false);
            #[cfg(not(target_os = "linux"))]
            let live = {
                let said = std::process::Command::new("/bin/ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
                let state = String::from_utf8_lossy(&said.stdout).trim().to_owned();
                !state.is_empty() && !state.starts_with('Z')
            };
            if !live {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "descendant survived timeout"
            );
            thread::sleep(TICK);
        }
    }
}
#[test]
fn sign_in_relays_stdout_but_only_classifies_stderr() {
    let mut io = LocalSignIn::new(SH.into());
    let process = io
        .start(&args(
            "printf 'LOCUST_OK\n'; printf 'HTTP 403 ghp_fixture_do_not_show\n' >&2; exit 1",
        ))
        .unwrap();
    let mut bytes = Vec::new();
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < Duration::from_secs(3));
        match io.next_event(Duration::from_secs(3)) {
            SignInEvent::Output {
                process: id,
                bytes: more,
            } if id == process => bytes.extend(more),
            SignInEvent::Exited {
                process: id,
                permission_denied,
            } => {
                assert_eq!(id, process);
                assert!(permission_denied);
                break;
            }
            _ => (),
        }
    }
    assert_eq!(bytes, b"LOCUST_OK\n");
}

#[test]
fn loopback_requires_an_http_answer_and_two_live_processes() {
    let server = TcpListener::bind(loopback(0)).unwrap();
    let port = server.local_addr().unwrap().port();
    // Another thread can fork with a CLOEXEC listener still open. Before that
    // child execs, its descriptor still keeps the socket listening. A held
    // duplicate reproduces that interval, without depending on scheduling.
    #[cfg(target_os = "linux")]
    let inherited = server.try_clone().unwrap();
    let mut io = LocalSignIn::new(SH.into());
    assert!(
        !io.port_free(0),
        "the sign-in callback must specify its port"
    );
    assert!(!io.port_free(port));
    assert_ne!(free_port().unwrap(), port);
    let relay = io.start(&args("exec sleep 10")).unwrap();
    let forward = io.start(&args("exec sleep 10")).unwrap();
    let listener = thread::spawn(move || {
        let (mut conn, peer) = server.accept().unwrap();
        assert!(peer.ip().is_loopback());
        // Exercise the same release as the probes while keeping an inherited
        // descriptor live. It cannot withdraw this accepted HTTP stream.
        assert_eq!(release_probe(server).unwrap(), port);
        let mut buf = [0; 512];
        conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let n = conn.read(&mut buf).unwrap();
        assert!(buf[..n].starts_with(b"GET / "));
        conn.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    assert!(io.reaches(relay, forward, port, Duration::from_secs(3)));
    listener.join().unwrap();
    io.stop(forward);
    assert!(!io.reaches(relay, forward, port, Duration::from_secs(1)));
    assert!(io.port_free(port));
    #[cfg(target_os = "linux")]
    drop(inherited);
}

#[test]
fn successful_exit_cannot_approve_a_truncated_input() {
    let bytes = vec![0x6b; 1024 * 1024];
    assert_ne!(
        gh("exec 0<&-; exit 0", Some(&bytes), Duration::from_secs(3)).code,
        0
    );
}

#[test]
fn ended_sign_in_leader_cannot_leave_an_inherited_pipe_open() {
    let mut io = LocalSignIn::new(SH.into());
    let id = io.start(&args("sleep 30 & exit 0")).unwrap();
    let started = Instant::now();
    while io.live(id) {
        assert!(started.elapsed() < Duration::from_secs(3));
        thread::sleep(TICK);
    }
    let mut ended = false;
    while started.elapsed() < Duration::from_secs(2) {
        if let SignInEvent::Exited { process, .. } = io.next_event(Duration::from_millis(100)) {
            assert_eq!(process, id);
            ended = true;
            break;
        }
    }
    // A background sleep keeps the parent's stdout and stderr write ends.
    assert!(ended, "the abandoned sign-in pipe never closed");
}

#[test]
fn live_gh_accepts_bounded_protocol_input_streams_output_and_classifies_exit() {
    let mut child = start_gh(
        Path::new(SH),
        &args(r#"cat; printf 'HTTP 403 ghp_fixture_do_not_show\n' >&2; exit 7"#),
        Duration::from_secs(3),
    )
    .unwrap();
    let input = vec![0x80; 16200];
    let mut offset = 0;
    let mut output = Vec::new();
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < Duration::from_secs(4));
        if offset < input.len() {
            match child.write(&input[offset..]) {
                Ok(n) => {
                    assert!(n <= 8192);
                    offset += n;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
                Err(_) => panic!("the protocol input was refused"),
            }
        } else {
            child.close_input();
        }
        match child.poll() {
            GhEvent::Output(bytes) => output.extend(bytes),
            GhEvent::Exited(code) => {
                assert_eq!(code, 7);
                break;
            }
            GhEvent::Pending => thread::sleep(TICK),
        }
    }
    assert_eq!(output, input);
    assert!(child.permission_denied());
}

#[test]
fn live_gh_cancellation_and_expiry_close_the_protocol() {
    let code = args("exec sleep 30");
    let mut cancelled = start_gh(Path::new(SH), &code, Duration::from_secs(3)).unwrap();
    cancelled.stop();
    assert!(matches!(cancelled.poll(), GhEvent::Exited(130)));
    assert!(cancelled.write(b"never sent").is_err());
    let mut expired = start_gh(Path::new(SH), &code, Duration::ZERO).unwrap();
    assert!(matches!(expired.poll(), GhEvent::Exited(124)));
    assert!(expired.write(b"never sent").is_err());
}
