//! A teammate removed, or its own sign-ins switched off, is signed out of the browser at once (index.ts
//! TEAMMATE_REMOVE_CHANNEL and TEAMMATE_OWN_BROWSER_CHANNEL), with the browser never opened in this run.
use super::*;
use locust_core::browser::Profile;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn state(name: &str) -> (Temp, State) {
    let t = Temp(std::env::temp_dir().join(format!("locust-sign-ins-{name}-{}", locust_core::invariants::unique_nanos())));
    let store = crate::store::Store::new(t.0.join("native"), t.0.join("electron")).unwrap();
    let one = |id: &str, name: &str, own: bool| {
        let mut row = json!({"teammateId": id, "name": name, "hue": "lime", "role": "Custom", "createdAt": "2026-11-12T00:00:00.000Z",
            "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}});
        if own { row["ownBrowser"] = json!(true); }
        row
    };
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "missionOwners": {}, "settings": {},
        "teammates": [one("tm_wren", "Wren", true), one("tm_codec", "Codec", false)]})).unwrap();
    let mut s = State::default();
    s.people_panel.team = people::team(&store).unwrap();
    s.teammates = native::parse_roster(&s.people_panel.team.to_string()).unwrap();
    s.data = Some(store);
    crate::pages::show(&mut s, crate::pages::Page::Team);
    (t, s)
}

fn forgotten(s: &State) -> Vec<Profile> {
    crate::invariants::lock(&s.browser.host).forgotten.clone()
}

fn remove(s: &mut State, id: &str) {
    s.people_panel.roster_now = Some("2026-12-22T12:00:00Z".parse().unwrap());
    s.people_panel.roster_press_ms = 500;
    s.people_panel.removing = Some(id.into());
    s.people_panel.removing_at = Some(RosterPress::Fixture(0));
    confirm_team_removal(s, id, &Tx::default());
    wait_for_remove_test(s);
    assert_eq!(s.people_panel.error, "");
    assert!(!team_has(s, id), "{id} is gone");
}

#[test]
fn removing_a_teammate_clears_its_own_sign_ins() {
    let (_t, mut s) = state("remove");
    remove(&mut s, "tm_codec");
    assert!(forgotten(&s).is_empty(), "one that shared the browser had none of its own");
    remove(&mut s, "tm_wren");
    assert_eq!(forgotten(&s), [Profile(Some("tm_wren".into()))]);
    assert!(!crate::invariants::lock(&s.browser.host).namespace.is_empty(), "the host knows which data folder's store to clear");
}

#[test]
fn switching_own_sign_ins_off_clears_them_and_on_does_not() {
    let (_t, mut s) = state("switch");
    set_own_browser(&mut s, "tm_codec", true);
    assert_eq!(s.people_panel.error, "");
    assert!(forgotten(&s).is_empty());
    set_own_browser(&mut s, "tm_wren", false);
    assert_eq!(s.people_panel.error, "");
    assert_eq!(forgotten(&s), [Profile(Some("tm_wren".into()))]);
}
