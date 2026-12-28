//! Workspace resolution parity tests (Electron `main/workspace.test.ts` and
//! `main/a-launch-from-an-agents-settings-folder-is-not-a-workspace.test.ts`).

use crate::workspace_launch::{
    ResolveOptions, WorkspaceResolution, WorkspaceSource, is_inside_directory,
    not_a_teammate_folder, prepare_startup_workspace, read_remembered_workspace, resolve_workspace_path, startup_install_directory, workspace_id_for,
    write_remembered_workspace,
};
use serde_json::Value;
use std::path::Path;

const INSTALL: &str = "C:\\Users\\colin\\AppData\\Local\\Programs\\Locust";

#[test]
fn is_the_folder_the_app_was_launched_from() {
    // case: is the folder the app was launched from, as it always was
    // Electron: apps/desktop/src/main/workspace.test.ts:17–27.
    let argv = vec!["Locust.exe".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: "C:\\work\\pebble",
            install_directory: Some(INSTALL),
            remembered: None,
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\work\\pebble".into()),
            source: WorkspaceSource::LaunchFolder,
        }
    );
}

#[test]
fn is_never_the_install_folder() {
    // case: is NEVER the install folder -- the Start menu launches the app from there
    // Electron: apps/desktop/src/main/workspace.test.ts:29–41.
    let argv = vec!["Locust.exe".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: INSTALL,
            install_directory: Some(INSTALL),
            remembered: None,
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: None,
            source: WorkspaceSource::None,
        }
    );
}

#[test]
fn treats_a_folder_under_the_install_folder_the_same_whatever_its_case() {
    // case: treats a folder UNDER the install folder the same, whatever its case
    // Electron: apps/desktop/src/main/workspace.test.ts:43–58.
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &[],
            cwd: "c:\\users\\COLIN\\appdata\\local\\programs\\locust\\resources",
            install_directory: Some(INSTALL),
            remembered: None,
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        })
        .source,
        WorkspaceSource::None
    );
    assert!(!is_inside_directory("/opt/Locust", Some("/opt/locust"), false));
    assert!(is_inside_directory("/opt/locust/resources", Some("/opt/locust"), false));
    assert!(!is_inside_directory(
        "C:\\Users\\colin\\AppData\\Local\\Programs\\Locust2",
        Some(INSTALL),
        true
    ));
}

#[test]
fn falls_back_to_the_remembered_folder_when_launched_from_install_folder() {
    // case: falls back to the folder chosen last time when launched from the install folder
    // Electron: apps/desktop/src/main/workspace.test.ts:60–70.
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &[],
            cwd: INSTALL,
            install_directory: Some(INSTALL),
            remembered: Some("C:\\work\\pebble"),
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\work\\pebble".into()),
            source: WorkspaceSource::Remembered,
        }
    );
}

#[test]
fn launch_from_a_real_folder_beats_remembered() {
    // case: but a launch from a real folder beats the remembered one -- the person went there on purpose
    // Electron: apps/desktop/src/main/workspace.test.ts:72–82.
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &[],
            cwd: "C:\\work\\otter",
            install_directory: Some(INSTALL),
            remembered: Some("C:\\work\\pebble"),
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\work\\otter".into()),
            source: WorkspaceSource::LaunchFolder,
        }
    );
}

#[test]
fn explicit_workspace_argument_wins_over_everything() {
    // case: takes an explicit --workspace argument over everything: that is how the app reopens in a chosen folder
    // Electron: apps/desktop/src/main/workspace.test.ts:84–94.
    let argv = vec!["Locust.exe".into(), "--workspace=C:\\work\\pebble".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: "C:\\work\\otter",
            install_directory: Some(INSTALL),
            remembered: Some("C:\\work\\heron"),
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\work\\pebble".into()),
            source: WorkspaceSource::Argument,
        }
    );
}

