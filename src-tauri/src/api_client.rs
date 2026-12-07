use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::auth;
use crate::error::{LauncherError, Result};
use crate::types::{
    ConfigTemplates, EnsureKeyResult, InstallCatalog, KeysResult, Me, Profile, ToolCatalog,
    UserSummary,
};

#[derive(Debug, Deserialize)]
struct ApiEnvelope {
    #[serde(default)]
    code: Value,
    #[serde(default)]
    message: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    data: Value,
}

impl ApiEnvelope {
    fn success(&self) -> bool {
        self.code.is_null()
            || self.code.as_i64() == Some(0)
            || self.code.as_str().is_some_and(|value| value == "0")
    }

    fn error_message(&self) -> String {
        if !self.reason.trim().is_empty() {
            return self.reason.clone();
        }
        if let Some(code) = self.code.as_str()
            && !code.is_empty()
            && code != "0"
        {
            return code.to_string();
        }
        if !self.message.trim().is_empty() {
            return self.message.clone();
        }
        "launcher API request failed".to_string()
    }
}

#[derive(Debug)]
struct ApiFailure {
    status: StatusCode,
    message: String,
    retriable_transport: bool,
}

#[derive(Debug, Serialize)]
pub struct AuthStartRequest {
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub device_id: String,
    pub platform: String,
    pub app_version: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthStartResult {
    pub auth_url: String,
    pub state: String,
    #[serde(default)]
    pub expires_at: String,
}

#[derive(Debug, Serialize)]
pub struct AuthExchangeRequest {
    pub code: String,
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthExchangeResult {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(default, rename = "expires_in")]
    pub _expires_in: i64,
    #[serde(default, rename = "token_type")]
    pub _token_type: String,
    #[serde(default, rename = "user")]
    pub _user: UserSummary,
}

#[derive(Debug, Serialize)]
struct ExistingApiKeyRequest {
    key_id: i64,
}

pub struct LauncherApiClient {
    http: reqwest::Client,
    base_url: String,
    access_token: Option<String>,
}

impl LauncherApiClient {
    pub fn public(base_url: impl Into<String>) -> Result<Self> {
        Ok(Self {
            http: http_client()?,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            access_token: None,
        })
    }

    pub fn from_saved_session() -> Result<Self> {
        Ok(Self {
            http: http_client()?,
            base_url: auth::get_base_url().trim_end_matches('/').to_string(),
            access_token: Some(auth::load_jwt()?),
        })
    }

    pub async fn auth_start(&self, request: &AuthStartRequest) -> Result<AuthStartResult> {
        let mut result: AuthStartResult = self
            .public_request_retrying(Method::POST, "/api/v1/launcher/auth/start", Some(request))
            .await?;
        if result.auth_url.trim().is_empty() || result.state.trim().is_empty() {
            return Err(LauncherError::Api(
                "launcher auth start returned an invalid response".to_string(),
            ));
        }
        result.auth_url = normalize_launcher_auth_url(&result.auth_url, &result.state)?;
        Ok(result)
    }

    pub async fn auth_exchange(&self, request: &AuthExchangeRequest) -> Result<AuthExchangeResult> {
        let result: AuthExchangeResult = self
            .public_request(
                Method::POST,
                "/api/v1/launcher/auth/exchange",
                Some(request),
            )
            .await?;
        if result.access_token.trim().is_empty() || result.refresh_token.trim().is_empty() {
            return Err(LauncherError::Api(
                "launcher auth exchange returned an invalid token response".to_string(),
            ));
        }
        Ok(result)
    }

    pub async fn me(&mut self) -> Result<Me> {
        self.authenticated(Method::GET, "/api/v1/launcher/me", None::<&Value>)
            .await
    }

    pub async fn profile(&mut self) -> Result<Profile> {
        self.authenticated(Method::GET, "/api/v1/launcher/profile", None::<&Value>)
            .await
    }

