// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 有序事件泵：同一时刻只允许一个派发循环取事件；回调重入或并发线程入队时，
//! 新事件追加到同一条 FIFO 队尾，由当前持有派发权的循环按产生顺序继续处理。
//!
//! 约束：`dispatch` 回调里不得再次同步等待自身事件被派发（重入调用 `drain` 会直接返回）；
//! 事件派发期间不持有任何外部对象锁（队列锁只做单次 push/pop）。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub struct EventPump<E> {
    queue: Mutex<VecDeque<E>>,
    active: AtomicBool,
}

/// 派发权守卫：即使 `dispatch` panic 展开，也会把 `active` 复位，
/// 避免事件泵永久卡在“已有派发循环”的状态。
struct ActiveGuard<'a> {
    active: &'a AtomicBool,
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

impl<E> Default for EventPump<E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<E> EventPump<E> {
    pub fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            active: AtomicBool::new(false),
        }
    }

    pub fn push(&self, event: E) {
        self.queue
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_back(event);
    }

    pub fn len(&self) -> usize {
        self.queue.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn pop(&self) -> Option<E> {
        self.queue
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pop_front()
    }

    /// 争抢派发权并排空队列。已有派发循环时立即返回（重入友好、不阻塞生产线程）。
    pub fn drain(&self, mut dispatch: impl FnMut(E)) {
        if self.is_empty() {
            return;
        }
        loop {
            if self
                .active
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return;
            }
            let guard = ActiveGuard {
                active: &self.active,
            };
            while let Some(event) = self.pop() {
                dispatch(event);
            }
            drop(guard);
            if self.is_empty() {
                return;
            }
            // 释放 active 与最后检查之间可能刚好有新事件入队；重新检查后接手继续排空。
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn preserves_fifo_order_across_reentrant_and_concurrent_producers() {
        let pump: Arc<EventPump<i32>> = Arc::new(EventPump::new());
        for i in 0..3 {
            pump.push(i);
        }
        let seen: Arc<Mutex<Vec<i32>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_cb = seen.clone();
        let pump_cb = pump.clone();
        pump.drain(|ev| {
            seen_cb.lock().unwrap().push(ev);
            if ev == 0 {
                pump_cb.push(10);
                pump_cb.push(11);
                // 重入派发应立即返回，由外层循环按队尾顺序处理
                pump_cb.drain(|inner| seen_cb.lock().unwrap().push(inner));
            }
            if ev == 1 {
                pump_cb.push(12);
                pump_cb.drain(|inner| seen_cb.lock().unwrap().push(inner));
            }
        });
        assert_eq!(*seen.lock().unwrap(), vec![0, 1, 2, 10, 11, 12]);
        assert!(pump.is_empty());
    }

    #[test]
    fn panic_in_dispatch_releases_active_and_remaining_events_still_drain() {
        let pump: Arc<EventPump<i32>> = Arc::new(EventPump::new());
        pump.push(1);
        pump.push(2);
        pump.push(3);

        let seen: Arc<Mutex<Vec<i32>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_panic = seen.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pump.drain(|ev| {
                seen_panic.lock().unwrap().push(ev);
                if ev == 1 {
                    panic!("simulated callback panic");
                }
            });
        }));
        assert!(result.is_err(), "dispatch panic 应向上传播");
        assert_eq!(*seen.lock().unwrap(), vec![1]);
        assert_eq!(pump.len(), 2);

        // active 必须已复位，后续派发不能因为上次 panic 永久失效。
        pump.drain(|ev| seen.lock().unwrap().push(ev));
        assert_eq!(*seen.lock().unwrap(), vec![1, 2, 3]);
        assert!(pump.is_empty());
    }

    #[test]
    fn concurrent_producers_do_not_lose_or_reorder_events() {
        let pump: Arc<EventPump<(usize, usize)>> = Arc::new(EventPump::new());
        let seen: Arc<Mutex<Vec<(usize, usize)>>> = Arc::new(Mutex::new(Vec::new()));
        let barrier = Arc::new(std::sync::Barrier::new(9));
        let mut handles = Vec::new();
        for producer in 0..8 {
            let pump = pump.clone();
            let seen = seen.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                for seq in 0..200 {
                    pump.push((producer, seq));
                    let seen_cb = seen.clone();
                    pump.drain(|ev| {
                        seen_cb.lock().unwrap().push(ev);
                        std::thread::yield_now();
                    });
                }
            }));
        }
        barrier.wait();
        // 主线程也参与排空，确保所有事件最终都被派发
        let seen_main = seen.clone();
        let pump_main = pump.clone();
        for _ in 0..2000 {
            pump_main.drain(|ev| seen_main.lock().unwrap().push(ev));
            if pump_main.is_empty() && handles.iter().all(|h| h.is_finished()) {
                break;
            }
            std::thread::yield_now();
        }
        for h in handles {
            h.join().unwrap();
        }
        // 最后再排空一次
        pump.drain(|ev| seen.lock().unwrap().push(ev));
        let got = seen.lock().unwrap();
        assert_eq!(got.len(), 1600);
        for producer in 0..8 {
            let seqs: Vec<usize> = got
                .iter()
                .filter(|(p, _)| *p == producer)
                .map(|(_, s)| *s)
                .collect();
            assert_eq!(seqs, (0..200).collect::<Vec<_>>(), "同一生产者的事件顺序不能乱");
        }
    }
}