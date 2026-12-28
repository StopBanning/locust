//! Read-only process identity. Never a capability to signal a PID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    Gone,
    Live { birth: Option<u64> },
    Unknown,
}
impl Observation {
    /// Only observed death or different exact birth proves the owner is gone.
    pub fn gone(self, expected:Option<u64>)->bool {
        match self {
            Self::Gone=>true,
            Self::Live{birth:Some(got)}=>expected.is_some_and(|want|want!=got),
            _=>false,
        }
    }
    pub fn birth(self)->Option<u64>{
        if let Self::Live{birth}=self{birth}else{None}
    }
}
#[cfg(unix)]
pub fn observe(pid:u32)->Observation {
    let Ok(pid)=i32::try_from(pid) else{return Observation::Unknown;};
    if pid<=0{return Observation::Gone;}
    if unsafe{libc::kill(pid,0)}==0{return Observation::Live{birth:None};}
    match std::io::Error::last_os_error().raw_os_error(){
        Some(libc::ESRCH)=>Observation::Gone,
        _=>Observation::Unknown,
    }
}
#[cfg(windows)]
pub fn observe(pid:u32)->Observation {
    use std::{ffi::c_void,os::windows::io::{OwnedHandle,FromRawHandle,AsRawHandle}};
    type Handle=*mut c_void;
    #[repr(C)]#[derive(Default)]
    struct FileTime{low:u32,high:u32}
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access:u32,inherit:i32,pid:u32)->Handle;
        fn WaitForSingleObject(process:Handle,ms:u32)->u32;
        fn GetProcessTimes(process:Handle,created:*mut FileTime,exited:*mut FileTime,kernel:*mut FileTime,user:*mut FileTime)->i32;
    }
    if pid==0{return Observation::Gone;}
    // SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION; no termination rights.
    let raw=unsafe{OpenProcess(0x0010_1000,0,pid)};
    if raw.is_null(){return open_refused(std::io::Error::last_os_error().raw_os_error());}
    let process=unsafe{OwnedHandle::from_raw_handle(raw)};
    let wait=||unsafe{WaitForSingleObject(process.as_raw_handle(),0)};
    match wait(){
        0=>return Observation::Gone,
        258=>{},
        _=>return Observation::Unknown,
    }
    let mut created=FileTime::default();
    let mut exited=FileTime::default();
    let mut kernel=FileTime::default();
    let mut user=FileTime::default();
    let read=unsafe{GetProcessTimes(process.as_raw_handle(),&mut created,&mut exited,&mut kernel,&mut user)};
    // Both questions use the very same handle, not a second PID lookup.
    let birth=(u64::from(created.high)<<32)|u64::from(created.low);
    match wait(){
        0=>Observation::Gone,
        258 if read!=0&&birth!=0=>Observation::Live{birth:Some(birth)},
        _=>Observation::Unknown,
    }
}
#[cfg(any(windows,test))]
fn open_refused(code:Option<i32>)->Observation{
    // ERROR_INVALID_PARAMETER is a missing process id; ACCESS_DENIED is
    // explicitly documented for extant protected process objects.
    if code==Some(87){Observation::Gone}else{Observation::Unknown}
}
#[cfg(not(any(unix,windows)))]
pub fn observe(_pid:u32)->Observation{Observation::Unknown}

/// The Windows creation stamp is a FILETIME (100 ns since 1601).
/// Only used to detect a new process that starts after a known Buddy hook
/// or old-format turn, not to manufacture a stamp for an old record.
pub fn birth_after_ms(birth:u64,observed_ms:u64)->bool{
    const UNIX_EPOCH:u64=116_444_736_000_000_000;
    birth.checked_sub(UNIX_EPOCH).is_some_and(|ticks|ticks/10_000>observed_ms)
}

/// Existing ids remain readable, new Windows owners put their exact
/// creation stamp in the id so a reused pid is not their old run.
pub(crate) fn new_mission_id()->String {
    let pid=std::process::id();
    let stamp=crate::invariants::unique_nanos();
    let id=format!("mission_native_{pid}_{stamp}");
    #[cfg(windows)]
    if let Some(birth)=observe(pid).birth(){return format!("{id}_p{birth}");}
    id
}

/// A legacy native id did not record exact creation time. For realistic
/// epoch nanoseconds, a later process is not the writer of that turn.
/// Tiny synthetic/invalid clock values are not identity evidence. New
/// stamped ids use equality, even after a wall-clock adjustment.
pub(crate) fn mission_gone(observed:Observation,nanos:u128,birth:Option<u64>)->bool{
    if observed.gone(birth){return true;}
    if birth.is_some()||nanos<1_000_000_000_000_000_000{return false;}
    const EPOCH:u64=116_444_736_000_000_000;
    observed.birth().and_then(|ticks|ticks.checked_sub(EPOCH))
        .is_some_and(|ticks|u128::from(ticks)*100>nanos)
}

