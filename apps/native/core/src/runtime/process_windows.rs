//! Windows runtime ownership. An unnamed job contains the actual child before
//! its first instruction executes. No process or thread is looked up by PID.
use std::{ffi::c_void,io,mem::{size_of,MaybeUninit},os::windows::{io::{AsRawHandle,FromRawHandle,OwnedHandle},process::{ChildExt,CommandExt}},process::{Child,Command,ExitStatus,Output},sync::{Arc,Mutex,Weak},time::Duration};

type Handle=*mut c_void;
const CREATE_SUSPENDED:u32=0x4;

const KILL_ON_JOB_CLOSE:u32=0x2000;
const EXTENDED_LIMIT_INFORMATION:i32=9;
const BASIC_ACCOUNTING_INFORMATION:i32=1;
const BASIC_PROCESS_ID_LIST:i32=3;
const MAX_JOB_MEMBERS:usize=4096;
#[repr(C)]
#[derive(Default)]
struct BasicLimit {
    per_process:i64,per_job:i64,flags:u32,min_working:usize,max_working:usize,
    active:u32,affinity:usize,priority:u32,scheduling:u32,
}
#[repr(C)]
#[derive(Default)]
struct ExtendedLimit {
    basic:BasicLimit,io:[u64;6],process_memory:usize,job_memory:usize,peak_process:usize,peak_job:usize,
}
#[repr(C)]
struct Accounting {
    total_user:i64,total_kernel:i64,period_user:i64,period_kernel:i64,page_faults:u32,total_processes:u32,
    active_processes:u32,terminated:u32,
}
#[link(name="kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attrs:*const c_void,name:*const u16)->Handle;
    fn SetInformationJobObject(job:Handle,class:i32,value:*const c_void,len:u32)->i32;
    fn AssignProcessToJobObject(job:Handle,process:Handle)->i32;
    fn TerminateJobObject(job:Handle,exit:u32)->i32;
    fn QueryInformationJobObject(job:Handle,class:i32,value:*mut c_void,len:u32,returned:*mut u32)->i32;
    fn ResumeThread(thread:Handle)->u32;
    fn OpenProcess(access:u32,inherit:i32,pid:u32)->Handle;
    fn IsProcessInJob(process:Handle,job:Handle,belongs:*mut i32)->i32;
    fn WaitForSingleObject(process:Handle,millis:u32)->u32;
}
fn ok(value:i32)->io::Result<()>{
    if value==0{Err(io::Error::last_os_error())}else{Ok(())}
}
#[derive(Debug,Default)]
struct StopState {
    sent:bool,
    // None after a sent stop means the exact process-handle sample failed,
    // not that the job had no members.
    members: Option<Vec<OwnedHandle>>,
}
#[derive(Debug)]
pub(super) struct Job {
    handle:OwnedHandle,
    stopped:Mutex<StopState>,
    #[cfg(test)]
    calls:std::sync::atomic::AtomicUsize,
}
impl Job {
    fn new()->io::Result<Self>{
        // Null name and security attributes: no inherited or externally named handle.
        let raw=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
        if raw.is_null(){return Err(io::Error::last_os_error());}
        let job=Self{handle:unsafe{OwnedHandle::from_raw_handle(raw)},stopped:Mutex::new(StopState::default()),
            #[cfg(test)]
            calls:std::sync::atomic::AtomicUsize::new(0)};
        let limit=ExtendedLimit{basic:BasicLimit{flags:KILL_ON_JOB_CLOSE,..Default::default()},..Default::default()};
        ok(unsafe{SetInformationJobObject(job.handle.as_raw_handle(),EXTENDED_LIMIT_INFORMATION,(&limit as *const ExtendedLimit).cast(),size_of::<ExtendedLimit>() as u32)})?;
        Ok(job)
    }
    fn assign(&self,child:&Child)->io::Result<()>{
        ok(unsafe{AssignProcessToJobObject(self.handle.as_raw_handle(),child.as_raw_handle())})
    }
    pub(super) fn terminate(&self)->io::Result<()>{
        let mut stopped=crate::invariants::lock(&self.stopped);
        if stopped.sent{return Ok(());}
        #[cfg(test)]
        fail_start("terminate")?;
        // The process ID list belongs to this exact job, not a process
        // table or name search. Acquire only observation handles, and
        // verify every one still belongs to the job before retaining it.
        // The sample is not a signal target. Terminate the actual job even
        // if a process disappears or an observation is refused.
        let members=self.members().ok();
        #[cfg(test)]
        self.calls.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
        ok(unsafe{TerminateJobObject(self.handle.as_raw_handle(),1)})?;
        stopped.sent=true;
        stopped.members=members;
        Ok(())
    }
    fn members(&self)->io::Result<Vec<OwnedHandle>> {
        #[cfg(test)]
        fail_start("member-list")?;
        // JOBOBJECT_BASIC_PROCESS_ID_LIST: two DWORDs, then a naturally
        // aligned ULONG_PTR array. Initialized storage also permits reading
        // the returned count when Windows asks for more space.
        const HEADER_WORDS:usize=8/size_of::<usize>();
        let mut capacity=16;
        let ids=loop {
            let mut buffer=vec![0usize;HEADER_WORDS+capacity];
            let read=unsafe{QueryInformationJobObject(
                self.handle.as_raw_handle(),BASIC_PROCESS_ID_LIST,buffer.as_mut_ptr().cast(),
                (buffer.len()*size_of::<usize>()) as u32,std::ptr::null_mut()
            )};
            if read==0 {
                let error=io::Error::last_os_error();
                if error.raw_os_error()!=Some(234){return Err(error);} // ERROR_MORE_DATA
            } else {
                let count=buffer.as_ptr().cast::<u32>();
                let assigned=unsafe{*count} as usize;
                let listed=unsafe{*count.add(1)} as usize;
                if listed>capacity||listed>assigned{return Err(io::Error::other("Invalid owned job member list"));}
                if listed==assigned{break buffer[HEADER_WORDS..HEADER_WORDS+listed].to_vec();}
            }
            if capacity==MAX_JOB_MEMBERS{return Err(io::Error::other("The owned job has too many members to observe"));}
            capacity=(capacity*2).min(MAX_JOB_MEMBERS);
        };
        let mut members=Vec::with_capacity(ids.len());
        for id in ids {
            let pid=u32::try_from(id).map_err(|_|io::Error::other("Invalid owned job member id"))?;
            members.push(self.member(pid)?);
        }
        Ok(members)
    }
    fn member(&self,pid:u32)->io::Result<OwnedHandle> {
        // SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION: never
        // PROCESS_TERMINATE, and never use a numeric PID to send Stop.
        let raw=unsafe{OpenProcess(0x0010_1000,0,pid)};
        if raw.is_null(){return Err(io::Error::last_os_error());}
        let process=unsafe{OwnedHandle::from_raw_handle(raw)};
        let mut belongs=0;
        ok(unsafe{IsProcessInJob(process.as_raw_handle(),self.handle.as_raw_handle(),&mut belongs)})?;
        if belongs==0{return Err(io::Error::other("An observed process was no longer in the owned job"));}
        Ok(process)
    }
    fn empty(&self)->io::Result<bool>{
        let stopped=crate::invariants::lock(&self.stopped);
        let mut got=MaybeUninit::<Accounting>::uninit();
        ok(unsafe{QueryInformationJobObject(self.handle.as_raw_handle(),BASIC_ACCOUNTING_INFORMATION,got.as_mut_ptr().cast(),size_of::<Accounting>() as u32,std::ptr::null_mut())})?;
        // Members created after the sample are covered by the actual job
        // termination and its active-process count, not by the sampled
        // handles. Do not confirm from the sample alone.
        let active=unsafe{got.assume_init()}.active_processes;
        #[cfg(test)]
        let active=if START_FAIL.with(|v|v.get()==Some("accounting-zero")){0}else{active};
        if active!=0{return Ok(false);}
        if stopped.sent {
            let members=stopped.members.as_ref().ok_or_else(||io::Error::other("The stopped job's members could not be observed"))?;
            for process in members {
                match unsafe{WaitForSingleObject(process.as_raw_handle(),0)} {
                    0=>{},
                    258=>return Ok(false),
                    _=>return Err(io::Error::last_os_error()),
                }
            }
        }
        Ok(true)
    }
}

