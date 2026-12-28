//! Windows routine-copy junctions. The link is created and removed by the
//! exact opened directory handle. No shell, elevation or path-based junction
//! fallback. A source dependency is checked below its held ordinary root.
use super::*;

const MOUNT_POINT: u32 = 0xa0000003;
const REPARSE: u32 = 0x400;
const FSCTL_SET_REPARSE_POINT: u32 = 0x000900a4;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(file: Handle, code: u32, input: *const c_void, input_len: u32,
        output: *mut c_void, output_len: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
}

// REPARSE_DATA_BUFFER.MountPointReparseBuffer: counted UTF-16 names,
// offsets measured from PathBuffer, with both terminating NULs included.
fn junction_data(path: &Path) -> io::Result<Vec<u8>> {
    let ordinary = preview_local_spelling(path)?;
    let text = ordinary.to_str().ok_or_else(refused)?;
    let substitute: Vec<u16> = format!(r"\??\{text}").encode_utf16().collect();
    let display: Vec<u16> = text.encode_utf16().collect();
    let bytes = (substitute.len() + 1 + display.len() + 1) * 2;
    if bytes + 16 > 16 * 1024 { return Err(refused()); }
    let mut data = Vec::with_capacity(bytes + 16);
    data.extend(MOUNT_POINT.to_le_bytes());
    data.extend(u16::try_from(bytes + 8).map_err(|_| refused())?.to_le_bytes());
    data.extend(0u16.to_le_bytes());
    for count in [0, substitute.len() * 2, (substitute.len() + 1) * 2, display.len() * 2] {
        data.extend(u16::try_from(count).map_err(|_| refused())?.to_le_bytes());
    }
    for unit in substitute.into_iter().chain([0]).chain(display).chain([0]) {
        data.extend(unit.to_le_bytes());
    }
    Ok(data)
}

