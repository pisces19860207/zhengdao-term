// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GuestTmpTest {

    @Test
    fun parsesNineColumnStats() {
        val s = GuestTmp.parseStats("1\t1\t12\t3\t4096\t1024\t5\t1\t2")
        assertEquals(
            GuestTmp.Stats(
                created = true,
                chmodded = true,
                scanned = 12,
                deleted = 3,
                freedBytes = 4096,
                remainingBytes = 1024,
                remainingEntries = 5,
                truncated = true,
                skipped = 2,
            ),
            s,
        )
    }

    @Test
    fun rejectsMalformedStats() {
        assertNull(GuestTmp.parseStats(null))
        assertNull(GuestTmp.parseStats(""))
        assertNull(GuestTmp.parseStats("1\t1\t12"))
        assertNull(GuestTmp.parseStats("1\t1\t12\t3\t4096\t1024\t5\t1\tx"))
    }

    @Test
    fun envEntryDefaultsToGuestTmp() {
        assertEquals("TMPDIR=/tmp", GuestTmp.envEntry())
    }

    @Test
    fun flagsAreParsedFromIntegerColumns() {
        val s = GuestTmp.parseStats("0\t0\t0\t0\t0\t0\t0\t0\t0")!!
        assertFalse(s.created)
        assertFalse(s.chmodded)
        assertFalse(s.truncated)
        assertTrue(s.scanned == 0L && s.deleted == 0L && s.skipped == 0L)
    }
}