#[cfg(target_os = "windows")]
use std::ffi::OsStr;
#[cfg(target_os = "macos")]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use super::Adapter;
use crate::error::{LauncherError, Result};

#[derive(Debug, Clone)]
pub struct ProcessSnapshot {
    processes: String,
}

impl ProcessSnapshot {
    pub fn is_running(&self, adapter: Adapter) -> bool {
        if adapter.kind == "desktop" {
            return desktop_running_in(&self.processes, adapter);
        }
        if adapter.command.is_empty() {
            return false;
        }
        command_running_in(&self.processes, adapter.command)
    }
}

pub fn desktop_installed(adapter: Adapter) -> bool {
    match adapter.id {
        "codex_desktop" | "workbuddy_cn" | "claude_desktop" => {
            desktop_app_path(adapter).is_some() || windows_store_app_id(adapter).is_some()
        }
        _ => false,
    }
}

fn restart_available(adapter: Adapter) -> bool {
    matches!(adapter.id, "codex_desktop" | "workbuddy_cn") && desktop_installed(adapter)
}

pub fn is_running(adapter: Adapter) -> Result<bool> {
    Ok(process_snapshot()?.is_running(adapter))
}

pub fn process_snapshot() -> Result<ProcessSnapshot> {
    #[cfg(target_os = "windows")]
    {
        return windows_process_snapshot();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let output = Command::new("ps")
            .args(["-A", "-o", "comm="])
            .output()
            .map_err(|error| LauncherError::Other(error.to_string()))?;
        Ok(ProcessSnapshot {
            processes: String::from_utf8_lossy(&output.stdout).into_owned(),
        })
    }
}

pub fn launch(adapter: Adapter) -> Result<()> {
    if adapter.kind == "desktop" {
        if let Some(path) = desktop_app_path(adapter) {
            return launch_desktop_path(adapter, &path);
        }
        if let Some(app_id) = windows_store_app_id(adapter) {
            return spawn_detached("explorer.exe", &[&format!("shell:AppsFolder\\{app_id}")]);
        }
        if !adapter.command.is_empty() && which::which(adapter.command).is_ok() {
            return launch_cli(adapter.command);
        }
        return Err(LauncherError::Other(format!(
            "unable to locate {}",
            adapter.name
        )));
    }
    if adapter.id == "claude_code"
        && let Some(path) = claude_binary()
    {
        return launch_cli(&shell_quote(path.to_string_lossy().as_ref()));
    }
    if adapter.id == "codex"
        && let Some(path) = codex_binary()
    {
        return launch_cli(&shell_quote(path.to_string_lossy().as_ref()));
    }
    if adapter.command.is_empty() || which::which(adapter.command).is_err() {
        return Err(LauncherError::Other(format!(
            "{} command is not installed",
            adapter.command
        )));
    }
    launch_cli(adapter.command)
}

