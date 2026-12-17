// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import android.content.Context
import com.example.zhengdao.termcore.R
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.core.TimeFormats
import org.json.JSONObject
import java.io.File
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.rust.CoreNative

/**
 * Hermes 依赖环境（ERRATA E-025，2026-10-08 真机事故驱动）。
 *
 * **事故**：装好 Hermes 后恢复"搬家包"，再敲 `hermes` 只剩三行错，关掉 App 重进也一样：
 *
 * ```
 * hermes: source-update completion failed: [Errno 2] No such file or directory:
 *         '/root/.hermes/hermes-agent/uv.lock'; running with the previous dependencies …
 * hermes: dependency repair failed: venv: recorded dependency lock is missing; refusing to drop plugins …
 * hermes: dependency environment is missing or outside this install:
 *         /root/.hermes/installs/<旧机 hash>/environments/<旧机代>/venv; run `hermes pm repair`
 * ```
 *
 * **两条根因**（都不是 App 的锅，但 App 侧一直缺这一层检查）：
 * 1. 搬家包**有意不带** `installs/<hash>/environments/` 整个目录（345M），却带了旧机的
 *    `installs/<hash>/facts.json` —— 那条记录指向旧机上的依赖代，本机不存在；
 * 2. 一次被中断的自我更新删掉了受 git 管理的 `hermes-agent/uv.lock`（+`flake.lock`）却没重建，
 *    于是每次启动都先报 source-update completion failed。**且 `hermes update` 救不了**：
 *    非 `pm` 子命令在 bootstrap 阶段就退出（`hermes_bootstrap.py:582-620`）。
 *
 * **本对象的职责**：宿主侧**只读**判定 + 能纯文件修的立刻修好；修不了的（要重建 Python 环境、
 * 要 `git checkout`）把脚本落盘、由用户在终端里跑一眼能看懂的过程（[script] / [REPAIR_CMD]）。
 *
 * 判定只有文件读写、不 spawn 进程（与 [EnvHealth] 的其它项同源），所以能进单测、秒级完成。
 * 宿主侧 `filesDir/home` 与 guest 的 `/root` 是同一个 bind（见 [ProotLauncher]），
 * 因此在宿主改 `facts.json` 与在 guest 内改是同一件事——这正是能"一键修正记录"的前提。
 *
 * ## 路径有两种视角，写错就等于把环境弄丢（ERRATA E-066）
 *
 * `facts.json` 是**给 guest 里的 hermes 读**的，里面的路径必须是**guest 视角**（`/root/.hermes/...`）；
 * 而 App 在宿主侧看到的是**宿主视角**（`/data/user/0/<包名>/files/home/.hermes/...`）。
 * 真机上这两条路径**指向同一个文件**，但 proot 里看不见宿主那一条：
 *
 * ```
 * # 在 guest 里
 * $ ls /data/user/0/com.example.zhengdao/files/home/.hermes/installs/&lt;hash&gt;/environments/
 * ls: cannot access ...: No such file or directory      # 宿主路径在 guest 里不存在
 * $ echo $HOME ; pwd
 * /root ; /root                                          # guest 侧一切都挂在 /root 下
 * ```
 *
 * 所以：**读**记录时要把 guest 路径映射回宿主文件再判断存在，**写**记录时必须写回 guest 视角。
 * 写错的后果不是"报个错"，而是 App 一边说"记录有效"（宿主侧确实存在），
 * guest 里的 hermes 一边罢工：`dependency environment is missing or outside this install`。
 */
object HermesEnv {

    /**
     * guest 侧脚本落点（相对 **home**；宿主侧 = `ZhengdaoDirs.hostPrivateScriptsDir(ctx)`，
     * 即 `filesDir/home/.zhengdao/scripts/`）。
     *
     * ⚠️ 2026-10-10（P3-2）：原先落在**工作区**（`Workspace.hostDir/.zhengdao/scripts`）——
     * 工作区在共享存储里，别的 App 改得到，而这份脚本是要被 `bash` 执行的。现在与安装脚本
     * 同规矩：只写 App 私有目录（guest 内 `/root/.zhengdao/scripts/`）。脚本正文来自 APK 内置的
     * `res/raw/hermes_env_repair.sh`，不经网络、也不落共享存储。
     */
    const val SCRIPT_REL = ".zhengdao/scripts/hermes-env-repair.sh"

