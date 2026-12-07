use super::catalog::*;
use super::*;
use std::sync::Mutex;

pub(super) static LOCK: Mutex<()> = Mutex::new(());

// Keep pre-change copies in private local storage. Never send file bodies to errors or logs.
fn write(home: &Path, path: &Path, data: &[u8], expected: Option<&[u8]>) -> Result<()> {
    safe_path(home, path)?;
    if read(home, path)?.as_deref() != expected {
        return Err(failure("RESOURCE_CONFLICT"));
    }
    if let Some(original) = expected {
        let backup = home
            .join(".string-ai-launcher/resource-backups")
            .join(format!(
                "change-{}-{}.bak",
                chrono::Utc::now().format("%Y%m%dT%H%M%S"),
                rand::random::<u64>()
            ));
        safe_path(home, &backup)?;
        settings::atomic_write(&backup, original)?;
    }
    if read(home, path)?.as_deref() != expected {
        return Err(failure("RESOURCE_CONFLICT"));
    }
    let state_path = home.join(".string-ai-launcher/config-state.json");
    read(home, &state_path)?;
    crate::tools::write_resource_config(home, path, expected, data)
}

fn table<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    name: &str,
) -> Result<&'a mut dyn toml_edit::TableLike> {
    if !doc.contains_key(name) {
        doc[name] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    doc[name].as_table_like_mut().ok_or_else(invalid)
}

fn toggle_mcp(home: &Path, entry: &Entry, enabled: bool) -> Result<()> {
    let name = entry.server.as_ref().ok_or_else(invalid)?;
    let original = read(home, &entry.physical)?;
    if entry.view.client == "Codex" {
        let mut doc = toml_config(home)?;
        let server = table(&mut doc, "mcp_servers")?
            .get_mut(name)
            .and_then(|s| s.as_table_like_mut())
            .ok_or_else(invalid)?;
        server.insert("enabled", toml_edit::value(enabled));
        write(
            home,
            &entry.physical,
            doc.to_string().as_bytes(),
            original.as_deref(),
        )
    } else {
        let mut doc = json_config(home, &entry.physical)?;
        let (from, to) = if enabled {
            (DISABLED_MCP, "mcpServers")
        } else {
            ("mcpServers", DISABLED_MCP)
        };
        if doc.get(to).and_then(|s| s.get(name)).is_some() {
            return Err(failure("RESOURCE_CONFLICT"));
        }
        let server = doc
            .get_mut(from)
            .and_then(Value::as_object_mut)
            .and_then(|s| s.remove(name))
            .ok_or_else(invalid)?;
        if doc.get(to).is_none() {
            doc[to] = json!({});
        }
        doc.get_mut(to)
            .and_then(Value::as_object_mut)
            .ok_or_else(invalid)?
            .insert(name.clone(), server);
        write(
            home,
            &entry.physical,
            &serde_json::to_vec_pretty(&doc)?,
            original.as_deref(),
        )
    }
}

fn toggle_codex_skill(home: &Path, entry: &Entry, enabled: bool) -> Result<()> {
    let original = read(home, &home.join(".codex/config.toml"))?;
    let mut doc = toml_config(home)?;
    let skills = table(&mut doc, "skills")?;
    if skills.get("config").is_none() {
        skills.insert(
            "config",
            toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()),
        );
    }
    let configs = skills
        .get_mut("config")
        .and_then(|s| s.as_array_of_tables_mut())
        .ok_or_else(invalid)?;
    let path = home.join(&entry.view.path);
    let mut found = false;
    for config in configs.iter_mut() {
        if config
            .get("path")
            .and_then(|p| p.as_str())
            .is_some_and(|p| Path::new(p) == path)
        {
            config["enabled"] = toml_edit::value(enabled);
            found = true;
        }
    }
    if !found {
        let mut config = toml_edit::Table::new();
        config["path"] = toml_edit::value(path.to_string_lossy().as_ref());
        config["enabled"] = toml_edit::value(enabled);
        configs.push(config);
    }
    write(
        home,
        &home.join(".codex/config.toml"),
        doc.to_string().as_bytes(),
        original.as_deref(),
    )
}

fn validate_tree(home: &Path, path: &Path, depth: usize, files: &mut usize) -> Result<()> {
    if depth > 6 || !safe_path(home, path)? {
        return Err(invalid());
    }
    *files += 1;
    if *files > MAX_FILES {
        return Err(invalid());
    }
    if path.is_dir() {
        for child in fs::read_dir(path).map_err(|_| invalid())? {
            validate_tree(
                home,
                &child.map_err(|_| invalid())?.path(),
                depth + 1,
                files,
            )?;
        }
    }
    Ok(())
}

fn toggle_file(home: &Path, entry: &Entry, enabled: bool) -> Result<()> {
    let logical = home.join(&entry.view.path);
    let disabled = home.join(DISABLED).join(&entry.view.path);
    let (mut from, mut to) = if enabled {
        (disabled, logical)
    } else {
        (logical, disabled)
    };
    if entry.view.kind == "skills" {
        from.pop();
        to.pop();
    }
    if safe_path(home, &to)? {
        return Err(failure("RESOURCE_CONFLICT"));
    }
    validate_tree(home, &from, 0, &mut 0)?;
    let parent = to.parent().ok_or_else(invalid)?;
    safe_path(home, parent)?;
    fs::create_dir_all(parent).map_err(|_| invalid())?;
    // A single rename keeps complete skill packages and their relative asset links intact.
    fs::rename(&from, &to).map_err(|_| invalid())
}

