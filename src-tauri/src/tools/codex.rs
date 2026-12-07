use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, value};

use super::{MANAGED_MARKER, PROVIDER_ID, read_json_object, read_text};
use crate::error::{LauncherError, Result};
use crate::settings;

pub const CATALOG_FILE: &str = "stringai-models.json";

/// Preserve the gateway's capability metadata and instructions verbatim.
pub struct Catalog(Value);

impl Catalog {
    pub fn parse(raw: Value) -> Result<Self> {
        let models = raw
            .get("models")
            .and_then(Value::as_array)
            .ok_or(LauncherError::Connection("CONNECTION_RESPONSE"))?;
        if models.is_empty() {
            return Err(LauncherError::Connection("CONNECTION_NO_MODELS"));
        }
        let mut seen = HashSet::new();
        for model in models {
            let slug = model.get("slug").and_then(Value::as_str).unwrap_or("");
            if slug.trim().is_empty() || slug != slug.trim() || !seen.insert(slug) {
                return Err(LauncherError::Connection("CONNECTION_RESPONSE"));
            }
        }
        let catalog = Self(raw);
        if !catalog.models().iter().any(selectable) {
            return Err(LauncherError::Connection("CONNECTION_NO_MODELS"));
        }
        Ok(catalog)
    }

    fn models(&self) -> &[Value] {
        self.0["models"].as_array().expect("validated catalog")
    }

    pub fn ids(&self) -> Vec<String> {
        self.models()
            .iter()
            .map(|model| model["slug"].as_str().unwrap().to_owned())
            .collect()
    }

    fn select(&self, previous: Option<&str>) -> &Value {
        self.models()
            .iter()
            .find(|model| selectable(model) && model["slug"].as_str() == previous)
            .unwrap_or_else(|| {
                self.models()
                    .iter()
                    .filter(|model| selectable(model))
                    .min_by_key(|model| model["priority"].as_i64().unwrap_or(i64::MAX))
                    .expect("catalog has a selectable model")
            })
    }
}

fn selectable(model: &Value) -> bool {
    model["visibility"].as_str() == Some("list")
        && model["supported_in_api"].as_bool() == Some(true)
}