    pub async fn user_avatar_url(&mut self) -> Result<String> {
        #[derive(Deserialize)]
        struct UserAvatarResponse {
            #[serde(default)]
            avatar_url: String,
        }
        let result: UserAvatarResponse = self
            .authenticated(Method::GET, "/api/v1/user/profile", None::<&Value>)
            .await?;
        Ok(result.avatar_url.trim().to_string())
    }

    pub async fn keys(&mut self) -> Result<KeysResult> {
        self.authenticated(Method::GET, "/api/v1/launcher/keys", None::<&Value>)
            .await
    }

    pub async fn existing_api_key(&mut self, key_id: i64) -> Result<EnsureKeyResult> {
        if key_id <= 0 {
            return Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"));
        }
        // The deployed endpoint only reads an existing key when key_id is present.
        // Never send an empty body: that is the legacy key-creation operation.
        let body = ExistingApiKeyRequest { key_id };
        self.authenticated(Method::POST, "/api/v1/launcher/api-key/ensure", Some(&body))
            .await
    }

    pub async fn tool_catalog(&mut self) -> Result<ToolCatalog> {
        self.authenticated(Method::GET, "/api/v1/launcher/tool-catalog", None::<&Value>)
            .await
    }

    pub async fn config_templates(&mut self) -> Result<ConfigTemplates> {
        self.authenticated(
            Method::GET,
            "/api/v1/launcher/config-templates",
            None::<&Value>,
        )
        .await
    }

    pub async fn install_catalog(&mut self) -> Result<InstallCatalog> {
        let path = format!(
            "/api/v1/launcher/install-catalog?platform={}&arch={}&region=cn",
            platform_name(),
            architecture_name()
        );
        self.authenticated(Method::GET, &path, None::<&Value>).await
    }

    pub async fn list_models(&self, api_key: &str) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct ModelsResponse {
            #[serde(default)]
            data: Vec<ModelEntry>,
        }
        #[derive(Deserialize)]
        struct ModelEntry {
            id: String,
        }

        let response = self
            .http
            .get(format!("{}/v1/models", self.base_url))
            .bearer_auth(api_key)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(LauncherError::Api(format!(
                "models request failed: {}",
                response.status()
            )));
        }
        let payload: ModelsResponse = response.json().await?;
        let ids = payload
            .data
            .into_iter()
            .map(|entry| entry.id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Ok(ids)
    }

