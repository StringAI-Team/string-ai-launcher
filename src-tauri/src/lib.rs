mod api_client;
mod auth;
mod callback;
mod connection;
mod credstore;
mod error;
mod key_selection;
mod resources;
mod settings;
mod tools;
mod types;
mod updates;

use std::sync::{Arc, Mutex};

use api_client::{AuthExchangeRequest, AuthStartRequest, LauncherApiClient};
use callback::CallbackServer;
use error::{CommandError, CommandResult, LauncherError, Result};
use tauri::{Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;
use tools::Registry;
use types::{
    AuthCallback, ClientStatus, KeysResult, Profile, SessionSummary, SetupResult, Snapshot,
    ToolActionPlan,
};

const KEY_MANAGEMENT_URL: &str = "https://www.string.ink/keys";

struct AppState {
    registry: Arc<Registry>,
    login_cancel: Mutex<Option<oneshot::Sender<()>>>,
}

#[tauri::command]
fn get_update_settings(app: tauri::AppHandle) -> updates::UpdateSettings {
    updates::get_settings(&app)
}

#[tauri::command]
fn set_auto_check_updates(
    app: tauri::AppHandle,
    enabled: bool,
) -> CommandResult<updates::UpdateSettings> {
    command(updates::set_auto_check(enabled).map(|mut value| {
        value.current_version = app.package_info().version.to_string();
        value
    }))
}

#[tauri::command]
async fn check_launcher_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, updates::UpdateState>,
) -> CommandResult<Option<updates::UpdateInfo>> {
    command(updates::check(&app, state.inner()).await)
}

#[tauri::command]
async fn install_launcher_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, updates::UpdateState>,
) -> CommandResult<()> {
    command(updates::install(&app, state.inner()).await)
}

#[tauri::command]
fn restart_launcher(
    app: tauri::AppHandle,
    state: tauri::State<'_, updates::UpdateState>,
) -> CommandResult<()> {
    command(updates::install_and_restart(&app, state.inner()))
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            registry: Arc::new(Registry::default()),
            login_cancel: Mutex::new(None),
        }
    }
}

fn command<T>(result: Result<T>) -> CommandResult<T> {
    result.map_err(CommandError::from)
}

async fn run_blocking<T, F>(task: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|error| LauncherError::Other(format!("background task failed: {error}")))?
}

#[tauri::command]
fn get_session() -> SessionSummary {
    auth::session_summary()
}

#[tauri::command]
fn get_launch_at_login(app: tauri::AppHandle) -> CommandResult<bool> {
    command(
        app.autolaunch()
            .is_enabled()
            .map_err(|error| LauncherError::Other(error.to_string())),
    )
}

#[tauri::command]
fn set_launch_at_login(app: tauri::AppHandle, enabled: bool) -> CommandResult<()> {
    command((|| {
        let manager = app.autolaunch();
        if enabled {
            manager.enable()
        } else {
            manager.disable()
        }
        .map_err(|error| LauncherError::Other(error.to_string()))?;

        let mut current = settings::load();
        current.launch_at_login = enabled;
        settings::save(&current)
    })())
}

#[tauri::command]
async fn get_snapshot(state: tauri::State<'_, AppState>) -> CommandResult<Snapshot> {
    command(snapshot(&state.registry).await)
}

async fn snapshot(registry: &Registry) -> Result<Snapshot> {
    // A failed refresh must not leave stale configuration permissions active.
    registry.set_catalogs(None, None, None);
    let session = auth::session_summary();
    let mut result = Snapshot {
        session: Some(session),
        keychain: auth::keychain_status(),
        ..Default::default()
    };
    let Ok(mut client) = LauncherApiClient::from_saved_session() else {
        return Ok(result);
    };
    let Ok(mut me) = client.me().await else {
        return Ok(result);
    };
    if me.user.avatar_url.trim().is_empty()
        && let Ok(avatar_url) = client.user_avatar_url().await
    {
        me.user.avatar_url = avatar_url;
    }
    result.me = Some(me);
    let Ok(tool_catalog) = client.tool_catalog().await else {
        return Ok(result);
    };
    result.tool_catalog = Some(tool_catalog.clone());
    let Ok(config_templates) = client.config_templates().await else {
        return Ok(result);
    };
    result.config_templates = Some(config_templates.clone());
    let Ok(install_catalog) = client.install_catalog().await else {
        return Ok(result);
    };
    result.install_catalog = Some(install_catalog.clone());
    registry.set_catalogs(
        Some(tool_catalog),
        Some(config_templates),
        Some(install_catalog),
    );
    Ok(result)
}

