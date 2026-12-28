//! Pure decisions in the Windows checked Store. The Windows handle reader
//! supplies these observations; portable tests do not pretend to be NTFS.
use std::ffi::OsStr;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity { pub(crate) volume:u64, pub(crate) id:[u8;16] }

pub(crate) fn known_id(id:Identity)->bool {id.id!=[0;16]}

pub(crate) fn allowed_kind(disk:bool,attributes:u32,tag:u32,delete_pending:bool,directory:bool,wanted_dir:bool,links:u32)->bool{
    disk && attributes&0x400==0 && tag==0 && !delete_pending &&
        directory==wanted_dir && (wanted_dir||links==1)
}
pub(crate) fn ordinary_volume_root(text:&str)->bool{
    let Some(guid)=text.strip_prefix(r"\\?\Volume{").and_then(|s|s.strip_suffix("}\\"))else{return false;};
    // Exact GUID form, no mounted-folder suffix or device namespace.
    guid.len()==36 && guid.bytes().enumerate().all(|(i,b)|if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()})
}

pub(crate) fn valid_leaf(name:&OsStr)->bool{
    let Some(name)=name.to_str() else{return false;};
    if name.is_empty()||name=="."||name==".."||name.ends_with(['.',' '])||
        name.chars().any(|c|matches!(c,'/'|'\\'|':'|'<'|'>'|'"'|'|'|'?'|'*')||c.is_control()){
        return false;
    }
    let base=name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    !matches!(base.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9"|"COM¹"|"COM²"|"COM³"|"LPT¹"|"LPT²"|"LPT³")
}
pub(crate) type Reservation=(Identity,Vec<String>);

// An absent nested protected root must not protect its entire common
// ancestor. Reserve only the *last* component, once its parent is reached.
pub(crate) fn reserved_parent(reserved:&[Reservation],parent:Identity,leaf:&str,equal:impl Fn(&str,&str)->Option<bool>)->bool{
    reserved.iter().any(|(id,names)|*id==parent&&names.len()==1&&equal(&names[0],leaf).unwrap_or(true))
}

// An existing prefix may be reached by a short name, case alias or other
// spelling. Advance only on the actual opened file identity.
pub(crate) fn reservation_step(names:&[String],expected:Option<Identity>,found:Identity)->Option<Vec<String>>{
    if expected!=Some(found){return None;}
    Some(names[1..].to_vec())
}
pub(crate) fn same_target(before:Option<Identity>,after:Option<Identity>)->bool{before==after}

// A one-component FILE_OPEN under an already held checked directory
// returns STATUS_OBJECT_NAME_NOT_FOUND as Win32 ERROR_FILE_NOT_FOUND.
// A path error, inaccessible object, reparse refusal or other unknown
// is not evidence of an absent ordinary child.
pub(crate) fn known_missing_preview_child(raw:Option<i32>)->bool{raw==Some(2)}


// Only called after the operating system reported a successful rename.
// Any later failure describes an unconfirmed receipt, not a refused move.
pub(crate) fn confirm_publication(inspect:impl FnOnce()->std::io::Result<bool>)->std::io::Result<()>{
    match inspect(){
        Ok(true)=>Ok(()),
        Ok(false)|Err(_)=>Err(std::io::Error::other("The data replacement could not be confirmed. Nothing was retried.")),
    }
}

/// The only intermediate bytes a sequential overwrite from offset zero
/// can leave on process death: its written prefix and the old suffix; or
/// a prefix extending beyond the old end. An arbitrary intervening edit
/// is not evidence that the journal wrote it.
pub(crate) fn possible_interrupted_overwrite(current:&[u8],old:&[u8],wanted:&[u8])->bool{
    if current==wanted{return true;}
    if current.len()>old.len(){
        return wanted.starts_with(current);
    }
    if current.len()!=old.len(){return false;}
    let prefix=current.iter().zip(wanted).take_while(|(a,b)|a==b).count();
    let required=current.iter().zip(old).rposition(|(a,b)|a!=b).map_or(0,|i|i+1);
    required<=prefix
}

// Electron replace-file.ts:13–25. Retry only the final rename of the
// already complete source. A failed authority check is never a retry.
pub(crate) fn retry_publish(
    mut check:impl FnMut()->std::io::Result<()>,
    mut rename:impl FnMut()->std::io::Result<()>,
    mut wait:impl FnMut(std::time::Duration),
)->std::io::Result<()>{
    for attempt in 1..=20{
        check()?;
        match rename(){
            Ok(())=>return Ok(()),
            Err(e) if attempt<20&&matches!(e.raw_os_error(),Some(5|32|33))=>wait(std::time::Duration::from_millis(100)),
            Err(e)=>return Err(e),
        }
    }
    unreachable!("the twentieth attempt returns")
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn job251_interrupted_overwrite_recognizes_only_a_possible_sequential_write(){
        let old=b"0123456789";
        let wanted=b"abcdefghijklm";
        for n in 0..=wanted.len(){
            let mut observed=old.to_vec();
            if observed.len()<n{observed.resize(n,0);}
            observed[..n].copy_from_slice(&wanted[..n]);
            assert!(possible_interrupted_overwrite(&observed,old,wanted),"prefix {n}");
        }
        assert!(possible_interrupted_overwrite(b"abc3456789",old,b"abc"));
        assert!(possible_interrupted_overwrite(b"abc",old,b"abc"));
        for observed in [b"unrelated".as_slice(),b"abcX456789",b"a1c3456789",b"abcdef",b"abcdefghijklmX"]{
            assert!(!possible_interrupted_overwrite(observed,old,wanted));
        }
    }
    #[test]
    fn job252_only_the_exact_missing_name_status_proves_an_absent_child(){
        assert!(known_missing_preview_child(Some(2)));
        for raw in [None,Some(3),Some(5),Some(32),Some(4390),Some(4395),Some(1920),Some(0)]{
            assert!(!known_missing_preview_child(raw),"{raw:?}");
        }
    }

    #[test]
    fn job249_reported_success_with_an_unreadable_receipt_is_never_a_refusal_or_confirmation(){
        use std::io;
        assert!(confirm_publication(||Ok(true)).is_ok());
        let expected="The data replacement could not be confirmed. Nothing was retried.";
        for observed in [Ok(false),Err(io::Error::other("Nothing was changed.")),Err(io::Error::from_raw_os_error(2)),Err(io::Error::from_raw_os_error(32))]{
            assert_eq!(confirm_publication(||observed).unwrap_err().to_string(),expected);
        }
    }
    #[test]
    fn job249_handle_publish_retries_only_known_failures_and_rechecks_before_each_attempt(){
        use std::{cell::Cell,io,time::Duration};
        for code in [5,32,33] {
            let checks=Cell::new(0);let moves=Cell::new(0);let waits=Cell::new(0);
            let err=retry_publish(||{checks.set(checks.get()+1);Ok(())},||{
                assert_eq!(checks.get(),moves.get()+1);
                moves.set(moves.get()+1);Err(io::Error::from_raw_os_error(code))
            },|elapsed|{assert_eq!(elapsed,Duration::from_millis(100));waits.set(waits.get()+1)}).unwrap_err();
            assert_eq!(err.raw_os_error(),Some(code));
            assert_eq!((checks.get(),moves.get(),waits.get()),(20,20,19));
        }
        for code in [2,3,6,87,183]{
            let moves=Cell::new(0);
            let err=retry_publish(||Ok(()),||{moves.set(moves.get()+1);Err(io::Error::from_raw_os_error(code))},|_|panic!("nontransient failure waited")).unwrap_err();
            assert_eq!(err.raw_os_error(),Some(code));assert_eq!(moves.get(),1);
        }
        let checks=Cell::new(0);let moves=Cell::new(0);let waits=Cell::new(0);
        retry_publish(||{checks.set(checks.get()+1);Ok(())},||{
            moves.set(moves.get()+1);if moves.get()<4{Err(io::Error::from_raw_os_error(32))}else{Ok(())}
        },|_|waits.set(waits.get()+1)).unwrap();
        assert_eq!((checks.get(),moves.get(),waits.get()),(4,4,3));
        // Even a retryable Win32 code from the authority read is not a failed
        // rename and may not use the retry lane. No second move follows.
        let checks=Cell::new(0);let moves=Cell::new(0);let waits=Cell::new(0);
        let err=retry_publish(||{checks.set(checks.get()+1);if checks.get()==2{Err(io::Error::from_raw_os_error(32))}else{Ok(())}},
            ||{moves.set(moves.get()+1);Err(io::Error::from_raw_os_error(32))},|_|waits.set(waits.get()+1)).unwrap_err();
        assert_eq!(err.raw_os_error(),Some(32));
        assert_eq!((checks.get(),moves.get(),waits.get()),(2,1,1));
    }
    fn fixture_equal(a:&str,b:&str)->Option<bool>{Some(a.eq_ignore_ascii_case(b))}
    #[test]
    fn job249_windows_name_and_volume_refuse_every_nonordinary_spelling(){
        for name in ["",".","..","a/b","a\\b","stream:x","a\0b","x<y","a.","a ","CON","con.txt","PrN","AUX.bin","NUL","COM¹.txt","COM9","LPT²","LPT9","CONIN$","CONOUT$","a?b","a|b","a\nb"]{
            assert!(!valid_leaf(OsStr::new(name)),"{name:?}");
        }
        for name in ["a","a.b","fixture.json","é-hold","conifer.txt","commit","LPT10","space in name"]{
            assert!(valid_leaf(OsStr::new(name)),"{name:?}");
        }
        let actual=r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\";
        assert!(ordinary_volume_root(actual));
        assert!(!ordinary_volume_root(&format!("{actual}protected")));
        for name in [r"\\.\C:\",r"C:\",r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdeg}\",r"\\?\Volume{0123456789abcdef0123456789abcdef0123}\"]{
            assert!(!ordinary_volume_root(name));
        }
    }
    #[test]
    fn job249_windows_absent_nested_root_does_not_forbid_its_new_parent_or_sibling(){
        let parent=Identity{volume:1,id:[1;16]};
        let common=Identity{volume:1,id:[2;16]};
        let alias_on_other_volume=Identity{volume:2,..common};
        let names=vec!["native".into(),"electron".into()];
        let reserved=vec![(parent,names.clone())];
        assert!(!reserved_parent(&reserved,parent,"native",fixture_equal));
        assert!(!reserved_parent(&reserved,parent,"other",fixture_equal));
        assert_eq!(reservation_step(&names,None,common),None);
        assert_eq!(reservation_step(&names,Some(alias_on_other_volume),common),None);
        let remaining=reservation_step(&names,Some(common),common).unwrap();
        assert_eq!(remaining,vec!["electron".to_string()]);
        let reserved=vec![(common,remaining.clone())];
        assert!(reserved_parent(&reserved,common,"ELECTRON",fixture_equal));
        // The real case-equivalence result is supplied by Windows; do not
        // substitute Rust Unicode folding. An unavailable answer refuses.
        assert!(reserved_parent(&reserved,common,"alias",|_,_|Some(true)));
        assert!(reserved_parent(&reserved,common,"unknown",|_,_|None));
        assert!(!reserved_parent(&reserved,parent,"unknown",|_,_|None));
        assert!(!reserved_parent(&reserved,common,"mission-ledger",fixture_equal));
        assert!(!reserved_parent(&reserved,parent,"electron",fixture_equal));
        assert_eq!(reservation_step(&remaining,Some(common),common),Some(vec![]));
    }
    #[test]
    fn job249_windows_kind_id_and_reservations_never_infer_authority_from_missing_or_alias(){
        let a=Identity{volume:1,id:[7;16]};
        let other_volume=Identity{volume:2,..a};
        let other_id=Identity{volume:1,id:[8;16]};
        assert!(known_id(a));assert!(!known_id(Identity{volume:1,id:[0;16]}));
        assert!(allowed_kind(true,0,0,false,false,false,1));
        assert!(allowed_kind(true,0,0,false,true,true,2));
        for (disk,attributes,tag,delete_pending,directory,wanted,links) in [
            (false,0,0,false,false,false,1),
            (true,0x400,0,false,false,false,1),
            (true,0,1,false,false,false,1),
            (true,0,0,true,false,false,1),
            (true,0,0,false,true,false,1),
            (true,0,0,false,false,true,1),
            (true,0,0,false,false,false,2),
            (true,0,0,false,false,false,0),
        ]{assert!(!allowed_kind(disk,attributes,tag,delete_pending,directory,wanted,links));}
        let names=vec![(a,vec!["reserved".into()])];
        assert!(reserved_parent(&names,a,"reserved",fixture_equal));
        assert!(!reserved_parent(&names,a,"other",fixture_equal));
        assert!(!reserved_parent(&names,other_id,"reserved",fixture_equal));
        assert!(!reserved_parent(&names,other_volume,"reserved",fixture_equal));
        assert!(same_target(Some(a),Some(a)));
        assert!(same_target(None,None));
        for after in [None,Some(other_id),Some(other_volume)]{assert!(!same_target(Some(a),after));}
        assert!(!same_target(None,Some(a)));
    }
}
