// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class SessionHostNativeVseatGateTest {
    @Test
    fun defaultEngineIsVseatAndLegacyCanNoLongerBeSelectedWithoutNative() {
        assertEquals(SessionHostNative.ENGINE_VSEAT, SessionHostNative.engine())
        assertFalse(SessionHostNative.setEngine(SessionHostNative.ENGINE_VSEAT))
        assertFalse(SessionHostNative.setEngine(SessionHostNative.ENGINE_LEGACY))
        assertFalse(
            SessionHostNative.configureVseat(
                launcher = "/data/app/libzd_sv_launch.so",
                preload = "/data/app/libzd_sv.so",
                root = "/data/rootfs",
                binds = "/a:/b",
                hostRoot = "",
                seatFile = "/data/seat.bin",
            ),
        )
        assertEquals(SessionHostNative.ENGINE_VSEAT, SessionHostNative.engine())
    }
}
