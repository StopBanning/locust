use super::*;
use std::{fs,sync::atomic::{AtomicU64,Ordering}};
static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
#[test]
fn job249_windows_saved_bytes_with_a_lost_confirmation_are_not_a_refusal(){
    let root=PathBuf::from(std::env::var_os("LOCUST_TEST_ROOT").expect("isolated runner"));
    let f=Fixture(root.join(format!("windows-save-receipt-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed))));
    fs::create_dir(&f.0).unwrap();
    let store=Store::with_codex(f.0.join("native"),f.0.join("electron"),vec![]).unwrap();
    store.save_json("index.json",&serde_json::json!({"fixture":"before"})).unwrap();
    let expected=serde_json::json!({"fixture":"after"});
    let path=store.root().join("index.json");
    let seen=std::rc::Rc::new(std::cell::Cell::new(0));
    let called=seen.clone();let observe=path.clone();let published=expected.clone();
    after_published_for_test(move||{
        called.set(called.get()+1);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(observe).unwrap()).unwrap(),published);
        Err(io::Error::other("Nothing was changed."))
    });
    let error=store.save_json("index.json",&expected).unwrap_err();
    assert_eq!(error,"The data replacement could not be confirmed. Nothing was retried.");
    assert_eq!(seen.get(),1);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap(),expected);
    assert_eq!(fs::read_dir(store.root()).unwrap().count(),1);
}
