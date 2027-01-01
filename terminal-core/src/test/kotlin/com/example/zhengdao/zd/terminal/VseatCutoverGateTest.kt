// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class VseatCutoverGateTest {
    @Test
    fun qaSwitchIsNeverEnabledInReleaseOrDebug() {
        assertFalse("VSEAT_QA 仅 QA 变体为 true", VseatCutover.QA_SWITCH)
    }

    @Test
    fun productionReleaseDefaultsToVseatAndFailClosedWithoutRootfs() {
        if (VseatCutover.PRODUCTION_DEFAULT) {
            assertTrue(VseatCutover.ENABLED)
            try {
                VseatCutover.requireRootfsReady(false, "生产")
                fail("rootfs 未安装必须 fail-closed")
            } catch (e: IllegalStateException) {
                assertTrue(e.message!!.contains("拒绝回退"))
            }
            VseatCutover.requireRootfsReady(true, "生产")
        } else {
            // debug 构建保留旧路径本地调试能力；QA 路径仍由 VSEAT_QA 独立控制。
            assertFalse(VseatCutover.ENABLED)
            try {
                VseatCutover.requireRootfsReady(false, "QA")
                fail("即便在旧路径，vseat 判据本身也必须 fail-closed")
            } catch (e: IllegalStateException) {
                assertTrue(e.message!!.contains("拒绝回退"))
            }
        }
    }
}
