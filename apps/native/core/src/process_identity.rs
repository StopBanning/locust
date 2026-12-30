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

/// Unix identity is separate from the historical Windows FILETIME field.
/// Linux's ticks are relative to its boot, so both values are necessary; together they are longer than a conversation's
/// name may be (64, teammate-store.ts:381), so the name holds a mark of the two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UnixBirth {
    Linux { mark: u64 },
    Mac { seconds: u64, micros: u64 },
}
impl UnixBirth {
    pub(crate) fn suffix(&self) -> String {
        match self {
            Self::Linux { mark } => format!("l{mark:016x}"),
            Self::Mac { seconds, micros } => format!("m{seconds}-{micros}"),
        }
    }
    pub(crate) fn parse(s: &str) -> Option<Self> {
        if let Some(s) = s.strip_prefix('l') {
            (s.len()==16 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
                .then(|| u64::from_str_radix(s, 16).ok()).flatten().map(|mark| Self::Linux { mark })
        } else {
            let (secs, micros) = s.strip_prefix('m')?.split_once('-')?;
            let seconds = secs.parse().ok()?;
            let micros = micros.parse::<u64>().ok()?;
            (seconds != 0 && micros < 1_000_000).then_some(Self::Mac { seconds, micros })
        }
    }
    pub(crate) fn different(&self, other: &Self) -> bool {
        std::mem::discriminant(self)==std::mem::discriminant(other) && self != other
    }
}

#[cfg(any(target_os = "linux", test))]
fn linux_birth(boot: &str, ticks: u64) -> UnixBirth {
    use sha2::{Digest, Sha256};
    let digest=Sha256::digest(format!("{boot} {ticks}"));
    UnixBirth::Linux { mark: u64::from_be_bytes(digest[..8].try_into().expect("eight bytes")) }
}

#[cfg(target_os = "linux")]
pub(crate) fn boot_id() -> Option<&'static str> {
    static BOOT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    BOOT.get_or_init(|| {
        boot_uuid(&std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?)
    })
    .as_deref()
}

