// 第二百四十一批（终端解耦第二刀）：`:terminal-core` —— 终端内核。
//
// 本模块装的是**终端自己的东西**（与证道/抱朴无关）：
//   · com/example/zhengdao/zd/**  终端引擎与视图（Kotlin：zd/terminal / zd/view / zd/view/textselection）
//   · rootfs/**                环境包下载/校验/解压/安装（RootfsInstaller 一族）
//   · terminal/**              proot 启动（ProotLauncher）、ProotBinaries、包管理/缓存清理、
//                              会话（SessionManager/SessionService）、体检依赖类
//                              （CacheCleaner / EnvSelfHeal / HermesEnv / ResMonitor / StorageAudit）
//   · rust/CoreNative          JNI 桥（sha256 / 解压 / 验签），rootfs 与抱朴两条链共用
//   · terminal/ime/ImeProbe    输入法探针的纯逻辑（页面仍在 :app，第三刀随 :app-term）
//
// 依赖方向（硬门禁）：:app → :terminal-core → :core / :native-core；本模块**不许** import
// `com.example.zhengdao.baopu.**` / `com.example.zhengdao.ui.**` / `com.example.zhengdao.R`
// / `com.example.zhengdao.MainActivity`（门禁 `:terminal-core:testDebugUnitTest` 的
// `TerminalCoreBoundaryGateTest`）。
//
// 资源口径：体检/终端用到的字符串、图标、raw 脚本**随代码搬到这里**（唯一真源）。
// 搬家时 :app 侧留过同值副本，lint 把它们判成 UnusedResources（:app 已无引用）⇒ 副本已删。
// 体检页 UI 本身仍在 :app（派工单 §2 本刀不动 UI），它读的是 `EnvHealth` 的 Check 文案，
// 不直接引这些资源 id，所以删副本不影响它。
plugins {
    alias(libs.plugins.android.library)
    // 2026-12-17：视图层 Compose 重写（zd/compose 下的 @Composable 终端组件）
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "com.example.zhengdao.termcore"
    compileSdk {
        version = release(37)
    }

    defaultConfig {
        // 与 :app 同一条线（minSdk 36 / targetSdk 36）。库模块的 minSdk 只是「消费方不得低于」。
        minSdk = 36

        // 与 :app 的 `abiFilters += "arm64-v8a"` 对齐：本模块 jniLibs 只带 arm64-v8a
        // （自研 Rust 核心 `libzd_proot.so`；统一 JNI 桥 `libzd_jni.so` 由 :native-core 提供），过滤掉其它 ABI 的原生产物。
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    testOptions {
        // 与 :app 同口径：单测里触达 android.util.Log / org.json 的调用返回默认值。
        unitTests.isReturnDefaultValues = true
    }

    buildFeatures {
        // 编译期开关：VSEAT_QA 仅 QA 变体为 true；VSEAT_PROD 在 debug/release 均为 true。
        // 统一由 VseatCutover.ENABLED 决定生产/QA 是否走 Rust 虚席默认，避免散落判断。
        buildConfig = true
    }

    buildTypes {
        getByName("debug") {
            buildConfigField("boolean", "VSEAT_QA", "false")
            // 2027-01-02：proot + 内核 PTY 会话引擎切离后，debug 也强制走虚席。
            buildConfigField("boolean", "VSEAT_PROD", "true")
        }
        getByName("release") {
            buildConfigField("boolean", "VSEAT_QA", "false")
            // v0.2.8 起 release 默认虚席；proot + 内核 PTY 回退路径已切离（仅保留管理侧一次性
            // prootExec 直至 ACP/软件面板迁移完成）。
            buildConfigField("boolean", "VSEAT_PROD", "true")
        }
        create("vseatqa") {
            buildConfigField("boolean", "VSEAT_QA", "true")
            buildConfigField("boolean", "VSEAT_PROD", "false")
        }
        // E4 对照用 R8 变体：与 :app 的 vseatqaRel 同名匹配，虚席强制开关同 vseatqa。
        create("vseatqaRel") {
            buildConfigField("boolean", "VSEAT_QA", "true")
            buildConfigField("boolean", "VSEAT_PROD", "false")
        }
    }

    sourceSets {
        // 生产 libzd_proot.so 留在 src/main/jniLibs 供 debug/release 使用；QA 仅用
        // src/vseatqa/jniLibs（libzd_sv_launch.so = M6a 静态内嵌引擎启动器；
        // libzd_sv.so 为 M5 纯 Rust 档案/测试夹具，已由 app packaging 从 APK 排除），
        // 不含 libzd_proot.so。
        getByName("main").jniLibs.setSrcDirs(emptyList<String>())
        getByName("debug").jniLibs.setSrcDirs(listOf("src/main/jniLibs"))
        getByName("release").jniLibs.setSrcDirs(listOf("src/main/jniLibs"))
        getByName("vseatqa").jniLibs.setSrcDirs(listOf("src/vseatqa/jniLibs"))
        getByName("vseatqaRel").jniLibs.setSrcDirs(listOf("src/vseatqa/jniLibs"))
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }

    // 2026-12-17：PTY JNI 已自研 Rust 化（rust/pty 经 :native-core 的统一桥 libzd_jni.so 导出，
    // 预编入库、CI 不编），本模块不再有 externalNativeBuild / CMake，也不再需要 ndkVersion。
}

dependencies {
    // 单向：:terminal-core → :core（RunLog / ZhengdaoDirs / AppPrefs / TimeFormats / kb / notify）
    // 2026-10-28 起共享层已整模块搬进本仓（settings.gradle.kts 里 include(":core") / ":native-core"），
    // 不再是"随仓 libs/*.aar"——那段注释是第四刀之前的说法，已作废。
    api(project(":core"))
    // Rust 核（rootfs 的 sha256/解压/验签）由 :native-core 提供，与 :app 共用同一份 .so
    api(project(":native-core"))

    // EnvironmentScope 之外的工具（ContextCompat 等）
    implementation(libs.androidx.core.ktx)

    // RootfsInstaller 的进度是 Compose State（UI 在 :app，状态在这里）
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.runtime)
    // 2026-12-17：自研 Compose 终端视图（zd/compose）——画布、手势、输入法桥都在这里，
    // :app 只组装页面。不引 material3/icons（组件用基础 ui + foundation 自绘）。
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.foundation)

    // RootFS 下载：第一方 Rust HTTP 客户端（P5 第 24 项移除 OkHttp）；tar/gzip/zstd 解包与安装落盘全在自研 Rust 核心
    // （2026-12 起 commons-compress / commons-lang3 已移除）

    testImplementation(libs.junit)
    // 单测运行期 classpath：compose-ui 1.8.2 传递依赖的 activity-ktx 1.7.0 不在本机缓存，
    // 用已缓存的 activity-compose 1.10.1 抬升版本（仅测试配置，不进产物）。
    testImplementation(libs.androidx.activity.compose)
    // 门禁测试要读源码树，不需要 org.json 等运行时件
}