#[test]
fn ignores_relative_or_empty_workspace_argument_and_remembered_inside_install() {
    // case: ignores a relative or empty --workspace and a remembered path inside the install folder
    // Electron: apps/desktop/src/main/workspace.test.ts:96–115.
    let rel = vec!["--workspace=pebble".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &rel,
            cwd: "C:\\work\\otter",
            install_directory: Some(INSTALL),
            remembered: None,
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\work\\otter".into()),
            source: WorkspaceSource::LaunchFolder,
        }
    );
    let empty = vec!["--workspace=".into()];
    let bad_rem = format!("{INSTALL}\\resources");
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &empty,
            cwd: INSTALL,
            install_directory: Some(INSTALL),
            remembered: Some(&bad_rem),
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: None,
            source: WorkspaceSource::None,
        }
    );
}

#[test]
fn development_build_with_no_install_dir_takes_any_launch_folder() {
    // case: has no install folder to avoid in a development build, so any launch folder is the workspace
    // Electron: apps/desktop/src/main/workspace.test.ts:117–127.
    let argv = vec!["electron".into(), ".".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: "C:\\repo\\apps\\desktop",
            install_directory: None,
            remembered: Some("C:\\work\\pebble"),
            default_workspace: None,
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\repo\\apps\\desktop".into()),
            source: WorkspaceSource::LaunchFolder,
        }
    );
}

#[test]
fn makes_do_with_default_folder_when_nothing_chosen_and_precedence_holds() {
    // case: makes do with the default folder when nothing is chosen -- the way a terminal always has a cwd (Colin, 2026-09-05)
    // Electron: apps/desktop/src/main/workspace.test.ts:129–140.
    let argv = vec!["Locust.exe".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: INSTALL,
            install_directory: Some(INSTALL),
            remembered: None,
            default_workspace: Some("C:\\Users\\colin\\Documents\\Locust"),
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\Users\\colin\\Documents\\Locust".into()),
            source: WorkspaceSource::Default,
        }
    );
}

#[test]
fn a_remembered_folder_beats_the_default_and_a_real_launch_beats_both() {
    // case: but a remembered folder beats the default, and a real launch folder beats both
    // Electron: apps/desktop/src/main/workspace.test.ts:142–161.
    let argv = vec!["Locust.exe".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: INSTALL,
            install_directory: Some(INSTALL),
            remembered: Some("C:\\work\\pebble"),
            default_workspace: Some("C:\\Users\\colin\\Documents\\Locust"),
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution {
            path: Some("C:\\work\\pebble".into()),
            source: WorkspaceSource::Remembered,
        }
    );
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: r"C:\work\other",
            install_directory: Some(INSTALL),
            remembered: Some(r"C:\work\pebble"),
            default_workspace: Some(r"C:\Users\colin\Documents\Locust"),
            win32: true,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution { path: Some(r"C:\work\other".into()), source: WorkspaceSource::LaunchFolder },
        "a real launch folder beats both remembered and default"
    );
}

#[test]
fn never_defaults_into_install_folder_and_ignores_relative_default() {
    // case: never defaults INTO the install folder, and a relative default is ignored
    // Electron: apps/desktop/src/main/workspace.test.ts:163–176.
    let argv = vec!["Locust.exe".into()];
    let inside = format!("{INSTALL}\\workspace");
    for bad in [&inside, "Documents\\Locust"] {
        assert_eq!(
            resolve_workspace_path(&ResolveOptions {
                argv: &argv,
                cwd: INSTALL,
                install_directory: Some(INSTALL),
                remembered: None,
                default_workspace: Some(bad),
                win32: true,
                home_directory: None,
                system_directory: None,
            }),
            WorkspaceResolution {
                path: None,
                source: WorkspaceSource::None,
            }
        );
    }
}

