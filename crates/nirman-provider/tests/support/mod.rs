//! A minimal HTTP/1.1 server for provider-runtime tests.
//!
//! It records the request line, headers, and body, and replies with whatever the
//! test queued. No test in this file reaches the network.

use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// One recorded request.
#[derive(Debug, Clone, Default)]
pub struct RecordedRequest {
    /// The request line, for example `POST /v1/chat/completions HTTP/1.1`.
    pub request_line: String,
    /// Lowercased header names with their values.
    pub headers: Vec<(String, String)>,
    /// The request body.
    pub body: String,
}

impl RecordedRequest {
    /// A header value by case-insensitive name.
    pub fn header(&self, name: &str) -> Option<String> {
        let lowered = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(header, _)| *header == lowered)
            .map(|(_, value)| value.clone())
    }
}

/// The reply the stub server sends.
#[derive(Debug, Clone)]
pub struct Reply {
    /// HTTP status code.
    pub status: u16,
    /// Extra headers.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: String,
    /// Whether to hold the connection open forever instead of replying.
    pub hang: bool,
    /// Whether to write the status line and headers, then hold the connection
    /// open without finishing the body.
    pub hang_after_headers: bool,
    /// Whether to read the request and then drop the connection without a
    /// response, as a transport failure after the request was sent.
    pub close: bool,
}

impl Reply {
    /// A JSON reply.
    pub fn json(status: u16, body: serde_json::Value) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.to_string(),
            hang: false,
            hang_after_headers: false,
            close: false,
        }
    }

    /// A raw reply.
    pub fn raw(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.to_string(),
            hang: false,
            hang_after_headers: false,
            close: false,
        }
    }

    /// Add a header.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Accept the request and never answer.
    pub fn hang(mut self) -> Self {
        self.hang = true;
        self
    }

    /// Answer with the status line and headers, then never finish the body.
    pub fn hang_after_headers(mut self) -> Self {
        self.hang_after_headers = true;
        self
    }

    /// Read the request, then drop the connection without a response.
    pub fn close_without_response(mut self) -> Self {
        self.close = true;
        self
    }
}

/// A running stub server.
pub struct StubServer {
    /// The port it listens on.
    pub port: u16,
    /// Every request it received, in order.
    pub requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl StubServer {
    /// The base URL the provider profile should use.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    /// The requests received so far.
    pub fn recorded(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("requests mutex").clone()
    }
}

fn parse_request(raw: &str) -> RecordedRequest {
    let mut lines = raw.split("\r\n");
    let request_line = lines.next().unwrap_or_default().to_string();
    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim().to_string();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            headers.push((name, value));
        }
    }
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    let _ = content_length;
    RecordedRequest {
        request_line,
        headers,
        body,
    }
}

/// Starts a stub server that answers every connection with `reply`.
pub async fn start(reply: Reply) -> StubServer {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind stub server");
    let port = listener.local_addr().expect("local addr").port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&requests);
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let reply = reply.clone();
            let recorded = Arc::clone(&recorded);
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 65536];
                let read = match socket.read(&mut buffer).await {
                    Ok(read) => read,
                    Err(_) => return,
                };
                let raw = String::from_utf8_lossy(&buffer[..read]).to_string();
                recorded
                    .lock()
                    .expect("requests mutex")
                    .push(parse_request(&raw));
                if reply.hang {
                    std::future::pending::<()>().await;
                    return;
                }
                if reply.hang_after_headers {
                    let headers = format!(
                        "HTTP/1.1 {} OK\r\ncontent-type: application/json\r\ncontent-length: 4096\r\n\r\n",
                        reply.status
                    );
                    let _ = socket.write_all(headers.as_bytes()).await;
                    let _ = socket.write_all(b"{\"id\":\"partial\"").await;
                    let _ = socket.flush().await;
                    std::future::pending::<()>().await;
                    return;
                }
                if reply.close {
                    let _ = socket.shutdown().await;
                    return;
                }
                let mut headers = String::new();
                for (name, value) in &reply.headers {
                    headers.push_str(&format!("{name}: {value}\r\n"));
                }
                let response = format!(
                    "HTTP/1.1 {} OK\r\n{}content-length: {}\r\nconnection: close\r\n\r\n{}",
                    reply.status,
                    headers,
                    reply.body.len(),
                    reply.body
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.flush().await;
                let _ = socket.shutdown().await;
            });
        }
    });
    StubServer { port, requests }
}
