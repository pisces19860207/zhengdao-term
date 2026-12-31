// 第二百四十一批修正（2026-10-27 蓝总管验收后补的）：`:native-core` —— 证道与终端**共用**的 Rust 核
//
// 为什么单独成模块（而不是留在 :terminal-core）：统一桥 `libzd_jni.so` 干的活里有一半跟终端无关——
//   · `CoreNative.verifyEd25519`    Agent 清单**签名校验**（`ui/AgentManifest` 用；安全功能）
//   · `CoreNative.dirSizeBytes`     目录体积（`ui/SystemInfoProvider` 用；存储占用读数）
//   · `CoreNative.isRustAvailable`  能力探测（`ui/EnvHealth` 用）
//   · 而 rootfs 侧的 sha256 / 解压 / 验签也在用它
// ⇒ 若它留在 `:terminal-core`，主 APP 就会"为了校验签名而依赖终端模块"，第四刀拆终端时必断。
//
// 依赖方向（硬门禁）：:app → :native-core ← :terminal-core；本模块**不依赖**任何别的业务模块。
// 本模块只有 `jniLibs/`（人工构建入库的 .so）与统一 JNI 声明 `zdjni/ZdJni.kt`（`CoreNative.kt` 为薄门面），**不编 C/C++**
// （16KB 对齐与导出符号由 `tools/check-native-so.py` 门禁，路径已同步改到本模块）。
plugins {
    alias(libs.plugins.android.library)
    // 第二百四十八批：发布到 mavenLocal（publishing 的 Kotlin DSL 访问器要求插件在 plugins{} 里 apply）
    `maven-publish`
}

android {
    namespace = "com.example.zhengdao.nativecore"
    compileSdk {
        version = release(37)
    }

    // 本模块不编 C/C++，但 .so 是 NDK r27.2 编出来的：保留这一行作为**单一真源**
    // （tools/check-so-provenance.py 与 check-native-so.py 都从这里读，删了会 fail-closed 判红）
    ndkVersion = "27.2.12479018"

    defaultConfig {
        // 与 :app / :core / :terminal-core 同一条线（minSdk 36）
        minSdk = 36
    }

    buildTypes {
        // QA 变体：独立构建类型，使用 src/vseatqa/jniLibs 下的无 PTY libzd_jni.so，
        // 不包含生产 libzd_jni.so/libzd_proot.so。
        create("vseatqa") {
        }
        // E4 对照用 R8 变体：与 :app 的 vseatqaRel 同名匹配，jniLibs 同 vseatqa。
        create("vseatqaRel") {
        }
    }

    sourceSets {
        // 生产 jniLibs 仍保存在原路径（门禁/AGENTS 固定路径），由 debug/release
        // 显式纳入；main 置空以便 vseatqa 变体完全替换 libzd_jni.so。
        getByName("main").jniLibs.setSrcDirs(emptyList<String>())
        getByName("debug").jniLibs.setSrcDirs(listOf("src/main/jniLibs"))
        getByName("release").jniLibs.setSrcDirs(listOf("src/main/jniLibs"))
        getByName("vseatqa").jniLibs.setSrcDirs(listOf("src/vseatqa/jniLibs"))
        getByName("vseatqaRel").jniLibs.setSrcDirs(listOf("src/vseatqa/jniLibs"))
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
}

dependencies {
    // P5 第 24 项：rustls-platform-verifier 的 Android 桥按类名反射本仓第一方实现
    // （app 模块 org.rustls.platformverifier.*，见 CertificateVerifier.kt）。
    // 不再引入上游 AAR 0.1.1：其在 Android 17 上会重复做 PKIX 校链并误报 Revoked。
    // 第二百四十九批：不再依赖 :core —— 依赖方向改为 :core → :native-core（Rust 桥在底层，
    // 资料库等 :core 模块也能直接调 CoreNative.op）。日志改走 NativeLog sink，由 RunLog 注册。
    // 只有 JNI 声明，没有别的依赖；单测断言导出符号与降级行为时才用 junit
    testImplementation(libs.junit)
}


// ── 第二百四十八批（终端解耦第四刀）：把 :native-core 发布成 Maven 产物 ────────────────
// 与 :core 同一套坐标口径；AAR 里必须带 jniLibs/arm64-v8a/libzd_jni.so
// （新仓靠它验签/解压/目录体积，缺了 .so 新仓装完就起不来）。
publishing {
    publications {
        create<MavenPublication>("release") {
            groupId = "com.example.zhengdao"
            artifactId = "zhengdao-native"
            version = "2.2.1"
            afterEvaluate {
                artifact(tasks.named("bundleReleaseAar"))
            }
            pom {
                packaging = "aar"
                name.set("zhengdao-native")
                description.set("证道 / 证道终端共用的 Rust 核统一 JNI 桥（含 libzd_jni.so）")
                // 第二百四十九批：本模块不再依赖 :core，POM 里也不应再写 zhengdao-core 依赖。
                // （消费方 :core 会反向依赖本模块。）
            }
        }
    }
}
