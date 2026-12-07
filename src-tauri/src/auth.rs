use base64::Engine;
use chrono::{DateTime, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};
use url::Url;

use crate::credstore;
use crate::error::{LauncherError, Result};
use crate::settings;
use crate::types::{AuthCallback, KeychainStatus, PendingAuth, SessionSummary};

pub const CLIENT_ID: &str = "stringai-launcher";
pub const LEGACY_REDIRECT_URI: &str = "stringai-launcher://auth/callback";
pub const CODE_CHALLENGE_METHOD: &str = "S256";
pub const SCHEME: &str = "stringai-launcher";

pub fn parse_callback(raw: &str) -> Result<AuthCallback> {
    let parsed = if raw.starts_with('/') {
        Url::parse(&format!("http://127.0.0.1{raw}"))?
    } else {
        Url::parse(raw)?
    };
    match parsed.scheme() {
        SCHEME if parsed.host_str() == Some("auth") && parsed.path() == "/callback" => {}
        "http" | "https" if parsed.path() == "/auth/callback" => {}
        _ => {
            return Err(LauncherError::InvalidInput(
                "unexpected launcher callback URL".to_string(),
            ));
        }
    }
    let mut code = String::new();
    let mut state = String::new();
    for (key, value) in parsed.query_pairs() {
        match key.as_ref() {
            "code" => code = value.into_owned(),
            "state" => state = value.into_owned(),
            _ => {}
        }
    }
    Ok(AuthCallback {
        url: raw.to_string(),
        code,
        state,
    })
}

pub fn validate_callback(callback: &AuthCallback, pending: &PendingAuth) -> Result<()> {
    if !pending.expires_at.trim().is_empty() {
        let expires = DateTime::parse_from_rfc3339(&pending.expires_at)
            .map_err(|_| LauncherError::Api("launcher login session has expired".to_string()))?;
        if Utc::now() >= expires.with_timezone(&Utc) {
            return Err(LauncherError::Api(
                "launcher login session has expired".to_string(),
            ));
        }
    }
    if callback.code.trim().is_empty() {
        return Err(LauncherError::Api(
            "launcher callback is missing authorization code".to_string(),
        ));
    }
    if callback.state.trim().is_empty() || callback.state != pending.state {
        return Err(LauncherError::Api(
            "launcher callback state does not match pending login".to_string(),
        ));
    }
    Ok(())
}

pub fn random_url_token(byte_count: usize) -> String {
    let mut data = vec![0_u8; byte_count];
    rand::rng().fill_bytes(&mut data);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

pub fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

pub fn get_or_create_device_id() -> Result<String> {
    if let Some(value) = credstore::load(credstore::DEVICE_ID)?
        && !value.trim().is_empty()
    {
        return Ok(value);
    }
    let id = format!("sdl_{}", random_url_token(18));
    credstore::save(credstore::DEVICE_ID, &id)?;
    Ok(id)
}

pub fn save_pending(pending: &PendingAuth) -> Result<()> {
    credstore::save(credstore::PENDING_AUTH, &serde_json::to_string(pending)?)
}

pub fn load_pending() -> Result<PendingAuth> {
    let raw = credstore::load(credstore::PENDING_AUTH)?.ok_or(LauncherError::AuthNotConfigured)?;
    serde_json::from_str(&raw).map_err(LauncherError::from)
}

pub fn clear_pending() -> Result<()> {
    credstore::delete(credstore::PENDING_AUTH)
}

pub fn save_callback(callback: &AuthCallback) -> Result<()> {
    credstore::save(credstore::PENDING_CALLBACK, &callback.url)
}

pub fn clear_callback() -> Result<()> {
    credstore::delete(credstore::PENDING_CALLBACK)
}

pub fn get_base_url() -> String {
    settings::load().base_url
}

pub fn save_session(access_token: &str, refresh_token: &str) -> Result<()> {
    if access_token.trim().is_empty() {
        return Err(LauncherError::AuthNotConfigured);
    }
    credstore::save(credstore::SESSION_JWT, access_token)?;
    if refresh_token.trim().is_empty() {
        credstore::delete(credstore::REFRESH_TOKEN)?;
    } else {
        credstore::save(credstore::REFRESH_TOKEN, refresh_token)?;
    }
    Ok(())
}

pub fn load_jwt() -> Result<String> {
    credstore::load(credstore::SESSION_JWT)?.ok_or(LauncherError::AuthNotConfigured)
}

pub fn load_refresh_token() -> Result<String> {
    credstore::load(credstore::REFRESH_TOKEN)?.ok_or(LauncherError::AuthNotConfigured)
}

pub fn save_refresh_token(token: &str) -> Result<()> {
    credstore::save(credstore::REFRESH_TOKEN, token)
}

pub fn clear_session() -> Result<()> {
    for name in [
        credstore::SESSION_JWT,
        credstore::REFRESH_TOKEN,
        credstore::API_KEY_SECRET,
        credstore::PENDING_AUTH,
        credstore::PENDING_CALLBACK,
    ] {
        let _ = credstore::delete(name);
    }
    Ok(())
}

pub fn session_summary() -> SessionSummary {
    SessionSummary {
        base_url: get_base_url(),
        has_jwt: credstore::load(credstore::SESSION_JWT)
            .ok()
            .flatten()
            .is_some(),
        has_refresh_token: credstore::load(credstore::REFRESH_TOKEN)
            .ok()
            .flatten()
            .is_some(),
    }
}

pub fn keychain_status() -> KeychainStatus {
    let jwt = credstore::load(credstore::SESSION_JWT).ok().flatten();
    let secret = credstore::load(credstore::API_KEY_SECRET).ok().flatten();
    KeychainStatus {
        has_session_jwt: jwt.is_some(),
        has_launcher_secret: secret.is_some(),
        launcher_secret_masked: secret
            .as_deref()
            .map(crate::error::mask_secret)
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_loopback_and_deep_link_callbacks() {
        for value in [
            "http://127.0.0.1:1234/auth/callback?code=abc&state=xyz",
            "stringai-launcher://auth/callback?code=abc&state=xyz",
        ] {
            let callback = parse_callback(value).unwrap();
            assert_eq!(callback.code, "abc");
            assert_eq!(callback.state, "xyz");
        }
    }

    #[test]
    fn pkce_challenge_is_url_safe() {
        let challenge = pkce_challenge("test-verifier");
        assert!(!challenge.contains('='));
        assert!(!challenge.contains('+'));
    }
}
