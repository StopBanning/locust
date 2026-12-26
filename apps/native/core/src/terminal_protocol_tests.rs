use super::*;

#[test]
fn queries_are_answered_at_their_cursor_once_across_reads_and_never_echo_titles() {
    let (mut p, rx, pipe) = test_protocol(TerminalColors { foreground: [0x12,0x34,0x56], background: [0x78,0x9a,0xbc], cursor: [0xde,0xf0,0x01] });
    p.process(b"abc\x1b[");
    assert!(rx.try_recv().is_err());
    p.process(b"6n\x1b[7;8H\x1b[?6n\x1b[5n\x1b[c\x1b[>c");
    for expected in [b"\x1b[1;4R".as_slice(), b"\x1b[?7;8R", b"\x1b[0n", b"\x1b[?1;2c", b"\x1b[>0;276;0c"] {
        assert_eq!(rx.try_recv().unwrap(),expected);
    }
    p.process(b"\x1b]10;?;?;?");
    assert!(rx.try_recv().is_err(),"an unfinished OSC cannot reply");
    // xterm 6 EscapeSequenceParser.ts:119,743–749 dispatches OSC_END
    // on ESC itself, then starts Escape state. A following ST backslash
    // is not a second OSC completion, even across separate reads.
    p.process(b"\x1b");
    for expected in [b"\x1b]10;rgb:1212/3434/5656\x1b\\".as_slice(), b"\x1b]11;rgb:7878/9a9a/bcbc\x1b\\", b"\x1b]12;rgb:dede/f0f0/0101\x1b\\"] {
        assert_eq!(rx.try_recv().unwrap(),expected);
    }
    assert!(rx.try_recv().is_err(),"ESC dispatched each query once");
    p.process(b"\\");
    assert!(rx.try_recv().is_err(),"the split ST backslash does not dispatch another answer");
    // xterm OSC_END aborts rather than dispatches on CAN/SUB. They are
    // not valid query terminators even after a complete-looking '?'.
    p.process(b"\x1b]11;?");
    p.process(b"\x18");
    p.process(b"\x1b]10;?\x1a");
    assert!(rx.try_recv().is_err(),"cancelled OSCs emit no response");
    p.process(b"\x1b]11;?\x07");
    assert_eq!(rx.try_recv().unwrap(),b"\x1b]11;rgb:7878/9a9a/bcbc\x1b\\","a fresh valid query still works");
    assert!(rx.try_recv().is_err());
    p.process(b"\x1b]0;private label?\x07\x1b]2;private title?\x07\x1b[21t\x1b[20t\x1b[?5n\x1b[1c\x1b[>1c\x1b[575n\x1b]52;c;?\x07\x1bPignored\x1b\\");
    assert!(rx.try_recv().is_err(),"no title, clipboard or arbitrary response");
    p.process(b"\x1b[?2004$p\x1b[?2004h\x1b[?2004$p\x1b[?1006h\x1b[?1006$p\x1b[?9000$p");
    for expected in [b"\x1b[?2004;2$y".as_slice(),b"\x1b[?2004;1$y",b"\x1b[?1006;1$y",b"\x1b[?9000;0$y"] {
        assert_eq!(rx.try_recv().unwrap(),expected);
    }
    pipe.close();
    // The empty wake is a writer sentinel, never a PTY payload.
    if let Ok(wake)=rx.try_recv(){assert!(wake.is_empty());}
    p.process(b"\x1b[5n\x1b]11;?\x07");
    assert!(rx.try_recv().is_err(),"a closed terminal cannot enqueue");
}

#[test]
fn query_flood_is_bounded_and_user_input_gets_a_plain_refusal_instead_of_silent_loss() {
    let (mut p, rx, pipe) = test_protocol(TerminalColors::default());
    for _ in 0..10_000 { p.process(b"\x1b[5n"); }
    assert!(pipe.input(b"typed").unwrap_err().contains("not sent"));
    let replies:Vec<_>=rx.try_iter().collect();
    assert_eq!(replies.len(),MAX_PENDING_INPUT);
    assert!(replies.iter().all(|b| b == b"\x1b[0n"));
    pipe.input(b"typed").unwrap();
    assert_eq!(rx.try_recv().unwrap(),b"typed");
}

