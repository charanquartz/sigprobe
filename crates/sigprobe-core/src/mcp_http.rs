//! Stateless MCP `2026-07-28` Streamable HTTP transport (`POST /mcp`, `OPTIONS /mcp`, `GET /health`).
//!
//! Built directly on `std::net::TcpListener` with zero external async/HTTP crate dependencies:
//! - Enforces `Origin` validation (HTTP `403 Forbidden`) to prevent DNS rebinding attacks.
//! - Validates `MCP-Protocol-Version` header and returns JSON-RPC `-32022` on mismatch.
//! - Supports direct `application/json` replies and request-scoped `text/event-stream` SSE
//!   (streaming `notifications/progress` events before the final JSON-RPC response).
//! - Completely stateless: issues no `Mcp-Session-Id` and rejects standalone `GET /mcp` with `405`.

use crate::mcp::{
    MCP_ERR_UNSUPPORTED_VERSION, MCP_PROTOCOL_VERSION, McpServer, SUPPORTED_PROTOCOL_VERSIONS,
};
use serde_json::json;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct McpHttpConfig {
    pub bind: String,
    pub allowed_origins: Vec<String>,
    pub auth_token: Option<String>,
}

impl Default for McpHttpConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8787".into(),
            allowed_origins: Vec::new(),
            auth_token: None,
        }
    }
}

pub struct McpHttpHandle {
    stop: Arc<AtomicBool>,
    pub local_addr: SocketAddr,
    thread: Option<thread::JoinHandle<()>>,
}

