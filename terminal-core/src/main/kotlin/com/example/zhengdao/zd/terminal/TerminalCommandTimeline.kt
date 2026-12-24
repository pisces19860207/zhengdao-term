// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/**
 * 终端命令时间线（进程内、内存态，最多保留 [maxEntries] 条，最新的在最前）。
 *
 * 纯 Kotlin，不依赖 Android/Compose；界面通过 [addListener] 订阅快照变化。
 * 所有写操作来自主线程的语义标记回调；读写都用同一把锁保护，避免面板重组时读到半更新列表。
 */
class TerminalCommandTimeline(
    private val maxEntries: Int = DEFAULT_MAX_ENTRIES,
    private val nowMs: () -> Long = System::currentTimeMillis,
) {

    data class Entry(
        val id: Long,
        val paneId: Int,
        val command: String,
        val startedAtMs: Long,
        val endedAtMs: Long?,
        val durationMs: Long?,
        val exitCode: Int?,
        val running: Boolean,
    )

    private val lock = Any()
    private val entries = ArrayList<Entry>()
    private val listeners = LinkedHashSet<(List<Entry>) -> Unit>()
    private var nextId = 1L

    fun start(paneId: Int, command: String, startedAtMs: Long): Long {
        val snapshot: List<Entry>
        val id: Long
        synchronized(lock) {
            id = nextId++
            entries.add(
                0,
                Entry(
                    id = id,
                    paneId = paneId,
                    command = command,
                    startedAtMs = startedAtMs,
                    endedAtMs = null,
                    durationMs = null,
                    exitCode = null,
                    running = true,
                ),
            )
            while (entries.size > maxEntries) entries.removeAt(entries.lastIndex)
            snapshot = entries.toList()
        }
        notifyListeners(snapshot)
        return id
    }

    /** 结束该 pane 最近一条运行中的命令；没有则返回 null。 */
    fun finish(paneId: Int, endedAtMs: Long, durationMs: Long, exitCode: Int?): Entry? {
        var updated: Entry? = null
        val snapshot: List<Entry>
        synchronized(lock) {
            val index = entries.indexOfFirst { it.running && it.paneId == paneId }
            if (index < 0) return null
            updated = entries[index].copy(
                endedAtMs = endedAtMs,
                durationMs = durationMs,
                exitCode = exitCode,
                running = false,
            )
            entries[index] = updated!!
            snapshot = entries.toList()
        }
        notifyListeners(snapshot)
        return updated
    }

    /** pane 异常退出（没等到 D 标记）：把运行中的条目标成已结束、退出码未知。 */
    fun abandonPane(paneId: Int) {
        val now = nowMs()
        var changed = false
        val snapshot: List<Entry>
        synchronized(lock) {
            for (i in entries.indices) {
                val e = entries[i]
                if (e.running && e.paneId == paneId) {
                    entries[i] = e.copy(
                        endedAtMs = now,
                        durationMs = (now - e.startedAtMs).coerceAtLeast(0L),
                        exitCode = null,
                        running = false,
                    )
                    changed = true
                }
            }
            snapshot = if (changed) entries.toList() else emptyList()
        }
        if (changed) notifyListeners(snapshot)
    }

    fun clear() {
        val snapshot: List<Entry>
        synchronized(lock) {
            if (entries.isEmpty()) return
            entries.clear()
            snapshot = emptyList()
        }
        notifyListeners(snapshot)
    }

    fun snapshot(): List<Entry> = synchronized(lock) { entries.toList() }

    /** 订阅快照变化；返回取消订阅函数。回调在主线程触发。 */
    fun addListener(listener: (List<Entry>) -> Unit): () -> Unit {
        synchronized(lock) { listeners.add(listener) }
        return {
            synchronized(lock) { listeners.remove(listener) }
        }
    }

    private fun notifyListeners(snapshot: List<Entry>) {
        val copy = synchronized(lock) { listeners.toList() }
        for (listener in copy) listener(snapshot)
    }

    companion object {
        const val DEFAULT_MAX_ENTRIES = 100
    }
}