#[test]
#[cfg(unix)]
fn the_real_pty_receives_the_device_report_without_a_window_poll() {
    let mut t=Terminal::open(&std::env::temp_dir(),Path::new("/bin/sh"),&[
        "-c", "stty raw -echo; printf '\\033[5n'; r=$(dd bs=1 count=4 2>/dev/null); [ \"$r\" = \"$(printf '\\033[0n')\" ] && printf 'answer received'"]).unwrap();
    // Not a UI poll: only the PTY's own reader and writer can supply the reply.
    crate::load_waits::wait_for("the program received its status answer",||{
        crate::invariants::lock(&t.screen).screen().contents().contains("answer received")
    });
    t.poll().unwrap();
}

#[test]
fn mouse_reports_match_xterm_modes_encodings_and_reset_even_when_another_mode_was_current(){
    use super::{MouseAction as A,MouseEncoding as E,MouseEvent,MouseModifiers,MouseProtocol as P};
    let (mut p,rx,_pipe)=test_protocol(TerminalColors::default());
    let event=|action,button|MouseEvent{action,button,cell:[3,4],pixel:[17,31],mods:MouseModifiers{shift:true,alt:false,ctrl:true}};
    assert!(p.mouse_mode().report(event(A::Press,0)).is_none());
    p.process(b"\x1b[?9");
    assert_eq!(p.mouse_mode().protocol,P::Off);
    p.process(b"h");
    let mode=p.mouse_mode();
    assert_eq!(mode.report(event(A::Press,0)).unwrap(),b"\x1b[M #$");
    assert!(mode.report(event(A::Release,0)).is_none());
    assert!(mode.report(event(A::WheelDown,0)).is_none());
    p.process(b"\x1b[?1002;1006h");
    let mode=p.mouse_mode();
    assert_eq!(mode.report(event(A::Press,0)).unwrap(),b"\x1b[<20;3;4M");
    assert_eq!(mode.report(event(A::Drag,0)).unwrap(),b"\x1b[<52;3;4M");
    assert_eq!(mode.report(event(A::Release,0)).unwrap(),b"\x1b[<20;3;4m");
    assert!(mode.report(event(A::Move,3)).is_none());
    assert_eq!(mode.report(event(A::WheelUp,0)).unwrap(),b"\x1b[<84;3;4M");
    p.process(b"\x1b[?1005h\x1b[?1015h");
    assert_eq!(p.mouse_mode().encoding,E::Sgr);
    p.process(b"\x1b[?1003;1016h\x1b[?1016$p");
    assert_eq!(rx.try_recv().unwrap(),b"\x1b[?1016;1$y");
    let mode=p.mouse_mode();
    assert_eq!(mode.report(event(A::Move,3)).unwrap(),b"\x1b[<55;17;31M");
    let mut corner=event(A::Move,3);corner.pixel=[0,0];
    assert_eq!(mode.report(corner).unwrap(),b"\x1b[<55;0;0M","the pixel origin is zero, not one");
    // xterm resets the exclusive category even if this is not its active mode.
    p.process(b"\x1b[?1000l\x1b[?1006l");
    assert_eq!(p.mouse_mode().protocol,P::Off);
    assert_eq!(p.mouse_mode().encoding,E::Default);
    p.process(b"\x1b]0;literal [ ?1003h title\x07\x1bPq[?1003h\x1b\\");
    assert_eq!(p.mouse_mode().protocol,P::Off);
    // A long title and an overlong CSI cannot teach the mode scanner.
    p.process(b"\x1b]2;");
    p.process(&vec![b'x';64*1024]);p.process(b"[?1003h\x07");
    p.process(b"\x1b[?1003;");p.process(&vec![b'9';4096]);p.process(b"h");
    assert_eq!(p.mouse_mode().protocol,P::Off);
    // ESC cancels a malformed unterminated title in the real parser.
    p.process(b"\x1b]2;broken title\x1b[?1002h");
    assert_eq!(p.mouse_mode().protocol,P::Drag);
    p.process(b"\x1bc");
    assert_eq!(p.mouse_mode().protocol,P::Off);
}


#[test]
fn origin_query_follows_the_real_buffer_origin_and_saved_cursor(){
    let (mut p,rx,_pipe)=test_protocol(TerminalColors::default());
    p.process(b"\x1b[?6$p\x1b[?6h\x1b[?6$p\x1b7\x1b[?6l\x1b[?6$p\x1b8\x1b[?6$p");
    for expected in [b"\x1b[?6;2$y".as_slice(),b"\x1b[?6;1$y",b"\x1b[?6;2$y",b"\x1b[?6;1$y"]{
        assert_eq!(rx.try_recv().unwrap(),expected);
    }
    p.process(b"\x1b[?1049h\x1b[?6$p\x1b[?1049l\x1b[?6$p\x1bc\x1b[?6$p");
    for expected in [b"\x1b[?6;2$y".as_slice(),b"\x1b[?6;1$y",b"\x1b[?6;2$y"]{
        assert_eq!(rx.try_recv().unwrap(),expected);
    }
}