    pub async fn codex_models(&self, api_key: &str) -> Result<crate::tools::codex::Catalog> {
        // Match the existing main-site Codex catalog download contract.
        let response = self
            .http
            .get(format!("{}/v1/models", self.base_url))
            .query(&[("client_version", "0.158.0")])
            .bearer_auth(api_key)
            .header(reqwest::header::CACHE_CONTROL, "no-cache")
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(LauncherError::Connection(
                match response.status().as_u16() {
                    401 => "CONNECTION_AUTH",
                    403 => "CONNECTION_PERMISSION",
                    429 => "CONNECTION_LIMIT",
                    _ => "CONNECTION_GATEWAY",
                },
            ));
        }
        let payload = response
            .json()
            .await
            .map_err(|_| LauncherError::Connection("CONNECTION_RESPONSE"))?;
        crate::tools::codex::Catalog::parse(payload)
    }

    async fn public_request<T, B>(&self, method: Method, path: &str, body: Option<&B>) -> Result<T>
    where
        T: DeserializeOwned,
        B: Serialize + ?Sized,
    {
        let request = self
            .http
            .request(method, format!("{}{}", self.base_url, path));
        let request = if let Some(body) = body {
            request.json(body)
        } else {
            request
        };
        let response = request.send().await?;
        decode_response(response)
            .await
            .map_err(|failure| LauncherError::Api(failure.message))
    }

    /// Like `public_request`, but retries transport failures. A pooled keep-alive
    /// connection that the edge or a slot cutover already closed fails the next
    /// request with "error sending request"; a fresh connection then succeeds.
    /// Only use this for requests that are safe to repeat.
    async fn public_request_retrying<T, B>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<T>
    where
        T: DeserializeOwned,
        B: Serialize + ?Sized,
    {
        let mut attempt = 0;
        loop {
            let mut request = self
                .http
                .request(method.clone(), format!("{}{}", self.base_url, path));
            if let Some(body) = body {
                request = request.json(body);
            }
            match request.send().await {
                Ok(response) => {
                    return decode_response(response)
                        .await
                        .map_err(|failure| LauncherError::Api(failure.message));
                }
                Err(error)
                    if attempt < PUBLIC_TRANSPORT_RETRIES && is_retriable_transport(&error) =>
                {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(200 * attempt as u64)).await;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    async fn authenticated<T, B>(
        &mut self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<T>
    where
        T: DeserializeOwned,
        B: Serialize + ?Sized,
    {
        let first = self.authenticated_once(method.clone(), path, body).await;
        let first = match first {
            Err(failure) if method == Method::GET && failure.retriable_transport => {
                tokio::time::sleep(Duration::from_millis(150)).await;
                self.authenticated_once(method.clone(), path, body).await
            }
            result => result,
        };
        match first {
            Ok(value) => Ok(value),
            Err(failure) if failure.status == StatusCode::UNAUTHORIZED => {
                self.refresh().await?;
                self.authenticated_once(method, path, body)
                    .await
                    .map_err(|failure| LauncherError::Api(failure.message))
            }
            Err(failure) => Err(LauncherError::Api(failure.message)),
        }
    }

    async fn authenticated_once<T, B>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> std::result::Result<T, ApiFailure>
    where
        T: DeserializeOwned,
        B: Serialize + ?Sized,
    {
        let token = self.access_token.as_deref().unwrap_or_default();
        let request = self
            .http
            .request(method, format!("{}{}", self.base_url, path))
            .bearer_auth(token);
        let request = if let Some(body) = body {
            request.json(body)
        } else {
            request.header(reqwest::header::CONTENT_TYPE, "application/json")
        };
        let response = request.send().await.map_err(|error| {
            let retriable_transport =
                error.is_connect() || error.is_timeout() || error.is_request();
            ApiFailure {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                message: transport_error_message(&error),
                retriable_transport,
            }
        })?;
        decode_response(response).await
    }

    async fn refresh(&mut self) -> Result<()> {
        #[derive(Serialize)]
        struct RefreshRequest<'a> {
            refresh_token: &'a str,
        }
        #[derive(Deserialize)]
        struct RefreshResult {
            access_token: String,
            #[serde(default)]
            refresh_token: String,
        }

        let refresh_token = auth::load_refresh_token()?;
        let result: RefreshResult = self
            .public_request(
                Method::POST,
                "/api/v1/auth/refresh",
                Some(&RefreshRequest {
                    refresh_token: &refresh_token,
                }),
            )
            .await?;
        if result.access_token.trim().is_empty() {
            return Err(LauncherError::Api(
                "auth refresh returned an invalid token response".to_string(),
            ));
        }
        if !result.refresh_token.trim().is_empty() {
            auth::save_refresh_token(&result.refresh_token)?;
        }
        auth::save_session(
            &result.access_token,
            if result.refresh_token.is_empty() {
                &refresh_token
            } else {
                &result.refresh_token
            },
        )?;
        self.access_token = Some(result.access_token);
        Ok(())
    }
}

fn normalize_launcher_auth_url(value: &str, state: &str) -> Result<String> {
    let parsed = url::Url::parse(value)?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("www.string.ink")
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(LauncherError::Api(
            "launcher auth URL is not the String AI production login".to_string(),
        ));
    }
    let expected = format!("/launcher/auth/authorize?state={state}");
    let pairs = parsed
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    if parsed.path() == "/login"
        && pairs.len() == 1
        && pairs[0].0 == "redirect"
        && pairs[0].1 == expected
    {
        return Ok(parsed.to_string());
    }
    if parsed.path() == "/launcher/auth/authorize"
        && pairs.len() == 1
        && pairs[0].0 == "state"
        && pairs[0].1 == state
    {
        let mut login = url::Url::parse("https://www.string.ink/login")?;
        login.query_pairs_mut().append_pair("redirect", &expected);
        return Ok(login.into());
    }
    Err(LauncherError::Api(
        "launcher auth URL contains an invalid redirect".to_string(),
    ))
}

async fn decode_response<T: DeserializeOwned>(
    response: reqwest::Response,
) -> std::result::Result<T, ApiFailure> {
    let status = response.status();
    let text = response.text().await.map_err(|error| ApiFailure {
        status,
        message: transport_error_message(&error),
        retriable_transport: false,
    })?;
    let envelope: ApiEnvelope = serde_json::from_str(&text).map_err(|error| ApiFailure {
        status,
        message: format!("invalid launcher API response ({status}): {error}"),
        retriable_transport: false,
    })?;
    if !status.is_success() || !envelope.success() {
        return Err(ApiFailure {
            status,
            message: envelope.error_message(),
            retriable_transport: false,
        });
    }
    serde_json::from_value(envelope.data).map_err(|error| ApiFailure {
        status,
        message: format!("decode launcher API data failed: {error}"),
        retriable_transport: false,
    })
}

fn http_client() -> Result<reqwest::Client> {
    static CLIENT: OnceLock<std::result::Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .pool_idle_timeout(Duration::from_secs(20))
                .tcp_keepalive(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .user_agent("String-AI-Launcher/0.1")
                .build()
                .map_err(|error| error.to_string())
        })
        .clone()
        .map_err(LauncherError::Http)
}

