//! A child-program path is a presentation of the already verified filesystem
//! path, not authority to read or write a different path. Never replace the
//! stored canonical path or feed this spelling back into identity checks.
use std::{io,path::{Path,PathBuf}};

#[cfg(any(windows,test))]
fn refused()->io::Error{
    io::Error::other("This Windows path needs its extended spelling, which the child program cannot safely use.")
}

/// Convert only a DOS drive or UNC verbatim spelling whose ordinary spelling
/// has the same component semantics. This lexical policy is portable; the
/// Windows caller separately checks the actual existing ancestor identities.
#[cfg(any(windows,test))]
pub(crate) fn ordinary_windows(text:&str)->io::Result<String>{
    if text.starts_with(r"\\.\")||text.starts_with("//?/")||text.starts_with("//./"){return Err(refused());}
    let Some(tail)=text.strip_prefix(r"\\?\")else{return Ok(text.to_owned());};
    // A verbatim slash is not an ordinary separator. Do not reinterpret it.
    if tail.contains('/'){return Err(refused());}
    let (output,components)=if tail.get(..4).is_some_and(|p|p.eq_ignore_ascii_case("UNC\\")){
        let rest=&tail[4..];
        let mut names=rest.split('\\');
        let server=names.next().filter(|s|!s.is_empty()).ok_or_else(refused)?;
        let share=names.next().filter(|s|!s.is_empty()).ok_or_else(refused)?;
        if !crate::store_windows_rules::valid_leaf(std::ffi::OsStr::new(server))||
            !crate::store_windows_rules::valid_leaf(std::ffi::OsStr::new(share)){return Err(refused());}
        (format!("\\\\{rest}"),names.collect::<Vec<_>>())
    }else{
        let b=tail.as_bytes();
        if b.len()<3||!b[0].is_ascii_alphabetic()||b[1]!=b':'||b[2]!=b'\\'{return Err(refused());}
        (tail.to_owned(),tail[3..].split('\\').collect::<Vec<_>>())
    };
    // Empty final component is a harmless trailing separator; interior
    // duplicates are not admitted as equivalent verbatim components.
    for (i,name) in components.iter().enumerate(){
        if name.is_empty()&&i+1==components.len(){continue;}
        if !crate::store_windows_rules::valid_leaf(std::ffi::OsStr::new(name)){return Err(refused());}
    }
    // Conservative conventional Win32 child-tool limit (including NUL).
    if output.encode_utf16().count()>=260{return Err(refused());}
    Ok(output)
}

// Both names must describe the same existing object. An uncreated suffix
// may be walked back on both sides, but never on just one. Unreadable is
// neither absent nor equivalent. The inspected names are not returned as
// new path authority; only the original checked spelling's child form is.
#[cfg(any(windows,test))]
fn equivalent_ancestor(
    mut original:&Path,mut candidate:&Path,
    inspect:impl Fn(&Path)->io::Result<Option<PathBuf>>,
)->io::Result<()>{
    loop{
        match(inspect(original)?,inspect(candidate)?){
            (Some(a),Some(b))=>{
                if a!=b{return Err(refused());}
                return Ok(());
            }
            (None,None)=>{
                original=original.parent().ok_or_else(refused)?;
                candidate=candidate.parent().ok_or_else(refused)?;
            }
            _=>return Err(refused()),
        }
    }
}

/// For a child-program cwd or typed path argument only. On Unix unchanged.
pub fn ordinary(path:&Path)->io::Result<PathBuf>{
    #[cfg(not(windows))]
    {Ok(path.to_path_buf())}
    #[cfg(windows)]
    {
        let original=path.to_str().ok_or_else(refused)?;
        let spelling=ordinary_windows(original)?;
        if original==spelling{return Ok(path.to_path_buf());}
        let candidate=PathBuf::from(spelling);
        // A worktree or bare repo may not exist yet. Walk both spellings
        // back together, accepting absence only when BOTH say NotFound.
        // Any other error is unknown, not permission to use another path.
        equivalent_ancestor(path,&candidate,|name|match name.symlink_metadata(){
            Ok(_)=>name.canonicalize().map(Some),
            Err(error) if error.kind()==io::ErrorKind::NotFound=>Ok(None),
            Err(error)=>Err(error),
        })?;
        Ok(candidate)
    }
}

/// For words only, never for a file operation or an authority comparison.
pub fn shown(value:&str)->String {
    #[cfg(windows)]
    { ordinary_windows(value).unwrap_or_else(|_|value.to_owned()) }
    #[cfg(not(windows))]
    { value.to_owned() }
}

pub fn text(path:&Path)->io::Result<String>{
    let candidate=ordinary(path)?;
    #[cfg(windows)]
    {candidate.into_os_string().into_string().map_err(|_|refused())}
    #[cfg(not(windows))]
    {Ok(candidate.to_string_lossy().into_owned())}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn job250_child_path_only_removes_an_ordinary_dos_or_unc_prefix(){
        assert_eq!(ordinary_windows(r"\\?\C:\fixture\a b").unwrap(),r"C:\fixture\a b");
        assert_eq!(ordinary_windows(r"\\?\UNC\server\share\fixture").unwrap(),r"\\server\share\fixture");
        assert_eq!(ordinary_windows(r"\\?\C:\").unwrap(),r"C:\");
        assert_eq!(ordinary_windows(r"C:\fixture").unwrap(),r"C:\fixture");
        for path in [r"\\?\Volume{fixture}\a",r"\\?\GLOBALROOT\Device\a",r"\\.\C:\a",r"//?/C:/a",r"//./C:/a",r"\\?\",r"\\?\1:\a",r"\\?\C!\a",r"\\?\C:relative",
            r"\\?\UNC\server",r"\\?\UNC\\share",r"\\?\UNC\CON\share",r"\\?\UNC\server\share.",r"\\?\C:\a\..\b",r"\\?\C:\a\.\b",r"\\?\C:\a.\b",
            r"\\?\C:\a \b",r"\\?\C:\CON.txt",r"\\?\C:\a:stream",r"\\?\C:\a\\b",r"\\?\C:\a/b"]{
            assert!(ordinary_windows(path).is_err(),"{path}");
        }
        assert!(ordinary_windows(&format!(r"\\?\C:\{}","x".repeat(257))).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn job251_the_cursor_and_muse_launch_arguments_name_the_ordinary_checked_workspace() {
        use std::{fs,sync::atomic::{AtomicU64,Ordering}};
        static NEXT:AtomicU64=AtomicU64::new(0);
        let folder=std::env::temp_dir().join(format!("job251-cli-cwd-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&folder).unwrap();
        struct Temp(PathBuf);
        impl Drop for Temp {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _guard=Temp(folder.clone());
        let root=folder.canonicalize().unwrap();
        assert!(root.to_string_lossy().starts_with(r"\\?\"));
        let mode=crate::approval::Mode::Ask;
        let cursor=crate::runtime::cursor::print_args(&root,mode,None,None,None).unwrap();
        let muse=crate::runtime::muse::exec_args(&root,mode,None,None,None).unwrap();
        for args in [&cursor,&muse] {
            let at=args.iter().position(|arg|arg=="--workspace").unwrap();
            assert_eq!(&args[at+1],folder.to_str().unwrap());
        }
        assert_eq!(folder.canonicalize().unwrap(),root);
    }
    #[cfg(windows)]
    #[test]
    fn job250_child_path_does_not_replace_an_unrepresentable_windows_name(){
        use std::os::windows::ffi::OsStringExt;
        let name=std::ffi::OsString::from_wide(&[67,58,92,0xd800]); // unpaired UTF-16 surrogate
        assert!(ordinary(Path::new(&name)).is_err());
    }
    #[test]
    fn job250_child_path_refuses_unknown_or_different_ancestors_and_one_sided_absence(){
        let a=Path::new("original/parent/new");
        let b=Path::new("converted/parent/new");
        let parents=|p:&Path|if p.ends_with("new"){Ok(None)}else{Ok(Some(PathBuf::from("same physical directory")))};
        equivalent_ancestor(a,b,parents).unwrap();
        let different=|p:&Path|if p.ends_with("new"){Ok(None)}else{Ok(Some(p.to_owned()))};
        assert!(equivalent_ancestor(a,b,different).is_err());
        let one_sided=|p:&Path|if p==a{Ok(None)}else{Ok(Some(PathBuf::from("same physical directory")))};
        assert!(equivalent_ancestor(a,b,one_sided).is_err());
        let unreadable=|p:&Path|if p==b{Err(io::Error::other("unknown directory"))}else if p==a{Ok(None)}else{Ok(Some(PathBuf::from("same physical directory")))};
        assert!(equivalent_ancestor(a,b,unreadable).is_err());
    }
    #[test]
    fn job250_checked_child_path_runs_real_git_in_a_canonical_fixture_and_new_worktree(){
        use std::{fs,process::Command,sync::atomic::{AtomicU64,Ordering}};
        static NEXT:AtomicU64=AtomicU64::new(0);
        let p=std::env::temp_dir().join(format!("job250-git-path-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&p).unwrap();
        struct Fixture(PathBuf);
        impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let f=Fixture(p);
        let repo=f.0.join("project");
        fs::create_dir(&repo).unwrap();
        let repo=repo.canonicalize().unwrap();
        let before=repo.clone();
        let run=|args:&[&str]|{
            let out=Command::new("git").current_dir(ordinary(&repo).unwrap()).args(args).output().unwrap();
            assert!(out.status.success(),"the ordinary Git fixture refused");
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        run(&["init","-q","-b","main"]);
        // This witness tests byte-for-byte checkout, not the host Git user config.
        run(&["config","core.autocrlf","false"]);
        fs::write(repo.join("fixture"),b"one\n").unwrap();
        run(&["add","fixture"]);
        run(&["-c","user.name=fixture","-c","user.email=fixture@example.invalid","commit","-qm","one"]);
        let bare=f.0.canonicalize().unwrap().join("new store");
        let ordinary_bare=text(&bare).unwrap();
        run(&["init","-q","--bare",&ordinary_bare]);
        assert!(bare.join("HEAD").is_file());
        let output=run(&[&format!("--git-dir={ordinary_bare}"),"rev-parse","--is-bare-repository"]);
        assert_eq!(output.trim(),"true");
        let copy=f.0.canonicalize().unwrap().join("new worktree");
        let ordinary_copy=text(&copy).unwrap();
        run(&["worktree","add","-q","--detach",&ordinary_copy,"HEAD"]);
        assert_eq!(fs::read(copy.join("fixture")).unwrap(),b"one\n");
        run(&["worktree","remove",&ordinary_copy]);
        assert!(!copy.exists());
        assert_eq!(repo,before,"filesystem authority was never changed");
        #[cfg(windows)]
        {assert!(before.to_string_lossy().starts_with(r"\\?\"));assert!(!ordinary_copy.starts_with(r"\\?\"));}
    }
}