fn set_at(home: &Path, resource_id: &str, enabled: bool) -> Result<ResourceEntry> {
    let entry = scan(home)?
        .into_iter()
        .find(|e| e.view.id == resource_id)
        .ok_or_else(|| failure("RESOURCE_NOT_FOUND"))?;
    if !entry.view.installed {
        return Err(failure("RESOURCE_NOT_FOUND"));
    }
    if entry.view.enabled == enabled {
        return Ok(entry.view);
    }
    if entry.view.kind == "mcp" {
        toggle_mcp(home, &entry, enabled)?;
    } else if entry.view.kind == "skills" && entry.view.client == "Codex" {
        toggle_codex_skill(home, &entry, enabled)?;
    } else {
        toggle_file(home, &entry, enabled)?;
    }
    let updated = scan(home)?
        .into_iter()
        .find(|e| e.view.id == resource_id)
        .ok_or_else(invalid)?;
    if updated.view.enabled != enabled {
        return Err(invalid());
    }
    Ok(updated.view)
}

pub fn set_enabled(id: &str, enabled: bool) -> Result<ResourceEntry> {
    let _lock = LOCK.lock().map_err(|_| invalid())?;
    set_at(&home()?, id, enabled)
}

pub fn validate_string_key(key: &crate::types::KeySelectSummary) -> Result<()> {
    if key.id <= 0
        || key.status != "active"
        || key.purpose != "api"
        || key.is_hidden
        || key.auto_managed
    {
        return Err(failure("KEY_NOT_AVAILABLE"));
    }
    Ok(())
}

fn install_at(home: &Path, client: &str, base_url: &str, key: &str) -> Result<ResourceEntry> {
    let endpoint = match base_url.trim_end_matches('/') {
        "https://www.string.ink" => STRING_URL,
        _ => return Err(failure("RESOURCE_UNSUPPORTED")),
    };
    if key.trim().is_empty() {
        return Err(LauncherError::MissingSecret);
    }
    let (path, name) = string_target(client)?;
    let resource_id = id(client, "mcp", path, name);
    let original = read(home, &home.join(path))?;
    let current = scan(home)?
        .into_iter()
        .find(|e| e.view.id == resource_id)
        .ok_or_else(invalid)?;
    if current.view.installed && current.view.source != "string" {
        return Err(failure("RESOURCE_CONFLICT"));
    }
    if client == "Codex" {
        let mut doc = toml_config(home)?;
        let servers = table(&mut doc, "mcp_servers")?;
        if servers.get(name).is_none() {
            servers.insert(name, toml_edit::Item::Table(toml_edit::Table::new()));
        }
        let server = servers
            .get_mut(name)
            .and_then(|v| v.as_table_like_mut())
            .ok_or_else(invalid)?;
        server.insert("url", toml_edit::value(endpoint));
        server.insert("enabled", toml_edit::value(true));
        server.remove("bearer_token_env_var");
        server.remove("env_http_headers");
        if server.get("http_headers").is_none() {
            server.insert(
                "http_headers",
                toml_edit::Item::Table(toml_edit::Table::new()),
            );
        }
        let headers = server
            .get_mut("http_headers")
            .and_then(|v| v.as_table_like_mut())
            .ok_or_else(invalid)?;
        headers.insert("Authorization", toml_edit::value(format!("Bearer {key}")));
        write(
            home,
            &home.join(path),
            doc.to_string().as_bytes(),
            original.as_deref(),
        )?;
    } else {
        let mut doc = json_config(home, &home.join(path))?;
        let disabled = doc
            .get_mut(DISABLED_MCP)
            .and_then(Value::as_object_mut)
            .and_then(|s| s.remove(name));
        if doc.get("mcpServers").is_none() {
            doc["mcpServers"] = json!({});
        }
        let servers = doc["mcpServers"].as_object_mut().ok_or_else(invalid)?;
        let server = servers
            .entry(name)
            .or_insert_with(|| disabled.unwrap_or(json!({})));
        if !server.is_object() {
            return Err(invalid());
        }
        server["type"] = json!("http");
        server["url"] = json!(endpoint);
        if server.get("headers").is_none() {
            server["headers"] = json!({});
        }
        server["headers"]
            .as_object_mut()
            .ok_or_else(invalid)?
            .insert("Authorization".into(), json!(format!("Bearer {key}")));
        write(
            home,
            &home.join(path),
            &serde_json::to_vec_pretty(&doc)?,
            original.as_deref(),
        )?;
    }
    scan(home)?
        .into_iter()
        .find(|e| e.view.id == resource_id)
        .map(|e| e.view)
        .ok_or_else(invalid)
}

pub fn install_string_mcp(client: &str, base_url: &str, key: &str) -> Result<ResourceEntry> {
    let _lock = LOCK.lock().map_err(|_| invalid())?;
    install_at(&home()?, client, base_url, key)
}

#[cfg(test)]
mod tests;
