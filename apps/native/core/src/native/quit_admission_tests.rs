use super::*;

#[test]
fn job224_shutdown_does_not_admit_a_start_after_its_final_read(){
    // A real gate transition, not a wall-clock wait. The start's request
    // already crossed the outer shutdown check before quit was asked.
    let _hook=hooks::no_saved_rules();
    let pending=StartingTurn::begin().unwrap();
    assert!(running_ids().is_empty());
    assert_eq!(running_for_quit(),Err(QUIT_ADMISSION_UNKNOWN.into()));
    assert_eq!(crate::engine_process::answer_chat_loopback(&serde_json::json!({"op":"quit-running"}))["error"],QUIT_ADMISSION_UNKNOWN);
    // Explicit quit may proceed after the person sees the unknown answer.
    // Its stop set is empty. A slow admission must not register behind it.
    shutdown_in_background_for(Duration::from_secs(1));
    let flag=Arc::new(AtomicBool::new(false));
    let result=register_turn("m_quit_late","m_quit_late",&nobody(None,None),Path::new("."),"codex",None,None,None,&flag,None,false,None);
    assert!(matches!(result,Err(why) if why==SHUTTING_DOWN));
    drop(pending);
    assert!(running_ids().is_empty());
    assert!(matches!(StartingTurn::begin(),Err(why) if why==SHUTTING_DOWN));
    wait_for_shutdown();
}

#[test]
fn job224_admission_read_recovers_when_a_refusal_or_panic_releases_a_start(){
    let _hook=hooks::no_saved_rules();
    let first=StartingTurn::begin().unwrap();
    let second=StartingTurn::begin().unwrap();
    drop(first);
    assert_eq!(running_for_quit(),Err(QUIT_ADMISSION_UNKNOWN.into()));
    let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let _second=second;
        panic!("fixture admission panicked");
    }));
    assert_eq!(result.unwrap_err().downcast_ref::<&str>(),Some(&"fixture admission panicked"));
    assert_eq!(running_for_quit(),Ok(vec![]));
}