fn sync_model(table: &mut Table, model: &Value, catalog_path: &str) {
    let slug = model["slug"].as_str().unwrap();
    if table.get("model").and_then(Item::as_str) != Some(slug) {
        // Context overrides for the previous model must not carry across groups.
        table.remove("model_context_window");
        table.remove("model_auto_compact_token_limit");
    }
    table["model"] = value(slug);
    table["model_provider"] = value(PROVIDER_ID);
    table["model_catalog_json"] = value(catalog_path);
    let efforts: Vec<&str> = model["supported_reasoning_levels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|level| level["effort"].as_str())
        .collect();
    let effort = table
        .get("model_reasoning_effort")
        .and_then(Item::as_str)
        .filter(|effort| efforts.contains(effort))
        .or_else(|| {
            model["default_reasoning_level"]
                .as_str()
                .filter(|effort| efforts.contains(effort))
        })
        .or_else(|| efforts.first().copied())
        .map(str::to_owned);
    table.remove("model_reasoning_effort");
    if let Some(effort) = effort.filter(|effort| effort != "none") {
        table["model_reasoning_effort"] = value(effort);
    }
    if model["support_verbosity"].as_bool() != Some(true) {
        table.remove("model_verbosity");
    }
    if model["supports_reasoning_summary_parameter"].as_bool() == Some(false)
        || model["supports_reasoning_summaries"].as_bool() == Some(false)
    {
        table.remove("model_reasoning_summary");
    }
}

fn sync_review_model(table: &mut Table, catalog: &Catalog, selected: &Value) {
    if let Some(previous) = table.get("review_model").and_then(Item::as_str)
        && !catalog
            .models()
            .iter()
            .any(|model| model["slug"].as_str() == Some(previous))
    {
        table["review_model"] = value(selected["slug"].as_str().unwrap());
    }
}

pub fn apply_at(directory: &Path, base_url: &str, api_key: &str, catalog: &Catalog) -> Result<()> {
    let config_path = directory.join("config.toml");
    let auth_path = directory.join("auth.json");
    let catalog_path = directory.join(CATALOG_FILE);
    let catalog_name = catalog_path.to_string_lossy();
    let existing = read_text(&config_path)?;
    let mut doc = if existing.trim().is_empty() {
        DocumentMut::new()
    } else {
        existing
            .parse::<DocumentMut>()
            .map_err(|error| LauncherError::Toml(error.to_string()))?
    };
    let active_profile = doc.get("profile").and_then(Item::as_str).map(str::to_owned);
    let previous = active_profile
        .as_ref()
        .and_then(|name| doc.get("profiles")?.get(name)?.get("model"))
        .or_else(|| doc.get("model"))
        .and_then(Item::as_str);
    let selected = catalog.select(previous);
    sync_model(doc.as_table_mut(), selected, &catalog_name);
    sync_review_model(doc.as_table_mut(), catalog, selected);
    if let Some(name) = active_profile {
        let profile = doc
            .get_mut("profiles")
            .and_then(|profiles| profiles.get_mut(&name))
            .and_then(Item::as_table_mut)
            .ok_or_else(|| LauncherError::Toml("active profile must be a table".into()))?;
        sync_model(profile, selected, &catalog_name);
        sync_review_model(profile, catalog, selected);
    }
    let providers = doc
        .entry("model_providers")
        .or_insert(Item::Table(Table::new()));
    if !providers.is_table() {
        return Err(LauncherError::Toml(
            "model_providers must be a table".into(),
        ));
    }
    let provider = &mut providers[PROVIDER_ID];
    *provider = Item::Table(Table::new());
    provider["name"] = value("String AI");
    provider["base_url"] = value(format!("{}/v1", base_url.trim_end_matches('/')));
    provider["wire_api"] = value("responses");
    provider["requires_openai_auth"] = value(true);

    let mut auth = read_json_object(&auth_path)?;
    auth.insert(
        "OPENAI_API_KEY".to_string(),
        Value::String(api_key.to_string()),
    );
    let mut auth_bytes = serde_json::to_vec_pretty(&Value::Object(auth))?;
    auth_bytes.push(b'\n');
    let mut rendered = doc.to_string();
    if !rendered.contains(MANAGED_MARKER) {
        rendered = format!("{MANAGED_MARKER}\n{rendered}");
    }
    settings::atomic_write(&catalog_path, &serde_json::to_vec_pretty(&catalog.0)?)?;
    settings::atomic_write(&config_path, rendered.as_bytes())?;
    settings::atomic_write(&auth_path, &auth_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn catalog(slugs: &[&str]) -> Catalog {
        Catalog::parse(
            json!({"models": slugs.iter().enumerate().map(|(priority, slug)| json!({
            "slug":slug, "display_name":slug, "visibility":"list", "supported_in_api":true,
            "priority":priority, "supported_reasoning_levels":[{"effort":"none"}],
            "default_reasoning_level":"none", "support_verbosity":false,
            "supports_reasoning_summary_parameter":false,
            "model_messages":{"instructions_template":"server-owned instructions"},
            "unknown_metadata":{"keep":true}
        })).collect::<Vec<_>>() }),
        )
        .unwrap()
    }

    fn read_config(directory: &Path) -> DocumentMut {
        fs::read_to_string(directory.join("config.toml"))
            .unwrap()
            .parse()
            .unwrap()
    }

    #[test]
    fn switching_groups_replaces_model_catalog_effort_and_credentials_together() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("config.toml"),
            r#"
model = "gpt-old"
model_catalog_json = "personal-catalog.json"
model_reasoning_effort = "xhigh"
model_verbosity = "high"
model_reasoning_summary = "detailed"
model_context_window = 999999
model_auto_compact_token_limit = 900000
review_model = "gpt-old"
approval_policy = "on-request"
sandbox_mode = "read-only"
[model_providers.personal]
name = "Personal"
[mcp_servers.personal]
command = "keep"
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("auth.json"),
            r#"{"OPENAI_API_KEY":"old","tokens":{"preserve":"oauth"},"unknown":7}"#,
        )
        .unwrap();
        fs::write(dir.path().join("personal-catalog.json"), "untouched").unwrap();
        for (key, slugs) in [
            ("grok-key", vec!["grok-current", "grok-other"]),
            ("gpt-key", vec!["gpt-new"]),
        ] {
            let catalog = catalog(&slugs);
            apply_at(dir.path(), "https://www.string.ink", key, &catalog).unwrap();
            let doc = read_config(dir.path());
            assert_eq!(doc["model"].as_str(), Some(slugs[0]));
            assert_eq!(doc["review_model"].as_str(), Some(slugs[0]));
            assert_eq!(
                doc["model_catalog_json"].as_str(),
                Some(dir.path().join(CATALOG_FILE).to_str().unwrap())
            );
            for field in [
                "model_reasoning_effort",
                "model_verbosity",
                "model_reasoning_summary",
                "model_context_window",
                "model_auto_compact_token_limit",
            ] {
                assert!(doc.get(field).is_none(), "{field} carried over");
            }
            assert_eq!(doc["approval_policy"].as_str(), Some("on-request"));
            assert_eq!(doc["sandbox_mode"].as_str(), Some("read-only"));
            assert_eq!(
                doc["mcp_servers"]["personal"]["command"].as_str(),
                Some("keep")
            );
            assert_eq!(
                doc["model_providers"]["personal"]["name"].as_str(),
                Some("Personal")
            );
            let auth = read_json_object(&dir.path().join("auth.json")).unwrap();
            assert_eq!(auth["OPENAI_API_KEY"], key);
            assert_eq!(auth["tokens"]["preserve"], "oauth");
            assert_eq!(auth["unknown"], 7);
            let saved: Value =
                serde_json::from_slice(&fs::read(dir.path().join(CATALOG_FILE)).unwrap()).unwrap();
            assert_eq!(saved, catalog.0);
            assert_eq!(
                fs::read_to_string(dir.path().join("personal-catalog.json")).unwrap(),
                "untouched"
            );
        }
    }

    #[test]
    fn preserves_authorized_model_and_supported_effort_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("config.toml"), "model = \"model-b\"\nmodel_reasoning_effort = \"high\"\nmodel_context_window = 64000\n").unwrap();
        let mut data = catalog(&["model-a", "model-b"]).0;
        data["models"][1]["supported_reasoning_levels"] =
            json!([{"effort":"medium"},{"effort":"high"}]);
        data["models"][1]["default_reasoning_level"] = json!("medium");
        let catalog = Catalog::parse(data).unwrap();
        apply_at(dir.path(), "https://www.string.ink", "key", &catalog).unwrap();
        let doc = read_config(dir.path());
        assert_eq!(doc["model"].as_str(), Some("model-b"));
        assert_eq!(doc["model_reasoning_effort"].as_str(), Some("high"));
        assert_eq!(doc["model_context_window"].as_integer(), Some(64000));
        let before = fs::read(dir.path().join("config.toml")).unwrap();
        apply_at(dir.path(), "https://www.string.ink", "key", &catalog).unwrap();
        assert_eq!(fs::read(dir.path().join("config.toml")).unwrap(), before);
    }

    #[test]
    fn synchronizes_active_profile_without_changing_inactive_profiles() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("config.toml"),
            r#"
