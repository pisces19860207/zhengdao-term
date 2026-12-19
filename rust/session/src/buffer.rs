// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 有上限的字节输出队列（会话宿主 PTY 读线程 → Kotlin 读线程）。
//!
//! 语义：
//! - `push` 在超过上限时丢弃最旧的字节（只保留最近一段，防止 App 被失控输出撑爆）；
//! - `take` 最多取 `max` 字节，阻塞等待至多 `timeout_ms`；
//! - `mark_eof` 后，队列中剩余字节仍可被读完，读空后 `take` 返回 `TakeResult::Eof`。

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// 默认单 pane 有界缓冲上限（256 KiB）。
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
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_eof(&self) -> bool {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).eof
    }

    /// 追加输出；超上限时丢最旧字节（保留尾部）。
    pub fn push(&self, data: &[u8]) {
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

    /// 标记 EOF 并唤醒所有等待者。
    pub fn mark_eof(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.eof = true;
        self.cv.notify_all();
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
            return if inner.eof { TakeResult::Eof } else { TakeResult::Timeout };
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
}