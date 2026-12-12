//! Job 123 parity for a-team-without-a-coder-gets-its-own-starters.
use super::*;
use serde_json::json;

fn team_of(id: &str) -> Vec<(String, String)> {
    template_by_id(id).unwrap().teammates.iter()
        .map(|mate| (mate.name.to_ascii_lowercase(), mate.role_title.unwrap_or(mate.role).to_owned()))
        .collect()
}
fn team_starters(id: &str) -> Vec<Starter> {
    let team = team_of(id);
    starters_for_roles(&team.iter().map(|(_, role)| role.as_str()).collect::<Vec<_>>())
}
fn labels(starters: &[Starter]) -> Vec<&str> {
    starters.iter().map(|row| row.label).collect()
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:21–25
// case: stay the coder’s four with nobody on the team yet, and for a team with a coder
#[test]
fn no_team_and_a_coder_both_get_the_default_rows() {
    assert_eq!(starters_for_roles(&[]), coder_starters());
    assert_eq!(team_starters("software"), coder_starters());
    assert_eq!(starters_for_roles(&["Research & Briefs","Code & Migrations"]), coder_starters());
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:27–29
// case: give Research & money a row for each teammate’s work, then Plan before making
#[test]
fn money_team_gets_its_own_rows_in_roster_order() {
    assert_eq!(labels(&team_starters("money")), ["Research a question","Work out the numbers","Ask the whole team","Plan before making"]);
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:31–33
// case: give Write & design rows by the titles on their custom roles
#[test]
fn writing_team_uses_custom_titles() {
    assert_eq!(labels(&team_starters("writing")), ["Write a first draft","Make a design","Edit for clarity","Plan before making"]);
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:35–39
// case: offer each role once, three at most, and keep the four when no role says anything that fits
#[test]
fn rows_deduplicate_cap_and_fall_back_for_unknown_roles() {
    assert_eq!(labels(&starters_for_roles(&["Research & Briefs","Research & Briefs"])), ["Research a question","Plan before making"]);
    assert_eq!(labels(&starters_for_roles(&["Writer","Designer","Editor","Research & Briefs"])),
        ["Write a first draft","Make a design","Edit for clarity","Plan before making"]);
    assert_eq!(starters_for_roles(&["Custom","Astronaut"]), coder_starters());
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:41–47
// case: plan without changing anything, and compare answers rather than copies
#[test]
fn role_starters_compare_words_and_keep_plan_mode() {
    for row in team_starters("money") {
        assert!(!row.compare_changes);
        assert!(row.prompt.len() > 20);
    }
    let writing = team_starters("writing");
    let plan = writing.last().unwrap();
    assert_eq!(plan.id, "plan-make");
    assert_eq!(plan.mode, Some("plan"));
    assert!(plan.prompt.starts_with("Change nothing yet"));
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:51–56
// case: goes to the teammate with that role, and Plan before making to the chief of staff
#[test]
fn role_matches_and_plan_goes_to_the_chief_of_staff() {
    let team = team_of("money");
    assert_eq!(teammate_for_starter("role:Research & Briefs", &team).as_deref(), Some("sable"));
    assert_eq!(teammate_for_starter("role:Data & Reporting", &team).as_deref(), Some("penny"));
    assert_eq!(teammate_for_starter("plan-make", &team).as_deref(), Some("rook"));
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:58–63
// case: goes by a custom role’s title, and Plan before making to the first teammate when there is no chief of staff
#[test]
fn custom_title_routes_and_plan_falls_back_to_first_mate() {
    let team = team_of("writing");
    assert_eq!(teammate_for_starter("role:Designer", &team).as_deref(), Some("iris"));
    assert_eq!(teammate_for_starter("plan-make", &team).as_deref(), Some("quill"));
    assert!(teammate_for_starter("role:Astronaut", &team).is_none());
}

// apps/desktop/src/renderer/src/a-team-without-a-coder-gets-its-own-starters.test.tsx:67–73
// case: draws the rows it is given, and Home gives it the team’s
#[test]
fn mounted_home_uses_roster_roles_not_the_coder_default() {
    let mut s = crate::State::default();
    crate::home_panel::home_reference_scene(&mut s);
    let roster: Vec<_> = template_by_id("money").unwrap().teammates.iter().map(|mate| json!({
        "teammateId":mate.name.to_ascii_lowercase(),"name":mate.name,"role":mate.role,"roleTitle":mate.role_title,
        "hue":mate.hue,"createdAt":"2026-10-04T00:00:00.000Z","route":{"runtime":"codex","model":"gpt-5","mode":"ask"}
    })).collect();
    s.teammates = locust_core::native::parse_roster(&json!({"schemaVersion":1,"teammates":roster}).to_string()).unwrap();
    s.selected = 0;
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let root = rt.elements();
    let words: Vec<_> = root.iter().filter_map(|row|
        row.key.as_ref().filter(|key| key.starts_with("home-start-button-")).and(row.label.as_deref())).collect();
    assert_eq!(words, ["Research a question","Work out the numbers","Ask the whole team","Plan before making"], "Home must pass the live roster to its starter shelf");
}