impl McpHttpHandle {
    pub fn endpoint_url(&self) -> String {
        format!("http://{}/mcp", self.local_addr)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Poke the listener briefly so accept() wakes promptly.
        let _ = TcpStream::connect_timeout(&self.local_addr, Duration::from_millis(80));
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for McpHttpHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts a stateless MCP `2026-07-28` Streamable HTTP server on a background thread.
pub fn spawn_mcp_http_server(
    server: Arc<Mutex<McpServer>>,
    cfg: McpHttpConfig,
) -> io::Result<McpHttpHandle> {
    let listener = TcpListener::bind(&cfg.bind)?;
    listener.set_nonblocking(false)?;
    let local_addr = listener.local_addr()?;
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);

    let thread = thread::spawn(move || {
        for incoming in listener.incoming() {
            if stop_bg.load(Ordering::SeqCst) {
                break;
            }
            let Ok(stream) = incoming else {
                continue;
            };
            if stop_bg.load(Ordering::SeqCst) {
                break;
            }
            let srv = Arc::clone(&server);
            let cfg_c = cfg.clone();
            thread::spawn(move || {
                let _ = handle_connection(stream, srv, &cfg_c);
            });
        }
    });

    Ok(McpHttpHandle {
        stop,
        local_addr,
        thread: Some(thread),
    })
}

/// Blocking runner used by `sigprobe-cli mcp-http`.
pub fn run_mcp_http_blocking(server: Arc<Mutex<McpServer>>, cfg: McpHttpConfig) -> io::Result<()> {
    let listener = TcpListener::bind(&cfg.bind)?;
    let addr = listener.local_addr()?;
    let mode_lbl = server
        .lock()
        .map(|s| format!("{} (allow_writes={})", s.mode().label(), s.allow_writes()))
        .unwrap_or_else(|_| "unknown".into());
    eprintln!(
        "sigprobe MCP Streamable HTTP ready at http://{addr}/mcp (protocol={MCP_PROTOCOL_VERSION}, mode={mode_lbl})"
    );
    for incoming in listener.incoming() {
        let Ok(stream) = incoming else {
            continue;
        };
        let srv = Arc::clone(&server);
        let cfg_c = cfg.clone();
        thread::spawn(move || {
            let _ = handle_connection(stream, srv, &cfg_c);
        });
    }
    Ok(())
}

fn origin_allowed(origin: Option<&str>, extra: &[String]) -> bool {
    let Some(raw) = origin else {
        // Non-browser CLI/agent clients omit Origin.
        return true;
    };
    let lower = raw.trim().to_ascii_lowercase();
    if extra.iter().any(|e| e.trim().eq_ignore_ascii_case(&lower)) {
        return true;
    }
    let host_part = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
        .unwrap_or("");
    let host = host_part.split('/').next().unwrap_or("");
    let hostname = if let Some(after) = host.strip_prefix('[') {
        after.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(hostname, "127.0.0.1" | "localhost" | "::1")
}

fn handle_connection(
    mut stream: TcpStream,
    server: Arc<Mutex<McpServer>>,
    cfg: &McpHttpConfig,
) -> io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let (method, path, headers, body) = match read_http_request(&mut stream) {
        Ok(Some(req)) => req,
        _ => return Ok(()),
    };

    let origin = headers.get("origin").map(String::as_str);
    if !origin_allowed(origin, &cfg.allowed_origins) {
        return write_http_response(
            &mut stream,
            403,
            "Forbidden",
            "application/json",
            None,
            &json!({ "error": "Invalid or disallowed Origin header" }).to_string(),
        );
    }
    let cors_origin = origin;

    if method == "OPTIONS" && path == "/mcp" {
        return write_options_response(&mut stream, cors_origin);
    }

    if method == "GET" && path == "/health" {
        let info = server
            .lock()
            .map(|s| {
                json!({
                    "ok": true,
                    "protocol": MCP_PROTOCOL_VERSION,
                    "supportedVersions": SUPPORTED_PROTOCOL_VERSIONS,
                    "mode": s.mode().label(),
                    "allow_writes": s.allow_writes(),
                    "tasks": s.list_tasks().len()
                })
            })
            .unwrap_or_else(|_| json!({ "ok": false }));
        return write_http_response(
            &mut stream,
            200,
            "OK",
            "application/json",
            cors_origin,
            &info.to_string(),
        );
    }

    if path != "/mcp" {
        return write_http_response(
            &mut stream,
            404,
            "Not Found",
            "application/json",
            cors_origin,
            &json!({ "error": "Not found; use POST /mcp or GET /health" }).to_string(),
        );
    }

    if method != "POST" {
        // Stateless 2026-07-28 Streamable HTTP removes standalone GET SSE streams.
        return write_http_response(
            &mut stream,
            405,
            "Method Not Allowed",
            "application/json",
            cors_origin,
            &json!({ "error": "Stateless MCP 2026-07-28 accepts POST /mcp only" }).to_string(),
        );
    }

    if let Some(ref expected_tok) = cfg.auth_token {
        let expected = format!("Bearer {expected_tok}");
        let got = headers
            .get("authorization")
            .map(String::as_str)
            .unwrap_or("");
        if got != expected {
            return write_http_response(
                &mut stream,
                401,
                "Unauthorized",
                "application/json",
                cors_origin,
                &json!({ "error": "Missing or invalid Bearer token" }).to_string(),
            );
        }
    }

    if let Some(hdr_ver) = headers.get("mcp-protocol-version").map(String::as_str)
        && !SUPPORTED_PROTOCOL_VERSIONS.contains(&hdr_ver.trim())
    {
        let err = json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": {
                "code": MCP_ERR_UNSUPPORTED_VERSION,
                "message": "Unsupported protocol version",
                "data": {
                    "supported": SUPPORTED_PROTOCOL_VERSIONS,
                    "requested": hdr_ver.trim()
                }
            }
        });
        return write_http_response(
            &mut stream,
            400,
            "Bad Request",
            "application/json",
            cors_origin,
            &err.to_string(),
        );
    }

    let wants_sse = headers
        .get("accept")
        .map(|a| a.to_ascii_lowercase().contains("text/event-stream"))
        .unwrap_or(false);

    let (resp_opt, notes) = {
        let Ok(mut srv) = server.lock() else {
            return write_http_response(
                &mut stream,
                500,
                "Internal Server Error",
                "application/json",
                cors_origin,
                &json!({ "error": "Server lock poisoned" }).to_string(),
            );
        };
        srv.handle_json_rpc_with_notifications(&body)
    };

    let Some(resp_json) = resp_opt else {
        return write_http_response(&mut stream, 202, "Accepted", "text/plain", cors_origin, "");
    };

    if wants_sse && !notes.is_empty() {
        let mut sse = String::new();
        for n in notes {
            sse.push_str("event: message\ndata: ");
            sse.push_str(&n.to_string());
            sse.push_str("\n\n");
        }
        sse.push_str("event: message\ndata: ");
        sse.push_str(&resp_json);
        sse.push_str("\n\n");
        return write_http_response(
            &mut stream,
            200,
            "OK",
            "text/event-stream",
            cors_origin,
            &sse,
        );
    }

    write_http_response(
        &mut stream,
        200,
        "OK",
        "application/json",
        cors_origin,
        &resp_json,
    )
}

