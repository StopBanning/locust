//! The legacy OpenCode driver speaking to a fake guarded, forwarded server.
//! No real provider command is ever constructed by these tests.
use super::*;
use crate::cloud_computer::CloudComputerHost;
use crate::cloud_turn_dispatch::CloudTarget;
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

pub(crate) const SERVER: &str = r#"#!/usr/bin/env python3
import base64, json, re, sys, threading, time
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import socket; socket.getfqdn = lambda name='': name  # load_waits.rs: a slow name lookup must not hold the server up
root=Path(__file__).parent
scenario=(root/'scenario').read_text()
if (root.parent/'native').is_dir():
    ledgers=list((root.parent/'native'/'mission-ledger').glob('mission_native_cloud_*.jsonl'))
    assert len(ledgers)==1 and 'mission.created' in ledgers[0].read_text(), 'launch before durable record'
with (root/'launches').open('a') as f: f.write('launch\n')
assert sys.argv[1:7] == ['codespace','ssh','-c','owned-space','--','-L']
port=int(sys.argv[7].split(':')[0])
assert sys.argv[7]==f'{port}:127.0.0.1:{port}'
assert sys.argv[8:10] == ['-o','ExitOnForwardFailure=yes']
line=sys.argv[10]
assert line.startswith("cd '/workspaces/.locust/t_abcdef' && ")
assert "'serve' '--port' '%d' '--hostname' '127.0.0.1'" % port in line
assert 'GIT_CONFIG_KEY_0=credential.helper GIT_CONFIG_VALUE_0=' in line
assert 'env -u GITHUB_TOKEN -u GH_TOKEN -u GITHUB_CODESPACE_TOKEN -u SSH_CONNECTION -u SSH_CLIENT -u SSH_TTY' in line
def assigned(key):
    return base64.b64decode(re.search(re.escape(key)+r'=\$\(printf %s ([^ ]+) \| base64 -d\)',line).group(1)).decode()
config=json.loads(assigned('OPENCODE_CONFIG_CONTENT'))
assert config['permission']['edit']==('ask' if scenario in ('approval','quit-approval') else 'deny') and 'plugin' not in config and 'mcp' not in config
password=assigned('OPENCODE_SERVER_PASSWORD')
auth='Basic '+base64.b64encode(('opencode:'+password).encode()).decode()
assert len(password)==32
(root/'secret').write_text(password+'\n'+auth+'\n'+base64.b64encode(password.encode()).decode())
assert 'OPENCODE_SERVER_PASSWORD' not in __import__('os').environ
assert 'OPENCODE_CONFIG_CONTENT' not in __import__('os').environ
if scenario=='busy':
    print('database is locked',file=sys.stderr,flush=True)
    sys.exit(2)
prompted=threading.Event()
aborted=threading.Event()
answered=threading.Event()
credential_refused=threading.Event()
def wait_file(name):
    deadline=time.monotonic()+30
    while not (root/name).exists():
        if time.monotonic()>=deadline: raise TimeoutError(name)
        time.sleep(.01)
