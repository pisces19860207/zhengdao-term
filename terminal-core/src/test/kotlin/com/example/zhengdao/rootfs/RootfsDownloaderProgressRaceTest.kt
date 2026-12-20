// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File
import java.io.FileNotFoundException
import java.nio.file.Files

/**
 * 进度轮询读 `.part.total` 的 TOCTOU 回归（真机 2026-12-20 镜像兜底下载 100% 后复现）：
 * Rust 下载成功后会把 `.part.total` 删掉再改名归档；轮询线程恰好在两步之间读到
 * FileNotFoundException，旧实现把异常抛到安装流程，误报「安装失败：文件找不到」。
 * 标记只影响进度展示，任何读取失败都必须退化为 -1，绝不能让已成功的下载失败。
 */
class RootfsDownloaderProgressRaceTest {

    @Test
    fun `标记合法时返回总长`() {
        val dir = Files.createTempDirectory("zd-dl-marker").toFile()
        try {
            val marker = File(dir, "debian.tar.zst.part.total")
            marker.writeText("201999860\n")
            assertEquals(201_999_860L, RootfsDownloader.readMarkerTotal(marker))
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `标记不存在返回 -1`() {
        val dir = Files.createTempDirectory("zd-dl-marker").toFile()
        try {
            assertEquals(-1L, RootfsDownloader.readMarkerTotal(File(dir, "missing.total")))
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `isFile 后文件被删的竞态不得抛出`() {
        val dir = Files.createTempDirectory("zd-dl-marker").toFile()
        try {
            val marker = File(dir, "debian.tar.zst.part.total")
            marker.writeText("201999860")
            // 模拟 Rust 在 isFile 检查之后、readText 之前删掉标记的精确窗口。
            val total = RootfsDownloader.readMarkerTotal(marker) {
                throw FileNotFoundException("${marker.path}: open failed: ENOENT")
            }
            assertEquals(-1L, total)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `空内容或半截写入返回 -1`() {
        val dir = Files.createTempDirectory("zd-dl-marker").toFile()
        try {
            val marker = File(dir, "debian.tar.zst.part.total")
            marker.writeText("")
            assertEquals(-1L, RootfsDownloader.readMarkerTotal(marker))
            marker.writeText("20x")
            assertEquals(-1L, RootfsDownloader.readMarkerTotal(marker))
        } finally {
            dir.deleteRecursively()
        }
    }
}