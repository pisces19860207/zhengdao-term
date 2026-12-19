# 证道终端 · R8/ProGuard 规则
# JNI 入口（zd_vt / zd_pty）：native 方法名不能被改
-keepclasseswithmembernames class * { native <methods>; }
# 终端内核（Kotlin）：JNI/反射/序列化点都在这个包下，整体保留
-keep class com.example.zhengdao.zd.** { *; }
# 统一 JNI 桥（libzd_jni.so）：external 方法与 native 按名回调的 ZdJni.onProgress 都不能被裁/改名
-keep class com.example.zhengdao.zdjni.ZdJni { *; }
# 自研终端/rootfs 入口保留类名（native 侧按类名绑定）
-keep class com.example.zhengdao.terminal.** { *; }
-keep class com.example.zhengdao.rootfs.** { *; }
# rustls-platform-verifier 的 Android 桥（Rust 侧按类名/方法名反射调用系统 TrustManager）
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
