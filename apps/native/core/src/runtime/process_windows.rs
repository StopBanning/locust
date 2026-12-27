//! Windows runtime ownership. An unnamed job contains the actual child before
//! its first instruction executes. No process or thread is looked up by PID.
use std::{ffi::c_void,io,mem::{size_of,MaybeUninit},os::windows::{io::{AsRawHandle,FromRawHandle,OwnedHandle},process::{ChildExt,CommandExt}},process::{Child,Command,ExitStatus,Output},sync::{Arc,Mutex,Weak},time::Duration};

type Handle=*mut c_void;
const CREATE_SUSPENDED:u32=0x4;

const KILL_ON_JOB_CLOSE:u32=0x2000;
const EXTENDED_LIMIT_INFORMATION:i32=9;
const BASIC_ACCOUNTING_INFORMATION:i32=1;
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
}
fn ok(value:i32)->io::Result<()>{
    if value==0{Err(io::Error::last_os_error())}else{Ok(())}
}
#[derive(Debug)]
pub(super) struct Job {
    handle:OwnedHandle,
    stopped:Mutex<bool>,
}
impl Job {
    fn new()->io::Result<Self>{
        // Null name and security attributes: no inherited or externally named handle.
        let raw=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
        if raw.is_null(){return Err(io::Error::last_os_error());}
        let job=Self{handle:unsafe{OwnedHandle::from_raw_handle(raw)},stopped:Mutex::new(false)};
        let limit=ExtendedLimit{basic:BasicLimit{flags:KILL_ON_JOB_CLOSE,..Default::default()},..Default::default()};
        ok(unsafe{SetInformationJobObject(job.handle.as_raw_handle(),EXTENDED_LIMIT_INFORMATION,(&limit as *const ExtendedLimit).cast(),size_of::<ExtendedLimit>() as u32)})?;
        Ok(job)
    }
    fn assign(&self,child:&Child)->io::Result<()>{
        ok(unsafe{AssignProcessToJobObject(self.handle.as_raw_handle(),child.as_raw_handle())})
    }
    pub(super) fn terminate(&self)->io::Result<()>{
        let mut stopped=crate::invariants::lock(&self.stopped);
        if *stopped{return Ok(());}
        ok(unsafe{TerminateJobObject(self.handle.as_raw_handle(),1)})?;
        *stopped=true;
        Ok(())
    }
    fn empty(&self)->io::Result<bool>{
        let mut got=MaybeUninit::<Accounting>::uninit();
        ok(unsafe{QueryInformationJobObject(self.handle.as_raw_handle(),BASIC_ACCOUNTING_INFORMATION,got.as_mut_ptr().cast(),size_of::<Accounting>() as u32,std::ptr::null_mut())})?;
        Ok(unsafe{got.assume_init()}.active_processes==0)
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
impl OwnedChild {
    pub(super) fn new(command:&mut Command)->io::Result<Self>{
        // Hidden probes and app runtime launches never need their own console.
        // The sole shared-spawn caller with explicit flags used CREATE_NO_WINDOW.
        let job=Arc::new(Job::new()?);
        let mut child=command.creation_flags(CREATE_SUSPENDED|super::process::WINDOWS_NO_WINDOW).spawn()?;
        let admitted=super::process::assign_then_resume(||job.assign(&child),||{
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
        if root.is_some()&&!self.job.empty()?{return Ok(None);}
        Ok(root)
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