#[cfg(target_os = "macos")]
pub(crate) fn boot_id() -> Option<&'static str> {
    static BOOT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    BOOT.get_or_init(|| {
        let mut bytes = [0u8; 64];
        let mut len = bytes.len();
        // SAFETY: sysctl writes at most the supplied length into bytes.
        let result = unsafe {
            libc::sysctlbyname(
                c"kern.bootsessionuuid".as_ptr(),
                bytes.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if result != 0 {
            return None;
        }
        let uuid = std::str::from_utf8(bytes.get(..len)?.strip_suffix(&[0])?).ok()?;
        boot_uuid(uuid)
    })
    .as_deref()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn boot_id() -> Option<&'static str> {
    None
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn boot_uuid(value: &str) -> Option<String> {
    let hex = value.trim().replace('-', "");
    (hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

#[cfg(target_os = "linux")]
pub(crate) fn unix_birth(pid:u32) -> Option<UnixBirth> {
    if pid==0 {return None;}
    let boot = boot_id()?;
    let stat=std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The comm field is parenthesized and may itself contain spaces or ')'.
    // Field 22 follows the last ')' by nineteen intervening fields.
    let (head,tail)=stat.rsplit_once(')')?;
    if !head.starts_with(&format!("{pid} (")) {return None;}
    let ticks=tail.split_whitespace().nth(19)?.parse().ok()?;
    Some(linux_birth(boot,ticks))
}

#[cfg(target_os = "macos")]
pub(crate) fn unix_birth(pid:u32) -> Option<UnixBirth> {
    use std::{ffi::c_void,mem::{size_of,zeroed}};
    let raw=i32::try_from(pid).ok().filter(|p| *p>0)?;
    let mut info:libc::proc_bsdinfo=unsafe{zeroed()};
    let written=unsafe{libc::proc_pidinfo(raw,libc::PROC_PIDTBSDINFO,0,&mut info as *mut _ as *mut c_void,size_of::<libc::proc_bsdinfo>() as i32)};
    if written!=size_of::<libc::proc_bsdinfo>() as i32 || info.pbi_pid!=pid || info.pbi_start_tvsec==0 || info.pbi_start_tvusec>=1_000_000 {return None;}
    Some(UnixBirth::Mac{seconds:info.pbi_start_tvsec,micros:info.pbi_start_tvusec})
}

#[cfg(not(any(target_os = "linux",target_os = "macos")))]
pub(crate) fn unix_birth(_pid:u32)->Option<UnixBirth>{None}

/// The current process's creation identity cannot change while it lives.
/// Other PIDs are always read afresh and never share this cached receipt.
pub(crate) fn self_unix_birth()->Option<&'static UnixBirth>{
    static OWN:std::sync::OnceLock<Option<UnixBirth>>=std::sync::OnceLock::new();
    OWN.get_or_init(||unix_birth(std::process::id())).as_ref()
}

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
    if let Some(birth)=self_unix_birth(){return format!("{id}_{}",birth.suffix());}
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

pub(crate) struct MissionOwner {
    pub pid:u32,
    pub nanos:u128,
    pub windows_birth:Option<u64>,
    pub unix_birth:Option<UnixBirth>,
}
impl MissionOwner {
    pub(crate) fn gone(&self, observed:Observation, unix:Option<&UnixBirth>)->bool {
        if let Some(expected)=&self.unix_birth {
            return observed==Observation::Gone || unix.is_some_and(|actual| expected.different(actual));
        }
        mission_gone(observed,self.nanos,self.windows_birth)
    }
    /// Whether that process is gone, looked at now.
    pub(crate) fn gone_now(&self)->bool {
        let unix=self.unix_birth.as_ref().and_then(|_|unix_birth(self.pid));
        self.gone(observe(self.pid),unix.as_ref())
    }
}

pub(crate) fn exact_mission_owner(id:&str)->Option<MissionOwner>{
    let mut parts=id.strip_prefix("mission_native_")?.split('_');
    let pid=parts.next()?.parse::<u32>().ok()?;
    let nanos=parts.next()?.parse::<u128>().ok()?;
    let (windows_birth,unix_birth)=match parts.next(){
        None=>(None,None),
        Some(stamp) if stamp.starts_with('p')=>(Some(stamp.strip_prefix('p')?.parse::<u64>().ok().filter(|n|*n!=0)?),None),
        Some(stamp)=>(None,Some(UnixBirth::parse(stamp)?)),
    };
    if parts.next().is_some(){return None;}
    Some(MissionOwner{pid,nanos,windows_birth,unix_birth})
}

// Compatibility accessor for the old format tests: the third value was
// always Windows FILETIME, not an arbitrary cross-platform timestamp.
#[cfg(test)]
pub(crate) fn mission_owner(id:&str)->Option<(u32,u128,Option<u64>)>{
    let owner=exact_mission_owner(id)?;
    Some((owner.pid,owner.nanos,owner.windows_birth))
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

    /// teammate-store.ts:381: a longer name is refused as a teammate's conversation, so it would have no owner.
    #[test]
    fn a_new_conversations_name_is_short_enough_to_be_given_a_teammate() {
        let longest = |birth: UnixBirth, pid: u32| format!("mission_native_{pid}_{}_{}", u64::MAX / 10, birth.suffix());
        for name in [
            new_mission_id(),
            longest(linux_birth("0123456789abcdef0123456789abcdef", u64::MAX), 4_194_304),
            longest(UnixBirth::Mac { seconds: 9_999_999_999, micros: 999_999 }, 99_999),
        ] {
            assert!(crate::native::safe_id(&serde_json::json!(name)).is_some(), "{name} is {} long", name.len());
            assert!(exact_mission_owner(&name).is_some(), "and still names its writer: {name}");
        }
        for (boot, ticks) in [("0123456789abcdef0123456789abcdef", 7), ("1123456789abcdef0123456789abcdef", 8)] {
            let birth = linux_birth(boot, ticks);
            assert_eq!(UnixBirth::parse(&birth.suffix()), Some(birth.clone()));
            assert!(birth.different(&linux_birth("0123456789abcdef0123456789abcdef", 8)));
        }
    }

    #[cfg(target_os = "linux")]
    fn linux_fixture_birth(pid: u32) -> (String, u64) {
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap().trim().replace('-', "");
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        let ticks = stat.rsplit_once(')').unwrap().1.split_whitespace().nth(19).unwrap().parse().unwrap();
        (boot, ticks)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn job256_f709_minted_id_carries_the_exact_unix_start_and_boot() {
        let (boot, ticks) = linux_fixture_birth(std::process::id());
        let id = new_mission_id();
        assert!(id.ends_with(&format!("_{}", linux_birth(&boot, ticks).suffix())), "native Linux id must have its own exact birth receipt");
        // The old field is specifically the Windows FILETIME; its meaning
        // does not change when the new Unix receipt is present.
        assert_eq!(mission_owner(&id).unwrap().2, None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn job256_f709_held_member_is_not_the_different_boot_or_start_in_a_record() {
        let peer = HeldPeer::new();
        let pid = peer.0.id();
        let (boot, ticks) = linux_fixture_birth(pid);
        let named = |boot: &str, ticks: u64| format!("mission_native_{pid}_1_{}", linux_birth(boot, ticks).suffix());
        let exact = named(&boot, ticks);
        assert!(!crate::native::orphaned(&exact));
        assert!(crate::native::orphaned(&named(&boot, ticks + 1)));
        let different = if boot.starts_with('0') { format!("1{}", &boot[1..]) } else { format!("0{}", &boot[1..]) };
        assert!(crate::native::orphaned(&named(&different, ticks)));
        assert!(!crate::native::orphaned(&format!("mission_native_{pid}_1")), "legacy records keep their older behavior");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn job256_f709_mac_minted_and_held_receipts_have_exact_timeval() {
        use std::{ffi::c_void, mem::{size_of, zeroed}};
        let birth = |pid: u32| {
            let mut info: libc::proc_bsdinfo = unsafe { zeroed() };
            let written = unsafe { libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0,
                &mut info as *mut _ as *mut c_void, size_of::<libc::proc_bsdinfo>() as i32) };
            assert_eq!(written, size_of::<libc::proc_bsdinfo>() as i32);
            (info.pbi_start_tvsec, info.pbi_start_tvusec)
        };
        let (secs, micros) = birth(std::process::id());
        assert!(new_mission_id().ends_with(&format!("_m{secs}-{micros}")));
        let peer = HeldPeer::new();
        let pid = peer.0.id();
        let (secs, micros) = birth(pid);
        assert!(!crate::native::orphaned(&format!("mission_native_{pid}_1_m{secs}-{micros}")));
        assert!(crate::native::orphaned(&format!("mission_native_{pid}_1_m{}-{micros}",secs+1)));
        assert!(!crate::native::orphaned(&format!("mission_native_{pid}_1")));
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