#[test]
fn close_drops_queued_writes_without_joining_a_writer_that_is_already_held(){
    use std::sync::mpsc;
    struct HeldWriter{
        began:mpsc::Sender<Vec<u8>>, release:mpsc::Receiver<()>, dropped:mpsc::Sender<()>,
    }
    impl std::io::Write for HeldWriter{
        fn write(&mut self,b:&[u8])->std::io::Result<usize>{
            self.began.send(b.to_vec()).unwrap();
            self.release.recv().unwrap();
            Ok(b.len())
        }
        fn flush(&mut self)->std::io::Result<()>{Ok(())}
    }
    impl Drop for HeldWriter{fn drop(&mut self){let _=self.dropped.send(());}}
    let(began,seen)=mpsc::channel();let(release,held)=mpsc::channel();let(dropped,done)=mpsc::channel();
    let pipe=InputPipe::start(Box::new(HeldWriter{began,release:held,dropped}));
    let ceiling=std::time::Duration::from_secs(30);
    pipe.input(b"in flight").unwrap();
    assert_eq!(seen.recv_timeout(ceiling).unwrap(),b"in flight");
    // No operation waits for the held writer, even close.
    pipe.input(b"queued before close").unwrap();
    pipe.close();
    assert!(pipe.input(b"after close").is_err());
    release.send(()).unwrap();
    done.recv_timeout(ceiling).expect("writer ends without writing the queued bytes");
    assert!(seen.try_recv().is_err());
}

/// A megabyte is the most one paste may be. One byte more is refused in words, and none of it is sent.
#[test]
fn a_paste_past_the_limit_is_refused_whole() {
    use super::terminal_protocol::MAX_USER_INPUT;
    let (pipe, rx) = InputPipe::channel();
    assert_eq!(pipe.input(&vec![b'a'; MAX_USER_INPUT + 1]).unwrap_err(), "That terminal input is too large. It was not sent.");
    assert!(rx.try_recv().is_err(), "nothing of it was sent");
    pipe.input(&vec![b'a'; MAX_USER_INPUT]).unwrap();
    assert_eq!(rx.try_recv().unwrap().len(), MAX_USER_INPUT);
}

#[test]
fn screen_reader_observes_prints_tabs_and_linefeeds_not_escape_payloads() {
    let (mut p, _rx, _pipe) = test_protocol(TerminalColors::default());
    p.process(b"ab\tX\r\n\x1b]0;private-title");
    p.process(b"\x07\x1bPprivate-dcs\x1b\\\x1b[3;2H");
    p.process("界".as_bytes().split_at(1).0);
    p.process("界".as_bytes().split_at(1).1);
    assert_eq!(p.announcement(), "ab      X\n界");
    // Explicit repeated print is new output even when it overwrites the same cell.
    p.process(b"\rZ\rZ");
    assert_eq!(p.announcement(), "ab      X\n界ZZ");
    p.clear_announcement();
    assert_eq!(p.announcement(), "");
}

#[test]
fn screen_reader_caps_fast_output_without_retaining_an_unbounded_line() {
    use super::terminal_protocol::A11Y_TOO_MUCH;
    let (mut p, _rx, _pipe) = test_protocol(TerminalColors::default());
    p.process(&b"line\r\n".repeat(20));
    assert_eq!(p.announcement(), "line\n".repeat(20));
    p.process(b"last\r\nsecret-not-announced\r\n");
    assert_eq!(p.announcement(), format!("{}last\n{A11Y_TOO_MUCH}", "line\n".repeat(20)));
    p.clear_announcement();
    p.process(&vec![b'x'; 100_000]);
    assert_eq!(p.announcement(), format!("{}{A11Y_TOO_MUCH}", "x".repeat(16 * 1024)));
}

