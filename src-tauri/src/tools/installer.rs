mod cli_archive;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
#[cfg(unix)]
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use base64::Engine;
use chrono::{Duration, Utc};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use tar::Archive;
use tokio::io::AsyncWriteExt;

use crate::error::{LauncherError, Result};
use crate::settings;
use crate::types::{InstallAction, InstallProgress, ToolActionPlan};

const MAX_DOWNLOAD_BYTES: u64 = 1_200_000_000;
/// Self-hosted installer mirror. Preferred over upstream sources because the
/// official CDNs are frequently throttled or unreachable from mainland China.
const MIRROR_MANIFEST_URL: &str = "https://updates.string.ink/mirrors/manifest.json";
const MIRROR_HOST: &str = "updates.string.ink";
const AGENTSMIRROR_HOST: &str = "codexapp.agentsmirror.com";
const NPMMIRROR_HOST: &str = "registry.npmmirror.com";
const NPM_HOST: &str = "registry.npmjs.org";
const OPENAI_DOWNLOAD_HOST: &str = "persistent.oaistatic.com";
const OPENAI_TEAM_ID: &str = "2DC432GLL2";
const CODEX_BUNDLE_ID: &str = "com.openai.codex";
const WORKBUDDY_MANIFEST_HOST: &str = "copilot.tencent.com";
const WORKBUDDY_DOWNLOAD_HOST: &str = "download.codebuddy.cn";
const WORKBUDDY_BUNDLE_ID: &str = "com.workbuddy.workbuddy";
const WORKBUDDY_TEAM_ID: &str = "FN2V63AD2J";

#[derive(Debug, Clone)]
pub enum ResolvedAction {
    CodexCli(CodexCliAction),
    CodexDesktop(CodexDesktopAction),
    WorkBuddyDesktop(WorkBuddyDesktopAction),
    CodexCliUninstall(CodexCliUninstallAction),
    #[cfg(target_os = "macos")]
    MacDesktopUninstall(MacDesktopUninstallAction),
    #[cfg(target_os = "windows")]
    WindowsCodexUninstall(WindowsCodexUninstallAction),
}

#[derive(Debug, Clone)]
pub struct PlannedAction {
    pub public: ToolActionPlan,
    pub resolved: ResolvedAction,
}

#[derive(Debug, Clone)]
pub struct CodexCliAction {
    version: String,
    target: String,
    primary_url: String,
    fallback_url: String,
    integrity: String,
}

#[derive(Debug, Clone)]
pub struct CodexDesktopAction {
    platform: String,
    arch: String,
    version: String,
    file_name: String,
    primary_url: String,
    fallback_url: String,
    sha256: String,
    fallback_version: String,
    fallback_sha256: String,
}

#[derive(Debug, Clone)]
pub struct WorkBuddyDesktopAction {
    version: String,
    download_url: String,
    sha256: String,
}

#[derive(Debug, Clone)]
pub struct CodexCliUninstallAction {
    paths: CliUninstallPaths,
    remove_visible_bin: bool,
    remove_profile_block: bool,
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone)]
pub struct MacDesktopUninstallAction {
    target: PathBuf,
    bundle_id: String,
    team_id: String,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone)]
pub struct WindowsCodexUninstallAction {
    package_full_name: String,
}

#[derive(Debug, Clone)]
struct CliUninstallPaths {
    managed_root: PathBuf,
    visible_bin: PathBuf,
    profile: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
struct CodexCliReceipt {
    schema: String,
    managed_root: String,
    version: String,
    binary_sha256: String,
}

const CODEX_CLI_RECEIPT_SCHEMA: &str = "string-ai-launcher/codex-cli/v1";

#[derive(Debug)]
struct DesktopSelection {
    version: String,
    file_name: String,
    primary_url: String,
    fallback_url: String,
    sha256: String,
    size: u64,
    platform: String,
    arch: String,
}

/// One mirrored artifact as published in `mirrors/manifest.json`.
#[derive(Debug, Clone, Deserialize)]
struct MirrorArtifact {
    file: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    version: String,
    #[serde(default)]
    official: String,
}

#[derive(Debug, Deserialize)]
struct MirrorTool {
    #[serde(default)]
    version: String,
    #[serde(default)]
    platforms: HashMap<String, MirrorArtifact>,
    #[serde(default)]
    packages: HashMap<String, MirrorArtifact>,
}

#[derive(Debug, Deserialize)]
struct MirrorManifest {
    #[serde(default)]
    tools: HashMap<String, MirrorTool>,
}

/// Map the launcher's own platform/arch labels onto the mirror's keys
/// (`windows-x64`, `macos-x64`, `macos-aarch64`, `darwin-arm64`, `win32-x64`).
fn mirror_platform_key(platform: &str, arch: &str) -> String {
    let arch = if arch.eq_ignore_ascii_case("arm64") || arch.eq_ignore_ascii_case("aarch64") {
        "aarch64"
    } else {
        "x64"
    };
    format!("{platform}-{arch}")
}

/// Look up a mirrored artifact. Returns `None` for any problem (manifest
/// unreachable, no entry, version mismatch) so callers silently fall back to
/// the upstream source instead of failing the whole install.
async fn mirror_artifact(
    tool: &str,
    platform: &str,
    version: Option<&str>,
) -> Option<MirrorArtifact> {
    let client = http_client().ok()?;
    let manifest: MirrorManifest = fetch_json(&client, MIRROR_MANIFEST_URL).await.ok()?;
    let entry = manifest.tools.get(tool)?;
    if let Some(want) = version
        && !entry.version.is_empty()
        && entry.version != want
    {
        return None;
    }
    let artifact = entry
        .platforms
        .get(platform)
        .or_else(|| entry.packages.get(platform))?;
    if let Some(want) = version
        && !artifact.version.is_empty()
        && artifact.version != want
    {
        return None;
    }
    // Never download from an unexpected host, even if the manifest says so.
    if validate_download_url(&artifact.file, MIRROR_HOST).is_err() {
        return None;
    }
    if artifact.sha256.is_empty() {
        return None;
    }
    Some(artifact.clone())
}

#[derive(Debug, Clone, Deserialize)]
struct NpmMetadata {
    version: String,
    dist: NpmDist,
}

#[derive(Debug, Clone, Deserialize)]
struct NpmDist {
    tarball: String,
    integrity: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Deserialize)]
struct DesktopManifest {
    sources: DesktopSources,
}

