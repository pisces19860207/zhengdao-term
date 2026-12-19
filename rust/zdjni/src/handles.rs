// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 统一资源句柄表：Kotlin 侧只拿不透明 `jlong` ID，不再拿裸指针。
//! - ID 从 1 单调递增，永不复用；
//! - 槽位是 `Arc<HandleSlot<T>>`：操作期间即使并发 `remove`/`clear`，对象也由本次操作持有的
//!   `Arc` 续命到操作结束，避免 use-after-free；
//! - 每个槽位有独立于业务对象状态的 `valid` 标志 + `Mutex<Option<T>>`：
//!   `remove`/`clear` 或闭包 panic 时先把 `valid` 置 false（panic 时还在锁内 `take` 掉对象），
//!   已经拿到旧 `Arc` 并在等锁的其它线程获锁后只能看到失效，绝不会读写半更新的对象；
//! - `with` 只在回调闭包内短持有对象锁，不提供裸 `&mut T` 逃逸；Java 回调必须在锁外派发；
//! - `remove` 幂等：释放后旧 ID 立即失效，重复 destroy 返回 false 不二次释放。
//!
//! 线程安全不做无条件 `unsafe impl Send/Sync`：只有 `T: Send` 时本表才满足 `Send + Sync`（由
//! 编译器自动推导），调用方必须用可跨线程移动的对象。

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

thread_local! {
    /// 当前线程正在执行 `with` 的 (表地址, 句柄 ID)。用于在运行期发现同线程重入，
    /// 避免 `std::sync::Mutex` 不可重入导致的自锁。
    static ACTIVE_WITH: RefCell<Vec<(usize, i64)>> = const { RefCell::new(Vec::new()) };
}

struct ActiveWithGuard {
    key: (usize, i64),
}

impl Drop for ActiveWithGuard {
    fn drop(&mut self) {
        ACTIVE_WITH.with(|active| {
            let mut active = active.borrow_mut();
            if let Some(pos) = active.iter().rposition(|k| *k == self.key) {
                active.remove(pos);
            }
        });
    }
}

/// 一个句柄槽位：失效标志与对象锁分离，保证“置失效”本身不需要等业务锁、也不会失败。
struct HandleSlot<T> {
    valid: AtomicBool,
    value: Mutex<Option<T>>,
}

impl<T> HandleSlot<T> {
    fn new(value: T) -> Self {
        Self {
            valid: AtomicBool::new(true),
            value: Mutex::new(Some(value)),
        }
    }

    }

