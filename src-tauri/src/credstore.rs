#[cfg(not(target_os = "macos"))]
use std::fs;
#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process::Command;

use crate::error::{LauncherError, Result};
#[cfg(not(target_os = "macos"))]
use crate::settings;

pub const SESSION_JWT: &str = "launcher_session_jwt";
pub const REFRESH_TOKEN: &str = "launcher_refresh_token";
pub const API_KEY_SECRET: &str = "launcher_api_key_secret";
pub const PENDING_AUTH: &str = "launcher_auth_pending";
pub const PENDING_CALLBACK: &str = "launcher_auth_callback";
pub const DEVICE_ID: &str = "launcher_device_id";

#[cfg(target_os = "macos")]
const SERVICE_NAME: &str = "ink.string.launcher";

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(LauncherError::InvalidInput(
            "invalid credential entry name".to_string(),
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn entry_path(name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    Ok(settings::launcher_home()?.join("credentials").join(name))
}

#[cfg(target_os = "macos")]
pub fn save(name: &str, value: &str) -> Result<()> {
    validate_name(name)?;
    if value.is_empty() {
        return Err(LauncherError::Keychain("credential is empty".to_string()));
    }
    let output = Command::new("/usr/bin/security")
        .args([
            "add-generic-password",
            "-s",
            SERVICE_NAME,
            "-a",
            name,
            "-w",
            value,
            "-U",
        ])
        .output()
        .map_err(|error| LauncherError::Keychain(error.to_string()))?;
    if !output.status.success() {
        return Err(LauncherError::Keychain(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn load(name: &str) -> Result<Option<String>> {
    validate_name(name)?;
    let output = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            SERVICE_NAME,
            "-a",
            name,
            "-w",
        ])
        .output()
        .map_err(|error| LauncherError::Keychain(error.to_string()))?;
    if !output.status.success() {
        return Ok(None);
    }
    Ok(Some(
        String::from_utf8_lossy(&output.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_string(),
    ))
}

#[cfg(target_os = "macos")]
pub fn delete(name: &str) -> Result<()> {
    validate_name(name)?;
    let _ = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-s", SERVICE_NAME, "-a", name])
        .status();
    Ok(())
}

#[cfg(target_os = "windows")]
mod windows_store {
    use std::ptr;

    use base64::Engine;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    use super::*;

    unsafe fn blob_bytes(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if blob.cbData == 0 || blob.pbData.is_null() {
            return Vec::new();
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize) }.to_vec();
        unsafe { LocalFree(blob.pbData.cast()) };
        bytes
    }

    fn protect(value: &[u8]) -> Result<Vec<u8>> {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: value.len() as u32,
            pbData: value.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &mut input,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(LauncherError::Keychain(
                "DPAPI encryption failed".to_string(),
            ));
        }
        Ok(unsafe { blob_bytes(output) })
    }

    fn unprotect(value: &[u8]) -> Result<Vec<u8>> {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: value.len() as u32,
            pbData: value.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &mut input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(LauncherError::Keychain(
                "DPAPI decryption failed".to_string(),
            ));
        }
        Ok(unsafe { blob_bytes(output) })
    }

    pub fn save(name: &str, value: &str) -> Result<()> {
        if value.is_empty() {
            return Err(LauncherError::Keychain("credential is empty".to_string()));
        }
        let path = entry_path(name)?;
        let parent = path
            .parent()
            .ok_or_else(|| LauncherError::io(&path, "missing parent"))?;
        fs::create_dir_all(parent).map_err(|error| LauncherError::io(parent, error))?;
        let encrypted = protect(value.as_bytes())?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(encrypted);
        settings::atomic_write(&path, encoded.as_bytes())
    }

    pub fn load(name: &str) -> Result<Option<String>> {
        let path = entry_path(name)?;
        let Ok(raw) = fs::read_to_string(&path) else {
            return Ok(None);
        };
        let encrypted = base64::engine::general_purpose::STANDARD
            .decode(raw.trim())
            .map_err(|error| LauncherError::Keychain(error.to_string()))?;
        let value = unprotect(&encrypted)?;
        String::from_utf8(value)
            .map(Some)
            .map_err(|error| LauncherError::Keychain(error.to_string()))
    }

    pub fn delete(name: &str) -> Result<()> {
        let path = entry_path(name)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(LauncherError::io(path, error)),
        }
    }
}

#[cfg(target_os = "windows")]
pub use windows_store::{delete, load, save};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn save(name: &str, value: &str) -> Result<()> {
    if value.is_empty() {
        return Err(LauncherError::Keychain("credential is empty".to_string()));
    }
    let path = entry_path(name)?;
    settings::atomic_write(&path, value.as_bytes())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn load(name: &str) -> Result<Option<String>> {
    let path = entry_path(name)?;
    match fs::read_to_string(&path) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(LauncherError::io(path, error)),
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn delete(name: &str) -> Result<()> {
    let path = entry_path(name)?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(LauncherError::io(path, error)),
    }
}