#[derive(Debug, Deserialize)]
struct DesktopSources {
    windows: WindowsSource,
    macos: BTreeMap<String, MacSource>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WindowsSource {
    architectures: BTreeMap<String, WindowsArchitecture>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WindowsArchitecture {
    architecture: String,
    version: String,
    content_length: u64,
    package_moniker: String,
    catalog: WindowsCatalog,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WindowsCatalog {
    package_full_name: String,
    package_family_name: String,
    hash_algorithm: String,
    hash: String,
    content_length: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MacSource {
    url: String,
    content_length: u64,
    bundle_short_version: String,
    sha256: String,
    bundle_identifier: String,
    team_identifier: String,
}

#[derive(Debug, Deserialize)]
struct WorkBuddyUpdate {
    version: String,
    url: String,
    #[serde(rename = "sha256hash")]
    sha256: String,
}

pub async fn plan(tool_id: &str, action: &InstallAction) -> Result<PlannedAction> {
    match action.kind.as_str() {
        "managed_codex_cli" => plan_codex_cli(tool_id, action).await,
        "managed_codex_desktop" => plan_codex_desktop(tool_id, action).await,
        "managed_workbuddy_cn_desktop" => plan_workbuddy_desktop(tool_id, action).await,
        kind => Err(LauncherError::Unsupported(format!(
            "install action kind is not supported: {kind}"
        ))),
    }
}

pub fn supports(tool_id: &str) -> bool {
    match tool_id {
        "codex" => matches!(std::env::consts::OS, "macos" | "windows"),
        "codex_desktop" => matches!(std::env::consts::OS, "macos" | "windows"),
        "workbuddy_cn" => std::env::consts::OS == "macos",
        _ => false,
    }
}

pub fn supports_action(tool_id: &str, action: &InstallAction) -> bool {
    matches!(
        (tool_id, action.kind.as_str()),
        ("codex", "managed_codex_cli")
            | ("codex_desktop", "managed_codex_desktop")
            | ("workbuddy_cn", "managed_workbuddy_cn_desktop")
    )
}

pub fn default_action(tool_id: &str) -> Result<InstallAction> {
    match tool_id {
        "codex" => Ok(InstallAction {
            id: "managed_codex_cli".to_string(),
            kind: "managed_codex_cli".to_string(),
            label: "Install Codex CLI".to_string(),
            primary_url: "https://registry.npmmirror.com".to_string(),
            fallback_url: "https://registry.npmjs.org".to_string(),
            ..Default::default()
        }),
        "codex_desktop" => Ok(InstallAction {
            id: "managed_codex_desktop".to_string(),
            kind: "managed_codex_desktop".to_string(),
            label: "Install Codex Desktop".to_string(),
            fallback_url: "official".to_string(),
            manifest_url: "https://codexapp.agentsmirror.com/latest/manifest".to_string(),
            checksums_url: "https://codexapp.agentsmirror.com/latest/checksums".to_string(),
            ..Default::default()
        }),
        "workbuddy_cn" => Ok(InstallAction {
            id: "managed_workbuddy_cn_desktop".to_string(),
            kind: "managed_workbuddy_cn_desktop".to_string(),
            label: "Install WorkBuddyCN".to_string(),
            manifest_url: "https://copilot.tencent.com/v2/update".to_string(),
            ..Default::default()
        }),
        _ => Err(LauncherError::Unsupported(format!(
            "one-click installation is unavailable for {tool_id}"
        ))),
    }
}

async fn plan_codex_cli(tool_id: &str, action: &InstallAction) -> Result<PlannedAction> {
    validate_base_url(&action.primary_url, NPMMIRROR_HOST)?;
    validate_base_url(&action.fallback_url, NPM_HOST)?;
    let client = http_client()?;
    let root: NpmMetadata = fetch_json(
        &client,
        &format!("{}/@openai%2Fcodex/latest", action.fallback_url),
    )
    .await?;
    let tag = npm_platform_tag()?;
    let platform_version = format!("{}-{tag}", root.version);
    let fallback: NpmMetadata = fetch_json(
        &client,
        &format!("{}/@openai%2Fcodex/{platform_version}", action.fallback_url),
    )
    .await?;
    validate_download_url(&fallback.dist.tarball, NPM_HOST)?;
    parse_sha512_integrity(&fallback.dist.integrity)?;
    let mirror = fetch_json::<NpmMetadata>(
        &client,
        &format!("{}/@openai%2Fcodex/{platform_version}", action.primary_url),
    )
    .await
    .ok()
    .filter(|candidate| {
        candidate.version == fallback.version
            && candidate.dist.integrity == fallback.dist.integrity
            && validate_download_url(&candidate.dist.tarball, NPMMIRROR_HOST).is_ok()
    });
    let (primary, source) = match mirror {
        Some(candidate) => (candidate, "npmmirror"),
        None => (fallback.clone(), "npm official registry"),
    };
    // Self-hosted mirror wins over both npm endpoints when it carries this
    // exact version; the tarball bytes are identical so the npm integrity
    // (sha512) check below still validates the download.
    let mut download_url = primary.dist.tarball.clone();
    let mut source_label = source.to_string();
    let mut download_size = primary.dist.size;
    if let Some(artifact) = mirror_artifact("codex_cli", &tag, Some(&root.version)).await {
        download_url = artifact.file;
        source_label = "String AI mirror".to_string();
        if artifact.size > 0 {
            download_size = artifact.size;
        }
    }
    let target =
        default_install_paths()?
            .releases
            .join(format!("{}-{}", root.version, vendor_target()?));
    Ok(PlannedAction {
        public: ToolActionPlan {
            id: random_plan_id(),
            tool_id: tool_id.to_string(),
            action: "install".to_string(),
            title: "Install Codex CLI".to_string(),
            version: root.version.clone(),
            source: source_label,
            fallback_source: "npm official registry".to_string(),
            download_size,
            target: target.display().to_string(),
            requires_admin: false,
            steps: vec![
                "downloadPlatformPackage".to_string(),
                "verifyNpmIntegrity".to_string(),
                "extractManagedRelease".to_string(),
                "verifyCliVersion".to_string(),
                "switchActiveVersion".to_string(),
            ],
            remove_paths: Vec::new(),
            preserve_paths: Vec::new(),
            expires_at: (Utc::now() + Duration::minutes(10)).to_rfc3339(),
        },
        resolved: ResolvedAction::CodexCli(CodexCliAction {
            version: root.version,
            target: vendor_target()?.to_string(),
            primary_url: download_url,
            fallback_url: fallback.dist.tarball,
            integrity: primary.dist.integrity.clone(),
        }),
    })
}

async fn plan_codex_desktop(tool_id: &str, action: &InstallAction) -> Result<PlannedAction> {
    validate_download_url(&action.manifest_url, AGENTSMIRROR_HOST)?;
    validate_download_url(&action.checksums_url, AGENTSMIRROR_HOST)?;
    let client = http_client()?;
    let platform = std::env::consts::OS;
    let arch = normalized_arch()?;
    let mirror_key = mirror_platform_key(platform, &arch);
    let mirrored = match mirror_artifact("codex_desktop", &mirror_key, None).await {
        Some(artifact) => match mirrored_desktop_selection(platform, &arch, artifact) {
            Ok(selection) => Some(selection),
            Err(error) => {
                log::warn!("Codex mirror metadata rejected: {error}");
                None
            }
        },
        None => None,
    };
    let (selection, source_label) = if let Some(selection) = mirrored {
        (selection, "String AI mirror")
    } else {
        let (manifest, checksums) = tokio::try_join!(
            fetch_json::<DesktopManifest>(&client, &action.manifest_url),
            fetch_text(&client, &action.checksums_url),
        )?;
        (
            desktop_selection(&manifest, &checksums)?,
            "agentsmirror (R2 / IHEP)",
        )
    };
    let fallback_version = selection.version.clone();
    let fallback_sha256 = selection.sha256.clone();
    Ok(PlannedAction {
        public: ToolActionPlan {
            id: random_plan_id(),
            tool_id: tool_id.to_string(),
            action: "install".to_string(),
            title: "Install Codex Desktop".to_string(),
            version: selection.version.clone(),
            source: source_label.to_string(),
            fallback_source: if selection.platform == "windows" {
                "Microsoft Store"
            } else {
                "OpenAI"
            }
            .to_string(),
            download_size: selection.size,
            target: desktop_target_path()?.display().to_string(),
            requires_admin: false,
            steps: vec![
                "downloadSignedDesktopPackage".to_string(),
                "verifyChecksumAndSignature".to_string(),
                "verifyOpenAiIdentity".to_string(),
                "installCurrentUser".to_string(),
                "verifyDesktopVersion".to_string(),
            ],
            remove_paths: Vec::new(),
            preserve_paths: Vec::new(),
            expires_at: (Utc::now() + Duration::minutes(10)).to_rfc3339(),
        },
        resolved: ResolvedAction::CodexDesktop(CodexDesktopAction {
            platform: selection.platform,
            arch: selection.arch,
            version: selection.version,
            file_name: selection.file_name,
            primary_url: selection.primary_url,
            fallback_url: selection.fallback_url,
            sha256: selection.sha256,
            fallback_version,
            fallback_sha256,
        }),
    })
}

fn mirrored_desktop_selection(
    platform: &str,
    arch: &str,
    artifact: MirrorArtifact,
) -> Result<DesktopSelection> {
    if !matches!(platform, "windows" | "macos") || !matches!(arch, "x64" | "arm64") {
        return Err(LauncherError::Unsupported(platform.to_string()));
    }
    let fallback_url = if platform == "windows" {
        "msstore".to_string()
    } else {
        validate_download_url(&artifact.official, OPENAI_DOWNLOAD_HOST)?;
        artifact.official.clone()
    };
    let mut selection = DesktopSelection {
        version: String::new(),
        file_name: "ChatGPT.dmg".into(),
        primary_url: String::new(),
        fallback_url,
        sha256: String::new(),
        size: 0,
        platform: platform.into(),
        arch: arch.into(),
    };
    apply_desktop_mirror(&mut selection, artifact)?;
    Ok(selection)
}

fn apply_desktop_mirror(selection: &mut DesktopSelection, artifact: MirrorArtifact) -> Result<()> {
    validate_download_url(&artifact.file, MIRROR_HOST)?;
    let parts: Vec<_> = artifact.version.split('.').collect();
    let expected_parts = if selection.platform == "windows" {
        4
    } else {
        3
    };
    if parts.len() != expected_parts
        || parts.iter().any(|part| {
            part.is_empty()
                || !part.bytes().all(|byte| byte.is_ascii_digit())
                || (selection.platform == "windows" && part.parse::<u16>().is_err())
        })
        || hex::decode(&artifact.sha256).map_or(true, |hash| hash.len() != 32)
        || artifact.size == 0
        || artifact.size > MAX_DOWNLOAD_BYTES
    {
        return Err(LauncherError::Api(
            "invalid Codex Desktop mirror version, checksum or size".to_string(),
        ));
    }
    if selection.platform == "windows" {
        selection.file_name = format!(
            "OpenAI.Codex_{}_{}__2p2nqsd0c76g0.Msix",
            artifact.version, selection.arch
        );
    }
    selection.version = artifact.version;
    selection.primary_url = artifact.file;
    selection.sha256 = artifact.sha256;
    selection.size = artifact.size;
    Ok(())
}

async fn plan_workbuddy_desktop(tool_id: &str, action: &InstallAction) -> Result<PlannedAction> {
    if std::env::consts::OS != "macos" {
        return Err(LauncherError::Unsupported(
            "WorkBuddy one-click installation currently supports macOS".to_string(),
        ));
    }
    validate_workbuddy_manifest_url(&action.manifest_url)?;
    let arch = normalized_arch()?;
    let platform = format!("workbuddy-darwin-{arch}");
    let manifest_url = format!("{}?platform={platform}&version=0.0.0", action.manifest_url);
    let client = http_client()?;
    let update: WorkBuddyUpdate = fetch_json(&client, &manifest_url).await?;
    validate_workbuddy_download_url(&update.url, &arch, "zip")?;
    let download_url = update
        .url
        .strip_suffix(".zip")
        .map(|prefix| format!("{prefix}.dmg"))
        .ok_or_else(|| LauncherError::Api("WorkBuddy updater URL is invalid".to_string()))?;
    validate_workbuddy_download_url(&download_url, &arch, "dmg")?;
    if update.sha256.len() != 64 || !update.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(LauncherError::Api(
            "WorkBuddy updater returned an invalid SHA-256".to_string(),
        ));
    }
    let size = fetch_content_length(&client, &download_url).await?;
    let target = workbuddy_target_path()?;
    Ok(PlannedAction {
        public: ToolActionPlan {
            id: random_plan_id(),
            tool_id: tool_id.to_string(),
            action: "install".to_string(),
            title: "Install WorkBuddyCN".to_string(),
            version: update.version.clone(),
            source: "WorkBuddy CN official CDN".to_string(),
            fallback_source: "none".to_string(),
            download_size: size,
            target: target.display().to_string(),
            requires_admin: false,
            steps: vec![
                "closeWorkBuddy".to_string(),
                "downloadWorkBuddyOfficial".to_string(),
                "verifyWorkBuddyChecksum".to_string(),
                "verifyTencentSignature".to_string(),
                "installCurrentUser".to_string(),
            ],
            remove_paths: Vec::new(),
            preserve_paths: Vec::new(),
            expires_at: (Utc::now() + Duration::minutes(10)).to_rfc3339(),
        },
        resolved: ResolvedAction::WorkBuddyDesktop(WorkBuddyDesktopAction {
            version: update.version,
            download_url,
            sha256: update.sha256,
        }),
    })
}

pub fn plan_uninstall(tool_id: &str) -> Result<PlannedAction> {
    match tool_id {
        "codex" => plan_codex_cli_uninstall(),
        "codex_desktop" => plan_codex_desktop_uninstall(),
        "workbuddy_cn" => plan_workbuddy_uninstall(),
        "claude_code" | "claude_desktop" => Err(LauncherError::Unsupported(format!(
            "{tool_id} is coming soon"
        ))),
        _ => Err(LauncherError::InvalidInput(format!(
            "unknown client: {tool_id}"
        ))),
    }
}

pub fn uninstall_available(tool_id: &str) -> bool {
    plan_uninstall(tool_id).is_ok()
}

fn plan_codex_cli_uninstall() -> Result<PlannedAction> {
    #[cfg(windows)]
    return Err(LauncherError::Unsupported(
        "Codex CLI uninstall cannot safely distinguish the managed Windows copy".to_string(),
    ));

    #[cfg(not(windows))]
    {
        let paths = default_cli_uninstall_paths()?;
        if !managed_codex_receipt_is_valid(&paths.managed_root)? {
            #[cfg(target_os = "macos")]
            {
                let target = find_verified_macos_uninstall_target(
                    "codex_desktop",
                    CODEX_BUNDLE_ID,
                    OPENAI_TEAM_ID,
                )?;
                return Ok(mac_desktop_uninstall_plan(
                    "codex",
                    "Codex CLI (provided by Codex Desktop)",
                    macos_app_version(&target).unwrap_or_default(),
                    target,
                    CODEX_BUNDLE_ID,
                    OPENAI_TEAM_ID,
                    codex_preserve_paths()?,
                ));
            }
            #[cfg(not(target_os = "macos"))]
            return Err(LauncherError::Unsupported(
                "Codex CLI was not installed by String AI Launcher".to_string(),
            ));
        }
        let mut remove_paths = vec![paths.managed_root.display().to_string()];
        let remove_visible_bin =
            visible_bin_is_managed_symlink(&paths.visible_bin, &paths.managed_root)?;
        if remove_visible_bin {
            remove_paths.push(paths.visible_bin.display().to_string());
        }
        let remove_profile_block = profile_has_managed_path_block(&paths.profile)?;
        if remove_profile_block {
            remove_paths.push(format!(
                "{} (String AI Launcher PATH block only)",
                paths.profile.display()
            ));
        }
        Ok(PlannedAction {
            public: ToolActionPlan {
                id: random_plan_id(),
                tool_id: "codex".to_string(),
                action: "uninstall".to_string(),
                title: "Uninstall Codex CLI".to_string(),
                version: String::new(),
                source: "String AI Launcher managed installation".to_string(),
                fallback_source: "none".to_string(),
                download_size: 0,
                target: paths.managed_root.display().to_string(),
                requires_admin: false,
                steps: vec![
                    "verifyLauncherManagedInstall".to_string(),
                    "removeManagedPathEntry".to_string(),
                    "removeManagedCliRelease".to_string(),
                    "preserveCodexConfiguration".to_string(),
                ],
                remove_paths,
                preserve_paths: codex_preserve_paths()?,
                expires_at: (Utc::now() + Duration::minutes(10)).to_rfc3339(),
            },
            resolved: ResolvedAction::CodexCliUninstall(CodexCliUninstallAction {
                paths,
                remove_visible_bin,
                remove_profile_block,
            }),
        })
    }
}

fn plan_codex_desktop_uninstall() -> Result<PlannedAction> {
    #[cfg(target_os = "macos")]
    {
        let target =
            find_verified_macos_uninstall_target("codex_desktop", CODEX_BUNDLE_ID, OPENAI_TEAM_ID)?;
        let version = macos_app_version(&target).unwrap_or_default();
        Ok(mac_desktop_uninstall_plan(
            "codex_desktop",
            "Codex Desktop",
            version,
            target,
            CODEX_BUNDLE_ID,
            OPENAI_TEAM_ID,
            codex_preserve_paths()?,
        ))
    }
    #[cfg(target_os = "windows")]
    {
        let package_full_name = windows_codex_package_full_name()?;
        Ok(PlannedAction {
            public: ToolActionPlan {
                id: random_plan_id(),
                tool_id: "codex_desktop".to_string(),
                action: "uninstall".to_string(),
                title: "Uninstall Codex Desktop".to_string(),
                version: String::new(),
                source: "Microsoft Appx current-user package".to_string(),
                fallback_source: "none".to_string(),
                download_size: 0,
                target: format!("package:{package_full_name}"),
                requires_admin: false,
                steps: vec![
                    "verifyOpenAiPackageFamily".to_string(),
                    "closeCodexDesktop".to_string(),
                    "removeCurrentUserPackage".to_string(),
                    "preserveCodexConfiguration".to_string(),
                ],
                remove_paths: vec![format!("package:{package_full_name}")],
                preserve_paths: codex_preserve_paths()?,
                expires_at: (Utc::now() + Duration::minutes(10)).to_rfc3339(),
            },
            resolved: ResolvedAction::WindowsCodexUninstall(WindowsCodexUninstallAction {
                package_full_name,
            }),
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    Err(LauncherError::Unsupported(
        "Codex Desktop uninstall is unavailable on this platform".to_string(),
    ))
}

fn plan_workbuddy_uninstall() -> Result<PlannedAction> {
    #[cfg(target_os = "macos")]
    {
        let target = find_verified_macos_uninstall_target(
            "workbuddy_cn",
            WORKBUDDY_BUNDLE_ID,
            WORKBUDDY_TEAM_ID,
        )?;
        let version = macos_app_version(&target).unwrap_or_default();
        Ok(mac_desktop_uninstall_plan(
            "workbuddy_cn",
            "WorkBuddyCN",
            version,
            target,
            WORKBUDDY_BUNDLE_ID,
            WORKBUDDY_TEAM_ID,
            workbuddy_preserve_paths()?,
        ))
    }
    #[cfg(not(target_os = "macos"))]
    Err(LauncherError::Unsupported(
        "WorkBuddyCN uninstall is unavailable on this platform".to_string(),
    ))
}

#[cfg(target_os = "macos")]
fn mac_desktop_uninstall_plan(
    tool_id: &str,
    name: &str,
    version: String,
    target: PathBuf,
    bundle_id: &str,
    team_id: &str,
    preserve_paths: Vec<String>,
) -> PlannedAction {
    PlannedAction {
        public: ToolActionPlan {
            id: random_plan_id(),
            tool_id: tool_id.to_string(),
            action: "uninstall".to_string(),
            title: format!("Uninstall {name}"),
            version,
            source: "verified signed application".to_string(),
            fallback_source: "none".to_string(),
            download_size: 0,
            target: target.display().to_string(),
            requires_admin: target.starts_with("/Applications"),
            steps: vec![
                "verifySignedApplicationIdentity".to_string(),
                "closeDesktopApplication".to_string(),
                "removeApplicationBundle".to_string(),
                "preserveClientConfiguration".to_string(),
            ],
            remove_paths: vec![target.display().to_string()],
            preserve_paths,
            expires_at: (Utc::now() + Duration::minutes(10)).to_rfc3339(),
        },
        resolved: ResolvedAction::MacDesktopUninstall(MacDesktopUninstallAction {
            target,
            bundle_id: bundle_id.to_string(),
            team_id: team_id.to_string(),
        }),
    }
}

fn codex_preserve_paths() -> Result<Vec<String>> {
    let home = dirs::home_dir()
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?;
    Ok(vec![
        home.join(".codex").display().to_string(),
        settings::launcher_home()?
            .join("backups")
            .display()
            .to_string(),
    ])
}

fn workbuddy_preserve_paths() -> Result<Vec<String>> {
    let home = dirs::home_dir()
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?;
    Ok(vec![
        home.join(".workbuddy/models.json").display().to_string(),
        settings::launcher_home()?
            .join("backups")
            .display()
            .to_string(),
    ])
}

pub async fn execute<F>(action: PlannedAction, progress: F) -> Result<()>
where
    F: Fn(InstallProgress) + Send + Sync,
{
    let expires = chrono::DateTime::parse_from_rfc3339(&action.public.expires_at)
        .map_err(|error| LauncherError::InvalidInput(error.to_string()))?;
    if Utc::now() >= expires.with_timezone(&Utc) {
        return Err(LauncherError::InvalidInput(
            "tool action plan has expired".to_string(),
        ));
    }
    match action.resolved {
        ResolvedAction::CodexCli(resolved) => {
            execute_codex_cli(&action.public.tool_id, resolved, &progress).await
        }
        ResolvedAction::CodexDesktop(resolved) => {
            execute_codex_desktop(&action.public.tool_id, resolved, &progress).await
        }
        ResolvedAction::WorkBuddyDesktop(resolved) => {
            execute_workbuddy_desktop(&action.public.tool_id, resolved, &progress).await
        }
        ResolvedAction::CodexCliUninstall(resolved) => {
            execute_codex_cli_uninstall(&action.public.tool_id, resolved, &progress)
        }
        #[cfg(target_os = "macos")]
        ResolvedAction::MacDesktopUninstall(resolved) => {
            execute_macos_desktop_uninstall(&action.public.tool_id, resolved, &progress)
        }
        #[cfg(target_os = "windows")]
        ResolvedAction::WindowsCodexUninstall(resolved) => {
            execute_windows_codex_uninstall(&action.public.tool_id, resolved, &progress)
        }
    }
}

async fn execute_codex_cli<F>(tool_id: &str, action: CodexCliAction, progress: &F) -> Result<()>
where
    F: Fn(InstallProgress),
{
    let temp = tempfile::tempdir().map_err(|error| LauncherError::io("temp", error))?;
    let archive = temp.path().join("codex.tgz");
    emit(progress, tool_id, "download", "downloadingPreferred", 1, 5);
    if download_with_progress(&action.primary_url, &archive, tool_id, progress)
        .await
        .is_err()
        || verify_sha512(&archive, &action.integrity).is_err()
    {
        emit(
            progress,
            tool_id,
            "download",
            "downloadingOfficialNpm",
            1,
            5,
        );
        download_with_progress(&action.fallback_url, &archive, tool_id, progress).await?;
    }
    verify_sha512(&archive, &action.integrity)?;
    emit(progress, tool_id, "verify", "integrityVerified", 2, 5);
    let paths = default_install_paths()?;
    install_cli_archive(&archive, &action.version, &action.target, &paths).await?;
    emit(progress, tool_id, "install", "releaseActivated", 4, 5);
    emit(progress, tool_id, "done", "installed", 5, 5);
    Ok(())
}

async fn execute_codex_desktop<F>(
    tool_id: &str,
    mut action: CodexDesktopAction,
    progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    let temp = tempfile::tempdir().map_err(|error| LauncherError::io("temp", error))?;
    let package = temp.path().join(&action.file_name);
    emit(
        progress,
        tool_id,
        "download",
        "downloadingAgentsMirror",
        1,
        5,
    );
    let primary_result =
        match download_with_progress(&action.primary_url, &package, tool_id, progress).await {
            Ok(()) => verify_sha256(&package, &action.sha256),
            Err(error) => Err(error),
        };
    if let Err(error) = primary_result {
        log::warn!("Codex Desktop primary download or checksum failed: {error}");
        if action.platform == "windows" && action.fallback_url == "msstore" {
            return Err(LauncherError::Installation("INSTALL_DOWNLOAD_FAILED"));
        }
        emit(
            progress,
            tool_id,
            "download",
            "downloadingOfficialDesktop",
            1,
            5,
        );
        download_desktop_fallback(&mut action, &package).await?;
    }
    verify_sha256(&package, &action.sha256)?;
    emit(progress, tool_id, "verify", "checksumVerified", 2, 5);
    match action.platform.as_str() {
        "macos" => install_macos_dmg(&package, &action.version, tool_id, progress),
        "windows" => {
            install_windows_msix(&package, &action.version, &action.arch, tool_id, progress).await
        }
        _ => Err(LauncherError::Unsupported(action.platform)),
    }
}

async fn download_desktop_fallback(action: &mut CodexDesktopAction, package: &Path) -> Result<()> {
    download_to(&action.fallback_url, package).await?;
    verify_sha256(package, &action.fallback_sha256)?;
    action.version = action.fallback_version.clone();
    action.sha256 = action.fallback_sha256.clone();
    Ok(())
}

async fn execute_workbuddy_desktop<F>(
    tool_id: &str,
    action: WorkBuddyDesktopAction,
    progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    let temp = tempfile::tempdir().map_err(|error| LauncherError::io("temp", error))?;
    let package = temp.path().join("WorkBuddy.dmg");
    emit(
        progress,
        tool_id,
        "download",
        "downloadingWorkBuddyOfficial",
        1,
        5,
    );
    download_with_progress(&action.download_url, &package, tool_id, progress).await?;
    verify_sha256(&package, &action.sha256)?;
    emit(
        progress,
        tool_id,
        "verify",
        "workBuddyChecksumVerified",
        2,
        5,
    );
    install_workbuddy_dmg(&package, &action.version, tool_id, progress)
}

#[derive(Debug, Clone)]
struct InstallPaths {
    releases: PathBuf,
    current: PathBuf,
    visible_bin: PathBuf,
    update_profile: bool,
}

const CODEX_PATH_BLOCK_BEGIN: &str = "# >>> string-ai launcher codex >>>";
const CODEX_PATH_BLOCK_END: &str = "# <<< string-ai launcher codex <<<";

fn default_install_paths() -> Result<InstallPaths> {
    let home = settings::launcher_home()?.join("tools/codex");
    let visible = dirs::home_dir()
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?
        .join(".local/bin")
        .join(if cfg!(windows) { "codex.exe" } else { "codex" });
    Ok(InstallPaths {
        releases: home.join("releases"),
        current: home.join("current"),
        visible_bin: visible,
        update_profile: true,
    })
}

fn default_cli_uninstall_paths() -> Result<CliUninstallPaths> {
    let home = dirs::home_dir()
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?;
    Ok(CliUninstallPaths {
        managed_root: settings::launcher_home()?.join("tools/codex"),
        visible_bin: home.join(".local/bin").join(if cfg!(windows) {
            "codex.exe"
        } else {
            "codex"
        }),
        profile: home.join(if cfg!(target_os = "macos") {
            ".zprofile"
        } else {
            ".profile"
        }),
    })
}

fn managed_root_is_safe_dir(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir() && !metadata.file_type().is_symlink()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(LauncherError::io(path, error)),
    }
}

fn codex_cli_receipt_path(managed_root: &Path) -> PathBuf {
    managed_root.join("receipt.json")
}

fn managed_codex_receipt_is_valid(managed_root: &Path) -> Result<bool> {
    if !managed_root_is_safe_dir(managed_root)? {
        return Ok(false);
    }
    let receipt_path = codex_cli_receipt_path(managed_root);
    let raw = match fs::read(&receipt_path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(LauncherError::io(&receipt_path, error)),
    };
    let receipt: CodexCliReceipt = serde_json::from_slice(&raw)?;
    let root =
        fs::canonicalize(managed_root).map_err(|error| LauncherError::io(managed_root, error))?;
    if receipt.schema != CODEX_CLI_RECEIPT_SCHEMA
        || receipt.managed_root != root.display().to_string()
    {
        return Ok(false);
    }
    let binary = cli_archive::binary_path(&managed_root.join("current"));
    if !binary.is_file() {
        return Ok(false);
    }
    Ok(hex::encode(file_digest::<Sha256>(&binary)?) == receipt.binary_sha256)
}

fn write_managed_codex_receipt(managed_root: &Path, version: &str) -> Result<()> {
    let root =
        fs::canonicalize(managed_root).map_err(|error| LauncherError::io(managed_root, error))?;
    let binary = cli_archive::binary_path(&managed_root.join("current"));
    let receipt = CodexCliReceipt {
        schema: CODEX_CLI_RECEIPT_SCHEMA.to_string(),
        managed_root: root.display().to_string(),
        version: version.to_string(),
        binary_sha256: hex::encode(file_digest::<Sha256>(&binary)?),
    };
    let mut raw = serde_json::to_vec_pretty(&receipt)?;
    raw.push(b'\n');
    settings::atomic_write(&codex_cli_receipt_path(managed_root), &raw)
}

#[cfg(unix)]
fn visible_bin_is_managed_symlink(visible_bin: &Path, managed_root: &Path) -> Result<bool> {
    let metadata = match fs::symlink_metadata(visible_bin) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(LauncherError::io(visible_bin, error)),
    };
    if !metadata.file_type().is_symlink() {
        return Ok(false);
    }
    let raw_target =
        fs::read_link(visible_bin).map_err(|error| LauncherError::io(visible_bin, error))?;
    let target = if raw_target.is_absolute() {
        raw_target
    } else {
        visible_bin
            .parent()
            .ok_or_else(|| LauncherError::io(visible_bin, "missing parent"))?
            .join(raw_target)
    };
    let managed = match fs::canonicalize(managed_root) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(LauncherError::io(managed_root, error)),
    };
    let target = match fs::canonicalize(&target) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(LauncherError::io(&target, error)),
    };
    Ok(target.starts_with(managed))
}

#[cfg(not(unix))]
fn visible_bin_is_managed_symlink(_visible_bin: &Path, _managed_root: &Path) -> Result<bool> {
    Ok(false)
}

fn profile_has_managed_path_block(profile: &Path) -> Result<bool> {
    match fs::read_to_string(profile) {
        Ok(content) => managed_path_block_range(&content).map(|range| range.is_some()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(LauncherError::io(profile, error)),
    }
}

fn managed_path_block_range(content: &str) -> Result<Option<(usize, usize)>> {
    let mut start = None;
    let mut offset = 0;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if start.is_none() && trimmed == CODEX_PATH_BLOCK_BEGIN {
            start = Some(offset);
        } else if let Some(start) = start
            && trimmed == CODEX_PATH_BLOCK_END
        {
            return Ok(Some((start, offset + line.len())));
        }
        offset += line.len();
    }
    if start.is_some() {
        Err(LauncherError::Other(
            "managed PATH block is incomplete".to_string(),
        ))
    } else {
        Ok(None)
    }
}

fn remove_managed_path_block(profile: &Path) -> Result<()> {
    let content = match fs::read_to_string(profile) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(LauncherError::io(profile, error)),
    };
    if let Some((start, end)) = managed_path_block_range(&content)? {
        let mut output = String::with_capacity(content.len() - (end - start));
        output.push_str(&content[..start]);
        output.push_str(&content[end..]);
        let write_target = match fs::symlink_metadata(profile) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                fs::canonicalize(profile).map_err(|error| LauncherError::io(profile, error))?
            }
            Ok(_) => profile.to_path_buf(),
            Err(error) => return Err(LauncherError::io(profile, error)),
        };
        settings::atomic_write(&write_target, output.as_bytes())?;
    }
    Ok(())
}

