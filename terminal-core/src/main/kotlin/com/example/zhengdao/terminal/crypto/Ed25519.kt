// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
// 依据的公开标准：Ed25519 签名（RFC 8032）。
package com.example.zhengdao.terminal.crypto

import android.util.Log
import com.example.zhengdao.rust.CoreNative

/**
 * Ed25519 验签的**统一入口**（agents 清单与环境包索引共用）。
 *
 * 第 25 项：Kotlin 版 Ed25519（BigInteger）与平台回退已删除，唯一实现在 Rust
 * `rust/core/src/ed25519.rs`（RFC 8032 向量与真实 `rootfs/agents.json` 回归锁）。
 * Rust 核心不可用时**明确失败（fail-closed）**：记录日志并返回 false，不降级到任何
 * JVM/AndroidKeystore 实现。
 */
object Ed25519Verify {
    private const val TAG = "Ed25519Verify"

    /**
     * @param what 人话标签（"清单"/"索引"）——只进日志，真机取证时用来分辨是哪条链。
     */
    fun verify(pub: ByteArray, sig: ByteArray, msg: ByteArray, what: String): Boolean = try {
        val rust = CoreNative.verifyEd25519(pub, sig, msg)
        if (rust == null) {
            Log.w(TAG, "$what：Rust 核心不可用，验签失败（fail-closed）")
            false
        } else {
            Log.i(TAG, "$what：验签走 Rust 核心：$rust")
            rust
        }
    } catch (t: Throwable) {
        Log.w(TAG, "$what：验签异常（视为失败）: ${t.message}")
        false
    }
}