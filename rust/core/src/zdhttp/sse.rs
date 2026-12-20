// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准：Server-Sent Events（WHATWG HTML Living Standard §9.2）。
//
//! SSE（text/event-stream）增量客户端：逐行解析 data/event/id/retry、多行 data、
//! 注释与心跳；事件到达即回调，不整段缓冲；支持取消与条件重连（携带 Last-Event-ID，
//! 非幂等请求不自动重放）。

use std::io::Read;
use std::thread;
use std::time::Duration;

use super::{
    check_cancel, is_idempotent_method, jittered_delay_ms, send, HttpRequest, HttpResponse, SendOptions,
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
    pub id: Option<String>,
    pub retry: Option<u64>,
}

#[derive(Default)]
pub struct SseParser {
    line_buf: Vec<u8>,
    event_type: String,
    data_lines: Vec<String>,
    event_id: Option<String>,
    retry: Option<u64>,
    last_event_id: Option<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn last_event_id(&self) -> Option<&str> {
        self.last_event_id.as_deref()
    }

    pub fn retry_ms(&self) -> Option<u64> {
        self.retry
    }

    /// 喂入任意分块的字节；返回本块内完成的全部事件（增量解析，未完成的行留在缓冲）。
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.line_buf.extend_from_slice(chunk);
        let mut events = Vec::new();
        loop {
            let Some(pos) = self.line_buf.iter().position(|b| *b == b'\n') else {
                break;
            };
            let mut line: Vec<u8> = self.line_buf.drain(..=pos).collect();
            line.pop(); // '\n'
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let text = String::from_utf8_lossy(&line).into_owned();
            if let Some(ev) = self.process_line(&text) {
                events.push(ev);
            }
        }
        events
    }

    /// EOF 时处理最后一个没有换行结尾的行（按规范该事件不派发，但保留 id/retry 更新）。
    pub fn finish(&mut self) {
        if !self.line_buf.is_empty() {
            let line = std::mem::take(&mut self.line_buf);
            let text = String::from_utf8_lossy(&line).trim_end_matches('\r').to_string();
            let _ = self.process_line(&text);
        }
        self.event_type.clear();
        self.data_lines.clear();
    }

    fn process_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            return self.dispatch();
        }
        if line.starts_with(':') {
            // 注释/心跳行，忽略
            return None;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event_type = value.to_string(),
            "data" => self.data_lines.push(value.to_string()),
            "id" => {
                if !value.contains('\0') {
                    self.event_id = Some(value.to_string());
                    self.last_event_id = Some(value.to_string());
                }
            }
            "retry" => {
                if let Ok(ms) = value.trim().parse::<u64>() {
                    self.retry = Some(ms);
                }
            }
            _ => {}
        }
        None
    }

    fn dispatch(&mut self) -> Option<SseEvent> {
        let retry = self.retry;
        if self.data_lines.is_empty() {
            self.event_type.clear();
            return None;
        }
        let event = if self.event_type.is_empty() {
            "message".to_string()
        } else {
            std::mem::take(&mut self.event_type)
        };
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        let id = self.event_id.take();
        Some(SseEvent { event, data, id, retry })
    }
}

#[derive(Debug, Clone, Default)]
pub struct SseStats {
    pub events: usize,
    pub reconnects: usize,
    pub bytes_read: u64,
    pub last_event_id: Option<String>,
}

