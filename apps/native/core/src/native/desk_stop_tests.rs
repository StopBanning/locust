use super::*;

#[test]
fn job219_exact_stop_never_takes_the_new_flag_that_an_old_run_id_aliases() {
    let _guard = hooks::no_saved_rules();
    let old = new_id(); let newer = new_id(); let other = new_id();
    let mate = nobody(Some("codex".into()), None);
    let folder = store().unwrap().root().to_owned();
    let current = Arc::new(AtomicBool::new(false)); let unrelated = Arc::new(AtomicBool::new(false));
    let _current = register_turn(&newer,&old,&mate,&folder,"codex",None,None,None,&current,None,false,None).unwrap();
    let _other = register_turn(&other,&other,&mate,&folder,"codex",None,None,None,&unrelated,None,false,None).unwrap();
    assert!(owns(&old),"the alias is real");
    let invoke = |mission:&str| crate::desk_actions::answer(&store().unwrap(),None,&crate::engine_api::InProcess,
        crate::desk_actions::STOP,&[crate::desk_host::DeskValue::Json(json!({"runId":format!("run_{mission}")}))]).unwrap().to_json_lossy();
    assert_eq!(invoke(&old)["error"]["code"],"RUN_NOT_ACTIVE");
    assert!(!current.load(Ordering::Acquire));
    assert_eq!(invoke(&newer)["data"]["state"],"cancellation-requested");
    assert!(current.load(Ordering::Acquire));
    assert!(!unrelated.load(Ordering::Acquire));
}

/// One conversation has several turns and may be named by any of them: a start by its first turn's name and a start by
/// its newest one's are starts in the same conversation, in either order.
#[test]
fn two_starts_that_name_one_conversation_differently_never_both_run() {
    let _guard = hooks::no_saved_rules();
    let mate = nobody(Some("codex".into()), None);
    let folder = store().unwrap().root().to_owned();
    let start = |anchor: &str, tip: &str| {
        register_turn(&new_id(), anchor, &mate, &folder, "codex", None, None, None, &Arc::new(AtomicBool::new(false)), None, false, Some(tip))
    };
    let (first, middle, newest) = (new_id(), new_id(), new_id());
    for (one, other) in [(&first, &newest), (&newest, &first), (&first, &middle)] {
        let running = start(one, &newest).unwrap();
        let why = start(other, &newest).err().expect("both ran");
        assert!(why.contains("already running"), "{why}");
        drop(running);
        drop(start(other, &newest).unwrap());
    }
}
