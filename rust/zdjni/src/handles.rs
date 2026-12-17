// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 统一资源句柄表：Kotlin 侧只拿不透明 `jlong` ID，不再拿裸指针。
//! - ID 从 1 单调递增，永不复用；
//! - 槽位是 `Arc<Mutex<T>>`：操作期间即使并发 `remove`/`clear`，对象也由本次操作持有的
//!   `Arc` 续命到操作结束，避免 use-after-free；
//! - `with` 只在回调闭包内短持有对象锁，不提供裸 `&mut T` 逃逸；Java 回调必须在锁外派发；
//! - `remove` 幂等：释放后旧 ID 立即失效，重复 destroy 返回 false 不二次释放。
//!
//! 线程安全不做无条件 `unsafe impl Send/Sync`：只有 `T: Send` 时本表才满足 `Send + Sync`（由
//! 编译器自动推导），调用方必须用可跨线程移动的对象。

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

pub struct HandleTable<T> {
    next: AtomicI64,
    slots: Mutex<HashMap<i64, Arc<Mutex<T>>>>,
}

impl<T> Default for HandleTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> HandleTable<T> {
    pub fn new() -> Self {
        Self {
            next: AtomicI64::new(1),
            slots: Mutex::new(HashMap::new()),
        }
    }

    pub fn insert(&self, value: T) -> i64 {
        let slot = Arc::new(Mutex::new(value));
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.insert(id, slot);
        id
    }

    /// 在对象锁内执行一次操作。锁在闭包返回后立即释放；不要在闭包内再次 `with` 同一个 ID
    /// （需要回调 Kotlin 时先在闭包内收集事件，出锁后再回调，参见 `term_api`）。
    pub fn with<R>(&self, id: i64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        if id <= 0 {
            return None;
        }
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(&id).cloned()?
        };
        let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
        Some(f(&mut guard))
    }

    pub fn contains(&self, id: i64) -> bool {
        if id <= 0 {
            return false;
        }
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.slots.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 返回是否真的移除了一个活跃句柄。若该对象正被某个操作持有，T 的实际析构会推迟到操作结束。
    pub fn remove(&self, id: i64) -> bool {
        if id <= 0 {
            return false;
        }
        let removed = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.remove(&id)
        };
        match removed {
            Some(slot) => {
                drop(slot);
                true
            }
            None => false,
        }
    }

    pub fn clear(&self) {
        let drained: Vec<Arc<Mutex<T>>> = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.drain().map(|(_, slot)| slot).collect()
        };
        drop(drained);
    }
}

impl<T> Drop for HandleTable<T> {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Barrier};
    use std::time::Duration;

    #[test]
    fn insert_with_remove_and_no_id_reuse() {
        let t: HandleTable<String> = HandleTable::new();
        let a = t.insert("a".into());
        let b = t.insert("b".into());
        assert_eq!(a, 1);
        assert_eq!(b, 2);
        assert_eq!(t.with(a, |s| s.clone()), Some("a".to_string()));
        assert!(t.remove(a));
        assert!(!t.remove(a));
        assert!(t.with(a, |_| ()).is_none());
        assert_eq!(t.len(), 1);
        let c = t.insert("c".into());
        assert_eq!(c, 3);
    }

    #[test]
    fn zero_and_negative_handles_are_invalid() {
        let t: HandleTable<u8> = HandleTable::new();
        assert!(t.with(0, |_| ()).is_none());
        assert!(t.with(-1, |_| ()).is_none());
        assert!(!t.remove(999));
        assert!(t.is_empty());
    }

    #[test]
    fn concurrent_with_is_serialized() {
        let t: Arc<HandleTable<usize>> = Arc::new(HandleTable::new());
        let id = t.insert(0);
        let barrier = Arc::new(Barrier::new(8));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let t = t.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    for _ in 0..1000 {
                        t.with(id, |value| *value += 1).unwrap();
                    }
                })
            })
            .collect();
        for th in threads {
            th.join().unwrap();
        }
        assert_eq!(t.with(id, |value| *value), Some(8000));
    }

    #[test]
    fn remove_during_operation_defers_drop_and_blocks_later_access() {
        struct Probe(Arc<AtomicBool>);
        impl Drop for Probe {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }

        let table: Arc<HandleTable<Probe>> = Arc::new(HandleTable::new());
        let dropped = Arc::new(AtomicBool::new(false));
        let id = table.insert(Probe(dropped.clone()));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();

        let table_for_thread = table.clone();
        let worker = std::thread::spawn(move || {
            table_for_thread.with(id, |_| {
                entered_tx.send(()).unwrap();
                release_rx
                    .recv_timeout(Duration::from_secs(5))
                    .expect("等待主线程释放");
            });
        });

        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(table.remove(id), "remove 应移除句柄并使新访问失效");
        assert!(
            !dropped.load(Ordering::SeqCst),
            "操作尚未结束，对象不得被提前释放"
        );
        assert!(table.with(id, |_| ()).is_none(), "移除后不能再取得对象");
        release_tx.send(()).unwrap();
        worker.join().unwrap();
        assert!(
            dropped.load(Ordering::SeqCst),
            "最后一个操作结束且 Arc 释放后对象才析构"
        );
    }
}