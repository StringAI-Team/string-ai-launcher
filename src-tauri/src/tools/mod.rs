mod claude;
pub(crate) mod codex;
mod install_process;
mod installer;
mod managed;
pub(crate) use managed::write_resource_config;
mod process;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use serde_json::{Map, Value};
#[cfg(test)]
use toml_edit::value;
use toml_edit::{DocumentMut, Item};

use crate::error::{LauncherError, Result, mask_secret};
use crate::settings;
use crate::types::{
    ClientStatus, ConfigTemplates, InstallCatalog, InstallProgress, SetupResult, ToolActionPlan,
    ToolCatalog,
};

const PROVIDER_ID: &str = "stringai";

#[derive(Default)]
pub struct ClientModels {
    pub ids: Vec<String>,
    pub codex: Option<codex::Catalog>,
}
/// Marker written into TOML configs so humans (and future tooling) can tell the
/// file was set up by this launcher. Purely informational: detection never
/// depends on it, because clients rewrite their own configs.
const MANAGED_MARKER: &str = "# managed by String AI Launcher";

/// Normalize an API endpoint for comparison: trim whitespace and trailing
/// slashes, drop a trailing `/v1`, and compare case-insensitively. Clients
/// rewrite `base_url` in slightly different shapes (with/without `/v1`,
/// http vs https, trailing slash), so exact string equality produced false
/// "not configured" states.
fn normalize_endpoint(url: &str) -> String {
    let mut value = url.trim().trim_end_matches('/').to_ascii_lowercase();
    if let Some(stripped) = value.strip_suffix("/v1") {
        value = stripped.trim_end_matches('/').to_string();
    }
    value
}

/// A provider/vendor name we consider ours. Clients may rename the provider
/// entry (for example `stringai`, `string-ai`, `String AI`), so match on a
/// normalized form instead of an exact identifier.
fn looks_like_string_ai(name: &str) -> bool {
    let compact = name
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "");
    !compact.is_empty() && compact.contains("stringai")
}

/// Mask a key preview but still report that a key exists. Returns an empty
/// string when no secret is present.
fn first_secret<'a>(value: Option<&'a Value>, keys: &[&str]) -> &'a str {
    let Some(object) = value.and_then(Value::as_object) else {
        return "";
    };
    keys.iter()
        .filter_map(|key| object.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .find(|candidate| !candidate.is_empty())
        .unwrap_or("")
}

#[derive(Debug, Clone, Copy)]
pub struct Adapter {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static str,
    pub website: &'static str,
    pub kind: &'static str,
}

const ADAPTERS: [Adapter; 5] = [
    Adapter {
        id: "codex",
        name: "Codex CLI",
        command: "codex",
        website: "https://learn.chatgpt.com/docs/codex/cli",
        kind: "cli",
    },
    Adapter {
        id: "codex_desktop",
        name: "Codex Desktop",
        command: "",
        website: "https://learn.chatgpt.com/docs/app",
        kind: "desktop",
    },
    Adapter {
        id: "workbuddy_cn",
        name: "WorkBuddyCN",
        command: "",
        website: "https://www.workbuddy.cn",
        kind: "desktop",
    },
    Adapter {
        id: "claude_code",
        name: "Claude CLI",
        command: "claude",
        website: "https://code.claude.com/docs/en/setup",
        kind: "cli",
    },
    Adapter {
        id: "claude_desktop",
        name: "Claude Desktop",
        command: "",
        website: "https://claude.com/download",
        kind: "desktop",
    },
];

#[derive(Debug, Default)]
pub struct Registry {
    catalogs: RwLock<CatalogState>,
    plans: Mutex<HashMap<String, installer::PlannedAction>>,
    action_active: AtomicBool,
    setups: Mutex<HashMap<String, SetupGate>>,
}

struct ActionGuard<'a>(&'a AtomicBool);

impl<'a> ActionGuard<'a> {
    fn acquire(active: &'a AtomicBool) -> Result<Self> {
        active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| LauncherError::Installation("INSTALL_BUSY"))?;
        Ok(Self(active))
    }
}

impl Drop for ActionGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Debug, Default)]
struct SetupGate {
    generation: u64,
    running: bool,
}

#[derive(Debug, Clone, Default)]
struct CatalogState {
    tool: Option<ToolCatalog>,
    templates: Option<ConfigTemplates>,
    install: Option<InstallCatalog>,
}

impl CatalogState {
    fn configuration_error(&self, adapter: Adapter) -> Option<&'static str> {
        if adapter.id == "claude_desktop" {
            return Some("CLIENT_NOT_AVAILABLE");
        }
        // These shipped adapters import the user's selected key. Catalog routing
        // describes the legacy default key, not that key's protocol permissions.
        if matches!(adapter.id, "codex" | "codex_desktop" | "workbuddy_cn") {
            return None;
        }
        let (Some(tool), Some(templates)) = (&self.tool, &self.templates) else {
            return Some("CATALOG_UNAVAILABLE");
        };
        for routing in [&tool.routing, &templates.routing] {
            match routing.status.as_str() {
                "ready" => {}
                "not_configured" => return Some("LAUNCHER_ROUTING_NOT_CONFIGURED"),
                "invalid" => return Some("LAUNCHER_ROUTING_INVALID"),
                _ => return Some("CATALOG_UNAVAILABLE"),
            }
        }
        let template_id = if adapter.id == "codex_desktop" {
            "codex"
        } else {
            adapter.id
        };
        if !tool
            .tools
            .get(catalog_id(adapter.id))
            .is_some_and(|entry| entry.status == "stable")
            || !templates
                .tools
                .get(template_id)
                .is_some_and(|entry| entry.enabled && entry.status == "stable")
        {
            return Some("CLIENT_NOT_AVAILABLE");
        }
        None
    }
}

#[derive(Debug, Clone, Default)]
struct ClientState {
    configured: bool,
    foreign_url: bool,
    key_preview: String,
}

impl Registry {
    pub fn set_catalogs(
        &self,
        tool: Option<ToolCatalog>,
        templates: Option<ConfigTemplates>,
        install: Option<InstallCatalog>,
    ) {
        *self.catalogs.write().expect("catalog lock") = CatalogState {
            tool,
            templates,
            install,
        };
    }

    pub fn clear_catalogs(&self) {
        self.set_catalogs(None, None, None);
        self.plans.lock().expect("plan lock").clear();
    }

    pub fn ensure_setup_available(&self, client_id: &str) -> Result<()> {
        let adapter = adapter_by_id(client_id)?;
        match self
            .catalogs
            .read()
            .expect("catalog lock")
            .configuration_error(adapter)
        {
            Some(code) => Err(LauncherError::ClientUnavailable(code)),
            None => Ok(()),
        }
    }