const PUBLIC_TRANSPORT_RETRIES: u32 = 2;

fn is_retriable_transport(error: &reqwest::Error) -> bool {
    error.is_connect() || error.is_timeout() || error.is_request()
}

fn transport_error_message(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "StringInk request timed out; please check the network and try again".to_string();
    }
    if error.is_connect() {
        return "Unable to connect to StringInk; please check the network and try again"
            .to_string();
    }
    crate::error::describe_reqwest_error(error)
}

fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

fn architecture_name() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn existing_key_request_always_sends_selected_id_and_never_creates_or_rotates() {
        for (status, body) in [
            (
                200,
                r#"{"code":0,"data":{"api_key":{"id":9,"status":"active","secret":"test-secret","secret_returned":true,"routing":{"status":"not_configured"}}}}"#,
            ),
            (403, r#"{"code":"FORBIDDEN","message":"denied"}"#),
            (404, r#"{"code":"API_KEY_NOT_FOUND","message":"missing"}"#),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                loop {
                    let mut buffer = [0; 2048];
                    let n = stream.read(&mut buffer).await.unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buffer[..n]);
                    if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                        let length: usize = header
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:").map(str::trim))
                            .unwrap()
                            .parse()
                            .unwrap();
                        if bytes.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let reply = format!(
                    "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).await.unwrap();
                String::from_utf8(bytes).unwrap()
            });
            let mut client = LauncherApiClient {
                http: reqwest::Client::builder().no_proxy().build().unwrap(),
                base_url: format!("http://{address}"),
                access_token: Some("test-session".into()),
            };
            let result = client.existing_api_key(9).await;
            assert_eq!(result.is_ok(), status == 200);
            let request = server.await.unwrap();
            assert!(request.starts_with("POST /api/v1/launcher/api-key/ensure HTTP/1.1"));
            let sent: Value =
                serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(sent, serde_json::json!({"key_id":9}));
        }
    }

    #[tokio::test]
    async fn auth_start_retries_when_the_first_connection_is_dropped() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            // First connection: read the request, then hang up without replying,
            // like a keep-alive connection closed by the edge or a slot cutover.
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0; 4096];
            let _ = stream.read(&mut buffer).await.unwrap();
            drop(stream);
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut buffer).await.unwrap();
            let body = r#"{"code":0,"data":{"auth_url":"https://www.string.ink/launcher/auth/authorize?state=st1","state":"st1"}}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
        });
        let client = LauncherApiClient {
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            base_url: format!("http://{address}"),
            access_token: None,
        };
        let result = client
            .auth_start(&AuthStartRequest {
                client_id: "c".into(),
                redirect_uri: "http://127.0.0.1/cb".into(),
                code_challenge: "x".into(),
                code_challenge_method: "S256".into(),
                device_id: "d".into(),
                platform: "linux".into(),
                app_version: "0".into(),
            })
            .await
            .expect("auth start should succeed after a retry");
        assert_eq!(result.state, "st1");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn transport_errors_include_their_cause() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let error = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{address}/"))
            .send()
            .await
            .unwrap_err();
        let message = crate::error::describe_reqwest_error(&error);
        assert!(message.starts_with("error sending request"), "{message}");
        assert!(message.len() > error.to_string().len(), "{message}");
    }

    #[tokio::test]
    async fn invalid_key_id_is_rejected_before_any_network_request() {
        let mut client = LauncherApiClient::public("http://127.0.0.1:1").unwrap();
        for id in [0, -1] {
            assert!(matches!(
                client.existing_api_key(id).await,
                Err(LauncherError::ClientUnavailable("KEY_NOT_AVAILABLE"))
            ));
        }
    }

    #[tokio::test]
    async fn codex_catalog_uses_selected_key_and_never_accepts_a_generic_or_failed_response() {
        for (status, body, succeeds) in [
            (
                200,
                r#"{"models":[{"slug":"grok-current","visibility":"list","supported_in_api":true,"custom_metadata":{"keep":true}}]}"#,
                true,
            ),
            (200, r#"{"data":[{"id":"gpt-old"}]}"#, false),
            (200, r#"{"models":[]}"#, false),
            (200, "not-json", false),
            (401, r#"{"error":"test-secret"}"#, false),
            (403, r#"{"error":"test-secret"}"#, false),
            (500, r#"{"error":"test-secret"}"#, false),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                loop {
                    let mut buffer = [0; 2048];
                    let n = stream.read(&mut buffer).await.unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buffer[..n]);
                    if bytes.windows(4).any(|part| part == b"\r\n\r\n") {
                        break;
                    }
                }
                stream.write_all(format!(
                    "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()
                ).as_bytes()).await.unwrap();
                String::from_utf8(bytes).unwrap()
            });
            let client = LauncherApiClient {
                http: reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .unwrap(),
                base_url: format!("http://{address}"),
                access_token: Some("not-the-model-key".into()),
            };
            let result = client.codex_models("selected-key").await;
            assert_eq!(result.is_ok(), succeeds);
            match result {
                Ok(catalog) => assert_eq!(catalog.ids(), ["grok-current"]),
                Err(error) => assert!(!error.to_string().contains("test-secret")),
            }
            let request = server.await.unwrap();
            assert!(request.starts_with("GET /v1/models?client_version=0.158.0 HTTP/1.1"));
            assert!(
                request
                    .to_ascii_lowercase()
                    .contains("authorization: bearer selected-key")
            );
            assert!(!request.contains("not-the-model-key"));
        }
    }

    #[test]
    fn envelope_accepts_numeric_and_string_success_codes() {
        for raw in [r#"{"code":0,"data":null}"#, r#"{"code":"0","data":null}"#] {
            let envelope: ApiEnvelope = serde_json::from_str(raw).unwrap();
            assert!(envelope.success());
        }
    }

    #[test]
    fn launcher_auth_url_is_pinned_to_production_login() {
        let state = "las_test";
        assert!(normalize_launcher_auth_url(
            "https://www.string.ink/login?redirect=%2Flauncher%2Fauth%2Fauthorize%3Fstate%3Dlas_test",
            state
        )
        .is_ok());
        assert!(normalize_launcher_auth_url(
            "https://other.example.invalid/login?redirect=%2Flauncher%2Fauth%2Fauthorize%3Fstate%3Dlas_test",
            state
        )
        .is_err());
        assert_eq!(
            normalize_launcher_auth_url(
                "https://www.string.ink/launcher/auth/authorize?state=las_test",
                state
            )
            .unwrap(),
            "https://www.string.ink/login?redirect=%2Flauncher%2Fauth%2Fauthorize%3Fstate%3Dlas_test"
        );
    }
}
