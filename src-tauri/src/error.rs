use std::path::Path;

use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LauncherError {
    #[error("installation failed: {0}")]
    Installation(&'static str),
    #[error("client configuration unavailable: {0}")]
    ClientUnavailable(&'static str),
    #[error("connection check failed: {0}")]
    Connection(&'static str),
    #[error("auth not configured")]
    AuthNotConfigured,
    #[error("missing launcher api key secret")]
    MissingSecret,
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("api error: {0}")]
    Api(String),
    #[error("http error: {0}")]
    Http(String),
    #[error("url error: {0}")]
    Url(String),
    #[error("io error at {path}: {message}")]
    Io { path: String, message: String },
    #[error("keychain error: {0}")]
    Keychain(String),
    #[error("json error: {0}")]
    Json(String),
    #[error("toml error: {0}")]
    Toml(String),
    #[error("unsupported platform: {0}")]
    Unsupported(String),
    #[error("callback timeout")]
    CallbackTimeout,
    #[error("WorkBuddyCN is running; fully quit it before adding models")]
    WorkBuddyRunning,
    #[error("launcher update check failed: {0}")]
    UpdateCheck(String),
    #[error("launcher update download failed: {0}")]
    UpdateDownload(String),
    #[error("launcher update signature verification failed: {0}")]
    UpdateSignature(String),
    #[error("launcher update installation failed: {0}")]
    UpdateInstall(String),
    #[error("no pending launcher update")]
    NoPendingUpdate,
    #[error("{0}")]
    Other(String),
}

impl LauncherError {
    pub fn io(path: impl AsRef<Path>, error: impl std::fmt::Display) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            message: error.to_string(),
        }
    }
}

impl From<reqwest::Error> for LauncherError {
    fn from(value: reqwest::Error) -> Self {
        Self::Http(describe_reqwest_error(&value))
    }
}

/// reqwest's Display stops at "error sending request for url (...)", which hides
/// the real cause (reset by peer, TLS failure, DNS, proxy). Append the source chain
/// so users and support can see why a request failed.
pub fn describe_reqwest_error(error: &reqwest::Error) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);
    let mut depth = 0;
    while let Some(cause) = source {
        let text = cause.to_string();
        if !text.is_empty() && !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        source = cause.source();
        depth += 1;
        if depth >= 6 {
            break;
        }
    }
    message
}

impl From<url::ParseError> for LauncherError {
    fn from(value: url::ParseError) -> Self {
        Self::Url(value.to_string())
    }
}

impl From<serde_json::Error> for LauncherError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value.to_string())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

impl From<LauncherError> for CommandError {
    fn from(value: LauncherError) -> Self {
        let code = match &value {
            LauncherError::Installation(code) => code,
            LauncherError::ClientUnavailable(code) => code,
            LauncherError::Connection(code) => code,
            LauncherError::AuthNotConfigured => "AUTH_NOT_CONFIGURED",
            LauncherError::MissingSecret => "MISSING_SECRET",
            LauncherError::InvalidInput(_) => "INVALID_INPUT",
            LauncherError::Api(reason) if reason == "LAUNCHER_ROUTING_NOT_CONFIGURED" => {
                "LAUNCHER_ROUTING_NOT_CONFIGURED"
            }
            LauncherError::Api(reason) if reason == "LAUNCHER_ROUTING_INVALID" => {
                "LAUNCHER_ROUTING_INVALID"
            }
            LauncherError::Api(_) => "API_ERROR",
            LauncherError::Http(_) => "HTTP_ERROR",
            LauncherError::Url(_) => "URL_ERROR",
            LauncherError::Io { .. } => "IO_ERROR",
            LauncherError::Keychain(_) => "KEYCHAIN_ERROR",
            LauncherError::Json(_) => "JSON_ERROR",
            LauncherError::Toml(_) => "TOML_ERROR",
            LauncherError::Unsupported(_) => "UNSUPPORTED_PLATFORM",
            LauncherError::CallbackTimeout => "CALLBACK_TIMEOUT",
            LauncherError::WorkBuddyRunning => "WORKBUDDY_RUNNING",
            LauncherError::UpdateCheck(_) => "UPDATE_CHECK_FAILED",
            LauncherError::UpdateDownload(_) => "UPDATE_DOWNLOAD_FAILED",
            LauncherError::UpdateSignature(_) => "UPDATE_SIGNATURE_FAILED",
            LauncherError::UpdateInstall(_) => "UPDATE_INSTALL_FAILED",
            LauncherError::NoPendingUpdate => "NO_PENDING_UPDATE",
            LauncherError::Other(_) => "ERROR",
        };
        Self {
            code: code.to_string(),
            message: redact_secret_text(&value.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, LauncherError>;
pub type CommandResult<T> = std::result::Result<T, CommandError>;

pub fn redact_secret_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(offset) = rest.find("sk-") {
        out.push_str(&rest[..offset]);
        out.push_str("sk-...");
        let token = &rest[offset..];
        let end = token.find(is_secret_delimiter).unwrap_or(token.len());
        rest = &token[end..];
    }
    out.push_str(rest);
    out
}

fn is_secret_delimiter(value: char) -> bool {
    value.is_whitespace() || matches!(value, '"' | '\'' | '`' | ',' | ';' | ')' | ']' | '}' | '<')
}

pub fn mask_secret(secret: &str) -> String {
    let secret = secret.trim();
    if secret.len() <= 8 {
        return "****".to_string();
    }
    let prefix = &secret[..secret
        .char_indices()
        .nth(4)
        .map(|(i, _)| i)
        .unwrap_or(secret.len())];
    let suffix_start = secret
        .char_indices()
        .rev()
        .nth(3)
        .map(|(i, _)| i)
        .unwrap_or(0);
    format!("{prefix}...{}", &secret[suffix_start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_api_key_like_text() {
        let sample = format!("sk-{}", "a".repeat(32));
        let input = format!(r#"failed {{"key":"{sample}"}}"#);
        let out = redact_secret_text(&input);
        assert_eq!(out, r#"failed {"key":"sk-..."}"#);
    }

    #[test]
    fn masks_secret_without_returning_full_value() {
        let secret = format!("sk-{}", "a".repeat(32));
        let masked = mask_secret(&secret);
        assert!(!masked.contains(secret.as_str()));
        assert!(masked.contains("..."));
    }

    #[test]
    fn workbuddy_running_has_a_stable_ui_error_code() {
        let error = CommandError::from(LauncherError::WorkBuddyRunning);
        assert_eq!(error.code, "WORKBUDDY_RUNNING");
    }

    #[test]
    fn known_key_creation_errors_keep_translatable_codes() {
        for reason in [
            "LAUNCHER_ROUTING_NOT_CONFIGURED",
            "LAUNCHER_ROUTING_INVALID",
        ] {
            assert_eq!(
                CommandError::from(LauncherError::Api(reason.to_string())).code,
                reason
            );
        }
        assert_eq!(
            CommandError::from(LauncherError::Api("unrecognized server failure".into())).code,
            "API_ERROR"
        );
    }
}