#[tauri::command]
fn set_base_url(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    base_url: String,
) -> CommandResult<()> {
    command((|| {
        let normalized = settings::normalize_base_url(&base_url)?;
        let mut current = settings::load();
        current.base_url = normalized;
        settings::save(&current)?;
        auth::clear_session()?;
        state.registry.clear_catalogs();
        app.emit("snapshot:ready", auth::session_summary())
            .map_err(|error| LauncherError::Other(error.to_string()))?;
        Ok(())
    })())
}

#[tauri::command]
async fn start_login(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> CommandResult<String> {
    command(start_login_inner(app, state.inner()).await)
}

async fn start_login_inner(app: tauri::AppHandle, state: &AppState) -> Result<String> {
    cancel_login_inner(state);
    let callback_server = CallbackServer::bind().await?;
    let redirect_uri = callback_server.redirect_uri();
    let verifier = auth::random_url_token(48);
    let device_id = auth::get_or_create_device_id()?;
    let base_url = auth::get_base_url();
    let client = LauncherApiClient::public(&base_url)?;
    let response = client
        .auth_start(&AuthStartRequest {
            client_id: auth::CLIENT_ID.to_string(),
            redirect_uri: redirect_uri.clone(),
            code_challenge: auth::pkce_challenge(&verifier),
            code_challenge_method: auth::CODE_CHALLENGE_METHOD.to_string(),
            device_id: device_id.clone(),
            platform: std::env::consts::OS.to_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        })
        .await?;
    let expected_state = response.state.clone();
    auth::save_pending(&types::PendingAuth {
        base_url,
        redirect_uri,
        state: response.state,
        code_verifier: verifier,
        device_id,
        expires_at: response.expires_at,
    })?;
    let (cancel_tx, cancel_rx) = oneshot::channel();
    *state.login_cancel.lock().expect("login cancel lock") = Some(cancel_tx);
    let auth_url = response.auth_url;
    let task_app = app.clone();
    tauri::async_runtime::spawn(async move {
        match callback_server.wait(cancel_rx, expected_state).await {
            Ok(callback) => {
                if let Err(error) = complete_login(task_app.clone(), callback).await {
                    let _ = task_app.emit("auth:error", CommandError::from(error));
                }
            }
            Err(LauncherError::Other(message)) if message == "login cancelled" => {}
            Err(error) => {
                let _ = task_app.emit("auth:error", CommandError::from(error));
            }
        }
    });
    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|error| LauncherError::Other(error.to_string()))?;
    Ok(auth_url)
}

#[tauri::command]
fn cancel_login(state: tauri::State<'_, AppState>) -> CommandResult<()> {
    cancel_login_inner(state.inner());
    command(auth::clear_pending())
}

fn cancel_login_inner(state: &AppState) {
    if let Some(sender) = state.login_cancel.lock().expect("login cancel lock").take() {
        let _ = sender.send(());
    }
}

async fn complete_login(app: tauri::AppHandle, callback: AuthCallback) -> Result<()> {
    let pending = auth::load_pending()?;
    auth::validate_callback(&callback, &pending)?;
    let client = LauncherApiClient::public(&pending.base_url)?;
    let result = client
        .auth_exchange(&AuthExchangeRequest {
            code: callback.code,
            state: callback.state,
            code_verifier: pending.code_verifier,
            redirect_uri: if pending.redirect_uri.trim().is_empty() {
                auth::LEGACY_REDIRECT_URI.to_string()
            } else {
                pending.redirect_uri
            },
            device_id: pending.device_id,
        })
        .await?;
    auth::save_session(&result.access_token, &result.refresh_token)?;
    let _ = auth::clear_pending();
    let _ = auth::clear_callback();
    let state = app.state::<AppState>();
    *state.login_cancel.lock().expect("login cancel lock") = None;
    let value = snapshot(&state.registry).await?;
    app.emit("auth:logged-in", value)
        .map_err(|error| LauncherError::Other(error.to_string()))?;
    Ok(())
}

#[tauri::command]
fn open_key_management_page(app: tauri::AppHandle) -> CommandResult<()> {
    command(
        app.opener()
            .open_url(KEY_MANAGEMENT_URL, None::<&str>)
            .map_err(|error| LauncherError::Other(error.to_string())),
    )
}

#[tauri::command]
async fn logout(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    let registry = state.registry.clone();
    let result = run_blocking(move || {
        auth::clear_session()?;
        registry.clear_catalogs();
        Ok(())
    })
    .await;
    if result.is_ok() {
        app.emit("snapshot:ready", auth::session_summary())
            .map_err(|error| CommandError::from(LauncherError::Other(error.to_string())))?;
    }
    command(result)
}

