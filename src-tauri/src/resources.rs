use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{LauncherError, Result};
use crate::settings;

mod catalog;
mod mutations;
pub use catalog::{ResourceEntry, list};
pub use mutations::{install_string_mcp, set_enabled, validate_string_key};

const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_TOTAL: usize = 32 * 1024 * 1024;
const MAX_FILES: usize = 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSummary {
    client: &'static str,
    kind: &'static str,
    path: String,
    bytes: usize,
}

struct Definition {
    summary: ResourceSummary,
    data: Vec<u8>,
}

fn invalid() -> LauncherError {
    LauncherError::Other("RESOURCE_UNAVAILABLE".to_string())
}

fn safe_path(home: &Path, path: &Path) -> Result<bool> {
    let relative = path.strip_prefix(home).map_err(|_| invalid())?;
    let mut current = home.to_path_buf();
    for part in relative.components() {
        if !matches!(part, std::path::Component::Normal(_)) {
            return Err(invalid());
        }
        current.push(part);
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(invalid()),
        };
        if metadata.file_type().is_symlink() {
            return Err(invalid());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err(invalid());
            }
        }
    }
    Ok(true)
}

fn read(home: &Path, path: &Path) -> Result<Option<Vec<u8>>> {
    if !safe_path(home, path)? {
        return Ok(None);
    }
    let file = fs::File::open(path).map_err(|_| invalid())?;
    if !file.metadata().map_err(|_| invalid())?.is_file() {
        return Err(invalid());
    }
    let mut data = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut data)
        .map_err(|_| invalid())?;
    if data.len() as u64 > MAX_FILE {
        return Err(invalid());
    }
    Ok(Some(data))
}

fn push(
    output: &mut Vec<Definition>,
    client: &'static str,
    kind: &'static str,
    home: &Path,
    path: &Path,
    data: Vec<u8>,
) -> Result<()> {
    if output.len() >= MAX_FILES
        || output.iter().map(|entry| entry.data.len()).sum::<usize>() + data.len() > MAX_TOTAL
    {
        return Err(invalid());
    }
    output.push(Definition {
        summary: ResourceSummary {
            client,
            kind,
            path: path
                .strip_prefix(home)
                .map_err(|_| invalid())?
                .to_string_lossy()
                .into_owned(),
            bytes: data.len(),
        },
        data,
    });
    Ok(())
}

fn walk(
    output: &mut Vec<Definition>,
    home: &Path,
    path: &Path,
    client: &'static str,
    kind: &'static str,
    depth: usize,
) -> Result<()> {
    if !safe_path(home, path)? {
        return Ok(());
    }
    if depth > 6 {
        return Err(invalid());
    }
    let mut entries = fs::read_dir(path)
        .map_err(|_| invalid())?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| invalid())?;
    if entries.len() > MAX_FILES {
        return Err(invalid());
    }
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let child = entry.path();
        if !safe_path(home, &child)? {
            continue;
        }
        if entry.file_type().map_err(|_| invalid())?.is_dir() {
            walk(output, home, &child, client, kind, depth + 1)?;
        } else if child.extension().is_some_and(|extension| extension == "md")
            && let Some(data) = read(home, &child)?
        {
            push(output, client, kind, home, &child, data)?;
        }
    }
    Ok(())
}

fn collect(home: &Path) -> Result<Vec<Definition>> {
    let mut output = Vec::new();
    let codex = home.join(".codex/config.toml");
    if let Some(data) = read(home, &codex)? {
        let text = std::str::from_utf8(&data).map_err(|_| invalid())?;
        let doc = text
            .parse::<toml_edit::DocumentMut>()
            .map_err(|_| invalid())?;
        let mut exported = toml_edit::DocumentMut::new();
        for field in ["mcp_servers", "skills"] {
            if let Some(value) = doc.get(field) {
                exported[field] = value.clone();
            }
        }
        if !exported.is_empty() {
            push(
                &mut output,
                "Codex",
                "mcp",
                home,
                &codex,
                exported.to_string().into_bytes(),
            )?;
        }
    }
    let mut json_paths = vec![("Claude CLI", home.join(".claude.json"))];
    if let Some(config) = dirs::config_dir() {
        let path = config.join("Claude/claude_desktop_config.json");
        if path.starts_with(home) {
            json_paths.push(("Claude Desktop", path));
        }
    }
    for (client, path) in json_paths {
        if let Some(data) = read(home, &path)? {
            let root: Value = serde_json::from_slice(&data).map_err(|_| invalid())?;
            let mut exported = json!({});
            for field in ["mcpServers", catalog::DISABLED_MCP] {
                if let Some(servers) = root.get(field) {
                    if !servers.is_object() {
                        return Err(invalid());
                    }
                    exported[field] = servers.clone();
                }
            }
            if exported.as_object().is_some_and(|map| !map.is_empty()) {
                let data = serde_json::to_vec_pretty(&exported)?;
                push(&mut output, client, "mcp", home, &path, data)?;
            }
        }
    }
    for (client, kind, relative) in [
        ("Codex", "skills", ".agents/skills"),
        ("Codex", "skills", ".codex/skills"),
        ("Codex", "prompts", ".codex/prompts"),
        ("Claude CLI", "skills", ".claude/skills"),
        ("Claude CLI", "prompts", ".claude/commands"),
    ] {
        walk(&mut output, home, &home.join(relative), client, kind, 0)?;
        walk(
            &mut output,
            home,
            &home.join(catalog::DISABLED).join(relative),
            client,
            kind,
            0,
        )?;
    }
    for (client, relative) in [
        ("Codex", ".codex/AGENTS.md"),
        ("Claude CLI", ".claude/CLAUDE.md"),
    ] {
        let path = home.join(relative);
        if let Some(data) = read(home, &path)? {
            push(&mut output, client, "prompts", home, &path, data)?;
        }
        let disabled_path = home.join(catalog::DISABLED).join(relative);
        if let Some(data) = read(home, &disabled_path)? {
            push(&mut output, client, "prompts", home, &disabled_path, data)?;
        }
    }
    Ok(output)
}

