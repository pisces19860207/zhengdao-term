// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 线程内进度回调桥：让纯逻辑层（extract）在长操作中上报进度快照，
//! 由 JNI 薄层在进入 op 前挂上自己的回调实现（core 不认识 JNI / Kotlin）。
//!
//! 只在当前线程生效；作用域结束（含 panic 展开）自动清空。
//! 未挂回调时 `emit` 是空操作，主机单测无需任何额外初始化。

use std::cell::RefCell;

type Sink = Box<dyn FnMut(u64, &str)>;

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

struct Reset;

impl Drop for Reset {
    fn drop(&mut self) {
        SINK.with(|s| {
            *s.borrow_mut() = None;
        });
    }
}

/// 在挂载 `sink` 的作用域内执行 `f`；退出时无论正常返回还是 panic 都摘掉回调。
pub fn scope<T>(sink: Option<Sink>, f: impl FnOnce() -> T) -> T {
    SINK.with(|s| {
        *s.borrow_mut() = sink;
    });
    let _reset = Reset;
    f()
}

/// 上报一条进度快照（累计条目数 + 当前成员名）；无回调时静默。
pub fn emit(entries: u64, name: &str) {
    SINK.with(|s| {
        if let Some(cb) = s.borrow_mut().as_mut() {
            cb(entries, name);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn 作用域内转发_退出后自动摘掉() {
        let seen = Rc::new(Cell::new(0u64));
        let seen_in = seen.clone();
        scope(
            Some(Box::new(move |entries, name| {
                assert_eq!(name, "etc/passwd");
                seen_in.set(entries);
            })),
            || emit(7, "etc/passwd"),
        );
        assert_eq!(seen.get(), 7);
        // 退出作用域后不再回调，也不 panic
        emit(99, "late");
        assert_eq!(seen.get(), 7);
    }
}