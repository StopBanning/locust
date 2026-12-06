//! Platform folder pickers for a supplied affirmative button. rfd does not expose this property.
use super::{FileDialogError, FileDialogOptions, FileDialogResult};
use std::future::{Future, poll_fn};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

#[derive(Clone, Default)]
struct Answer(Arc<Mutex<(Option<FileDialogResult>, Option<Waker>)>>);

impl Answer {
    fn send(&self, result: FileDialogResult) {
        let wake = {
            let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            state.0 = Some(result);
            state.1.take()
        };
        if let Some(wake) = wake { wake.wake(); }
    }

    async fn receive(self) -> FileDialogResult {
        poll_fn(|cx| {
            let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(result) = state.0.take() { return Poll::Ready(result) }
            state.1 = Some(cx.waker().clone());
            Poll::Pending
        }).await
    }
}

#[cfg(target_os = "macos")]
pub(super) fn open(
    options: FileDialogOptions, parent: Option<&winit::window::Window>,
) -> impl Future<Output = FileDialogResult> + use<> {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::{MainThreadMarker, NSString, NSURL};
    use std::path::PathBuf;

    struct Panel {
        panel: Retained<NSOpenPanel>,
        completed: bool,
    }
    impl Drop for Panel {
        fn drop(&mut self) {
            // The picker future is main-thread-only, so dropping it may end the sheet here.
            if !self.completed { unsafe { self.panel.cancel(None) } }
        }
    }

    let parent = parent.map(|parent| {
        crate::platform::macos::ns_window(parent).ok_or_else(|| FileDialogError("the folder chooser requires its window".into()))
    }).transpose();
    async move {
        let mtm = MainThreadMarker::new().ok_or_else(|| FileDialogError("the folder chooser requires the main thread".into()))?;
        let parent = parent?;
        let label = options.accept_label.as_deref().unwrap_or_default();
        // SAFETY: AppKit on its main thread. The panel and any owning NSWindow are retained until completion.
        let mut active = unsafe { Panel { panel: NSOpenPanel::openPanel(mtm), completed: false } };
        let answer = Answer::default();
        let finished = answer.clone();
        let panel = active.panel.clone();
        let completion = block2::RcBlock::new(move |result| {
            finished.send(if result == NSModalResponseOK {
                // SAFETY: AppKit invokes the completion on the main thread for this retained open panel.
                unsafe { panel.URL().and_then(|url| url.path()).map(|path| PathBuf::from(path.to_string())) }
                    .map(Some).ok_or_else(|| FileDialogError("the chosen folder has no path".into()))
            } else { Ok(None) });
        });
        unsafe {
            active.panel.setTitle(Some(&NSString::from_str(&options.title)));
            active.panel.setPrompt(Some(&NSString::from_str(label)));
            active.panel.setCanChooseDirectories(true);
            active.panel.setCanChooseFiles(false);
            active.panel.setAllowsMultipleSelection(false);
            active.panel.setCanCreateDirectories(true);
            if let Some(directory) = options.directory {
                let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&directory.to_string_lossy()), true);
                active.panel.setDirectoryURL(Some(&url));
            }
            if let Some(parent) = &parent {
                active.panel.beginSheetModalForWindow_completionHandler(parent, &completion);
            } else {
                active.panel.beginWithCompletionHandler(&completion);
            }
        }
        let result = answer.receive().await;
        active.completed = true;
        result
    }
}

#[cfg(target_os = "windows")]
pub(super) fn open(
    options: FileDialogOptions, parent: Option<&winit::window::Window>,
) -> impl Future<Output = FileDialogResult> + use<> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let owner = parent.map(|window| {
        match window.window_handle().ok().map(|h| h.as_raw()) {
            Some(RawWindowHandle::Win32(handle)) => Ok(handle.hwnd.get()),
            _ => Err(FileDialogError("the folder chooser requires its window".into())),
        }
    }).transpose();
    async move {
        let owner = owner?;
        let answer = Answer::default();
        let finished = answer.clone();
        std::thread::Builder::new().name("rune-folder-dialog".into()).spawn(move || {
            finished.send(windows_folder(options, owner).map_err(|e| FileDialogError(e.to_string())));
        }).map_err(|e| FileDialogError(e.to_string()))?;
        answer.receive().await
    }
}

#[cfg(target_os = "windows")]
fn windows_folder(options: FileDialogOptions, owner: Option<isize>) -> windows::core::Result<Option<std::path::PathBuf>> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx};
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    use windows::core::{HRESULT, PCWSTR};

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { CoUninitialize() } }
    }
    // SAFETY: a fresh worker thread owns this apartment and every COM interface until Show returns.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
        let title = options.title.encode_utf16().chain([0]).collect::<Vec<_>>();
        dialog.SetTitle(PCWSTR(title.as_ptr()))?;
        let label = options.accept_label.as_deref().unwrap_or_default().encode_utf16().chain([0]).collect::<Vec<_>>();
        dialog.SetOkButtonLabel(PCWSTR(label.as_ptr()))?;
        if let Some(folder) = options.directory {
            let path = folder.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(path.as_ptr()), None::<&IBindCtx>) {
                dialog.SetFolder(&item)?;
            }
        }
        if let Err(error) = dialog.Show(owner.map(|id| HWND(id as *mut _))) {
            if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) { return Ok(None) }
            return Err(error);
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let folder = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(folder))
    }
}