#[test]
fn workspace_id_is_deterministic_and_hex32() {
    // case: gives the same folder the same id, and a different folder a different one
    // Electron: apps/desktop/src/main/workspace.test.ts:178–182.
    let a = workspace_id_for("C:\\work\\pebble");
    assert_eq!(a, workspace_id_for("C:\\work\\pebble"));
    assert_ne!(a, workspace_id_for("C:\\work\\otter"));
    assert_eq!(crate::workspace_settings::workspace_id_for(Path::new(r"C:\work\pebble")), a, "the actual ledger calls the same hash");
    assert!(a.starts_with("ws_"));
    assert_eq!(a.len(), 35);
    assert!(a[3..].chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
}

struct WorkspaceFixture(std::path::PathBuf);
impl WorkspaceFixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("locust-ws-launch-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for WorkspaceFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn remembered_folder_round_trips_through_its_file() {
    // case: round-trips through its file
    // Electron: apps/desktop/src/main/workspace.test.ts:194–199.
    let dir = WorkspaceFixture::new();
    let file = dir.0.join("workspace.json");
    write_remembered_workspace(&file, "C:\\work\\pebble").unwrap();
    assert_eq!(read_remembered_workspace(&file).as_deref(), Some("C:\\work\\pebble"));
    let parsed: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(parsed, serde_json::json!({ "schemaVersion": 1, "path": "C:\\work\\pebble" }));

    std::fs::create_dir_all(dir.0.join("electron")).unwrap();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    crate::native::set_open_folder(&store, &dir.0).unwrap();
    let actual = store.root().join("workspace.json");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&actual).unwrap()).unwrap();
    assert_eq!(saved, serde_json::json!({ "schemaVersion": 1, "path": dir.0.to_string_lossy() }), "the live Native writer preserves Electron's exact receipt");
    assert_eq!(read_remembered_workspace(&actual).as_deref(), dir.0.to_str());
    assert!(!store.electron().join("workspace.json").exists());
}

