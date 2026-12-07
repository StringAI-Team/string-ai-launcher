use std::path::Path;

use serde_json::{Map, Value};

use super::{ClientState, first_secret, mask_key, read_json_object};
use crate::error::{LauncherError, Result};
use crate::settings;

fn merge(mut root: Map<String, Value>, base_url: &str, key: &str) -> Result<Map<String, Value>> {
    let env = root
        .entry("env".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let env = env
        .as_object_mut()
        .ok_or_else(|| LauncherError::Json("Claude env must be an object".to_string()))?;
    for key in [
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
        "CLAUDE_CODE_USE_ANTHROPIC_AWS",
    ] {
        if env
            .get(key)
            .is_some_and(|value| value.as_str() == Some("1") || value.as_bool() == Some(true))
        {
            return Err(LauncherError::Connection("CONNECTION_CONFIG"));
        }
    }
    env.remove("ANTHROPIC_API_KEY");
    env.insert(
        "ANTHROPIC_BASE_URL".to_string(),
        Value::String(base_url.to_string()),
    );
    env.insert(
        "ANTHROPIC_AUTH_TOKEN".to_string(),
        Value::String(key.to_string()),
    );
    Ok(root)
}

pub(super) fn apply(path: &Path, base_url: &str, key: &str) -> Result<()> {
    let root = merge(read_json_object(path)?, base_url, key)?;
    let mut data = serde_json::to_vec_pretty(&root)?;
    data.push(b'\n');
    settings::atomic_write(path, &data)
}

pub(super) fn credentials(path: &Path, base_url: &str) -> Result<String> {
    let root = read_json_object(path)?;
    let env = root.get("env");
    let url = env
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let key = first_secret(env, &["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"]);
    if url.trim_end_matches('/') != base_url || key.is_empty() {
        return Err(LauncherError::Connection("CONNECTION_CONFIG"));
    }
    Ok(key.to_string())
}

pub(super) fn status(path: &Path, base_url: &str) -> ClientState {
    match credentials(path, base_url) {
        Ok(key) => ClientState {
            configured: true,
            key_preview: mask_key(&key),
            foreign_url: false,
        },
        Err(_) => ClientState::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn merge_preserves_permissions_hooks_and_unrelated_environment() {
        let root = json!({"permissions":{"defaultMode":"default"},"hooks":{"existing":true},"env":{"KEEP":"value","ANTHROPIC_API_KEY":"old"}}).as_object().unwrap().clone();
        let result = Value::Object(merge(root, "https://www.string.ink", "test-key").unwrap());
        assert_eq!(result["env"]["KEEP"], "value");
        assert_eq!(result["permissions"]["defaultMode"], "default");
        assert_eq!(result["hooks"]["existing"], true);
        assert!(result["env"].get("ANTHROPIC_API_KEY").is_none());
        assert_eq!(result["env"]["ANTHROPIC_AUTH_TOKEN"], "test-key");
    }

    #[test]
    fn refuses_invalid_environment_and_conflicting_cloud_provider() {
        for root in [
            json!({"env":[]}),
            json!({"env":{"CLAUDE_CODE_USE_BEDROCK":"1"}}),
        ] {
            assert!(
                merge(
                    root.as_object().unwrap().clone(),
                    "https://www.string.ink",
                    "key"
                )
                .is_err()
            );
        }
    }

    #[test]
    fn configuration_round_trip_uses_user_file_and_rejects_foreign_destination() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("settings.json");
        apply(&path, "https://www.string.ink", "test-key").unwrap();
        assert_eq!(
            credentials(&path, "https://www.string.ink").unwrap(),
            "test-key"
        );
        assert!(credentials(&path, "https://other.example").is_err());
    }
}