    pub fn get_clients(&self, base_url: &str) -> Result<Vec<ClientStatus>> {
        let catalogs = self.catalogs.read().expect("catalog lock").clone();
        let processes = process::process_snapshot().ok();
        std::thread::scope(|scope| {
            let workers = ADAPTERS
                .iter()
                .map(|adapter| {
                    let catalogs = &catalogs;
                    let processes = processes.as_ref();
                    scope
                        .spawn(move || Self::client_status(*adapter, base_url, catalogs, processes))
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .map(|worker| {
                    worker
                        .join()
                        .map_err(|_| LauncherError::Other("client inspection failed".to_string()))?
                })
                .collect()
        })
    }

    pub fn get_client(&self, client_id: &str, base_url: &str) -> Result<ClientStatus> {
        let adapter = adapter_by_id(client_id)?;
        let catalogs = self.catalogs.read().expect("catalog lock").clone();
        let processes = process::process_snapshot().ok();
        Self::client_status(adapter, base_url, &catalogs, processes.as_ref())
    }

    fn client_status(
        adapter: Adapter,
        base_url: &str,
        catalogs: &CatalogState,
        processes: Option<&process::ProcessSnapshot>,
    ) -> Result<ClientStatus> {
        let availability_error = catalogs.configuration_error(adapter);
        let status = if availability_error.is_none() {
            "stable".to_string()
        } else {
            "disabled".to_string()
        };
        let coming_soon = status == "coming_soon" || adapter.kind == "coming_soon";
        let installed = !coming_soon && adapter.detect();
        let config_state = if installed {
            adapter.read_status(base_url)
        } else {
            ClientState::default()
        };
        let managed = if coming_soon || adapter.id == "claude_desktop" {
            managed::ManagedInfo::default()
        } else {
            managed::status(adapter)?
        };
        let running =
            !coming_soon && processes.is_some_and(|snapshot| snapshot.is_running(adapter));
        let installable = !coming_soon && installer::supports(adapter.id);
        let uninstallable = installed && !coming_soon && installer::uninstall_available(adapter.id);
        let uninstall_help = if installed && !uninstallable {
            client_help_target(adapter.id, "uninstall").ok()
        } else {
            None
        };
        // Layer 2 of configuration detection: the managed state file
        // records the hash of every file this launcher wrote. If those
        // files are still intact we trust them even when the client
        // rewrote a value in a shape `read_status` cannot parse.
        let managed_intact = managed.managed && !managed.conflict;
        Ok(ClientStatus {
            id: adapter.id.to_string(),
            // Product names are client-owned so an older server catalog cannot rename UI entries.
            name: adapter.name.to_string(),
            installed,
            config_path: if coming_soon || adapter.id == "claude_desktop" {
                String::new()
            } else {
                adapter.config_path().display().to_string()
            },
            configured: config_state.configured || managed_intact,
            foreign_url: config_state.foreign_url,
            key_preview: config_state.key_preview,
            configured_key_id: if config_state.configured {
                managed.configured_key_id
            } else {
                None
            },
            website: adapter.website.to_string(),
            kind: adapter.kind.to_string(),
            enabled: availability_error.is_none(),
            availability_error: availability_error.unwrap_or_default().to_string(),
            status,
            installable,
            uninstallable,
            uninstall_help: uninstall_help.is_some(),
            uninstall_help_kind: uninstall_help
                .map(uninstall_help_kind)
                .unwrap_or_default()
                .into(),
            managed: managed.managed,
            conflict: managed.conflict,
            running,
            can_restart: installed && matches!(adapter.id, "codex_desktop" | "workbuddy_cn"),
        })
    }

    pub fn claim_setup(&self, client_id: &str) -> Result<u64> {
        let mut gates = self.setups.lock().expect("setup lock");
        let gate = gates.entry(client_id.to_string()).or_default();
        if gate.running {
            return Err(LauncherError::Other("SETUP_IN_PROGRESS".to_string()));
        }
        gate.running = true;
        gate.generation = gate.generation.wrapping_add(1);
        Ok(gate.generation)
    }

    pub fn cancel_client_setup(&self, client_id: &str) {
        let mut gates = self.setups.lock().expect("setup lock");
        let gate = gates.entry(client_id.to_string()).or_default();
        gate.generation = gate.generation.wrapping_add(1);
    }

    pub fn finish_setup(&self, client_id: &str) {
        if let Some(gate) = self.setups.lock().expect("setup lock").get_mut(client_id) {
            gate.running = false;
        }
    }

    pub fn setup_is_current(&self, client_id: &str, generation: u64) -> bool {
        self.setups
            .lock()
            .expect("setup lock")
            .get(client_id)
            .is_some_and(|gate| gate.generation == generation && gate.running)
    }

    pub fn one_click_setup(
        &self,
        client_id: &str,
        base_url: &str,
        api_key: &str,
        models: &ClientModels,
        key_id: i64,
        generation: u64,
    ) -> Result<SetupResult> {
        if key_id <= 0 {
            return Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"));
        }
        self.ensure_setup_available(client_id)?;
        let adapter = adapter_by_id(client_id)?;
        let restart_required = process::is_running(adapter).unwrap_or(false);
        if adapter.id == "workbuddy_cn" && restart_required {
            return Err(LauncherError::WorkBuddyRunning);
        }
        if !self.setup_is_current(client_id, generation) {
            return Err(LauncherError::Other("SETUP_CANCELLED".to_string()));
        }
        managed::apply(adapter, base_url, api_key, models, Some(key_id), || {
            if self.setup_is_current(client_id, generation) {
                Ok(())
            } else {
                Err(LauncherError::Other("SETUP_CANCELLED".to_string()))
            }
        })?;
        Ok(SetupResult {
            settings_path: adapter.config_path().display().to_string(),
            key_preview: mask_key(api_key),
            configured_key_id: Some(key_id),
            client_name: adapter.name.to_string(),
            warning: String::new(),
            restart_required,
        })
    }

    /// Re-fetch and merge the model catalog for an already configured client.
    pub fn refresh_models(
        &self,
        client_id: &str,
        base_url: &str,
        api_key: &str,
        models: &ClientModels,
    ) -> Result<()> {
        let adapter = adapter_by_id(client_id)?;
        refresh_model_catalog(adapter, base_url, api_key, models)
    }

    pub fn restore_client(&self, client_id: &str) -> Result<bool> {
        if client_id == "claude_desktop" {
            return Err(LauncherError::ClientUnavailable("CLIENT_NOT_AVAILABLE"));
        }
        let adapter = available_adapter(client_id)?;
        let restart_required = process::is_running(adapter).unwrap_or(false);
        managed::restore_client(adapter)?;
        Ok(restart_required)
    }

    pub fn resolve_conflict(&self, client_id: &str) -> Result<()> {
        if client_id == "claude_desktop" {
            return Err(LauncherError::ClientUnavailable("CLIENT_NOT_AVAILABLE"));
        }
        managed::release(available_adapter(client_id)?)
    }

    pub fn restart_client(&self, client_id: &str) -> Result<()> {
        process::restart(available_adapter(client_id)?)
    }

    pub fn close_client(&self, client_id: &str) -> Result<()> {
        process::close(available_adapter(client_id)?)
    }

    pub fn launch_client(&self, client_id: &str) -> Result<()> {
        process::launch(available_adapter(client_id)?)
    }

    pub fn website(&self, client_id: &str) -> Result<&'static str> {
        let adapter = available_adapter(client_id)?;
        if adapter.website.is_empty() {
            return Err(LauncherError::InvalidInput(format!(
                "client has no website: {client_id}"
            )));
        }
        Ok(adapter.website)
    }

    pub async fn plan_tool_action(&self, tool_id: &str) -> Result<ToolActionPlan> {
        let catalogs = self.catalogs.read().expect("catalog lock").clone();
        let catalog_id = catalog_id(tool_id);
        let catalog_action = catalogs
            .install
            .as_ref()
            .and_then(|catalog| catalog.tools.get(catalog_id))
            .and_then(|tool| {
                tool.actions
                    .iter()
                    .find(|action| action.id == tool.recommended)
                    .or_else(|| tool.actions.first())
            })
            .cloned();
        let action = catalog_action
            .filter(|action| installer::supports_action(tool_id, action))
            .map(Ok)
            .unwrap_or_else(|| installer::default_action(tool_id))?;
        let planned = installer::plan(tool_id, &action).await?;
        let public = planned.public.clone();
        let now = chrono::Utc::now();
        let mut plans = self.plans.lock().expect("plan lock");
        plans.retain(|_, existing| {
            existing.public.tool_id != tool_id
                && chrono::DateTime::parse_from_rfc3339(&existing.public.expires_at)
                    .is_ok_and(|expires| expires.with_timezone(&chrono::Utc) > now)
        });
        plans.insert(public.id.clone(), planned);
        Ok(public)
    }

    pub async fn run_tool_action<F>(&self, plan_id: &str, progress: F) -> Result<()>
    where
        F: Fn(InstallProgress) + Send + Sync,
    {
        let _guard = ActionGuard::acquire(&self.action_active)?;
        let planned = self
            .plans
            .lock()
            .expect("plan lock")
            .remove(plan_id)
            .ok_or_else(|| {
                LauncherError::InvalidInput("installation plan not found".to_string())
            })?;
        if planned.public.action != "install" {
            return Err(LauncherError::InvalidInput(
                "plan is not an installation plan".to_string(),
            ));
        }
        installer::execute(planned, progress).await
    }

    pub async fn plan_tool_uninstall(&self, tool_id: &str) -> Result<ToolActionPlan> {
        let adapter = available_adapter(tool_id)?;
        let planned = installer::plan_uninstall(adapter.id)?;
        let public = planned.public.clone();
        let now = chrono::Utc::now();
        let mut plans = self.plans.lock().expect("plan lock");
        plans.retain(|_, existing| {
            existing.public.tool_id != tool_id
                && chrono::DateTime::parse_from_rfc3339(&existing.public.expires_at)
                    .is_ok_and(|expires| expires.with_timezone(&chrono::Utc) > now)
        });
        plans.insert(public.id.clone(), planned);
        Ok(public)
    }

    pub async fn run_tool_uninstall<F>(&self, plan_id: &str, progress: F) -> Result<()>
    where
        F: Fn(InstallProgress) + Send + Sync,
    {
        let _guard = ActionGuard::acquire(&self.action_active)?;
        let planned = self
            .plans
            .lock()
            .expect("plan lock")
            .remove(plan_id)
            .ok_or_else(|| LauncherError::InvalidInput("uninstall plan not found".to_string()))?;
        if planned.public.action != "uninstall" {
            return Err(LauncherError::InvalidInput(
                "plan is not an uninstall plan".to_string(),
            ));
        }
        installer::execute(planned, progress).await
    }

    pub fn cancel_tool_action(&self, plan_id: &str) -> Result<()> {
        self.plans.lock().expect("plan lock").remove(plan_id);
        Ok(())
    }
}

pub fn needs_model_catalog(_client_id: &str) -> bool {
    matches!(_client_id, "codex" | "codex_desktop" | "workbuddy_cn")
}

pub fn connection_config(client_id: &str) -> Result<crate::connection::ConnectionConfig> {
    let adapter = available_adapter(client_id)?;
    let base = settings::DEFAULT_BASE_URL;
    let expected = format!("{base}/v1");
    let (url, api_key, protocol) = match adapter.id {
        "claude_code" => (
            expected.clone(),
            claude::credentials(&adapter.config_path(), base)?,
            "messages",
        ),
        "codex" | "codex_desktop" => {
            let doc = read_text(&adapter.config_path())?
                .parse::<DocumentMut>()
                .map_err(|_| LauncherError::Connection("CONNECTION_CONFIG"))?;
            let selected = doc
                .get("model_provider")
                .and_then(Item::as_str)
                .unwrap_or("");
            let provider = doc
                .get("model_providers")
                .and_then(|table| table.get(selected));
            let url = provider
                .and_then(|p| p.get("base_url"))
                .and_then(Item::as_str)
                .unwrap_or("")
                .to_string();
            let wire = provider
                .and_then(|p| p.get("wire_api"))
                .and_then(Item::as_str)
                .unwrap_or("");
            if wire != "responses" {
                return Err(LauncherError::Connection("CONNECTION_CONFIG"));
            }
            (
                url,
                stored_api_key(adapter).unwrap_or_default(),
                "responses",
            )
        }
        "workbuddy_cn" => {
            let root: Value = serde_json::from_str(&read_text(&adapter.config_path())?)?;
            let key = workbuddy_api_key(&root, base)
                .ok_or(LauncherError::Connection("CONNECTION_CONFIG"))?;
            (expected.clone(), key.to_string(), "chat_completions")
        }
        _ => return Err(LauncherError::Connection("CONNECTION_CONFIG")),
    };
    if url.trim_end_matches('/') != expected || api_key.is_empty() {
        return Err(LauncherError::Connection("CONNECTION_CONFIG"));
    }
    Ok(crate::connection::ConnectionConfig {
        base_url: expected,
        api_key,
        protocol,
    })
}

/// Read the API key this launcher previously wrote into a client config.
///
/// Maintenance actions (model catalog refresh) must run without asking the
/// user to paste the key again, and the API only exposes masked keys.
pub fn stored_api_key(adapter: Adapter) -> Option<String> {
    match adapter.id {
        "workbuddy_cn" => {
            let text = read_text(&adapter.config_path()).ok()?;
            let root: Value = serde_json::from_str(&text).ok()?;
            workbuddy_api_key(&root, settings::DEFAULT_BASE_URL).map(str::to_owned)
        }
        id if id.starts_with("codex") => {
            let home = dirs::home_dir()?;
            let auth = read_json_object(&home.join(".codex/auth.json")).ok()?;
            let token = auth
                .get("OPENAI_API_KEY")
                .and_then(Value::as_str)?
                .trim()
                .to_string();
            (!token.is_empty()).then_some(token)
        }
        _ => None,
    }
}

fn workbuddy_api_key<'a>(root: &'a Value, base_url: &str) -> Option<&'a str> {
    let expected = format!("{}/v1", base_url.trim_end_matches('/'));
    let models = root
        .as_array()
        .or_else(|| root.get("models").and_then(Value::as_array))?;
    models.iter().find_map(|model| {
        // A vendor label alone is not proof that a credential belongs to our gateway.
        let ours = model
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| url.trim_end_matches('/') == expected);
        let secret = first_secret(Some(model), &["apiKey", "api_key", "key", "token"]);
        (ours && model.get("disabled").and_then(Value::as_bool) != Some(true) && !secret.is_empty())
            .then_some(secret)
    })
}

