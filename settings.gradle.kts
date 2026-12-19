// 证道终端（zhengdao-term）· Gradle 设置
//
// 本仓是**独立 APP 仓**，四个模块：
//   :app            壳与终端页
//   :terminal-core  PTY / rootfs / proot（第四刀 2026-10-27 整模块从主仓搬入）
//   :core           共享层（2026-10-28 整模块搬入本仓）
//   :native-core    共用的 Rust 核 JNI 桥（只带 jniLibs 的 .so，不编 C/C++）
// 共享层**已经是本仓模块**（下面 include 的就是），不再走"随仓 libs/*.aar"那条老路——
// 仓里也没有 libs/ 目录，注释与实物已对齐。
pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // rustls-platform-verifier 的 Android 桥 AAR 随 Rust crate 分发（cargo registry 源码目录内）。
        // CI 在 Gradle 之前执行 `cargo fetch --manifest-path rust/core/Cargo.toml`，这里按本机 cargo 缓存定位。
        val cargoHome = System.getenv("CARGO_HOME")?.takeIf { it.isNotBlank() }?.let(::file)
            ?: file(System.getProperty("user.home")).resolve(".cargo")
        val registrySrc = cargoHome.resolve("registry").resolve("src")
        registrySrc.listFiles()?.forEach { indexDir ->
            indexDir.listFiles()?.forEach { crateDir ->
                if (crateDir.isDirectory && crateDir.name.startsWith("rustls-platform-verifier-android-")) {
                    val mavenDir = crateDir.resolve("maven")
                    if (mavenDir.isDirectory) {
                        maven { url = mavenDir.toURI() }
                    }
                }
            }
        }
        // 共享层（:core / :native-core）已于 2026-10-28 整模块搬进本仓，直接 project 依赖。
        // 因此**不依赖 mavenLocal**，也不要求主仓先发布 —— 克隆本仓直接能编，CI 同理。
        // 两仓仍**不共享源码**：本仓自带一份，这是"断链"的定义。
    }
}

rootProject.name = "zhengdao-term"
include(":app")
// 终端内核（第四刀从主仓整模块搬入；主仓已删）
include(":terminal-core")
// 共享层已整模块搬入本仓（2026-10-28，彻底断开主仓）
include(":core")
include(":native-core")