pub struct HandleTable<T> {
    next: AtomicI64,
    slots: Mutex<HashMap<i64, Arc<HandleSlot<T>>>>,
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
        let slot = Arc::new(HandleSlot::new(value));
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.insert(id, slot);
        id
    }

    /// 在对象锁内执行一次操作。锁在闭包返回后立即释放；不要在闭包内再次 `with` 同一个 ID
    /// （需要回调 Kotlin 时先在闭包内收集事件，出锁后再回调，参见 `term_api`）。
    ///
    /// 运行期保护：
    /// - 同一线程重入同一 (表, ID) 时直接返回 `None`，不会自锁死锁；
    /// - 闭包 panic 时，在持有对象锁期间把槽位标记失效并 `take` 掉对象，再从表中摘除；
    ///   其它已持有旧 `Arc` 并在等锁的线程获锁后看到 `valid=false`，直接返回 `None`，
    ///   不会访问半更新对象；
    /// - `remove`/`clear` 先置 `valid=false`，正在执行的操作自然结束，等锁线程看到失效。
    pub fn with<R>(&self, id: i64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        if id <= 0 {
            return None;
        }
        let key = (self as *const Self as usize, id);
        let reentrant = ACTIVE_WITH.with(|active| {
            let mut active = active.borrow_mut();
            if active.contains(&key) {
                return true;
            }
            active.push(key);
            false
        });
        if reentrant {
            return None;
        }
        let _active = ActiveWithGuard { key };
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            match slots.get(&id).cloned() {
                Some(slot) => slot,
                None => return None,
            }
        };
        Self::with_slot(&self.slots, id, &slot, f)
    }

    /// `with` 的槽位级实现：先拿对象锁，再检查失效标志，因此“等待锁”的线程在 panic/remove
    /// 之后获锁时也只能看到失效，而不是半更新对象。
    fn with_slot<R>(
        slots: &Mutex<HashMap<i64, Arc<HandleSlot<T>>>>,
        id: i64,
        slot: &Arc<HandleSlot<T>>,
        f: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let mut guard = slot.value.lock().unwrap_or_else(|p| p.into_inner());
        if !slot.valid.load(Ordering::SeqCst) {
            return None;
        }
        let value = guard.as_mut()?;
        match catch_unwind(AssertUnwindSafe(|| f(value))) {
            Ok(result) => Some(result),
            Err(payload) => {
                // 关键顺序：仍持对象锁时原子置失效并 take 对象；之后释放锁，等待线程获锁
                // 只会看到 valid=false / None。失效标志不依赖业务对象状态，置位不会失败。
                slot.valid.store(false, Ordering::SeqCst);
                let doomed = guard.take();
                drop(guard);
                // 句柄已不可信（可能半更新）：从表里摘掉（仅当仍是同一槽位，避免误删新对象）。
                {
                    let mut map = slots.lock().unwrap_or_else(|p| p.into_inner());
                    if map.get(&id).map(|cur| Arc::ptr_eq(cur, slot)).unwrap_or(false) {
                        map.remove(&id);
                    }
                }
                // 对象析构放到锁外，避免 T::drop 在持锁时 panic 造成锁中毒/二次展开。
                drop(doomed);
                std::panic::resume_unwind(payload);
            }
        }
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

    /// 返回是否真的移除了一个活跃句柄。在持有槽位表锁时先原子置失效再从表中移除：
    /// 已经拿到旧 `Arc` 并在等对象锁的线程获锁后只能看到失效；正在执行的操作自然结束，
    /// 对象析构推迟到最后一个 `Arc` 释放。
    pub fn remove(&self, id: i64) -> bool {
        if id <= 0 {
            return false;
        }
        let removed = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            match slots.remove(&id) {
                Some(slot) => {
                    // 关键顺序：仍持表锁时先置失效，再释放表锁；不存在「已从表移除但 valid 仍 true」窗口。
                    slot.valid.store(false, Ordering::SeqCst);
                    Some(slot)
                }
                None => None,
            }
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
        let drained: Vec<Arc<HandleSlot<T>>> = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            // 持表锁时先统一置失效，再摘除，等待对象锁的线程不会穿过失效检查。
            for slot in slots.values() {
                slot.valid.store(false, Ordering::SeqCst);
            }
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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    fn reentrant_with_same_handle_returns_none_instead_of_deadlocking() {
        let t: HandleTable<String> = HandleTable::new();
        let id = t.insert("x".into());
        let inner = t.with(id, |_| t.with(id, |_| "inner"));
        assert_eq!(inner, Some(None));
        // 重入被拒后，外层结束后句柄仍可用；不同 ID 嵌套不受影响。
        assert_eq!(t.with(id, |s| s.clone()), Some("x".to_string()));
        let other = t.insert("y".into());
        let nested = t.with(id, |_| t.with(other, |s| s.clone()));
        assert_eq!(nested, Some(Some("y".to_string())));
    }

    #[test]
    fn panic_inside_with_invalidates_handle_before_unwind() {
        let t: HandleTable<u32> = HandleTable::new();
        let id = t.insert(1);
        let r = std::panic::catch_unwind(AssertUnwindSafe(|| {
            t.with(id, |v| {
                *v = 99;
                panic!("boom");
            })
        }));
        assert!(r.is_err());
        assert!(t.with(id, |_| ()).is_none(), "panic 后半更新对象不得再被访问");
        assert_eq!(t.len(), 0);
    }

    #[test]
    fn waiting_thread_holding_old_arc_sees_invalidated_not_half_updated_object() {
        // 确定性双线程：A 持锁进入闭包并改对象 → B 已取到同一个旧 Arc 并在等锁 →
        // A panic 置失效 → B 获锁必须返回 None，且闭包绝不能被调用。
        let t: Arc<HandleTable<u32>> = Arc::new(HandleTable::new());
        let id = t.insert(1);
        let slot = {
            let slots = t.slots.lock().unwrap();
            slots.get(&id).cloned().expect("句柄存在")
        };
        let (a_entered_tx, a_entered_rx) = mpsc::channel();
        let (panic_a_tx, panic_a_rx) = mpsc::channel();
        let t_a = t.clone();
        let a = std::thread::spawn(move || {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
                t_a.with(id, |v| {
                    *v = 42; // 半更新状态
                    a_entered_tx.send(()).unwrap();
                    panic_a_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    panic!("boom inside with");
                });
            }));
        });
        a_entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        let (b_started_tx, b_started_rx) = mpsc::channel();
        let (b_result_tx, b_result_rx) = mpsc::channel();
        let t_b = t.clone();
        let b = std::thread::spawn(move || {
            b_started_tx.send(()).unwrap();
            let called = Arc::new(AtomicBool::new(false));
            let called_in = called.clone();
            // B 已经握着上面取到的旧 Arc，调用与 with 相同的槽位级入口。
            let result = HandleTable::<u32>::with_slot(&t_b.slots, id, &slot, |v| {
                called_in.store(true, Ordering::SeqCst);
                *v
            });
            b_result_tx.send((result, called.load(Ordering::SeqCst))).unwrap();
        });
        b_started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // 给 B 足够时间阻塞在槽位对象锁上（A 仍持锁等待信号）。
        std::thread::sleep(Duration::from_millis(80));
        panic_a_tx.send(()).unwrap();
        a.join().unwrap();
        let (result, called) = b_result_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        b.join().unwrap();
        assert_eq!(result, None, "等待线程获锁后必须看到失效，不得读到 42");
        assert!(!called, "失效后闭包不得被调用");
        assert!(t.with(id, |_| ()).is_none());
        assert_eq!(t.len(), 0, "panic 后句柄已从表中摘除");
    }

    #[test]
    fn remove_while_thread_waits_on_object_lock_makes_waiter_see_invalid() {
        // 确定性三线程：C 持对象锁阻塞在闭包内；A 调 with(id) 阻塞在对象锁；
        // B 调 remove(id)（持表锁先置 valid=false 再摘除）；放行 C 后 A 获锁必须返回 None，
        // 闭包绝不能被调用。
        let table: Arc<HandleTable<u32>> = Arc::new(HandleTable::new());
        let id = table.insert(7);
        let (c_entered_tx, c_entered_rx) = mpsc::channel();
        let (c_release_tx, c_release_rx) = mpsc::channel();
        let table_c = table.clone();
        let holder = std::thread::spawn(move || {
            table_c.with(id, |v| {
                *v = 8;
                c_entered_tx.send(()).unwrap();
                c_release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            })
        });
        c_entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        let called = Arc::new(AtomicBool::new(false));
        let (a_started_tx, a_started_rx) = mpsc::channel();
        let (a_result_tx, a_result_rx) = mpsc::channel();
        let table_a = table.clone();
        let called_in = called.clone();
        let waiter = std::thread::spawn(move || {
            a_started_tx.send(()).unwrap();
            let r = table_a.with(id, |_| {
                called_in.store(true, Ordering::SeqCst);
            });
            a_result_tx.send(r).unwrap();
        });
        a_started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // 给 A 时间阻塞到槽位对象锁上（C 仍持锁）。
        std::thread::sleep(Duration::from_millis(80));

        assert!(table.remove(id), "remove 应成功移除句柄");
        assert!(!table.contains(id));
        // 放行 C：C 自然结束；A 随后拿到对象锁。
        c_release_tx.send(()).unwrap();
        holder.join().unwrap();
        let r = a_result_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        waiter.join().unwrap();
        assert!(r.is_none(), "等待线程获锁后必须看到失效");
        assert!(!called.load(Ordering::SeqCst), "失效后闭包不得被调用");
    }

    #[test]
    fn remove_during_operation_defers_drop_and_blocks_waiting_thread() {
        struct Probe(Arc<AtomicBool>);
        impl Drop for Probe {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }

        let table: Arc<HandleTable<Probe>> = Arc::new(HandleTable::new());
        let dropped = Arc::new(AtomicBool::new(false));
        let id = table.insert(Probe(dropped.clone()));
        let slot = {
            let slots = table.slots.lock().unwrap();
            slots.get(&id).cloned().expect("句柄存在")
        };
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
        // 已经拿到旧 Arc 并在等锁的线程，在 remove 之后也不能再访问对象。
        let called = Arc::new(AtomicUsize::new(0));
        let called_in = called.clone();
        let slots_ref = &table.slots;
        // 用 scoped 线程共享 table 借用，避免把 Arc 引用跨 'static 传进 thread::spawn。
        std::thread::scope(|s| {
            let slot_ref = &slot;
            let waiter = s.spawn(move || {
                HandleTable::<Probe>::with_slot(slots_ref, id, slot_ref, |_| {
                    called_in.fetch_add(1, Ordering::SeqCst);
                })
            });
            std::thread::sleep(Duration::from_millis(50));
            release_tx.send(()).unwrap();
            worker.join().unwrap();
            assert!(waiter.join().unwrap().is_none());
        });
        assert_eq!(called.load(Ordering::SeqCst), 0);
        drop(slot); // 释放测试自己持有的旧 Arc，最后一个引用释放时对象才析构
        assert!(
            dropped.load(Ordering::SeqCst),
            "最后一个操作结束且 Arc 释放后对象才析构"
        );
    }
}