pub fn close(adapter: Adapter) -> Result<()> {
    if adapter.kind != "desktop" {
        return Err(LauncherError::Unsupported(format!(
            "{} is a command-line client; close it manually",
            adapter.name
        )));
    }
    if !is_running(adapter)? {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        let bundle_id = match adapter.id {
            "codex_desktop" => "com.openai.codex",
            "workbuddy_cn" => "com.workbuddy.workbuddy",
            "claude_desktop" => "com.anthropic.claudefordesktop",
            _ => return Err(LauncherError::Unsupported(adapter.id.to_string())),
        };
        let status = Command::new("osascript")
            .args([
                "-e",
                &format!("tell application id \"{bundle_id}\" to quit"),
            ])
            .status()
            .map_err(|error| LauncherError::Other(error.to_string()))?;
        if !status.success() {
            return Err(LauncherError::Other(format!(
                "failed to close {}",
                adapter.name
            )));
        }
    }
    #[cfg(target_os = "windows")]
    {
        let snapshot = process_snapshot()?;
        let pids = confirmed_desktop_pids(&snapshot.processes, adapter);
        if pids.is_empty() {
            return Ok(());
        }
        let mut closed = false;
        for pid in pids {
            let status = background_command("taskkill")
                .args(["/PID", &pid.to_string(), "/T"])
                .status()
                .map_err(|error| LauncherError::Other(error.to_string()))?;
            closed |= status.success();
        }
        if !closed {
            return Err(LauncherError::Other(format!(
                "failed to close {}",
                adapter.name
            )));
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Err(LauncherError::Unsupported(
        "desktop client control is unavailable on this platform".to_string(),
    ));

    if poll_until_stopped(std::time::Instant::now() + Duration::from_secs(8), || {
        is_running(adapter).unwrap_or(true)
    }) {
        return Ok(());
    }
    Err(LauncherError::Other(format!(
        "{} did not exit; close it manually",
        adapter.name
    )))
}

fn poll_until_stopped(deadline: std::time::Instant, mut running: impl FnMut() -> bool) -> bool {
    while std::time::Instant::now() < deadline {
        if !running() {
            return true;
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        thread::sleep(remaining.min(Duration::from_millis(400)));
    }
    false
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    #[ignore = "read-only process query on this machine"]
    fn inspect_live_windows_process_snapshot() {
        let started = std::time::Instant::now();
        let snapshot = windows_process_snapshot().unwrap();
        let executable = std::env::current_exe().unwrap();
        let rows = windows_rows(&snapshot.processes);
        assert!(
            rows.iter()
                .any(|(pid, path)| *pid == std::process::id() && paths_equal(path, &executable))
        );
        println!(
            "process snapshot: {} rows in {} ms; current process identity verified",
            rows.len(),
            started.elapsed().as_millis()
        );
    }

    #[test]
    fn exit_wait_does_not_poll_after_the_deadline() {
        let mut calls = 0;
        assert!(!poll_until_stopped(std::time::Instant::now(), || {
            calls += 1;
            true
        }));
        assert_eq!(calls, 0);
    }

    #[cfg(windows)]
    #[test]
    fn desktop_identity_uses_install_paths_not_process_names() {
        let adapter = crate::tools::adapter_by_id("codex_desktop").unwrap();
        let installed = PathBuf::from(r"C:\Users\Test\Programs\Codex\Codex.exe");
        let rows = "42\tC:\\Users\\Test\\Programs\\Codex\\Codex.exe\n9\tC:\\Tools\\codex.exe";
        assert_eq!(desktop_pids_at(rows, adapter, Some(&installed)), vec![42]);
        assert!(desktop_pids_at("\"Codex.exe\",\"42\"", adapter, Some(&installed)).is_empty());
        assert!(desktop_pids_at("9\tC:\\Tools\\ChatGPT.exe", adapter, None).is_empty());
        assert!(paths_equal(
            "c:/users/test/programs/codex/CODEX.EXE",
            &installed
        ));
    }

    #[cfg(windows)]
    #[test]
    fn codex_appx_identity_requires_exact_package_and_executable() {
        let adapter = crate::tools::adapter_by_id("codex_desktop").unwrap();
        let valid = r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1016.8622.0_x64__2p2nqsd0c76g0\app\Codex.exe";
        assert_eq!(
            desktop_pids_at(&format!("5\t{valid}"), adapter, None),
            vec![5]
        );
        for invalid in [
            valid.replace("__2p2nqsd0c76g0", "__unknown"),
            valid.replace("Codex.exe", "helper.exe"),
            valid.replace("WindowsApps", "Other"),
        ] {
            assert!(desktop_pids_at(&format!("5\t{invalid}"), adapter, None).is_empty());
        }
    }

    #[cfg(windows)]
    #[test]
    fn locked_codex_config_fails_before_any_write() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("config.toml");
        std::fs::write(&path, "approval_policy = \"on-request\"\n").unwrap();
        let before = std::fs::read(&path).unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        assert!(config_paths_writable(&[path.clone()]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        drop(held);
        config_paths_writable(&[path]).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_process_output_uses_real_tab_separators() {
        assert_eq!(
            windows_rows("42\tC:\\Tools\\codex.exe\n0\tinvalid\n7\t"),
            vec![(42, r"C:\Tools\codex.exe".into())]
        );
        assert!(windows_rows("42 literal-separator invalid").is_empty());
    }
}

pub fn config_writable(adapter: Adapter) -> Result<()> {
    config_paths_writable(&adapter.managed_files())
}

fn config_paths_writable(paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        if !path.exists() {
            continue;
        }
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        options
            .open(&path)
            .map(|_| ())
            .map_err(|error| LauncherError::io(&path, error))?;
    }
    Ok(())
}

pub fn restart(adapter: Adapter) -> Result<()> {
    if !restart_available(adapter) {
        return Err(LauncherError::Unsupported(format!(
            "unable to reliably restart {}",
            adapter.name
        )));
    }
    close(adapter)?;
    launch(adapter)
}

fn command_running_in(processes: &str, command: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        let executable = match command {
            "codex" => codex_binary(),
            "claude" => claude_binary(),
            _ => None,
        };
        let Some(managed) = executable else {
            return false;
        };
        return windows_rows(processes)
            .into_iter()
            .any(|(_, path)| paths_equal(&path, &managed));
    }

    #[cfg(not(target_os = "windows"))]
    processes.lines().any(|line| {
        std::path::Path::new(line.trim())
            .file_name()
            .is_some_and(|name| name == command)
    })
}

fn desktop_running_in(processes: &str, adapter: Adapter) -> bool {
    #[cfg(target_os = "macos")]
    {
        let markers: &[&str] = match adapter.id {
            "codex_desktop" => &["/ChatGPT.app/", "/Codex.app/"],
            "workbuddy_cn" => &["/WorkBuddy.app/"],
            "claude_desktop" => &["/Claude.app/"],
            _ => return false,
        };
        processes
            .lines()
            .any(|line| markers.iter().any(|marker| line.contains(marker)))
    }
    #[cfg(target_os = "windows")]
    {
        !confirmed_desktop_pids(processes, adapter).is_empty()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    false
}

fn desktop_app_path(adapter: Adapter) -> Option<PathBuf> {
    if !matches!(
        adapter.id,
        "codex_desktop" | "workbuddy_cn" | "claude_desktop"
    ) {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join("Applications"));
        }
        let names: &[&str] = match adapter.id {
            "codex_desktop" => &["ChatGPT.app", "Codex.app"],
            "workbuddy_cn" => &["WorkBuddy.app"],
            "claude_desktop" => &["Claude.app"],
            _ => &[],
        };
        roots
            .into_iter()
            .flat_map(|root| names.iter().map(move |name| root.join(name)))
            .find(|path| path.exists())
    }
    #[cfg(target_os = "windows")]
    {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
        let candidates = match adapter.id {
            "codex_desktop" => vec![local.join("Programs/Codex/Codex.exe")],
            "workbuddy_cn" => vec![
                local.join("Programs/WorkBuddy/WorkBuddy.exe"),
                local.join("WorkBuddy/WorkBuddy.exe"),
            ],
            "claude_desktop" => vec![
                local.join("AnthropicClaude/claude.exe"),
                local.join("Programs/Claude/Claude.exe"),
            ],
            _ => Vec::new(),
        };
        return candidates
            .into_iter()
            .find(|path| path.is_file())
            .or_else(|| {
                if matches!(adapter.id, "workbuddy_cn" | "claude_desktop") {
                    registered_desktop_path(adapter.id)
                } else {
                    None
                }
            });
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    None
}

#[cfg(target_os = "windows")]
fn registered_desktop_path(id: &str) -> Option<PathBuf> {
    let (name, executable) = match id {
        "workbuddy_cn" => ("WorkBuddy", "WorkBuddy.exe"),
        "claude_desktop" => ("Claude", "Claude.exe"),
        _ => return None,
    };
    let script = r#"$ErrorActionPreference = 'Stop'; $paths = @(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -match '^__NAME__(\s|$)' } | ForEach-Object { if ($_.InstallLocation) { Join-Path $_.InstallLocation '__EXE__' }; if ($_.DisplayIcon) { $_.DisplayIcon } }); ConvertTo-Json -Compress -InputObject $paths"#
        .replace("__NAME__", name).replace("__EXE__", executable);
    let output = background_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let candidates: Vec<String> = serde_json::from_slice(&output.stdout).ok()?;
    candidates
        .into_iter()
        .filter_map(|value| registered_executable(&value, executable))
        .find(|path| path.is_file())
}

#[cfg(target_os = "windows")]
fn registered_executable(value: &str, executable: &str) -> Option<PathBuf> {
    let trimmed = value.trim();
    let path = trimmed
        .strip_suffix(",0")
        .unwrap_or(trimmed)
        .trim()
        .trim_matches('"');
    let path = PathBuf::from(path);
    (path.is_absolute() && path.file_name()?.to_str()?.eq_ignore_ascii_case(executable))
        .then_some(path)
}

#[cfg(target_os = "windows")]
fn windows_store_app_id(adapter: Adapter) -> Option<String> {
    let script = match adapter.id {
        "codex_desktop" => {
            "(Get-StartApps | Where-Object { $_.AppID -like 'OpenAI.Codex_*' } | Select-Object -First 1 -ExpandProperty AppID)"
        }
        "claude_desktop" => {
            "(Get-StartApps | Where-Object { $_.Name -eq 'Claude' -and $_.AppID -like '*!*' } | Select-Object -First 1 -ExpandProperty AppID)"
        }
        _ => return None,
    };
    let output = background_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!value.is_empty()).then_some(value)
}

#[cfg(not(target_os = "windows"))]
fn windows_store_app_id(_adapter: Adapter) -> Option<String> {
    None
}

fn launch_desktop_path(_adapter: Adapter, _path: &PathBuf) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let bundle_id = match _adapter.id {
            "codex_desktop" => "com.openai.codex",
            "workbuddy_cn" => "com.workbuddy.workbuddy",
            "claude_desktop" => "com.anthropic.claudefordesktop",
            _ => return Err(LauncherError::Unsupported(_adapter.id.to_string())),
        };
        spawn_detached("open", &["-b", bundle_id])
    }
    #[cfg(target_os = "windows")]
    return spawn_detached(_path.to_string_lossy().as_ref(), &[]);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (_adapter, _path);
        Err(LauncherError::Unsupported(
            "desktop launch is unavailable on this platform".to_string(),
        ))
    }
}