fn execute_codex_cli_uninstall<F>(
    tool_id: &str,
    action: CodexCliUninstallAction,
    progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    if !managed_codex_receipt_is_valid(&action.paths.managed_root)? {
        return Err(LauncherError::Unsupported(
            "Codex CLI is no longer a Launcher-managed installation".to_string(),
        ));
    }
    emit(
        progress,
        tool_id,
        "verify",
        "launcherManagedInstallVerified",
        1,
        4,
    );
    if action.remove_profile_block {
        remove_managed_path_block(&action.paths.profile)?;
    }
    if action.remove_visible_bin
        && visible_bin_is_managed_symlink(&action.paths.visible_bin, &action.paths.managed_root)?
    {
        fs::remove_file(&action.paths.visible_bin)
            .map_err(|error| LauncherError::io(&action.paths.visible_bin, error))?;
    }
    emit(progress, tool_id, "uninstall", "managedPathRemoved", 2, 4);
    fs::remove_dir_all(&action.paths.managed_root)
        .map_err(|error| LauncherError::io(&action.paths.managed_root, error))?;
    emit(
        progress,
        tool_id,
        "uninstall",
        "managedReleaseRemoved",
        3,
        4,
    );
    emit(
        progress,
        tool_id,
        "done",
        "uninstalledConfigurationPreserved",
        4,
        4,
    );
    Ok(())
}

async fn install_cli_archive(
    archive_path: &Path,
    version: &str,
    target: &str,
    paths: &InstallPaths,
) -> Result<()> {
    let expected_version = version.to_owned();
    install_cli_archive_with_verifier(archive_path, version, target, paths, |binary| async move {
        verify_codex_binary(&binary, &expected_version).await
    })
    .await
}

async fn install_cli_archive_with_verifier<F, Fut>(
    archive_path: &Path,
    version: &str,
    target: &str,
    paths: &InstallPaths,
    verify: F,
) -> Result<()>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: std::future::Future<Output = Result<()>>,
{
    let parent = paths
        .releases
        .parent()
        .ok_or_else(|| LauncherError::io(&paths.releases, "missing parent"))?;
    fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
    let stage = tempfile::tempdir_in(parent).map_err(|error| LauncherError::io(parent, error))?;
    let extract = stage.path().join("extract");
    fs::create_dir_all(&extract).map_err(|error| LauncherError::io(&extract, error))?;
    extract_safe_tgz(archive_path, &extract)?;
    let release = paths.releases.join(format!("{version}-{target}"));
    let staged_release = stage.path().join("release");
    cli_archive::stage(&extract, &staged_release, target)?;
    // Do not replace a working version, receipt or PATH before the candidate runs.
    verify(cli_archive::binary_path(&staged_release)).await?;
    fs::create_dir_all(&paths.releases)
        .map_err(|error| LauncherError::io(&paths.releases, error))?;
    if release.exists() {
        fs::remove_dir_all(&release).map_err(|error| LauncherError::io(&release, error))?;
    }
    fs::rename(&staged_release, &release).map_err(|error| LauncherError::io(&release, error))?;
    switch_active_release(&release, paths)?;
    write_managed_codex_receipt(parent, version)?;
    Ok(())
}

fn extract_safe_tgz(archive_path: &Path, target: &Path) -> Result<()> {
    let file = File::open(archive_path).map_err(|error| LauncherError::io(archive_path, error))?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    for entry in archive
        .entries()
        .map_err(|error| LauncherError::io(archive_path, error))?
    {
        let mut entry = entry.map_err(|error| LauncherError::io(archive_path, error))?;
        let path = entry
            .path()
            .map_err(|error| LauncherError::io(archive_path, error))?
            .into_owned();
        if path.is_absolute()
            || path
                .components()
                .any(|component| matches!(component, Component::ParentDir | Component::RootDir))
            || !(entry.header().entry_type().is_file() || entry.header().entry_type().is_dir())
        {
            return Err(LauncherError::InvalidInput(
                "Codex archive contains an unsafe entry".to_string(),
            ));
        }
        entry
            .unpack_in(target)
            .map_err(|error| LauncherError::io(target, error))?;
    }
    Ok(())
}

