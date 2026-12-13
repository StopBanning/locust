//! Electron main/a-team-template-makes-ordinary-teammates.test.ts.
use super::*;
use serde_json::{Value, json};

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn scratch_team() -> (Fixture, store::Store) {
    let root = std::env::temp_dir().join(format!("locust-job126-team-{}", native::uuid_v4().unwrap()));
    let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
    (Fixture(root), store)
}

// apps/desktop/src/main/a-team-template-makes-ordinary-teammates.test.ts:25
// case: are three teams of three, each with names and colours of its own
#[test]
fn electron_team_templates_have_unique_members_hues_and_valid_bots() {
    use std::collections::HashSet;
    assert_eq!(TEAM_TEMPLATES.each_ref().map(|t| t.template_id), ["software", "money", "writing"]);
    for template in &TEAM_TEMPLATES {
        let mates = template.teammates;
        assert_eq!(mates.len(), 3);
        assert_eq!(mates.iter().map(|mate| mate.name.to_lowercase()).collect::<HashSet<_>>().len(), 3);
        assert_eq!(mates.iter().map(|mate| mate.hue).collect::<HashSet<_>>().len(), 3);
        for mate in mates {
            let bot = template_avatar(template.template_id, mate).bot.expect("the template member owns its face");
            assert_eq!(bot.shape, mate.bot.0);
            assert!(locust_core::bot_spec::is_valid_bot_shape(&bot.shape));
            let expected_face = locust_core::bot_spec::BotFace::from_str(mate.bot.1).expect("a supported bot face");
            assert_eq!(bot.face, expected_face);
            if mate.role == "Custom" {
                assert!(mate.role_title.is_some_and(|title| !title.is_empty()));
            } else {
                assert!(mate.role_title.is_none());
            }
            assert_eq!(mate.starters.len(), 3);
            assert_eq!(mate.starters.iter().collect::<HashSet<_>>().len(), 3);
            assert!(mate.starters.iter().all(|text| text.encode_utf16().count() <= 300));
        }
    }
}

// apps/desktop/src/main/a-team-template-makes-ordinary-teammates.test.ts:43
// case: each makes three teammates the store accepts, with the faces the cards showed
#[test]
fn electron_team_templates_save_the_shown_faces_and_unrouted_starters() {
    for template in &TEAM_TEMPLATES {
        let (_dir, store) = scratch_team();
        let receipt = make_template(&store, template, &people::save_teammate);
        assert_eq!(receipt.problem, None, "every template member saves through the production store");
        let team = people::team(&store).unwrap();
        let rows = team["teammates"].as_array().unwrap();
        let names: Vec<_> = rows.iter().map(|mate| mate["name"].as_str().unwrap()).collect();
        assert_eq!(names, template.teammates.iter().map(|mate| mate.name).collect::<Vec<_>>());
        for (row, mate) in rows.iter().zip(template.teammates) {
            let drawn = template_avatar(template.template_id, mate);
            assert_eq!(row["avatar"]["bot"], locust_core::look_picker::avatar_json(&drawn)["bot"]);
            assert!(row.get("route").is_none(), "the card does not pick a route for the teammate");
            assert_eq!(row["starters"], json!(mate.starters));
            assert_eq!(row["hue"], mate.hue);
            assert_eq!(row["role"], mate.role);
        }
    }
}

// apps/desktop/src/main/a-team-template-makes-ordinary-teammates.test.ts:59
// case: keep a teammate's first messages through an edit, and refuse a list that is not one (0.359)
#[test]
fn electron_team_template_rename_keeps_starters_and_rejects_each_invalid_list() {
    let (_dir, store) = scratch_team();
    let template = &TEAM_TEMPLATES[1];
    let mate = &template.teammates[0];
    let receipt = make_template(&store, template, &people::save_teammate);
    assert_eq!(receipt.problem, None);
    let made = people::team(&store).unwrap()["teammates"][0].clone();
    let mut edit = json!({
        "teammateId": made["teammateId"],
        "name": "Sable Two",
        "hue": made["hue"],
        "role": made["role"],
        "avatar": made["avatar"],
    });
    if let Some(title) = made.get("roleTitle") {
        edit["roleTitle"] = title.clone();
    }
    people::save_teammate(&store, edit).unwrap();
    let changed = people::team(&store).unwrap();
    assert_eq!(changed["teammates"][0]["name"], "Sable Two");
    assert_eq!(changed["teammates"][0]["starters"], json!(mate.starters));
    let bad: [Value; 6] = [json!([]), json!(["one", ""]), json!(["x".repeat(301)]),
        json!(["a", "b", "c", "d", "e"]), json!("one line"), json!([7])];
    for starters in bad {
        let failure = people::save_teammate(&store, json!({
            "name": "Nope", "hue": "lime", "role": "Custom", "roleTitle": "Writer", "starters": starters,
        })).unwrap_err();
        assert_eq!(failure, "Teammate starters are invalid");
        assert_eq!(people::team(&store).unwrap(), changed);
    }
}