pub(super) fn claude_binary() -> Option<PathBuf> {
    which::which("claude").ok().or_else(|| {
        let candidate = dirs::home_dir()?.join(".local/bin").join(if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        });
        candidate.is_file().then_some(candidate)
    })
}

pub(super) fn codex_binary() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    codex_binary_at(&home, dirs::data_local_dir().as_deref()).or_else(|| which::which("codex").ok())
}

fn codex_binary_at(home: &Path, local_data: Option<&Path>) -> Option<PathBuf> {
    let name = if cfg!(windows) { "codex.exe" } else { "codex" };
    let current = home.join(".string-ai-launcher/tools/codex/current");
    let mut candidates = vec![
        current.join("bin").join(name),
        current.join(name),
        home.join(".local/bin").join(name),
    ];
    if cfg!(windows) {
        if let Some(local) = local_data {
            candidates.push(local.join("Programs/OpenAI/Codex/bin").join(name));
        }
        candidates.push(
            home.join(".codex/packages/standalone/current/bin")
                .join(name),
        );
    }
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(test)]
mod cli_detection_tests {
    use super::*;

    #[test]
    fn codex_detects_native_and_managed_layouts_without_inherited_path() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let local = temp.path().join("local-data");
        assert!(codex_binary_at(&home, Some(&local)).is_none());
        let name = if cfg!(windows) { "codex.exe" } else { "codex" };
        let mut candidates = vec![
            home.join(".string-ai-launcher/tools/codex/current/bin")
                .join(name),
            home.join(".string-ai-launcher/tools/codex/current")
                .join(name),
            home.join(".local/bin").join(name),
        ];
        if cfg!(windows) {
            candidates.push(local.join("Programs/OpenAI/Codex/bin").join(name));
            candidates.push(
                home.join(".codex/packages/standalone/current/bin")
                    .join(name),
            );
        }
        for path in candidates.iter().rev() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            // A directory with an executable name is not an installation.
            std::fs::create_dir(path).unwrap();
            assert_ne!(codex_binary_at(&home, Some(&local)).as_ref(), Some(path));
            std::fs::remove_dir(path).unwrap();
            std::fs::write(path, "fixture").unwrap();
            assert_eq!(codex_binary_at(&home, Some(&local)).as_ref(), Some(path));
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(target_os = "windows")]
fn shell_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn launch_cli(command: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let directory = tempfile::tempdir()
            .map_err(|error| LauncherError::Other(error.to_string()))?
            .keep();
        let script = directory.join("launch.command");
        let content = format!(
            "#!/bin/bash\ncd \"$HOME\" || exit 1\n[ -f \"$HOME/.zprofile\" ] && . \"$HOME/.zprofile\"\n[ -f \"$HOME/.bash_profile\" ] && . \"$HOME/.bash_profile\"\n[ -f \"$HOME/.profile\" ] && . \"$HOME/.profile\"\n{command}\nstatus=$?\necho \"\"\necho \"[String AI Launcher] Process exited (code=$status). Enter exit to close.\"\nexec \"${{SHELL:-/bin/bash}}\"\n"
        );
        fs::write(&script, content).map_err(|error| LauncherError::io(&script, error))?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))
            .map_err(|error| LauncherError::io(&script, error))?;
        spawn_detached(
            "open",
            &["-a", "Terminal", script.to_string_lossy().as_ref()],
        )
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(wt) = which::which("wt") {
            return spawn_detached(wt.to_string_lossy().as_ref(), &[command]);
        }
        return console_command("cmd.exe")
            .args(["/k", command])
            .spawn()
            .map(|_| ())
            .map_err(|error| LauncherError::Other(format!("start cmd.exe: {error}")));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let terminal = which::which("x-terminal-emulator")
            .or_else(|_| which::which("xterm"))
            .map_err(|error| LauncherError::Other(error.to_string()))?;
        spawn_detached(
            terminal.to_string_lossy().as_ref(),
            &["-e", "sh", "-c", command],
        )
    }
}