#[test]
fn missing_malformed_or_empty_workspace_receipts_never_crash_at_startup() {
    // case: is nothing when the file is missing, malformed, or empty -- never a crash at start-up
    // Electron: apps/desktop/src/main/workspace.test.ts:201–207.
    let fixture = WorkspaceFixture::new();
    let dir = &fixture.0;
    assert_eq!(read_remembered_workspace(&dir.join("missing.json")), None);
    let bad = dir.join("bad.json");
    std::fs::write(&bad, "{not json").unwrap();
    assert_eq!(read_remembered_workspace(&bad), None);
    let empty = dir.join("empty.json");
    std::fs::write(&empty, r#"{"schemaVersion":1,"path":""}"#).unwrap();
    assert_eq!(read_remembered_workspace(&empty), None);
}

#[test]
fn launch_folder_no_teammate_should_work_in_falls_back() {
    // case: %s falls back to the folder chosen last time
    // Electron: apps/desktop/src/main/a-launch-from-an-agents-settings-folder-is-not-a-workspace.test.ts:26–39.
    let home = "C:\\Users\\person";
    let install = "C:\\Users\\person\\AppData\\Local\\Programs\\Locust";
    let remembered = "C:\\Users\\person\\Documents\\Codex\\project";
    let default_ws = "C:\\Users\\person\\Documents\\Locust";
    let sys = "C:\\Windows";

    for cwd in [
        "C:\\Users\\person\\.claude",
        "C:\\Users\\person\\.claude\\projects",
        "C:\\Users\\person\\.codex",
        "C:\\Users\\person\\.cursor",
        "C:\\Users\\person\\.gemini",
        "C:\\Users\\person\\.copilot",
        "C:\\Users\\person",
        "C:\\Users",
        "C:\\Windows\\System32",
        "c:\\users\\PERSON\\.Claude",
    ] {
        assert_eq!(
            resolve_workspace_path(&ResolveOptions {
                argv: &[],
                cwd,
                install_directory: Some(install),
                remembered: Some(remembered),
                default_workspace: Some(default_ws),
                win32: true,
                home_directory: Some(home),
                system_directory: Some(sys),
            }),
            WorkspaceResolution {
                path: Some(remembered.into()),
                source: WorkspaceSource::Remembered,
            },
            "expected fallback for {cwd}"
        );
    }
}

#[test]
fn with_none_chosen_falls_back_to_the_folder_locust_makes() {
    // case: with none chosen, falls back to the folder Locust makes
    // Electron: apps/desktop/src/main/a-launch-from-an-agents-settings-folder-is-not-a-workspace.test.ts:41–43; main/index.ts:2034–2042.
    let home = r"C:\Users\person";
    let install = r"C:\Users\person\AppData\Local\Programs\Locust";
    let default_ws = r"C:\Users\person\Documents\Locust";
    let sys = r"C:\Windows";
    let options = ResolveOptions {
        argv: &[],
        cwd: r"C:\Users\person\.claude",
        install_directory: Some(install),
        remembered: None,
        default_workspace: Some(default_ws),
        win32: true,
        home_directory: Some(home),
        system_directory: Some(sys),
    };
    let mut made = Vec::new();
    let chosen = prepare_startup_workspace(&options, |path| {
        made.push(path.to_path_buf());
        Ok(())
    });
    assert_eq!(made, [std::path::PathBuf::from(default_ws)], "startup must make the default before accepting it");
    assert_eq!(chosen, WorkspaceResolution { path: Some(default_ws.into()), source: WorkspaceSource::Default });
    let failed = prepare_startup_workspace(&options, |_| Err(std::io::Error::other("offline fixture refusal")));
    assert_eq!(failed, WorkspaceResolution { path: None, source: WorkspaceSource::None });
}

#[test]
fn names_why_for_a_person() {
    // case: names why, for a person
    // Electron: apps/desktop/src/main/a-launch-from-an-agents-settings-folder-is-not-a-workspace.test.ts:45–48.
    let home = r"C:\Users\person";
    assert_eq!(
        not_a_teammate_folder("C:\\Users\\person\\.claude", Some(home), true, None).as_deref(),
        Some(".claude, where the agents keep their own settings")
    );
    assert_eq!(
        not_a_teammate_folder(home, Some(home), true, None).as_deref(),
        Some("your home folder")
    );
}

#[test]
fn launch_folder_that_is_a_project_is_still_the_workspace_and_arg_wins() {
    // case: %s is still the workspace
    // Electron: apps/desktop/src/main/a-launch-from-an-agents-settings-folder-is-not-a-workspace.test.ts:52–59.
    let home = "C:\\Users\\person";
    let install = "C:\\Users\\person\\AppData\\Local\\Programs\\Locust";
    let remembered = "C:\\Users\\person\\Documents\\Codex\\project";
    let default_ws = "C:\\Users\\person\\Documents\\Locust";
    let sys = "C:\\Windows";

    for cwd in [
        "C:\\Users\\person\\Documents\\Codex\\locust",
        "C:\\Users\\person\\.claude-projects",
        "C:\\Users\\person\\work",
        "C:\\Users\\person\\.locust\\compare\\cmp_1-a",
    ] {
        assert_eq!(
            resolve_workspace_path(&ResolveOptions {
                argv: &[],
                cwd,
                install_directory: Some(install),
                remembered: Some(remembered),
                default_workspace: Some(default_ws),
                win32: true,
                home_directory: Some(home),
                system_directory: Some(sys),
            }),
            WorkspaceResolution {
                path: Some(cwd.into()),
                source: WorkspaceSource::LaunchFolder,
            }
        );
    }
}

#[test]
fn an_explicit_folder_argument_still_wins_whatever_it_is() {
    // case: an explicit folder argument still wins, whatever it is
    // Electron: apps/desktop/src/main/a-launch-from-an-agents-settings-folder-is-not-a-workspace.test.ts:61–63.
    let home = r"C:\Users\person";
    let install = r"C:\Users\person\AppData\Local\Programs\Locust";
    let remembered = r"C:\Users\person\Documents\Codex\project";
    let default_ws = r"C:\Users\person\Documents\Locust";
    let sys = r"C:\Windows";
    let argv = vec!["--workspace=C:\\Users\\person\\.claude".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: "C:\\x",
            install_directory: Some(install),
            remembered: Some(remembered),
            default_workspace: Some(default_ws),
            win32: true,
            home_directory: Some(home),
            system_directory: Some(sys),
        }),
        WorkspaceResolution {
            path: Some("C:\\Users\\person\\.claude".into()),
            source: WorkspaceSource::Argument,
        }
    );
}

