//! `main/an-image-preview-stays-in-its-folder.test.ts`.

use super::{reply_picture, workspace_image};
use std::path::PathBuf;

struct Folders {
    root: PathBuf,
    folder: PathBuf,
    copy: PathBuf,
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn folders() -> Folders {
    let root = std::env::temp_dir().join(format!("locust-image-test-{}", crate::composer::new_queue_id())).canonicalize_or_self();
    let folder = root.join("conversation");
    let copy = root.join("compare").join("slot-a");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::write(folder.join("chart.png"), "folder-image").unwrap();
    std::fs::write(copy.join("chart.png"), "copy-image").unwrap();
    std::fs::write(root.join("private.png"), "outside").unwrap();
    Folders { root, folder, copy }
}

trait CanonicalOrSelf {
    fn canonicalize_or_self(self) -> PathBuf;
}
impl CanonicalOrSelf for PathBuf {
    fn canonicalize_or_self(self) -> PathBuf {
        std::fs::create_dir_all(&self).unwrap();
        self.canonicalize().unwrap_or(self)
    }
}

#[test]
fn reads_relative_and_absolute_images_from_the_conversation() {
    let f = folders();
    let absolute = f.folder.join("chart.png");
    for path in ["chart.png".to_owned(), absolute.to_string_lossy().into_owned()] {
        let found = workspace_image(&path, &f.folder, std::slice::from_ref(&f.folder)).unwrap();
        assert_eq!(found, absolute);
        assert_eq!(std::fs::read(&found).unwrap(), b"folder-image");
    }
}

#[test]
fn refuses_a_path_outside_the_conversation_even_when_another_allowed_root_holds_it() {
    let f = folders();
    let roots = std::slice::from_ref(&f.root);
    assert!(workspace_image("../private.png", &f.folder, roots).is_err());
    assert!(workspace_image(&f.root.join("private.png").to_string_lossy(), &f.folder, roots).is_err());
    assert_eq!(workspace_image("chart.png", &f.root, std::slice::from_ref(&f.folder)), Err("No workspace."));
}

#[test]
fn reads_a_comparison_column_from_its_own_copy_and_never_substitutes_the_workspace() {
    let f = folders();
    let roots = [f.folder.clone(), f.root.join("compare")];
    let found = workspace_image("chart.png", &f.copy, &roots).unwrap();
    assert_eq!(found, f.copy.join("chart.png"));
    assert_eq!(std::fs::read(&found).unwrap(), b"copy-image");
    std::fs::remove_dir_all(&f.copy).unwrap();
    assert!(workspace_image("chart.png", &f.copy, &roots).is_err());
}

#[cfg(unix)]
#[test]
fn refuses_a_link_that_leads_outside_the_conversation() {
    let f = folders();
    std::fs::create_dir_all(f.root.join("outside")).unwrap();
    std::fs::write(f.root.join("outside").join("secret.png"), "secret").unwrap();
    std::os::unix::fs::symlink(f.root.join("outside"), f.folder.join("linked")).unwrap();
    assert_eq!(workspace_image("linked/secret.png", &f.folder, std::slice::from_ref(&f.root)), Err("Outside the workspace."));
}

#[test]
fn draws_no_svg_network_address_missing_file_folder_or_oversized_image() {
    let f = folders();
    std::fs::create_dir_all(f.folder.join("directory.png")).unwrap();
    std::fs::write(f.folder.join("big.png"), vec![0u8; 8 * 1024 * 1024 + 1]).unwrap();
    let roots = std::slice::from_ref(&f.folder);
    for path in ["x.svg", "https://example.com/chart.png", "//server/share/chart.png", "data:image/png", "missing.png", "directory.png", "big.png"] {
        assert!(workspace_image(path, &f.folder, roots).is_err(), "{path}");
    }
    assert_eq!(workspace_image("big.png", &f.folder, roots), Err("Too large to preview."));
    assert_eq!(workspace_image("directory.png", &f.folder, roots), Err("Not a file."));
    assert_eq!(workspace_image("https://example.com/chart.png", &f.folder, roots), Err("Not a local image."));
}

#[test]
fn a_missing_picture_is_said_missing_and_an_outside_one_outside_1_dec_2026() {
    let f = folders();
    let roots = std::slice::from_ref(&f.folder);
    assert_eq!(workspace_image("rounds/gone.png", &f.folder, roots), Err("No such file."));
    assert_eq!(workspace_image(&f.folder.join("gone.png").to_string_lossy(), &f.folder, roots), Err("No such file."));
    // Outside, missing or not, it says the same, and the named lookup is asked only of a whole path outside.
    let mut asked = Vec::new();
    for outside in [f.root.join("private.png"), f.root.join("nowhere.png")] {
        assert_eq!(reply_picture(&outside.to_string_lossy(), &f.folder, |p| { asked.push(p.to_path_buf()); false }), Err("Outside the workspace."));
    }
    assert_eq!(asked, [f.root.join("private.png"), f.root.join("nowhere.png")]);
    // A relative path that leads out is asked about as the whole path it resolves to, as Electron's `resolve` does.
    let mut resolved = None;
    assert_eq!(reply_picture("../private.png", &f.folder, |p| { resolved = Some(p.to_path_buf()); false }), Err("Outside the workspace."));
    assert_eq!(resolved, Some(f.root.join("private.png")));
}

#[test]
fn a_reply_picture_inside_the_folder_or_named_by_a_teammate_is_drawn() {
    let f = folders();
    assert_eq!(reply_picture("chart.png", &f.folder, |_| panic!("inside needs no lookup")), Ok(f.folder.join("chart.png")));
    // A lane's render in its own worktree: outside this folder, named by the teammate's own record (0.787).
    let outside = f.root.join("private.png");
    assert_eq!(reply_picture(&outside.to_string_lossy(), &f.folder, |_| true), Ok(outside.clone()));
    assert_eq!(reply_picture(&f.root.join("gone.png").to_string_lossy(), &f.folder, |_| true), Err("No such file."));
    assert_eq!(reply_picture("//server/share/a.png", &f.folder, |_| panic!("a share is never looked up")), Err("Not a local image."));
}

#[cfg(unix)]
#[test]
fn job250_a_picture_through_a_link_must_still_be_in_the_conversations_own_folder(){
    let f=folders();
    std::fs::create_dir_all(f.folder.join("real")).unwrap();
    std::fs::write(f.folder.join("real/chart.png"),"made-up picture bytes").unwrap();
    std::fs::create_dir_all(f.root.join("elsewhere")).unwrap();
    std::fs::write(f.root.join("elsewhere/chart.png"),"another project's").unwrap();
    std::os::unix::fs::symlink(f.folder.join("real"),f.folder.join("alias")).unwrap();
    std::os::unix::fs::symlink(f.root.join("elsewhere"),f.folder.join("out")).unwrap();
    assert_eq!(workspace_image("alias/chart.png",&f.folder,std::slice::from_ref(&f.root)),Ok(f.folder.join("real/chart.png").canonicalize().unwrap()));
    assert_eq!(workspace_image("out/chart.png",&f.folder,std::slice::from_ref(&f.root)),Err("Outside the workspace."));
    assert_eq!(reply_picture("out/chart.png",&f.folder,|_|panic!("a link cannot gain named-file authority")),Err("Outside the workspace."));
}

#[cfg(windows)]
#[test]
fn job251_the_decoded_drive_url_reads_only_the_checked_picture_under_the_chosen_folder() {
    let f=folders();
    // The parser accepts portable words, but this actual read has a real
    // drive letter and the exact known project root. No network fixture.
    let root=locust_core::child_paths::ordinary(&f.folder).unwrap();
    assert!(root.is_absolute());
    let url=url::Url::from_file_path(root.join("chart.png")).unwrap();
    let request=locust_core::reply_pictures::local_image_path(url.as_str()).unwrap();
    assert!(request.contains("/chart.png"),"{request}");
    let found=reply_picture(&request,&root,|_|panic!("inside needs no named proof")).unwrap();
    assert_eq!(found,f.folder.join("chart.png"));
    assert_eq!(std::fs::read(found).unwrap(),b"folder-image");
    let outside=locust_core::child_paths::ordinary(&f.root.join("private.png")).unwrap();
    let url=url::Url::from_file_path(outside).unwrap();
    let request=locust_core::reply_pictures::local_image_path(url.as_str()).unwrap();
    assert_eq!(reply_picture(&request,&root,|_|false),Err("Outside the workspace."));
}

/// The conversation's own folder can be the link: it is inside a known folder by name, and leads out of all of them.
#[cfg(unix)]
#[test]
fn a_conversation_whose_folder_is_a_link_out_of_every_known_folder_draws_nothing_from_there() {
    let f = folders();
    let known = f.root.join("known");
    std::fs::create_dir_all(&known).unwrap();
    std::os::unix::fs::symlink(&f.folder, known.join("away")).unwrap();
    let roots = std::slice::from_ref(&known);
    assert_eq!(workspace_image("chart.png", &known.join("away"), roots), Err("Outside the workspace."));
    // A link to another place inside the known folder is still a folder a conversation may work in.
    std::fs::create_dir_all(known.join("project")).unwrap();
    std::fs::write(known.join("project/chart.png"), "its own").unwrap();
    std::os::unix::fs::symlink(known.join("project"), known.join("alias")).unwrap();
    assert_eq!(workspace_image("chart.png", &known.join("alias"), roots), Ok(known.join("project/chart.png")));
}
