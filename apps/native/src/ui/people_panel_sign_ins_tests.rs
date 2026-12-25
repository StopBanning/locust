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

/// Its conversations stop being its own at once, before the next look at the records on disk.
#[test]
fn removing_a_teammate_lets_go_of_only_its_own_conversations() {
    let (_t, mut s) = state("owners");
    let owned = |rows: &[(&str, &str)]| rows.iter().map(|(run, mate)| ((*run).to_owned(), (*mate).to_owned())).collect::<std::collections::HashMap<_, _>>();
    s.mission_owners = owned(&[("m_1", "tm_codec"), ("m_2", "tm_wren"), ("m_3", "tm_codec")]);
    remove(&mut s, "tm_codec");
    assert_eq!(s.mission_owners, owned(&[("m_2", "tm_wren")]));
}

/// The removal's own reading of the team is older than a change that landed while it ran: only the removed one goes.
#[test]
fn a_removal_never_puts_an_older_team_over_a_newer_one() {
    let (_t, mut s) = state("newer");
    request_remove(&mut s, "tm_codec");
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while s.people_panel.remove_action.as_ref().unwrap().job.is_pending() {
        assert!(std::time::Instant::now() < until, "the removal never answered");
        std::thread::yield_now();
    }
    let mut newer = s.people_panel.team.clone();
    newer["teammates"][0]["name"] = json!("Wren the Second");
    let members = native::parse_roster(&newer.to_string()).unwrap();
    crate::apply_team_loaded(&mut s, members, newer);
    s.people_panel.team_revision = s.people_panel.team_revision.wrapping_add(1);
    wait_for_remove_test(&mut s);
    assert_eq!(s.teammates.iter().map(|mate| mate.name.as_str()).collect::<Vec<_>>(), ["Wren the Second"]);
    assert_eq!(s.people_panel.team["teammates"][0]["name"], "Wren the Second");
}

/// A refused removal says why where it was asked: on the Team page, else in the status line under the sidebar's menu.
#[test]
fn a_refused_removal_says_why_where_it_was_asked_and_nowhere_else() {
    for page in [crate::pages::Page::Team, crate::pages::Page::Home] {
        let (_t, mut s) = state("refused");
        crate::pages::show(&mut s, page);
        std::fs::write(s.data.as_ref().unwrap().root().join("teammates.json"), "{ cut short").unwrap();
        s.status = "Ready".into();
        request_remove(&mut s, "tm_codec");
        wait_for_remove_test(&mut s);
        let why = people::team(s.data.as_ref().unwrap()).unwrap_err();
        let on_team = page == crate::pages::Page::Team;
        assert_eq!(s.people_panel.error, if on_team { why.as_str() } else { "" });
        assert_eq!(s.status, if on_team { "Ready" } else { why.as_str() });
        assert!(on_team || s.status_tone == StatusTone::Amber);
        let drawn = s.people_panel.team["teammates"].as_array().unwrap();
        assert!(drawn.iter().any(|mate| mate["teammateId"] == "tm_codec") && s.teammates.iter().any(|mate| mate.id == "tm_codec"), "a refused removal takes nobody off the roster");
    }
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