    /** 终端里可直接执行的修复命令（进 guest 跑同一份脚本，输出全程可见）。 */
    const val REPAIR_CMD = "bash /root/.zhengdao/scripts/hermes-env-repair.sh"

    /** `filesDir/home` 即 guest 的 `/root`。 */
    fun hermesHome(ctx: Context): File = File(ctx.filesDir, "home/.hermes")

    /** guest 里的家目录（`ProotLauncher` 把 `filesDir/home` 挂到这里）。 */
    const val GUEST_HOME = "/root"

    /** guest 视角路径（`/root/...`）？—— 只有这种形式 guest 里的 hermes 才看得见。 */
    fun isGuestViewPath(path: String): Boolean =
        path == GUEST_HOME || path.startsWith("$GUEST_HOME/")

    /** guest 视角路径 → 宿主 `File`（`/root/x` → `<home>/x`；不是 guest 路径就原样当宿主路径）。 */
    fun toHostFile(path: String, root: File): File {
        val home = root.parentFile ?: return File(path)
        val norm = path.replace('\\', '/')
        return when {
            norm == GUEST_HOME -> home
            norm.startsWith("$GUEST_HOME/") ->
                File(home, norm.removePrefix("$GUEST_HOME/").replace('/', File.separatorChar))
            else -> File(path)
        }
    }

    /**
     * 宿主 `File` → guest 视角路径（在 `home/` 之下才转，其余原样）。
     * 写 `facts.json` 用这个；路径分隔符统一成 `/`（Windows 上跑单测也要得到 `/root/...`）。
     */
    fun toGuestPath(f: File, root: File): String {
        // 不在 home 之下时也要把分隔符归一成 `/`：这份字符串是给 proot 里的 hermes 读的，
        // 而 Windows 上 `File("/workspace/uv.lock").path` 会变成 `\workspace\uv.lock`。
        val home = (root.parentFile ?: return f.path.replace(File.separatorChar, '/')).absoluteFile
        val rel = f.absoluteFile.relativeToOrNull(home)
            ?: return f.path.replace(File.separatorChar, '/')
        val seg = rel.path
        if (seg.isEmpty() || seg == ".") return GUEST_HOME
        if (seg.startsWith("..")) return f.path.replace(File.separatorChar, '/')
        return "$GUEST_HOME/${seg.replace(File.separatorChar, '/')}"
    }

    /**
     * 体检结论。
     *
     * @param installed `installs/` 是否存在（没装 Hermes 就不是问题）
     * @param ok 依赖环境可用（含源码锁在、无陈旧标记）
     * @param detail 给用户看的一句话
     * @param recordedEnv facts.json 里记录的依赖环境路径（诊断用）
     * @param canRepairOnHost 宿主侧纯文件就能修好（有完整代可指过去 / 只需清标记）
     * @param sourceLockMissing `hermes-agent/uv.lock` 不在（每次启动会报警告）
     * @param staleLocks 更新中断留下的标记文件个数
     */
    data class State(
        val installed: Boolean,
        val ok: Boolean,
        val detail: String,
        val recordedEnv: String?,
        val canRepairOnHost: Boolean,
        val sourceLockMissing: Boolean,
        val staleLocks: Int,
        /** `facts.json` 里记的是宿主视角路径（proot 里看不见）——见对象头的 E-066 说明。 */
        val hostViewRecord: Boolean = false,
    )

    /** JVM 单测的中文兜底（无 Android 运行时取不到资源；与 hermes_* 资源条目一一对应）。 */
    private fun hermesFallback(id: Int, vararg args: Any): String {
        val zh = mapOf(
            R.string.hermes_not_installed to "未安装 Hermes，跳过",
            R.string.hermes_record_host_path to "依赖环境记录写的是宿主路径（proot 里看不见），可一键修正（盘上有可用的代）",
            R.string.hermes_record_broken to "依赖环境记录指向不存在的目录，可一键修正（盘上有可用的代）",
            R.string.hermes_record_lost to "依赖环境已丢失，需在终端重建（点「修复」会在终端里跑，过程可见）",
            R.string.hermes_no_record to "尚未登记依赖环境（安装可能没跑完），需在终端重建",
            R.string.hermes_lock_missing to "源码锁 uv.lock 缺失（每次启动会报警告），可在终端一键补回",
            R.string.hermes_ok to "依赖环境记录有效",
        )
        var out = zh[id] ?: ""
        args.forEachIndexed { i, a ->
            out = out.replace("%${i + 1}\$d", a.toString()).replace("%${i + 1}\$s", a.toString())
        }
        return out
    }

