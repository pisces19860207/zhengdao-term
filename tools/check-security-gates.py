#!/usr/bin/env python3
"""证道终端安全门禁：把高风险自研边界固化成静态检查，避免只靠人肉审计。

覆盖四类边界：
1. AndroidManifest：禁止备份 / 禁止 debuggable / 仅 MainActivity 导出 / 组件显式声明 exported /
   FileProvider 仅允许 `${applicationId}.fileprovider` 且不导出。
2. 原生库库存与来源：jniLibs 只允许本仓两个第一方 aarch64 `.so`；`PROVENANCE.md` §4 的字节数与
   SHA-256 必须与磁盘一致；`libzd_sv_launch.so` 的 `VseatBinaries.PINNED` 必须同步；`libzd_jni.so`
   内嵌 `zd-jni-source:<sha256>` 必须匹配当前 Rust 源码。
3. Kotlin 宿主边界：生产 Kotlin 禁止 `Runtime.exec` / `ProcessBuilder` / 动态类加载 / WebView；
   显式 `ACTION_VIEW` 只允许策略网关 `ExternalLinkOpener` 与受控的 `WorkbenchScreen`。
4. 密钥与 CI 配置：源码不得夹带私钥块或明文签名密码；`ci.yml` 必须只读 permissions、
   不使用 `pull_request_target`，并实际调用本门禁。

用法：python3 tools/check-security-gates.py
"""
from __future__ import annotations

import hashlib
import pathlib
import re
import sys
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parents[1]
errors: list[str] = []
checks: list[str] = []

ANDROID_NS = "{http://schemas.android.com/apk/res/android}"
SKIP_DIRS = {
    ".git",
    "build",
    ".gradle",
    ".kotlin",
    "target",
    "node_modules",
    ".workbuddy",
    ".worldbook",
}

ALLOWED_NATIVE = {
    "native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so",
    # M6c：生产默认 Rust vseat 的 no_std 静态内嵌引擎启动器（与 QA 同指纹第一方产物）。
    "terminal-core/src/main/jniLibs/arm64-v8a/libzd_sv_launch.so",
}
# QA 候选变体独立 jniLibs（仅 vseatqa buildType 使用；与生产主 jniLibs 隔离）。
QA_ALLOWED_NATIVE = {
    "native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so",
    "terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so",
    "terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so",
}

JNI_SOURCE_DIRS = (
    "rust/zdjni/src",
    "rust/core/src",
    "rust/scene3d/src",
    "rust/vt/src",
    "rust/pty/src",
    "rust/probe/src",
    "rust/session/src",
    "rust/zd_vseat/src",
    "tools/zd-sv/vpath-launch/src",
)
JNI_CRATES = ("zdjni", "core", "scene3d", "vt", "pty", "probe", "session", "zd_vseat")
JNI_EXTRA_CRATE_PATHS = ("tools/zd-sv/vpath-launch",)

ACTION_VIEW_ALLOWLIST = {
    "app/src/main/kotlin/com/example/zhengdao/ExternalLinkOpener.kt",
    "app/src/main/kotlin/com/example/zhengdao/term/WorkbenchScreen.kt",
}


def rel(p: pathlib.Path) -> str:
    return p.relative_to(ROOT).as_posix()


def err(title: str, detail: str) -> None:
    errors.append(f"{title}::{detail}")


def ok(msg: str) -> None:
    checks.append(msg)


def skip_path(p: pathlib.Path) -> bool:
    return any(part in SKIP_DIRS for part in p.relative_to(ROOT).parts)


