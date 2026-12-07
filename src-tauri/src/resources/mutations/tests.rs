use super::*;

fn put(home: &Path, path: &str, content: &str) {
    let path = home.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn mcp_toggle_preserves_credentials_and_unrelated_configuration() {
    let home = tempfile::tempdir().unwrap();
    put(
        home.path(),
        ".codex/config.toml",
        "# keep comment\nmodel = 'keep-model'\n[mcp_servers.demo]\ncommand = 'echo'\n[mcp_servers.demo.env]\nSECRET = 'private'\n",
    );
    put(
        home.path(),
        ".claude.json",
        r#"{"mcpServers":{"demo":{"command":"echo","env":{"TOKEN":"private"}}},"oauth":"keep"}"#,
    );
    for client in ["Codex", "Claude CLI"] {
        let before = scan(home.path())
            .unwrap()
            .into_iter()
            .find(|e| e.view.client == client && e.view.name == "demo")
            .unwrap();
        assert!(
            !serde_json::to_string(&before.view)
                .unwrap()
                .contains("private")
        );
        assert!(!set_at(home.path(), &before.view.id, false).unwrap().enabled);
        assert!(!set_at(home.path(), &before.view.id, false).unwrap().enabled);
        assert!(set_at(home.path(), &before.view.id, true).unwrap().enabled);
    }
    let codex = fs::read_to_string(home.path().join(".codex/config.toml")).unwrap();
    assert!(codex.contains("# keep comment"));
    assert!(codex.contains("keep-model"));
    assert!(codex.contains("private"));
    let claude = json_config(home.path(), &home.path().join(".claude.json")).unwrap();
    assert_eq!(claude["oauth"], "keep");
    assert_eq!(claude["mcpServers"]["demo"]["env"]["TOKEN"], "private");
    assert!(
        home.path()
            .join(".string-ai-launcher/resource-backups")
            .is_dir()
    );
}

#[test]
fn skills_are_packages_not_individual_reference_markdown_files() {
    let home = tempfile::tempdir().unwrap();
    let skill = "---\nname: Code review\ndescription: |\n  Review changes carefully.\nmetadata:\n  category: development\n---\n# Review\nBody";
    put(home.path(), ".claude/skills/review/SKILL.md", skill);
    put(
        home.path(),
        ".claude/skills/review/references/checks.md",
        "checks",
    );
    put(
        home.path(),
        ".claude/skills/review/scripts/run.js",
        "do_not_execute()",
    );
    let entries = scan(home.path()).unwrap();
    let skills: Vec<_> = entries.iter().filter(|e| e.view.kind == "skills").collect();
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].view.category, "development");
    assert_eq!(skills[0].view.name, "Code review");
    let id = skills[0].view.id.clone();
    assert!(!set_at(home.path(), &id, false).unwrap().enabled);
    assert!(!home.path().join(".claude/skills/review").exists());
    assert!(
        home.path()
            .join(DISABLED)
            .join(".claude/skills/review/scripts/run.js")
            .exists()
    );
    assert!(set_at(home.path(), &id, true).unwrap().enabled);
    assert_eq!(
        fs::read_to_string(home.path().join(".claude/skills/review/SKILL.md")).unwrap(),
        skill
    );
}