#[cfg(unix)]
fn switch_active_release(release: &Path, paths: &InstallPaths) -> Result<()> {
    use std::os::unix::fs::symlink;
    let parent = paths
        .current
        .parent()
        .ok_or_else(|| LauncherError::io(&paths.current, "missing parent"))?;
    fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
    let temp_link = parent.join(".current-next");
    let _ = fs::remove_file(&temp_link);
    symlink(release, &temp_link).map_err(|error| LauncherError::io(&temp_link, error))?;
    let _ = fs::remove_file(&paths.current);
    fs::rename(&temp_link, &paths.current)
        .map_err(|error| LauncherError::io(&paths.current, error))?;
    let bin_parent = paths
        .visible_bin
        .parent()
        .ok_or_else(|| LauncherError::io(&paths.visible_bin, "missing parent"))?;
    fs::create_dir_all(bin_parent).map_err(|error| LauncherError::io(bin_parent, error))?;
    let temp_bin = bin_parent.join(".codex-next");
    let _ = fs::remove_file(&temp_bin);
    symlink(cli_archive::binary_path(&paths.current), &temp_bin)
        .map_err(|error| LauncherError::io(&temp_bin, error))?;
    let _ = fs::remove_file(&paths.visible_bin);
    fs::rename(&temp_bin, &paths.visible_bin)
        .map_err(|error| LauncherError::io(&paths.visible_bin, error))?;
    if paths.update_profile {
        ensure_user_bin_path(bin_parent)?;
    }
    Ok(())
}

#[cfg(windows)]
fn switch_active_release(release: &Path, paths: &InstallPaths) -> Result<()> {
    let managed_parent = paths
        .current
        .parent()
        .ok_or_else(|| LauncherError::io(&paths.current, "missing parent"))?;
    fs::create_dir_all(managed_parent).map_err(|error| LauncherError::io(managed_parent, error))?;
    let staged_current = managed_parent.join(".current-next");
    let previous_current = managed_parent.join(".current-previous");
    let _ = fs::remove_dir_all(&staged_current);
    let _ = fs::remove_dir_all(&previous_current);
    cli_archive::copy_tree(release, &staged_current)?;
    if paths.current.exists() {
        fs::rename(&paths.current, &previous_current)
            .map_err(|error| LauncherError::io(&paths.current, error))?;
    }
    if let Err(error) = fs::rename(&staged_current, &paths.current) {
        if previous_current.exists() {
            let _ = fs::rename(&previous_current, &paths.current);
        }
        return Err(LauncherError::io(&paths.current, error));
    }

    if paths.current.join("codex-package.json").is_file() {
        // Keep bin/ and its sibling resources together, as the official package requires.
        if paths.update_profile {
            ensure_windows_user_path(&paths.current.join("bin"))?;
        }
        let _ = fs::remove_dir_all(&previous_current);
        return Ok(());
    }

    let parent = paths
        .visible_bin
        .parent()
        .ok_or_else(|| LauncherError::io(&paths.visible_bin, "missing parent"))?;
    fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
    let resources = parent.join("codex-resources");
    fs::create_dir_all(&resources).map_err(|error| LauncherError::io(&resources, error))?;
    replace_file(&paths.current.join("codex.exe"), &paths.visible_bin)?;
    cli_archive::copy_tree(&paths.current.join("codex-resources"), &resources)?;
    let _ = fs::remove_dir_all(&previous_current);
    if paths.update_profile {
        ensure_windows_user_path(parent)?;
    }
    Ok(())
}

#[cfg(windows)]
fn replace_file(source: &Path, target: &Path) -> Result<()> {
    let staged = target.with_extension("installing");
    let _ = fs::remove_file(&staged);
    fs::copy(source, &staged).map_err(|error| LauncherError::io(source, error))?;
    let _ = fs::remove_file(target);
    fs::rename(&staged, target).map_err(|error| LauncherError::io(target, error))
}

