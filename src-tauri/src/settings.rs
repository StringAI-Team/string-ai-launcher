use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{LauncherError, Result};

pub const DEFAULT_BASE_URL: &str = "https://www.string.ink";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub base_url: String,
    pub locale: String,
    pub theme: String,
    pub remember_login: bool,
    #[serde(default = "default_launch_at_login")]
    pub launch_at_login: bool,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
}

fn default_launch_at_login() -> bool {
    true
}

fn default_auto_check_updates() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_string(),
            locale: "zh-CN".to_string(),
            theme: "system".to_string(),
            remember_login: false,
            launch_at_login: true,
            auto_check_updates: true,
        }
    }
}

pub fn launcher_home() -> Result<PathBuf> {
    dirs::home_dir()
        .map(|home| home.join(".string-ai-launcher"))
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))
}

fn settings_path() -> Result<PathBuf> {
    Ok(launcher_home()?.join("settings.json"))
}

pub fn load() -> Settings {
    let Ok(path) = settings_path() else {
        return Settings::default();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return Settings::default();
    };
    let Ok(mut settings) = serde_json::from_str::<Settings>(&raw) else {
        return Settings::default();
    };
    if settings.base_url.trim_end_matches('/') != DEFAULT_BASE_URL {
        settings.base_url = DEFAULT_BASE_URL.to_string();
    }
    if !matches!(settings.locale.as_str(), "zh-CN" | "en") {
        settings.locale = "zh-CN".to_string();
    }
    if !matches!(settings.theme.as_str(), "system" | "light" | "dark") {
        settings.theme = "system".to_string();
    }
    settings
}

pub fn save(settings: &Settings) -> Result<()> {
    let path = settings_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| LauncherError::io(&path, "settings path has no parent"))?;
    fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
    let raw = serde_json::to_vec_pretty(settings)?;
    atomic_write(&path, &[raw, b"\n".to_vec()].concat())
}

pub fn normalize_base_url(input: &str) -> Result<String> {
    let trimmed = input.trim().trim_end_matches('/');
    let parsed = Url::parse(trimmed)?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !matches!(parsed.path(), "" | "/")
        || trimmed.chars().any(|ch| matches!(ch, '\r' | '\n' | '\t'))
    {
        return Err(LauncherError::InvalidInput(
            "base url must use http(s) and must not include credentials, path, query or fragment"
                .to_string(),
        ));
    }
    if trimmed != DEFAULT_BASE_URL {
        return Err(LauncherError::InvalidInput(
            "launcher login is fixed to https://www.string.ink".to_string(),
        ));
    }
    Ok(DEFAULT_BASE_URL.to_string())
}

pub fn atomic_write(path: &std::path::Path, content: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| LauncherError::io(path, "path has no parent"))?;
    fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| LauncherError::io(parent, error))?;
    use std::io::Write;
    temp.write_all(content)
        .map_err(|error| LauncherError::io(temp.path(), error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| LauncherError::io(temp.path(), error))?;
    }
    temp.as_file()
        .sync_all()
        .map_err(|error| LauncherError::io(temp.path(), error))?;
    temp.persist(path)
        .map_err(|error| LauncherError::io(path, error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_base_url() {
        assert_eq!(
            normalize_base_url(" https://www.string.ink/ ").unwrap(),
            "https://www.string.ink"
        );
    }

    #[test]
    fn rejects_base_url_with_path_or_credentials() {
        assert!(normalize_base_url("https://user@example.com/path").is_err());
        assert!(normalize_base_url("https://other.example.invalid").is_err());
        assert_eq!(
            normalize_base_url("https://www.string.ink/").unwrap(),
            DEFAULT_BASE_URL
        );
    }

    #[test]
    fn legacy_settings_default_to_launch_at_login() {
        let settings: Settings = serde_json::from_str(
            r#"{"base_url":"https://www.string.ink","locale":"zh-CN","theme":"system","remember_login":false}"#,
        )
        .unwrap();
        assert!(settings.launch_at_login);
        assert!(settings.auto_check_updates);
    }
}
