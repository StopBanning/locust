//! Real native admission, real guarded launcher and ordinary Claude driver;
//! provider commands are intercepted by the service's local ports. The only
//! subprocess that can run the turn is the synthetic SSH script below.
use super::*;
use std::{os::unix::fs::PermissionsExt, sync::atomic::AtomicUsize};

#[test]
fn job215_b_native_cloud_claude_uses_its_remote_stream_and_its_own_confirmed_ending() {
    const CHILD: &str = "LOCUST_TEST_CLOUD_CLAUDE";
    if let Ok(scenario) = std::env::var(CHILD) {
        let f = Fixture::new();
        let store = f.store();
        let source = f.root.join("work").canonicalize().unwrap();
        let _installed = hooks::install(store.clone(),Some((PathBuf::from("/bin/sh"),vec!["-c".into(),"exit 99".into()])));
        let _free_routes = crate::model_lists::hold_free_routes_for_test(false);
        let _open = Policy::with(json!({}));
        let make_job = || {
            let mut job = f.send();
            job.teammate.runtime = Some("claude".into());
            job.model = Some("fixture-model".into());
            job.effort = Some("low".into());
            if scenario!="off" { job.conversation=Some("mission_prior".into()); }
            job
        };
        let origin = Origin { mode:Some(Mode::Ask), window_send_id:Some("fixture-claude-send".into()), ..Default::default() };
        if scenario == "off" {
            assert_eq!(refusal(send_cloud(make_job(),origin)),crate::cloud_service::OFF_REASON);
            f.no_local_launch(&store);
            return;
        }
        let gh = f.root.join("fake-gh");
        let script = format!(r#"#!/usr/bin/env python3
import json,sys,shlex,traceback
from pathlib import Path
root=Path(sys.argv[0]).parent
def failed(kind,error,stack):
    (root/'fixture-error').write_text(''.join(traceback.format_exception(kind,error,stack)))
sys.excepthook=failed
scenario={}
assert sys.argv[1:6]==['codespace','ssh','-c','owned-space','--']
argv=shlex.split(sys.argv[6])
assert argv[:3]==['cd','/workspaces/.locust/t_abcdef','&&']
assert 'GIT_TERMINAL_PROMPT=0' in argv and 'GIT_CONFIG_VALUE_0=' in argv
for k in ['GITHUB_TOKEN','GH_TOKEN','GITHUB_CODESPACE_TOKEN','SSH_CONNECTION','SSH_CLIENT','SSH_TTY']:
    assert argv[argv.index(k)-1]=='-u'
entry=argv.index('/home/fixture/.locust/npm/bin/claude')
args=argv[entry+1:]
for k,v in [('--input-format','stream-json'),('--output-format','stream-json'),('--model','fixture-model'),('--effort','low'),('--permission-mode','default')]:
    assert args[args.index(k)+1]==v
assert '--print' in args and '--strict-mcp-config' in args
for k in ['--settings','--mcp-config','--permission-prompt-tool','--plugin-dir','--allowedTools','--add-dir']:
    assert k not in args
assert ('--resume' in args)==(scenario!='cold')
if '--resume' in args: assert args[args.index('--resume')+1]=='prior-thread'
assert str((root/'work').resolve()) not in sys.argv[6]
# Launch is legal only after the exact ledger was durably recorded.
records=[p for p in (root/'native'/'mission-ledger').glob('*.jsonl') if p.name!='mission_prior.jsonl']
assert len(records)==1
assert 'fixture-claude-send' in records[0].read_text()
with (root/'launched').open('a') as out: out.write('once\n')
# gh's stderr and an unrelated non-protocol stdout line must never land.
print('fixture transport stderr secret',file=sys.stderr,flush=True)
print('fixture transport stdout secret',flush=True)
v=json.loads(sys.stdin.readline())
assert v['type']=='user'
prompt=v['message']['content']
assert 'Do work on the cloud computer' in prompt
# workspace-brief.ts:185 names the own-copy rule, not its absolute path.
assert 'Your missions run in your own copy of this project, so work only inside the folder you were started in.' in prompt
assert str((root/'work').resolve()) not in prompt
assert ('earlier words' in prompt)==(scenario=='cold')
def emit(v): print(json.dumps(v),flush=True)
emit({{'type':'system','subtype':'init','session_id':'cloud-thread','model':'fixture-model','tools':[]}})
emit({{'type':'assistant','session_id':'cloud-thread','message':{{'role':'assistant','content':[{{'type':'text','text':'Claude answered there'}}]}}}})
(root/'ready').write_text('ready')
if scenario in ['run','cold']:
    emit({{'type':'result','session_id':'cloud-thread','subtype':'success','is_error':False,'result':'Claude answered there','usage':{{'input_tokens':7,'output_tokens':3}}}})
elif scenario!='lost':
    # Real remote Stop travels over these guarded pipes. Mere SSH exit
    # and a control-response acknowledgement cannot certify Stop.
    line=sys.stdin.readline()
    if line:
        stop=json.loads(line)
        assert stop['type']=='control_request' and stop['request']=={{'subtype':'interrupt'}}
        (root/'interrupt').write_text('once')
        emit({{'type':'control_response','response':{{'subtype':'success','request_id':stop['request_id'],'response':{{}}}}}})
        if scenario=='stop':
            emit({{'type':'result','session_id':'cloud-thread','subtype':'success','is_error':False,'result':'stopped'}})
"#,serde_json::to_string(&scenario).unwrap());
        fs::write(&gh,script).unwrap();
        fs::set_permissions(&gh,fs::Permissions::from_mode(0o700)).unwrap();
        let (service, settlements) = crate::cloud_service::native_fixture_claude_service(&store,&source,gh,scenario!="sign-in");
        let runtime = if scenario=="cold" {"codex"} else {"claude"};
        let mut prior=LedgerWriter::create_runtime_with(&store,"mission_prior","earlier words","fixture-model",runtime,runtime,&["--print".into()],None,
            &json!({"cwd":source,"workspaceId":crate::workspace_settings::workspace_id_for(&source),"mode":"ask","cloudComputer":true})).unwrap();
        prior.append("run.completed",json!({"runtimeThreadId":"prior-thread"}),Some("prior-thread")).unwrap();
        drop(prior);
        let starts=Arc::new(AtomicUsize::new(0));
        let seen=starts.clone();
        let store_for_begin=store.clone();
        let scenario_for_begin=scenario.clone();
        cloud_native::BEGIN_DRIVER.with(|hook| *hook.borrow_mut()=Some(Box::new(move |input,stop,say,mode,effort,resume| {
            seen.fetch_add(1,Ordering::SeqCst);
            assert_eq!(input.runtime,"claude");
            assert_eq!(input.version.as_deref(),Some("2.1.296"));
            assert_eq!(input.follows.as_deref(),Some("mission_prior"));
            assert!(owns(&input.mission_id));
            assert!(!store_for_begin.write_path(&input.mission_id).unwrap().exists());
            assert_eq!(mode,Mode::Ask);
            assert_eq!(effort.as_deref(),Some("low"));
            assert_eq!(resume.as_deref(),(scenario_for_begin!="cold").then_some("prior-thread"));
            let prepared=crate::cloud_service::test_begin_native_driver(&service,input,stop.clone(),say,mode,effort,resume);
            if scenario_for_begin=="stop-preparing" { stop.store(true,Ordering::Release); }
            prepared
        })));
        if scenario=="bad-mode" {
            let why=refusal(send_cloud(make_job(),Origin { mode:Some(Mode::ApproveEach), ..origin }));
            assert!(why.contains("permission host"));
            assert_eq!(starts.load(Ordering::SeqCst),0);
            assert!(!f.root.join("launched").exists());
            return;
        }
        let answer=crate::engine_process::cloud_send_loopback(make_job(),origin.clone());
        if scenario=="sign-in" || scenario=="stop-preparing" {
            if scenario=="sign-in" { assert!(matches!(answer,Err(CloudDispatchError::CloudSignInNeeded { .. }))); }
            else { assert!(matches!(answer,Err(CloudDispatchError::AdmissionUncertain { .. }))); }
            assert!(!f.root.join("launched").exists());
            assert_eq!(fs::read_dir(store.ledger_dir().unwrap()).unwrap().count(),1);
            assert_eq!(settlements.load(Ordering::SeqCst),0);
            return;
        }
        let started=answer.unwrap();
        assert_eq!(started.conversation_id,"mission_prior");
        let id=started.turn.unwrap();
        let deadline=Instant::now()+Duration::from_secs(30);
        while !f.root.join("ready").is_file() {
            assert!(TURN_THREADS.load(Ordering::SeqCst)>0 && Instant::now()<deadline,"remote Claude did not receive its own prompt: {}",fs::read_to_string(f.root.join("fixture-error")).unwrap_or_default());
            std::thread::yield_now();
        }
        if scenario=="stop" || scenario=="stop-lost" { stop("mission_prior").unwrap(); }
        if scenario=="quit" {
            // The fixture's pipe can get ahead of the ledger's last batch.
            // Quit only after the last known words have actually landed.
            while !fs::read_to_string(store.write_path(&id).unwrap()).unwrap_or_default().contains("Claude answered there") {
                assert!(Instant::now()<deadline,"the reply did not land");
                std::thread::yield_now();
            }
            shutdown_in_background_for(Duration::from_secs(8));
            wait_for_shutdown();
            assert!(shutdown_receipt().is_ok());
        }
        while TURN_THREADS.load(Ordering::SeqCst)>0 {
            assert!(Instant::now()<deadline,"fake native Claude never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        let record=fs::read_to_string(store.write_path(&id).unwrap()).unwrap();
        assert!(record.contains("fixture-claude-send"));
        for secret in ["fixture transport stderr secret","fixture transport stdout secret","codespace ssh","permission-prompt-tool"] {
            assert!(!record.contains(secret),"{secret} reached the ledger");
        }
        assert!(record.contains("Claude answered there"));
        let state=crate::cloud_turns::recorded_state(&store.root().join("cloud-turns.json"),&id);
        if scenario=="quit" {
            assert!(!f.root.join("interrupt").exists());
            for terminal in ["run.completed","run.cancelled","run.failed"] { assert!(!record.contains(terminal)); }
            assert_eq!(state,Some(crate::cloud_turns::CloudTurnState::Working));
            assert_eq!(settlements.load(Ordering::SeqCst),0);
        } else if scenario=="lost" || scenario=="stop-lost" {
            assert!(record.contains("run.failed") && !record.contains("run.cancelled"));
            if scenario=="stop-lost" {
                assert!(f.root.join("interrupt").is_file(),"Stop must reach the remote agent");
                assert!(record.contains("Your cloud computer did not confirm Stop."));
            }
            assert_eq!(state,Some(crate::cloud_turns::CloudTurnState::Working));
            assert_eq!(settlements.load(Ordering::SeqCst),0);
        } else {
            if scenario=="stop" {
                assert_eq!(fs::read_to_string(f.root.join("interrupt")).unwrap(),"once");
                assert!(record.contains("run.cancelled"));
            } else {
                assert!(record.contains("run.completed"));
                assert!(!f.root.join("interrupt").exists());
            }
            assert_eq!(state,Some(crate::cloud_turns::CloudTurnState::There));
            assert_eq!(settlements.load(Ordering::SeqCst),1);
            assert!(matches!(crate::engine_process::cloud_send_loopback(make_job(),origin),Err(CloudDispatchError::AdmissionUncertain{..})));
            assert_eq!(starts.load(Ordering::SeqCst),1);
        }
        assert_eq!(fs::read_to_string(f.root.join("launched")).unwrap(),"once\n");
        assert!(!owns(&id));
        return;
    }
    let (_,module)=module_path!().split_once("::").unwrap();
    let test=format!("{module}::job215_b_native_cloud_claude_uses_its_remote_stream_and_its_own_confirmed_ending");
    for scenario in ["off","bad-mode","sign-in","stop-preparing","run","cold","stop","quit","lost","stop-lost"] {
        let mut child=Command::new(std::env::current_exe().unwrap());
        child.args(["--exact",&test]).env(CHILD,scenario).env_remove("LOCUST_NATIVE_CLOUD");
        if scenario!="off" { child.env("LOCUST_NATIVE_CLOUD","1"); }
        let output=child.output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),"{scenario}: {}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
    }
}