#[derive(Debug)]
pub struct OwnedChild {
    child:Option<Child>,
    job:Arc<Job>,
}
impl std::ops::Deref for OwnedChild{
    type Target=Child;
    fn deref(&self)->&Child{self.child.as_ref().expect("owned child retained")}
}
impl std::ops::DerefMut for OwnedChild{
    fn deref_mut(&mut self)->&mut Child{self.child.as_mut().expect("owned child retained")}
}
#[cfg(test)]
thread_local!{
    static START_FAIL:std::cell::Cell<Option<&'static str>>=const{std::cell::Cell::new(None)};
}
#[cfg(test)]
fn fail_start(stage:&str)->io::Result<()>{
    if START_FAIL.with(|v|v.get()==Some(stage)){Err(io::Error::other("fixture refused process ownership"))}else{Ok(())}
}
// Electron's Windows SIGINT path is already a hard tree termination.
// To exercise the force-after-grace path on Windows, refuse only the
// foreground attempt; the real watchdog has its own thread and job.
#[cfg(test)]
pub(super) fn refuse_this_threads_termination()->impl Drop {
    struct Restore(Option<&'static str>);
    impl Drop for Restore { fn drop(&mut self){START_FAIL.with(|v|v.set(self.0));} }
    Restore(START_FAIL.with(|v|v.replace(Some("terminate"))))
}
impl OwnedChild {
    pub(super) fn new(command:&mut Command)->io::Result<Self>{
        // Hidden probes and app runtime launches never need their own console.
        // The sole shared-spawn caller with explicit flags used CREATE_NO_WINDOW.
        let job=Arc::new(Job::new()?);
        let mut child=command.creation_flags(CREATE_SUSPENDED|super::process::WINDOWS_NO_WINDOW).spawn()?;
        let admitted=super::process::assign_then_resume(||{
            #[cfg(test)]
            fail_start("assign")?;
            job.assign(&child)
        },||{
            #[cfg(test)]
            fail_start("resume")?;
            #[cfg(test)]
            let pretend=START_FAIL.with(|v|v.get()==Some("resume-result"));
            #[cfg(test)]
            let before=if pretend{0}else{unsafe{ResumeThread(child.main_thread_handle().as_raw_handle())}};
            #[cfg(not(test))]
            let before=unsafe{ResumeThread(child.main_thread_handle().as_raw_handle())};
            if before==1{Ok(())}else if before==u32::MAX{Err(io::Error::last_os_error())}
            else{Err(io::Error::other("The owned runtime thread did not resume once."))}
        });
        if let Err(error)=admitted{
            // Failed assignment never resumes. Failed resume is still owned.
            // Kill only the actual process/job handles, not a numeric PID.
            let _=job.terminate();
            let _=child.kill();
            let confirmed=super::process::confirm_exit(&mut child,Duration::from_secs(1))&&job.empty().unwrap_or(false);
            return Err(super::process::startup_error(error,confirmed));
        }
        Ok(Self{child:Some(child),job})
    }
    pub(super) fn signal(&self)->Weak<Job>{Arc::downgrade(&self.job)}
    pub fn try_wait(&mut self)->io::Result<Option<ExitStatus>>{
        let root=self.child.as_mut().expect("owned child retained").try_wait()?;
        // A shim may exit while the actual agent still owns the pipe.
        super::process::ended_only_when_job_empty(root,||self.job.empty())
    }
    pub fn kill(&mut self)->io::Result<()>{
        let tree=self.job.terminate();
        if tree.is_err(){
            // Fallback is the held root only, not claimed as whole-tree success.
            let _=self.child.as_mut().expect("owned child retained").kill();
        }
        tree
    }
    pub fn wait_with_output(mut self)->io::Result<Output>{
        // Keep the job alive during the complete pipe wait; a timeout caller
        // can signal its weak capability while this worker is blocked.
        self.child.take().expect("owned child retained").wait_with_output()
    }
}
impl Drop for OwnedChild{
    fn drop(&mut self){
        // A weak capability may be in use concurrently, so terminate even
        // before releasing the last job handle. No unbounded wait in Drop.
        let _=self.job.terminate();
        if let Some(child)=self.child.as_mut(){let _=child.try_wait();}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::{io::{BufRead,BufReader,Write},process::Stdio,sync::{mpsc,atomic::{AtomicU64,Ordering}},time::Instant};
    const STAGE:&str="LOCUST_JOB250_OWNED_STAGE";
    const TEST:&str="runtime::process_windows::tests::job250_windows_tree_stop_and_drop_reach_only_the_held_job";
    fn peer(stage:&str)->Command{
        let mut c=Command::new(std::env::current_exe().unwrap());
        c.env(STAGE,stage).args(["--exact",TEST,"--nocapture"]);
        c
    }
    fn lines(pipe:impl std::io::Read+Send+'static)->mpsc::Receiver<String>{
        let(tx,rx)=mpsc::channel();
        std::thread::spawn(move||{
            for line in BufReader::new(pipe).lines(){
                if tx.send(line.unwrap()).is_err(){break;}
            }
        });
        rx
    }
    fn ready(rx:&mpsc::Receiver<String>,word:&str){
        let until=Instant::now()+crate::load_waits::UNDER_LOAD;
        loop{
            let got=rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the held peer must report ready");
            if got.trim_end().ends_with(word){break;}
        }
    }
    fn eof(rx:&mpsc::Receiver<String>){
        let until=Instant::now()+crate::load_waits::UNDER_LOAD;
        loop{
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())){
                Ok(_)=>{},
                Err(mpsc::RecvTimeoutError::Disconnected)=>break,
                Err(mpsc::RecvTimeoutError::Timeout)=>panic!("a job member kept the inherited pipe open"),
            }
        }
    }
    #[test]
    fn job250_windows_tree_stop_and_drop_reach_only_the_held_job(){
        match std::env::var(STAGE).ok().as_deref(){
            Some("root")=>{
                let _child=peer("leaf").spawn().unwrap();
                return; // parent exits before the actual job member
            }
            Some("leaf")|Some("other")=>{
                println!("job250-ready");
                std::io::stdout().flush().unwrap();
                let mut ignored=String::new();
                std::io::stdin().read_line(&mut ignored).unwrap();
                return;
            }
            _=>{}
        }
        let mut other=peer("other").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let other_lines=lines(other.stdout.take().unwrap());
        ready(&other_lines,"job250-ready");
        let mut root=super::super::process::spawn(&mut peer("root"),Stdio::piped(),Stdio::piped()).unwrap();
        let root_lines=lines(root.stdout.take().unwrap());
        ready(&root_lines,"job250-ready");
        let until=Instant::now()+crate::load_waits::UNDER_LOAD;
        while root.child.as_mut().unwrap().try_wait().unwrap().is_none(){
            assert!(Instant::now()<until,"the root shim never exited");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(root.try_wait().unwrap().is_none(),"an exited root does not confirm the job while its child holds the pipe");
        assert!(!super::super::process::await_owned_tree(&mut root,Duration::ZERO).confirmed,"the terminal receipt cannot confirm a job with a held member");
        // Force the exact disagreement we are guarding: a zero active
        // accounting count while a sampled actual leaf handle is still
        // unsignalled. The root shim has really exited and the leaf is
        // really held by its stdin. Substitute only that query answer and
        // stage the just-sent receipt, then use the production await road.
        // Restore the pre-Stop state before sending the real signal below.
        {
            let mut stopped=crate::invariants::lock(&root.job.stopped);
            stopped.members=Some(root.job.members().unwrap());
            stopped.sent=true;
        }
        START_FAIL.with(|v|v.set(Some("accounting-zero")));
        let premature=super::super::process::await_owned_tree(&mut root,Duration::ZERO).confirmed;
        START_FAIL.with(|v|v.set(None));
        *crate::invariants::lock(&root.job.stopped)=StopState::default();
        assert!(!premature,"zero accounting alone is not confirmation while an actual sampled handle is unsignalled");
        // A valid handle on an unrelated sibling is not proof of
        // membership. The production helper must refuse it.
        assert!(root.job.member(other.id()).is_err());
        let old=super::super::process::signal(&root);
        old.force();
        old.force();
        assert_eq!(root.job.calls.load(Ordering::Relaxed),1,"repeated stop sends exactly one real job termination");
        assert!(super::super::process::confirm_owned_exit(&mut root,crate::load_waits::UNDER_LOAD));
        assert!(super::super::process::await_owned_tree(&mut root,Duration::ZERO).confirmed,"the actual job now confirms the receipt");
        {
            let stopped=crate::invariants::lock(&root.job.stopped);
            let members=stopped.members.as_ref().expect("the owned leaf could be observed before Stop");
            assert!(!members.is_empty(),"the held leaf must be represented in the pre-Stop sample");
            assert!(members.iter().all(|p|unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==0),
                "confirmation must mean each sampled process handle is signalled");
        }
        eof(&root_lines);
        assert!(other.try_wait().unwrap().is_none(),"an unrelated sibling was stopped");
        drop(root);

        // A late weak signal from the retired job cannot stop a new child.
        let mut next=super::super::process::spawn(&mut peer("other"),Stdio::piped(),Stdio::piped()).unwrap();
        let next_lines=lines(next.stdout.take().unwrap());
        ready(&next_lines,"job250-ready");
        old.force();
        assert!(next.try_wait().unwrap().is_none());
        assert!(!next.job.empty().unwrap(),"the fresh child must belong to its own job");
        // No explicit stop; Drop owns termination. Keep its stdin open
        // outside the owner, so EOF proves termination, not polite exit.
        let input=next.stdin.take().unwrap();
        drop(next);
        eof(&next_lines);
        drop(input);
        let mut in_other=other.stdin.take().unwrap();
        in_other.write_all(b"
").unwrap();
        drop(in_other);
        assert!(other.wait().unwrap().success());
    }

    #[test]
    fn job252_windows_refused_member_sample_still_stops_but_does_not_confirm(){
        let mut root=super::super::process::spawn(&mut peer("other"),Stdio::piped(),Stdio::piped()).unwrap();
        let root_lines=lines(root.stdout.take().unwrap());
        ready(&root_lines,"job250-ready");
        START_FAIL.with(|v|v.set(Some("member-list")));
        let stop=root.kill();
        START_FAIL.with(|v|v.set(None));
        stop.unwrap(); // actual TerminateJobObject was not withheld
        assert_eq!(unsafe{WaitForSingleObject(root.as_raw_handle(),3000)},0,"the actual child was still stopped");
        assert_eq!(root.job.calls.load(Ordering::Relaxed),1);
        assert!(root.job.empty().is_err(),"a refused sample must not turn into an empty receipt");
        assert!(!super::super::process::await_owned_tree(&mut root,Duration::ZERO).confirmed);
        eof(&root_lines);
    }

    const START_TEST:&str="runtime::process_windows::tests::job250_windows_failed_ownership_never_runs_the_suspended_child";
    #[test]
    fn job250_windows_failed_ownership_never_runs_the_suspended_child(){
        const MARKER:&str="LOCUST_JOB250_START_MARKER";
        if let Some(path)=std::env::var_os(MARKER){
            std::fs::write(path,b"resumed").unwrap();return;
        }
        static NEXT:AtomicU64=AtomicU64::new(0);
        let root=std::env::temp_dir().join(format!("job250-owned-start-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir(&root).unwrap();
        struct Fixture(std::path::PathBuf);
        impl Drop for Fixture{fn drop(&mut self){START_FAIL.with(|v|v.set(None));let _=std::fs::remove_dir_all(&self.0);}}
        let f=Fixture(root);
        for stage in ["assign","resume","resume-result"]{
            let marker=f.0.join(stage);
            let mut command=Command::new(std::env::current_exe().unwrap());
            command.env(MARKER,&marker).args(["--exact",START_TEST,"--nocapture"]);
            START_FAIL.with(|v|v.set(Some(stage)));
            let error=super::super::process::spawn(&mut command,Stdio::null(),Stdio::null()).unwrap_err();
            START_FAIL.with(|v|v.set(None));
            assert!(!super::super::process::startup_exit_unconfirmed(&error),"the suspended child should have a confirmed ending");
            assert!(!marker.exists(),"a refused suspended runtime executed");
        }
    }
    #[test]
    fn job250_windows_owner_exit_closes_the_job_even_without_destructors(){
        const CRASH:&str="LOCUST_JOB250_CRASH_OWNER";
        const CRASH_TEST:&str="runtime::process_windows::tests::job250_windows_owner_exit_closes_the_job_even_without_destructors";
        match std::env::var(CRASH).ok().as_deref(){
            Some("linger")=>{std::thread::sleep(Duration::from_secs(120));return;}
            Some("owner")=>{
                let mut command=Command::new(std::env::current_exe().unwrap());
                command.env(CRASH,"linger").args(["--exact",CRASH_TEST,"--nocapture"]);
                let child=super::super::process::spawn(&mut command,Stdio::null(),Stdio::null()).unwrap();
                println!("job250-owner-handle:{}",child.as_raw_handle() as usize);
                std::io::stdout().flush().unwrap();
                let mut line=String::new();
                std::io::stdin().read_line(&mut line).unwrap();
                // Exit without Rust Drop, as a killed engine would close all handles.
                std::process::exit(0);
            }
            _=>{}
        }
        #[link(name="kernel32")]
        unsafe extern "system"{
            fn GetCurrentProcess()->Handle;
            fn DuplicateHandle(source_process:Handle,source:Handle,dest_process:Handle,out:*mut Handle,
                access:u32,inheritable:i32,options:u32)->i32;
            fn WaitForSingleObject(handle:Handle,millis:u32)->u32;
            fn TerminateProcess(process:Handle,exit:u32)->i32;
        }
        let mut command=Command::new(std::env::current_exe().unwrap());
        command.env(CRASH,"owner").args(["--exact",CRASH_TEST,"--nocapture"]);
        let mut owner=command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let rx=lines(owner.stdout.take().unwrap());
        let until=Instant::now()+crate::load_waits::UNDER_LOAD;
        let child=loop{
            let line=rx.recv_timeout(until.saturating_duration_since(Instant::now())).unwrap();
            if let Some((_,tail))=line.split_once("job250-owner-handle:"){break tail.trim().parse::<usize>().unwrap() as Handle;}
        };
        let mut duplicated=std::ptr::null_mut();
        // Duplicate the actual child handle from the still-live owning process,
        // not a PID read or a handle value interpreted in our process.
        ok(unsafe{DuplicateHandle(owner.as_raw_handle(),child,GetCurrentProcess(),&mut duplicated,0,0,2)}).unwrap();
        let held=unsafe{OwnedHandle::from_raw_handle(duplicated)};
        owner.stdin.take().unwrap().write_all(b"exit
").unwrap();
        assert!(owner.wait().unwrap().success());
        let ended=unsafe{WaitForSingleObject(held.as_raw_handle(),3000)}==0;
        if !ended{
            // Mutation cleanup: terminate only our exact duplicated handle.
            let _=unsafe{TerminateProcess(held.as_raw_handle(),1)};
        }
        assert!(ended,"closing the job must end the child even when user-space destructors did not run");
    }

}