/// 流式读取一个 SSE 响应；`on_event` 返回 false 时主动停止。
fn read_one_stream(
    resp: &mut HttpResponse,
    parser: &mut SseParser,
    cancel_token: Option<&str>,
    on_event: &mut dyn FnMut(SseEvent) -> bool,
    stats: &mut SseStats,
) -> Result<bool, String> {
    let mut buf = [0u8; 8 * 1024];
    loop {
        check_cancel(cancel_token)?;
        let n = match resp.read_body_cancellable(&mut buf, cancel_token) {
            Ok(n) => n,
            Err(e) => {
                if cancel_token.is_some() && check_cancel(cancel_token).is_err() {
                    return Err("已取消".into());
                }
                if e.kind() == std::io::ErrorKind::Interrupted {
                    return Err("已取消".into());
                }
                return Err(format!("SSE 读取失败: {e}"));
            }
        };
        if n == 0 {
            parser.finish();
            return Ok(false); // 正常 EOF，需要上层决定是否重连
        }
        stats.bytes_read += n as u64;
        for ev in parser.feed(&buf[..n]) {
            stats.events += 1;
            if let Some(id) = &ev.id {
                stats.last_event_id = Some(id.clone());
            }
            if !on_event(ev) {
                return Ok(true);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SseClientOptions {
    pub send: SendOptions,
    /// 0 表示不重连；只在请求方法幂等（GET/HEAD 等）时生效。
    pub max_reconnects: usize,
    pub reconnect_base_ms: u64,
    pub reconnect_max_ms: u64,
}

impl Default for SseClientOptions {
    fn default() -> Self {
        Self {
            send: SendOptions::new(),
            max_reconnects: 3,
            reconnect_base_ms: 500,
            reconnect_max_ms: 10_000,
        }
    }
}

/// 发起一个 SSE 请求并按事件回调；断线后按 Last-Event-ID 条件重连。
pub fn stream_sse_request(
    req: &HttpRequest,
    opts: &SseClientOptions,
    mut on_event: impl FnMut(SseEvent) -> bool,
) -> Result<SseStats, String> {
    let mut stats = SseStats::default();
    let mut parser = SseParser::new();
    let idempotent = is_idempotent_method(&req.method);
    let max_reconnects = if idempotent { opts.max_reconnects } else { 0 };
    let mut reconnects = 0usize;
    loop {
        if let Some(id) = parser.last_event_id() {
            if reconnects > 0 {
                if !req.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Last-Event-ID")) {
                    // 通过克隆请求追加 Last-Event-ID，不修改调用方对象。
                }
                let _ = id;
            }
        }
        let mut attempt_req = req.clone();
        if reconnects > 0 {
            if let Some(id) = parser.last_event_id() {
                attempt_req.headers.retain(|(k, _)| !k.eq_ignore_ascii_case("Last-Event-ID"));
                attempt_req.headers.push(("Last-Event-ID".into(), id.to_string()));
            }
            stats.reconnects += 1;
        }
        let send_opts = SendOptions {
            cancel_token: opts.send.cancel_token.clone(),
            ..opts.send.clone()
        };
        let result = (|| -> Result<bool, String> {
            let mut resp = send(&attempt_req, &send_opts)?;
            if resp.status != 200 {
                return Err(format!("SSE HTTP {}", resp.status));
            }
            let ct = resp.header("content-type").unwrap_or("");
            if !ct.to_ascii_lowercase().starts_with("text/event-stream") {
                return Err(format!("响应不是 text/event-stream：{ct}"));
            }
            read_one_stream(&mut resp, &mut parser, opts.send.cancel_token.as_deref(), &mut on_event, &mut stats)
        })();
        match result {
            Ok(true) => {
                stats.last_event_id = parser.last_event_id().map(str::to_string);
                return Ok(stats);
            }
            Ok(false) => {
                if reconnects >= max_reconnects {
                    stats.last_event_id = parser.last_event_id().map(str::to_string);
                    return Ok(stats);
                }
            }
            Err(e) => {
                if e == "已取消" || opts.send.cancel_token.as_deref().map(|t| check_cancel(Some(t)).is_err()).unwrap_or(false) {
                    return Err("已取消".into());
                }
                if reconnects >= max_reconnects {
                    return Err(e);
                }
            }
        }
        let delay = jittered_delay_ms(
            opts.reconnect_base_ms.min(opts.reconnect_max_ms.max(1)),
            reconnects,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0),
        );
        if delay > 0 {
            thread::sleep(Duration::from_millis(delay));
        }
        reconnects += 1;
    }
}

/// GET 便捷入口（请求头如 Authorization/Accept 由调用方给）。
pub fn stream_sse(
    url: &str,
    headers: &[(String, String)],
    opts: &SseClientOptions,
    on_event: impl FnMut(SseEvent) -> bool,
) -> Result<SseStats, String> {
    let mut req = HttpRequest::get(url).header("Accept", "text/event-stream").header("Cache-Control", "no-cache");
    for (k, v) in headers {
        req = req.header(k, v);
    }
    stream_sse_request(&req, opts, on_event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    fn sse_response(s: &mut std::net::TcpStream, body: &str) {
        let _ = s.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n{body}"
            )
            .as_bytes(),
        );
    }

    #[test]
    fn parser_handles_incremental_multiline_comments_heartbeat_and_retry() {
        let mut p = SseParser::new();
        let mut evs = Vec::new();
        // 故意把 UTF-8 与行拆成多块
        let chunks: &[&[u8]] = &[
            b": heartbeat\n\nretry: 1500\nevent: update\nid: 7\ndata: hel",
            "lo 世界\ndata: second line\n\n".as_bytes(),
            b"data:no-space\n\n",
        ];
        for c in chunks {
            evs.extend(p.feed(c));
        }
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].event, "update");
        assert_eq!(evs[0].id.as_deref(), Some("7"));
        assert_eq!(evs[0].data, "hello 世界\nsecond line");
        assert_eq!(evs[0].retry, Some(1500));
        assert_eq!(evs[1].event, "message");
        assert_eq!(evs[1].data, "no-space");
        assert_eq!(p.last_event_id(), Some("7"));
        assert_eq!(p.retry_ms(), Some(1500));
    }

    #[test]
    fn sse_streams_events_incrementally_not_buffered() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
            let _ = s.write_all(b": ping\n\ndata: first\n\n");
            let _ = s.flush();
            thread::sleep(Duration::from_millis(180));
            let _ = s.write_all(b"data: second\n\n");
            let _ = s.flush();
            thread::sleep(Duration::from_millis(200));
        });
        let url = format!("http://127.0.0.1:{port}/events");
        let mut times = Vec::new();
        let opts = SseClientOptions { max_reconnects: 0, ..SseClientOptions::default() };
        let stats = stream_sse(&url, &[], &opts, |ev| {
            times.push((ev.data, Instant::now()));
            true
        })
        .unwrap();
        assert_eq!(stats.events, 2);
        assert_eq!(times[0].0, "first");
        assert_eq!(times[1].0, "second");
        let gap = times[1].1.duration_since(times[0].1).as_millis();
        assert!(gap >= 120, "two events should arrive incrementally, gap={gap}ms");
    }

    #[test]
    fn sse_reconnects_with_last_event_id_after_disconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let conns = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::clone(&conns);
        thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let Ok(mut s) = stream else { break };
                let n = c2.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 2048];
                let req = s.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..req]).to_string();
                if n == 0 {
                    sse_response(&mut s, "id: 42\ndata: one\n\n");
                } else {
                    assert!(text.to_ascii_lowercase().contains("last-event-id: 42"), "重连请求应带 Last-Event-ID: {text}");
                    sse_response(&mut s, "id: 43\ndata: two\n\n");
                }
                let _ = s.flush();
            }
        });
        let url = format!("http://127.0.0.1:{port}/events");
        let opts = SseClientOptions {
            max_reconnects: 2,
            reconnect_base_ms: 1,
            reconnect_max_ms: 5,
            ..SseClientOptions::default()
        };
        let mut got = Vec::new();
        let stats = stream_sse(&url, &[], &opts, |ev| {
            got.push((ev.id, ev.data));
            got.len() < 2
        })
        .unwrap();
        assert_eq!(stats.events, 2);
        assert!(stats.reconnects >= 1);
        assert_eq!(got, vec![(Some("42".into()), "one".into()), (Some("43".into()), "two".into())]);
        let _ = conns;
    }

    #[test]
    fn sse_cancel_stops_infinite_stream() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: keep-alive\r\n\r\n");
            for i in 0..100 {
                if s.write_all(format!(": ping {i}\n\n").as_bytes()).is_err() {
                    break;
                }
                let _ = s.flush();
                thread::sleep(Duration::from_millis(50));
            }
        });
        let tok = format!("sse-cancel-{}-{}", std::process::id(), 1);
        let url = format!("http://127.0.0.1:{port}/events");
        let tok2 = tok.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            super::super::cancel(&tok2);
        });
        let opts = SseClientOptions {
            send: SendOptions { cancel_token: Some(tok.clone()), ..SendOptions::new() },
            max_reconnects: 5,
            reconnect_base_ms: 1,
            reconnect_max_ms: 2,
        };
        let started = Instant::now();
        let err = stream_sse(&url, &[], &opts, |_| true).unwrap_err();
        assert!(err.contains("已取消"), "err={err}");
        assert!(started.elapsed().as_millis() < 3000);
        super::super::reset_cancel(&tok);
    }

    #[test]
    fn sse_non_idempotent_request_is_not_replayed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let h2 = Arc::clone(&hits);
        thread::spawn(move || {
            for stream in listener.incoming().take(5) {
                let Ok(mut s) = stream else { break };
                h2.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let mut req = String::new();
                loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if let Some(pos) = req.find("\r\n\r\n") {
                        let cl = req[..pos]
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    v.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        let need = pos + 4 + cl;
                        while req.len() < need {
                            let m = s.read(&mut buf).unwrap_or(0);
                            if m == 0 {
                                break;
                            }
                            req.push_str(&String::from_utf8_lossy(&buf[..m]));
                        }
                        break;
                    }
                }
                sse_response(&mut s, "data: only-once\n\n");
                let _ = s.flush();
            }
        });
        let url = format!("http://127.0.0.1:{port}/events");
        let req = HttpRequest::post(&url).header("Content-Type", "application/json").body(b"{}".to_vec());
        let opts = SseClientOptions {
            max_reconnects: 3,
            reconnect_base_ms: 1,
            reconnect_max_ms: 2,
            ..SseClientOptions::default()
        };
        let mut events = 0;
        let stats = stream_sse_request(&req, &opts, |_| { events += 1; true }).unwrap();
        assert_eq!(events, 1);
        assert_eq!(stats.reconnects, 0);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}