#[test]
fn mcp_groups_preserve_client_ids_and_keep_distinct_definitions_separate() {
    let home = tempfile::tempdir().unwrap();
    put(
        home.path(),
        ".codex/config.toml",
        r#"
[mcp_servers.shared]
url = 'https://example.invalid/mcp?tenant=a'
[mcp_servers.shared.http_headers]
Authorization = 'secret-codex'
[mcp_servers.different]
url = 'https://example.invalid/mcp?tenant=a'
[mcp_servers.package]
command = 'npx'
args = ['-y', 'first-package']
[mcp_servers.same_package]
command = 'npx'
args = ['-y', 'shared-package']
[mcp_servers.stringai_image]
url = 'https://mcp.string.ink/mcp'
"#,
    );
    put(
        home.path(),
        ".claude.json",
        r#"{"mcpServers":{
      "shared":{"url":"https://example.invalid/mcp?tenant=a","headers":{"Authorization":"secret-claude"}},
      "different":{"url":"https://example.invalid/mcp?tenant=b"},
      "package":{"command":"npx","args":["-y","second-package"]},
      "same_package":{"command":"npx","args":["-y","shared-package"]}
    }}"#,
    );
    let entries = scan(home.path()).unwrap();
    let find = |client: &str, name: &str| {
        &entries
            .iter()
            .find(|e| e.view.client == client && e.view.name == name)
            .unwrap()
            .view
    };
    for name in ["shared", "same_package"] {
        assert_eq!(
            find("Codex", name).group_id,
            find("Claude CLI", name).group_id
        );
        assert_ne!(find("Codex", name).id, find("Claude CLI", name).id);
    }
    for name in ["different", "package"] {
        assert_eq!(
            find("Codex", name).content,
            find("Claude CLI", name).content
        );
        assert_ne!(
            find("Codex", name).group_id,
            find("Claude CLI", name).group_id
        );
    }
    let string = find("Codex", "stringai_image");
    assert!(string.installed);
    assert!(!find("Claude CLI", "stringai-image").installed);
    assert_eq!(string.group_id, "string-image");
    assert_eq!(
        string.group_id,
        find("Claude CLI", "stringai-image").group_id
    );
    for entry in &entries {
        let json = serde_json::to_string(&entry.view).unwrap();
        assert!(!json.contains("secret-"));
        assert!(!json.contains("tenant="));
        assert!(!json.contains("-package"));
    }
    let disabled = set_at(home.path(), &find("Claude CLI", "shared").id, false).unwrap();
    assert_eq!(disabled.group_id, find("Codex", "shared").group_id);
    assert!(
        scan(home.path())
            .unwrap()
            .iter()
            .find(|e| e.view.id == find("Codex", "shared").id)
            .unwrap()
            .view
            .enabled
    );
}

#[test]
fn codex_skill_uses_native_enabled_flag_and_prompts_restore_exactly() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), ".agents/skills/demo/SKILL.md", "# Demo");
    put(home.path(), ".codex/prompts/review.md", "Review $ARGUMENTS");
    put(home.path(), ".claude/CLAUDE.md", "Keep instructions");
    let entries = scan(home.path()).unwrap();
    for kind in ["skills", "prompts"] {
        let e = entries.iter().find(|e| e.view.kind == kind).unwrap();
        assert!(!set_at(home.path(), &e.view.id, false).unwrap().enabled);
        if kind == "skills" {
            assert!(e.physical.exists());
            let config = toml_config(home.path()).unwrap();
            assert_eq!(
                config["skills"]["config"]
                    .as_array_of_tables()
                    .unwrap()
                    .len(),
                1
            );
        } else {
            assert!(!e.physical.exists());
        }
        assert!(set_at(home.path(), &e.view.id, true).unwrap().enabled);
        assert!(e.physical.exists());
    }
}

#[test]
fn string_install_is_explicit_idempotent_and_does_not_return_secrets() {
    let home = tempfile::tempdir().unwrap();
    put(
        home.path(),
        ".codex/config.toml",
        "model = 'existing'\n[mcp_servers.other]\ncommand = 'keep'\n",
    );
    for client in ["Codex", "Claude CLI"] {
        let added = install_at(
            home.path(),
            client,
            "https://www.string.ink",
            "private-test-credential",
        )
        .unwrap();
        assert!(added.enabled && added.installed);
        assert_eq!(added.source, "string");
        assert!(
            !serde_json::to_string(&added)
                .unwrap()
                .contains("private-test-credential")
        );
        set_at(home.path(), &added.id, false).unwrap();
        install_at(
            home.path(),
            client,
            "https://www.string.ink",
            "new-test-credential",
        )
        .unwrap();
        let config = fs::read_to_string(home.path().join(added.path)).unwrap();
        assert!(config.contains(STRING_URL));
        assert!(config.contains("new-test-credential"));
        assert!(!config.contains("private-test-credential"));
    }
    let config = toml_config(home.path()).unwrap();
    assert_eq!(config["model"].as_str(), Some("existing"));
    assert_eq!(
        config["mcp_servers"]["other"]["command"].as_str(),
        Some("keep")
    );
    assert!(
        install_at(
            home.path(),
            "Claude Desktop",
            "https://www.string.ink",
            "secret"
        )
        .is_err()
    );
    assert!(install_at(home.path(), "Codex", "https://untrusted.invalid", "secret").is_err());
}

