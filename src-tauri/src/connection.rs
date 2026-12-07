use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{LauncherError, Result};

// Reasoning and visible output share this budget; 32 tokens can end before any text.
const PROBE_MAX_OUTPUT_TOKENS: u32 = 1024;

static ACTIVE_TEST: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub struct ConnectionConfig {
    pub base_url: String,
    pub api_key: String,
    pub protocol: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionResult {
    pub model: String,
    pub latency_ms: u128,
}

fn failure(code: &'static str) -> LauncherError {
    LauncherError::Connection(code)
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure("CONNECTION_NETWORK"))
}

async fn payload(response: reqwest::Response) -> Result<Value> {
    let status = response.status();
    if !status.is_success() {
        return Err(failure(match status.as_u16() {
            401 => "CONNECTION_AUTH",
            402 => "CONNECTION_BALANCE",
            403 => "CONNECTION_PERMISSION",
            429 => "CONNECTION_LIMIT",
            _ => "CONNECTION_GATEWAY",
        }));
    }
    // Never forward gateway error bodies, credentials or model text to the renderer.
    response
        .json()
        .await
        .map_err(|_| failure("CONNECTION_RESPONSE"))
}

pub async fn models(config: &ConnectionConfig) -> Result<Vec<String>> {
    let response = client()?
        .get(format!("{}/models", config.base_url))
        .bearer_auth(&config.api_key)
        .send()
        .await
        .map_err(|_| failure("CONNECTION_NETWORK"))?;
    let body = payload(response).await?;
    let data = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| failure("CONNECTION_RESPONSE"))?;
    let mut ids: Vec<String> = data
        .iter()
        .filter_map(|entry| entry.get("id")?.as_str())
        .filter(|id| !id.trim().is_empty())
        .map(str::to_owned)
        .collect();
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Err(failure("CONNECTION_NO_MODELS"));
    }
    Ok(ids)
}

fn request_body(protocol: &str, model: &str) -> (&'static str, Value) {
    match protocol {
        "messages" => (
            "messages",
            json!({"model":model,"max_tokens":PROBE_MAX_OUTPUT_TOKENS,"stream":false,"messages":[{"role":"user","content":"hi"}]}),
        ),
        "chat_completions" => (
            "chat/completions",
            json!({"model":model,"max_tokens":PROBE_MAX_OUTPUT_TOKENS,"stream":false,"messages":[{"role":"user","content":"hi"}]}),
        ),
        _ => (
            "responses",
            json!({"model":model,"input":"hi","max_output_tokens":PROBE_MAX_OUTPUT_TOKENS,"stream":false,"store":false}),
        ),
    }
}

fn output_truncated(protocol: &str, body: &Value) -> bool {
    match protocol {
        "messages" => body["stop_reason"] == "max_tokens",
        "chat_completions" => body["choices"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["finish_reason"] == "length")),
        _ => {
            body["status"] == "incomplete"
                && body["incomplete_details"]["reason"] == "max_output_tokens"
        }
    }
}

fn valid_reply(protocol: &str, body: &Value) -> bool {
    if output_truncated(protocol, body) {
        return false;
    }
    if body.get("error").is_some_and(|value| !value.is_null()) {
        return false;
    }
    match protocol {
        "messages" => {
            body["type"] == "message"
                && body["content"].as_array().is_some_and(|items| {
                    items.iter().any(|item| {
                        item["type"] == "text"
                            && item["text"]
                                .as_str()
                                .is_some_and(|text| !text.trim().is_empty())
                    })
                })
        }
        "chat_completions" => body["choices"].as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item["message"]["content"]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty())
            })
        }),
        _ => {
            body["status"] == "completed"
                && body["output"].as_array().is_some_and(|items| {
                    items
                        .iter()
                        .filter_map(|item| item["content"].as_array())
                        .flatten()
                        .any(|item| {
                            item["type"] == "output_text"
                                && item["text"]
                                    .as_str()
                                    .is_some_and(|text| !text.trim().is_empty())
                        })
                })
        }
    }
}

