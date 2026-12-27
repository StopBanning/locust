use super::*;
use std::collections::BTreeMap;

fn found(windows: bool, vars: &[(&str, &str)]) -> Option<PathBuf> {
    path_for(windows, &|name| vars.iter().find(|(key, _)| *key == name).map(|(_, value)| OsString::from(value)))
}

#[test]
fn windows_names_the_home_folder_its_own_way() {
    let profile = r"C:\Users\ada";
    assert_eq!(found(true, &[("USERPROFILE", profile)]), Some(PathBuf::from(profile)), "HOME is normally unset there");
    assert_eq!(found(true, &[("USERPROFILE", profile), ("HOME", r"D:\msys\home\ada")]), Some(PathBuf::from(profile)), "a Git Bash HOME does not move it");
    assert_eq!(found(true, &[("USERPROFILE", ""), ("HOME", r"D:\home")]), Some(PathBuf::from(r"D:\home")));
    assert_eq!(found(true, &[]), None);
}

#[test]
fn a_mac_or_linux_home_is_home_alone() {
    assert_eq!(found(false, &[("HOME", "/Users/ada"), ("USERPROFILE", "/elsewhere")]), Some(PathBuf::from("/Users/ada")));
    assert_eq!(found(false, &[("USERPROFILE", "/elsewhere")]), None);
    assert_eq!(found(false, &[("HOME", "")]), None, "an empty name is no folder");
}

/// The files that may still read a home variable themselves, and how often. The store reads both names to REFUSE every
/// Codex folder they could mean; the other three are tests inside a source file.
#[test]
fn nothing_else_looks_the_home_folder_up() {
    fn walk(dir: &std::path::Path, seen: &mut BTreeMap<String, usize>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                walk(&path, seen);
            } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "tests.rs" {
                let text = std::fs::read_to_string(&path).unwrap();
                let reads = ["HOME", "USERPROFILE"].iter().flat_map(|v| [format!("var(\"{v}\")"), format!("var_os(\"{v}\")")])
                    .map(|read| text.matches(&read).count()).sum::<usize>();
                if reads > 0 {
                    seen.insert(name, reads);
                }
            }
        }
    }
    let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut seen = BTreeMap::new();
    walk(&core.join("src"), &mut seen);
    walk(&core.parent().unwrap().join("src"), &mut seen);
    let allowed = [("folder_confirmation.rs", 1), ("store.rs", 3), ("thread_view.rs", 2)];
    assert_eq!(seen, allowed.map(|(name, n)| (name.to_owned(), n)).into(), "ask home_folder::path() instead");
}