#[tauri::command]
async fn get_profile() -> CommandResult<Profile> {
    let result = async {
        let mut client = LauncherApiClient::from_saved_session()?;
        let mut profile = client.profile().await?;
        if profile.user.avatar_url.trim().is_empty()
            && let Ok(avatar_url) = client.user_avatar_url().await
        {
            profile.user.avatar_url = avatar_url;
        }
        Ok(profile)
    }
    .await;
    command(result)
}

#[tauri::command]
async fn get_keys() -> CommandResult<KeysResult> {
    let result = async {
        let mut client = LauncherApiClient::from_saved_session()?;
        client.keys().await
    }
    .await;
    command(result)
}

#[tauri::command]
async fn get_connection_models(client_id: String) -> CommandResult<Vec<String>> {
    command(
        async {
            let config = run_blocking(move || tools::connection_config(&client_id)).await?;
            connection::models(&config).await
        }
        .await,
    )
}

#[tauri::command]
async fn test_connection(
    client_id: String,
    model: String,
) -> CommandResult<connection::ConnectionResult> {
    command(
        async {
            let config = run_blocking(move || tools::connection_config(&client_id)).await?;
            connection::test(&config, &model).await
        }
        .await,
    )
}

#[tauri::command]
async fn list_resources() -> CommandResult<Vec<resources::ResourceEntry>> {
    command(run_blocking(resources::list).await)
}

#[tauri::command]
async fn backup_resources() -> CommandResult<String> {
    command(run_blocking(resources::backup).await)
}

#[tauri::command]
async fn set_resource_enabled(
    id: String,
    enabled: bool,
) -> CommandResult<resources::ResourceEntry> {
    command(run_blocking(move || resources::set_enabled(&id, enabled)).await)
}