/// Merge a freshly fetched model catalog into an already configured client.
pub fn refresh_model_catalog(
    adapter: Adapter,
    base_url: &str,
    api_key: &str,
    models: &ClientModels,
) -> Result<()> {
    if models.ids.is_empty() {
        return Err(LauncherError::Api(
            "String AI returned no models for this client".to_string(),
        ));
    }
    managed::apply(adapter, base_url, api_key, models, None, || Ok(()))
}

fn catalog_id(adapter_id: &str) -> &str {
    match adapter_id {
        "codex" => "codex_cli",
        "codex_desktop" => "codex_app",
        other => other,
    }
}

pub(crate) fn adapter_by_id(id: &str) -> Result<Adapter> {
    ADAPTERS
        .iter()
        .copied()
        .find(|adapter| adapter.id == id)
        .ok_or_else(|| LauncherError::InvalidInput(format!("unknown client: {id}")))
}

fn uninstall_help_kind(target: &str) -> &'static str {
    if target == "ms-settings:appsfeatures" {
        "system"
    } else {
        "guide"
    }
}

pub fn client_help_target(id: &str, topic: &str) -> Result<&'static str> {
    adapter_by_id(id)?;
    match (id, topic) {
        ("codex_desktop", "install") if cfg!(windows) => {
            Ok("ms-windows-store://pdp/?ProductId=9PLM9XGG6VKS")
        }
        ("claude_desktop", "configure") => {
            Ok("https://claude.com/docs/third-party/claude-desktop/in-app-configuration")
        }
        ("claude_code", "uninstall") => {
            Ok("https://code.claude.com/docs/en/setup#uninstall-claude-code")
        }
        ("workbuddy_cn" | "claude_desktop" | "codex_desktop", "uninstall") if cfg!(windows) => {
            Ok("ms-settings:appsfeatures")
        }
        ("claude_desktop", "uninstall") => {
            Ok("https://support.claude.com/en/articles/10065433-installing-claude-desktop")
        }
        (_, "install") => {
            let site = adapter_by_id(id)?.website;
            if site.is_empty() {
                return Err(LauncherError::InvalidInput(
                    "client has no download page".into(),
                ));
            }
            Ok(site)
        }
        _ => Err(LauncherError::InvalidInput(
            "unsupported client help topic".into(),
        )),
    }
}