def sha256_file(p: pathlib.Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


# ---------------------------------------------------------------------------
# 1) AndroidManifest.xml：导出面与备份面
# ---------------------------------------------------------------------------
manifest_path = ROOT / "app/src/main/AndroidManifest.xml"
manifest_root = None
if not manifest_path.is_file():
    err("Manifest 缺失", "app/src/main/AndroidManifest.xml 不存在")
else:
    try:
        manifest_root = ET.parse(manifest_path).getroot()
    except ET.ParseError as exc:
        err("Manifest 解析失败", str(exc))

if manifest_root is not None:
    app = manifest_root.find("application")
    if app is None:
        err("Manifest 缺 application", "AndroidManifest.xml 没有 <application>")
    else:
        if (app.get(ANDROID_NS + "allowBackup") or "").lower() != "false":
            err("允许备份", "application 必须显式 android:allowBackup=\"false\"")
        if (app.get(ANDROID_NS + "debuggable") or "false").lower() == "true":
            err("打包 debuggable", "application 不得设置 android:debuggable=\"true\"")

        exported_components: list[tuple[str, str, ET.Element]] = []
        for tag in ("activity", "activity-alias", "service", "receiver", "provider"):
            for el in app.findall(tag):
                name = el.get(ANDROID_NS + "name") or "?"
                exported = el.get(ANDROID_NS + "exported")
                if exported not in ("true", "false"):
                    err("组件未显式 exported", f"<{tag} {name}> 必须显式声明 android:exported")
                elif exported == "true":
                    exported_components.append((tag, name, el))

        if len(exported_components) != 1:
            names = [f"{tag}:{name}" for tag, name, _ in exported_components]
            err("导出组件不唯一", f"只允许 MainActivity 导出，当前为 {names}")
        else:
            tag, name, el = exported_components[0]
            if tag != "activity" or name != ".MainActivity":
                err("非预期导出组件", f"只允许 .MainActivity 导出，当前为 <{tag} {name}>")
            actions = {
                a.get(ANDROID_NS + "name")
                for a in el.findall(".//action")
            }
            categories = {
                c.get(ANDROID_NS + "name")
                for c in el.findall(".//category")
            }
            if "android.intent.action.MAIN" not in actions or "android.intent.category.LAUNCHER" not in categories:
                err("入口组件过滤缺失", ".MainActivity 必须只作为 MAIN/LAUNCHER 入口导出")

        providers = app.findall("provider")
        if len(providers) != 1:
            err("Provider 库存异常", f"只允许 1 个 FileProvider，当前 {len(providers)} 个")
        for provider in providers:
            pname = provider.get(ANDROID_NS + "name") or "?"
            if pname != "androidx.core.content.FileProvider":
                err("非预期 ContentProvider", f"不允许额外 Provider：{pname}")
                continue
            authority = provider.get(ANDROID_NS + "authorities") or ""
            if not authority.startswith("${applicationId}."):
                err("FileProvider authority 未随 applicationId", f"authorities={authority!r}")
            if provider.get(ANDROID_NS + "exported") != "false":
                err("FileProvider 被导出", "FileProvider 必须 android:exported=\"false\"")
            if (provider.get(ANDROID_NS + "grantUriPermissions") or "").lower() != "true":
                err("FileProvider 未按用例授权", "FileProvider 需要 grantUriPermissions=\"true\" 以按 URI 只读分享")

        ok("AndroidManifest：仅 MainActivity 导出，allowBackup=false，无 debuggable，FileProvider 不导出")

# ---------------------------------------------------------------------------
# 2) jniLibs 库存 + PROVENANCE + ProotBinaries.PINNED + JNI 源码指纹
# ---------------------------------------------------------------------------
jni_files: dict[str, pathlib.Path] = {}
for jni_dir in ROOT.rglob("jniLibs"):
    if not jni_dir.is_dir() or skip_path(jni_dir):
        continue
    for p in jni_dir.rglob("*"):
        if p.is_file():
            jni_files[rel(p)] = p

production_jni = {k: v for k, v in jni_files.items() if "/src/main/jniLibs/" in k}
qa_jni = {k: v for k, v in jni_files.items() if "/src/vseatqa/jniLibs/" in k}
other_jni = set(jni_files) - set(production_jni) - set(qa_jni)
for extra in sorted(other_jni):
    err("jniLibs 混入非预期目录产物", f"{extra}")
for extra in sorted(set(production_jni) - ALLOWED_NATIVE):
    err("jniLibs 混入非第一方/非预期产物", f"{extra}（只允许 {sorted(ALLOWED_NATIVE)}）")
for missing in sorted(ALLOWED_NATIVE - set(production_jni)):
    err("jniLibs 缺少第一方产物", f"{missing} 不存在")
for extra in sorted(set(qa_jni) - QA_ALLOWED_NATIVE):
    err("QA jniLibs 混入非预期产物", f"{extra}（只允许 {sorted(QA_ALLOWED_NATIVE)}）")
for missing in sorted(QA_ALLOWED_NATIVE - set(qa_jni)):
    err("QA jniLibs 缺少产物", f"{missing} 不存在")
if any("libzd_proot.so" in k for k in set(production_jni) | set(qa_jni)):
    err("jniLibs 含 proot 产物", "生产/QA 均不得打包 libzd_proot.so（会话与一次性执行只走虚径/虚席）")

actual_so: dict[str, tuple[pathlib.Path, int, str]] = {}
for rel_path in sorted(ALLOWED_NATIVE & set(production_jni)):
    p = production_jni[rel_path]
    digest = sha256_file(p)
    actual_so[p.name] = (p, p.stat().st_size, digest)

provenance_rows: dict[str, tuple[int, str]] = {}
prov_path = ROOT / "PROVENANCE.md"
if not prov_path.is_file():
    err("PROVENANCE 缺失", "PROVENANCE.md 不存在")
else:
    for line in prov_path.read_text(encoding="utf-8").splitlines():
        m = re.match(
            r"^\|\s*`[^`]*/(libzd_(?:jni|sv_launch)\.so)`\s*\|\s*[^|]+\|\s*(\d+)\s*\|\s*`([0-9a-f]{64})`\s*\|\s*$",
            line.strip(),
        )
        if not m:
            continue
        name, size_s, digest = m.group(1), m.group(2), m.group(3)
        if name in provenance_rows:
            err("PROVENANCE 重复登记", f"{name} 在 §4 产物表出现多行")
        provenance_rows[name] = (int(size_s), digest)

for name, (p, size, digest) in sorted(actual_so.items()):
    if name not in provenance_rows:
        err("PROVENANCE 未登记", f"{name} 在 PROVENANCE.md §4 产物表没有记录")
        continue
    want_size, want_digest = provenance_rows[name]
    if size != want_size:
        err(
            "PROVENANCE 字节数失配",
            f"{name}: 磁盘={size}，PROVENANCE={want_size}（改 Rust 后请重编并同步 PROVENANCE.md）",
        )
    if digest != want_digest:
        err(
            "PROVENANCE SHA-256 失配",
            f"{name}: 磁盘={digest}，PROVENANCE={want_digest}（改 Rust 后请重编并同步 PROVENANCE.md）",
        )

if (ROOT / "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotBinaries.kt").exists():
    err("ProotBinaries 残留", "ProotBinaries.kt 已删除，虚径启动器路径应只在 VseatBinaries.kt")
if (ROOT / "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotExec.kt").exists():
    err("ProotExec 残留", "ProotExec.kt 已改名 GuestExec.kt")
vseat_kt = ROOT / "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/VseatBinaries.kt"
if not vseat_kt.is_file():
    err("VseatBinaries 缺失", "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/VseatBinaries.kt 不存在")
else:
    pinned = dict(re.findall(r'"([A-Za-z0-9_.-]+\.so)"\s+to\s+"([0-9a-f]{64})"', vseat_kt.read_text(encoding="utf-8")))
    if set(pinned) != {"libzd_sv_launch.so"}:
        err("VseatBinaries.PINNED 范围异常", f"只应钉住 libzd_sv_launch.so，当前 {sorted(pinned)}")
    elif "libzd_sv_launch.so" in actual_so:
        real_digest = actual_so["libzd_sv_launch.so"][2]
        if pinned["libzd_sv_launch.so"] != real_digest:
            err(
                "VseatBinaries.PINNED 失配",
                f"libzd_sv_launch.so: 磁盘={real_digest}，PINNED={pinned['libzd_sv_launch.so']}",
            )

# 与 rust/zdjni/build.rs、CI 同口径：rust 源码 + 各 crate Cargo.toml/lock，按 LF 归一化。
jni_files_for_digest: dict[str, pathlib.Path] = {}
for d in JNI_SOURCE_DIRS:
    dp = ROOT / d
    if not dp.is_dir():
        err("Rust 源码目录缺失", f"{d} 不存在")
        continue
    for p in dp.rglob("*.rs"):
        jni_files_for_digest[rel(p)] = p
for crate in JNI_CRATES:
    for filename in ("Cargo.toml", "Cargo.lock"):
        p = ROOT / "rust" / crate / filename
        if p.is_file():
            jni_files_for_digest[rel(p)] = p
for crate_path in JNI_EXTRA_CRATE_PATHS:
    for filename in ("Cargo.toml", "Cargo.lock"):
        p = ROOT / crate_path / filename
        if p.is_file():
            jni_files_for_digest[rel(p)] = p

h = hashlib.sha256()
for rel_key in sorted(jni_files_for_digest):
    h.update(rel_key.encode("utf-8"))
    h.update(b"\0")
    h.update(jni_files_for_digest[rel_key].read_bytes().replace(b"\r\n", b"\n"))
    h.update(b"\0")
jni_digest = h.hexdigest()

if "libzd_jni.so" in actual_so:
    jni_data = actual_so["libzd_jni.so"][0].read_bytes()
    marker = f"zd-jni-source:{jni_digest}".encode("ascii")
    if marker not in jni_data:
        found = sorted(set(re.findall(rb"zd-jni-source:[0-9a-f]{64}", jni_data)))
        err(
            "libzd_jni.so 源码指纹失配",
            f"当前 Rust 源码={jni_digest}，入库产物内嵌={[x.decode() for x in found]}（请用 NDK r27 重编并同步 PROVENANCE）",
        )
    # 2027-01-02 会话引擎切割：生产库也不得再导出内核 PTY（5 个旧 JNI 符号）。
    for forbidden in (
        b"Java_com_example_zhengdao_zdjni_ZdJni_createSubprocess",
        b"Java_com_example_zhengdao_zdjni_ZdJni_setPtyWindowSize",
        b"Java_com_example_zhengdao_zdjni_ZdJni_setPtyUTF8Mode",
        b"Java_com_example_zhengdao_zdjni_ZdJni_waitFor",
        b"Java_com_example_zhengdao_zdjni_ZdJni_close",
    ):
        if forbidden in jni_data:
            err("生产 libzd_jni.so 含已切除的旧 PTY 符号", forbidden.decode("ascii"))
    for forbidden in (
        b"Java_com_example_zhengdao_zdjni_ZdJni_prootExec",
    ):
        if forbidden in jni_data:
            err("生产 libzd_jni.so 含已切除的 prootExec 符号", forbidden.decode("ascii"))
    for required in (
        b"Java_com_example_zhengdao_zdjni_ZdJni_sessionHostConfigureVseatPlan",
        b"Java_com_example_zhengdao_zdjni_ZdJni_sessionHostCreate",
        b"Java_com_example_zhengdao_zdjni_ZdJni_guestExecStart",
    ):
        if required not in jni_data:
            err("生产 libzd_jni.so 缺虚席宿主必需符号", required.decode("ascii"))

# QA 变体原生库零 PTY/零 proot 门禁：同源码指纹、含 plan 接口、无 pty/prootExec 导出。
qa_jni_path = "native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so"
if qa_jni_path in qa_jni:
    qa_data = qa_jni[qa_jni_path].read_bytes()
    qa_marker = f"zd-jni-source:{jni_digest}".encode("ascii")
    if qa_marker not in qa_data:
        found = sorted(set(re.findall(rb"zd-jni-source:[0-9a-f]{64}", qa_data)))
        err(
            "QA libzd_jni.so 源码指纹失配",
            f"当前 Rust 源码={jni_digest}，QA 产物内嵌={[x.decode() for x in found]}",
        )
    for forbidden in (
        b"Java_com_example_zhengdao_zdjni_ZdJni_pty",
        b"Java_com_example_zhengdao_zdjni_ZdJni_prootExec",
        b"Java_com_example_zhengdao_zdjni_ZdJni_guestExec",
    ):
        if forbidden in qa_data:
            err("QA libzd_jni.so 含禁用符号", forbidden.decode("ascii"))
    for required in (
        b"Java_com_example_zhengdao_zdjni_ZdJni_sessionHostConfigureVseatPlan",
        b"Java_com_example_zhengdao_zdjni_ZdJni_sessionHostCreate",
    ):
        if required not in qa_data:
            err("QA libzd_jni.so 缺必需符号", required.decode("ascii"))
    for qa_sv in (
        "terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so",
        "terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so",
    ):
        if qa_sv not in qa_jni:
            err("QA 虚径组件缺失", qa_sv)
    # M6a：QA 候选启动器必须是静态内嵌 M5 纯 Rust 引擎的版本（无 LD_PRELOAD、无 C oracle）。
    qa_launch_rel = "terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so"
    if qa_launch_rel in qa_jni:
        qa_launch = qa_jni[qa_launch_rel].read_bytes()
        if b"ZD_ENGINE_IMPL=rust-m5" not in qa_launch:
            err("QA 启动器未内嵌 Rust 引擎标识", "libzd_sv_launch.so 必须含 ZD_ENGINE_IMPL=rust-m5")
        if b"_oracle_c" in qa_launch:
            err("QA 启动器含 C oracle 符号", "libzd_sv_launch.so 不得含 _oracle_c")

if actual_so and provenance_rows:
    ok("原生产物：jniLibs 仅第一方 aarch64 .so（libzd_jni/libzd_sv_launch），无 proot，PROVENANCE/PINNED/JNI 源码指纹一致")
if qa_jni and qa_jni_path in qa_jni:
    ok("QA 变体产物：vseatqa jniLibs 仅 libzd_jni/libzd_sv/libzd_sv_launch，无 PTY/prootExec/guestExec 导出")

# ---------------------------------------------------------------------------
# 3) Kotlin 生产源宿主边界与显式外部 Intent 入口
# ---------------------------------------------------------------------------
KOTLIN_MODULES = ("app", "core", "native-core", "terminal-core")
kotlin_files: list[pathlib.Path] = []
for module in KOTLIN_MODULES:
    kotlin_root = ROOT / module / "src/main/kotlin"
    if kotlin_root.is_dir():
        kotlin_files.extend(p for p in kotlin_root.rglob("*.kt") if p.is_file())

FORBIDDEN_KOTLIN = (
    (re.compile(r"\bRuntime\s*\.\s*getRuntime\s*\(\s*\)\s*\.\s*exec\s*\("), "Runtime.exec"),
    (re.compile(r"\bProcessBuilder\s*\("), "ProcessBuilder"),
    (re.compile(r"(?m)^\s*import\s+java\.lang\.ProcessBuilder\b"), "import ProcessBuilder"),
    (re.compile(r"(?m)^\s*import\s+android\.webkit\.(?:WebView|WebViewClient|WebChromeClient|JavascriptInterface)\b"), "import android.webkit.WebView"),
    (re.compile(r"\bandroid\.webkit\.WebView\b"), "android.webkit.WebView"),
    (re.compile(r"\b(?:setJavaScriptEnabled|addJavascriptInterface|loadDataWithBaseURL)\s*\("), "WebView 危险配置"),
    (re.compile(r"\b(?:DexClassLoader|PathClassLoader|InMemoryDexClassLoader)\s*\("), "动态加载 DEX"),
    (re.compile(r"\bSystem\s*\.\s*load\s*\("), "System.load 任意路径"),
)


def strip_kotlin_comments(text: str) -> str:
    text = re.sub(r"(?s)/\*.*?\*/", "", text)
    return re.sub(r"(?m)//.*$", "", text)


for kp in kotlin_files:
    raw = kp.read_text(encoding="utf-8")
    code = strip_kotlin_comments(raw)
    rp = rel(kp)
    for pattern, label in FORBIDDEN_KOTLIN:
        if pattern.search(code):
            err("Kotlin 宿主边界越界", f"{rp} 出现禁止入口 {label}（宿主执行/WebView 必须留在 Rust 边界内）")
    if re.search(r"\bIntent\s*\(\s*(?:Intent\s*\.\s*)?ACTION_VIEW\b", code) or re.search(r"\bIntent\s*\.\s*ACTION_VIEW\b", code):
        if rp not in ACTION_VIEW_ALLOWLIST:
            err(
                "裸 ACTION_VIEW 越界",
                f"{rp} 出现显式 Intent.ACTION_VIEW；外链必须走 ExternalLinkOpener/TerminalLinkPolicy，新增入口请同步安全审查与白名单",
            )

ok("Kotlin 宿主边界：无 Runtime.exec/ProcessBuilder/动态类加载/WebView，ACTION_VIEW 仅在白名单入口")

# ---------------------------------------------------------------------------
# 4) 密钥泄漏与 CI 工作流自身安全配置
# ---------------------------------------------------------------------------
SECRET_PATTERNS = (
    # 必须同时出现 PEM 头与一段真实 base64 正文，避免把「程序化拼 PEM 头」的签名工具误判成泄漏。
    re.compile(
        r"-----BEGIN (?:ENCRYPTED |RSA |EC |DSA |OPENSSH )?PRIVATE KEY-----"
        r"(?:\\n|\\r\\n|\r?\n|\s)+[A-Za-z0-9+/=]{32,}"
    ),
    re.compile(r"\bgh[pousr]_[A-Za-z0-9]{36,}\b"),
)
SECRET_TEXT_EXT = {
    ".kt", ".kts", ".py", ".sh", ".yml", ".yaml", ".properties",
    ".xml", ".json", ".toml", ".rs", ".md",
}
for p in ROOT.rglob("*"):
    if not p.is_file() or p.suffix.lower() not in SECRET_TEXT_EXT:
        continue
    if skip_path(p):
        continue
    try:
        text = p.read_text(encoding="utf-8")
    except UnicodeDecodeError:
        continue
    for pattern in SECRET_PATTERNS:
        if pattern.search(text):
            err("疑似密钥入库", f"{rel(p)} 命中 {pattern.pattern}")

gradle_path = ROOT / "app/build.gradle.kts"
if gradle_path.is_file():
    gradle_code = strip_kotlin_comments(gradle_path.read_text(encoding="utf-8"))
    # M6a：QA 候选只走静态内嵌引擎启动器，独立的 libzd_sv.so（LD_PRELOAD 注入通道）
    # 必须从 APK 打包排除（测试夹具/档案文件可留在 vseatqa jniLibs 目录）。
    if "**/libzd_sv.so" not in gradle_code:
        err("QA 打包未排除 libzd_sv.so", "app/build.gradle.kts packaging.jniLibs.excludes 必须含 **/libzd_sv.so")
    for key in ("storePassword", "keyPassword"):
        if re.search(rf"\b{key}\s*=\s*\"[^\"]+\"", gradle_code):
            err("签名密码硬编码", f"app/build.gradle.kts 的 {key} 不得写字符串字面量，必须从环境变量读取")
else:
    err("构建脚本缺失", "app/build.gradle.kts 不存在")

ci_path = ROOT / ".github/workflows/ci.yml"
if not ci_path.is_file():
    err("CI 工作流缺失", ".github/workflows/ci.yml 不存在")
else:
    ci_text = ci_path.read_text(encoding="utf-8")
    if not re.search(r"(?m)^permissions:\s*\n\s+contents:\s*read\s*$", ci_text):
        err("CI 权限未收紧", "ci.yml 必须在顶层声明 permissions: contents: read")
    if re.search(r"(?m)^\s*pull_request_target\s*:", ci_text):
        err("CI 触发面过宽", "ci.yml 禁止使用 pull_request_target")
    if "tools/check-security-gates.py" not in ci_text:
        err("CI 未调用安全门禁", "ci.yml 必须包含 python3 tools/check-security-gates.py 步骤")

ok("密钥与 CI：无私钥/明文签名密码，ci.yml 只读权限并调用本门禁")

if errors:
    for item in errors:
        print(f"::error title=安全门禁失败::{item}")
    print(f"[失败] 安全门禁 {len(errors)} 项未通过")
    sys.exit(1)

for line in checks:
    print(f"  · {line}")
print("[通过] 安全门禁：Manifest 导出面、原生产物来源、Kotlin 宿主边界、密钥与 CI 权限全部通过")