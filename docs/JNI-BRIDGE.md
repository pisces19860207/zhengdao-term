# JNI 桥清单（P5 第 28 项）

单一来源：`tools/jni-bridge.tsv`；由 `tools/jni_bridge_manifest.py --generate` 生成
`native-core/.../zdjni/ZdJni.kt` 的 `external` 声明区、`rust/zdjni/src/bridge_generated.rs`
描述符表与本文件；CI 通过 `tools/jni_bridge_manifest.py --check` 防止两侧漂移。
JNI 本身保留（Android 上 Rust↔Kotlin 唯一稳定进程内通道），不引入 UniFFI。

共 89 项：

| 方法 | JVM 描述符 | Rust 文件 | 说明 |
| --- | --- | --- | --- |
| `prootExecStart` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;JJ)J` | `rust/zdjni/src/prootexec_api.rs` | core：ProotExec 一次性命令通道 |
| `prootExecCancel` | `(J)Z` | `rust/zdjni/src/prootexec_api.rs` | core：ProotExec 一次性命令通道 |
| `prootExecRelease` | `(J)V` | `rust/zdjni/src/prootexec_api.rs` | core：ProotExec 一次性命令通道 |
| `nativeSha256Hex` | `([B)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：哈希 / 验签 / 体积 |
| `nativeSha256File` | `(Ljava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：哈希 / 验签 / 体积 |
| `nativeVerifyEd25519` | `([B[B[B)Z` | `rust/zdjni/src/core_api.rs` | core：哈希 / 验签 / 体积 |
| `nativeDirSizeBytes` | `(Ljava/lang/String;)J` | `rust/zdjni/src/core_api.rs` | core：哈希 / 验签 / 体积 |
| `nativeExtract` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：解压 / 安装 |
| `nativeExtractSkip` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：解压 / 安装 |
| `nativeWriteMarker` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：解压 / 安装 |
| `nativeWriteLastArchiveSha` | `(Ljava/lang/String;Ljava/lang/String;)Z` | `rust/zdjni/src/core_api.rs` | core：解压 / 安装 |
| `nativeSwap` | `(Ljava/lang/String;Ljava/lang/String;Z)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：解压 / 安装 |
| `nativeCleanupPartial` | `(Ljava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：解压 / 安装 |
| `nativeReadFirstMember` | `(Ljava/lang/String;Ljava/lang/String;I)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：解压 / 安装 |
| `nativeHttpInit` | `(Ljava/lang/Object;)Z` | `rust/zdjni/src/http_api.rs` | core：第一方 HTTP 客户端（P5 第 24 项） |
| `nativeHttpFetch` | `(Ljava/lang/String;ILjava/lang/String;I)[B` | `rust/zdjni/src/http_api.rs` | core：第一方 HTTP 客户端（P5 第 24 项） |
| `nativeHttpDownload` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/http_api.rs` | core：第一方 HTTP 客户端（P5 第 24 项） |
| `nativeHttpReleaseIdle` | `()V` | `rust/zdjni/src/http_api.rs` | core：第一方 HTTP 客户端（P5 第 24 项） |
| `nativeHttpCancel` | `(Ljava/lang/String;)V` | `rust/zdjni/src/http_api.rs` | core：第一方 HTTP 客户端（P5 第 24 项） |
| `nativeOp` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/core_api.rs` | core：第一方 HTTP 客户端（P5 第 24 项） |
| `nativeSceneCreate` | `(IILjava/lang/String;Ljava/lang/String;IIIFFI)J` | `rust/zdjni/src/scene_api.rs` | scene3d：3D 工作台离屏渲染 |
| `nativeSceneUpdate` | `(JLjava/lang/String;Ljava/lang/String;IIIFFI)I` | `rust/zdjni/src/scene_api.rs` | scene3d：3D 工作台离屏渲染 |
| `nativeSceneRender` | `(JFFF)[B` | `rust/zdjni/src/scene_api.rs` | scene3d：3D 工作台离屏渲染 |
| `nativeSceneDestroy` | `(J)V` | `rust/zdjni/src/scene_api.rs` | scene3d：3D 工作台离屏渲染 |
| `nativeSceneInfo` | `(J)Ljava/lang/String;` | `rust/zdjni/src/scene_api.rs` | scene3d：3D 工作台离屏渲染 |
| `nativeSceneLastError` | `()Ljava/lang/String;` | `rust/zdjni/src/scene_api.rs` | scene3d：3D 工作台离屏渲染 |
| `nativeNew` | `(Ljava/lang/Object;Ljava/lang/Object;IIIII[I)J` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeDestroy` | `(J)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeAppend` | `(J[BI)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeResize` | `(JIIII)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeReset` | `(J)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativePaste` | `(JLjava/lang/String;)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativePreparePaste` | `(JLjava/lang/String;)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeSendMouseEvent` | `(JIIIZ)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeUpdateClient` | `(JLjava/lang/Object;)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeSetCursorStyle` | `(JI)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetTitle` | `(J)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetCursorRow` | `(J)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetCursorCol` | `(J)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetCursorStyle` | `(J)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeIsAlternateBufferActive` | `(J)Z` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeIsReverseVideo` | `(J)Z` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeIsCursorEnabled` | `(J)Z` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeIsKeypadApplicationMode` | `(J)Z` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeIsCursorKeysApplicationMode` | `(J)Z` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeIsMouseTrackingActive` | `(J)Z` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetScrollCounter` | `(J)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeClearScrollCounter` | `(J)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeIsAutoScrollDisabled` | `(J)Z` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeToggleAutoScrollDisabled` | `(J)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetTopRow` | `(J)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeSetTopRow` | `(JI)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetSelectedText` | `(JIIII)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetSelectedTextEx` | `(JIIIIZZ)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetWordAtLocation` | `(JII)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetActiveTranscriptRows` | `(J)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetActiveRows` | `(J)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetLinkAt` | `(JII)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetRowText` | `(JI)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetRowStyles` | `(JI)[J` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeGetRowLinks` | `(JI)Ljava/lang/String;` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeFillScreen` | `(JII[B)I` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeCopyColors` | `(J[I)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeSetDefaultPalette` | `(J[I)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeResetColorIndex` | `(JI)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `nativeSetColorIndex` | `(JII)V` | `rust/zdjni/src/term_api.rs` | term：终端仿真引擎 |
| `createSubprocess` | `(Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;[Ljava/lang/String;[IIIII)I` | `rust/zdjni/src/pty_api.rs` | pty |
| `setPtyWindowSize` | `(IIIII)V` | `rust/zdjni/src/pty_api.rs` | pty |
| `setPtyUTF8Mode` | `(I)V` | `rust/zdjni/src/pty_api.rs` | pty |
| `waitFor` | `(I)I` | `rust/zdjni/src/pty_api.rs` | pty |
| `close` | `(I)V` | `rust/zdjni/src/pty_api.rs` | pty |
| `sessionHostCreate` | `(Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;[Ljava/lang/String;IIII[I)J` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostSplit` | `(J[I)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostClosePane` | `(JI)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostFocus` | `(JI)Z` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostResize` | `(JIIII)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostWrite` | `(JI[BII)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostRead` | `(JI[BII)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostWait` | `(JI)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostRestart` | `(JILjava/lang/String;[Ljava/lang/String;[I)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostActivePane` | `(J)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostPid` | `(JI)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostDestroy` | `(J)V` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主） |
| `sessionHostSetEngine` | `(I)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主，候选引擎选择） |
| `sessionHostEngine` | `()I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主，当前引擎查询） |
| `sessionHostConfigureVseat` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I` | `rust/zdjni/src/session_api.rs` | session host（自研会话宿主，虚席候选传输配置） |
| `sessionHostConfigureVseatPlan` | `(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;IILjava/lang/String;)I` | `rust/zdjni/src/session_api.rs` | session host（虚径 plan_launch 生产等价启动规划配置） |
| `nativeProbe` | `()Ljava/lang/String;` | `rust/zdjni/src/probe_api.rs` | probe / wcwidth |
| `nativeWcWidth` | `(I)I` | `rust/zdjni/src/term_api.rs` | probe / wcwidth |