fn available_adapter(id: &str) -> Result<Adapter> {
    let adapter = adapter_by_id(id)?;
    if adapter.kind == "coming_soon" {
        return Err(LauncherError::Unsupported(format!(
            "{} is coming soon",
            adapter.name
        )));
    }
    Ok(adapter)
}

impl Adapter {
    fn config_path(self) -> PathBuf {
        let home = dirs::home_dir().unwrap_or_default();
        match self.id {
            "claude_code" => home.join(".claude/settings.json"),
            "workbuddy_cn" => home.join(".workbuddy/models.json"),
            _ => home.join(".codex/config.toml"),
        }
    }

    pub(super) fn managed_files(self) -> Vec<PathBuf> {
        if self.id.starts_with("codex") {
            let home = dirs::home_dir().unwrap_or_default();
            return vec![
                home.join(".codex/config.toml"),
                home.join(".codex/auth.json"),
                home.join(".codex").join(codex::CATALOG_FILE),
            ];
        }
        if matches!(self.id, "workbuddy_cn" | "claude_code") {
            return vec![self.config_path()];
        }
        Vec::new()
    }

    fn detect(self) -> bool {
        match self.id {
            "claude_code" => process::claude_binary().is_some(),
            "codex" => process::codex_binary().is_some(),
            "codex_desktop" | "claude_desktop" => process::desktop_installed(self),
            "workbuddy_cn" => process::desktop_installed(self),
            _ => false,
        }
    }

    pub(super) fn apply(self, base_url: &str, api_key: &str, models: &ClientModels) -> Result<()> {
        match self.id {
            "claude_code" => claude::apply(&self.config_path(), base_url, api_key),
            "codex" | "codex_desktop" => {
                let catalog = models
                    .codex
                    .as_ref()
                    .ok_or(LauncherError::Connection("CONNECTION_NO_MODELS"))?;
                codex::apply_at(
                    self.config_path().parent().unwrap(),
                    base_url,
                    api_key,
                    catalog,
                )
            }
            "workbuddy_cn" => apply_workbuddy(&self.config_path(), base_url, api_key, &models.ids),
            _ => Err(LauncherError::Unsupported(self.id.to_string())),
        }
    }

    fn read_status(self, base_url: &str) -> ClientState {
        match self.id {
            "claude_code" => claude::status(&self.config_path(), base_url),
            "codex" | "codex_desktop" => status_codex(base_url),
            "workbuddy_cn" => status_workbuddy(&self.config_path(), base_url),
            _ => ClientState::default(),
        }
    }
}

fn read_text(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(value) => Ok(value),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(LauncherError::io(path, error)),
    }
}

fn read_json_object(path: &Path) -> Result<Map<String, Value>> {
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str::<Value>(&text)?
        .as_object()
        .cloned()
        .ok_or_else(|| {
            LauncherError::Json(format!("{} must contain a JSON object", path.display()))
        })
}

fn status_codex(base_url: &str) -> ClientState {
    let Some(home) = dirs::home_dir() else {
        return ClientState::default();
    };
    let config_path = home.join(".codex/config.toml");
    let auth_path = home.join(".codex/auth.json");
    let Ok(text) = read_text(&config_path) else {
        return ClientState::default();
    };
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return ClientState::default();
    };
    let selected = doc
        .get("model_provider")
        .and_then(Item::as_str)
        .unwrap_or_default();
    let providers = doc.get("model_providers").and_then(Item::as_table);
    let auth = read_json_object(&auth_path).unwrap_or_default();
    let mut token = auth
        .get("OPENAI_API_KEY")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let wanted = normalize_endpoint(&format!("{}/v1", base_url.trim_end_matches('/')));

    // Resolve the provider table Codex actually selected. Clients may rename
    // the provider, rewrite `base_url` with or without a trailing `/v1`, or
    // store the bearer token inline instead of in auth.json, so tolerate all
    // of those shapes instead of requiring one exact string.
    let selected_table = providers
        .and_then(|table| table.get(selected))
        .and_then(Item::as_table)
        .or_else(|| {
            providers.and_then(|table| {
                table.iter().find_map(|(id, item)| {
                    let table = item.as_table()?;
                    let base = table.get("base_url").and_then(Item::as_str)?;
                    (looks_like_string_ai(id) && normalize_endpoint(base) == wanted)
                        .then_some(table)
                })
            })
        });
    let configured_base = selected_table
        .and_then(|table| table.get("base_url"))
        .and_then(Item::as_str)
        .unwrap_or_default();
    if token.is_empty() {
        token = selected_table
            .and_then(|table| {
                table
                    .get("experimental_bearer_token")
                    .or_else(|| table.get("api_key"))
                    .or_else(|| table.get("bearer_token"))
            })
            .and_then(Item::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
    }
    let ours = !configured_base.is_empty() && normalize_endpoint(configured_base) == wanted;
    if ours && !token.is_empty() {
        return ClientState {
            configured: true,
            key_preview: mask_key(&token),
            ..Default::default()
        };
    }
    ClientState {
        foreign_url: !configured_base.is_empty() && !ours,
        ..Default::default()
    }
}

