use super::*;
use serde_json::json;

#[test]
fn account_and_key_summaries_drop_server_only_metadata() {
    let profile: Profile = serde_json::from_value(json!({
        "user": {"id": 1, "username": "Example", "balance": "1234.56"},
        "routing": {"status": "ready", "policy": "private-policy", "group_id": 42, "group_platform": "private-platform"},
        "launcher_key": null
    })).unwrap();
    let public = serde_json::to_value(profile).unwrap();
    assert_eq!(public["user"]["username"], "Example");
    assert!(public["user"].get("balance").is_none());
    assert_eq!(public["routing"]["status"], "ready");
    for field in ["policy", "group_id", "group_platform"] {
        assert!(public["routing"].get(field).is_none());
    }
    let key: KeySelectSummary = serde_json::from_value(json!({
        "id": 1, "status": "active", "purpose": "api", "is_hidden": false,
        "group": {"id": 42, "name": "private-routing"}
    }))
    .unwrap();
    assert!(crate::key_selection::validate("codex", &key).is_ok());
    assert!(serde_json::to_value(key).unwrap().get("group").is_none());
}
