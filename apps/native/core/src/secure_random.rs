//! Fallible OS entropy for the old device-path callers. Failure is a refusal, never
//! a buffer of zeros masquerading as a key. No device path is platform-assumed.
pub const UNAVAILABLE: &str = "Locust could not get secure random bytes.";

pub fn fill(dest: &mut [u8]) -> std::io::Result<()> {
    #[cfg(test)]
    if FAILED.with(|f| f.get()) {
        return Err(std::io::Error::other(UNAVAILABLE));
    }
    getrandom::fill(dest).map_err(|_| std::io::Error::other(UNAVAILABLE))
}

/// Same uniform eight-digit space as Electron's crypto.randomInt(0,
/// 100_000_000). A high sample is discarded, never a source error.
pub(crate) fn eight_digits() -> std::io::Result<String> {
    eight_digits_from(|| {
        let mut bytes = [0u8;4];
        fill(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    })
}

fn eight_digits_from(mut read: impl FnMut() -> std::io::Result<u32>) -> std::io::Result<String> {
    const N: u64 = 100_000_000;
    const CUT: u64 = (u32::MAX as u64 + 1) / N * N;
    loop {
        let n = u64::from(read()?);
        if n < CUT { return Ok(format!("{:08}", n % N)); }
    }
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
        let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        scan(&core.join("src"));
        scan(&core.parent().unwrap().join("src"));
    }

    #[test]
    fn job249_c0_decimal_code_rejects_biased_range_but_not_a_real_zero() {
        let mut samples = [u32::MAX, 0].into_iter();
        assert_eq!(super::eight_digits_from(|| Ok(samples.next().expect("two draws"))).unwrap(), "00000000");
        assert!(samples.next().is_none(), "the high biased sample must be discarded");
        let mut calls = 0;
        let err = super::eight_digits_from(|| {
            calls += 1;
            Err(std::io::Error::other(super::UNAVAILABLE))
        }).unwrap_err();
        assert_eq!(calls, 1, "no retry on an entropy error");
        assert_eq!(err.to_string(), super::UNAVAILABLE);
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
