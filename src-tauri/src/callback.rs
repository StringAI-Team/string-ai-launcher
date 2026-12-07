use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tokio::time::{Duration, timeout};

use crate::auth;
use crate::error::{LauncherError, Result};
use crate::types::AuthCallback;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 16;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

pub struct CallbackServer {
    listener: TcpListener,
    address: SocketAddr,
}

impl CallbackServer {
    pub async fn bind() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|error| {
            LauncherError::Other(format!("start login callback listener: {error}"))
        })?;
        let address = listener.local_addr().map_err(|error| {
            LauncherError::Other(format!("read login callback address: {error}"))
        })?;
        Ok(Self { listener, address })
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/auth/callback", self.address.port())
    }

    pub async fn wait(
        self,
        cancel: oneshot::Receiver<()>,
        expected_state: String,
    ) -> Result<AuthCallback> {
        tokio::select! {
            _ = cancel => Err(LauncherError::Other("login cancelled".to_string())),
            result = timeout(Duration::from_secs(300), self.accept(expected_state)) => {
                match result {
                    Ok(result) => result,
                    Err(_) => Err(LauncherError::CallbackTimeout),
                }
            }
        }
    }

    async fn accept(self, expected_state: String) -> Result<AuthCallback> {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept(), if connections.len() < MAX_CONNECTIONS => {
                    let (stream, _) = accepted.map_err(|error| {
                        LauncherError::Other(format!("accept login callback: {error}"))
                    })?;
                    let redirect_uri = self.redirect_uri();
                    let state = expected_state.clone();
                    connections.spawn(async move {
                        timeout(REQUEST_TIMEOUT, read_callback(stream, &redirect_uri, &state)).await
                    });
                }
                completed = connections.join_next(), if !connections.is_empty() => {
                    if let Some(Ok(Ok(Ok(Some(callback))))) = completed {
                        return Ok(callback);
                    }
                }
            }
        }
    }
}

async fn read_callback(
    mut stream: TcpStream,
    redirect_uri: &str,
    expected_state: &str,
) -> Result<Option<AuthCallback>> {
    let mut header = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|error| LauncherError::Other(format!("read login callback: {error}")))?;
        if read == 0 {
            return Ok(None);
        }
        header.extend_from_slice(&chunk[..read]);
        if header.len() > MAX_HEADER_BYTES {
            write_response(&mut stream, 400, "Missing authorization parameters.", false).await?;
            return Ok(None);
        }
        if header.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
            break;
        }
    }
    let request = String::from_utf8_lossy(&header);
    let parts: Vec<_> = request
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .collect();
    if parts.len() != 3 || parts[0] != "GET" || !matches!(parts[2], "HTTP/1.0" | "HTTP/1.1") {
        write_response(&mut stream, 400, "Missing authorization parameters.", false).await?;
        return Ok(None);
    }
    let target = parts[1];
    if !target.starts_with("/auth/callback?") {
        write_response(&mut stream, 404, "Not found", false).await?;
        return Ok(None);
    }
    let raw = format!("{redirect_uri}{}", &target["/auth/callback".len()..]);
    match auth::parse_callback(&raw) {
        Ok(callback)
            if !callback.code.trim().is_empty()
                && !expected_state.is_empty()
                && callback.state == expected_state =>
        {
            // A closed browser tab must not discard an already received callback.
            let _ = write_response(
                &mut stream,
                200,
                "Login succeeded. You can close this page and return to String AI Launcher.",
                true,
            )
            .await;
            Ok(Some(callback))
        }
        _ => {
            write_response(&mut stream, 400, "Missing authorization parameters.", false).await?;
            Ok(None)
        }
    }
}

