// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 统一资源句柄表：Kotlin 侧只拿不透明 `jlong` ID，不再拿裸指针。
//! - ID 从 1 单调递增，永不复用；
//! - `get_mut` 不持有表锁，允许仿真回调里重入查询（与原直接指针语义兼容）；
//! - `remove` 幂等：释放后旧 ID 立即失效，重复 destroy 返回 false 不二次释放。

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;

pub struct HandleTable<T> {
    next: AtomicI64,
    slots: Mutex<HashMap<i64, usize>>,
    _marker: PhantomData<T>,
}

// 终端仿真器内部持有 Box<dyn Output + SessionClient>（JNI 全局引用，非 Send），
// 但句柄表只存不透明指针 + 互斥锁保护 ID 槽位；实际对象访问由 Kotlin 主线程语义串行化，
// 与迁移前裸指针方案一致。这里显式承担该 FFI 边界约定。
unsafe impl<T> Send for HandleTable<T> {}
unsafe impl<T> Sync for HandleTable<T> {}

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
            _marker: PhantomData,
        }
    }

    pub fn insert(&self, value: T) -> i64 {
        let ptr = Box::into_raw(Box::new(value)) as usize;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.insert(id, ptr);
        id
    }

    /// 校验句柄仍存活并返回可变引用。调用方保证该引用使用期间不会有同 ID 的并发 destroy。
    pub unsafe fn get_mut<'a>(&self, id: i64) -> Option<&'a mut T> {
        if id <= 0 {
            return None;
        }
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let ptr = *slots.get(&id)?;
        if ptr == 0 {
            return None;
        }
        Some(&mut *(ptr as *mut T))
    }

    pub fn contains(&self, id: i64) -> bool {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.slots.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 返回是否真的移除了一个活跃句柄。
    pub fn remove(&self, id: i64) -> bool {
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        match slots.remove(&id) {
            Some(ptr) => {
                if ptr != 0 {
                    unsafe { drop(Box::from_raw(ptr as *mut T)) };
                }
                true
            }
            None => false,
        }
    }

    pub fn clear(&self) {
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        for (_, ptr) in slots.drain() {
            if ptr != 0 {
                unsafe { drop(Box::from_raw(ptr as *mut T)) };
            }
        }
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

    #[test]
    fn insert_get_remove_and_no_id_reuse() {
        let t: HandleTable<String> = HandleTable::new();
        let a = t.insert("a".into());
        let b = t.insert("b".into());
        assert_eq!(a, 1);
        assert_eq!(b, 2);
        assert_eq!(unsafe { t.get_mut(a).map(|s| s.as_str()) }, Some("a"));
        assert!(t.remove(a));
        assert!(!t.remove(a));
        assert!(unsafe { t.get_mut(a) }.is_none());
        assert_eq!(t.len(), 1);
        let c = t.insert("c".into());
        assert_eq!(c, 3);
    }

    #[test]
    fn zero_and_negative_handles_are_invalid() {
        let t: HandleTable<u8> = HandleTable::new();
        assert!(unsafe { t.get_mut(0) }.is_none());
        assert!(unsafe { t.get_mut(-1) }.is_none());
        assert!(!t.remove(999));
        assert!(t.is_empty());
    }
}