model = "gpt-old"
profile = "work"
[profiles.work]
model = "gpt-old"
model_provider = "personal"
model_catalog_json = "old.json"
model_reasoning_effort = "xhigh"
approval_policy = "on-request"
[profiles.personal]
model = "personal-model"
model_provider = "personal"
"#,
        )
        .unwrap();
        apply_at(
            dir.path(),
            "https://www.string.ink",
            "new-key",
            &catalog(&["grok-current"]),
        )
        .unwrap();
        let doc = read_config(dir.path());
        let active = &doc["profiles"]["work"];
        assert_eq!(active["model"].as_str(), Some("grok-current"));
        assert_eq!(active["model_provider"].as_str(), Some(PROVIDER_ID));
        assert!(active.get("model_reasoning_effort").is_none());
        assert_eq!(active["approval_policy"].as_str(), Some("on-request"));
        assert_eq!(
            doc["profiles"]["personal"]["model"].as_str(),
            Some("personal-model")
        );
    }

    #[test]
    fn selects_server_priority_without_using_hidden_or_non_api_models() {
        let mut data = catalog(&["hidden", "not-api", "visible-a", "visible-b"]).0;
        data["models"][0]["visibility"] = json!("hide");
        data["models"][1]["supported_in_api"] = json!(false);
        data["models"][3]["priority"] = json!(-1);
        let catalog = Catalog::parse(data).unwrap();
        assert_eq!(catalog.select(Some("hidden"))["slug"], "visible-b");
        assert_eq!(catalog.select(Some("visible-a"))["slug"], "visible-a");
    }

    #[test]
    fn rejects_empty_malformed_or_unusable_catalogs() {
        for data in [
            json!({}),
            json!({"data":[]}),
            json!({"models":[]}),
            json!({"models":[{"slug":" "}]}),
            json!({"models":[{"slug":"x"},{"slug":"x"}]}),
            json!({"models":[{"slug":"hidden","visibility":"hide","supported_in_api":true}]}),
        ] {
            assert!(Catalog::parse(data).is_err());
        }
    }

    #[test]
    fn invalid_config_does_not_replace_auth_or_catalog() {
        for config in ["not toml", "model_providers = 42", "profile = \"missing\""] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("config.toml"), config).unwrap();
            fs::write(dir.path().join("auth.json"), r#"{"OPENAI_API_KEY":"old"}"#).unwrap();
            fs::write(dir.path().join(CATALOG_FILE), "old catalog").unwrap();
            assert!(
                apply_at(
                    dir.path(),
                    "https://www.string.ink",
                    "new",
                    &catalog(&["new-model"])
                )
                .is_err()
            );
            assert_eq!(
                fs::read_to_string(dir.path().join("config.toml")).unwrap(),
                config
            );
            assert_eq!(
                read_json_object(&dir.path().join("auth.json")).unwrap()["OPENAI_API_KEY"],
                "old"
            );
            assert_eq!(
                fs::read_to_string(dir.path().join(CATALOG_FILE)).unwrap(),
                "old catalog"
            );
        }
    }

    #[tokio::test]
    #[ignore = "read-only live catalog request; writes only an isolated smoke directory"]
    async fn prepare_live_codex_catalog_smoke() {
        let root =
            std::env::var("STRINGAI_CODEX_SMOKE_DIR").expect("explicit isolated output directory");
        let directory = Path::new(&root);
        assert!(!directory.exists(), "refuse to overwrite a smoke directory");
        let home = dirs::home_dir().unwrap().join(".codex");
        let auth = read_json_object(&home.join("auth.json")).unwrap();
        let key = auth["OPENAI_API_KEY"]
            .as_str()
            .expect("saved ordinary API key");
        let api = crate::api_client::LauncherApiClient::public(settings::DEFAULT_BASE_URL).unwrap();
        let catalog = api.codex_models(key).await.unwrap();
        fs::create_dir_all(directory).unwrap();
        fs::write(directory.join("config.toml"), "model = \"old-model\"\nmodel_catalog_json = \"old-models.json\"\napproval_policy = \"never\"\nsandbox_mode = \"read-only\"\n").unwrap();
        // The client inspection needs no inference credential; do not copy the user's key.
        apply_at(
            directory,
            settings::DEFAULT_BASE_URL,
            "smoke-not-a-real-key",
            &catalog,
        )
        .unwrap();
        println!(
            "Isolated Codex configuration written; model_count={}",
            catalog.ids().len()
        );
    }
}