fn home() -> Result<PathBuf> {
    dirs::home_dir().ok_or_else(invalid)
}

pub fn backup() -> Result<String> {
    let _lock = mutations::LOCK.lock().map_err(|_| invalid())?;
    backup_at(&home()?)
}

fn backup_at(owner_home: &Path) -> Result<String> {
    let definitions = collect(owner_home)?;
    if definitions.is_empty() {
        return Err(invalid());
    }
    let root = owner_home.join(".string-ai-launcher/resource-backups");
    safe_path(owner_home, &root)?;
    fs::create_dir_all(&root).map_err(|_| invalid())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).map_err(|_| invalid())?;
    }
    let path = root.join(format!(
        "definitions-{}-{}.json",
        chrono::Utc::now().format("%Y%m%dT%H%M%S"),
        rand::random::<u64>()
    ));
    let files: Vec<Value> = definitions.into_iter().map(|entry| json!({"metadata": entry.summary, "contentBase64": base64::engine::general_purpose::STANDARD.encode(entry.data)})).collect();
    let data = serde_json::to_vec_pretty(
        &json!({"version": 1, "scope": "definition-only", "files": files}),
    )?;
    settings::atomic_write(&path, &data)?;
    Ok(path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_mcp_definitions_are_exported_and_renderer_gets_no_contents() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".codex")).unwrap();
        fs::write(
            home.path().join(".codex/config.toml"),
            "api_key = 'private'\n[mcp_servers.demo]\ncommand = 'echo'\n",
        )
        .unwrap();
        let entries = collect(home.path()).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(!String::from_utf8_lossy(&entries[0].data).contains("private"));
        assert!(
            !serde_json::to_string(&entries[0].summary)
                .unwrap()
                .contains("echo")
        );
    }
    #[test]
    fn scan_is_read_only_and_rejects_traversal_and_invalid_configs() {
        let home = tempfile::tempdir().unwrap();
        assert!(collect(home.path()).unwrap().is_empty());
        assert!(safe_path(home.path(), &home.path().join("../outside")).is_err());
        fs::write(home.path().join(".claude.json"), "not json").unwrap();
        assert!(collect(home.path()).is_err());
        assert_eq!(
            fs::read_to_string(home.path().join(".claude.json")).unwrap(),
            "not json"
        );
    }

    #[test]
    fn backups_are_unique_local_snapshots_and_preserve_the_original() {
        let home = tempfile::tempdir().unwrap();
        assert!(backup_at(home.path()).is_err());
        let source = home.path().join(".claude.json");
        let original = br#"{"mcpServers":{"demo":{"command":"echo","env":{"TOKEN":"private"}}},"otherCredential":"excluded"}"#;
        fs::write(&source, original).unwrap();
        let first = backup_at(home.path()).unwrap();
        let second = backup_at(home.path()).unwrap();
        assert_ne!(first, second);
        assert!(
            Path::new(&first).starts_with(home.path().join(".string-ai-launcher/resource-backups"))
        );
        let saved: Value = serde_json::from_slice(&fs::read(&first).unwrap()).unwrap();
        assert_eq!(saved["version"], 1);
        assert_eq!(saved["scope"], "definition-only");
        let content = base64::engine::general_purpose::STANDARD
            .decode(saved["files"][0]["contentBase64"].as_str().unwrap())
            .unwrap();
        let restored: Value = serde_json::from_slice(&content).unwrap();
        assert_eq!(restored["mcpServers"]["demo"]["env"]["TOKEN"], "private");
        assert!(restored.get("otherCredential").is_none());
        assert_eq!(fs::read(source).unwrap(), original);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(first).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn oversized_definition_is_rejected_before_backup_creation() {
        let home = tempfile::tempdir().unwrap();
        let directory = home.path().join(".claude");
        fs::create_dir(&directory).unwrap();
        fs::File::create(directory.join("CLAUDE.md"))
            .unwrap()
            .set_len(MAX_FILE + 1)
            .unwrap();
        assert!(backup_at(home.path()).is_err());
        assert!(
            !home
                .path()
                .join(".string-ai-launcher/resource-backups")
                .exists()
        );
    }
}