fn child(root: &File, name: &str, access: u32, share: u32) -> io::Result<Option<File>> {
    if !crate::routine_copy::LINKED_DEPENDENCIES.contains(&name) { return Err(refused()); }
    match open_relative(Some(root), OsStr::new(name), access, share, FILE_OPEN, OPEN_REPARSE, false) {
        Ok(file) => Ok(Some(file)),
        Err(e) if crate::store_windows_rules::known_missing_preview_child(e.raw_os_error()) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Source links are not copied; only an ordinary local directory is linked.
pub(crate) fn link(source: &Path, copy: &Path, name: &str) -> io::Result<()> {
    let source = walk(source, false, &[], &[])?;
    let Some(dep) = child(source.top(), name, READ_ATTR | TRAVERSE, SHARE_READ)? else {
        return Ok(());
    };
    let tag: Tag = info(&dep, FILE_ATTRIBUTE_TAG_INFO)?;
    let standard: Standard = info(&dep, FILE_STANDARD_INFO)?;
    if tag.attributes & REPARSE != 0 || standard.directory == 0 { return Ok(()); }
    checked_kind(&dep, true)?;
    let data = junction_data(&final_name(&dep)?)?;
    let copy = walk(copy, false, &[], &[])?;
    source.verify()?;
    copy.verify()?;
    // Exclusive new directory, with the parent held. Nothing can substitute
    // an existing child or rename this directory before the mount point is set.
    let directory = open_relative(Some(copy.top()), OsStr::new(name),
        READ_ATTR | WRITE_ATTR | WRITE_DATA | APPEND_DATA | WRITE_EA | DELETE,
        0, FILE_CREATE, DIRECTORY, false)?;
    let id = checked_kind(&directory, true)?;
    let mut returned = 0;
    // SAFETY: the counted, bounded buffer and non-inheritable directory
    // handle are held for the synchronous DeviceIoControl call.
    os(unsafe { DeviceIoControl(handle(&directory), FSCTL_SET_REPARSE_POINT, data.as_ptr().cast(),
        data.len() as u32, ptr::null_mut(), 0, &mut returned, ptr::null_mut()) })?;
    let tag: Tag = info(&directory, FILE_ATTRIBUTE_TAG_INFO)?;
    if identity(&directory)? != id || tag.attributes & REPARSE == 0 || tag.tag != MOUNT_POINT {
        return Err(refused());
    }
    Ok(())
}

fn unlink(root: &File, name: &str) -> io::Result<()> {
    let Some(file) = child(root, name, READ_ATTR | DELETE, SHARE_READ)? else { return Ok(()); };
    let tag: Tag = info(&file, FILE_ATTRIBUTE_TAG_INFO)?;
    let standard: Standard = info(&file, FILE_STANDARD_INFO)?;
    if tag.attributes & REPARSE == 0 { return Ok(()); }
    if tag.tag != MOUNT_POINT || standard.directory == 0 || standard.delete_pending != 0 ||
        unsafe { GetFileType(handle(&file)) } != DISK {
        return Err(refused());
    }
    // The handle was opened with OPEN_REPARSE. Removing the link object
    // itself cannot enumerate or delete any file in its target.
    let delete = 1u8;
    os(unsafe { SetFileInformationByHandle(handle(&file), FILE_DISPOSITION_INFO,
        (&delete as *const u8).cast(), 1) })?;
    drop(file);
    match child(root, name, READ_ATTR, SHARE_READ | SHARE_WRITE) {
        Ok(None) => Ok(()),
        _ => Err(io::Error::other("The routine's dependency link removal could not be confirmed.")),
    }
}

// Delete other children through held no-follow handles too: the root
// stays named while its children are enumerated, then its own handle is
// deleted. A newly planted junction cannot become the traversal directory.
fn remove_tree(file: File, depth: usize) -> io::Result<()> {
    if depth > 256 { return Err(refused()); }
    let tag: Tag = info(&file, FILE_ATTRIBUTE_TAG_INFO)?;
    let standard: Standard = info(&file, FILE_STANDARD_INFO)?;
    if tag.attributes & REPARSE != 0 {
        // The opened object itself is a reparse point; never enumerate it.
        // Accept the two kinds made by this app/ordinary directory links.
        if !matches!(tag.tag, MOUNT_POINT | 0xa000000c) { return Err(refused()); }
    } else {
        checked_kind(&file, standard.directory != 0)?;
        if standard.directory != 0 {
            let path = final_name(&file)?;
            for entry in std::fs::read_dir(path)? {
                let name = entry?.file_name();
                if !valid_leaf(&name) { return Err(refused()); }
                let child = open_relative(Some(&file), &name,
                    READ_ATTR | READ_DATA | DELETE, SHARE_READ, FILE_OPEN, OPEN_REPARSE, false)?;
                remove_tree(child, depth + 1)?;
            }
        }
    }
    let delete = 1u8;
    os(unsafe { SetFileInformationByHandle(handle(&file), FILE_DISPOSITION_INFO,
        (&delete as *const u8).cast(), 1) })?;
    Ok(())
}

#[cfg(test)]
thread_local! {
    static BEFORE_COPY_REMOVE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        std::cell::RefCell::new(None);
}

#[cfg(test)]
pub(crate) fn before_copy_remove(f: impl FnOnce() + 'static) {
    BEFORE_COPY_REMOVE.with(|slot| *slot.borrow_mut() = Some(Box::new(f)));
}

pub(crate) fn remove_copy(copy: &Path) -> io::Result<()> {
    let parent = copy.parent().ok_or_else(refused)?;
    let leaf = copy.file_name().ok_or_else(refused)?;
    if !valid_leaf(leaf) { return Err(refused()); }
    let parent = match walk(parent, false, &[], &[]) {
        Ok(parent) => parent,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let root = match open_relative(Some(parent.top()), leaf, READ_ATTR | READ_DATA | DELETE,
        SHARE_READ, FILE_OPEN, OPEN_REPARSE, false) {
        Ok(root) => root,
        Err(e) if crate::store_windows_rules::known_missing_preview_child(e.raw_os_error()) => return Ok(()),
        Err(e) => return Err(e),
    };
    // Refuse a substituted copy root rather than delete even the link at
    // that name. The root should be our ordinary local directory.
    checked_kind(&root, true)?;
    for dependency in crate::routine_copy::LINKED_DEPENDENCIES {
        parent.verify()?;
        unlink(&root, dependency)?;
    }
    #[cfg(test)]
    BEFORE_COPY_REMOVE.with(|slot| {
        if let Some(f) = slot.borrow_mut().take() { f(); }
    });
    remove_tree(root, 0)?;
    match open_relative(Some(parent.top()), leaf, READ_ATTR, SHARE_READ | SHARE_WRITE,
        FILE_OPEN, OPEN_REPARSE, false) {
        Err(e) if crate::store_windows_rules::known_missing_preview_child(e.raw_os_error()) => Ok(()),
        _ => Err(io::Error::other("The routine's copy removal could not be confirmed.")),
    }
}
