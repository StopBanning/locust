//! The one operating-system entropy boundary. Failure is a refusal, never
//! a buffer of zeros masquerading as a key. No device path is platform-assumed.
pub const UNAVAILABLE: &str = "Locust could not get secure random bytes.";

pub fn fill(dest: &mut [u8]) -> std::io::Result<()> {
    #[cfg(test)]
    if FAILED.with(|f| f.get()) {
        return Err(std::io::Error::other(UNAVAILABLE));
    }
    getrandom::fill(dest).map_err(|_| std::io::Error::other(UNAVAILABLE))
}

#[cfg(test)]
thread_local! {
    static FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Fail entropy in this test's synchronous call only. A panic also restores
/// the old setting; other tests and threads continue using the OS.
#[cfg(test)]
pub(crate) fn failing<T>(call: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) { FAILED.with(|f| f.set(self.0)); }
    }
    let _reset = Reset(FAILED.with(|f| f.replace(true)));
    call()
}

#[cfg(test)]
mod tests {
    #[test]
    fn job249_c0_no_production_device_path_for_entropy() {
        fn scan(dir: &std::path::Path) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() { scan(&p); }
                else if p.extension().is_some_and(|e| e == "rs") {
                    let source = std::fs::read_to_string(&p).unwrap();
                    assert!(!source.contains(concat!("/dev/", "urandom")), "OS entropy device assumption: {}", p.file_name().unwrap().to_string_lossy());
                }
            }
        }
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    }

    #[test]
    fn job249_c0_failure_is_scoped_to_this_thread_and_restored() {
        super::failing(|| {
            assert_eq!(super::fill(&mut [0; 16]).unwrap_err().to_string(), super::UNAVAILABLE);
            std::thread::spawn(|| super::fill(&mut [0; 16]).unwrap()).join().unwrap();
        });
        super::fill(&mut [0; 16]).unwrap();
    }
}

#[cfg(test)]
#[test]
fn job249_c0_native_uuid_refuses_a_store_write_before_any_new_file() {
    let root = std::env::temp_dir().join(format!("locust-rng-store-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let name = "groups.json";
    store.save_json(name, &serde_json::json!({"schemaVersion":1,"groups":[]})).unwrap();
    let before = std::fs::read(store.root().join(name)).unwrap();
    let files = || {
        let mut names: Vec<_> = std::fs::read_dir(store.root()).unwrap().map(|r| r.unwrap().file_name()).collect();
        names.sort(); names
    };
    let old_files = files();
    let failed = failing(|| store.save_json(name, &serde_json::json!({"schemaVersion":1,"groups":[{"name":"Differing"}]})));
    assert_eq!(failed.unwrap_err(), UNAVAILABLE);
    assert_eq!(std::fs::read(store.root().join(name)).unwrap(), before);
    assert_eq!(files(), old_files);
    let _ = std::fs::remove_dir_all(root);
}
