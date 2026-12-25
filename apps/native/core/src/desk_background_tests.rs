use super::*;

// index.ts:6085–6089 and shared/background.ts:14–29: no folder or
// session id in the public reply, even when every optional field exists.
#[test]
fn job219_background_public_receipt_has_only_the_window_fields() {
    let run=BackgroundRun{account:Some("account_fixture".into()),id:"ad39859a".into(),session_id:Some("private session".into()),
        folder:"/fixture/private".into(),prompt:"A question".into(),started_at:"2026-01-01T00:00:00Z".into(),
        conversation:Some("m_conversation".into()),teammate_id:Some("t_fixture".into()),model:Some("fixture".into()),
        state:BackgroundState::Blocked,waiting_for:Some("permission".into()),name:Some("A look".into()),
        brought_in:Some("m_returned".into()),not_brought_in:Some("fixture reason".into())};
    assert_eq!(run.public_json(),json!({"account":"account_fixture","id":"ad39859a","prompt":"A question","startedAt":"2026-01-01T00:00:00Z",
        "state":"blocked","waitingFor":"permission","name":"A look","teammateId":"t_fixture","model":"fixture",
        "conversation":"m_conversation","broughtIn":"m_returned","notBroughtIn":"fixture reason"}));
}

#[test]
fn job219_background_desk_checks_refuse_an_unreadable_saved_list() {
    let root=std::env::temp_dir().join(format!("locust-desk-bg-{}",crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("native")).unwrap();std::fs::create_dir_all(root.join("electron")).unwrap();
    struct Temp(PathBuf);impl Drop for Temp{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    let _temp=Temp(root.clone());let store=crate::store::Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    assert!(check_desk_receipt(&store).is_ok());
    let path=crate::native::background_runs_path(&store);std::fs::write(&path,"[]").unwrap();assert!(check_desk_receipt(&store).is_ok());
    std::fs::write(&path,"{broken").unwrap();assert!(check_desk_receipt(&store).is_err());
    std::fs::write(&path,"[{}]").unwrap();assert!(check_desk_receipt(&store).is_err());
}