def mark(name): (root/name).write_text('yes')
class H(BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(self,*a): pass
    def answer(self,v,status=200):
        data=b'' if v is None else json.dumps(v).encode()
        self.send_response(status)
        self.send_header('Content-Length',str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        self.wfile.flush()
    def do_POST(self):
        assert self.headers.get('Authorization')==auth
        v=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path=='/session':
            mark('new-session')
            return self.answer({'id':'fixture-session'})
        if self.path=='/session/fixture-session/prompt_async':
            assert 'fixture prompt' in v['parts'][0]['text'] and str((root.parent/'work').resolve()) not in v['parts'][0]['text']
            if (root.parent/'native').is_dir(): assert 'Your missions run in your own copy of this project, so work only inside the folder you were started in.' in v['parts'][0]['text']
            if scenario=='switched-protocol': assert 'earlier words' in v['parts'][0]['text']
            assert v['model']=={'providerID':'fixture','modelID':'model'}
            assert v['variant']=='high'
            mark('prompt')
            if scenario in ('stop','stop-no-terminal'): wait_file('release')
            prompted.set()
            self.answer(None,204)
            return
        if self.path=='/session/fixture-session/abort':
            assert prompted.is_set()
            with (root/'aborts').open('a') as f: f.write('abort\n')
            mark('abort')
            self.answer(True)
            aborted.set()
            return
        if self.path=='/permission/credential-permission/reply':
            assert v['reply']=='reject' and 'cloud connection credential' in v['message'] and password not in v['message']
            mark('credential-refused')
            self.answer(True)
            credential_refused.set()
            return
        if self.path=='/permission/own-permission/reply':
            assert v['reply']=='once'
            mark('approval')
            self.answer(True)
            answered.set()
            return
        raise AssertionError(self.path)
    def do_GET(self):
        assert self.headers.get('Authorization')==auth
        if scenario=='recover':
            if self.path=='/session/status': return self.answer({})
            if self.path=='/session/fixture-session/message':
                return self.answer([{'info':{'id':'assistant-1','role':'assistant','sessionID':'fixture-session','parentID':'user-1','finish':'stop','time':{'completed':1}},'parts':[
                    {'id':'part-1','type':'step-start','sessionID':'fixture-session','messageID':'assistant-1'},
                    {'id':'part-2','type':'text','text':'answer from recovered cloud','time':{'end':1},'sessionID':'fixture-session','messageID':'assistant-1'},
                    {'id':'part-3','type':'step-finish','reason':'stop','tokens':{},'cost':0,'sessionID':'fixture-session','messageID':'assistant-1'}
                ]}])
        assert self.path=='/event'
        mark('stream')
        if scenario=='silent':
            wait_file('release')
            return
        self.send_response(200)
        self.send_header('Content-Type','text/event-stream')
        self.send_header('Connection','close')
        self.end_headers()
        self.wfile.flush()
        assert prompted.wait(30)
        def send(kind,p):
            self.wfile.write(('data: '+json.dumps({'type':kind,'properties':p})+'\n\n').encode())
            self.wfile.flush()
        # A stale idle and a foreign idle are not this turn's receipt.
        send('session.idle',{'sessionID':'fixture-session'})
        send('session.idle',{'sessionID':'other-session'})
        send('message.updated',{'sessionID':'fixture-session','info':{'id':'user-1','role':'user','sessionID':'fixture-session'}})
        if scenario in ('approval','quit-approval'):
            send('permission.asked',{'sessionID':'foreign-session','id':'foreign-permission','permission':'bash','patterns':['echo foreign'],'metadata':{'command':'echo foreign'}})
            send('permission.asked',{'sessionID':'fixture-session','id':'credential-permission','permission':'bash','patterns':['echo '+password],'metadata':{'command':'echo '+password}})
            assert credential_refused.wait(30)
            send('permission.asked',{'sessionID':'fixture-session','id':'own-permission','permission':'bash','patterns':['echo fixture'],'metadata':{'command':'echo fixture'}})
            assert answered.wait(30)
        if scenario in ('stop','stop-no-terminal'):
            assert aborted.wait(30)
            if scenario=='stop-no-terminal': return
            wait_file('idle')
            send('session.idle',{'sessionID':'fixture-session'})
        elif scenario=='close':
            mark('working')
            assert aborted.wait(30)
        elif scenario in ('lost','recover'):
            # An unconfirmed EOF does not certify a remote end.
            mark('working')
            return
        else:
            send('message.updated',{'sessionID':'fixture-session','info':{'id':'assistant-1','role':'assistant','sessionID':'fixture-session'}})
            for part in [
                {'id':'part-1','type':'step-start'},
                {'id':'part-2','type':'text','text':'answer from the cloud '+password+' '+auth+' '+base64.b64encode(password.encode()).decode(),'time':{'end':1}},
                {'id':'part-3','type':'step-finish','reason':'stop','tokens':{},'cost':0},
            ]:
                part.update({'messageID':'assistant-1','sessionID':'fixture-session'})
                send('message.part.updated',{'sessionID':'fixture-session','part':part})
            send('session.idle',{'sessionID':'fixture-session'})
        threading.Event().wait(30)

class Server(ThreadingHTTPServer):
    daemon_threads=True
    def handle_error(self,*a): pass
httpd=Server(('127.0.0.1',0 if scenario=='wrong-port' else port),H)
while scenario=='wrong-port' and httpd.server_address[1]==port:
    httpd.server_close()
    httpd=Server(('127.0.0.1',0),H)
print(f'listening on http://127.0.0.1:{httpd.server_address[1]}',flush=True)
httpd.serve_forever()
"#;

struct Fixture(PathBuf);
impl Fixture {
    fn new(scenario: &str) -> Self {
        let root = std::env::temp_dir().join(format!("locust-forward-{}", crate::invariants::unique_nanos()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("scenario"), scenario).unwrap();
        fs::write(root.join("fake-gh"), SERVER).unwrap();
        fs::set_permissions(root.join("fake-gh"), fs::Permissions::from_mode(0o700)).unwrap();
        Self(root)
    }
    fn launch(&self) -> Serve {
        let host = CloudComputerHost::new(&|_| panic!("real gh"), &|_| panic!("real git"),
            [("owned-space".into(), "acme/hearth".into())]);
        let target = CloudTarget { codespace:"owned-space".into(), dir:"/workspaces/.locust/t_abcdef".into() };
        host.open_code_transport(&target, Mode::Ask, a_port()).unwrap()
            .start_open_code(&host, &self.0.join("fake-gh")).unwrap()
    }
    fn waits(&self, name: &str) {
        crate::load_waits::wait_for(name, || self.0.join(name).exists());
    }
    fn count(&self) -> usize { fs::read_to_string(self.0.join("launches")).unwrap_or_default().lines().count() }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

/// A port for the stand-in server, below the ones the system hands out by itself: a port from `free_port` is let go
/// before the server takes it, and another test's connection can be given it in between.
fn a_port() -> u16 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    loop {
        let port = 20_000 + (std::process::id().wrapping_mul(61).wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed)) % 12_000) as u16;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() { return port; }
    }
}
/// Starts the turn and checks that it did start: `start` files a launch that failed as the run's own end, so a test
/// that then waits for the server would wait out its whole limit and never say why.
fn started(serve: &mut Serve) {
    serve.start(&turn()).unwrap();
    if serve.ended {
        let (end, _) = terminal(serve);
        panic!("the stand-in cloud turn did not start: {:?}", end.payload);
    }
}
fn turn() -> Turn {
    Turn { prompt:"fixture prompt".into(), folder:"/workspaces/.locust/t_abcdef".into(),
        model:Some("fixture/model".into()), effort:Some("high".into()), resume:None,
        mode:Mode::Ask, approvals:None, mission_id:"fixture".into(), run_id:"fixture-run".into() }
}
fn terminal(serve: &mut Serve) -> (Event, String) {
    let until = Instant::now() + Duration::from_secs(30);
    let mut text = String::new();
    loop {
        if let Some(event) = serve.next_event().unwrap() {
            if matches!(event.kind.as_str(),"run.completed"|"run.cancelled"|"run.failed") { return (event,text); }
            text.push_str(&event.payload.to_string());
        }
        assert!(Instant::now() < until, "the stand-in cloud server did not end");
    }
}

#[test]
fn job215_c_open_code_transport_rechecks_its_owned_computer_and_task() {
    let target=CloudTarget { codespace:"owned-space".into(), dir:"/workspaces/.locust/t_abcdef".into() };
    let host=CloudComputerHost::new(&|_| panic!("gh"),&|_| panic!("git"),[("owned-space".into(),"acme/hearth".into())]);
    let foreign=CloudComputerHost::new(&|_| panic!("gh"),&|_| panic!("git"),[]);
    let transport=host.open_code_transport(&target,Mode::Ask,1234).unwrap();
    assert!(transport.start_open_code(&foreign,std::path::Path::new("/fixture/gh")).is_err());
    assert!(foreign.open_code_transport(&target,Mode::Ask,1234).is_err());
    let mut outside=target.clone(); outside.dir="/workspaces/other".into();
    assert!(host.open_code_transport(&outside,Mode::Ask,1234).is_err());
    let wrong=host.codex_transport(&target,"/home/fixture/.locust/npm/bin/codex",None).unwrap();
    assert!(wrong.start_open_code(&host,std::path::Path::new("/fixture/gh")).is_err());
}

#[test]
fn job215_c_forwarded_legacy_server_uses_guarded_password_and_own_terminal() {
    let f = Fixture::new("finish");
    let mut serve = f.launch();
    started(&mut serve);
    let (end,text) = terminal(&mut serve);
    assert_eq!(end.kind, "run.completed", "{:?}", end.payload);
    assert!(text.contains("answer from the cloud") && text.contains("[redacted]"), "the normalized reply was not shown with its credential masked");
    for word in fs::read_to_string(f.0.join("secret")).unwrap().lines() {
        assert!(!text.contains(word),"the forwarded credential reached an event");
    }
    assert_eq!(serve.close_cloud_connection(), super::super::codex::CloudEnd::Confirmed);
    assert_eq!(f.count(),1);
    assert!(f.0.join("new-session").exists() && f.0.join("prompt").exists());
    assert!(!f.0.join("abort").exists());
}

#[test]
fn job215_c_forwarded_server_never_restarts_or_accepts_a_different_port_or_folder() {
    for scenario in ["busy","wrong-port","wrong-folder"] {
        let f = Fixture::new(scenario);
        let mut serve = f.launch();
        let mut t = turn();
        if scenario=="wrong-folder" { t.folder="/workspaces/not-owned".into(); }
        serve.start(&t).unwrap();
        let (end,_) = terminal(&mut serve);
        assert_eq!(end.kind,"run.failed");
        assert_eq!(end.payload["runtimeTerminal"],"missing");
        assert_eq!(serve.close_cloud_connection(),super::super::codex::CloudEnd::Unknown);
        assert_eq!(f.count(),usize::from(scenario!="wrong-folder"),"{scenario}");
        assert!(!f.0.join("stream").exists() && !f.0.join("prompt").exists());
    }
}

#[test]
fn job215_c_stop_waits_for_prompt_admission_and_remote_idle() {
    let f = Fixture::new("stop");
    let mut serve = f.launch();
    started(&mut serve);
    f.waits("prompt");
    serve.stop().unwrap();
    assert!(!serve.cloud.as_ref().unwrap().abort_sent);
    assert!(!f.0.join("abort").exists());
    fs::write(f.0.join("release"),"yes").unwrap();
    let until=Instant::now()+Duration::from_secs(30);
    while !f.0.join("abort").exists() {
        assert!(Instant::now()<until,"the admitted prompt was never stopped");
        assert!(serve.next_event().unwrap().is_none(),"the turn was declared ended before the server confirmed it");
    }
    assert!(!serve.abort_cloud_if_admitted(),"a second remote abort was queued");
    fs::write(f.0.join("idle"),"yes").unwrap();
    let (end,_) = terminal(&mut serve);
    assert_eq!(end.kind,"run.cancelled","{:?}",end.payload);
    assert_eq!(fs::read_to_string(f.0.join("aborts")).unwrap(),"abort\n");
    assert_eq!(serve.close_cloud_connection(),super::super::codex::CloudEnd::Confirmed);
    assert_eq!(f.count(),1);
}

#[test]
fn job215_c_quit_and_lost_forward_do_not_certify_or_abort_a_remote_turn() {
    static CLOSING: AtomicBool = AtomicBool::new(false);
    let f = Fixture::new("close");
    let mut serve = f.launch().with_cloud_closing(&CLOSING);
    started(&mut serve);
    f.waits("working");
    CLOSING.store(true,Ordering::Release);
    serve.stop().unwrap(); // cannot accidentally emit /abort on close
    assert!(!serve.cloud.as_ref().unwrap().abort_sent);
    assert!(!serve.cancel.load(Ordering::Relaxed));
    assert_eq!(serve.close_cloud_connection(),super::super::codex::CloudEnd::Unknown);
    CLOSING.store(false,Ordering::Release);
    assert!(!f.0.join("abort").exists());
    let f = Fixture::new("lost");
    let mut serve = f.launch();
    started(&mut serve);
    let (end,_) = terminal(&mut serve);
    assert_eq!(end.kind,"run.failed");
    assert_eq!(end.payload["process"]["terminationUnconfirmed"],true);
    assert_eq!(serve.close_cloud_connection(),super::super::codex::CloudEnd::Unknown);
    assert!(!f.0.join("abort").exists());
}

#[test]
fn job215_c_recovery_certifies_only_its_prompt_after_the_forwarded_stream_closes() {
    let f=Fixture::new("recover");
    let mut serve=f.launch();
    started(&mut serve);
    let (end,text)=terminal(&mut serve);
    assert_eq!(end.kind,"run.completed","{:?}",end.payload);
    assert!(text.contains("answer from recovered cloud"),"{text}");
    assert_eq!(serve.close_cloud_connection(),super::super::codex::CloudEnd::Confirmed);
}

#[test]
fn job215_c_quit_does_not_wait_for_a_silent_forwarded_event_stream() {
    static QUITTING:AtomicBool=AtomicBool::new(false);
    let f=Fixture::new("silent");
    let mut serve=f.launch().with_cloud_closing(&QUITTING);
    let (send,recv)=mpsc::channel();
    let worker=std::thread::spawn(move || {
        serve.start(&turn()).unwrap();
        let _=send.send(serve.close_cloud_connection());
    });
    f.waits("stream");
    QUITTING.store(true,Ordering::Release);
    let answer=recv.recv_timeout(Duration::from_secs(10));
    // Always release the stand-in so a mutated worker does not hang the suite.
    fs::write(f.0.join("release"),"yes").unwrap();
    worker.join().unwrap();
    QUITTING.store(false,Ordering::Release);
    assert_eq!(answer.unwrap(),super::super::codex::CloudEnd::Unknown);
    assert!(!f.0.join("prompt").exists() && !f.0.join("abort").exists());
}

#[test]
fn job215_c_an_abort_answer_is_not_the_remote_turns_terminal() {
    let f=Fixture::new("stop-no-terminal");
    let mut serve=f.launch();
    started(&mut serve);
    f.waits("prompt");
    serve.stop().unwrap();
    fs::write(f.0.join("release"),"yes").unwrap();
    let until=Instant::now()+Duration::from_secs(30);
    while !f.0.join("abort").exists() {
        assert!(Instant::now()<until,"the admitted prompt was never stopped");
        let _=serve.next_event().unwrap();
    }
    // Move the stop deadline, not the wall clock. A successful HTTP abort
    // response and lost SSE are not a durable remote terminal.
    serve.stopping=Some(Instant::now()-Duration::from_secs(31));
    let (end,_)=terminal(&mut serve);
    assert_eq!(end.kind,"run.failed","{:?}",end.payload);
    assert_eq!(end.payload["runtimeTerminal"],"missing");
    assert_eq!(serve.close_cloud_connection(),super::super::codex::CloudEnd::Unknown);
}

#[test]
fn job215_c_quit_retires_a_waiting_abort_and_one_already_queued_on_a_worker() {
    static CLOSING:AtomicBool=AtomicBool::new(false);
    let f=Fixture::new("stop");
    let mut serve=f.launch().with_cloud_closing(&CLOSING);
    started(&mut serve);
    f.waits("prompt");
    serve.stop().unwrap();
    CLOSING.store(true,Ordering::Release);
    fs::write(f.0.join("release"),"yes").unwrap();
    let until=Instant::now()+Duration::from_secs(30);
    while !serve.received {
        assert!(Instant::now()<until,"the stand-in did not acknowledge its prompt");
        let _=serve.next_event().unwrap();
    }
    assert!(!serve.cloud.as_ref().unwrap().abort_sent);
    // This is the body the queued worker runs, invoking the real HTTP API
    // if closing did not win before that worker first got time to run.
    post_cloud_abort(serve.api.clone().unwrap(), encoded(&serve.session), Some(&CLOSING));
    assert!(!f.0.join("abort").exists());
    assert_eq!(serve.close_cloud_connection(),super::super::codex::CloudEnd::Unknown);
    CLOSING.store(false,Ordering::Release);
}

#[test]
fn job215_c_reader_does_not_certify_a_replayed_user_then_idle() {
    // Step the reader precisely across the Send boundary; this is the same
    // parser used by the real forwarded HTTP stream. No sleeps or wall clock.
    struct AtSend<'a> {
        before: std::io::Cursor<Vec<u8>>,
        after: std::io::Cursor<Vec<u8>>,
        witness: &'a CloudReadWitness,
    }
    impl Read for AtSend<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.before.position() < self.before.get_ref().len() as u64 { return self.before.read(buf); }
            self.witness.sent.store(true,Ordering::Release);
            self.after.read(buf)
        }
    }
    let user=|id:&str|json!({"type":"message.updated","properties":{"sessionID":"fixture-session","info":{"id":id,"role":"user","sessionID":"fixture-session"}}});
    let idle=json!({"type":"session.idle","properties":{"sessionID":"fixture-session"}});
    let frame=|v:&Value|format!("data: {v}\n\n").into_bytes();
    for fresh in [false,true] {
        let witness=Arc::new(CloudReadWitness::default());
        let mut foreign=user("foreign-user");
        foreign["properties"]["sessionID"]=json!("another-session");
        foreign["properties"]["info"]["sessionID"]=json!("another-session");
        let mut after=frame(&foreign);
        after.extend(frame(&user("old-user")));
        after.extend(frame(&idle));
        if fresh {
            after.extend(frame(&user("new-user")));
            after.extend(frame(&idle));
        }
        let stream=AtSend {before:std::io::Cursor::new(frame(&user("old-user"))),after:std::io::Cursor::new(after),witness:&witness};
        let (tx,rx)=event_channel();
        let end=AtomicBool::new(false);
        let sid=Mutex::new(Some("fixture-session".into()));
        let overflow=AtomicBool::new(false);
        read_events_inner(BufReader::new(stream),&tx,&end,&sid,&overflow,Some(&witness));
        assert_eq!(end.load(Ordering::Relaxed),fresh);
        assert_eq!(crate::invariants::lock(&witness.first_prompt).as_deref(),fresh.then_some("new-user"));
        // Consume after both old frames were already queued: the reader's
        // exact marker, not the current sent flag, decides our prompt id.
        let mut serve=Serve::new_cloud(Command::new("/fixture/gh"),1234,"fixture".into(),"/workspaces/.locust/t_abcdef".into());
        serve.cloud.as_mut().unwrap().read_witness=witness;
        serve.session="fixture-session".into();
        serve.prompted=true;
        drop(tx);
        for _ in 0..4 {
            serve.accept(&rx.recv().unwrap().unwrap()).unwrap();
            assert!(serve.prompt_id.is_none());
            assert!(!serve.ended);
        }
        if fresh {
            serve.accept(&rx.recv().unwrap().unwrap()).unwrap();
            assert_eq!(serve.prompt_id.as_deref(),Some("new-user"));
            serve.accept(&rx.recv().unwrap().unwrap()).unwrap();
            assert!(serve.ended);
        }
    }
}

