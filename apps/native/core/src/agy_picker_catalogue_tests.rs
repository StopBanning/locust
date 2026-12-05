//! Window discovery must not use the compact public MCP discovery document.
use super::*;

fn fixture() -> Fake {
    let listed = crate::models::parse_agy_model_list(concat!(
        "gemini-3.8-flash-high\tGemini 3.8 Flash (High)\n",
        "gemini-3.8-flash-low\tGemini 3.8 Flash (Low)\n",
        "gemini-3.8-flash-medium\tGemini 3.8 Flash (Medium)\n",
        "gemini-pro-orchestrator-neon\tGemini Pro (Orchestrator, Neon)\n",
    )).unwrap();
    Fake { model_list: Some(crate::models::antigravity_models_from(Some(&listed))), ..Fake::default() }
}

// case: reads agy models as printed
#[test]
fn a_chat_without_a_teammate_gets_the_three_named_antigravity_levels() {
    let wire = crate::door::list_models_for_picker(fixture(), None).unwrap();
    let groups = crate::engine::parse_models(&wire).unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].runtime, "antigravity");
    let model = &groups[0].models[0];
    assert_eq!((&model.id[..], &model.name[..]), ("gemini-3.8-flash", "Gemini 3.8 Flash"));
    assert_eq!(model.efforts, ["low","medium","high"]);
    assert!(groups[0].models[1].efforts.is_empty());
}

#[test]
fn the_same_catalogue_still_has_electrons_short_mcp_discovery_reply() {
    let reply = Tools::new(fixture()).call("list_models", &json!({}));
    assert_eq!(super::reply(&reply), json!([{"runtime":"antigravity","models":[
        {"id":"gemini-3.8-flash","name":"Gemini 3.8 Flash"},
        {"id":"gemini-pro-orchestrator-neon","name":"Gemini Pro (Orchestrator, Neon)"}
    ]}]));
}
