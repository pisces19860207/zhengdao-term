// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! Rust 侧统一调度入口：`ZdJni.nativeOp` → `dispatch` → `zhengdao_core::ops::dispatch`。
//! 各纯逻辑模块（prootrules/gitaccel/rootfscache/storageaudit/kb）已由 core 的 dispatch 汇总。

use crate::error::ZdError;

pub const BRIDGE_VERSION: &str = "zd_jni/1";

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Result<String, ZdError> {
    if op.is_empty() {
        return Err(ZdError::invalid_arg("op 为空"));
    }
    match op {
        "jni.version" => Ok(BRIDGE_VERSION.to_string()),
        "jni.source_digest" => Ok(crate::SOURCE_MARKER.to_string()),
        _ => zhengdao_core::ops::dispatch(op, a, b, c, d).map_err(ZdError::from_message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_bridge_version_and_unknown_ops() {
        assert_eq!(dispatch("jni.version", None, None, None, None).unwrap(), BRIDGE_VERSION);
        assert_eq!(
            dispatch("jni.source_digest", None, None, None, None).unwrap(),
            crate::SOURCE_MARKER
        );
        assert!(dispatch("", None, None, None, None).is_err());
        let err = dispatch("no.such.op", None, None, None, None).unwrap_err();
        assert!(err.message.contains("未知 op"));
    }

    #[test]
    fn routes_new_core_modules() {
        let v = dispatch("rootfscache.version_of", Some("debian-13.8-base-arm64.tar.zst"), None, None, None).unwrap();
        assert_eq!(v, "13.8");
        let k = dispatch("storageaudit.tool_kind", Some("ffmpeg-7.1.5-linux-arm64"), None, None, None).unwrap();
        assert_eq!(k, "REQUIRED");
        let args = dispatch("proot.base_args", Some("/p"), Some("/r"), Some("/h"), None).unwrap();
        assert!(args.starts_with("/p\n--kill-on-exit"));
        let tz = dispatch("proot.tz_name", Some("0"), None, None, None).unwrap();
        assert_eq!(tz, "CST-8");
    }
}