    fun inspect(ctx: Context, res: android.content.res.Resources? = null): State =
        inspect(hermesHome(ctx), res)

    /**
     * 宿主侧只读判定（纯文件，可单测）。`root` = `.hermes` 目录。
     *
     * [res] 传 `ctx.resources` 即随界面语言（detail 进 EnvHealth 体检表）；传 null（单测）回退中文。
     */
    fun inspect(root: File, res: android.content.res.Resources? = null): State {
        fun s(id: Int, vararg args: Any): String =
            res?.getString(id, *args) ?: hermesFallback(id, *args)
        val installs = File(root, "installs")
        if (!installs.isDirectory) {
            return State(false, true, s(R.string.hermes_not_installed), null, false, false, 0)
        }
        val stale = staleLockFiles(root).size
        val sourceLockMissing = File(root, "hermes-agent").isDirectory &&
            !File(root, "hermes-agent/uv.lock").isFile
        val complete = completeGenerations(installs)

        var recordedEnv: String? = null
        var anyRecord = false
        var brokenRecord = false
        var hostViewRecord = false
        installDirs(installs).forEach { dir ->
            val facts = File(dir, "facts.json")
            if (!facts.isFile) return@forEach
            val venv = readVenv(facts) ?: return@forEach
            val env = venv.first ?: return@forEach
            anyRecord = true
            if (recordedEnv == null) recordedEnv = env
            if (!isGuestViewPath(env)) hostViewRecord = true
            if (!venvUsable(env, root)) brokenRecord = true
        }

        val hostFixable = when {
            // 有完整代可指过去 → 改写记录即可；一代都没有 → 只能进 guest 重建
            brokenRecord -> complete.isNotEmpty()
            // 压根没有记录可改（facts.json 不在或没写 venv）→ 也得进 guest 重建
            !anyRecord -> false
            // git checkout 只能在 guest 里做
            sourceLockMissing -> false
            // 删陈旧标记是纯文件操作
            stale > 0 -> true
            else -> false
        }

        // 2026-10-11（用户 m01758）：`stale > 0` 不再算故障——标记文件只是"上次更新被打断"的
        // 残渣，环境本身是好的（真机实测 hermes 照常起 TUI），打红叉会把人引去重建一个没坏的环境。
        // 清理入口照旧（见 hostFixable 的 stale 分支与设置页按钮）。
        val ok = anyRecord && !brokenRecord && !sourceLockMissing
        val detail = when {
            brokenRecord && hostViewRecord && complete.isNotEmpty() ->
                s(R.string.hermes_record_host_path)
            brokenRecord && complete.isNotEmpty() -> s(R.string.hermes_record_broken)
            brokenRecord -> s(R.string.hermes_record_lost)
            !anyRecord -> s(R.string.hermes_no_record)
            sourceLockMissing -> s(R.string.hermes_lock_missing)
            // 134 批（lint PluralsCandidate）：改成 plurals；无资源的 JVM 单测走同一句中文兜底。
            stale > 0 -> res?.getQuantityString(R.plurals.hermes_ok_stale, stale, stale)
                ?: "依赖环境记录有效（另有 $stale 个更新中断留下的标记文件，可一键清理）"
            else -> s(R.string.hermes_ok)
        }
        if (!ok) {
            // 误报排查靠这行（用户 2026-10-11 报「依赖环境是好的但还是红叉」）：判定只看文件，
            // 单测覆盖不到真机那套目录布局，所以把每条判据的原始读数一并记进运行日志。
            val envDir = recordedEnv?.let { toHostFile(it, root) }
            val genDir = envDir?.parentFile
            val envOk = envDir?.isDirectory == true
            val pyvenvOk = envDir?.let { File(it, "pyvenv.cfg").isFile } == true
            val genNames = genDir?.list()?.sorted()?.joinToString(",") ?: "-"
            val wsNames = File(genDir, "workspace").list()?.sorted()?.joinToString(",") ?: "-"
            val toolNames = File(root, "tools").list()?.sorted()?.joinToString(",") ?: "-"
            val cacheNames = File(root.parentFile ?: root, ".cache").list()?.sorted()?.joinToString(",") ?: "-"
            RunLog.log(
                "HermesEnv 诊断 ok=false anyRecord=$anyRecord brokenRecord=$brokenRecord" +
                    " hostViewRecord=$hostViewRecord sourceLockMissing=$sourceLockMissing stale=$stale" +
                    " completeGens=${complete.size} recordedEnv=${recordedEnv ?: "-"}" +
                    " envDir=$envOk pyvenv=$pyvenvOk" +
                    " gen=[$genNames] workspace=[$wsNames] tools=[$toolNames] cache=[$cacheNames]" +
                    " detail=$detail"
            )
        }
        return State(true, ok, detail, recordedEnv, hostFixable, sourceLockMissing, stale, hostViewRecord)
    }