fn apply_workbuddy(path: &Path, base_url: &str, api_key: &str, models: &[String]) -> Result<()> {
    let existing = read_text(path)?;
    let root = if existing.trim().is_empty() {
        Value::Array(Vec::new())
    } else {
        serde_json::from_str::<Value>(&existing)?
    };
    let (merged, changed) = merge_workbuddy_models(root, base_url, api_key, models)?;
    if !changed {
        return Ok(());
    }
    let mut bytes = serde_json::to_vec_pretty(&merged)?;
    bytes.push(b'\n');
    settings::atomic_write(path, &bytes)
}

fn merge_workbuddy_models(
    mut root: Value,
    base_url: &str,
    api_key: &str,
    model_ids: &[String],
) -> Result<(Value, bool)> {
    let wanted_url = format!("{}/v1", base_url.trim_end_matches('/'));
    let mut wanted = Vec::new();
    for model in model_ids {
        let id = model.trim();
        if !id.is_empty() && !wanted.iter().any(|existing| existing == id) {
            wanted.push(id.to_string());
        }
    }
    if wanted.is_empty() {
        return Err(LauncherError::InvalidInput(
            "String AI returned no models for WorkBuddyCN".to_string(),
        ));
    }

    let models = workbuddy_models_mut(&mut root)?;
    for id in &wanted {
        if models.iter().any(|model| {
            model.get("id").and_then(Value::as_str) == Some(id)
                && !is_string_ai_workbuddy_model(model, &wanted_url)
        }) {
            return Err(LauncherError::Other(format!(
                "WorkBuddyCN already has a non-String-AI model named {id}; no models were changed"
            )));
        }
    }

    let mut changed = false;
    // A different key can return a disjoint model catalog. Update all entries
    // for this gateway so retained models cannot keep using the previous key.
    for model in models.iter_mut() {
        let ours = model
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| url.trim_end_matches('/') == wanted_url);
        if !ours {
            continue;
        }
        let object = model
            .as_object_mut()
            .expect("a model with a URL is an object");
        changed |= upsert_json_string(object, "apiKey", api_key);
        for alias in ["api_key", "key", "token"] {
            if object.contains_key(alias) {
                changed |= upsert_json_string(object, alias, api_key);
            }
        }
    }
    for id in &wanted {
        if let Some(existing) = models
            .iter_mut()
            .find(|model| model.get("id").and_then(Value::as_str) == Some(id))
        {
            let object = existing.as_object_mut().ok_or_else(|| {
                LauncherError::Json("WorkBuddyCN model entries must be objects".to_string())
            })?;
            changed |= upsert_json_string(object, "name", &format!("String AI / {id}"));
            changed |= upsert_json_string(object, "vendor", "String AI");
            changed |= upsert_json_string(object, "url", &wanted_url);
            changed |= upsert_json_string(object, "apiKey", api_key);
            for alias in ["api_key", "key", "token"] {
                if object.contains_key(alias) {
                    changed |= upsert_json_string(object, alias, api_key);
                }
            }
            changed |= upsert_json_bool(object, "useCustomProtocol", false);
            changed |= upsert_json_bool(object, "disabled", false);
            continue;
        }
        models.push(serde_json::json!({
            "id": id,
            "name": format!("String AI / {id}"),
            "vendor": "String AI",
            "url": wanted_url,
            "apiKey": api_key,
            "useCustomProtocol": false,
            "disabled": false
        }));
        changed = true;
    }

    if let Value::Object(object) = &mut root
        && let Some(available) = object.get_mut("availableModels")
    {
        let available = available.as_array_mut().ok_or_else(|| {
            LauncherError::Json("WorkBuddyCN availableModels must be an array".to_string())
        })?;
        for id in &wanted {
            if !available.iter().any(|value| value.as_str() == Some(id)) {
                available.push(Value::String(id.clone()));
                changed = true;
            }
        }
    }
    Ok((root, changed))
}

fn workbuddy_models_mut(root: &mut Value) -> Result<&mut Vec<Value>> {
    match root {
        Value::Array(models) => Ok(models),
        Value::Object(object) => {
            let models = object
                .entry("models".to_string())
                .or_insert_with(|| Value::Array(Vec::new()));
            models.as_array_mut().ok_or_else(|| {
                LauncherError::Json("WorkBuddyCN models must be an array".to_string())
            })
        }
        _ => Err(LauncherError::Json(
            "WorkBuddyCN models.json must contain an array or object".to_string(),
        )),
    }
}

fn is_string_ai_workbuddy_model(model: &Value, wanted_url: &str) -> bool {
    // Ownership comes from the destination, never a mutable display label.
    model
        .get("url")
        .and_then(Value::as_str)
        .is_some_and(|url| normalize_endpoint(url) == normalize_endpoint(wanted_url))
}

fn upsert_json_string(object: &mut Map<String, Value>, key: &str, value: &str) -> bool {
    if object.get(key).and_then(Value::as_str) == Some(value) {
        return false;
    }
    object.insert(key.to_string(), Value::String(value.to_string()));
    true
}

fn upsert_json_bool(object: &mut Map<String, Value>, key: &str, value: bool) -> bool {
    if object.get(key).and_then(Value::as_bool) == Some(value) {
        return false;
    }
    object.insert(key.to_string(), Value::Bool(value));
    true
}

fn status_workbuddy(path: &Path, base_url: &str) -> ClientState {
    let Ok(text) = read_text(path) else {
        return ClientState::default();
    };
    let Ok(root) = serde_json::from_str::<Value>(&text) else {
        return ClientState::default();
    };
    // Display the same enabled gateway credential used by refresh and connection tests.
    let token = workbuddy_api_key(&root, base_url).unwrap_or_default();
    ClientState {
        configured: !token.is_empty(),
        key_preview: mask_key(token),
        ..Default::default()
    }
}