#[cfg(target_os = "windows")]
fn paths_equal(left: &str, right: &Path) -> bool {
    let left = left.trim().trim_start_matches(r"\\?\").replace('/', "\\");
    let right = right.to_string_lossy();
    let right = right.trim().trim_start_matches(r"\\?\").replace('/', "\\");
    left.eq_ignore_ascii_case(&right)
}

#[cfg(target_os = "windows")]
fn windows_rows(processes: &str) -> Vec<(u32, String)> {
    processes
        .lines()
        .filter_map(|line| {
            let (pid, path) = line.split_once('\t')?;
            let pid = pid.trim().parse::<u32>().ok()?;
            let path = path.trim();
            if pid == 0 || path.is_empty() {
                return None;
            }
            Some((pid, path.to_string()))
        })
        .collect()
}

#[cfg(target_os = "windows")]
fn is_codex_appx_path(path: &str) -> bool {
    let normalized = path.replace('/', "\\").to_ascii_lowercase();
    let parts: Vec<_> = normalized.split('\\').collect();
    parts.windows(4).any(|parts| {
        parts[0] == "windowsapps"
            && parts[1].starts_with("openai.codex_")
            && parts[1].ends_with("__2p2nqsd0c76g0")
            && parts[2] == "app"
            && matches!(parts[3], "codex.exe" | "chatgpt.exe")
    })
}

#[cfg(target_os = "windows")]
fn confirmed_desktop_pids(processes: &str, adapter: Adapter) -> Vec<u32> {
    if adapter.kind != "desktop" {
        return Vec::new();
    }
    let installed = desktop_app_path(adapter);
    desktop_pids_at(processes, adapter, installed.as_deref())
}

#[cfg(target_os = "windows")]
fn desktop_pids_at(processes: &str, adapter: Adapter, installed: Option<&Path>) -> Vec<u32> {
    windows_rows(processes)
        .into_iter()
        .filter(|(_, path)| {
            installed.is_some_and(|install| paths_equal(path, install))
                || (adapter.id == "codex_desktop" && is_codex_appx_path(path))
        })
        .map(|(pid, _)| pid)
        .collect()
}

#[cfg(target_os = "windows")]
fn windows_process_snapshot() -> Result<ProcessSnapshot> {
    let script = r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $ErrorActionPreference = 'Stop'; Get-CimInstance Win32_Process | ForEach-Object { if ($_.ExecutablePath) { "{0}`t{1}" -f $_.ProcessId, $_.ExecutablePath } }"#;
    let mut child = background_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| LauncherError::Other(error.to_string()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| LauncherError::Other("process query has no output".to_string()))?;
    let reader = thread::spawn(move || {
        use std::io::Read;
        let mut output = String::new();
        std::io::BufReader::new(stdout)
            .read_to_string(&mut output)
            .map(|_| output)
    });
    let started = std::time::Instant::now();
    loop {
        if reader.is_finished() {
            let status = child
                .wait()
                .map_err(|error| LauncherError::Other(error.to_string()))?;
            let processes = reader
                .join()
                .map_err(|_| LauncherError::Other("process query reader failed".into()))?
                .map_err(|error| LauncherError::Other(error.to_string()))?;
            if !status.success() {
                return Err(LauncherError::Other("process query failed".into()));
            }
            return Ok(ProcessSnapshot { processes });
        }
        if started.elapsed() > Duration::from_secs(8) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(LauncherError::Other("process query timed out".to_string()));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn spawn_detached(program: &str, args: &[&str]) -> Result<()> {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| LauncherError::Other(format!("start {program}: {error}")))
}

#[cfg(target_os = "windows")]
fn console_command(program: impl AsRef<OsStr>) -> Command {
    use std::os::windows::process::CommandExt;

    let mut command = Command::new(program);
    // The cmd fallback is an interactive client, not a hidden background helper.
    command.creation_flags(0x00000010); // CREATE_NEW_CONSOLE
    command
}

#[cfg(target_os = "windows")]
fn background_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    use std::os::windows::process::CommandExt;

    command.creation_flags(0x08000000);
    command
}

#[cfg(all(test, target_os = "windows"))]
mod registration_tests {
    use super::*;

    #[test]
    fn interactive_terminal_has_a_console_but_background_helpers_do_not() {
        let probe = r#"Add-Type -Name ConsoleWindow -Namespace LauncherTest -MemberDefinition '[DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();'; [LauncherTest.ConsoleWindow]::GetConsoleWindow() -ne [IntPtr]::Zero"#;
        for (mut command, expected) in [
            (console_command("powershell.exe"), "True"),
            (background_command("powershell.exe"), "False"),
        ] {
            let output = command
                .args(["-NoProfile", "-NonInteractive", "-Command", probe])
                .output()
                .expect("run console visibility probe");
            assert!(output.status.success());
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
        }
    }

    #[test]
    fn workbuddy_custom_install_paths_are_parsed_as_paths_not_commands() {
        assert_eq!(
            registered_executable(r#"D:\WorkBuddy\WorkBuddy.exe,0"#, "WorkBuddy.exe"),
            Some(PathBuf::from(r#"D:\WorkBuddy\WorkBuddy.exe"#))
        );
        assert_eq!(
            registered_executable(r#""D:\My Apps\WorkBuddy.exe",0"#, "WorkBuddy.exe"),
            Some(PathBuf::from(r#"D:\My Apps\WorkBuddy.exe"#))
        );
        for value in [
            "WorkBuddy.exe",
            r#"D:\cmd.exe"#,
            r#"D:\WorkBuddy.exe --evil"#,
        ] {
            assert!(registered_executable(value, "WorkBuddy.exe").is_none());
        }
        assert!(
            registered_executable(r#""C:\Apps\Claude\app-1.0\claude.exe",0"#, "Claude.exe")
                .is_some()
        );
        assert!(
            registered_executable(r#"C:\Apps\Claude\Update.exe --uninstall"#, "Claude.exe")
                .is_none()
        );
    }
}
