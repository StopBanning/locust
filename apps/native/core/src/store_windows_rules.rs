//! Pure decisions in the Windows checked Store. The Windows handle reader
//! supplies these observations; portable tests do not pretend to be NTFS.
use std::ffi::OsStr;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
pub(crate) fn reserved_parent(reserved:&[(Identity,String)],parent:Identity,leaf:&str)->bool{
    reserved.iter().any(|(id,name)|*id==parent&&name==leaf)
}
pub(crate) fn same_target(before:Option<Identity>,after:Option<Identity>)->bool{before==after}

#[cfg(test)]
mod tests{
    use super::*;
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
        let names=vec![(a,"reserved".into())];
        assert!(reserved_parent(&names,a,"reserved"));
        assert!(!reserved_parent(&names,a,"other"));
        assert!(!reserved_parent(&names,other_id,"reserved"));
        assert!(!reserved_parent(&names,other_volume,"reserved"));
        assert!(same_target(Some(a),Some(a)));
        assert!(same_target(None,None));
        for after in [None,Some(other_id),Some(other_volume)]{assert!(!same_target(Some(a),after));}
        assert!(!same_target(None,Some(a)));
    }
}