#[test]
fn conflicts_invalid_files_and_forged_ids_never_overwrite_files() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), ".claude/commands/demo.md", "original");
    let id = scan(home.path())
        .unwrap()
        .into_iter()
        .find(|e| e.view.kind == "prompts")
        .unwrap()
        .view
        .id;
    set_at(home.path(), &id, false).unwrap();
    put(home.path(), ".claude/commands/demo.md", "external change");
    assert!(set_at(home.path(), &id, true).is_err());
    assert_eq!(
        fs::read_to_string(home.path().join(".claude/commands/demo.md")).unwrap(),
        "external change"
    );
    assert!(set_at(home.path(), "../../outside", true).is_err());
    let home = tempfile::tempdir().unwrap();
    let original = "[mcp_servers.stringai_image]\nurl = 'https://other.invalid/mcp'\n";
    put(home.path(), ".codex/config.toml", original);
    assert!(install_at(home.path(), "Codex", "https://www.string.ink", "secret").is_err());
    assert_eq!(
        fs::read_to_string(home.path().join(".codex/config.toml")).unwrap(),
        original
    );
    put(home.path(), ".claude.json", "corrupted");
    assert!(scan(home.path()).is_err());
}

#[test]
fn only_existing_active_ordinary_keys_can_authenticate_string_mcp() {
    use crate::types::KeySelectSummary;
    let valid = KeySelectSummary {
        id: 1,
        purpose: "api".into(),
        status: "active".into(),
        ..Default::default()
    };
    assert!(validate_string_key(&valid).is_ok());
    for invalid in [
        KeySelectSummary {
            purpose: "webchat".into(),
            ..valid.clone()
        },
        KeySelectSummary {
            purpose: "launcher".into(),
            ..valid.clone()
        },
        KeySelectSummary {
            is_hidden: true,
            ..valid.clone()
        },
        KeySelectSummary {
            auto_managed: true,
            ..valid.clone()
        },
        KeySelectSummary {
            status: "revoked".into(),
            ..valid
        },
    ] {
        assert!(validate_string_key(&invalid).is_err());
    }
}

#[test]
fn stale_writes_are_rejected_without_overwriting_external_changes() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), ".claude.json", "external change");
    assert!(
        write(
            home.path(),
            &home.path().join(".claude.json"),
            b"replacement",
            Some(b"old")
        )
        .is_err()
    );
    assert!(
        write(
            home.path(),
            &home.path().join(".claude.json"),
            b"replacement",
            None
        )
        .is_err()
    );
    assert_eq!(
        fs::read_to_string(home.path().join(".claude.json")).unwrap(),
        "external change"
    );
    assert!(
        !home
            .path()
            .join(".string-ai-launcher/resource-backups")
            .exists()
    );
}

#[test]
fn disabled_resources_are_included_in_definition_backups() {
    let home = tempfile::tempdir().unwrap();
    put(
        home.path(),
        ".claude/commands/review.md",
        "review instructions",
    );
    put(
        home.path(),
        ".claude.json",
        r#"{"mcpServers":{"demo":{"command":"echo"}}}"#,
    );
    for e in scan(home.path())
        .unwrap()
        .into_iter()
        .filter(|e| e.view.installed)
    {
        set_at(home.path(), &e.view.id, false).unwrap();
    }
    let definitions = collect(home.path()).unwrap();
    assert!(
        definitions
            .iter()
            .any(|d| String::from_utf8_lossy(&d.data).contains("review instructions"))
    );
    assert!(
        definitions
            .iter()
            .any(|d| String::from_utf8_lossy(&d.data).contains(DISABLED_MCP))
    );
}

#[test]
#[ignore = "read-only scan of this machine's resource definitions; reports counts only"]
fn inspect_local_resource_counts() {
    let start = std::time::Instant::now();
    let items = super::super::catalog::list().unwrap();
    println!(
        "resources={} installed={} mcp={} skills={} prompts={} elapsed_ms={}",
        items.len(),
        items.iter().filter(|i| i.installed).count(),
        items.iter().filter(|i| i.kind == "mcp").count(),
        items.iter().filter(|i| i.kind == "skills").count(),
        items.iter().filter(|i| i.kind == "prompts").count(),
        start.elapsed().as_millis()
    );
}