pub async fn test(config: &ConnectionConfig, model: &str) -> Result<ConnectionResult> {
    let _permit = ACTIVE_TEST
        .try_acquire()
        .map_err(|_| failure("CONNECTION_BUSY"))?;
    if model.trim().is_empty() || model.len() > 256 {
        return Err(failure("CONNECTION_NO_MODELS"));
    }
    let (path, body) = request_body(config.protocol, model);
    let started = Instant::now();
    let mut request = client()?
        .post(format!("{}/{path}", config.base_url))
        .bearer_auth(&config.api_key)
        .json(&body);
    if config.protocol == "messages" {
        request = request.header("anthropic-version", "2023-06-01");
    }
    let response = request
        .send()
        .await
        .map_err(|_| failure("CONNECTION_NETWORK"))?;
    let body = payload(response).await?;
    if output_truncated(config.protocol, &body) {
        return Err(failure("CONNECTION_OUTPUT_LIMIT"));
    }
    if !valid_reply(config.protocol, &body) {
        return Err(failure("CONNECTION_RESPONSE"));
    }
    Ok(ConnectionResult {
        model: model.to_string(),
        latency_ms: started.elapsed().as_millis(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn serve(
        status: u16,
        body: &str,
        extra_headers: &str,
    ) -> (ConnectionConfig, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let reply = format!(
            "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n{body}",
            body.len()
        );
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            loop {
                let mut buffer = [0; 4096];
                let count = stream.read(&mut buffer).await.unwrap();
                if count == 0 {
                    break;
                }
                bytes.extend_from_slice(&buffer[..count]);
                if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                    let length = header
                        .lines()
                        .find_map(|line| {
                            line.strip_prefix("content-length:")
                                .and_then(|n| n.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if bytes.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            stream.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8(bytes).unwrap()
        });
        (
            ConnectionConfig {
                base_url: format!("http://{address}/v1"),
                api_key: "test-secret".into(),
                protocol: "responses",
            },
            task,
        )
    }

    #[tokio::test]
    async fn http_probe_checks_wire_requests_failures_and_redirects() {
        for (protocol, path, body) in [
            (
                "responses",
                "responses",
                json!({"status":"completed","output":[{"content":[{"type":"output_text","text":"hello"}]}]}),
            ),
            (
                "messages",
                "messages",
                json!({"type":"message","content":[{"type":"text","text":"hello"}]}),
            ),
            (
                "chat_completions",
                "chat/completions",
                json!({"choices":[{"message":{"content":"hello"}}]}),
            ),
        ] {
            let (mut config, server) = serve(200, &body.to_string(), "").await;
            config.protocol = protocol;
            let result = test(&config, "model-a").await.unwrap();
            assert_eq!(result.model, "model-a");
            assert!(
                !serde_json::to_string(&result)
                    .unwrap()
                    .contains("test-secret")
            );
            let request = server.await.unwrap();
            assert!(request.starts_with(&format!("POST /v1/{path} HTTP/1.1")));
            assert!(
                request
                    .to_lowercase()
                    .contains("authorization: bearer test-secret")
            );
            if protocol == "messages" {
                assert!(
                    request
                        .to_lowercase()
                        .contains("anthropic-version: 2023-06-01")
                );
            }
            let sent: Value =
                serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(sent["model"], "model-a");
            assert_eq!(
                if protocol == "responses" {
                    &sent["input"]
                } else {
                    &sent["messages"][0]["content"]
                },
                "hi"
            );
        }
        for (status, expected) in [
            (401, "CONNECTION_AUTH"),
            (402, "CONNECTION_BALANCE"),
            (403, "CONNECTION_PERMISSION"),
            (429, "CONNECTION_LIMIT"),
            (500, "CONNECTION_GATEWAY"),
            (302, "CONNECTION_GATEWAY"),
            (200, "CONNECTION_RESPONSE"),
        ] {
            let (config, server) = serve(
                status,
                "{\"error\":\"test-secret\"}",
                "Location: http://127.0.0.1:1/never-follow\r\n",
            )
            .await;
            let error = match test(&config, "model-a").await {
                Ok(_) => panic!("unexpected success"),
                Err(error) => error,
            };
            assert!(matches!(error, LauncherError::Connection(code) if code == expected));
            assert!(!error.to_string().contains("test-secret"));
            server.await.unwrap();
        }
        for (protocol, body) in [
            (
                "responses",
                json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}),
            ),
            (
                "chat_completions",
                json!({"choices":[{"finish_reason":"length","message":{"content":""}}]}),
            ),
            (
                "messages",
                json!({"type":"message","stop_reason":"max_tokens","content":[]}),
            ),
        ] {
            let (mut config, server) = serve(200, &body.to_string(), "").await;
            config.protocol = protocol;
            assert!(matches!(
                test(&config, "model-a").await,
                Err(LauncherError::Connection("CONNECTION_OUTPUT_LIMIT"))
            ));
            server.await.unwrap();
        }
        let permit = ACTIVE_TEST.try_acquire().unwrap();
        let config = ConnectionConfig {
            base_url: "http://127.0.0.1:1/v1".into(),
            api_key: "never-send".into(),
            protocol: "responses",
        };
        assert!(matches!(
            test(&config, "model-a").await,
            Err(LauncherError::Connection("CONNECTION_BUSY"))
        ));
        drop(permit);
    }

    #[tokio::test]
    async fn model_discovery_is_read_only_and_rejects_empty_lists() {
        let (config, server) = serve(
            200,
            r#"{"data":[{"id":"model-b"},{"id":"model-a"},{"id":"model-a"}]}"#,
            "",
        )
        .await;
        assert_eq!(models(&config).await.unwrap(), ["model-a", "model-b"]);
        assert!(server.await.unwrap().starts_with("GET /v1/models HTTP/1.1"));
        let (config, server) = serve(200, r#"{"data":[]}"#, "").await;
        assert!(matches!(
            models(&config).await,
            Err(LauncherError::Connection("CONNECTION_NO_MODELS"))
        ));
        server.await.unwrap();
    }

    #[test]
    fn probes_use_the_client_protocol_and_only_hi() {
        for (protocol, path) in [
            ("responses", "responses"),
            ("chat_completions", "chat/completions"),
            ("messages", "messages"),
        ] {
            let (actual, body) = request_body(protocol, "test-model");
            assert_eq!(actual, path);
            assert_eq!(body["stream"], false);
            assert_eq!(body["model"], "test-model");
            assert_eq!(
                body[if protocol == "responses" {
                    "max_output_tokens"
                } else {
                    "max_tokens"
                }],
                1024
            );
            assert!(!body.to_string().contains("api_key"));
            assert_eq!(
                if protocol == "responses" {
                    &body["input"]
                } else {
                    &body["messages"][0]["content"]
                },
                "hi"
            );
        }
    }

    #[test]
    fn exhausted_reasoning_budget_is_not_a_successful_reply() {
        for (protocol, body) in [
            (
                "responses",
                json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"output":[{"type":"reasoning"}]}),
            ),
            (
                "chat_completions",
                json!({"choices":[{"finish_reason":"length","message":{"content":"","reasoning_content":"thinking"}}]}),
            ),
            (
                "messages",
                json!({"type":"message","stop_reason":"max_tokens","content":[{"type":"text","text":"partial"}]}),
            ),
        ] {
            assert!(output_truncated(protocol, &body));
            assert!(!valid_reply(protocol, &body));
        }
    }

    #[test]
    fn empty_incomplete_or_error_payloads_are_not_success() {
        for protocol in ["responses", "chat_completions", "messages"] {
            assert!(!valid_reply(protocol, &json!({})));
            assert!(!valid_reply(
                protocol,
                &json!({"error":{"message":"secret"}})
            ));
        }
        let mut response = json!({"status":"completed","output":[{"content":[{"type":"output_text","text":"hello"}]}]});
        assert!(valid_reply("responses", &response));
        response["status"] = json!("incomplete");
        assert!(!valid_reply("responses", &response));
        assert!(valid_reply(
            "messages",
            &json!({"type":"message","content":[{"type":"text","text":"hello"}]})
        ));
        assert!(valid_reply(
            "chat_completions",
            &json!({"choices":[{"message":{"content":"hello"}}]})
        ));
    }
}