async fn write_response(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    message: &str,
    ok: bool,
) -> Result<()> {
    let title = if ok {
        "Login succeeded"
    } else {
        "Login failed"
    };
    let color = if ok { "#16a34a" } else { "#dc2626" };
    let mark = if ok { "&#10003;" } else { "!" };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{title}</title><style>body{{font-family:system-ui,sans-serif;background:#f6f5f2;display:grid;place-items:center;min-height:100vh;margin:0}}main{{background:#fff;border:1px solid #e5e7eb;border-radius:12px;padding:28px 32px;max-width:380px;text-align:center}}i{{width:44px;height:44px;border-radius:50%;display:grid;place-items:center;color:#fff;font-style:normal;font-size:22px;margin:0 auto 14px;background:{color}}}h1{{font-size:18px}}p{{color:#6b7280;font-size:14px}}</style></head><body><main><i>{mark}</i><h1>{title}</h1><p>{message}</p></main></body></html>"
    );
    let reason = if status == 200 {
        "OK"
    } else if status == 404 {
        "Not Found"
    } else {
        "Bad Request"
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .await
        .map_err(|error| LauncherError::Other(format!("write login callback response: {error}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpStream;

    #[tokio::test]
    async fn idle_connection_does_not_block_browser_callback() {
        let server = CallbackServer::bind().await.unwrap();
        let address = server.address;
        let (_cancel, cancel_rx) = oneshot::channel();
        let idle = TcpStream::connect(address).await.unwrap();
        let task = tokio::spawn(server.wait(cancel_rx, "test-state".to_string()));
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser.write_all(
            b"GET /auth/callback?code=test-code&state=test-state HTTP/1.1\r\nHost: localhost\r\n\r\n",
        ).await.unwrap();
        let result = timeout(Duration::from_secs(1), task).await;
        drop(idle);
        let callback = result
            .expect("idle connection blocked the real callback")
            .unwrap()
            .unwrap();
        assert_eq!(callback.code, "test-code");
        assert_eq!(callback.state, "test-state");
    }

    #[tokio::test]
    async fn callback_waits_for_the_complete_http_request() {
        let server = CallbackServer::bind().await.unwrap();
        let address = server.address;
        let (_cancel, cancel_rx) = oneshot::channel();
        let task = tokio::spawn(server.wait(cancel_rx, "test-state".to_string()));
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser
            .write_all(b"GET /auth/callback?code=test-code&state=test-")
            .await
            .unwrap();
        let mut response = [0; 1];
        assert!(
            timeout(Duration::from_millis(100), browser.read(&mut response))
                .await
                .is_err(),
            "responded before the browser finished sending the request",
        );
        browser
            .write_all(b"state HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let callback = timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(callback.state, "test-state");
    }

    #[tokio::test]
    async fn invalid_or_disconnected_requests_do_not_end_login() {
        let server = CallbackServer::bind().await.unwrap();
        let address = server.address;
        let (_cancel, cancel_rx) = oneshot::channel();
        let task = tokio::spawn(server.wait(cancel_rx, "test-state".to_string()));
        drop(TcpStream::connect(address).await.unwrap());
        for (target, status) in [
            ("GET /favicon.ico HTTP/1.1\r\n\r\n", 404),
            (
                "POST /auth/callback?code=code&state=test-state HTTP/1.1\r\n\r\n",
                400,
            ),
            (
                "GET /auth/callback?code=code&state=another-login HTTP/1.1\r\n\r\n",
                400,
            ),
            ("GET /auth/callback?state=test-state HTTP/1.1\r\n\r\n", 400),
        ] {
            let mut browser = TcpStream::connect(address).await.unwrap();
            browser.write_all(target.as_bytes()).await.unwrap();
            let mut response = String::new();
            timeout(
                Duration::from_secs(1),
                browser.read_to_string(&mut response),
            )
            .await
            .unwrap()
            .unwrap();
            assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
        }
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser
            .write_all(b"GET /auth/callback?code=valid-code&state=test-state HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let callback = timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(callback.code, "valid-code");
    }

    #[tokio::test]
    async fn oversized_headers_are_rejected_without_ending_login() {
        let server = CallbackServer::bind().await.unwrap();
        let address = server.address;
        let (_cancel, cancel_rx) = oneshot::channel();
        let task = tokio::spawn(server.wait(cancel_rx, "test-state".to_string()));
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser
            .write_all(&vec![b'x'; MAX_HEADER_BYTES + 1])
            .await
            .unwrap();
        let mut response = String::new();
        timeout(
            Duration::from_secs(1),
            browser.read_to_string(&mut response),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(response.starts_with("HTTP/1.1 400"));
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser
            .write_all(b"GET /auth/callback?code=valid-code&state=test-state HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        assert!(
            timeout(Duration::from_secs(1), task)
                .await
                .unwrap()
                .unwrap()
                .is_ok()
        );
    }

    #[tokio::test]
    async fn cancelling_login_closes_idle_connections_and_listener() {
        let server = CallbackServer::bind().await.unwrap();
        let address = server.address;
        let (cancel, cancel_rx) = oneshot::channel();
        let task = tokio::spawn(server.wait(cancel_rx, "test-state".to_string()));
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser.write_all(b"GET ").await.unwrap();
        cancel.send(()).unwrap();
        let result = timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(result, Err(LauncherError::Other(message)) if message == "login cancelled")
        );
        let mut byte = [0];
        let read = timeout(Duration::from_secs(1), browser.read(&mut byte))
            .await
            .unwrap();
        assert!(matches!(read, Ok(0) | Err(_)));
        assert!(TcpStream::connect(address).await.is_err());
    }

    #[tokio::test]
    async fn timed_out_connections_release_capacity_for_a_valid_callback() {
        let server = CallbackServer::bind().await.unwrap();
        let address = server.address;
        let (_cancel, cancel_rx) = oneshot::channel();
        let task = tokio::spawn(server.wait(cancel_rx, "test-state".to_string()));
        let mut idle = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            idle.push(TcpStream::connect(address).await.unwrap());
        }
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser
            .write_all(b"GET /auth/callback?code=valid-code&state=test-state HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let callback = timeout(REQUEST_TIMEOUT + Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(callback.code, "valid-code");
        drop(idle);
    }
}
