// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第二百五十批：统一 JNI 桥（zd_jni → libzd_jni.so）。
// 全应用只在类初始化时 load 一次；原 CoreNative / ZdTermNative / ZdPtyJni / ZdCapabilities /
// WcWidth 的 external 声明全部收敛到这里，旧类只做薄转发。
// Rust 侧：rust/zdjni（参数转换 / 统一调度 / 统一错误 ZdError / 句柄表 / 回调与线程管理）。
package com.example.zhengdao.zdjni

import android.util.Log
import com.example.zhengdao.rust.NativeProgress

object ZdJni {
    private const val TAG = "ZdJni"

    private val loadResult: Result<Unit> = runCatching { System.loadLibrary("zd_jni") }

    /** Rust 桥是否可用（JVM 单测环境为 false，调用方走 Kotlin 回退）。 */
    val available: Boolean get() = loadResult.isSuccess

    /** 加载失败原因（类名: 消息）；成功为 null。 */
    val loadFailure: String? get() = loadResult.exceptionOrNull()?.let {
        "${it.javaClass.simpleName}: ${it.message}"
    }

    /** Rust 进度回调统一入口（`com/example/zhengdao/zdjni/ZdJni.onProgress`）。 */
    @JvmStatic
    fun onProgress(entries: String, name: String) {
        NativeProgress.emit(entries, name)
        Log.i(TAG, "解压进度: $entries $name")
    }

    /** ProotExec 流式输出回调（Rust 后台线程附着 JVM 后调用）。 */
    @JvmStatic
    fun onExecOutput(handle: Long, text: String) {
        ProotExecNative.onOutput(handle, text)
    }

    /** ProotExec 退出回调；之后调用方需 prootExecRelease 释放句柄。 */
    @JvmStatic
    fun onExecExit(handle: Long, code: Int, timedOut: Boolean, cancelled: Boolean) {
        ProotExecNative.onExit(handle, code, timedOut, cancelled)
    }

    // ────────────────────────── core：ProotExec 一次性命令通道 ──────────────────────────

// ────────────────────────── core：哈希 / 验签 / 体积 ──────────────────────────

// ────────────────────────── core：解压 / 安装 ──────────────────────────

// ────────────────────────── core：第一方 HTTP 客户端（P5 第 24 项） ──────────────────────────

    /** 安装 Android 平台证书验证器（入参传 Context；Rust 侧按 JObject 接收）。 */
/** 通用纯逻辑 / 文件系统操作入口（统一调度到 rust/core 各模块）。 */
// ────────────────────────── scene3d：3D 工作台离屏渲染 ──────────────────────────

// ────────────────────────── term：终端仿真引擎 ──────────────────────────

/** 整屏/区间打包快照（P5 第 27 项）：一次 JNI 写入复用的 ByteArray，返回字节数或 -所需字节数。 */
// ────────────────────────── pty ──────────────────────────

// ────────────────────────── session host（自研会话宿主）──────────────────────────

// ────────────────────────── probe / wcwidth ──────────────────────────