    /**
     * 宿主侧纯文件修复（返回是否真的改了东西）：
     *
     * 1. `facts.json` 记的依赖代不存在 → 指针改成盘上真实存在的完整代；一代都没有就把这条
     *    失效记录**备份后删掉**，让 guest 里的 `hermes pm repair` 能重新登记
     *    （记录在时 `pm repair` 会以 "recorded dependency lock is missing" 拒绝重建）；
     * 2. 删掉更新中断留下的标记文件（`.recovery.lock` / `.repair-incomplete` /
     *    `.hermes-update-in-progress.lock`）。
     *
     * 备份一律落在原目录（`facts.json.bak-证道<时间戳>`），不删用户数据。
     * ⚠️ 别在 `hermes pm repair` 正跑的时候点：本函数会删更新/修复的进行中标记。
     */
    fun repairOnHost(root: File): Boolean {
        var changed = false
        val installs = File(root, "installs")
        val complete = completeGenerations(installs)
        // B-补-24（2026-10-16）：共享 formatter（旧写法每次新建 SimpleDateFormat）
        val ts = TimeFormats.fileStamp()

        installDirs(installs).forEach { dir ->
            val facts = File(dir, "facts.json")
            if (!facts.isFile) return@forEach
            val venv = readVenv(facts) ?: return@forEach
            val env = venv.first ?: return@forEach
            if (venvUsable(env, root)) return@forEach

            runCatching { facts.copyTo(File(dir, "facts.json.bak-证道$ts"), overwrite = true) }
            val target = complete.maxByOrNull { it.lastModified() }
            if (target != null) {
                val moved = runCatching {
                    val json = JSONObject(facts.readText())
                    val packages = json.optJSONObject("packages") ?: JSONObject().also { json.put("packages", it) }
                    val venvObj = packages.optJSONObject("venv") ?: JSONObject().also { packages.put("venv", it) }
                    // ⚠️ 必须写 **guest 视角**（`/root/...`）：这份文件是给 proot 里的 hermes 读的，
                    // 写宿主路径会让它以为"环境在安装目录之外"（ERRATA E-066）。
                    venvObj.put("environment", toGuestPath(File(target, "venv"), root))
                    File(target, "workspace/uv.lock").takeIf { it.isFile }?.let {
                        venvObj.put("resolved_lock", toGuestPath(it, root))
                    }
                    facts.writeText(json.toString(2))
                    true
                }.getOrDefault(false)
                if (moved) {
                    RunLog.log("HermesEnv: 依赖环境记录已改指存在的代 ${target.name}（写成 guest 视角路径）")
                    changed = true
                }
            } else {
                // 一代都没有：留着这条记录会让 pm repair 直接拒绝重建
                val dropped = runCatching { facts.delete() }.getOrDefault(false)
                if (dropped) {
                    RunLog.log("HermesEnv: 已删失效的依赖环境记录（备份 facts.json.bak-证道$ts），等 guest 重建")
                    changed = true
                }
            }
        }

        staleLockFiles(root).forEach { f ->
            if (runCatching { f.delete() }.getOrDefault(false)) {
                RunLog.log("HermesEnv: 清掉陈旧标记 ${f.name}")
                changed = true
            }
        }
        return changed
    }

    /**
     * 把修复脚本写进 **App 私有目录**（guest 内 `/root/.zhengdao/scripts/`），返回是否成功。
     *
     * 2026-10-10（P3-2）：落点从工作区搬到这里——这份脚本要被 `bash` 执行，而工作区
     * （共享存储）里的文件任何 App 都改得动。正文取自 APK 内置 raw 资源，不联网。
     */
    fun writeRepairScript(ctx: Context): Boolean = runCatching {
        val dir = ZhengdaoDirs.hostPrivateScriptsDir(ctx)
        if (!dir.isDirectory && !dir.mkdirs()) return false
        File(dir, "hermes-env-repair.sh").writeText(readRepairScript(ctx))
        true
    }.getOrElse {
        RunLog.log("HermesEnv: 修复脚本落盘失败：${it.message}")
        false
    }