#[test]
fn screen_reader_consumes_echo_but_never_reads_input_by_itself() {
    let (mut p, rx, pipe) = test_protocol(TerminalColors::default());
    p.process(b"prompt");
    p.input_with_echo(&pipe, b"abc", "abc").unwrap();
    assert_eq!(rx.try_recv().unwrap(), b"abc");
    assert_eq!(p.announcement(), "");
    p.process(b"a");
    p.clear_announcement(); // a delayed echo survives blur
    p.process(b"bc\r\nreceived");
    assert_eq!(p.announcement(), "\nreceived");
    p.input_with_echo(&pipe, b"unspoken-made-up", "unspoken-made-up").unwrap();
    assert_eq!(p.announcement(), "");
    p.process(b"\r\naccepted");
    assert_eq!(p.announcement(), "\naccepted");
    let (mut p, _rx, pipe) = test_protocol(TerminalColors::default());
    p.input_with_echo(&pipe, &vec![b'x'; 8192], &"x".repeat(8192)).unwrap();
    assert_eq!(p.expected_echo_size(), (4096, 4096));
    p.process(&vec![b'x'; 8192]);
    assert!(p.announcement().is_empty());
    p.clear_announcement();
    p.process(b"new output");
    assert_eq!(p.announcement(), "new output");
}

#[test]
#[cfg(unix)]
fn screen_reader_real_pty_echo_and_noecho_never_announce_hidden_input() {
    let mut t = Terminal::open(&std::env::temp_dir(), Path::new("/bin/sh"), &[
        "-c", "stty echo; printf 'Type now: '; read a; printf 'Received.\\n'; stty -echo; printf 'Password: '; read b; printf 'Accepted.\\n'",
    ]).unwrap();
    crate::load_waits::wait_for("echo prompt", || crate::invariants::lock(&t.screen).announcement().contains("Type now:"));
    t.key_input(b"made-up-typed", "made-up-typed").unwrap();
    t.key_input(b"\r", "").unwrap();
    crate::load_waits::wait_for("hidden prompt", || crate::invariants::lock(&t.screen).announcement().contains("Password:"));
    assert!(!crate::invariants::lock(&t.screen).announcement().contains("made-up-typed"));
    t.key_input(b"xyzXYZ", "xyzXYZ").unwrap();
    t.key_input(b"\r", "").unwrap();
    crate::load_waits::wait_for("hidden answer", || crate::invariants::lock(&t.screen).announcement().contains("Accepted."));
    let p = crate::invariants::lock(&t.screen);
    assert!(!p.announcement().contains("xyzXYZ"));
    assert!(!p.screen().contents().contains("xyzXYZ"));
}

#[test]
#[cfg(unix)]
fn real_fast_pty_printer_is_bounded_before_any_window_look() {
    use super::terminal_protocol::A11Y_TOO_MUCH;
    let t = Terminal::open(&std::env::temp_dir(), Path::new("/bin/sh"), &[
        "-c", "i=0; while [ $i -lt 80 ]; do printf 'line\\n'; i=$((i+1)); done; printf 'end-marker'",
    ]).unwrap();
    crate::load_waits::wait_for("fast printer end", || crate::invariants::lock(&t.screen).screen().contents().contains("end-marker"));
    assert_eq!(crate::invariants::lock(&t.screen).announcement(), format!("{}{A11Y_TOO_MUCH}", "line\n".repeat(21)));
}

#[test]
fn screen_reader_publishes_each_new_chunk_once_even_if_words_repeat() {
    let (mut p, _rx, _pipe) = test_protocol(TerminalColors::default());
    p.process(b"again"); p.publish_announcement();
    let (first, words) = p.pending_announcement();
    assert_eq!(words, "again");
    p.publish_announcement();
    assert_eq!(p.pending_announcement(), (first, "again".to_owned()));
    p.process(b"again"); p.publish_announcement();
    let (second, words) = p.pending_announcement();
    assert_ne!(first, second);
    assert_eq!(words, "again", "only the new characters are published, never the cumulative text");
    p.clear_announcement();
    assert!(p.pending_announcement().1.is_empty());
}

#[test]
fn refused_terminal_input_never_suppresses_later_output() {
    let (mut p, rx, pipe) = test_protocol(TerminalColors::default());
    for _ in 0..MAX_PENDING_INPUT { pipe.input(b"fill").unwrap(); }
    assert!(p.input_with_echo(&pipe, b"not admitted", "not admitted").is_err());
    assert_eq!(p.expected_echo_size(), (0, 0));
    let _ = rx.try_recv().unwrap();
    p.process(b"not admitted");
    assert_eq!(p.announcement(), "not admitted");
}