#[cfg(windows)]
fn ensure_windows_user_path(bin_dir: &Path) -> Result<()> {
    let script = r#"
$dir = '__BIN__'
$current = [Environment]::GetEnvironmentVariable('Path', 'User')
$parts = @($current -split ';' | Where-Object { $_ })
if ($parts -notcontains $dir) {
  [Environment]::SetEnvironmentVariable('Path', (($dir) + $parts -join ';'), 'User')
}
"#
    .replace("__BIN__", &ps_quote(bin_dir));
    let status = background_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .map_err(|error| LauncherError::Other(format!("update user PATH: {error}")))?;
    if !status.success() {
        return Err(LauncherError::Other(
            "failed to add Codex CLI to the user PATH".to_string(),
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn ensure_user_bin_path(bin_dir: &Path) -> Result<()> {
    let home = dirs::home_dir()
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?;
    let profile = home.join(if cfg!(target_os = "macos") {
        ".zprofile"
    } else {
        ".profile"
    });
    let block = format!(
        "{CODEX_PATH_BLOCK_BEGIN}\nexport PATH=\"{}:$PATH\"\n{CODEX_PATH_BLOCK_END}\n",
        bin_dir.display()
    );
    let existing = fs::read_to_string(&profile).unwrap_or_default();
    if existing.contains(CODEX_PATH_BLOCK_BEGIN) {
        return Ok(());
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&profile)
        .map_err(|error| LauncherError::io(&profile, error))?;
    if !existing.is_empty() && !existing.ends_with('\n') {
        writeln!(file).map_err(|error| LauncherError::io(&profile, error))?;
    }
    file.write_all(block.as_bytes())
        .map_err(|error| LauncherError::io(&profile, error))
}

async fn verify_codex_binary(path: &Path, version: &str) -> Result<()> {
    let mut command = background_command(path);
    command.arg("--version");
    let output = super::install_process::output(command, std::time::Duration::from_secs(15))
        .await
        .map_err(|error| match error {
            LauncherError::Installation("INSTALL_TIMEOUT") => {
                LauncherError::Installation("INSTALL_CLI_VERIFY_TIMEOUT")
            }
            _ => LauncherError::Installation("INSTALL_CLI_VERIFY_FAILED"),
        })?;
    if !output.status.success() || !codex_version_matches(&output.stdout, version) {
        return Err(LauncherError::Installation("INSTALL_CLI_VERIFY_FAILED"));
    }
    Ok(())
}

fn codex_version_matches(stdout: &[u8], expected: &str) -> bool {
    std::str::from_utf8(stdout)
        .ok()
        .is_some_and(|value| value.trim() == format!("codex-cli {expected}"))
}

#[cfg(target_os = "macos")]
fn is_allowed_macos_app_target(target: &Path, tool_id: &str) -> Result<bool> {
    if fs::symlink_metadata(target)
        .map_err(|error| LauncherError::io(target, error))?
        .file_type()
        .is_symlink()
    {
        return Ok(false);
    }
    let home = dirs::home_dir()
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?;
    let allowed = match tool_id {
        "codex" | "codex_desktop" => vec![
            PathBuf::from("/Applications/ChatGPT.app"),
            PathBuf::from("/Applications/Codex.app"),
            home.join("Applications/ChatGPT.app"),
            home.join("Applications/Codex.app"),
        ],
        "workbuddy_cn" => vec![
            PathBuf::from("/Applications/WorkBuddy.app"),
            home.join("Applications/WorkBuddy.app"),
        ],
        _ => Vec::new(),
    };
    Ok(allowed.iter().any(|candidate| candidate == target))
}

#[cfg(target_os = "macos")]
fn find_verified_macos_uninstall_target(
    tool_id: &str,
    bundle_id: &str,
    team_id: &str,
) -> Result<PathBuf> {
    let home = dirs::home_dir()
        .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?;
    let candidates = match tool_id {
        "codex" | "codex_desktop" => vec![
            PathBuf::from("/Applications/ChatGPT.app"),
            PathBuf::from("/Applications/Codex.app"),
            home.join("Applications/ChatGPT.app"),
            home.join("Applications/Codex.app"),
        ],
        "workbuddy_cn" => vec![
            PathBuf::from("/Applications/WorkBuddy.app"),
            home.join("Applications/WorkBuddy.app"),
        ],
        _ => Vec::new(),
    };
    candidates
        .into_iter()
        .find(|candidate| {
            candidate.is_dir()
                && is_allowed_macos_app_target(candidate, tool_id).unwrap_or(false)
                && verify_macos_app_identity_only(candidate, bundle_id, team_id).is_ok()
        })
        .ok_or_else(|| {
            LauncherError::Unsupported(format!(
                "{tool_id} installation could not be safely identified"
            ))
        })
}

#[cfg(target_os = "macos")]
fn execute_macos_desktop_uninstall<F>(
    tool_id: &str,
    action: MacDesktopUninstallAction,
    progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    let expected_tool = if action.bundle_id == CODEX_BUNDLE_ID {
        "codex_desktop"
    } else if action.bundle_id == WORKBUDDY_BUNDLE_ID {
        "workbuddy_cn"
    } else {
        return Err(LauncherError::Unsupported(
            "desktop application identity is not allowlisted".to_string(),
        ));
    };
    if !((expected_tool == "codex_desktop" && matches!(tool_id, "codex" | "codex_desktop"))
        || (expected_tool != "codex_desktop" && tool_id == expected_tool))
        || !action.target.is_dir()
        || !is_allowed_macos_app_target(&action.target, tool_id)?
    {
        return Err(LauncherError::Other(
            "desktop application path changed after confirmation".to_string(),
        ));
    }
    verify_macos_app_identity_only(&action.target, &action.bundle_id, &action.team_id)?;
    emit(
        progress,
        tool_id,
        "verify",
        "signedApplicationIdentityVerified",
        1,
        4,
    );
    quit_macos_app(&action.bundle_id)?;
    emit(
        progress,
        tool_id,
        "uninstall",
        "desktopApplicationClosed",
        2,
        4,
    );
    verify_macos_app_identity_only(&action.target, &action.bundle_id, &action.team_id)?;
    let parent = action
        .target
        .parent()
        .ok_or_else(|| LauncherError::io(&action.target, "missing application parent"))?;
    let isolated = parent.join(format!(
        ".{}.launcher-uninstalling",
        action
            .target
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| LauncherError::io(&action.target, "invalid application name"))?
    ));
    if isolated.exists() {
        return Err(LauncherError::Other(
            "a previous uninstall cleanup is still pending".to_string(),
        ));
    }
    fs::rename(&action.target, &isolated)
        .map_err(|error| LauncherError::io(&action.target, error))?;
    if let Err(error) =
        verify_macos_app_identity_only(&isolated, &action.bundle_id, &action.team_id)
    {
        let _ = fs::rename(&isolated, &action.target);
        return Err(error);
    }
    if let Err(error) = fs::remove_dir_all(&isolated) {
        let _ = fs::rename(&isolated, &action.target);
        return Err(LauncherError::io(&isolated, error));
    }
    emit(
        progress,
        tool_id,
        "uninstall",
        "applicationBundleRemoved",
        3,
        4,
    );
    emit(
        progress,
        tool_id,
        "done",
        "uninstalledConfigurationPreserved",
        4,
        4,
    );
    Ok(())
}

#[cfg(target_os = "windows")]
fn windows_codex_package_full_name() -> Result<String> {
    let script = "$p = Get-AppxPackage -Name 'OpenAI.Codex' | Where-Object { $_.PackageFamilyName -eq 'OpenAI.Codex_2p2nqsd0c76g0' } | Select-Object -First 1; if ($null -eq $p) { exit 2 }; $p.PackageFullName";
    let output = background_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|error| LauncherError::Other(format!("inspect Codex package: {error}")))?;
    if !output.status.success() {
        return Err(LauncherError::Unsupported(
            "Codex Desktop is not an identifiable Microsoft Appx package".to_string(),
        ));
    }
    let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !name.starts_with("OpenAI.Codex_") || !name.ends_with("__2p2nqsd0c76g0") {
        return Err(LauncherError::Unsupported(
            "Codex Desktop package identity is not allowlisted".to_string(),
        ));
    }
    Ok(name)
}

#[cfg(target_os = "windows")]
fn execute_windows_codex_uninstall<F>(
    tool_id: &str,
    action: WindowsCodexUninstallAction,
    progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    let current = windows_codex_package_full_name()?;
    if current != action.package_full_name {
        return Err(LauncherError::Other(
            "Codex package changed after confirmation".to_string(),
        ));
    }
    emit(
        progress,
        tool_id,
        "verify",
        "openAiPackageFamilyVerified",
        1,
        3,
    );
    let script = format!(
        "$p = Get-AppxPackage -Name 'OpenAI.Codex' | Where-Object {{ $_.PackageFullName -eq '{}' -and $_.PackageFamilyName -eq 'OpenAI.Codex_2p2nqsd0c76g0' }} | Select-Object -First 1; if ($null -eq $p) {{ exit 2 }}; Remove-AppxPackage -Package $p.PackageFullName -ErrorAction Stop",
        action.package_full_name.replace('\'', "''")
    );
    let status = background_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .map_err(|error| LauncherError::Other(format!("uninstall Codex package: {error}")))?;
    if !status.success() {
        return Err(LauncherError::Other(
            "Microsoft Appx uninstall failed".to_string(),
        ));
    }
    emit(
        progress,
        tool_id,
        "uninstall",
        "currentUserPackageRemoved",
        2,
        3,
    );
    emit(
        progress,
        tool_id,
        "done",
        "uninstalledConfigurationPreserved",
        3,
        3,
    );
    Ok(())
}

fn desktop_selection(manifest: &DesktopManifest, checksums: &str) -> Result<DesktopSelection> {
    let arch = normalized_arch()?;
    match std::env::consts::OS {
        "macos" => {
            let key = if arch == "arm64" { "arm64" } else { "x64" };
            select_macos_desktop(manifest, checksums, key, arch)
        }
        "windows" => {
            let key = if arch == "arm64" { "arm64" } else { "x64" };
            select_windows_desktop(manifest, checksums, key, arch)
        }
        other => Err(LauncherError::Unsupported(format!(
            "Codex Desktop installation is not supported on {other}"
        ))),
    }
}

#[cfg(target_os = "macos")]
fn install_workbuddy_dmg<F>(
    package: &Path,
    version: &str,
    tool_id: &str,
    progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    quit_macos_app(WORKBUDDY_BUNDLE_ID)?;
    let mount = tempfile::tempdir().map_err(|error| LauncherError::io("mount", error))?;
    let status = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
        .arg(mount.path())
        .arg(package)
        .status()
        .map_err(|error| LauncherError::Other(format!("mount WorkBuddy DMG: {error}")))?;
    if !status.success() {
        return Err(LauncherError::Other(
            "mount WorkBuddy DMG failed".to_string(),
        ));
    }
    let result = (|| {
        let source = find_named_app_bundle(mount.path(), "WorkBuddy.app")?;
        let marketing_version = version.split('.').take(3).collect::<Vec<_>>().join(".");
        verify_macos_app_identity(
            &source,
            WORKBUDDY_BUNDLE_ID,
            WORKBUDDY_TEAM_ID,
            &marketing_version,
        )?;
        emit(
            progress,
            tool_id,
            "verify",
            "tencentSignatureVerified",
            3,
            5,
        );
        let target = workbuddy_target_path()?;
        let parent = target
            .parent()
            .ok_or_else(|| LauncherError::io(&target, "missing parent"))?;
        fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
        let stage = parent.join(".WorkBuddy.installing.app");
        let backup = parent.join(".WorkBuddy.previous.app");
        let _ = fs::remove_dir_all(&stage);
        let _ = fs::remove_dir_all(&backup);
        let copy = Command::new("/usr/bin/ditto")
            .arg(&source)
            .arg(&stage)
            .status()
            .map_err(|error| LauncherError::Other(format!("copy WorkBuddy app: {error}")))?;
        if !copy.success() {
            return Err(LauncherError::Other(
                "copy WorkBuddy app failed".to_string(),
            ));
        }
        verify_macos_app_identity(
            &stage,
            WORKBUDDY_BUNDLE_ID,
            WORKBUDDY_TEAM_ID,
            &marketing_version,
        )?;
        if target.exists() {
            fs::rename(&target, &backup).map_err(|error| LauncherError::io(&target, error))?;
        }
        if let Err(error) = fs::rename(&stage, &target) {
            if backup.exists() {
                let _ = fs::rename(&backup, &target);
            }
            return Err(LauncherError::io(&target, error));
        }
        let _ = fs::remove_dir_all(&backup);
        emit(progress, tool_id, "done", "installed", 5, 5);
        Ok(())
    })();
    let _ = Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(mount.path())
        .arg("-quiet")
        .status();
    result
}

#[cfg(not(target_os = "macos"))]
fn install_workbuddy_dmg<F>(
    _package: &Path,
    _version: &str,
    _tool_id: &str,
    _progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    Err(LauncherError::Unsupported(
        "WorkBuddy installation currently supports macOS".to_string(),
    ))
}

#[cfg(target_os = "macos")]
fn quit_macos_app(bundle_id: &str) -> Result<()> {
    let markers: &[&str] = match bundle_id {
        WORKBUDDY_BUNDLE_ID => &["/WorkBuddy.app/"],
        CODEX_BUNDLE_ID => &["/ChatGPT.app/", "/Codex.app/"],
        _ => {
            return Err(LauncherError::Unsupported(
                "desktop application identity is not allowlisted".to_string(),
            ));
        }
    };
    let running = || {
        Command::new("ps")
            .args(["-A", "-o", "comm="])
            .output()
            .ok()
            .is_some_and(|output| {
                let processes = String::from_utf8_lossy(&output.stdout);
                markers.iter().any(|marker| processes.contains(marker))
            })
    };
    if !running() {
        return Ok(());
    }
    let status = Command::new("osascript")
        .args([
            "-e",
            &format!("tell application id \"{bundle_id}\" to quit"),
        ])
        .status()
        .map_err(|error| LauncherError::Other(format!("close desktop application: {error}")))?;
    if !status.success() {
        return Err(LauncherError::Other(
            "desktop application must be closed before continuing".to_string(),
        ));
    }
    for _ in 0..40 {
        if !running() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err(LauncherError::Other(
        "desktop application did not exit; close it manually and retry".to_string(),
    ))
}

fn select_macos_desktop(
    manifest: &DesktopManifest,
    checksums: &str,
    key: &str,
    arch: String,
) -> Result<DesktopSelection> {
    let source = manifest
        .sources
        .macos
        .get(key)
        .ok_or_else(|| LauncherError::Api("mirror has no macOS artifact".to_string()))?;
    if source.bundle_identifier != CODEX_BUNDLE_ID || source.team_identifier != OPENAI_TEAM_ID {
        return Err(LauncherError::Api(
            "mirror manifest contains an unexpected macOS identity".to_string(),
        ));
    }
    let file_name = format!("Codex-mac-{key}.dmg");
    let checksum = checksum_for(checksums, &file_name)?;
    if !checksum.eq_ignore_ascii_case(&source.sha256) {
        return Err(LauncherError::Api(
            "mirror checksum and manifest do not match".to_string(),
        ));
    }
    validate_download_url(&source.url, OPENAI_DOWNLOAD_HOST)?;
    Ok(DesktopSelection {
        version: source.bundle_short_version.clone(),
        file_name,
        primary_url: format!("https://{AGENTSMIRROR_HOST}/latest/mac-{key}"),
        fallback_url: source.url.clone(),
        sha256: checksum,
        size: source.content_length,
        platform: "macos".to_string(),
        arch,
    })
}

fn select_windows_desktop(
    manifest: &DesktopManifest,
    checksums: &str,
    key: &str,
    arch: String,
) -> Result<DesktopSelection> {
    let source = manifest
        .sources
        .windows
        .architectures
        .get(key)
        .ok_or_else(|| LauncherError::Api("mirror has no Windows artifact".to_string()))?;
    let expected_moniker = format!("OpenAI.Codex_{}_{}__2p2nqsd0c76g0", source.version, key);
    if source.architecture != key
        || source.package_moniker != expected_moniker
        || source.catalog.package_full_name != source.package_moniker
        || source.catalog.package_family_name != "OpenAI.Codex_2p2nqsd0c76g0"
        || !source.catalog.hash_algorithm.eq_ignore_ascii_case("SHA256")
        || source.catalog.content_length != source.content_length
    {
        return Err(LauncherError::Api(
            "mirror manifest contains an unexpected Windows identity".to_string(),
        ));
    }
    let file_name = format!("{}.Msix", source.package_moniker);
    let checksum = checksum_for(checksums, &file_name)?;
    let catalog_hash = base64::engine::general_purpose::STANDARD
        .decode(&source.catalog.hash)
        .map(hex::encode)
        .map_err(|error| LauncherError::Api(error.to_string()))?;
    if !checksum.eq_ignore_ascii_case(&catalog_hash) {
        return Err(LauncherError::Api(
            "mirror checksum and Microsoft catalog hash do not match".to_string(),
        ));
    }
    Ok(DesktopSelection {
        version: source.version.clone(),
        file_name,
        primary_url: format!("https://{AGENTSMIRROR_HOST}/latest/win-{key}"),
        fallback_url: "msstore".to_string(),
        sha256: checksum,
        size: source.content_length,
        platform: "windows".to_string(),
        arch,
    })
}

#[cfg(target_os = "macos")]
fn install_macos_dmg<F>(package: &Path, version: &str, tool_id: &str, progress: &F) -> Result<()>
where
    F: Fn(InstallProgress),
{
    let mount = tempfile::tempdir().map_err(|error| LauncherError::io("mount", error))?;
    let status = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
        .arg(mount.path())
        .arg(package)
        .status()
        .map_err(|error| LauncherError::Other(format!("mount Codex DMG: {error}")))?;
    if !status.success() {
        return Err(LauncherError::Other("mount Codex DMG failed".to_string()));
    }
    let result = (|| {
        let source = find_app_bundle(mount.path())?;
        verify_macos_app(&source, version)?;
        emit(progress, tool_id, "verify", "signatureVerified", 3, 5);
        let target = desktop_target_path()?;
        let parent = target
            .parent()
            .ok_or_else(|| LauncherError::io(&target, "missing parent"))?;
        fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
        let stage = parent.join(".ChatGPT.installing.app");
        let backup = parent.join(".ChatGPT.previous.app");
        let _ = fs::remove_dir_all(&stage);
        let _ = fs::remove_dir_all(&backup);
        let copy = Command::new("/usr/bin/ditto")
            .arg(&source)
            .arg(&stage)
            .status()
            .map_err(|error| LauncherError::Other(format!("copy Codex app: {error}")))?;
        if !copy.success() {
            return Err(LauncherError::Other("copy Codex app failed".to_string()));
        }
        verify_macos_app(&stage, version)?;
        if target.exists() {
            fs::rename(&target, &backup).map_err(|error| LauncherError::io(&target, error))?;
        }
        if let Err(error) = fs::rename(&stage, &target) {
            if backup.exists() {
                let _ = fs::rename(&backup, &target);
            }
            return Err(LauncherError::io(&target, error));
        }
        let _ = fs::remove_dir_all(&backup);
        emit(progress, tool_id, "done", "installed", 5, 5);
        Ok(())
    })();
    let _ = Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(mount.path())
        .arg("-quiet")
        .status();
    result
}

#[cfg(not(target_os = "macos"))]
fn install_macos_dmg<F>(
    _package: &Path,
    _version: &str,
    _tool_id: &str,
    _progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    Err(LauncherError::Unsupported("macOS installer".to_string()))
}

#[cfg(any(target_os = "windows", test))]
fn windows_msix_script(package: &Path, version: &str, arch: &str) -> String {
    r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$path = '__PATH__'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::OpenRead($path)
try {
  $entry = $archive.GetEntry('AppxManifest.xml')
  if ($null -eq $entry) { exit 12 }
  $reader = [System.IO.StreamReader]::new($entry.Open())
  try { [xml]$manifest = $reader.ReadToEnd() } finally { $reader.Dispose() }
  $identity = $manifest.Package.Identity
  if ($identity.Name -ne 'OpenAI.Codex') { exit 13 }
  if ($identity.Publisher -ne 'CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B') { exit 14 }
  if ($identity.Version -ne '__VERSION__') { exit 15 }
  if ($identity.ProcessorArchitecture -ne '__ARCH__') { exit 16 }
  $services = $manifest.SelectNodes("//*[local-name()='Extension' and @Category='windows.service']")
  if ($services.Count -gt 0) {
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { exit 26 }
  }
} finally {
  $archive.Dispose()
}
try {
  Add-AppxPackage -Path $path -ErrorAction Stop
} catch {
  [Console]::Error.WriteLine($_.Exception.Message)
  if ($_.Exception.Message -match '0x80073D28|0x800702E4') { exit 26 }
  exit 20
}
$installed = Get-AppxPackage -Name 'OpenAI.Codex' | Where-Object {
  $_.PackageFamilyName -eq 'OpenAI.Codex_2p2nqsd0c76g0'
} | Select-Object -First 1
if ($null -eq $installed) { exit 21 }
if ($installed.Publisher -ne 'CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B') { exit 22 }
if ($installed.Version.ToString() -ne '__VERSION__') { exit 23 }
if ($installed.Architecture.ToString().ToLowerInvariant() -ne '__ARCH__') { exit 24 }
if ($installed.SignatureKind.ToString() -eq 'None') { exit 25 }
"#
    .replace("__PATH__", &ps_quote(package))
    .replace("__VERSION__", version)
    .replace("__ARCH__", arch)
}

#[cfg(target_os = "windows")]
async fn install_windows_msix<F>(
    package: &Path,
    version: &str,
    arch: &str,
    tool_id: &str,
    progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    let script = windows_msix_script(package, version, arch);
    emit(
        progress,
        tool_id,
        "install",
        "installingWindowsPackage",
        3,
        5,
    );
    let mut command = background_command("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    let output =
        super::install_process::output(command, std::time::Duration::from_secs(300)).await?;
    if !output.status.success() {
        log::warn!(
            "{}",
            windows_msix_failure_message(
                output.status.code(),
                &String::from_utf8_lossy(&output.stderr),
            )
        );
        return Err(msix_error(output.status.code()));
    }
    emit(progress, tool_id, "done", "installed", 5, 5);
    Ok(())
}

#[cfg(not(target_os = "windows"))]
async fn install_windows_msix<F>(
    _package: &Path,
    _version: &str,
    _arch: &str,
    _tool_id: &str,
    _progress: &F,
) -> Result<()>
where
    F: Fn(InstallProgress),
{
    Err(LauncherError::Unsupported("Windows installer".to_string()))
}

fn msix_error(code: Option<i32>) -> LauncherError {
    LauncherError::Installation(match code {
        Some(26) => "INSTALL_ADMIN_REQUIRED",
        Some(12..=16 | 22..=25) => "INSTALL_IDENTITY_FAILED",
        _ => "INSTALL_WINDOWS_FAILED",
    })
}

async fn download_to(url: &str, target: &Path) -> Result<()> {
    download_stream(url, target, |_, _| {}).await
}

async fn download_with_progress<F: Fn(InstallProgress)>(
    url: &str,
    target: &Path,
    tool_id: &str,
    progress: &F,
) -> Result<()> {
    download_stream(url, target, |done, total| {
        emit(
            progress,
            tool_id,
            "download_bytes",
            "downloading",
            done as usize,
            total.unwrap_or(0) as usize,
        );
    })
    .await
}

async fn download_stream<F: Fn(u64, Option<u64>)>(
    url: &str,
    target: &Path,
    progress: F,
) -> Result<()> {
    let response = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        http_client()?.get(url).send(),
    )
    .await
    .map_err(|_| LauncherError::Installation("INSTALL_DOWNLOAD_FAILED"))??;
    if !response.status().is_success() {
        return Err(LauncherError::Http(format!(
            "download failed: {}",
            response.status()
        )));
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_DOWNLOAD_BYTES)
    {
        return Err(LauncherError::InvalidInput(
            "download exceeds maximum size".to_string(),
        ));
    }
    let mut response = response;
    let total = response.content_length();
    let mut last_progress = std::time::Instant::now();
    progress(0, total);
    let mut file = tokio::fs::File::create(target)
        .await
        .map_err(|error| LauncherError::io(target, error))?;
    let mut written = 0_u64;
    while let Some(chunk) =
        tokio::time::timeout(std::time::Duration::from_secs(30), response.chunk())
            .await
            .map_err(|_| LauncherError::Installation("INSTALL_DOWNLOAD_FAILED"))??
    {
        written += chunk.len() as u64;
        if written > MAX_DOWNLOAD_BYTES {
            return Err(LauncherError::InvalidInput(
                "download exceeds maximum size".to_string(),
            ));
        }
        file.write_all(&chunk)
            .await
            .map_err(|error| LauncherError::io(target, error))?;
        if last_progress.elapsed() >= std::time::Duration::from_millis(250) {
            progress(written, total);
            last_progress = std::time::Instant::now();
        }
    }
    progress(written, total);
    file.flush()
        .await
        .map_err(|error| LauncherError::io(target, error))
}

fn verify_sha256(path: &Path, expected: &str) -> Result<()> {
    if !hex::encode(file_digest::<Sha256>(path)?).eq_ignore_ascii_case(expected) {
        return Err(LauncherError::Other("SHA-256 mismatch".to_string()));
    }
    Ok(())
}
fn verify_sha512(path: &Path, integrity: &str) -> Result<()> {
    let expected = parse_sha512_integrity(integrity)?;
    if file_digest::<Sha512>(path)? != expected {
        return Err(LauncherError::Other(
            "SHA-512 integrity mismatch".to_string(),
        ));
    }
    Ok(())
}
fn file_digest<D: Digest + Default>(path: &Path) -> Result<Vec<u8>> {
    let mut file = File::open(path).map_err(|error| LauncherError::io(path, error))?;
    let mut digest = D::new();
    let mut buffer = [0_u8; 128 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| LauncherError::io(path, error))?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().to_vec())
}
fn parse_sha512_integrity(value: &str) -> Result<Vec<u8>> {
    let encoded = value.strip_prefix("sha512-").ok_or_else(|| {
        LauncherError::InvalidInput("Codex npm integrity is not SHA-512".to_string())
    })?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| LauncherError::InvalidInput(error.to_string()))?;
    if decoded.len() != 64 {
        return Err(LauncherError::InvalidInput(
            "Codex npm integrity has an invalid length".to_string(),
        ));
    }
    Ok(decoded)
}
fn checksum_for(checksums: &str, file_name: &str) -> Result<String> {
    checksums
        .lines()
        .find_map(|line| {
            let (digest, name) = line.split_once("  ")?;
            (name.trim() == file_name
                && digest.len() == 64
                && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then(|| digest.to_ascii_lowercase())
        })
        .ok_or_else(|| LauncherError::Api(format!("checksum missing for {file_name}")))
}

async fn fetch_json<T: for<'de> Deserialize<'de>>(
    client: &reqwest::Client,
    url: &str,
) -> Result<T> {
    let response = client
        .get(url)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(LauncherError::Http(format!(
            "metadata request failed: {}",
            response.status()
        )));
    }
    response.json().await.map_err(LauncherError::from)
}
async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String> {
    let response = client
        .get(url)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(LauncherError::Http(format!(
            "metadata request failed: {}",
            response.status()
        )));
    }
    response.text().await.map_err(LauncherError::from)
}
async fn fetch_content_length(client: &reqwest::Client, url: &str) -> Result<u64> {
    let response = client
        .head(url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(LauncherError::Http(format!(
            "package metadata request failed: {}",
            response.status()
        )));
    }
    if let Some(size) = response
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|size| *size > 0 && *size <= MAX_DOWNLOAD_BYTES)
    {
        return Ok(size);
    }
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(LauncherError::Http(format!(
            "package size request failed: {}",
            response.status()
        )));
    }
    response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_content_range_total)
        .filter(|size| *size > 0 && *size <= MAX_DOWNLOAD_BYTES)
        .ok_or_else(|| LauncherError::Api("package size is unavailable or too large".to_string()))
}

