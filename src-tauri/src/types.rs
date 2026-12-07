#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoutingSummary {
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error_code: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserSummary {
    pub id: i64,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub avatar_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeySummary {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub masked_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub secret: String,
    #[serde(default)]
    pub secret_returned: bool,
    #[serde(default)]
    pub requires_rotation: bool,
    #[serde(default)]
    pub routing: RoutingSummary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EnsureKeyResult {
    pub api_key: KeySummary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Me {
    pub user: UserSummary,
    pub launcher_key: Option<KeySummary>,
    #[serde(default)]
    pub routing: RoutingSummary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeySelectSummary {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub masked_key: String,
    #[serde(default)]
    pub is_hidden: bool,
    #[serde(default)]
    pub auto_managed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    pub user: UserSummary,
    #[serde(default)]
    pub routing: RoutingSummary,
    pub launcher_key: Option<KeySelectSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeysResult {
    #[serde(default)]
    pub keys: Vec<KeySelectSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCatalogTool {
    pub id: String,
    pub name: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protocols: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCatalog {
    #[serde(default)]
    pub routing: RoutingSummary,
    #[serde(default)]
    pub tools: BTreeMap<String, ToolCatalogTool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderTemplate {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub public_base_url: String,
    #[serde(default)]
    pub api_key_header: String,
    #[serde(default)]
    pub api_key_scheme: String,
    #[serde(default)]
    pub secret_placeholder: String,
    #[serde(default)]
    pub masked_key_placeholder: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolTemplate {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wire_api: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub auth_env: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub write_targets: Vec<Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConfigTemplates {
    #[serde(default)]
    pub routing: RoutingSummary,
    #[serde(default)]
    pub provider: ProviderTemplate,
    #[serde(default)]
    pub tools: BTreeMap<String, ToolTemplate>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallAction {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub primary_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fallback_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub manifest_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub checksums_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallTool {
    #[serde(default)]
    pub recommended: String,
    #[serde(default)]
    pub actions: Vec<InstallAction>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallCatalog {
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub region: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default)]
    pub tools: BTreeMap<String, InstallTool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionSummary {
    pub base_url: String,
    pub has_jwt: bool,
    pub has_refresh_token: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientStatus {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub config_path: String,
    pub configured: bool,
    pub foreign_url: bool,
    pub key_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured_key_id: Option<i64>,
    pub website: String,
    pub kind: String,
    pub status: String,
    pub enabled: bool,
    pub installable: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub availability_error: String,
    pub uninstallable: bool,
    #[serde(default)]
    pub uninstall_help: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uninstall_help_kind: String,
    pub managed: bool,
    pub conflict: bool,
    pub running: bool,
    pub can_restart: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupResult {
    pub settings_path: String,
    pub key_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured_key_id: Option<i64>,
    pub client_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub warning: String,
    pub restart_required: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeychainStatus {
    pub has_session_jwt: bool,
    pub has_launcher_secret: bool,
    pub launcher_secret_masked: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub session: Option<SessionSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub me: Option<Me>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_catalog: Option<ToolCatalog>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_templates: Option<ConfigTemplates>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_catalog: Option<InstallCatalog>,
    #[serde(default)]
    pub keychain: KeychainStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingAuth {
    pub base_url: String,
    pub redirect_uri: String,
    pub state: String,
    pub code_verifier: String,
    pub device_id: String,
    #[serde(default)]
    pub expires_at: String,
}

#[derive(Debug, Clone)]
pub struct AuthCallback {
    pub url: String,
    pub code: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallProgress {
    pub tool_id: String,
    pub kind: String,
    pub message: String,
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolActionPlan {
    pub id: String,
    pub tool_id: String,
    pub action: String,
    pub title: String,
    pub version: String,
    pub source: String,
    pub fallback_source: String,
    pub download_size: u64,
    pub target: String,
    pub requires_admin: bool,
    pub steps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preserve_paths: Vec<String>,
    pub expires_at: String,
}