pub(crate) fn mission_owner(id:&str)->Option<(u32,u128,Option<u64>)>{
    let mut parts=id.strip_prefix("mission_native_")?.split('_');
    let pid=parts.next()?.parse::<u32>().ok()?;
    let nanos=parts.next()?.parse::<u128>().ok()?;
    let birth=match parts.next(){
        None=>None,
        Some(stamp)=>Some(stamp.strip_prefix('p')?.parse::<u64>().ok().filter(|n|*n!=0)?),
    };
    if parts.next().is_some(){return None;}
    Some((pid,nanos,birth))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{io::{BufRead,BufReader,Write},process::{Child,Command,Stdio}};
    #[test]
    fn job251_process_question_preserves_unknown_and_exact_birth(){
        assert!(Observation::Gone.gone(Some(10)));
        assert!(Observation::Live{birth:Some(20)}.gone(Some(10)));
        assert!(!Observation::Live{birth:Some(10)}.gone(Some(10)));
        assert!(!Observation::Live{birth:None}.gone(Some(10)));
        assert!(!Observation::Live{birth:Some(20)}.gone(None));
        assert!(!Observation::Unknown.gone(Some(10)));
        assert_eq!(open_refused(Some(87)),Observation::Gone);
        assert_eq!(open_refused(Some(5)),Observation::Unknown);
        assert_eq!(open_refused(None),Observation::Unknown);
        assert_eq!(mission_owner("mission_native_123_45"),Some((123,45,None)));
        assert_eq!(mission_owner("mission_native_123_45_p67"),Some((123,45,Some(67))));
        assert_eq!(mission_owner("mission_native_123_45_p67_extra"),None);
        assert_eq!(mission_owner("mission_native_cloud_abcd"),None);
        const EPOCH:u64=116_444_736_000_000_000;
        assert!(birth_after_ms(EPOCH+20_000,1));
        assert!(!birth_after_ms(EPOCH+19_999,1));
        assert!(!birth_after_ms(0,1));
        let timestamp=1_800_000_000_000_000_000u128;
        let old_birth=EPOCH+(timestamp/100) as u64;
        let current=Observation::Live{birth:Some(old_birth+1)};
        assert!(mission_gone(current,timestamp,None));
        assert!(!mission_gone(current,1,None));
        assert!(!mission_gone(current,timestamp,Some(old_birth+1)));
        assert!(!mission_gone(Observation::Unknown,timestamp,None));

    }
    #[test]
    fn job251_process_identity_peer(){
        if std::env::var_os("LOCUST_JOB251_IDENTITY_PEER").is_none(){return;}
        println!("job251-ready");
        std::io::stdout().flush().unwrap();
        let _=std::io::stdin().read_line(&mut String::new());
    }
    pub(crate) struct HeldPeer(pub Child,#[allow(dead_code)] BufReader<std::process::ChildStdout>);
    impl HeldPeer {
        pub fn new()->Self{
            let mut child=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","process_identity::tests::job251_process_identity_peer","--nocapture"])
                .env("LOCUST_JOB251_IDENTITY_PEER","1").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let mut output=BufReader::new(child.stdout.take().unwrap());
            let mut line=String::new();
            loop{
                line.clear();
                assert_ne!(output.read_line(&mut line).unwrap(),0,"test peer exited before ready");
                if line.trim_end().ends_with("job251-ready"){break;}
            }
            // Child runs no more output until released, and Drop reaps it.
            Self(child,output)
        }
        pub fn release(&mut self){drop(self.0.stdin.take());let _=self.0.wait().unwrap();}
        pub fn mission(&self)->String{
            let pid=self.0.id();
            let stamp=crate::invariants::unique_nanos();
            let mut id=format!("mission_native_{pid}_{stamp}");
            if let Some(birth)=observe(pid).birth(){id.push_str(&format!("_p{birth}"));}
            id
        }
    }
    impl Drop for HeldPeer{fn drop(&mut self){drop(self.0.stdin.take());let _=self.0.wait();}}
    #[test]
    fn job251_minted_id_keeps_the_real_owner_stamp(){
        let id=new_mission_id();
        let (pid,_,birth)=mission_owner(&id).expect("minted native id");
        assert_eq!(pid,std::process::id());
        #[cfg(windows)]
        {
            assert!(birth.is_some(),"new Windows id must carry its birth");
            assert_eq!(birth,observe(pid).birth());
        }
        #[cfg(not(windows))]
        assert_eq!(birth,None);
    }

    #[test]
    fn job251_held_process_alive_dead_and_different_birth(){
        let mut peer=HeldPeer::new();
        let pid=peer.0.id();
        let actual=observe(pid);
        assert!(matches!(actual,Observation::Live{..}));
        let id=peer.mission();
        assert!(!crate::native::orphaned(&id));
        #[cfg(windows)]
        {
            let birth=actual.birth().expect("actual birth stamp");
            assert!(crate::native::orphaned(&format!("mission_native_{pid}_1_p{}",birth+1)));
            assert!(!actual.gone(Some(birth)));
            let nanos=u128::from(birth-116_444_736_000_000_000)*100;
            assert!(crate::native::orphaned(&format!("mission_native_{pid}_{}",nanos-100)));
            assert!(!crate::native::orphaned(&format!("mission_native_{pid}_{nanos}")));

        }
        peer.release();
        assert!(observe(pid).gone(actual.birth()));
        assert!(crate::native::orphaned(&id));
    }
}
