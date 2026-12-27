//! Electron antigravity-ports-from-netstat.test.ts:15–44.
use super::*;

fn table()->String{
    [
        "",
        "Active Connections",
        "",
        "  Proto  Local Address          Foreign Address        State           PID",
        "  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING       1452",
        "  TCP    127.0.0.1:57058        0.0.0.0:0              LISTENING       6256",
        "  TCP    127.0.0.1:57059        0.0.0.0:0              ABHÖREN         6256",
        "  TCP    127.0.0.1:57059        127.0.0.1:61234        ESTABLISHED     6256",
        "  TCP    [::]:57060             [::]:0                 LISTENING       6256",
        "  TCP    127.0.0.1:57061        0.0.0.0:0              LISTENING       62560",
        "",
    ].join("\r\n")
}
#[test]
fn job249_netstat_reads_all_ports_in_any_language(){
    assert_eq!(listening_ports_in(&table(),6256),[57058,57059,57060]);
}
#[test]
fn job249_netstat_rejects_remote_connections_and_other_pids(){
    assert_eq!(listening_ports_in(&table(),62560),[57061]);
    assert!(listening_ports_in(&table(),9999).is_empty());
    // The Electron established row above duplicates a listening port:
    // independently prove an established-only port does not get through.
    let mixed=format!("{}\r\nTCP 127.0.0.1:57085 127.0.0.1:61234 ESTABLISHED 6256",&table());
    assert_eq!(listening_ports_in(&mixed,6256),[57058,57059,57060]);
}
#[test]
fn job249_netstat_empty_reads_nothing(){
    assert!(listening_ports_in("",6256).is_empty());
}
#[test]
fn job249_netstat_dedupes_and_never_wraps_a_malformed_endpoint(){
    let mixed=format!("{}\nTCP 127.0.0.1:57058 0.0.0.0:0 WHATEVER 6256\nUDP 127.0.0.1:24 0.0.0.0:0 WHATEVER 6256\ntcp [::]:45 [::]:0 LOCALIZED 6256\nTCP local:65536 0.0.0.0:0 LISTENING 6256\nTCP local:0 0.0.0.0:0 LISTENING 6256\nTCP local:x 0.0.0.0:0 LISTENING 6256",&table());
    assert_eq!(listening_ports_in(&mixed,6256),[57058,57059,57060,45]);
}

// Exercise the real bounded output road against local stand-ins only, never
// netstat itself. The parser cases above are portable, these use /bin/sh.
#[cfg(unix)]
#[test]
fn job249_netstat_bounded_reader_refuses_truncated_failed_and_lost_output(){
    use std::process::Command;
    let mut ok=Command::new("/bin/sh");ok.args(["-c","printf 'TCP 127.0.0.1:42 0.0.0.0:0 LISTENING 17'"]);
    assert_eq!(listening_ports_in(&netstat_output(&mut ok,Duration::from_secs(5)).unwrap(),17),[42]);
    let mut failed=Command::new("/bin/sh");failed.args(["-c","printf 'TCP 127.0.0.1:42 0.0.0.0:0 LISTENING 17'; exit 1"]);
    assert!(netstat_output(&mut failed,Duration::from_secs(5)).is_none());
    let mut too_much=Command::new("python3");too_much.args(["-c","import sys; sys.stdout.write('x'*(4*1024*1024+1))"]);
    assert!(netstat_output(&mut too_much,Duration::from_secs(5)).is_none());
    let mut lost=Command::new("/bin/sh");lost.args(["-c","exec sleep 120"]);
    assert!(netstat_output(&mut lost,Duration::from_millis(20)).is_none());
}
