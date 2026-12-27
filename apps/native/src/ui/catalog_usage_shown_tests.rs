//! antigravity-usage-does-not-hold-the-models.test.ts, as the window shows it: the model catalog's Antigravity reading
//! (kept by the catalog, a late one too, in `antigravity_usage::usage_cache`) is drawn in the usage dialog's Limits
//! beside the receipts' readings, as App.tsx's `adoptCatalogUsage` hands it to UsageDialog.tsx -- though no turn of
//! Antigravity's ever reported it.
use super::*;
use rune::{Env, Runtime};

/// The catalog keeps one reading for the whole program, so in one test program these take turns: the reading one of them
/// stores was answered at once to the other, whose catalog must find nothing kept.
static ONE_READING: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Dirs(std::path::PathBuf);

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn opened() -> (Dirs, Vec<String>) {
    let root = std::env::temp_dir().join(format!("locust-catalog-usage-{}", std::process::id()));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    super::usage_panel::open(&mut s);
    let mut rt = Runtime::new(s, |s, _| super::usage_panel::view(s, &Palette::new(true)), (900.0, 3000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let stop = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while rt.state.usage_panel.loading {
        assert!(std::time::Instant::now() < stop, "the usage read did not settle");
        rt.update(|s, _| { super::usage_panel::poll(s); });
        rt.frame(0.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let said = rt.elements().into_iter().filter_map(|e| e.text).collect();
    (Dirs(root), said)
}

#[test]
fn the_usage_dialog_shows_the_catalogs_antigravity_reading() {
    let _turn = crate::invariants::lock(&ONE_READING);
    // Electron's reading, as the catalog keeps it once `agy /usage` answered (model-catalog.ts: `· as of` the read).
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    locust_core::antigravity_usage::store_cached_usage_text(format!("Gemini: weekly window 67% left \u{b7} as of {at}"));
    let (_dirs, said) = opened();
    // UsageDialog.tsx:142–169 separates the runtime display name, the window name and its left figure.
    assert!(said.iter().any(|t| t == "Antigravity"), "{said:?}");
    assert!(
        said.windows(2).any(|parts| parts == ["Gemini: weekly window", "67% left"])
            && said.iter().any(|t| t.starts_with("Read from your account at ")),
        "the catalog's reading is not in the Limits: {said:?}"
    );
    assert!(!said.iter().any(|t| t == locust_core::usage::USAGE_LIMITS_EMPTY), "{said:?}");
}

// The catalog has already answered with no Antigravity usage. The fake is
// held until the real open panel rests, then the late answer should wake it
// through the window's usual setup (model-catalog.ts:642, index.ts:3367).
#[test]
fn job231_a_late_antigravity_answer_wakes_the_open_usage_dialog_without_a_press() {
    let _turn = crate::invariants::lock(&ONE_READING);
    use locust_core::antigravity_usage::{AgyFound, UsageExecSpec, catalog_reading, late_usage_revision, usage_cache};
    use std::time::{Duration, Instant};
    let root = std::env::temp_dir().join(format!("locust-late-usage-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let _dirs = Dirs(root.clone());
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
    *crate::invariants::lock(usage_cache()) = None;
    let (wake, woke) = std::sync::mpsc::channel();
    let mut s = State { demo: true, ..State::default() };
    crate::setup_presentation(&mut s, std::sync::Arc::new(move || { let _ = wake.send(()); }), false);
    s.data = Some(store);
    super::usage_panel::open(&mut s);
    let mut rt = Box::new(Runtime::new(s, |s, _| super::usage_panel::view(s, &Palette::new(true)), (900.0, 3000.0), Env::new(true, 1.0)));
    rt.poll = Some(|s, _, _| super::usage_panel::poll(s) | super::agent_card_ui::poll(s));
    rt.frame(0.0);
    let until = Instant::now() + Duration::from_secs(30);
    while rt.state.usage_panel.loading {
        assert!(Instant::now() < until, "the usage read never answered");
        let _ = woke.recv_timeout(Duration::from_millis(15));
        rt.frame(0.0);
    }
    while woke.try_recv().is_ok() {}
    let words = |rt: &Runtime<State>| rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>();
    assert!(!words(&rt).iter().any(|word| word == "67% left"));
    let before = late_usage_revision();
    let found = AgyFound {
        command_name: "agy".into(), ready: true,
        spec: UsageExecSpec { executable_path: "made-up-agy".into(), prefix_args: Vec::new(), env: Default::default() },
        version: locust_core::runtime::version::parse("1.1.11"),
    };
    let (release, held) = std::sync::mpsc::channel::<()>();
    let early = catalog_reading(usage_cache(), Some(&found), Duration::ZERO, move |_, _, _| {
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        Some(serde_json::json!({"status":"SUCCESS","num_turns":0,"command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"weekly","remaining_fraction":0.67,"reset_time":"2099-10-10T20:49:36Z"}]}]}}}).to_string())
    });
    assert!(early.is_none(), "the catalog did not wait for the held usage");
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        woke.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("the late usage receipt wakes the resting window");
        rt.frame(0.0);
        if late_usage_revision() != before && words(&rt).iter().any(|word| word == "67% left") { break; }
        assert!(Instant::now() < deadline, "the wake did not reveal the real reading");
    }
    assert!(rt.state.usage_readings.get("antigravity").is_some_and(|said| said.contains("67% left")),
        "the agent card gets this same held reading");
    let settled = late_usage_revision();
    rt.frame(0.0);
    assert_eq!(late_usage_revision(), settled, "no new probe or timer");
}