// ---- a-chosen-agent-settings-folder-is-asked-about.test.ts ----
// case: says which folder it is
// case: asks about home too, and nothing about a project folder (control)
#[test]
fn a_chosen_folder_that_is_no_place_for_teammates_is_named_and_a_project_folder_is_not() {
    let home = "C:\\Users\\person";
    assert_eq!(not_a_teammate_folder(&format!("{home}\\.claude"), Some(home), true, None).as_deref(), Some(".claude, where the agents keep their own settings"));
    assert_eq!(not_a_teammate_folder(home, Some(home), true, None).as_deref(), Some("your home folder"));
    assert_eq!(not_a_teammate_folder(&format!("{home}\\.copilot\\session-state"), Some(home), true, None).as_deref(), Some(".copilot, where the agents keep their own settings"));
    assert_eq!(not_a_teammate_folder(&format!("{home}\\Documents\\shop"), Some(home), true, None), None);
}
// case: is not asked in a Windows dialog by the picker: the first conversation there asks, in the window
// Rust has no picker dialog at all: src/ui/folder_confirmation.rs holds the first send in such a folder and asks in
// the window (names_the_folder_and_why_with_choose_another_folder_first_and_start_here and the tests beside it).

/// Live hour (26 Nov): opened from Finder, the app starts in "/". The remembered folder (Electron's workspace.json) is
/// still the one it opens, because the install folder is the program's own folder, never "/".
#[test]
fn opened_from_finder_the_remembered_folder_is_kept_and_slash_is_never_the_install_folder() {
    let exe = Path::new("/Applications/Locust Native.app/Contents/MacOS/locust-native");
    let install = startup_install_directory(Some(exe));
    assert_eq!(install.as_deref(), Some("/Applications/Locust Native.app/Contents/MacOS"));
    assert_eq!(startup_install_directory(Some(Path::new("/locust-native"))), None);
    let resolved = resolve_workspace_path(&ResolveOptions {
        argv: &["locust-native".to_owned()],
        cwd: "/",
        install_directory: install.as_deref(),
        remembered: Some("/Users/person/work/locust"),
        default_workspace: Some("/Users/person/Documents/Locust"),
        win32: false,
        home_directory: Some("/Users/person"),
        system_directory: None,
    });
    assert_eq!(resolved.path.as_deref(), Some("/Users/person/work/locust"));
    assert_eq!(resolved.source, WorkspaceSource::Remembered);
}

// A late named-project refusal must not undo a newer chooser even when that
// chooser wrote the exact same Electron-shaped JSON. The native lock's
// revision distinguishes the writes, and an interrupted token refuses.
#[test]
fn job218_workspace_receipt_refuses_same_path_reselection_and_damaged_revision() {
    let dir=WorkspaceFixture::new();
    std::fs::create_dir_all(dir.0.join("electron")).unwrap();
    let store=crate::store::Store::new(dir.0.join("native"),dir.0.join("electron")).unwrap();
    let before=dir.0.join("before");
    let selected=dir.0.join("selected");
    crate::native::set_open_folder(&store,&before).unwrap();
    let receipt=crate::native::open_folder_receipt(&store).unwrap();
    let installed=crate::native::set_open_folder_if_receipt(&store,&receipt,&selected).unwrap().unwrap();
    crate::native::set_open_folder(&store,&selected).unwrap();
    assert!(crate::native::set_open_folder_if_receipt(&store,&Some(installed),&before).unwrap().is_none());
    assert_eq!(read_remembered_workspace(&store.root().join("workspace.json")).as_deref(),selected.to_str());
    let receipt=crate::native::open_folder_receipt(&store).unwrap();
    let lock=store.root().join("workspace.json.lock");
    std::fs::write(lock,b"unfinished").unwrap();
    assert!(crate::native::open_folder_receipt(&store).is_err());
    assert!(crate::native::set_open_folder_if_receipt(&store,&receipt,&before).is_err());
    assert_eq!(read_remembered_workspace(&store.root().join("workspace.json")).as_deref(),selected.to_str());

    // The valid nonce can have landed before a failed first write. It
    // must not turn back into an unchosen folder and accept the old None.
    let other=crate::store::Store::new(dir.0.join("other-native"),dir.0.join("electron")).unwrap();
    let absent=crate::native::open_folder_receipt(&other).unwrap();
    assert!(absent.is_none());
    crate::native::set_open_folder(&other,&selected).unwrap();
    std::fs::remove_file(other.root().join("workspace.json")).unwrap();
    assert!(crate::native::open_folder_receipt(&other).is_err());
    assert!(crate::native::set_open_folder_if_receipt(&other,&absent,&before).is_err());
    assert!(!other.root().join("workspace.json").exists());
}

