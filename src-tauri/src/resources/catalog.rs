use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub(super) const DISABLED: &str = ".string-ai-launcher/disabled-resources";
pub(super) const DISABLED_MCP: &str = "_stringLauncherDisabledMcpServers";
pub(super) const STRING_URL: &str = "https://mcp.string.ink/mcp";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceEntry {
    pub id: String,
    pub group_id: String,
    pub client: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub source: String,
    pub path: String,
    pub enabled: bool,
    pub installed: bool,
    pub content: String,
    pub version: String,
    pub author: String,
    pub bytes: usize,
}

pub(super) struct Entry {
    pub view: ResourceEntry,
    pub physical: PathBuf,
    pub server: Option<String>,
    group_identity: Option<String>,
}

pub(super) fn failure(code: &'static str) -> LauncherError {
    LauncherError::ClientUnavailable(code)
}

pub(super) fn id(client: &str, kind: &str, path: &str, name: &str) -> String {
    hex::encode(Sha256::digest(format!("{client}\n{kind}\n{path}\n{name}")))
}

fn entry(client: &str, kind: &str, path: &str, name: &str) -> ResourceEntry {
    ResourceEntry {
        id: id(client, kind, path, name),
        group_id: id(client, kind, path, name),
        client: client.into(),
        kind: kind.into(),
        name: name.into(),
        description: String::new(),
        category: "general".into(),
        source: "local".into(),
        path: path.into(),
        enabled: true,
        installed: true,
        content: String::new(),
        version: String::new(),
        author: String::new(),
        bytes: 0,
    }
}

pub(super) fn string_target(client: &str) -> Result<(&'static str, &'static str)> {
    match client {
        "Codex" => Ok((".codex/config.toml", "stringai_image")),
        "Claude CLI" => Ok((".claude.json", "stringai-image")),
        _ => Err(failure("RESOURCE_UNSUPPORTED")),
    }
}

fn string_endpoint(url: &str) -> bool {
    url == STRING_URL
}

fn mcp_identity(
    view: &ResourceEntry,
    url: Option<&str>,
    command: Option<&str>,
    args: &Value,
) -> Option<String> {
    if view.source == "string" {
        return Some("string-image".into());
    }
    // Compare original definitions only in Rust; redacted display text cannot identify a server.
    if let Some(url) = url {
        Some(json!(["http", view.name, url]).to_string())
    } else {
        command.map(|command| json!(["stdio", view.name, command, args]).to_string())
    }
}

fn mcp_details(view: &mut ResourceEntry, url: Option<&str>, command: Option<&str>) {
    if let Some(url) = url {
        // Only public endpoint metadata reaches the renderer, never headers or URL credentials.
        if let Ok(mut parsed) = url::Url::parse(url) {
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            parsed.set_query(None);
            parsed.set_fragment(None);
            view.content = format!(
                "HTTP\n{}",
                crate::error::redact_secret_text(parsed.as_str())
            );
        }
        if string_endpoint(url) {
            view.source = "string".into();
            view.category = "image".into();
        }
    } else if let Some(command) = command {
        let executable = Path::new(command)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        view.content = format!("stdio\n{}", crate::error::redact_secret_text(&executable));
    }
}

pub(super) fn json_config(home: &Path, path: &Path) -> Result<Value> {
    match read(home, path)? {
        Some(data) => {
            let value: Value = serde_json::from_slice(&data).map_err(|_| invalid())?;
            if !value.is_object() {
                return Err(invalid());
            }
            Ok(value)
        }
        None => Ok(json!({})),
    }
}

pub(super) fn toml_config(home: &Path) -> Result<toml_edit::DocumentMut> {
    match read(home, &home.join(".codex/config.toml"))? {
        Some(data) => std::str::from_utf8(&data)
            .map_err(|_| invalid())?
            .parse()
            .map_err(|_| invalid()),
        None => Ok(toml_edit::DocumentMut::new()),
    }
}

