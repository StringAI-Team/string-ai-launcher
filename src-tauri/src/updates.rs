use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::error::{LauncherError, Result};
use crate::settings;

const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Default)]
pub struct UpdateState {
    pending: Mutex<Option<PendingUpdate>>,
}

enum PendingUpdate {
    Available(Update),
    Ready { update: Update, bytes: Vec<u8> },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettings {
    pub current_version: String,
    pub auto_check: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub version: String,
    pub notes: String,
    pub published_at: String,
    pub download_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub stage: &'static str,
    pub downloaded: u64,
    pub total: Option<u64>,
}

impl UpdateState {
    fn replace(&self, update: Option<Update>) -> Result<()> {
        *self
            .pending
            .lock()
            .map_err(|_| LauncherError::Other("update state is unavailable".to_string()))? =
            update.map(PendingUpdate::Available);
        Ok(())
    }

    fn take_available(&self) -> Result<Update> {
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| LauncherError::Other("update state is unavailable".to_string()))?;
        match pending.take() {
            Some(PendingUpdate::Available(update)) => Ok(update),
            Some(ready @ PendingUpdate::Ready { .. }) => {
                *pending = Some(ready);
                Err(LauncherError::UpdateInstall(
                    "launcher update is already ready".to_string(),
                ))
            }
            None => Err(LauncherError::NoPendingUpdate),
        }
    }

    fn set_ready(&self, update: Update, bytes: Vec<u8>) -> Result<()> {
        *self
            .pending
            .lock()
            .map_err(|_| LauncherError::Other("update state is unavailable".to_string()))? =
            Some(PendingUpdate::Ready { update, bytes });
        Ok(())
    }

    fn take_ready(&self) -> Result<(Update, Vec<u8>)> {
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| LauncherError::Other("update state is unavailable".to_string()))?;
        match pending.take() {
            Some(PendingUpdate::Ready { update, bytes }) => Ok((update, bytes)),
            Some(available @ PendingUpdate::Available(_)) => {
                *pending = Some(available);
                Err(LauncherError::UpdateInstall(
                    "launcher update is not downloaded".to_string(),
                ))
            }
            None => Err(LauncherError::NoPendingUpdate),
        }
    }
}

pub fn get_settings(app: &AppHandle) -> UpdateSettings {
    UpdateSettings {
        current_version: app.package_info().version.to_string(),
        auto_check: settings::load().auto_check_updates,
    }
}

pub fn set_auto_check(enabled: bool) -> Result<UpdateSettings> {
    let mut current = settings::load();
    current.auto_check_updates = enabled;
    settings::save(&current)?;
    Ok(UpdateSettings {
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        auto_check: enabled,
    })
}

pub async fn check(app: &AppHandle, state: &UpdateState) -> Result<Option<UpdateInfo>> {
    let update = app
        .updater()
        .map_err(update_check_error)?
        .check()
        .await
        .map_err(update_check_error)?;

    let info = update.as_ref().map(update_info);
    state.replace(update)?;
    Ok(info)
}

pub async fn install(app: &AppHandle, state: &UpdateState) -> Result<()> {
    let update = state.take_available()?;
    let retry_update = update.clone();
    emit_progress(app, "started", 0, raw_download_size(&update))?;

    let progress_app = app.clone();
    let finish_app = app.clone();
    let mut downloaded = 0u64;
    let mut last_emit = Instant::now() - PROGRESS_EMIT_INTERVAL;
    let result = update
        .download(
            move |chunk, total| {
                downloaded = downloaded.saturating_add(chunk as u64);
                let now = Instant::now();
                if now.duration_since(last_emit) >= PROGRESS_EMIT_INTERVAL
                    || total.is_some_and(|value| downloaded >= value)
                {
                    let _ = emit_progress(&progress_app, "downloading", downloaded, total);
                    last_emit = now;
                }
            },
            move || {
                let _ = emit_progress(&finish_app, "downloaded", 0, None);
            },
        )
        .await;

    match result {
        Ok(bytes) => {
            state.set_ready(update, bytes)?;
            emit_progress(app, "ready", downloaded, None)
        }
        Err(error) => {
            state.replace(Some(retry_update))?;
            let message = error.to_string();
            let _ = app.emit("launcher-update:failed", &message);
            Err(update_install_error(error))
        }
    }
}

pub fn install_and_restart(app: &AppHandle, state: &UpdateState) -> Result<()> {
    let (update, bytes) = state.take_ready()?;
    if let Err(error) = update.install(&bytes) {
        state.set_ready(update, bytes)?;
        return Err(update_install_error(error));
    }

    #[cfg(not(target_os = "windows"))]
    app.request_restart();
    Ok(())
}

fn update_info(update: &Update) -> UpdateInfo {
    UpdateInfo {
        current_version: update.current_version.clone(),
        version: update.version.clone(),
        notes: update.body.clone().unwrap_or_default(),
        published_at: update.date.map(|date| date.to_string()).unwrap_or_default(),
        download_size: raw_download_size(update),
    }
}

fn raw_download_size(update: &Update) -> Option<u64> {
    update
        .raw_json
        .get("platforms")
        .and_then(|platforms| platforms.get(&update.target))
        .and_then(|platform| platform.get("size"))
        .and_then(|size| size.as_u64())
        .or_else(|| update.raw_json.get("size").and_then(|size| size.as_u64()))
}

fn emit_progress(
    app: &AppHandle,
    stage: &'static str,
    downloaded: u64,
    total: Option<u64>,
) -> Result<()> {
    app.emit(
        "launcher-update:progress",
        UpdateProgress {
            stage,
            downloaded,
            total,
        },
    )
    .map_err(|error| LauncherError::Other(error.to_string()))
}

fn update_check_error(error: tauri_plugin_updater::Error) -> LauncherError {
    LauncherError::UpdateCheck(error.to_string())
}

fn update_install_error(error: tauri_plugin_updater::Error) -> LauncherError {
    use tauri_plugin_updater::Error;

    match &error {
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => {
            LauncherError::UpdateSignature(error.to_string())
        }
        Error::Reqwest(_) | Error::Network(_) => LauncherError::UpdateDownload(error.to_string()),
        _ => LauncherError::UpdateInstall(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_interval_is_short_enough_for_smooth_ui() {
        assert!(PROGRESS_EMIT_INTERVAL <= Duration::from_millis(50));
    }
}
