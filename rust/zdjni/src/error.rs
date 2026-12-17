// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 统一错误类型（zd_jni 边界）。所有 JNI 入口的失败都收敛成 `{ok:false, code, error}`，
//! 不再各模块各自拼错误协议。

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidArgument,
    InvalidHandle,
    NotFound,
    PermissionDenied,
    Io,
    Cancelled,
    Internal,
    Panic,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::InvalidArgument => "INVALID_ARGUMENT",
            ErrorCode::InvalidHandle => "INVALID_HANDLE",
            ErrorCode::NotFound => "NOT_FOUND",
            ErrorCode::PermissionDenied => "PERMISSION_DENIED",
            ErrorCode::Io => "IO",
            ErrorCode::Cancelled => "CANCELLED",
            ErrorCode::Internal => "INTERNAL",
            ErrorCode::Panic => "PANIC",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZdError {
    pub code: ErrorCode,
    pub message: String,
}

impl ZdError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn invalid_arg(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, msg)
    }
    pub fn invalid_handle(id: i64) -> Self {
        Self::new(ErrorCode::InvalidHandle, format!("无效或已释放的句柄: {id}"))
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, msg)
    }
    pub fn io(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::Io, msg)
    }
    pub fn panic() -> Self {
        Self::new(ErrorCode::Panic, "Rust 侧发生 panic（已拦截，未跨 FFI）")
    }
    pub fn from_message(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, msg)
    }
    pub fn to_json(&self) -> String {
        format!(
            "{{\"ok\":false,\"code\":\"{}\",\"error\":\"{}\"}}",
            self.code.as_str(),
            zhengdao_core::json::json_escape(&self.message)
        )
    }
}

impl fmt::Display for ZdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl From<String> for ZdError {
    fn from(value: String) -> Self {
        ZdError::from_message(value)
    }
}

impl From<&str> for ZdError {
    fn from(value: &str) -> Self {
        ZdError::from_message(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_json_escapes_message_and_code() {
        let e = ZdError::invalid_arg("路径 \"坏\"\n");
        let json = e.to_json();
        assert!(json.starts_with("{\"ok\":false,\"code\":\"INVALID_ARGUMENT\","));
        assert!(json.contains("路径 \\\"坏\\\""));

        assert_eq!(ErrorCode::InvalidHandle.as_str(), "INVALID_HANDLE");
        let h = ZdError::invalid_handle(42);
        assert_eq!(h.code, ErrorCode::InvalidHandle);
        assert!(h.message.contains("42"));
    }
}