fn mcp_entries(home: &Path, codex: &toml_edit::DocumentMut, output: &mut Vec<Entry>) -> Result<()> {
    if let Some(servers) = codex.get("mcp_servers") {
        let servers = servers.as_table_like().ok_or_else(invalid)?;
        for (name, server) in servers.iter() {
            let table = server.as_table_like().ok_or_else(invalid)?;
            let mut view = entry("Codex", "mcp", ".codex/config.toml", name);
            view.enabled = table
                .get("enabled")
                .map(|v| v.as_bool().ok_or_else(invalid))
                .transpose()?
                .unwrap_or(true);
            mcp_details(
                &mut view,
                table.get("url").and_then(|v| v.as_str()),
                table.get("command").and_then(|v| v.as_str()),
            );
            let args = table
                .get("args")
                .and_then(|v| v.as_array())
                .map(|args| {
                    args.iter()
                        .map(|arg| arg.as_str().map(str::to_owned))
                        .collect::<Option<Vec<_>>>()
                        .map(|args| json!(args))
                        .ok_or_else(invalid)
                })
                .transpose()?
                .unwrap_or(json!([]));
            let group_identity = mcp_identity(
                &view,
                table.get("url").and_then(|v| v.as_str()),
                table.get("command").and_then(|v| v.as_str()),
                &args,
            );
            output.push(Entry {
                view,
                physical: home.join(".codex/config.toml"),
                server: Some(name.into()),
                group_identity,
            });
        }
    }
    let mut paths = vec![("Claude CLI", home.join(".claude.json"))];
    if let Some(config) = dirs::config_dir() {
        let path = config.join("Claude/claude_desktop_config.json");
        if path.starts_with(home) {
            paths.push(("Claude Desktop", path));
        }
    }
    for (client, path) in paths {
        let config = json_config(home, &path)?;
        for (field, enabled) in [("mcpServers", true), (DISABLED_MCP, false)] {
            if let Some(servers) = config.get(field) {
                for (name, server) in servers.as_object().ok_or_else(invalid)? {
                    if !server.is_object() {
                        return Err(invalid());
                    }
                    if enabled && config.get(DISABLED_MCP).and_then(|s| s.get(name)).is_some() {
                        return Err(failure("RESOURCE_CONFLICT"));
                    }
                    let relative = path
                        .strip_prefix(home)
                        .map_err(|_| invalid())?
                        .to_string_lossy()
                        .replace('\\', "/");
                    let mut view = entry(client, "mcp", &relative, name);
                    view.enabled = enabled;
                    mcp_details(
                        &mut view,
                        server.get("url").and_then(Value::as_str),
                        server.get("command").and_then(Value::as_str),
                    );
                    let group_identity = mcp_identity(
                        &view,
                        server.get("url").and_then(Value::as_str),
                        server.get("command").and_then(Value::as_str),
                        server.get("args").unwrap_or(&json!([])),
                    );
                    output.push(Entry {
                        view,
                        physical: path.clone(),
                        server: Some(name.clone()),
                        group_identity,
                    });
                }
            }
        }
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Frontmatter {
    name: String,
    description: String,
    category: String,
    version: String,
    author: String,
    metadata: Value,
}

fn markdown_metadata(text: &str) -> Frontmatter {
    let normalized = text.replace("\r\n", "\n");
    normalized
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---"))
        .and_then(|(yaml, _)| serde_yaml_ng::from_str(yaml).ok())
        .unwrap_or_default()
}

fn skill_enabled(doc: &toml_edit::DocumentMut, path: &Path) -> bool {
    let Some(configs) = doc
        .get("skills")
        .and_then(|s| s.get("config"))
        .and_then(|c| c.as_array_of_tables())
    else {
        return true;
    };
    configs
        .iter()
        .filter(|config| {
            config
                .get("path")
                .and_then(|p| p.as_str())
                .is_some_and(|p| Path::new(p) == path)
        })
        .last()
        .and_then(|c| c.get("enabled"))
        .and_then(|e| e.as_bool())
        .unwrap_or(true)
}

fn markdown_entries(
    home: &Path,
    codex: &toml_edit::DocumentMut,
    output: &mut Vec<Entry>,
) -> Result<()> {
    for (client, kind, relative) in [
        ("Codex", "skills", ".agents/skills"),
        ("Codex", "skills", ".codex/skills"),
        ("Codex", "prompts", ".codex/prompts"),
        ("Claude CLI", "skills", ".claude/skills"),
        ("Claude CLI", "prompts", ".claude/commands"),
        ("Codex", "prompts", ".codex/AGENTS.md"),
        ("Claude CLI", "prompts", ".claude/CLAUDE.md"),
    ] {
        for disabled in [false, true] {
            // Codex skills use native per-path enabled flags instead of moving skill packages.
            if disabled && client == "Codex" && kind == "skills" {
                continue;
            }
            let base = if disabled {
                home.join(DISABLED)
            } else {
                home.to_path_buf()
            };
            let physical = base.join(relative);
            let mut definitions = Vec::new();
            if relative.ends_with(".md") {
                if let Some(data) = read(home, &physical)? {
                    push(&mut definitions, client, kind, home, &physical, data)?;
                }
            } else {
                walk(&mut definitions, home, &physical, client, kind, 0)?;
            }
            for definition in definitions {
                let physical = home.join(&definition.summary.path);
                if kind == "skills" && physical.file_name().is_none_or(|n| n != "SKILL.md") {
                    continue;
                }
                let path = physical
                    .strip_prefix(&base)
                    .map_err(|_| invalid())?
                    .to_string_lossy()
                    .replace('\\', "/");
                let text = std::str::from_utf8(&definition.data).map_err(|_| invalid())?;
                let metadata = markdown_metadata(text);
                let default_name = if kind == "skills" {
                    physical.parent().and_then(|p| p.file_name())
                } else {
                    physical.file_stem()
                }
                .unwrap_or_default()
                .to_string_lossy();
                let mut view = entry(client, kind, &path, &default_name);
                if !metadata.name.is_empty() {
                    view.name = metadata.name;
                }
                view.description = metadata.description;
                view.version = metadata.version;
                view.author = metadata.author;
                view.category = if !metadata.category.is_empty() {
                    metadata.category
                } else {
                    metadata
                        .metadata
                        .get("category")
                        .and_then(Value::as_str)
                        .unwrap_or("general")
                        .into()
                };
                view.enabled = !disabled
                    && (client != "Codex" || kind != "skills" || skill_enabled(codex, &physical));
                view.bytes = definition.data.len();
                view.content = crate::error::redact_secret_text(text);
                output.push(Entry {
                    view,
                    physical,
                    server: None,
                    group_identity: None,
                });
            }
        }
    }
    Ok(())
}

pub(super) fn scan(home: &Path) -> Result<Vec<Entry>> {
    let mut output = Vec::new();
    let codex = toml_config(home)?;
    mcp_entries(home, &codex, &mut output)?;
    markdown_entries(home, &codex, &mut output)?;
    if output.len() > MAX_FILES
        || output.iter().map(|e| e.view.content.len()).sum::<usize>() > MAX_TOTAL
    {
        return Err(invalid());
    }
    let mut ids = std::collections::HashSet::new();
    if output.iter().any(|e| !ids.insert(e.view.id.clone())) {
        return Err(failure("RESOURCE_CONFLICT"));
    }
    for client in ["Codex", "Claude CLI"] {
        let (path, name) = string_target(client)?;
        let mut view = entry(client, "mcp", path, name);
        if output.iter().any(|e| e.view.id == view.id) {
            continue;
        }
        view.installed = false;
        view.enabled = false;
        view.source = "string".into();
        view.category = "image".into();
        view.content = format!("HTTP\n{STRING_URL}");
        output.push(Entry {
            view,
            physical: home.join(path),
            server: Some(name.into()),
            group_identity: Some("string-image".into()),
        });
    }
    let mut groups = std::collections::HashMap::<String, String>::new();
    for entry in &output {
        if let Some(identity) = &entry.group_identity {
            let group = groups
                .entry(identity.clone())
                .or_insert_with(|| entry.view.id.clone());
            if entry.view.id < *group {
                *group = entry.view.id.clone();
            }
        }
    }
    for entry in &mut output {
        if let Some(identity) = &entry.group_identity {
            // Use an existing public entry ID, never a hash of endpoints, args or credentials.
            entry.view.group_id = if identity == "string-image" {
                "string-image".into()
            } else {
                groups[identity].clone()
            };
        }
    }
    output.sort_by(|a, b| {
        a.view
            .name
            .to_lowercase()
            .cmp(&b.view.name.to_lowercase())
            .then(a.view.client.cmp(&b.view.client))
    });
    Ok(output)
}

pub fn list() -> Result<Vec<ResourceEntry>> {
    let _lock = super::mutations::LOCK.lock().map_err(|_| invalid())?;
    Ok(scan(&home()?)?.into_iter().map(|e| e.view).collect())
}
