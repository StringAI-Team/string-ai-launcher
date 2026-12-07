use crate::error::{LauncherError, Result};
use crate::types::KeySelectSummary;

pub fn validate(client_id: &str, key: &KeySelectSummary) -> Result<()> {
    if key.id <= 0 || key.status != "active" || key.is_hidden || key.purpose == "webchat" {
        return Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"));
    }
    if !matches!(
        client_id,
        "codex" | "codex_desktop" | "workbuddy_cn" | "claude_code"
    ) {
        return Err(LauncherError::ClientUnavailable("CLIENT_NOT_AVAILABLE"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key() -> KeySelectSummary {
        KeySelectSummary {
            id: 9,
            status: "active".into(),
            purpose: "api".into(),
            ..Default::default()
        }
    }

    #[test]
    fn accepts_supported_clients_and_leaves_permissions_to_the_gateway() {
        for client in ["codex", "codex_desktop", "workbuddy_cn", "claude_code"] {
            assert!(validate(client, &key()).is_ok());
        }
        for client in ["claude_desktop", "unknown"] {
            assert!(validate(client, &key()).is_err());
        }
    }

    #[test]
    fn rejects_hidden_inactive_and_webchat_keys() {
        let original = key();
        for invalid in [
            KeySelectSummary {
                id: 0,
                ..original.clone()
            },
            KeySelectSummary {
                is_hidden: true,
                ..original.clone()
            },
            KeySelectSummary {
                status: "revoked".into(),
                ..original.clone()
            },
            KeySelectSummary {
                purpose: "webchat".into(),
                ..original
            },
        ] {
            assert!(matches!(
                validate("codex", &invalid),
                Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"))
            ));
        }
    }
}