fn parse_content_range_total(value: &str) -> Option<u64> {
    value.rsplit_once('/')?.1.parse().ok()
}
fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(600))
        .user_agent(concat!("String-AI-Launcher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(LauncherError::from)
}
fn validate_base_url(value: &str, host: &str) -> Result<()> {
    let url = url::Url::parse(value)?;
    if url.scheme() != "https" || url.host_str() != Some(host) || !matches!(url.path(), "" | "/") {
        return Err(LauncherError::InvalidInput(format!(
            "installation source is not allowed: {value}"
        )));
    }
    Ok(())
}
fn validate_download_url(value: &str, host: &str) -> Result<()> {
    let url = url::Url::parse(value)?;
    if url.scheme() != "https" || url.host_str() != Some(host) {
        return Err(LauncherError::InvalidInput(format!(
            "download source is not allowed: {value}"
        )));
    }
    Ok(())
}
fn validate_workbuddy_manifest_url(value: &str) -> Result<()> {
    let url = url::Url::parse(value)?;
    if url.scheme() != "https"
        || url.host_str() != Some(WORKBUDDY_MANIFEST_HOST)
        || url.path() != "/v2/update"
        || url.query().is_some()
    {
        return Err(LauncherError::InvalidInput(
            "WorkBuddy updater source is not allowed".to_string(),
        ));
    }
    Ok(())
}

fn validate_workbuddy_download_url(value: &str, arch: &str, extension: &str) -> Result<()> {
    let url = url::Url::parse(value)?;
    let prefix = format!("/workbuddy/saas/darwin-{arch}/");
    if url.scheme() != "https"
        || url.host_str() != Some(WORKBUDDY_DOWNLOAD_HOST)
        || !url.path().starts_with(&prefix)
        || !url.path().ends_with(&format!(".{extension}"))
        || url.query().is_some()
    {
        return Err(LauncherError::InvalidInput(
            "WorkBuddy package source is not allowed".to_string(),
        ));
    }
    Ok(())
}
fn npm_platform_tag() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("darwin-arm64"),
        ("macos", "x86_64") => Ok("darwin-x64"),
        ("windows", "aarch64") => Ok("win32-arm64"),
        ("windows", "x86_64") => Ok("win32-x64"),
        pair => Err(LauncherError::Unsupported(format!(
            "Codex CLI platform {pair:?}"
        ))),
    }
}
fn vendor_target() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin"),
        ("windows", "aarch64") => Ok("aarch64-pc-windows-msvc"),
        ("windows", "x86_64") => Ok("x86_64-pc-windows-msvc"),
        pair => Err(LauncherError::Unsupported(format!(
            "Codex CLI platform {pair:?}"
        ))),
    }
}
fn normalized_arch() -> Result<String> {
    match std::env::consts::ARCH {
        "aarch64" => Ok("arm64".to_string()),
        "x86_64" => Ok("x64".to_string()),
        other => Err(LauncherError::Unsupported(format!("architecture {other}"))),
    }
}
fn desktop_target_path() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir()
            .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?;
        let candidates = [
            PathBuf::from("/Applications/ChatGPT.app"),
            PathBuf::from("/Applications/Codex.app"),
            home.join("Applications/ChatGPT.app"),
            home.join("Applications/Codex.app"),
        ];
        Ok(candidates
            .into_iter()
            .find(|path| path.exists())
            .unwrap_or_else(|| home.join("Applications/ChatGPT.app")))
    }
    #[cfg(target_os = "windows")]
    {
        Ok(PathBuf::from("package:OpenAI.Codex_2p2nqsd0c76g0"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    Err(LauncherError::Unsupported(
        "Codex Desktop installation".to_string(),
    ))
}

fn workbuddy_target_path() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let system = PathBuf::from("/Applications/WorkBuddy.app");
        if system.exists() {
            return Ok(system);
        }
        Ok(dirs::home_dir()
            .ok_or_else(|| LauncherError::Other("home directory is unavailable".to_string()))?
            .join("Applications/WorkBuddy.app"))
    }
    #[cfg(not(target_os = "macos"))]
    Err(LauncherError::Unsupported(
        "WorkBuddy installation currently supports macOS".to_string(),
    ))
}

#[cfg(target_os = "macos")]
fn find_app_bundle(root: &Path) -> Result<PathBuf> {
    for entry in fs::read_dir(root).map_err(|error| LauncherError::io(root, error))? {
        let path = entry
            .map_err(|error| LauncherError::io(root, error))?
            .path();
        if path.extension().is_some_and(|ext| ext == "app") {
            return Ok(path);
        }
    }
    Err(LauncherError::InvalidInput(
        "Codex DMG contains no application".to_string(),
    ))
}
#[cfg(target_os = "macos")]
fn verify_macos_app(app: &Path, version: &str) -> Result<()> {
    verify_macos_app_identity(app, CODEX_BUNDLE_ID, OPENAI_TEAM_ID, version)
}

