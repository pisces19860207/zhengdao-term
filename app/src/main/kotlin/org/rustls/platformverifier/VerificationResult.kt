// 独立开发声明：本文件为本项目原创，不拷贝第三方源码。
// rustls-platform-verifier 0.6.2 Android FFI 读取的结果类型：字段名与 code 取值必须与上游 Rust 侧一致。
package org.rustls.platformverifier

class VerificationResult(
    @JvmField val code: Int,
    @JvmField val message: String?,
)