    // <jni-externs:begin> 由 tools/jni_bridge_manifest.py --generate 生成，请勿手改
    external fun prootExecStart(prootBin: String, rootfs: String, home: String, argv: Array<String>, timeoutMs: Long, callbackToken: Long): Long
    external fun prootExecCancel(handle: Long): Boolean
    external fun prootExecRelease(handle: Long)
    external fun nativeSha256Hex(data: ByteArray): String?
    external fun nativeSha256File(path: String): String?
    external fun nativeVerifyEd25519(pubKey: ByteArray, sig: ByteArray, msg: ByteArray): Boolean
    external fun nativeDirSizeBytes(path: String): Long
    external fun nativeExtract(archivePath: String, targetDir: String, expectedSha256: String?): String?
    external fun nativeExtractSkip(archivePath: String, targetDir: String, expectedSha256: String?, skipNamesJoined: String?): String?
    external fun nativeWriteMarker(tmpDir: String, distro: String?, env: String?, installedAt: String?, archiveSha256: String?): String?
    external fun nativeWriteLastArchiveSha(filesDir: String, sha256: String?): Boolean
    external fun nativeSwap(tmpDir: String, rootfsDir: String, deferOld: Boolean): String?
    external fun nativeCleanupPartial(filesDir: String): String?
    external fun nativeReadFirstMember(archivePath: String, memberName: String, maxBytes: Int): String?
    external fun nativeHttpInit(context: Any): Boolean
    external fun nativeHttpFetch(url: String, maxBytes: Int, proxy: String?, timeoutMs: Int): ByteArray?
    external fun nativeHttpDownload(urlsJoined: String, dest: String, expectedSha: String?, options: String?): String?
    external fun nativeHttpReleaseIdle()
    external fun nativeHttpCancel(token: String)
    external fun nativeOp(op: String, a: String?, b: String?, c: String?, d: String?): String?
    external fun nativeSceneCreate(width: Int, height: Int, kind: String?, modelPath: String?, outfit: Int, skinColor: Int, clothColor: Int, heightScale: Float, buildScale: Float, humanStyle: Int): Long
    external fun nativeSceneUpdate(handle: Long, kind: String?, modelPath: String?, outfit: Int, skinColor: Int, clothColor: Int, heightScale: Float, buildScale: Float, humanStyle: Int): Int
    external fun nativeSceneRender(handle: Long, yawDeg: Float, pitchDeg: Float, zoom: Float): ByteArray?
    external fun nativeSceneDestroy(handle: Long)
    external fun nativeSceneInfo(handle: Long): String?
    external fun nativeSceneLastError(): String?
    external fun nativeNew(output: Any, client: Any?, columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int, transcriptRows: Int, defaultColors: IntArray): Long
    external fun nativeDestroy(handle: Long)
    external fun nativeAppend(handle: Long, buffer: ByteArray, length: Int)
    external fun nativeResize(handle: Long, columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int)
    external fun nativeReset(handle: Long)
    external fun nativePaste(handle: Long, text: String)
    external fun nativePreparePaste(handle: Long, text: String): String?
    external fun nativeSendMouseEvent(handle: Long, mouseButton: Int, column: Int, row: Int, pressed: Boolean)
    external fun nativeUpdateClient(handle: Long, client: Any?)
    external fun nativeSetCursorStyle(handle: Long, style: Int)
    external fun nativeGetTitle(handle: Long): String?
    external fun nativeGetCursorRow(handle: Long): Int
    external fun nativeGetCursorCol(handle: Long): Int
    external fun nativeGetCursorStyle(handle: Long): Int
    external fun nativeIsAlternateBufferActive(handle: Long): Boolean
    external fun nativeIsReverseVideo(handle: Long): Boolean
    external fun nativeIsCursorEnabled(handle: Long): Boolean
    external fun nativeIsKeypadApplicationMode(handle: Long): Boolean
    external fun nativeIsCursorKeysApplicationMode(handle: Long): Boolean
    external fun nativeIsMouseTrackingActive(handle: Long): Boolean
    external fun nativeGetScrollCounter(handle: Long): Int
    external fun nativeClearScrollCounter(handle: Long)
    external fun nativeIsAutoScrollDisabled(handle: Long): Boolean
    external fun nativeToggleAutoScrollDisabled(handle: Long)
    external fun nativeGetTopRow(handle: Long): Int
    external fun nativeSetTopRow(handle: Long, topRow: Int)
    external fun nativeGetSelectedText(handle: Long, x1: Int, y1: Int, x2: Int, y2: Int): String?
    external fun nativeGetSelectedTextEx(handle: Long, x1: Int, y1: Int, x2: Int, y2: Int, joinBackLines: Boolean, joinFullLines: Boolean): String?
    external fun nativeGetWordAtLocation(handle: Long, x: Int, y: Int): String?
    external fun nativeGetActiveTranscriptRows(handle: Long): Int
    external fun nativeGetActiveRows(handle: Long): Int
    external fun nativeGetLinkAt(handle: Long, screenRow: Int, column: Int): String?
    external fun nativeGetRowText(handle: Long, externalRow: Int): String?
    external fun nativeGetRowStyles(handle: Long, externalRow: Int): LongArray?
    external fun nativeGetRowLinks(handle: Long, externalRow: Int): String?
    external fun nativeFillScreen(handle: Long, firstRow: Int, rowCount: Int, out: ByteArray): Int
    external fun nativeCopyColors(handle: Long, out: IntArray)
    external fun nativeSetDefaultPalette(handle: Long, palette: IntArray)
    external fun nativeResetColorIndex(handle: Long, index: Int)
    external fun nativeSetColorIndex(handle: Long, index: Int, color: Int)
    external fun createSubprocess(cmd: String, cwd: String, args: Array<String>?, envVars: Array<String>?, processId: IntArray, rows: Int, columns: Int, cellWidth: Int, cellHeight: Int): Int
    external fun setPtyWindowSize(fd: Int, rows: Int, cols: Int, cellWidth: Int, cellHeight: Int)
    external fun setPtyUTF8Mode(fd: Int)
    external fun waitFor(processId: Int): Int
    external fun close(fileDescriptor: Int)
    external fun sessionHostCreate(cmd: String, cwd: String, args: Array<String>?, envVars: Array<String>?, rows: Int, columns: Int, cellWidth: Int, cellHeight: Int, info: IntArray): Long
    external fun sessionHostSplit(handle: Long, info: IntArray): Int
    external fun sessionHostClosePane(handle: Long, paneId: Int): Int
    external fun sessionHostFocus(handle: Long, paneId: Int): Boolean
    external fun sessionHostResize(handle: Long, columns: Int, rows: Int, cellWidth: Int, cellHeight: Int): Int
    external fun sessionHostWrite(handle: Long, paneId: Int, data: ByteArray, offset: Int, length: Int): Int
    external fun sessionHostRead(handle: Long, paneId: Int, out: ByteArray, maxBytes: Int, timeoutMs: Int): Int
    external fun sessionHostWait(handle: Long, paneId: Int): Int
    external fun sessionHostRestart(handle: Long, paneId: Int, cmd: String, args: Array<String>?, info: IntArray): Int
    external fun sessionHostActivePane(handle: Long): Int
    external fun sessionHostPid(handle: Long, paneId: Int): Int
    external fun sessionHostDestroy(handle: Long)
    external fun sessionHostSetEngine(engine: Int): Int
    external fun sessionHostEngine(): Int
    external fun sessionHostConfigureVseat(launcher: String, preload: String, root: String, binds: String, hostRoot: String, seatFile: String): Int
    external fun sessionHostConfigureVseatPlan(rootfs: String, home: String, workspace: String, storeRoot: String, nativeDir: String, guestCwd: String, memLimitMb: Int, flags: Int, seatDir: String): Int
    external fun nativeProbe(): String
    external fun nativeWcWidth(ucs: Int): Int
    // <jni-externs:end>
}