#[cfg(target_os = "macos")]
fn verify_macos_app_identity(
    app: &Path,
    bundle_id: &str,
    team_id: &str,
    version: &str,
) -> Result<()> {
    verify_macos_app_identity_only(app, bundle_id, team_id)?;
    if macos_app_version(app)? != version {
        return Err(LauncherError::Other(
            "desktop application version does not match the plan".to_string(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn verify_macos_app_identity_only(app: &Path, bundle_id: &str, team_id: &str) -> Result<()> {
    let verify = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .status()
        .map_err(|error| LauncherError::Other(format!("verify app signature: {error}")))?;
    if !verify.success() {
        return Err(LauncherError::Other(
            "desktop application signature is invalid".to_string(),
        ));
    }
    let details = Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=4"])
        .arg(app)
        .output()
        .map_err(|error| LauncherError::Other(format!("inspect app signature: {error}")))?;
    let stderr = String::from_utf8_lossy(&details.stderr);
    if !stderr.contains(&format!("Identifier={bundle_id}"))
        || !stderr.contains(&format!("TeamIdentifier={team_id}"))
    {
        return Err(LauncherError::Other(
            "desktop application identity is invalid".to_string(),
        ));
    }
    Ok(())
}

fn background_command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(not(target_os = "windows"))]
    return Command::new(program);

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        let mut command = Command::new(program);
        command.creation_flags(0x08000000);
        return command;
    }
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn windows_msix_failure_message(code: Option<i32>, stderr: &str) -> String {
    let message = match code {
        Some(12) => "Codex MSIX is missing AppxManifest.xml",
        Some(13) => "Codex MSIX package name is not OpenAI.Codex",
        Some(14) => "Codex MSIX publisher is not OpenAI",
        Some(15) => "Codex MSIX version does not match the trusted manifest",
        Some(16) => "Codex MSIX architecture does not match this computer",
        Some(20) => "Windows rejected the Codex MSIX signature or installation",
        Some(21) => "Codex MSIX installation completed but the package was not registered",
        Some(22) => "Installed Codex publisher is not OpenAI",
        Some(23) => "Installed Codex version does not match the trusted manifest",
        Some(24) => "Installed Codex architecture does not match this computer",
        Some(25) => "Installed Codex package has no Windows signature",
        Some(26) => "Codex MSIX requires administrator privileges (0x80073D28)",
        _ => "Codex MSIX verification or installation failed",
    };
    let detail = stderr.trim();
    if detail.is_empty() {
        format!("{message} (exit code {})", code.unwrap_or(-1))
    } else {
        format!("{message}: {detail}")
    }
}

#[cfg(target_os = "macos")]
fn macos_app_version(app: &Path) -> Result<String> {
    let plist = app.join("Contents/Info.plist");
    let output = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleShortVersionString"])
        .arg(&plist)
        .output()
        .map_err(|error| LauncherError::io(&plist, error))?;
    if !output.status.success() {
        return Err(LauncherError::Other(
            "desktop application version is unavailable".to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(target_os = "macos")]
fn find_named_app_bundle(root: &Path, name: &str) -> Result<PathBuf> {
    let direct = root.join(name);
    if direct.is_dir() {
        return Ok(direct);
    }
    for entry in fs::read_dir(root).map_err(|error| LauncherError::io(root, error))? {
        let path = entry
            .map_err(|error| LauncherError::io(root, error))?
            .path();
        if path.is_dir() {
            if path.file_name().and_then(|value| value.to_str()) == Some(name) {
                return Ok(path);
            }
            if let Ok(found) = find_named_app_bundle(&path, name) {
                return Ok(found);
            }
        }
    }
    Err(LauncherError::InvalidInput(format!(
        "package contains no {name}"
    )))
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|error| LauncherError::io(path, error))
}
#[cfg(windows)]
fn set_executable(_path: &Path) -> Result<()> {
    Ok(())
}
#[cfg(any(windows, test))]
fn ps_quote(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}
fn exe_suffix() -> &'static str {
    if cfg!(windows) { ".exe" } else { "" }
}
fn random_plan_id() -> String {
    format!("tap_{}", crate::auth::random_url_token(18))
}
fn emit<F>(progress: &F, tool_id: &str, kind: &str, message: &str, done: usize, total: usize)
where
    F: Fn(InstallProgress),
{
    progress(InstallProgress {
        tool_id: tool_id.to_string(),
        kind: kind.to_string(),
        message: message.to_string(),
        done,
        total,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "read-only public release metadata; does not download or install packages"]
    async fn inspect_live_desktop_install_plan() {
        let started = std::time::Instant::now();
        let action = default_action("codex_desktop").unwrap();
        let planned = plan("codex_desktop", &action).await.unwrap();
        assert_eq!(planned.public.action, "install");
        assert!(planned.public.download_size > 0);
        println!(
            "source={}, version={}, bytes={}, elapsed_ms={}",
            planned.public.source,
            planned.public.version,
            planned.public.download_size,
            started.elapsed().as_millis()
        );
    }

    #[test]
    fn valid_mirror_can_plan_without_third_party_metadata() {
        let selected = mirrored_desktop_selection(
            "windows",
            "x64",
            desktop_mirror_fixture("26.1103.7773.0", "Msix"),
        )
        .unwrap();
        assert_eq!(selected.version, "26.1103.7773.0");
        assert_eq!(selected.fallback_url, "msstore");
        let mut artifact = desktop_mirror_fixture("26.1103.60933", "dmg");
        let mac = mirrored_desktop_selection("macos", "arm64", artifact.clone()).unwrap();
        assert_eq!(mac.fallback_url, artifact.official);
        assert_eq!(mac.sha256, artifact.sha256);
        artifact.official = "https://example.invalid/installer.dmg".into();
        assert!(mirrored_desktop_selection("macos", "arm64", artifact).is_err());
    }

    #[tokio::test]
    async fn failed_download_does_not_retry_and_temp_files_are_released() {
        use tokio::io::AsyncReadExt;
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = server.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = server.accept().await.unwrap();
            let mut request = [0; 1024];
            socket.read(&mut request).await.unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nshort",
                )
                .await
                .unwrap();
        });
        let path;
        {
            let temp = tempfile::tempdir().unwrap();
            path = temp.path().to_path_buf();
            assert!(
                download_stream(
                    &format!("http://{address}/package"),
                    &path.join("package"),
                    |_, _| {}
                )
                .await
                .is_err()
            );
        }
        handle.await.unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn desktop_mirror_uses_the_windows_package_version() {
        let mut selection = desktop_selection_fixture("windows");
        let artifact = desktop_mirror_fixture("26.1016.8622.0", "Msix");

        apply_desktop_mirror(&mut selection, artifact).unwrap();

        assert_eq!(selection.version, "26.1016.8622.0");
        assert_eq!(
            selection.file_name,
            "OpenAI.Codex_26.1016.8622.0_x64__2p2nqsd0c76g0.Msix"
        );
        assert_eq!(selection.sha256, "bb".repeat(32));
        assert_eq!(selection.size, 968540851);
        assert_eq!(selection.fallback_url, "msstore");
    }

    #[test]
    fn desktop_mirror_uses_the_macos_package_version() {
        let mut selection = desktop_selection_fixture("macos");
        let artifact = desktop_mirror_fixture("26.1016.62342", "dmg");

        apply_desktop_mirror(&mut selection, artifact).unwrap();

        assert_eq!(selection.version, "26.1016.62342");
        assert_eq!(selection.sha256, "bb".repeat(32));
        assert_eq!(
            selection.fallback_url,
            "https://persistent.oaistatic.com/codex-app-prod/latest.dmg"
        );
    }

    #[test]
    fn desktop_mirror_rejects_invalid_metadata_without_mutating_selection() {
        for (field, value) in [
            ("version", ""),
            ("version", "1.2.3.4';exit"),
            ("version", "1.2.3"),
            ("version", "1.2.65536.0"),
            ("file", "https://example.com/package.Msix"),
            ("sha256", "invalid"),
            ("size", "0"),
            ("size", "1200000001"),
        ] {
            let mut selection = desktop_selection_fixture("windows");
            let original = format!("{selection:?}");
            let mut artifact = desktop_mirror_fixture("26.1016.8622.0", "Msix");
            match field {
                "version" => artifact.version = value.to_string(),
                "file" => artifact.file = value.to_string(),
                "sha256" => artifact.sha256 = value.to_string(),
                "size" => artifact.size = value.parse().unwrap(),
                _ => unreachable!(),
            }
            assert!(
                apply_desktop_mirror(&mut selection, artifact).is_err(),
                "{field}: {value}"
            );
            assert_eq!(format!("{selection:?}"), original);
        }
    }

    #[tokio::test]
    async fn desktop_fallback_verifies_its_own_hash_and_switches_version_only_on_success() {
        use tokio::io::AsyncReadExt;
        for (status_ok, valid_hash) in [(true, true), (true, false), (false, true)] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = [0; 4096];
                stream.read(&mut request).await.unwrap();
                let response = if status_ok {
                    &b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nupstream"[..]
                } else {
                    &b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"[..]
                };
                stream.write_all(response).await.unwrap();
            });
            let temp = tempfile::tempdir().unwrap();
            let mut action = CodexDesktopAction {
                platform: "macos".to_string(),
                arch: "x64".to_string(),
                version: "26.1016.62342".to_string(),
                file_name: "Codex.dmg".to_string(),
                primary_url: "https://updates.string.ink/mirrors/Codex.dmg".to_string(),
                fallback_url: format!("http://{address}/Codex.dmg"),
                sha256: "bb".repeat(32),
                fallback_version: "26.1021.31345".to_string(),
                fallback_sha256: if valid_hash {
                    hex::encode(Sha256::digest(b"upstream"))
                } else {
                    "aa".repeat(32)
                },
            };
            let result = download_desktop_fallback(&mut action, &temp.path().join("package")).await;
            server.await.unwrap();
            assert_eq!(result.is_ok(), status_ok && valid_hash);
            if status_ok && valid_hash {
                assert_eq!(action.version, action.fallback_version);
                assert_eq!(action.sha256, action.fallback_sha256);
            } else {
                assert_eq!(action.version, "26.1016.62342");
                assert_eq!(action.sha256, "bb".repeat(32));
            }
        }
    }

    fn desktop_selection_fixture(platform: &str) -> DesktopSelection {
        let windows = platform == "windows";
        DesktopSelection {
            version: if windows {
                "26.1021.3705.0"
            } else {
                "26.1021.31345"
            }
            .to_string(),
            file_name: if windows {
                "OpenAI.Codex_26.1021.3705.0_x64__2p2nqsd0c76g0.Msix"
            } else {
                "Codex-mac-x64.dmg"
            }
            .to_string(),
            primary_url: format!(
                "https://codexapp.agentsmirror.com/latest/{}-x64",
                if windows { "win" } else { "mac" }
            ),
            fallback_url: if windows {
                "msstore"
            } else {
                "https://persistent.oaistatic.com/codex-app-prod/latest.dmg"
            }
            .to_string(),
            sha256: "aa".repeat(32),
            size: 979994720,
            platform: platform.to_string(),
            arch: "x64".to_string(),
        }
    }

    fn desktop_mirror_fixture(version: &str, extension: &str) -> MirrorArtifact {
        MirrorArtifact {
            version: version.to_string(),
            file: format!("https://updates.string.ink/mirrors/package.{extension}"),
            sha256: "bb".repeat(32),
            size: 968540851,
            official: "https://persistent.oaistatic.com/codex-app-prod/package.dmg".into(),
        }
    }

    #[test]
    fn checksum_parser_requires_exact_file() {
        let checksums = "2f40b01d423f4f18e4f3a28814ae3262ca27c13d478275b934bb037e0af85dc7  Codex-mac-arm64.dmg\n";
        assert_eq!(
            checksum_for(checksums, "Codex-mac-arm64.dmg").unwrap(),
            "2f40b01d423f4f18e4f3a28814ae3262ca27c13d478275b934bb037e0af85dc7"
        );
        assert!(checksum_for(checksums, "missing.dmg").is_err());
    }

    #[test]
    fn integrity_parser_rejects_wrong_algorithm() {
        assert!(parse_sha512_integrity("sha256-AAAA").is_err());
        let value = format!(
            "sha512-{}",
            base64::engine::general_purpose::STANDARD.encode([7_u8; 64])
        );
        assert_eq!(parse_sha512_integrity(&value).unwrap(), vec![7_u8; 64]);
    }

    #[test]
    fn built_in_install_actions_are_allowlisted_without_a_catalog() {
        let desktop_supported = cfg!(any(target_os = "macos", target_os = "windows"));
        assert_eq!(supports("codex"), desktop_supported);
        assert_eq!(supports("codex_desktop"), desktop_supported);
        assert!(!supports("claude_code"));
        assert_eq!(supports("workbuddy_cn"), cfg!(target_os = "macos"));
        assert_eq!(
            default_action("codex").unwrap().primary_url,
            "https://registry.npmmirror.com"
        );
        assert_eq!(
            default_action("codex_desktop").unwrap().manifest_url,
            "https://codexapp.agentsmirror.com/latest/manifest"
        );
        assert!(default_action("claude_desktop").is_err());
        assert_eq!(
            default_action("workbuddy_cn").unwrap().manifest_url,
            "https://copilot.tencent.com/v2/update"
        );
    }

    #[test]
    fn stale_command_catalog_actions_cannot_override_built_in_installers() {
        let command = InstallAction {
            id: "legacy-command".to_string(),
            kind: "command".to_string(),
            ..Default::default()
        };
        assert!(!supports_action("codex", &command));
        assert!(supports_action("codex", &default_action("codex").unwrap()));
        assert!(!supports_action(
            "codex",
            &default_action("codex_desktop").unwrap()
        ));
    }

    #[test]
    fn windows_msix_script_accepts_the_store_publisher_and_keeps_identity_checks() {
        let script = windows_msix_script(Path::new("Codex.Msix"), "26.1016.8622.0", "x64");
        let publisher = "CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B";
        assert!(script.contains(&format!("$identity.Publisher -ne '{publisher}'")));
        assert!(script.contains(&format!("$installed.Publisher -ne '{publisher}'")));
        assert!(script.contains("$identity.Name -ne 'OpenAI.Codex'"));
        assert!(script.contains("$identity.Version -ne '26.1016.8622.0'"));
        assert!(script.contains("$identity.ProcessorArchitecture -ne 'x64'"));
        assert!(script.contains("$_.PackageFamilyName -eq 'OpenAI.Codex_2p2nqsd0c76g0'"));
        assert!(script.contains("Add-AppxPackage -Path $path -ErrorAction Stop"));
        assert!(script.contains("$installed.SignatureKind.ToString() -eq 'None'"));
        assert!(!script.contains("-AllowUnsigned"));
        assert!(script.contains("windows.service"));
        assert!(script.find("exit 26").unwrap() < script.find("Add-AppxPackage -Path").unwrap());
        assert!(matches!(
            msix_error(Some(26)),
            LauncherError::Installation("INSTALL_ADMIN_REQUIRED")
        ));
        assert!(matches!(
            msix_error(Some(14)),
            LauncherError::Installation("INSTALL_IDENTITY_FAILED")
        ));
        assert!(matches!(
            msix_error(Some(20)),
            LauncherError::Installation("INSTALL_WINDOWS_FAILED")
        ));
    }

    #[test]
    fn windows_msix_failures_identify_the_failed_stage() {
        assert!(windows_msix_failure_message(Some(14), "").contains("publisher is not OpenAI"));
        assert!(
            windows_msix_failure_message(Some(20), "deployment blocked")
                .contains("deployment blocked")
        );
        assert!(windows_msix_failure_message(Some(25), "").contains("has no Windows signature"));
    }

    #[test]
    fn workbuddy_sources_require_official_hosts_and_paths() {
        assert!(validate_workbuddy_manifest_url("https://copilot.tencent.com/v2/update").is_ok());
        assert!(validate_workbuddy_manifest_url("https://example.com/v2/update").is_err());
        assert!(
            validate_workbuddy_download_url(
                "https://download.codebuddy.cn/workbuddy/saas/darwin-arm64/WorkBuddy.zip",
                "arm64",
                "zip"
            )
            .is_ok()
        );
        assert!(
            validate_workbuddy_download_url(
                "https://download.codebuddy.cn/workbuddy/saas/darwin-x64/WorkBuddy.zip",
                "arm64",
                "zip"
            )
            .is_err()
        );
        assert!(
            validate_workbuddy_download_url(
                "https://download.codebuddy.cn/workbuddy/saas/darwin-arm64/WorkBuddy.dmg",
                "arm64",
                "dmg"
            )
            .is_ok()
        );
        assert_eq!(
            parse_content_range_total("bytes 0-0/439812737"),
            Some(439812737)
        );
        assert_eq!(parse_content_range_total("invalid"), None);
    }

    #[test]
    fn desktop_manifest_requires_openai_identities_on_both_platforms() {
        let catalog_hash = base64::engine::general_purpose::STANDARD.encode([0xaa_u8; 32]);
        let mut manifest: DesktopManifest = serde_json::from_value(serde_json::json!({
            "sources": {
                "windows": {
                    "appVersion": "1.2.3.0",
                    "architectures": {
                        "x64": {
                            "architecture": "x64",
                            "version": "1.2.3.0",
                            "contentLength": 10,
                            "packageMoniker": "OpenAI.Codex_1.2.3.0_x64__2p2nqsd0c76g0",
                            "catalog": {
                                "packageFullName": "OpenAI.Codex_1.2.3.0_x64__2p2nqsd0c76g0",
                                "packageFamilyName": "OpenAI.Codex_2p2nqsd0c76g0",
                                "hashAlgorithm": "SHA256",
                                "hash": catalog_hash.clone(),
                                "contentLength": 10
                            }
                        },
                        "arm64": {
                            "architecture": "arm64",
                            "version": "1.2.3.0",
                            "contentLength": 10,
                            "packageMoniker": "OpenAI.Codex_1.2.3.0_arm64__2p2nqsd0c76g0",
                            "catalog": {
                                "packageFullName": "OpenAI.Codex_1.2.3.0_arm64__2p2nqsd0c76g0",
                                "packageFamilyName": "OpenAI.Codex_2p2nqsd0c76g0",
                                "hashAlgorithm": "SHA256",
                                "hash": catalog_hash,
                                "contentLength": 10
                            }
                        }
                    }
                },
                "macos": {
                    "x64": {
                        "url": "https://persistent.oaistatic.com/codex-app-prod/Codex-x64.dmg",
                        "contentLength": 10,
                        "bundleShortVersion": "1.2.3",
                        "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "bundleIdentifier": "com.openai.codex",
                        "teamIdentifier": "2DC432GLL2"
                    },
                    "arm64": {
                        "url": "https://persistent.oaistatic.com/codex-app-prod/Codex-arm64.dmg",
                        "contentLength": 10,
                        "bundleShortVersion": "1.2.3",
                        "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "bundleIdentifier": "com.openai.codex",
                        "teamIdentifier": "2DC432GLL2"
                    }
                }
            }
        }))
        .unwrap();
        let checksums = [
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Codex-mac-x64.dmg",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Codex-mac-arm64.dmg",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  OpenAI.Codex_1.2.3.0_x64__2p2nqsd0c76g0.Msix",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  OpenAI.Codex_1.2.3.0_arm64__2p2nqsd0c76g0.Msix",
        ]
        .join("\n");
        assert!(select_macos_desktop(&manifest, &checksums, "x64", "x64".to_string()).is_ok());
        let windows =
            select_windows_desktop(&manifest, &checksums, "x64", "x64".to_string()).unwrap();
        assert_eq!(windows.version, "1.2.3.0");

        for source in manifest.sources.macos.values_mut() {
            source.team_identifier = "NOT_OPENAI".to_string();
        }
        assert!(select_macos_desktop(&manifest, &checksums, "x64", "x64".to_string()).is_err());

        for source in manifest.sources.windows.architectures.values_mut() {
            source.package_moniker = "Other.Codex_1.2.3.0".to_string();
        }
        assert!(select_windows_desktop(&manifest, &checksums, "x64", "x64".to_string()).is_err());
    }

    #[tokio::test]
    async fn unknown_install_action_is_rejected_before_network_access() {
        let action = InstallAction {
            id: "legacy-command".to_string(),
            kind: "command".to_string(),
            label: "legacy".to_string(),
            ..Default::default()
        };
        assert!(plan("codex", &action).await.is_err());
    }

    #[tokio::test]
    async fn cli_archive_installs_only_into_injected_temp_paths() {
        let temp = tempfile::tempdir().unwrap();
        let archive_path = temp.path().join("codex.tgz");
        let payload = temp.path().join("payload");
        let target = "aarch64-apple-darwin";
        let codex_name = if cfg!(windows) { "codex.exe" } else { "codex" };
        let rg_name = if cfg!(windows) { "rg.exe" } else { "rg" };
        let codex = payload.join(format!("package/vendor/{target}/codex/{codex_name}"));
        let rg = payload.join(format!("package/vendor/{target}/path/{rg_name}"));
        fs::create_dir_all(codex.parent().unwrap()).unwrap();
        fs::create_dir_all(rg.parent().unwrap()).unwrap();
        fs::write(&codex, b"codex-fixture").unwrap();
        fs::write(&rg, b"rg-fixture").unwrap();
        let output = File::create(&archive_path).unwrap();
        let encoder = flate2::write::GzEncoder::new(output, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        builder
            .append_dir_all("package", payload.join("package"))
            .unwrap();
        let encoder = builder.into_inner().unwrap();
        encoder.finish().unwrap();
        let paths = InstallPaths {
            releases: temp.path().join("managed/releases"),
            current: temp.path().join("managed/current"),
            visible_bin: temp.path().join("bin/codex"),
            update_profile: false,
        };
        install_cli_archive_with_verifier(&archive_path, "1.2.3", target, &paths, |_| async {
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(fs::read(&paths.visible_bin).unwrap(), b"codex-fixture");
        assert!(paths.current.exists());
    }

    #[tokio::test]
    async fn cli_archive_preserves_modern_layout_and_rejects_incomplete_packages() {
        let temp = tempfile::tempdir().unwrap();
        let target = vendor_target().unwrap();
        let payload = temp.path().join("payload/package/vendor").join(target);
        let codex = format!("bin/codex{}", exe_suffix());
        let rg = format!("codex-path/rg{}", exe_suffix());
        for name in [
            &codex,
            &rg,
            "bin/helper",
            "codex-resources/voice/runtime.dat",
        ] {
            let path = payload.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name.as_bytes()).unwrap();
        }
        let manifest = serde_json::json!({"layoutVersion":1,"target":target,"entrypoint":codex,"resourcesDir":"codex-resources","pathDir":"codex-path"});
        fs::write(payload.join("codex-package.json"), manifest.to_string()).unwrap();
        let paths = InstallPaths {
            releases: temp.path().join("managed/releases"),
            current: temp.path().join("managed/current"),
            visible_bin: temp.path().join("bin/codex"),
            update_profile: false,
        };
        let archive_path = temp.path().join("modern.tgz");
        let pack = || {
            let encoder = flate2::write::GzEncoder::new(
                File::create(&archive_path).unwrap(),
                flate2::Compression::default(),
            );
            let mut builder = tar::Builder::new(encoder);
            builder
                .append_dir_all("package", temp.path().join("payload/package"))
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        };
        pack();
        install_cli_archive_with_verifier(&archive_path, "1.2.3", target, &paths, |_| async {
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(
            fs::read(cli_archive::binary_path(&paths.current)).unwrap(),
            codex.as_bytes()
        );
        for name in [&rg, "bin/helper", "codex-resources/voice/runtime.dat"] {
            assert_eq!(fs::read(paths.current.join(name)).unwrap(), name.as_bytes());
        }
        assert!(managed_codex_receipt_is_valid(paths.current.parent().unwrap()).unwrap());
        let before = fs::read(cli_archive::binary_path(&paths.current)).unwrap();
        let receipt_path = paths.current.parent().unwrap().join("receipt.json");
        let receipt_before = fs::read(&receipt_path).unwrap();
        let release_before =
            fs::read(paths.releases.join(format!("1.2.3-{target}")).join(&codex)).unwrap();
        for code in ["INSTALL_CLI_VERIFY_FAILED", "INSTALL_CLI_VERIFY_TIMEOUT"] {
            let result = install_cli_archive_with_verifier(
                &archive_path,
                "1.2.3",
                target,
                &paths,
                |candidate| async move {
                    assert!(candidate.is_file());
                    assert!(
                        candidate
                            .parent()
                            .unwrap()
                            .parent()
                            .unwrap()
                            .join("codex-resources/voice/runtime.dat")
                            .is_file()
                    );
                    Err(LauncherError::Installation(code))
                },
            )
            .await;
            assert!(matches!(result, Err(LauncherError::Installation(actual)) if actual == code));
            assert_eq!(
                fs::read(cli_archive::binary_path(&paths.current)).unwrap(),
                before
            );
            assert_eq!(fs::read(&receipt_path).unwrap(), receipt_before);
            assert_eq!(
                fs::read(paths.releases.join(format!("1.2.3-{target}")).join(&codex)).unwrap(),
                release_before
            );
        }
        // The real verifier rejects inert fixture bytes before activating the new version.
        assert!(matches!(
            install_cli_archive(&archive_path, "2.0.0", target, &paths).await,
            Err(LauncherError::Installation("INSTALL_CLI_VERIFY_FAILED"))
        ));
        assert_eq!(
            fs::read(cli_archive::binary_path(&paths.current)).unwrap(),
            before
        );
        assert_eq!(fs::read(&receipt_path).unwrap(), receipt_before);
        assert!(!paths.releases.join(format!("2.0.0-{target}")).exists());
        fs::remove_file(payload.join(&rg)).unwrap();
        pack();
        assert!(
            install_cli_archive_with_verifier(&archive_path, "2.0.0", target, &paths, |_| async {
                Ok(())
            })
            .await
            .is_err()
        );
        assert_eq!(
            fs::read(cli_archive::binary_path(&paths.current)).unwrap(),
            before
        );
        assert!(!paths.releases.join(format!("2.0.0-{target}")).exists());
        let mut invalid = manifest.clone();
        invalid["entrypoint"] = serde_json::json!("../outside");
        fs::write(payload.join("codex-package.json"), invalid.to_string()).unwrap();
        pack();
        assert!(
            install_cli_archive_with_verifier(&archive_path, "2.0.0", target, &paths, |_| async {
                Ok(())
            })
            .await
            .is_err()
        );
    }

    #[tokio::test]
    #[ignore = "manual: verifies an explicitly supplied official archive in isolated paths"]
    async fn inspect_downloaded_codex_cli_archive() {
        let archive =
            PathBuf::from(std::env::var("STRINGAI_CODEX_ARCHIVE").expect("explicit archive"));
        let integrity = std::env::var("STRINGAI_CODEX_INTEGRITY").expect("official npm integrity");
        verify_sha512(&archive, &integrity).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let paths = InstallPaths {
            releases: temp.path().join("managed/releases"),
            current: temp.path().join("managed/current"),
            visible_bin: temp.path().join("bin/codex"),
            update_profile: false,
        };
        let version = std::env::var("STRINGAI_CODEX_VERSION").expect("official package version");
        install_cli_archive(&archive, &version, vendor_target().unwrap(), &paths)
            .await
            .unwrap();
        verify_codex_binary(&cli_archive::binary_path(&paths.current), &version)
            .await
            .unwrap();
        assert!(managed_codex_receipt_is_valid(paths.current.parent().unwrap()).unwrap());
        println!(
            "Official npm integrity, complete package installation, receipt and codex --version passed"
        );
    }

    #[test]
    fn codex_version_check_rejects_wrong_or_missing_cli_identity() {
        assert!(codex_version_matches(b"codex-cli 1.2.3\r\n", "1.2.3"));
        for output in [
            b"codex-cli 1.2.4".as_slice(),
            b"1.2.3",
            b"",
            b"codex-cli 1.2.3 extra",
            &[255],
        ] {
            assert!(!codex_version_matches(output, "1.2.3"));
        }
    }

    #[test]
    fn unsafe_archive_entry_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let archive_path = temp.path().join("unsafe.tgz");
        let output = File::create(&archive_path).unwrap();
        let encoder = flate2::write::GzEncoder::new(output, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(0);
        header.set_mode(0o777);
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_link_name("../../outside").unwrap();
        header.set_cksum();
        builder
            .append_data(&mut header, "unsafe-link", std::io::empty())
            .unwrap();
        let encoder = builder.into_inner().unwrap();
        encoder.finish().unwrap();
        assert!(extract_safe_tgz(&archive_path, &temp.path().join("out")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn cli_uninstall_removes_only_launcher_managed_files() {
        use std::os::unix::fs::symlink;
        use std::sync::Mutex;

        let temp = tempfile::tempdir().unwrap();
        let managed_root = temp.path().join(".string-ai-launcher/tools/codex");
        let managed_binary = managed_root.join("current/codex");
        let visible_bin = temp.path().join(".local/bin/codex");
        let profile = temp.path().join(".zprofile");
        let config = temp.path().join(".codex/config.toml");
        let backup = temp.path().join(".string-ai-launcher/backups/config.bak");
        fs::create_dir_all(managed_binary.parent().unwrap()).unwrap();
        fs::create_dir_all(visible_bin.parent().unwrap()).unwrap();
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::create_dir_all(backup.parent().unwrap()).unwrap();
        fs::write(&managed_binary, b"managed codex").unwrap();
        write_managed_codex_receipt(&managed_root, "fixture").unwrap();
        fs::write(&config, b"model_provider = 'stringai'\n").unwrap();
        fs::write(&backup, b"original config").unwrap();
        fs::write(
            &profile,
            format!(
                "before\n{CODEX_PATH_BLOCK_BEGIN}\nexport PATH=\"managed:$PATH\"\n{CODEX_PATH_BLOCK_END}\nafter\n"
            ),
        )
        .unwrap();
        symlink(&managed_binary, &visible_bin).unwrap();
        let progress = Mutex::new(Vec::new());
        execute_codex_cli_uninstall(
            "codex",
            CodexCliUninstallAction {
                paths: CliUninstallPaths {
                    managed_root: managed_root.clone(),
                    visible_bin: visible_bin.clone(),
                    profile: profile.clone(),
                },
                remove_visible_bin: true,
                remove_profile_block: true,
            },
            &|event| progress.lock().unwrap().push(event),
        )
        .unwrap();

        assert!(!managed_root.exists());
        assert!(!visible_bin.exists());
        assert_eq!(fs::read_to_string(profile).unwrap(), "before\nafter\n");
        assert_eq!(fs::read(config).unwrap(), b"model_provider = 'stringai'\n");
        assert_eq!(fs::read(backup).unwrap(), b"original config");
        assert_eq!(progress.lock().unwrap().last().unwrap().kind, "done");
    }

    #[cfg(unix)]
    #[test]
    fn cli_uninstall_preserves_foreign_codex_binary() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let managed_root = temp.path().join("managed/codex");
        let foreign_binary = temp.path().join("brew/bin/codex");
        let visible_bin = temp.path().join(".local/bin/codex");
        fs::create_dir_all(&managed_root).unwrap();
        fs::create_dir_all(foreign_binary.parent().unwrap()).unwrap();
        fs::create_dir_all(visible_bin.parent().unwrap()).unwrap();
        fs::write(&foreign_binary, b"foreign codex").unwrap();
        symlink(&foreign_binary, &visible_bin).unwrap();
        assert!(!visible_bin_is_managed_symlink(&visible_bin, &managed_root).unwrap());

        assert!(
            execute_codex_cli_uninstall(
                "codex",
                CodexCliUninstallAction {
                    paths: CliUninstallPaths {
                        managed_root: managed_root.clone(),
                        visible_bin: visible_bin.clone(),
                        profile: temp.path().join(".zprofile"),
                    },
                    remove_visible_bin: false,
                    remove_profile_block: false,
                },
                &|_| {},
            )
            .is_err()
        );

        assert!(managed_root.exists());
        assert_eq!(fs::read(&visible_bin).unwrap(), b"foreign codex");
        assert_eq!(fs::read(&foreign_binary).unwrap(), b"foreign codex");
    }

    #[test]
    fn incomplete_path_block_is_rejected_without_rewriting_profile() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("profile");
        let original = format!("keep\n{CODEX_PATH_BLOCK_BEGIN}\nexport PATH=x\n");
        fs::write(&profile, &original).unwrap();
        assert!(remove_managed_path_block(&profile).is_err());
        assert_eq!(fs::read_to_string(profile).unwrap(), original);
    }

    #[cfg(unix)]
    #[test]
    fn path_block_cleanup_preserves_profile_symlink() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("dotfiles/zprofile");
        let profile = temp.path().join(".zprofile");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(
            &target,
            format!("keep\n{CODEX_PATH_BLOCK_BEGIN}\nmanaged\n{CODEX_PATH_BLOCK_END}\n"),
        )
        .unwrap();
        symlink(&target, &profile).unwrap();
        remove_managed_path_block(&profile).unwrap();
        assert!(
            fs::symlink_metadata(&profile)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(target).unwrap(), "keep\n");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_managed_root_is_never_removable() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let actual = temp.path().join("actual");
        let managed = temp.path().join("managed");
        fs::create_dir_all(&actual).unwrap();
        symlink(&actual, &managed).unwrap();
        assert!(!managed_root_is_safe_dir(&managed).unwrap());
    }
}