fn mask_key(key: &str) -> String {
    if key.is_empty() {
        String::new()
    } else if key.len() <= 10 {
        "****".to_string()
    } else {
        mask_secret(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "diagnostic: reads this machine's installed clients and configuration"]
    fn measure_local_client_scan() {
        let registry = Registry::default();
        for run in 1..=3 {
            let started = std::time::Instant::now();
            let clients = registry.get_clients(&crate::auth::get_base_url()).unwrap();
            println!(
                "client scan {run}: {} ms, {} clients",
                started.elapsed().as_millis(),
                clients.len()
            );
            assert_eq!(
                clients
                    .iter()
                    .map(|client| client.id.as_str())
                    .collect::<Vec<_>>(),
                ADAPTERS
                    .iter()
                    .map(|adapter| adapter.id)
                    .collect::<Vec<_>>()
            );
        }
        for id in ["codex", "codex_desktop", "workbuddy_cn"] {
            let started = std::time::Instant::now();
            let client = registry
                .get_client(id, &crate::auth::get_base_url())
                .unwrap();
            println!("selected client {id}: {} ms", started.elapsed().as_millis());
            assert_eq!(client.id, id);
        }
    }

    #[test]
    fn targeted_inspection_rejects_unknown_clients() {
        assert!(
            Registry::default()
                .get_client("unknown", "https://example.invalid")
                .is_err()
        );
    }

    #[test]
    fn unavailable_client_status_does_not_offer_restart_or_setup() {
        let adapter = adapter_by_id("claude_desktop").unwrap();
        let status = Registry::client_status(
            adapter,
            "https://example.invalid",
            &CatalogState::default(),
            None,
        )
        .unwrap();
        assert_eq!(status.id, "claude_desktop");
        assert!(!status.enabled && !status.can_restart && !status.uninstallable);
        assert!(status.config_path.is_empty());
        assert_eq!(status.website, "https://claude.com/download");
    }

    #[test]
    fn cancelled_setup_does_not_stay_current_and_blocks_another_claim() {
        let registry = Registry::default();
        let generation = registry.claim_setup("codex").unwrap();
        assert!(registry.setup_is_current("codex", generation));
        registry.cancel_client_setup("codex");
        assert!(!registry.setup_is_current("codex", generation));
        assert!(registry.claim_setup("codex").is_err());
        registry.finish_setup("codex");
        assert!(registry.claim_setup("codex").is_ok());
    }

    #[test]
    fn registry_contains_product_clients() {
        assert_eq!(
            ADAPTERS
                .iter()
                .map(|adapter| adapter.id)
                .collect::<Vec<_>>(),
            [
                "codex",
                "codex_desktop",
                "workbuddy_cn",
                "claude_code",
                "claude_desktop"
            ]
        );
    }

    #[test]
    fn catalog_ids_match_server_contract() {
        assert_eq!(catalog_id("codex"), "codex_cli");
        assert_eq!(catalog_id("codex_desktop"), "codex_app");
    }

    fn ready_catalogs() -> (ToolCatalog, ConfigTemplates) {
        let routing = crate::types::RoutingSummary {
            status: "ready".into(),
            ..Default::default()
        };
        let mut tool = ToolCatalog {
            routing: routing.clone(),
            ..Default::default()
        };
        let mut templates = ConfigTemplates {
            routing,
            ..Default::default()
        };
        for adapter in ADAPTERS
            .iter()
            .filter(|adapter| adapter.id != "claude_desktop")
        {
            tool.tools.insert(
                catalog_id(adapter.id).into(),
                crate::types::ToolCatalogTool {
                    status: "stable".into(),
                    ..Default::default()
                },
            );
            let id = if adapter.id == "codex_desktop" {
                "codex"
            } else {
                adapter.id
            };
            templates.tools.insert(
                id.into(),
                crate::types::ToolTemplate {
                    enabled: true,
                    status: "stable".into(),
                    ..Default::default()
                },
            );
        }
        (tool, templates)
    }

    #[test]
    fn existing_key_adapters_are_independent_of_default_key_catalogs() {
        let registry = Registry::default();
        for status in ["ready", "not_configured", "invalid", "unknown", ""] {
            let (mut tool, mut templates) = ready_catalogs();
            tool.routing.status = status.into();
            templates.routing.status = status.into();
            for entry in tool.tools.values_mut() {
                entry.status = "disabled".into();
            }
            for entry in templates.tools.values_mut() {
                entry.status = "disabled".into();
                entry.enabled = false;
            }
            registry.set_catalogs(Some(tool), Some(templates), None);
            for id in ["codex", "codex_desktop", "workbuddy_cn"] {
                assert!(registry.ensure_setup_available(id).is_ok());
            }
        }
        registry.clear_catalogs();
        for id in ["codex", "codex_desktop", "workbuddy_cn"] {
            assert!(registry.ensure_setup_available(id).is_ok());
        }
        assert!(registry.ensure_setup_available("unknown").is_err());
        assert!(registry.ensure_setup_available("claude_desktop").is_err());
    }

    #[test]
    fn unfinished_claude_adapter_still_requires_ready_catalog_and_template() {
        let registry = Registry::default();
        assert!(registry.ensure_setup_available("claude_code").is_err());
        let (tool, templates) = ready_catalogs();
        registry.set_catalogs(Some(tool.clone()), Some(templates.clone()), None);
        for adapter in ADAPTERS
            .iter()
            .filter(|adapter| adapter.id != "claude_desktop")
        {
            assert!(registry.ensure_setup_available(adapter.id).is_ok());
        }
        assert!(matches!(
            registry.ensure_setup_available("claude_desktop"),
            Err(LauncherError::ClientUnavailable("CLIENT_NOT_AVAILABLE"))
        ));
        for status in ["disabled", "coming_soon", "unknown", ""] {
            let mut changed = tool.clone();
            changed.tools.get_mut("claude_code").unwrap().status = status.into();
            registry.set_catalogs(Some(changed), Some(templates.clone()), None);
            assert!(matches!(
                registry.ensure_setup_available("claude_code"),
                Err(LauncherError::ClientUnavailable("CLIENT_NOT_AVAILABLE"))
            ));
        }
        let mut disabled_template = templates.clone();
        disabled_template
            .tools
            .get_mut("claude_code")
            .unwrap()
            .enabled = false;
        registry.set_catalogs(Some(tool.clone()), Some(disabled_template), None);
        assert!(registry.ensure_setup_available("claude_code").is_err());
        registry.set_catalogs(Some(tool), None, None);
        assert!(registry.ensure_setup_available("claude_code").is_err());
    }

    #[test]
    fn incomplete_claude_support_blocks_setup_before_file_writes() {
        let registry = Registry::default();
        for (status, code) in [
            ("not_configured", "LAUNCHER_ROUTING_NOT_CONFIGURED"),
            ("invalid", "LAUNCHER_ROUTING_INVALID"),
            ("unknown", "CATALOG_UNAVAILABLE"),
        ] {
            let (mut tool, templates) = ready_catalogs();
            tool.routing.status = status.into();
            registry.set_catalogs(Some(tool), Some(templates), None);
            assert!(
                matches!(registry.one_click_setup("claude_code", settings::DEFAULT_BASE_URL, "never-write", &ClientModels::default(), 9, 0), Err(LauncherError::ClientUnavailable(actual)) if actual == code)
            );
        }
        let (tool, templates) = ready_catalogs();
        registry.set_catalogs(Some(tool), Some(templates), None);
        assert!(registry.ensure_setup_available("claude_code").is_ok());
        registry.set_catalogs(None, None, None);
        assert!(matches!(
            registry.ensure_setup_available("claude_code"),
            Err(LauncherError::ClientUnavailable("CATALOG_UNAVAILABLE"))
        ));
    }

    #[test]
    fn claude_cli_adapter_exists_but_desktop_remains_unavailable() {
        assert!(available_adapter("claude_code").is_ok());
        assert!(available_adapter("claude_desktop").is_ok());
        assert!(
            Registry::default()
                .ensure_setup_available("claude_desktop")
                .is_err()
        );
        assert!(
            Registry::default()
                .one_click_setup(
                    "claude_code",
                    settings::DEFAULT_BASE_URL,
                    "test-key",
                    &ClientModels::default(),
                    9,
                    0,
                )
                .is_err()
        );
    }

    #[tokio::test]
    async fn claude_direct_uninstall_requires_verified_ownership() {
        let registry = Registry::default();
        assert!(registry.plan_tool_uninstall("claude_code").await.is_err());
        assert!(
            registry
                .plan_tool_uninstall("claude_desktop")
                .await
                .is_err()
        );
    }

    #[test]
    fn maintenance_actions_are_allowlisted_and_do_not_delete_files() {
        assert_eq!(uninstall_help_kind("ms-settings:appsfeatures"), "system");
        assert_eq!(
            uninstall_help_kind(client_help_target("claude_code", "uninstall").unwrap()),
            "guide"
        );
        assert!(client_help_target("unknown", "uninstall").is_err());
        assert!(client_help_target("claude_code", "arbitrary").is_err());
        assert!(
            client_help_target("claude_code", "uninstall")
                .unwrap()
                .starts_with("https://code.claude.com/")
        );
        assert!(
            client_help_target("claude_desktop", "configure")
                .unwrap()
                .starts_with("https://claude.com/")
        );
        #[cfg(windows)]
        assert_eq!(
            client_help_target("workbuddy_cn", "uninstall").unwrap(),
            "ms-settings:appsfeatures"
        );
    }

    #[test]
    fn action_lock_rejects_overlap_and_releases_on_error() {
        let active = AtomicBool::new(false);
        {
            let _guard = ActionGuard::acquire(&active).unwrap();
            assert!(matches!(
                ActionGuard::acquire(&active),
                Err(LauncherError::Installation("INSTALL_BUSY"))
            ));
        }
        assert!(ActionGuard::acquire(&active).is_ok());
    }

    #[test]
    fn codex_toml_merge_preserves_unknown_settings() {
        let mut doc = "approval_policy = \"on-request\"\n"
            .parse::<DocumentMut>()
            .unwrap();
        doc["model_provider"] = value(PROVIDER_ID);
        assert!(doc.to_string().contains("approval_policy = \"on-request\""));
    }

    #[test]
    fn codex_key_switch_replaces_disk_credentials_and_preserves_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("config.toml"),
            "approval_policy = \"on-request\"\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("auth.json"),
            r#"{"OPENAI_API_KEY":"old-key","unknown":7}"#,
        )
        .unwrap();
        let catalog = codex::Catalog::parse(serde_json::json!({"models":[{
            "slug":"test-model", "visibility":"list", "supported_in_api":true
        }]}))
        .unwrap();
        for key in ["replacement-one", "replacement-two"] {
            codex::apply_at(dir.path(), "https://www.string.ink", key, &catalog).unwrap();
            let auth = read_json_object(&dir.path().join("auth.json")).unwrap();
            assert_eq!(auth["OPENAI_API_KEY"], key);
            assert_eq!(auth["unknown"], 7);
            let doc = read_text(&dir.path().join("config.toml"))
                .unwrap()
                .parse::<DocumentMut>()
                .unwrap();
            assert_eq!(doc["model_provider"].as_str(), Some(PROVIDER_ID));
            assert_eq!(doc["approval_policy"].as_str(), Some("on-request"));
            assert_eq!(
                doc["model_providers"][PROVIDER_ID]["base_url"].as_str(),
                Some("https://www.string.ink/v1")
            );
        }
    }

    #[test]
    fn workbuddy_key_switch_updates_retained_models_without_touching_other_gateways() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let foreign = serde_json::json!({"id":"foreign", "vendor":"String AI", "url":"https://other.example/v1", "apiKey":"personal-key"});
        let root = serde_json::json!({
            "models": [
                {"id":"old-group-model", "url":"https://www.string.ink/v1/", "apiKey":"old-key", "token":"old-key", "unknown":7},
                foreign.clone()
            ],
            "availableModels":["old-group-model", "foreign"],
            "unknownRoot":true
        });
        fs::write(&path, serde_json::to_vec(&root).unwrap()).unwrap();
        let models = vec!["new-group-model".to_string()];
        apply_workbuddy(&path, "https://www.string.ink", "new-key", &models).unwrap();
        let updated: Value = serde_json::from_str(&read_text(&path).unwrap()).unwrap();
        assert_eq!(updated["models"][0]["apiKey"], "new-key");
        assert_eq!(updated["models"][0]["token"], "new-key");
        assert_eq!(updated["models"][0]["unknown"], 7);
        assert_eq!(updated["models"][1], foreign);
        assert_eq!(updated["models"][2]["apiKey"], "new-key");
        assert_eq!(updated["unknownRoot"], true);
        assert_eq!(
            workbuddy_api_key(&updated, "https://www.string.ink"),
            Some("new-key")
        );
        let (again, changed) = merge_workbuddy_models(
            updated.clone(),
            "https://www.string.ink",
            "new-key",
            &models,
        )
        .unwrap();
        assert!(!changed);
        assert_eq!(again, updated);
    }

    #[test]
    fn workbuddy_merge_appends_without_replacing_existing_models() {
        let root = serde_json::json!({
            "models": [{"id": "personal-model", "vendor": "Personal", "unknown": 7}],
            "availableModels": ["personal-model"],
            "unknownRoot": true
        });
        let (merged, changed) = merge_workbuddy_models(
            root,
            "https://www.string.ink",
            "sk-test-secret",
            &["gpt-5.5".to_string()],
        )
        .unwrap();
        assert!(changed);
        assert_eq!(merged["models"][0]["id"], "personal-model");
        assert_eq!(merged["models"][0]["unknown"], 7);
        assert_eq!(merged["models"][1]["id"], "gpt-5.5");
        assert_eq!(
            merged["availableModels"],
            serde_json::json!(["personal-model", "gpt-5.5"])
        );
        assert_eq!(merged["unknownRoot"], true);
    }

    #[test]
    fn workbuddy_merge_rejects_foreign_same_id_without_changes() {
        let root = serde_json::json!([
            {"id": "gpt-5.5", "vendor": "Personal", "url": "https://example.com/v1"}
        ]);
        assert!(
            merge_workbuddy_models(
                root,
                "https://www.string.ink",
                "sk-test-secret",
                &["gpt-5.5".to_string()],
            )
            .is_err()
        );
    }

    #[test]
    fn workbuddy_key_switch_accepts_custom_vendor_on_string_ai_endpoint() {
        for endpoint in ["https://www.string.ink/v1", "https://www.string.ink/v1/"] {
            for object_root in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("models.json");
                let model = serde_json::json!({
                    "id": "gemini-3.8-flash",
                    "name": "gemini-3.8-flash",
                    "vendor": "Custom",
                    "url": endpoint,
                    "apiKey": "old-key",
                    "supportsToolCall": true,
                    "supportsImages": true,
                    "supportsReasoning": false,
                    "useCustomProtocol": false
                });
                let foreign = serde_json::json!({
                    "id": "personal-model",
                    "vendor": "Personal",
                    "url": "https://other.example/v1",
                    "apiKey": "personal-key"
                });
                let models = serde_json::json!([model, foreign.clone()]);
                let root = if object_root {
                    serde_json::json!({
                        "models": models,
                        "availableModels": ["gemini-3.8-flash", "personal-model"],
                        "unknownRoot": true
                    })
                } else {
                    models
                };
                fs::write(&path, serde_json::to_vec(&root).unwrap()).unwrap();
                assert!(status_workbuddy(&path, settings::DEFAULT_BASE_URL).configured);

                let ids = vec!["gemini-3.8-flash".to_string()];
                apply_workbuddy(&path, settings::DEFAULT_BASE_URL, "new-key", &ids).unwrap();

                let updated: Value = serde_json::from_str(&read_text(&path).unwrap()).unwrap();
                let models = if object_root {
                    assert_eq!(updated["availableModels"], root["availableModels"]);
                    assert_eq!(updated["unknownRoot"], true);
                    updated["models"].as_array().unwrap()
                } else {
                    updated.as_array().unwrap()
                };
                assert_eq!(models.len(), 2);
                assert_eq!(models[0]["id"], "gemini-3.8-flash");
                assert_eq!(models[0]["apiKey"], "new-key");
                assert_eq!(models[0]["supportsToolCall"], true);
                assert_eq!(models[0]["supportsImages"], true);
                assert_eq!(models[0]["supportsReasoning"], false);
                assert_eq!(models[1], foreign);
                assert_eq!(
                    workbuddy_api_key(&updated, settings::DEFAULT_BASE_URL),
                    Some("new-key")
                );
                let saved = fs::read(&path).unwrap();
                apply_workbuddy(&path, settings::DEFAULT_BASE_URL, "new-key", &ids).unwrap();
                assert_eq!(fs::read(&path).unwrap(), saved);
            }
        }
    }

    #[test]
    fn workbuddy_key_switch_keeps_file_unchanged_on_foreign_id_conflict() {
        for endpoint in [
            "https://other.example/v1",
            "https://www.string.ink.evil.example/v1",
            "http://www.string.ink/v1",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("models.json");
            let root = serde_json::json!([
                {"id": "ours", "vendor": "String AI", "url": "https://www.string.ink/v1", "apiKey": "old-key"},
                {"id": "gemini-3.8-flash", "vendor": "Custom", "url": endpoint, "apiKey": "personal-key"}
            ]);
            let original = serde_json::to_vec(&root).unwrap();
            fs::write(&path, &original).unwrap();
            let result = apply_workbuddy(
                &path,
                settings::DEFAULT_BASE_URL,
                "new-key",
                &["ours".to_string(), "gemini-3.8-flash".to_string()],
            );
            assert!(result.is_err());
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }

    #[test]
    fn workbuddy_status_uses_the_same_enabled_gateway_key_as_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let root = serde_json::json!([
            {"id":"foreign","vendor":"String AI","url":"https://other.example/v1","apiKey":"foreign-secret-value"},
            {"id":"disabled","url":"https://www.string.ink/v1","apiKey":"disabled-secret-value","disabled":true},
            {"id":"empty","url":"https://www.string.ink/v1","apiKey":""},
            {"id":"ours","vendor":"Custom","url":"https://www.string.ink/v1/","token":"active-secret-value"}
        ]);
        fs::write(&path, root.to_string()).unwrap();
        let state = status_workbuddy(&path, settings::DEFAULT_BASE_URL);
        assert!(state.configured);
        assert_eq!(
            state.key_preview,
            mask_key(workbuddy_api_key(&root, settings::DEFAULT_BASE_URL).unwrap())
        );
        fs::write(
            &path,
            serde_json::json!([root[0].clone(), root[1].clone(), root[2].clone()]).to_string(),
        )
        .unwrap();
        assert!(!status_workbuddy(&path, settings::DEFAULT_BASE_URL).configured);
    }

    #[test]
    fn workbuddy_same_vendor_never_authorizes_foreign_model_replacement() {
        for url in [
            "https://other.example/v1",
            "http://www.string.ink/v1",
            "https://www.string.ink/v1?other=1",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("models.json");
            let original = serde_json::json!([{"id":"model-a","vendor":"String AI","url":url,"apiKey":"personal-key"}]).to_string();
            fs::write(&path, &original).unwrap();
            assert!(
                apply_workbuddy(
                    &path,
                    settings::DEFAULT_BASE_URL,
                    "new-key",
                    &["model-a".into()]
                )
                .is_err()
            );
            assert_eq!(read_text(&path).unwrap(), original);
        }
    }

    #[test]
    fn workbuddy_duplicate_id_checks_every_gateway_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let ours = serde_json::json!({"id":"model-a","vendor":"String AI","url":"https://www.string.ink/v1","apiKey":"old-key"});
        let foreign = serde_json::json!({"id":"model-a","vendor":"Personal","url":"https://other.example/v1","apiKey":"personal-key"});
        for models in [
            serde_json::json!([ours.clone(), foreign.clone()]),
            serde_json::json!([foreign.clone(), ours.clone()]),
        ] {
            let original = models.to_string();
            fs::write(&path, &original).unwrap();
            assert!(
                apply_workbuddy(
                    &path,
                    settings::DEFAULT_BASE_URL,
                    "new-key",
                    &["model-a".into()]
                )
                .is_err()
            );
            assert_eq!(read_text(&path).unwrap(), original);
        }
    }

    #[test]
    fn workbuddy_canonicalized_model_updates_all_existing_key_aliases() {
        let root = serde_json::json!([{"id":"model-a","vendor":"Custom","url":"https://www.string.ink/","api_key":"old","token":"old"}]);
        let (updated, changed) = merge_workbuddy_models(
            root,
            settings::DEFAULT_BASE_URL,
            "new-key",
            &["model-a".into()],
        )
        .unwrap();
        assert!(changed);
        assert_eq!(updated[0]["url"], "https://www.string.ink/v1");
        for field in ["apiKey", "api_key", "token"] {
            assert_eq!(updated[0][field], "new-key");
        }
        assert_eq!(
            workbuddy_api_key(&updated, settings::DEFAULT_BASE_URL),
            Some("new-key")
        );
    }

    #[test]
    fn workbuddy_merge_is_idempotent_for_string_ai_models() {
        let models = vec!["gpt-5.5".to_string()];
        let (once, changed) = merge_workbuddy_models(
            Value::Array(Vec::new()),
            "https://www.string.ink",
            "sk-test-secret",
            &models,
        )
        .unwrap();
        assert!(changed);
        let (twice, changed) = merge_workbuddy_models(
            once.clone(),
            "https://www.string.ink",
            "sk-test-secret",
            &models,
        )
        .unwrap();
        assert!(!changed);
        assert_eq!(once, twice);
    }

    #[test]
    fn workbuddy_credentials_are_selected_by_destination_not_position_or_vendor() {
        let models = serde_json::json!([
            {"id":"foreign", "vendor":"String AI", "url":"https://other.example/v1", "apiKey":"foreign-secret"},
            {"id":"disabled", "url":"https://www.string.ink/v1", "apiKey":"disabled-secret", "disabled":true},
            {"id":"ours", "url":"https://www.string.ink/v1/", "apiKey":"our-secret"}
        ]);
        assert_eq!(
            workbuddy_api_key(&models, settings::DEFAULT_BASE_URL),
            Some("our-secret")
        );
        let object = serde_json::json!({"models":models});
        assert_eq!(
            workbuddy_api_key(&object, settings::DEFAULT_BASE_URL),
            Some("our-secret")
        );
        assert!(workbuddy_api_key(&object, "https://other-destination.example").is_none());
    }

    #[test]
    fn workbuddy_never_falls_back_to_an_unrelated_credential() {
        for root in [
            serde_json::json!([{"vendor":"String AI","apiKey":"foreign"}]),
            serde_json::json!([{"url":"http://www.string.ink/v1","apiKey":"insecure"}]),
            serde_json::json!([{"url":"https://www.string.ink.evil.example/v1","apiKey":"foreign"}]),
            serde_json::json!([{"url":"https://www.string.ink/v1","apiKey":"","token":""}]),
        ] {
            assert!(workbuddy_api_key(&root, settings::DEFAULT_BASE_URL).is_none());
        }
    }
}