    /** 脚本正文（`res/raw/hermes_env_repair.sh`，纯 shell 便于直接审阅）。 */
    fun readRepairScript(ctx: Context): String =
        ctx.resources.openRawResource(com.example.zhengdao.termcore.R.raw.hermes_env_repair)
            .bufferedReader().use { it.readText() }

    // ── 内部：解析与扫描 ────────────────────────────────────────────────

    private fun installDirs(installs: File): List<File> =
        installs.listFiles { f: File -> f.isDirectory }?.sortedBy { it.name } ?: emptyList()

    /** 读 `facts.json` 里的 `packages.venv`（environment, resolved_lock）；读不动/没有则 null。 */
    internal fun readVenv(facts: File): Pair<String?, String?>? = runCatching {
        val json = JSONObject(facts.readText())
        val venv = json.optJSONObject("packages")?.optJSONObject("venv") ?: return null
        val env = venv.optString("environment").takeIf { it.isNotEmpty() }
        val lock = venv.optString("resolved_lock").takeIf { it.isNotEmpty() }
        env to lock
    }.getOrNull()

    /**
     * 记录可用 = **guest 视角**的路径 + 环境目录在且含 `pyvenv.cfg`。
     *
     * 2026-10-11（真机 + 用户 m01758「依赖环境是好的但是还是会出现红叉」）：这里**不再**要求
     * `facts.json` 里记的 `resolved_lock` 文件存在。hermes 新版布局把一代目录的 `workspace/`
     * 放成**源码树**（`pyproject.toml` / `setup.py` / `hermes_agent.egg-info` …），里面并没有
     * `uv.lock`；真机上 hermes 照常起 TUI、用户也实测可用，只因为这条判据把**好环境**判成
     * 「依赖环境已丢失」。锁文件在不在由 [State.sourceLockMissing]
     * （`~/.hermes/hermes-agent/uv.lock`）单独管。
     */
    internal fun venvUsable(env: String?, root: File): Boolean {
        if (env == null) return false
        // 宿主视角的路径（老版本 App 修记录时写坏的）在 proot 里根本不存在，
        // 对 hermes 来说等于"环境丢了"——必须当成坏记录改回 guest 视角（ERRATA E-066）。
        if (!isGuestViewPath(env)) return false
        return File(toHostFile(env, root), "pyvenv.cfg").isFile
    }

    /**
     * 盘上**完整**的依赖代：`installs/<hash>/environments/<代>/venv/pyvenv.cfg`
     * 与 `.../workspace/uv.lock` 都在。只有完整的代才敢把记录指过去
     * （`pm/packages.py` 的 repair 路径要求记录里的锁文件真实存在）。
     */
    internal fun completeGenerations(installs: File): List<File> =
        installDirs(installs).flatMap { dir ->
            File(dir, "environments").listFiles { f: File -> f.isDirectory }?.toList() ?: emptyList()
        }.filter { gen ->
            File(gen, "venv/pyvenv.cfg").isFile && File(gen, "workspace/uv.lock").isFile
        }

    /** 更新/修复中断留下的标记文件（存在才返回）。 */
    internal fun staleLockFiles(root: File): List<File> {
        val names = listOf(".recovery.lock", ".repair-incomplete")
        val out = mutableListOf<File>()
        installDirs(File(root, "installs")).forEach { dir ->
            names.forEach { n -> File(dir, n).takeIf { it.isFile }?.let { out.add(it) } }
        }
        names.forEach { n -> File(root, n).takeIf { it.isFile }?.let { out.add(it) } }
        File(root, ".hermes-update-in-progress.lock").takeIf { it.isFile }?.let { out.add(it) }
        return out
    }

    // ── 旧依赖代清理（Issue #8 A，2026-10-10）────────────────────────────

    private fun canonical(f: File): String =
        runCatching { f.canonicalPath }.getOrDefault(f.absolutePath)

    private fun isCompleteGeneration(gen: File): Boolean =
        File(gen, "venv/pyvenv.cfg").isFile && File(gen, "workspace/uv.lock").isFile

