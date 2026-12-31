// 证道终端第一方原型 · zd_vseat host 有界输出队列（纯 std，生产语义对照）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 仅用于 T35 A vseat 原型候选验证，不进入生产 APK／jniLibs。
//! Bounded output queue aligned with production `rust/session/src/buffer.rs`:
//! - `DEFAULT_OUTPUT_CAP` is 256 KiB; `push` drops oldest bytes beyond cap;
//! - `take(max, timeout_ms)` waits up to timeout_ms (>0), non-blocking (=0),
//!   or indefinitely (<0); EOF is reported only after buffered bytes drain.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// 默认单 pane 有界缓冲上限（256 KiB），与生产 `rust/session/src/buffer.rs` 一致。
pub const DEFAULT_OUTPUT_CAP: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakeResult {
    Data(Vec<u8>),
    Timeout,
    Eof,
}

#[derive(Debug)]
struct Inner {
    buf: VecDeque<u8>,
    eof: bool,
}

pub struct OutputQueue {
    inner: Mutex<Inner>,
    cv: Condvar,
    cap: usize,
}

impl Default for OutputQueue {
    fn default() -> Self {
        Self::new(DEFAULT_OUTPUT_CAP)
    }
}

impl OutputQueue {
    pub fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            inner: Mutex::new(Inner {
                buf: VecDeque::with_capacity(cap.min(DEFAULT_OUTPUT_CAP)),
                eof: false,
            }),
            cv: Condvar::new(),
            cap,
        }
    }

    pub fn cap(&self) -> usize {
        self.cap
    }

    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .buf
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_eof(&self) -> bool {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).eof
    }

    /// 追加输出；超上限时丢最旧字节（保留尾部）。
    pub fn push(&self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if data.len() >= self.cap {
            inner.buf.clear();
            inner.buf.extend(&data[data.len() - self.cap..]);
        } else {
            let overflow = (inner.buf.len() + data.len()).saturating_sub(self.cap);
            if overflow > 0 {
                inner.buf.drain(..overflow);
            }
            inner.buf.extend(data);
        }
        self.cv.notify_all();
    }

    /// 丢弃当前队列内容（vseat TCOFLUSH 控制语义；不清除 eof 状态）。
    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.buf.clear();
        self.cv.notify_all();
    }

    /// 标记 EOF 并唤醒所有等待者。
    pub fn mark_eof(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.eof = true;
        self.cv.notify_all();
    }

    /// 当前缓冲快照（用于 host 侧观察/测试，不消费队列）。
    pub fn snapshot(&self) -> Vec<u8> {
        let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.buf.iter().copied().collect()
    }

    /// 阻塞等待队列非空、EOF 或超时（用于 host 观察辅助；不消费数据）。
    pub fn wait_nonempty(&self, timeout_ms: u64) -> bool {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if !inner.buf.is_empty() || inner.eof {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (guard, _) = self
                .cv
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|p| p.into_inner());
            inner = guard;
        }
    }

    /// 取最多 `max` 字节；`timeout_ms > 0` 最多等该毫秒，`= 0` 非阻塞，`< 0` 无限等待。
    /// EOF 且队列已空返回 `Eof`。
    pub fn take(&self, max: usize, timeout_ms: i32) -> TakeResult {
        if max == 0 {
            return TakeResult::Timeout;
        }
        if timeout_ms == 0 {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            if !inner.buf.is_empty() {
                let n = max.min(inner.buf.len());
                let data: Vec<u8> = inner.buf.drain(..n).collect();
                self.cv.notify_all();
                return TakeResult::Data(data);
            }
            return if inner.eof {
                TakeResult::Eof
            } else {
                TakeResult::Timeout
            };
        }
        let deadline = if timeout_ms > 0 {
            Some(Instant::now() + Duration::from_millis(timeout_ms as u64))
        } else {
            None
        };
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if !inner.buf.is_empty() {
                let n = max.min(inner.buf.len());
                let data: Vec<u8> = inner.buf.drain(..n).collect();
                self.cv.notify_all();
                return TakeResult::Data(data);
            }
            if inner.eof {
                return TakeResult::Eof;
            }
            match deadline {
                None => {
                    inner = self.cv.wait(inner).unwrap_or_else(|p| p.into_inner());
                }
                Some(dl) => {
                    let now = Instant::now();
                    if now >= dl {
                        return TakeResult::Timeout;
                    }
                    let (guard, _) = self
                        .cv
                        .wait_timeout(inner, dl - now)
                        .unwrap_or_else(|p| p.into_inner());
                    inner = guard;
                }
            }
        }
    }

    /// 非阻塞取最多 `max` 字节（不等待；无数据且未 EOF 返回空 Vec）。
    pub fn try_take(&self, max: usize) -> Vec<u8> {
        if max == 0 {
            return Vec::new();
        }
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let n = max.min(inner.buf.len());
        inner.buf.drain(..n).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn default_cap_is_256_kib_and_bounded() {
        assert_eq!(DEFAULT_OUTPUT_CAP, 256 * 1024);
        let q = OutputQueue::new(DEFAULT_OUTPUT_CAP);
        assert_eq!(q.cap(), 262144);
        q.push(&vec![b'a'; DEFAULT_OUTPUT_CAP + 1234]);
        assert_eq!(q.len(), DEFAULT_OUTPUT_CAP);
        let got = q.try_take(DEFAULT_OUTPUT_CAP);
        assert_eq!(got.len(), DEFAULT_OUTPUT_CAP);
        assert!(got.iter().all(|&b| b == b'a'));
    }

    #[test]
    fn keeps_latest_bytes_when_over_cap() {
        let q = OutputQueue::new(8);
        q.push(b"abcdef");
        q.push(b"ghij");
        assert_eq!(q.len(), 8);
        assert_eq!(q.try_take(8), b"cdefghij".to_vec());
    }

    #[test]
    fn single_push_larger_than_cap_keeps_tail() {
        let q = OutputQueue::new(4);
        q.push(b"0123456789");
        assert_eq!(q.try_take(16), b"6789".to_vec());
    }

    #[test]
    fn take_respects_max_and_preserves_order() {
        let q = OutputQueue::new(16);
        q.push(b"abcdef");
        assert_eq!(q.take(2, 0), TakeResult::Data(b"ab".to_vec()));
        assert_eq!(q.take(10, 0), TakeResult::Data(b"cdef".to_vec()));
        assert_eq!(q.take(10, 0), TakeResult::Timeout);
        assert_eq!(q.take(0, 100), TakeResult::Timeout);
    }

    #[test]
    fn eof_drains_remaining_then_reports_eof() {
        let q = OutputQueue::new(16);
        q.push(b"xy");
        q.mark_eof();
        assert_eq!(q.take(10, 0), TakeResult::Data(b"xy".to_vec()));
        assert_eq!(q.take(10, 0), TakeResult::Eof);
        assert_eq!(q.take(10, 0), TakeResult::Eof);
    }

    #[test]
    fn blocked_take_wakes_on_push_and_eof() {
        let q = Arc::new(OutputQueue::new(16));
        let q2 = q.clone();
        let writer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            q2.push(b"hello");
            thread::sleep(Duration::from_millis(30));
            q2.mark_eof();
        });
        assert_eq!(q.take(5, 1000), TakeResult::Data(b"hello".to_vec()));
        assert_eq!(q.take(5, 1000), TakeResult::Eof);
        writer.join().unwrap();
    }

    #[test]
    fn timeout_returns_timeout_when_empty() {
        let q = OutputQueue::new(16);
        let start = std::time::Instant::now();
        assert_eq!(q.take(5, 40), TakeResult::Timeout);
        assert!(start.elapsed() >= Duration::from_millis(20));
    }

    #[test]
    fn clear_drops_buffered_bytes_but_keeps_eof_semantics() {
        let q = OutputQueue::new(16);
        q.push(b"abcdef");
        q.clear();
        assert_eq!(q.len(), 0);
        assert_eq!(q.take(4, 0), TakeResult::Timeout);
        q.mark_eof();
        assert_eq!(q.take(4, 0), TakeResult::Eof);
        assert_eq!(q.snapshot(), Vec::<u8>::new());
    }

    #[test]
    fn repeating_small_pushes_stay_within_cap() {
        let q = OutputQueue::new(100);
        for i in 0..1000u32 {
            q.push(&[(i & 0xff) as u8; 17]);
        }
        assert_eq!(q.len(), 100);
        let snap = q.snapshot();
        assert_eq!(snap.len(), 100);
        assert_eq!(snap, q.try_take(100));
    }
}
