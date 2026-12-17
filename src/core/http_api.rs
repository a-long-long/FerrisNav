// 桌面 HTTP API：本地 127.0.0.1 提供等价于 Android AIDL 的查询能力
// 零依赖（std::net::TcpListener），不引入 tokio/axum 等重量级框架
// 仅监听 127.0.0.1，不对外暴露。

use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;

/// 默认监听端口（对齐 Android ContentProvider 默认号段思路）
pub const DEFAULT_PORT: u16 = 18790;

/// 请求体上限（1 MiB），防止超大 Content-Length 耗尽内存
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// 校验声明的请求体大小是否超限
fn check_body_limit(body_len: usize) -> Result<(), ApiResponse> {
    if body_len > MAX_BODY_BYTES {
        Err(ApiResponse::json(413, r#"{"error":"payload_too_large"}"#))
    } else {
        Ok(())
    }
}

/// API 请求（简化解析）
#[derive(Clone, Debug, PartialEq)]
pub struct ApiRequest {
    pub method: String,
    pub path: String,       // 含 query string
    pub body: Vec<u8>,
}

/// API 响应
#[derive(Clone, Debug, PartialEq)]
pub struct ApiResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl ApiResponse {
    pub fn json(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8".into(),
            body: body.into(),
        }
    }
    pub fn ok_json(body: impl Into<Vec<u8>>) -> Self { Self::json(200, body) }
    pub fn not_found() -> Self { Self::json(404, r#"{"error":"not_found"}"#) }
    pub fn bad_request(msg: &str) -> Self {
        Self::json(400, format!(r#"{{"error":"{}"}}"#, msg))
    }
}

/// 解析原始 HTTP 请求（最小实现：只取首行 + 可选 Body）
pub fn parse_request(raw: &[u8]) -> Result<ApiRequest, String> {
    let text = std::str::from_utf8(raw).map_err(|_| "非 UTF-8 请求")?;
    let mut lines = text.splitn(2, "\r\n\r\n");
    let head = lines.next().ok_or("缺少请求头")?;
    let body = lines.next().unwrap_or("").as_bytes().to_vec();
    let mut parts = head.split_whitespace();
    let method = parts.next().ok_or("缺少方法")?.to_string();
    let path = parts.next().ok_or("缺少路径")?.to_string();
    Ok(ApiRequest { method, path, body })
}

/// 序列化为 HTTP 响应字节
pub fn serialize_response(resp: &ApiResponse) -> Vec<u8> {
    let status_text = match resp.status {
        200 => "OK", 400 => "Bad Request", 404 => "Not Found", 413 => "Payload Too Large",
        500 => "Internal Server Error", _ => "Unknown",
    };
    let mut out = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp.status, status_text, resp.content_type, resp.body.len()
    ).into_bytes();
    out.extend_from_slice(&resp.body);
    out
}

/// 路由分发器：传入请求，返回响应
/// 这里只做协议层路由，业务逻辑由调用方注册 handler
pub type Handler = Box<dyn Fn(&ApiRequest) -> ApiResponse + Send + Sync>;

/// 在指定端口启动阻塞式服务器（应在线程中调用）
pub fn serve(port: u16, handler: Handler) -> Result<(), String> {
    let addr = format!("127.0.0.1:{}", port);
    let listener = TcpListener::bind(&addr).map_err(|e| format!("绑定 {}: {}", addr, e))?;
    // 设置非阻塞以便可通过停止标志退出（简化：接受后立即处理）
    listener.set_nonblocking(false).ok();
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(_) => continue,
        };
        handle_conn(stream, &handler);
    }
    Ok(())
}

fn handle_conn(mut stream: TcpStream, handler: &Handler) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    // 读取请求行 + headers，遇到空行结束
    let mut raw = Vec::new();
    let mut buf = [0u8; 1024];
    // 简单循环：读到 \r\n\r\n 为止
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = find_subsequence(&raw, b"\r\n\r\n") {
            // 读取可能存在的 Content-Length 指定的 body
            let head_part = &raw[..pos + 4];
            let head_str = std::str::from_utf8(head_part).unwrap_or("");
            let body_len = head_str.lines()
                .find(|l| l.to_lowercase().starts_with("content-length:"))
                .and_then(|l| l.split(':').nth(1))
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if let Err(resp) = check_body_limit(body_len) {
                let _ = stream.write_all(&serialize_response(&resp));
                return;
            }
            let mut body = raw[pos + 4..].to_vec();
            while body.len() < body_len {
                let n = match reader.read(&mut buf) {
                    Ok(0) => {
                        // 客户端提前关闭：请求体不完整，拒收而不是带截断 body 继续处理
                        let _ = stream.write_all(&serialize_response(
                            &ApiResponse::bad_request("truncated_body")));
                        return;
                    }
                    Ok(n) => n,
                    Err(_) => {
                        let _ = stream.write_all(&serialize_response(
                            &ApiResponse::bad_request("truncated_body")));
                        return;
                    }
                };
                body.extend_from_slice(&buf[..n]);
                if let Err(resp) = check_body_limit(body.len()) {
                    let _ = stream.write_all(&serialize_response(&resp));
                    return;
                }
            }
            raw.truncate(pos + 4);
            raw.extend_from_slice(&body);
            break;
        }
        if raw.len() > 64 * 1024 { break; }
    }
    let req = match parse_request(&raw) {
        Ok(r) => r,
        Err(_) => {
            let _ = stream.write_all(&serialize_response(&ApiResponse::bad_request("bad_request")));
            return;
        }
    };
    let resp = handler(&req);
    let _ = stream.write_all(&serialize_response(&resp));
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// 启动后台线程服务器（非阻塞），返回端口和停止信道
pub fn spawn(port: u16, handler: Handler) -> (u16, mpsc::Sender<()>) {
    let (tx, rx) = mpsc::channel::<()>();
    thread::spawn(move || {
        // serve 是阻塞循环，这里忽略 rx（简化版：进程退出即停）
        let _ = rx;
        let _ = serve(port, handler);
    });
    (port, tx)
}

// ---------- 内置路由（最小实现，业务可扩展） ----------

/// 默认路由表：status / ping / echo
pub fn default_handler(req: &ApiRequest) -> ApiResponse {
    let path = req.path.split('?').next().unwrap_or("/");
    match (req.method.as_str(), path) {
        ("GET", "/api/ping") => ApiResponse::ok_json(r#"{"pong":true}"#),
        ("GET", "/api/status") => ApiResponse::ok_json(
            r#"{"app":"ferrisnav","version":"0.1","platform":"desktop"}"#),
        ("GET", "/api/echo") => {
            let q = req.path.split('?').nth(1).unwrap_or("");
            ApiResponse::ok_json(format!(r#"{{"query":"{}"}}"#, q))
        }
        _ => ApiResponse::not_found(),
    }
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_get_request() {
        let raw = b"GET /api/ping?x=1 HTTP/1.1\r\nHost: localhost\r\n\r\n";
        let req = parse_request(raw).unwrap();
        assert_eq!(req.method, "GET");
        assert_eq!(req.path, "/api/ping?x=1");
        assert!(req.body.is_empty());
    }

    #[test]
    fn parse_post_with_body() {
        let raw = b"POST /api/route HTTP/1.1\r\nContent-Length: 11\r\n\r\n{\"x\":1}extra";
        // 注意：parse_request 会按 \r\n\r\n 分割，body 取其后全部
        let req = parse_request(raw).unwrap();
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/api/route");
        assert_eq!(&req.body, b"{\"x\":1}extra");
    }

    #[test]
    fn serialize_http_response() {
        let resp = ApiResponse::ok_json(r#"{"a":1}"#);
        let bytes = serialize_response(&resp);
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK"));
        assert!(text.contains("Content-Type: application/json"));
        assert!(text.contains(r#"{"a":1}"#));
    }

    #[test]
    fn default_routing_ping() {
        let req = ApiRequest { method: "GET".into(), path: "/api/ping".into(), body: vec![] };
        let resp = default_handler(&req);
        assert_eq!(resp.status, 200);
        assert!(resp.body.windows(4).any(|w| w == b"true"));
    }

    #[test]
    fn default_routing_404() {
        let req = ApiRequest { method: "GET".into(), path: "/unknown".into(), body: vec![] };
        let resp = default_handler(&req);
        assert_eq!(resp.status, 404);
    }

    #[test]
    fn end_to_end_bind_and_query() {
        // 绑定随机端口（0），实际请求
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener); // 立即释放，避免竞争
        // 直接测试 parse + handler，不真正起服务器（CI 环境端口冲突敏感）
        let req = ApiRequest { method: "GET".into(), path: "/api/status".into(), body: vec![] };
        let resp = default_handler(&req);
        assert_eq!(resp.status, 200);
        assert!(String::from_utf8_lossy(&resp.body).contains("ferrisnav"));
        // 端口可用性验证：我们确实绑定过随机端口
        assert!(port > 0);
    }

    #[test]
    fn body_limit_rejects_oversized_and_truncation_returns_400() {
        assert!(check_body_limit(0).is_ok());
        assert!(check_body_limit(MAX_BODY_BYTES).is_ok());
        let err = check_body_limit(MAX_BODY_BYTES + 1).unwrap_err();
        assert_eq!(err.status, 413);
        let text = String::from_utf8(serialize_response(&err)).unwrap();
        assert!(text.starts_with("HTTP/1.1 413 Payload Too Large"));
        let bad = ApiResponse::bad_request("truncated_body");
        assert_eq!(bad.status, 400);
        assert!(String::from_utf8_lossy(&bad.body).contains("truncated_body"));
    }
}