#[tauri::command]
async fn install_string_mcp(
    client: String,
    key_id: i64,
) -> CommandResult<resources::ResourceEntry> {
    command(
        async {
            let mut api = LauncherApiClient::from_saved_session()?;
            let keys = api.keys().await?;
            let selected = keys
                .keys
                .iter()
                .find(|key| key.id == key_id)
                .ok_or(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"))?;
            resources::validate_string_key(selected)?;
            let key = api.existing_api_key(key_id).await?;
            if key.api_key.id != key_id
                || key.api_key.status != "active"
                || key.api_key.purpose != "api"
            {
                return Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"));
            }
            if !key.api_key.secret_returned || key.api_key.secret.trim().is_empty() {
                return Err(LauncherError::MissingSecret);
            }
            let base_url = auth::get_base_url();
            run_blocking(move || {
                resources::install_string_mcp(&client, &base_url, &key.api_key.secret)
            })
            .await
        }
        .await,
    )
}

#[tauri::command]
async fn get_clients(state: tauri::State<'_, AppState>) -> CommandResult<Vec<ClientStatus>> {
    let registry = state.registry.clone();
    let base_url = auth::get_base_url();
    command(run_blocking(move || registry.get_clients(&base_url)).await)
}

#[tauri::command]
async fn get_client(
    state: tauri::State<'_, AppState>,
    client_id: String,
) -> CommandResult<ClientStatus> {
    let registry = state.registry.clone();
    let base_url = auth::get_base_url();
    command(run_blocking(move || registry.get_client(&client_id, &base_url)).await)
}

#[tauri::command]
async fn one_click_setup_with_key_id(
    state: tauri::State<'_, AppState>,
    client_id: String,
    key_id: i64,
) -> CommandResult<SetupResult> {
    let registry = state.registry.clone();
    let generation = match registry.claim_setup(&client_id) {
        Ok(generation) => generation,
        Err(error) => return command(Err(error)),
    };
    let setup_id = client_id.clone();
    let result = async {
        state.registry.ensure_setup_available(&client_id)?;
        let mut client = LauncherApiClient::from_saved_session()?;
        let keys = client.keys().await?;
        let selected = keys
            .keys
            .iter()
            .find(|key| key.id == key_id)
            .ok_or(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"))?;
        key_selection::validate(&client_id, selected)?;
        let key = client.existing_api_key(key_id).await?;
        if key.api_key.id != key_id || key.api_key.status != "active" {
            return Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"));
        }
        if !key.api_key.secret_returned || key.api_key.secret.trim().is_empty() {
            return Err(LauncherError::MissingSecret);
        }
        setup_with_key(
            state.registry.clone(),
            client_id,
            key.api_key.secret,
            key_id,
            generation,
        )
        .await
    }
    .await;
    state.registry.finish_setup(&setup_id);
    command(result)
}

async fn setup_with_key(
    registry: Arc<Registry>,
    client_id: String,
    key: String,
    key_id: i64,
    generation: u64,
) -> Result<SetupResult> {
    if !registry.setup_is_current(&client_id, generation) {
        return Err(LauncherError::Other("SETUP_CANCELLED".to_string()));
    }
    registry.ensure_setup_available(&client_id)?;
    let models = client_models(&client_id, &key).await?;
    let base_url = auth::get_base_url();
    run_blocking(move || {
        registry.one_click_setup(&client_id, &base_url, &key, &models, key_id, generation)
    })
    .await
}

#[tauri::command]
fn cancel_client_setup(state: tauri::State<'_, AppState>, client_id: String) {
    state.registry.cancel_client_setup(&client_id);
}

async fn client_models(client_id: &str, key: &str) -> Result<tools::ClientModels> {
    if matches!(client_id, "codex" | "codex_desktop") {
        let client = LauncherApiClient::from_saved_session()?;
        let catalog = client.codex_models(key).await?;
        return Ok(tools::ClientModels {
            ids: catalog.ids(),
            codex: Some(catalog),
        });
    }
    let ids = if tools::needs_model_catalog(client_id) {
        let client = LauncherApiClient::from_saved_session()?;
        let found = client.list_models(key).await?;
        if found.is_empty() {
            return Err(LauncherError::Api(
                "String AI returned no models for this client".to_string(),
            ));
        }
        found
    } else {
        Vec::new()
    };
    Ok(tools::ClientModels { ids, codex: None })
}

#[tauri::command]
async fn restore_client(
    state: tauri::State<'_, AppState>,
    client_id: String,
) -> CommandResult<bool> {
    let registry = state.registry.clone();
    command(run_blocking(move || registry.restore_client(&client_id)).await)
}

#[tauri::command]
async fn resolve_config_conflict(
    state: tauri::State<'_, AppState>,
    client_id: String,
) -> CommandResult<()> {
    let registry = state.registry.clone();
    command(run_blocking(move || registry.resolve_conflict(&client_id)).await)
}

/// Re-fetch the model catalog for an already configured client.
///
/// The launcher writes the catalog into the client config once, at setup time,
/// so models added on the server later never reach the client on their own.
#[tauri::command]
async fn refresh_client_models(
    state: tauri::State<'_, AppState>,
    client_id: String,
) -> CommandResult<Vec<String>> {
    let result: Result<Vec<String>> = async {
        let adapter = tools::adapter_by_id(&client_id)?;
        let key = tools::stored_api_key(adapter).ok_or(LauncherError::AuthNotConfigured)?;
        let catalog = client_models(&client_id, &key).await?;
        let models = catalog.ids.clone();
        let base_url = auth::get_base_url();
        let registry = state.registry.clone();
        run_blocking(move || registry.refresh_models(&client_id, &base_url, &key, &catalog))
            .await?;
        Ok(models)
    }
    .await;
    command(result)
}

#[tauri::command]
async fn restart_client(state: tauri::State<'_, AppState>, client_id: String) -> CommandResult<()> {
    let registry = state.registry.clone();
    command(run_blocking(move || registry.restart_client(&client_id)).await)
}

#[tauri::command]
async fn close_client(state: tauri::State<'_, AppState>, client_id: String) -> CommandResult<()> {
    let registry = state.registry.clone();
    command(run_blocking(move || registry.close_client(&client_id)).await)
}

#[tauri::command]
async fn open_client(state: tauri::State<'_, AppState>, client_id: String) -> CommandResult<()> {
    let registry = state.registry.clone();
    command(run_blocking(move || registry.launch_client(&client_id)).await)
}

#[tauri::command]
fn open_client_website(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    client_id: String,
) -> CommandResult<()> {
    command((|| {
        let website = state.registry.website(&client_id)?;
        app.opener()
            .open_url(website, None::<&str>)
            .map_err(|error| LauncherError::Other(error.to_string()))
    })())
}

#[tauri::command]
fn open_client_help(app: tauri::AppHandle, client_id: String, topic: String) -> CommandResult<()> {
    command((|| {
        let target = tools::client_help_target(&client_id, &topic)?;
        app.opener()
            .open_url(target, None::<&str>)
            .map_err(|error| LauncherError::Other(error.to_string()))
    })())
}

#[tauri::command]
async fn plan_tool_action(
    state: tauri::State<'_, AppState>,
    tool_id: String,
) -> CommandResult<ToolActionPlan> {
    command(state.registry.plan_tool_action(&tool_id).await)
}

#[tauri::command]
async fn run_tool_action(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    plan_id: String,
) -> CommandResult<()> {
    let event_app = app.clone();
    command(
        state
            .registry
            .run_tool_action(&plan_id, move |progress| {
                let _ = event_app.emit("install:progress", progress);
            })
            .await,
    )
}

#[tauri::command]
async fn plan_tool_uninstall(
    state: tauri::State<'_, AppState>,
    tool_id: String,
) -> CommandResult<ToolActionPlan> {
    command(state.registry.plan_tool_uninstall(&tool_id).await)
}

#[tauri::command]
async fn run_tool_uninstall(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    plan_id: String,
) -> CommandResult<()> {
    let event_app = app.clone();
    command(
        state
            .registry
            .run_tool_uninstall(&plan_id, move |progress| {
                let _ = event_app.emit("uninstall:progress", progress);
            })
            .await,
    )
}

#[tauri::command]
fn cancel_tool_action(state: tauri::State<'_, AppState>, plan_id: String) -> CommandResult<()> {
    command(state.registry.cancel_tool_action(&plan_id))
}

fn redact_deep_link(url: &str) -> String {
    url.split('?').next().unwrap_or(url).to_string()
}

fn handle_deep_link(app: tauri::AppHandle, raw: String) {
    if !raw.starts_with("stringai-launcher://") {
        return;
    }
    log::info!("deep link received: {}?[redacted]", redact_deep_link(&raw));
    let callback = match auth::parse_callback(&raw) {
        Ok(callback) => callback,
        Err(error) => {
            let _ = app.emit("auth:error", CommandError::from(error));
            return;
        }
    };
    let _ = auth::save_callback(&callback);
    tauri::async_runtime::spawn(async move {
        if let Err(error) = complete_login(app.clone(), callback).await {
            let _ = app.emit("auth:error", CommandError::from(error));
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            for arg in args {
                if arg.starts_with("stringai-launcher://") {
                    handle_deep_link(app.clone(), arg);
                    break;
                }
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));
    }

    let log_level = if cfg!(debug_assertions) {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    };

    builder
        .manage(AppState::default())
        .manage(updates::UpdateState::default())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("String AI Launcher")
                .build(),
        )
        .plugin(tauri_plugin_log::Builder::new().level(log_level).build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_deep_link::init())
        .invoke_handler(tauri::generate_handler![
            get_session,
            get_launch_at_login,
            set_launch_at_login,
            get_snapshot,
            get_profile,
            get_keys,
            list_resources,
            backup_resources,
            set_resource_enabled,
            install_string_mcp,
            get_connection_models,
            test_connection,
            set_base_url,
            start_login,
            cancel_login,
            logout,
            open_key_management_page,
            get_clients,
            get_client,
            one_click_setup_with_key_id,
            cancel_client_setup,
            restore_client,
            resolve_config_conflict,
            refresh_client_models,
            restart_client,
            close_client,
            open_client,
            open_client_website,
            open_client_help,
            plan_tool_action,
            run_tool_action,
            plan_tool_uninstall,
            run_tool_uninstall,
            cancel_tool_action,
            get_update_settings,
            set_auto_check_updates,
            check_launcher_update,
            install_launcher_update,
            restart_launcher
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            if let Some(window) = app.get_webview_window("main") {
                window.set_decorations(true)?;
            }

            if !cfg!(debug_assertions) {
                let manager = app.autolaunch();
                let preference = settings::load().launch_at_login;
                let result = if preference {
                    manager.enable()
                } else {
                    manager.disable()
                };
                if let Err(error) = result {
                    log::warn!("failed to apply launch-at-login preference: {error}");
                }
            }

            #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
            if let Err(error) = app.deep_link().register_all() {
                log::warn!("failed to register deep link schemes: {error}");
            }

            let app_handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    if url.scheme() == auth::SCHEME {
                        handle_deep_link(app_handle.clone(), url.to_string());
                        break;
                    }
                }
            });
            let _ = app.emit("snapshot:ready", auth::session_summary());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running String AI Launcher");
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn blocking_native_work_keeps_the_async_runtime_responsive() {
        let work = tokio::spawn(run_blocking(|| {
            std::thread::sleep(Duration::from_millis(120));
            Ok(())
        }));

        tokio::time::timeout(Duration::from_millis(40), async {
            tokio::time::sleep(Duration::from_millis(5)).await;
        })
        .await
        .expect("blocking native work stalled the async runtime");

        work.await.expect("blocking task join failed").unwrap();
    }
}