#[allow(clippy::type_complexity)]
fn read_http_request(
    stream: &mut TcpStream,
) -> io::Result<Option<(String, String, HashMap<String, String>, String)>> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end;
    loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_double_crlf(&buf) {
            header_end = pos;
            break;
        }
        if buf.len() > 64 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP headers too large",
            ));
        }
    }

    let hdr_bytes = &buf[..header_end];
    let hdr_str = String::from_utf8_lossy(hdr_bytes);
    let mut lines = hdr_str.split("\r\n");
    let Some(req_line) = lines.next() else {
        return Ok(None);
    };
    let mut parts = req_line.split_whitespace();
    let (Some(method), Some(path_raw)) = (parts.next(), parts.next()) else {
        return Ok(None);
    };
    let path = path_raw.split('?').next().unwrap_or(path_raw).to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(2 * 1024 * 1024);

    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    Ok(Some((
        method.to_ascii_uppercase(),
        path,
        headers,
        String::from_utf8_lossy(&body).to_string(),
    )))
}

fn find_double_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn write_options_response(stream: &mut TcpStream, cors_origin: Option<&str>) -> io::Result<()> {
    let allow_origin = cors_origin.unwrap_or("http://127.0.0.1");
    let resp = format!(
        "HTTP/1.1 204 No Content\r\n\
         MCP-Protocol-Version: {MCP_PROTOCOL_VERSION}\r\n\
         Access-Control-Allow-Origin: {allow_origin}\r\n\
         Access-Control-Allow-Methods: POST, OPTIONS, GET\r\n\
         Access-Control-Allow-Headers: Content-Type, Accept, Authorization, MCP-Protocol-Version\r\n\
         Connection: close\r\n\r\n"
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    cors_origin: Option<&str>,
    body: &str,
) -> io::Result<()> {
    let cors_hdr = cors_origin
        .map(|o| format!("Access-Control-Allow-Origin: {o}\r\n"))
        .unwrap_or_default();
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         MCP-Protocol-Version: {MCP_PROTOCOL_VERSION}\r\n\
         {cors_hdr}\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::McpServerOptions;
    use crate::model::{FaultProfile, ProbeConfig};

    fn http_raw(addr: SocketAddr, req: &str) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        s.flush().unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn streamable_http_enforces_origin_403_version_and_sse_progress() {
        let srv = Arc::new(Mutex::new(McpServer::new(
            FaultProfile::SimMultiBoardFleet,
            ProbeConfig::default(),
            McpServerOptions {
                allow_writes: false,
                audit_log_path: None,
                source: "http-test".into(),
            },
        )));
        let mut handle = spawn_mcp_http_server(
            srv,
            McpHttpConfig {
                bind: "127.0.0.1:0".into(),
                allowed_origins: Vec::new(),
                auth_token: None,
            },
        )
        .unwrap();

        // /health returns 2026-07-28
        let health = http_raw(
            handle.local_addr,
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert!(health.starts_with("HTTP/1.1 200 OK"));
        assert!(health.contains("2026-07-28"));

        // Invalid Origin -> 403 Forbidden (DNS rebinding guard)
        let bad_origin = http_raw(
            handle.local_addr,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\nContent-Length: 2\r\n\r\n{}",
        );
        assert!(bad_origin.starts_with("HTTP/1.1 403 Forbidden"));

        // GET /mcp rejected with 405
        let get_mcp = http_raw(
            handle.local_addr,
            "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        );
        assert!(get_mcp.starts_with("HTTP/1.1 405 Method Not Allowed"));

        // Unsupported MCP-Protocol-Version header -> 400 / -32022
        let bad_ver = http_raw(
            handle.local_addr,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nMCP-Protocol-Version: 1999-01-01\r\nContent-Length: 2\r\n\r\n{}",
        );
        assert!(bad_ver.starts_with("HTTP/1.1 400 Bad Request"));
        assert!(bad_ver.contains("-32022"));

        // Valid POST /mcp server/discover
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#;
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nMCP-Protocol-Version: 2026-07-28\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let ok = http_raw(handle.local_addr, &req);
        assert!(ok.starts_with("HTTP/1.1 200 OK"));
        assert!(ok.contains("MCP-Protocol-Version: 2026-07-28"));
        assert!(ok.contains("\"resultType\":\"complete\""));

        // SSE response with progress notifications
        let sse_body = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","progressToken":"tok1"},"name":"sigprobe_soak","arguments":{"cycles":2,"interval_ms":0}}}"#;
        let sse_req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{sse_body}",
            sse_body.len()
        );
        let sse = http_raw(handle.local_addr, &sse_req);
        assert!(sse.contains("Content-Type: text/event-stream"));
        assert!(sse.contains("notifications/progress"));

        handle.stop();
    }
}