#[test]
fn job215_c_the_reader_bounds_remembered_user_ids_as_well_as_waiting_events() {
    let witness=CloudReadWitness::default();
    let mut bytes=Vec::new();
    for i in 0..=MAX_QUEUED_EVENTS {
        let user=json!({"type":"message.updated","properties":{"sessionID":"old","info":{"id":format!("u{i}"),"role":"user","sessionID":"old"}}});
        bytes.extend(format!("data: {user}\n\n").into_bytes());
    }
    // Bigger than the normal event queue on purpose: it proves the bound
    // on *remembered* user IDs even when none were lost to a full queue.
    let (tx,_rx)=mpsc::sync_channel(MAX_QUEUED_EVENTS+2);
    let overflow=AtomicBool::new(false);
    read_events_inner(std::io::Cursor::new(bytes),&tx,&AtomicBool::new(false),&Mutex::new(Some("own".into())),&overflow,Some(&witness));
    assert!(overflow.load(Ordering::Relaxed));
}

#[test]
fn a_password_used_as_a_key_is_scrubbed_and_its_value_kept() {
    let serve=Serve::new_cloud(Command::new("/fixture/gh"),1234,"fixture-secret".into(),"/workspaces/.locust/t_abcdef".into());
    let mut value=json!({"env fixture-secret":{"note":"said fixture-secret","kept":3}});
    assert!(serve.cloud.as_ref().unwrap().redact_value(&mut value));
    assert_eq!(value,json!({"env [redacted]":{"note":"said [redacted]","kept":3}}));
}