#[test]
fn a_launch_folder_that_is_gone_does_not_replace_the_remembered_one() {
    let argv = vec!["locust".into()];
    assert_eq!(
        resolve_workspace_path(&ResolveOptions {
            argv: &argv,
            cwd: "",
            install_directory: None,
            remembered: Some("/work/shop"),
            default_workspace: None,
            win32: false,
            home_directory: None,
            system_directory: None,
        }),
        WorkspaceResolution { path: Some("/work/shop".into()), source: WorkspaceSource::Remembered }
    );
}

/// Electron index.ts:2016–2019 chooses app.getPath('documents'), not a guessed
/// child of homedir(). Walk the same default creation and refusal road as startup,
/// with a stand-in system answer and without touching the actual user's Documents.
#[test]
fn f2812_windows_uses_the_system_documents_folder_and_never_guesses_after_a_failed_read() {
    let home = r"C:\Users\person";
    let documents = r"D:\Moved documents";
    let expected = r"D:\Moved documents\Locust";
    let argv = vec!["Locust.exe".into()];
    for answer in [Some(documents.to_owned()), None, Some(String::new()), Some("relative".into())] {
        let mut read = 0;
        let default = crate::workspace_launch::startup_default_workspace(true, Some(home), || {
            read += 1;
            answer.clone()
        });
        assert_eq!(read, 1, "Windows asks the system for Documents once");
        let mut created = Vec::new();
        let resolved = prepare_startup_workspace(&ResolveOptions {
            argv: &argv, cwd: home, install_directory: None, remembered: None,
            default_workspace: default.as_deref(), win32: true,
            home_directory: Some(home), system_directory: Some(r"C:\Windows"),
        }, |path| { created.push(path.to_string_lossy().into_owned()); Ok(()) });
        if answer.as_deref() == Some(documents) {
            assert_eq!(resolved, WorkspaceResolution { path: Some(expected.into()), source: WorkspaceSource::Default });
            assert_eq!(created, vec![expected]);
        } else {
            assert_eq!(resolved, WorkspaceResolution { path: None, source: WorkspaceSource::None });
            assert!(created.is_empty(), "an unknown or unusable answer must not create a second Documents folder");
        }
    }
}

#[cfg(not(windows))]
#[test]
fn f2812_non_windows_retains_the_existing_default_and_does_not_ask_the_windows_system() {
    let default = crate::workspace_launch::startup_default_workspace(false, Some("/home/person"), || {
        panic!("the Windows lookup has no caller here")
    });
    let default = default.unwrap();
    let argv = vec!["locust".into()];
    let resolved = resolve_workspace_path(&ResolveOptions {
        argv: &argv, cwd: "/home/person", install_directory: None, remembered: None,
        default_workspace: Some(&default), win32: false,
        home_directory: Some("/home/person"), system_directory: None,
    });
    assert_eq!(resolved, WorkspaceResolution { path: Some("/home/person/Documents/Locust".into()), source: WorkspaceSource::Default });
}
