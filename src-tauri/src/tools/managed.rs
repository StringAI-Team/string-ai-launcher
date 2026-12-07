use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use chrono::Local;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Adapter, ClientModels};
use crate::error::{LauncherError, Result};
use crate::settings;

static MANAGED_LOCK: Mutex<()> = Mutex::new(());

fn validate_refresh_key(key_id: Option<i64>, current: Option<&str>, fetched: &str) -> Result<()> {
    if key_id.is_none() && current != Some(fetched) {
        return Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"));
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct ManagedInfo {
    pub managed: bool,
    pub conflict: bool,
    pub configured_key_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeyBinding {
    id: i64,
    secret_hash: String,
}

impl KeyBinding {
    fn new(id: i64, secret: &str) -> Self {
        Self {
            id,
            secret_hash: hash_bytes(secret.trim().as_bytes()),
        }
    }

    fn matches(&self, secret: &str) -> bool {
        self.id > 0
            && !secret.trim().is_empty()
            && self.secret_hash == hash_bytes(secret.trim().as_bytes())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManagedFile {
    path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    client_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    original: String,
    had_original: bool,
    #[serde(default)]
    managed_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key_binding: Option<KeyBinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManagedState {
    version: u32,
    #[serde(default)]
    files: BTreeMap<String, ManagedFile>,
}

impl Default for ManagedState {
    fn default() -> Self {
        Self {
            version: 2,
            files: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct Snapshot {
    path: PathBuf,
    data: Vec<u8>,
    existed: bool,
}

pub fn apply(
    adapter: Adapter,
    base_url: &str,
    api_key: &str,
    models: &ClientModels,
    key_id: Option<i64>,
    ensure_current: impl Fn() -> Result<()>,
) -> Result<()> {
    ensure_current()?;
    let _guard = MANAGED_LOCK.lock().expect("managed lock");
    // The pre-lock check can become stale while another managed writer runs.
    // Recheck under the lock before touching configs, backups, or managed state.
    ensure_current()?;
    // Do not let a slow catalog refresh restore a previous key.
    validate_refresh_key(key_id, super::stored_api_key(adapter).as_deref(), api_key)?;
    super::process::config_writable(adapter)?;
    let paths = adapter
        .managed_files()
        .into_iter()
        .filter(|path| !path.as_os_str().is_empty())
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Err(LauncherError::InvalidInput(
            "client has no manageable configuration files".to_string(),
        ));
    }
    let mut state = load_state()?;
    let snapshots = snapshot_files(&paths)?;
    for snapshot in &snapshots {
        let key = clean_key(&snapshot.path);
        if let Some(previous) = state.files.get(&key)
            && hash_bytes(&snapshot.data) != previous.managed_hash
        {
            return Err(LauncherError::Other(format!(
                "configuration was modified by another program: {}",
                snapshot.path.display()
            )));
        }
    }
    for snapshot in &snapshots {
        let key = clean_key(&snapshot.path);
        if state.files.contains_key(&key) {
            continue;
        }
        if snapshot.existed {
            archive_original(&snapshot.path, &snapshot.data)?;
        }
        state.files.insert(
            key,
            ManagedFile {
                path: snapshot.path.display().to_string(),
                client_id: adapter.id.to_string(),
                original: base64::engine::general_purpose::STANDARD.encode(&snapshot.data),
                had_original: snapshot.existed,
                managed_hash: String::new(),
                key_binding: None,
            },
        );
    }
    if let Err(error) = adapter.apply(base_url, api_key, models) {
        let _ = restore_snapshots(&snapshots);
        return Err(error);
    }
    for path in &paths {
        let data = fs::read(path).map_err(|error| LauncherError::io(path, error))?;
        let key = clean_key(path);
        let record = state
            .files
            .get_mut(&key)
            .ok_or_else(|| LauncherError::Other("managed state lost a file".to_string()))?;
        record.managed_hash = hash_bytes(&data);
        record.client_id = adapter.id.to_string();
        if let Some(key_id) = key_id {
            record.key_binding = Some(KeyBinding::new(key_id, api_key));
        }
    }
    if let Err(error) = save_state(&state) {
        let _ = restore_snapshots(&snapshots);
        return Err(error);
    }
    Ok(())
}

pub fn status(adapter: Adapter) -> Result<ManagedInfo> {
    let _guard = MANAGED_LOCK.lock().expect("managed lock");
    let state = load_state()?;
    let mut info = ManagedInfo::default();
    for path in adapter.managed_files() {
        let key = clean_key(&path);
        let Some(record) = state.files.get(&key) else {
            continue;
        };
        info.managed = true;
        let data = match fs::read(&path) {
            Ok(value) => value,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(LauncherError::io(path, error)),
        };
        if hash_bytes(&data) != record.managed_hash {
            info.conflict = true;
        }
    }
    // The ID is valid only while both the managed files and actual credential match.
    // Codex CLI/Desktop share these paths and therefore share this binding.
    if !info.conflict {
        info.configured_key_id = state
            .files
            .get(&clean_key(&adapter.config_path()))
            .and_then(|record| record.key_binding.as_ref())
            .and_then(|binding| {
                super::connection_config(adapter.id)
                    .ok()
                    .filter(|config| binding.matches(&config.api_key))
                    .map(|_| binding.id)
            });
    }
    Ok(info)
}

pub fn release(adapter: Adapter) -> Result<()> {
    let _guard = MANAGED_LOCK.lock().expect("managed lock");
    let mut state = load_state()?;
    let mut changed = false;
    for path in adapter.managed_files() {
        changed |= state.files.remove(&clean_key(&path)).is_some();
    }
    if changed {
        save_state(&state)?;
    }
    Ok(())
}

// Resource edits share Codex's config with model setup. Preserve the model
// binding and carry only resource fields into the restore baseline.
pub(crate) fn write_resource_config(
    home: &Path,
    path: &Path,
    expected: Option<&[u8]>,
    data: &[u8],
) -> Result<()> {
    let _guard = MANAGED_LOCK.lock().expect("managed lock");
    let conflict = || LauncherError::ClientUnavailable("RESOURCE_CONFLICT");
    let current = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(LauncherError::io(path, e)),
    };
    if current.as_deref() != expected {
        return Err(conflict());
    }
    let state_path = home.join(".string-ai-launcher/config-state.json");
    let raw_state = match fs::read(&state_path) {
        Ok(raw) => Some(raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(LauncherError::io(&state_path, e)),
    };
    let mut state: ManagedState = match raw_state {
        Some(ref raw) => serde_json::from_slice(raw)?,
        None => ManagedState::default(),
    };
    let record = state.files.get_mut(&clean_key(path));
    let tracked = record.is_some();
    if let Some(record) = record {
        if record.managed_hash != hash_bytes(expected.unwrap_or_default()) {
            return Err(conflict());
        }
        if path != home.join(".codex/config.toml") {
            return Err(conflict());
        }
        let parse = |bytes: &[u8]| -> Result<toml_edit::DocumentMut> {
            std::str::from_utf8(bytes)
                .map_err(|_| conflict())?
                .parse()
                .map_err(|_| conflict())
        };
        let old = parse(expected.unwrap_or_default())?;
        let new = parse(data)?;
        let mut old_model = old.clone();
        let mut new_model = new.clone();
        for name in ["mcp_servers", "skills"] {
            old_model.remove(name);
            new_model.remove(name);
        }
        if old_model.to_string() != new_model.to_string() {
            return Err(conflict());
        }
        let original = base64::engine::general_purpose::STANDARD
            .decode(&record.original)
            .map_err(|_| conflict())?;
        let mut baseline = parse(&original)?;
        for name in ["mcp_servers", "skills"] {
            let section = |doc: &toml_edit::DocumentMut| {
                let mut exported = toml_edit::DocumentMut::new();
                if let Some(item) = doc.get(name) {
                    exported[name] = item.clone();
                }
                exported.to_string()
            };
            if section(&old) == section(&new) {
                continue;
            }
            match new.get(name) {
                Some(item) => {
                    baseline[name] = item.clone();
                }
                None => {
                    baseline.remove(name);
                }
            }
        }
        let baseline = baseline.to_string();
        record.original = base64::engine::general_purpose::STANDARD.encode(baseline.as_bytes());
        record.had_original |= !baseline.trim().is_empty();
        record.managed_hash = hash_bytes(data);
    }
    let serialized_state = if tracked {
        Some(serde_json::to_vec_pretty(&state)?)
    } else {
        None
    };
    settings::atomic_write(path, data)?;
    if let Some(serialized) = serialized_state {
        if let Err(error) = settings::atomic_write(&state_path, &serialized) {
            if let Some(original) = expected {
                settings::atomic_write(path, original)?;
            } else {
                fs::remove_file(path).map_err(|e| LauncherError::io(path, e))?;
            }
            return Err(error);
        }
    }
    Ok(())
}

pub fn restore_client(adapter: Adapter) -> Result<()> {
    let _guard = MANAGED_LOCK.lock().expect("managed lock");
    let mut state = load_state()?;
    let keys = adapter
        .managed_files()
        .iter()
        .map(|path| clean_key(path))
        .collect::<Vec<_>>();
    restore_records(&mut state, &keys)
}

fn restore_records(state: &mut ManagedState, keys: &[String]) -> Result<()> {
    let records = keys
        .iter()
        .filter_map(|key| state.files.get(key).cloned())
        .collect::<Vec<_>>();
    if records.is_empty() {
        return Ok(());
    }
    let paths = records
        .iter()
        .map(|record| PathBuf::from(&record.path))
        .collect::<Vec<_>>();
    let current = snapshot_files(&paths)?;
    for (snapshot, record) in current.iter().zip(&records) {
        if hash_bytes(&snapshot.data) != record.managed_hash {
            return Err(LauncherError::Other(format!(
                "configuration changed after setup; refusing to overwrite: {}",
                snapshot.path.display()
            )));
        }
    }
    for record in &records {
        let path = PathBuf::from(&record.path);
        if record.had_original {
            let original = base64::engine::general_purpose::STANDARD
                .decode(&record.original)
                .map_err(|error| LauncherError::Json(error.to_string()))?;
            settings::atomic_write(&path, &original)?;
        } else {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    let _ = restore_snapshots(&current);
                    return Err(LauncherError::io(path, error));
                }
            }
        }
        state.files.remove(&clean_key(&path));
    }
    if let Err(error) = save_state(state) {
        let _ = restore_snapshots(&current);
        return Err(error);
    }
    Ok(())
}

fn state_path() -> Result<PathBuf> {
    Ok(settings::launcher_home()?.join("config-state.json"))
}

fn load_state() -> Result<ManagedState> {
    let path = state_path()?;
    let text = match fs::read_to_string(&path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ManagedState::default());
        }
        Err(error) => return Err(LauncherError::io(path, error)),
    };
    let mut state: ManagedState = serde_json::from_str(&text)?;
    state.version = 2;
    Ok(state)
}

fn save_state(state: &ManagedState) -> Result<()> {
    let mut state = state.clone();
    state.version = 2;
    let mut raw = serde_json::to_vec_pretty(&state)?;
    raw.push(b'\n');
    settings::atomic_write(&state_path()?, &raw)
}

fn snapshot_files(paths: &[PathBuf]) -> Result<Vec<Snapshot>> {
    paths
        .iter()
        .map(|path| match fs::read(path) {
            Ok(data) => Ok(Snapshot {
                path: path.clone(),
                data,
                existed: true,
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Snapshot {
                path: path.clone(),
                data: Vec::new(),
                existed: false,
            }),
            Err(error) => Err(LauncherError::io(path, error)),
        })
        .collect()
}

fn restore_snapshots(snapshots: &[Snapshot]) -> Result<()> {
    for snapshot in snapshots {
        if snapshot.existed {
            settings::atomic_write(&snapshot.path, &snapshot.data)?;
        } else {
            match fs::remove_file(&snapshot.path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(LauncherError::io(&snapshot.path, error)),
            }
        }
    }
    Ok(())
}

fn archive_original(path: &Path, content: &[u8]) -> Result<()> {
    let directory = settings::launcher_home()?.join("backups");
    fs::create_dir_all(&directory).map_err(|error| LauncherError::io(&directory, error))?;
    let digest = Sha256::digest(path.to_string_lossy().as_bytes());
    let suffix = hex::encode(&digest[..4]);
    let base = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("config");
    let name = format!(
        "{base}.{suffix}.{}.bak",
        Local::now().format("%Y%m%d-%H%M%S")
    );
    settings::atomic_write(&directory.join(name), content)
}

fn clean_key(path: &Path) -> String {
    path.components().collect::<PathBuf>().display().to_string()
}

fn hash_bytes(content: &[u8]) -> String {
    hex::encode(Sha256::digest(content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_is_rechecked_after_waiting_for_the_managed_lock() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        };
        let registry = Arc::new(super::super::Registry::default());
        let generation = registry.claim_setup("codex").unwrap();
        let guard = MANAGED_LOCK.lock().unwrap();
        let (tx, rx) = mpsc::channel();
        let worker_registry = Arc::clone(&registry);
        let worker = std::thread::spawn(move || {
            let first = AtomicBool::new(true);
            // An unavailable adapter is deliberate: this test must never touch user files.
            let adapter = super::super::adapter_by_id("claude_desktop").unwrap();
            apply(
                adapter,
                "https://example.invalid",
                "test-token",
                &ClientModels::default(),
                Some(7),
                || {
                    let current = worker_registry.setup_is_current("codex", generation);
                    if first.swap(false, Ordering::SeqCst) {
                        tx.send(current).unwrap();
                    }
                    if current {
                        Ok(())
                    } else {
                        Err(LauncherError::Other("SETUP_CANCELLED".into()))
                    }
                },
            )
        });
        let checked = rx.recv_timeout(std::time::Duration::from_secs(10));
        registry.cancel_client_setup("codex");
        drop(guard);
        let result = worker.join().unwrap();
        assert!(checked.unwrap());
        assert_eq!(result.unwrap_err().to_string(), "SETUP_CANCELLED");
        registry.finish_setup("codex");
        assert!(registry.claim_setup("codex").is_ok());
    }

    #[test]
    fn resource_changes_preserve_key_binding_and_model_restore_baseline() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join(".codex/config.toml");
        let original = b"model = 'before'\n";
        let configured = b"model = 'configured'\n[mcp_servers.demo]\ncommand = 'echo'\n";
        settings::atomic_write(&path, configured).unwrap();
        let mut state = ManagedState::default();
        state.files.insert(
            clean_key(&path),
            ManagedFile {
                path: path.display().to_string(),
                client_id: "codex".into(),
                original: base64::engine::general_purpose::STANDARD.encode(original),
                had_original: true,
                managed_hash: hash_bytes(configured),
                key_binding: Some(KeyBinding::new(42, "private")),
            },
        );
        let state_path = home.path().join(".string-ai-launcher/config-state.json");
        settings::atomic_write(&state_path, &serde_json::to_vec(&state).unwrap()).unwrap();
        let modified =
            b"model = 'configured'\n[mcp_servers.demo]\ncommand = 'echo'\nenabled = false\n";
        write_resource_config(home.path(), &path, Some(configured), modified).unwrap();
        let state: ManagedState = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
        let record = &state.files[&clean_key(&path)];
        assert_eq!(record.managed_hash, hash_bytes(modified));
        assert_eq!(record.key_binding.as_ref().unwrap().id, 42);
        let baseline = base64::engine::general_purpose::STANDARD
            .decode(&record.original)
            .unwrap();
        let baseline = String::from_utf8(baseline)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert_eq!(baseline["model"].as_str(), Some("before"));
        assert_eq!(
            baseline["mcp_servers"]["demo"]["enabled"].as_bool(),
            Some(false)
        );
        assert!(
            write_resource_config(home.path(), &path, Some(modified), b"model = 'wrong'\n")
                .is_err()
        );
        assert_eq!(fs::read(path).unwrap(), modified);
    }

    #[test]
    fn refresh_cannot_restore_a_key_replaced_while_catalog_was_loading() {
        assert!(validate_refresh_key(None, Some("new-key"), "old-key").is_err());
        assert!(validate_refresh_key(None, None, "old-key").is_err());
        assert!(validate_refresh_key(None, Some("same-key"), "same-key").is_ok());
        assert!(validate_refresh_key(Some(42), Some("old-key"), "new-key").is_ok());
    }

    #[test]
    fn codex_clients_manage_the_same_catalog_and_rollback_restores_or_removes_it() {
        let cli = super::super::adapter_by_id("codex")
            .unwrap()
            .managed_files();
        let desktop = super::super::adapter_by_id("codex_desktop")
            .unwrap()
            .managed_files();
        assert_eq!(cli, desktop);
        assert!(
            cli.iter()
                .any(|path| path.ends_with(super::super::codex::CATALOG_FILE))
        );
        for catalog_exists in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let config = dir.path().join("config.toml");
            let auth = dir.path().join("auth.json");
            let catalog = dir.path().join(super::super::codex::CATALOG_FILE);
            fs::write(&config, "old config").unwrap();
            fs::write(&auth, "old auth").unwrap();
            if catalog_exists {
                fs::write(&catalog, "old catalog").unwrap();
            }
            let snapshots =
                snapshot_files(&[config.clone(), auth.clone(), catalog.clone()]).unwrap();
            fs::write(&catalog, "new catalog").unwrap();
            fs::write(&config, "new config").unwrap();
            restore_snapshots(&snapshots).unwrap();
            assert_eq!(fs::read_to_string(&config).unwrap(), "old config");
            assert_eq!(fs::read_to_string(&auth).unwrap(), "old auth");
            assert_eq!(catalog.exists(), catalog_exists);
            if catalog_exists {
                assert_eq!(fs::read_to_string(&catalog).unwrap(), "old catalog");
            }
        }
    }

    #[test]
    fn binding_survives_reload_without_storing_another_secret() {
        let binding = KeyBinding::new(42, "test-only-private-credential");
        let json = serde_json::to_string(&binding).unwrap();
        assert!(!json.contains("test-only-private-credential"));
        let restored: KeyBinding = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.id, 42);
        assert!(restored.matches("test-only-private-credential"));
        assert!(!restored.matches("different-key"));
        assert!(!restored.matches(""));
        assert!(!KeyBinding::new(0, "test-key").matches("test-key"));
    }

    #[test]
    fn old_managed_files_have_no_invented_key_identity() {
        let record: ManagedFile = serde_json::from_str(
            r#"{"path":"config.toml","hadOriginal":false,"managedHash":"hash"}"#,
        )
        .unwrap();
        assert!(record.key_binding.is_none());
    }
}

// Unix dirs::home_dir honors HOME; Windows resolves the real profile folder.
#[cfg(all(test, unix))]
mod cancellation_tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    use std::time::Duration;

    #[test]
    fn cancelled_setup_waiting_for_managed_lock_does_not_write() {
        setup_waiting_for_managed_lock(true);
    }

    #[test]
    fn current_setup_waiting_for_managed_lock_still_writes() {
        setup_waiting_for_managed_lock(false);
    }

    fn setup_waiting_for_managed_lock(cancel: bool) {
        // Give the real adapters/state writer an isolated home in a subprocess,
        // rather than racing other tests by mutating the process environment.
        const CHILD: &str = "STRING_LAUNCHER_MANAGED_LOCK_TEST";
        if std::env::var_os(CHILD).is_none() {
            let home = tempfile::tempdir().unwrap();
            let test_name = if cancel {
                "cancelled_setup_waiting_for_managed_lock_does_not_write"
            } else {
                "current_setup_waiting_for_managed_lock_still_writes"
            };
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    &format!("tools::managed::cancellation_tests::{test_name}"),
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env("HOME", home.path())
                .env("USERPROFILE", home.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        let adapter = super::super::adapter_by_id("codex").unwrap();
        let paths = adapter.managed_files();
        let originals = [
            b"approval_policy = \"on-request\"\n".as_slice(),
            b"{}\n".as_slice(),
        ];
        for (path, original) in paths.iter().zip(originals) {
            settings::atomic_write(path, original).unwrap();
        }
        let registry = Arc::new(super::super::Registry::default());
        let generation = registry.claim_setup(adapter.id).unwrap();
        let guard = MANAGED_LOCK.lock().unwrap();
        let (checked_tx, checked_rx) = mpsc::channel();
        let worker_registry = Arc::clone(&registry);
        let worker = std::thread::spawn(move || {
            let first_check = AtomicBool::new(true);
            let models = super::super::ClientModels {
                ids: vec!["test-model".into()],
                codex: Some(
                    super::super::codex::Catalog::parse(
                        serde_json::json!({"models": [{"slug": "test-model", "visibility": "list", "supported_in_api": true}]}),
                    )
                    .unwrap(),
                ),
            };
            apply(
                adapter,
                "https://www.string.ink",
                "test-token",
                &models,
                Some(7),
                || {
                    let current = worker_registry.setup_is_current(adapter.id, generation);
                    if first_check.swap(false, Ordering::SeqCst) {
                        // Capture a valid pre-lock check before the parent cancels.
                        // No sleeps: the writer cannot acquire MANAGED_LOCK yet.
                        checked_tx.send(current).unwrap();
                    }
                    if current {
                        Ok(())
                    } else {
                        Err(LauncherError::Other("SETUP_CANCELLED".to_string()))
                    }
                },
            )
        });
        let was_current = checked_rx.recv_timeout(Duration::from_secs(10));
        if cancel {
            registry.cancel_client_setup(adapter.id);
        }
        drop(guard);
        let result = worker.join().unwrap();
        assert!(was_current.unwrap());
        registry.finish_setup(adapter.id);
        assert!(
            registry.claim_setup(adapter.id).is_ok(),
            "setup gate must be reusable"
        );

        if cancel {
            assert_eq!(result.unwrap_err().to_string(), "SETUP_CANCELLED");
            for (path, original) in paths.iter().zip(originals) {
                assert_eq!(fs::read(path).unwrap(), original);
            }
            assert!(
                !state_path().unwrap().exists(),
                "must not record managed state"
            );
            assert!(
                !settings::launcher_home().unwrap().join("backups").exists(),
                "must not archive originals after cancellation"
            );
        } else {
            result.unwrap();
            assert!(fs::read_to_string(&paths[0]).unwrap().contains("stringai"));
            assert!(
                fs::read_to_string(&paths[1])
                    .unwrap()
                    .contains("test-token")
            );
            assert!(state_path().unwrap().exists());
        }
    }
}