    /**
     * 可以安全删掉的"旧代"（Issue #8 A）。
     *
     * 真机实测（2026-10-09）：`installs/<hash>/environments/<代>` 下堆了 4 代（351M + 358M + 358M + 25M），
     * 而 `facts.json` 只指向其中一代 ⇒ 约 734M 是死的。App 此前只改指针、从不删旧代。
     *
     * 保留策略（保守到"删完 hermes 仍能跑"）：
     * 1. `facts.json` 指向的那一代**永远保留**；
     * 2. 每个 install 里按 mtime 最新的 [keepExtra] 代也保留（默认 1 ⇒ 刚换完代还能回退一次）；真机教训（2026-10-09）：三代目录 mtime 常常同秒，
     *    `sortedByDescending { lastModified() }` 打平时稳定排序取到目录序第一个（恰好是当前代）⇒"额外留一代"白设；
     *    故同 mtime 时再按名字倒序兜底（确定性，且通常落到最新建的那一代）。
     * 3. **记录读不出来（facts.json 缺失/坏）时，这个 install 一律不碰**；
     * 4. **只有在这两拨保留里至少还剩一代"完整代"时才删**（[isCompleteGeneration]：
     *    `venv/pyvenv.cfg` + `workspace/uv.lock` 都在）——否则宁可一个都不删；
     * 5. 只删长得像代目录（含 `venv` 或 `workspace`）的目录，`environments` 下的别的东西不碰。
     */
    fun prunableGenerations(root: File, keepExtra: Int = 1): List<File> {
        CoreNative.op("hermes.prunable", root.absolutePath, keepExtra.toString())?.let { out ->
            return if (out.isEmpty()) emptyList() else out.split('\n').map { File(it) }
        }
        val out = ArrayList<File>()
        installDirs(File(root, "installs")).forEach { dir ->
            val env = readVenv(File(dir, "facts.json"))?.first ?: return@forEach
            val gens = File(dir, "environments").listFiles { f: File -> f.isDirectory }?.toList()
                ?: return@forEach
            val keep = HashSet<String>()
            toHostFile(env, root).parentFile?.let { keep += canonical(it) }
            gens.sortedWith(compareByDescending<File> { it.lastModified() }.thenByDescending { it.name })
                .take(keepExtra.coerceAtLeast(0))
                .forEach { keep += canonical(it) }
            val survivors = gens.filter { canonical(it) in keep }
            if (survivors.none { isCompleteGeneration(it) }) return@forEach
            gens.filter { canonical(it) !in keep }
                .filter { File(it, "venv").isDirectory || File(it, "workspace").isDirectory }
                .forEach { out += it }
        }
        return out
    }

    /** 死代总体积（MB）：只读，给界面显示"可省多少"。 */
    fun deadGenerationsMb(root: File, keepExtra: Int = 1): Long =
        prunableGenerations(root, keepExtra).sumOf { CacheCleaner.fileLengths(it) } / 1048576

    /**
     * 删掉死代，返回 `删了几代 to 释放字节`。
     *
     * 删除用 [CacheCleaner.deleteTree]（宿主侧递归删、不跟随软链，与 E-067 的 Agent 包缓存同一把刀）。
     * 调用方删完应当再跑一次 [inspect]（`hermes -z ping` 才算真绿，见 ERRATA E-066 的教训）。
     */
    fun pruneGenerations(root: File, keepExtra: Int = 1): Pair<Int, Long> {
        CoreNative.op("hermes.prune", root.absolutePath, keepExtra.toString())?.let { out ->
            val p = out.split('\t')
            val n = p.getOrNull(0)?.toIntOrNull() ?: 0
            val freed = p.getOrNull(1)?.toLongOrNull() ?: 0L
            if (n > 0) RunLog.log("hermes 旧依赖代清理: 删除 $n 代，释放 ${freed / 1048576}MB（Rust）")
            return n to freed
        }
        var n = 0
        var freed = 0L
        prunableGenerations(root, keepExtra).forEach { gen ->
            val before = CacheCleaner.fileLengths(gen)
            if (CacheCleaner.deleteTree(gen)) {
                n++
                freed += before
            }
        }
        if (n > 0) RunLog.log("hermes 旧依赖代清理: 删除 $n 代，释放 ${freed / 1048576}MB")
        return n to freed
    }
}
