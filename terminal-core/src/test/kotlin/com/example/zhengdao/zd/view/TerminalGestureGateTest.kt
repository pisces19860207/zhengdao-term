// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view

import com.example.zhengdao.SrcRoots

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * `TerminalGestureController` 守卫的文本门禁（2026-12-17 迁 Kotlin 后同步）。
 * 断言的是「守卫还在源码里」：选词态不滚、鼠标源排除、onFling 异步帧判空、滚轮封顶口径。
 */
class TerminalGestureGateTest {

    private fun sourceFile(): File = SrcRoots.find("src/main/kotlin/com/example/zhengdao/zd/view/TerminalGestureController.kt")

    private val source: String by lazy { sourceFile().readText() }

    private fun methodBody(signature: String): String {
        val start = source.indexOf(signature)
        assertTrue("源码里找不到方法：$signature（文件：${sourceFile().path}）", start >= 0)
        val next = source.indexOf("\n    override fun ", start + signature.length)
        return source.substring(start, if (next > 0) next else source.length)
    }

    @Test
    fun `鼠标跟踪分支必须排除鼠标源`() {
        val onScroll = methodBody("override fun onScroll(")
        assertTrue(
            "onScroll() 的鼠标跟踪分支丢了 !e.isFromSource(InputDevice.SOURCE_MOUSE) ⇒ 外接鼠标拖动会被当成滚轮，一事两报",
            onScroll.contains("isMouseTrackingActive && !e.isFromSource(InputDevice.SOURCE_MOUSE)")
        )
    }

    @Test
    fun `onFling 必须判选词态`() {
        val onFling = methodBody("override fun onFling(")
        assertTrue(
            "onFling() 没判 isSelectingText() ⇒ 选词时拖手柄会把终端一起滚走",
            onFling.contains("isSelectingText()")
        )
    }

    @Test
    fun `那句说错的注释不该再出现`() {
        assertFalse(
            "「只有这里漏判」是错的——留着会误导下一个人",
            source.contains("只有这里漏判")
        )
    }

    @Test
    fun `onFling 的异步 Runnable 必须判 emulator 空`() {
        val onFling = methodBody("override fun onFling(")
        assertTrue(
            "onFling 的 Runnable 没判 mView.mEmulator == null ⇒ attachSession 置空后触发 NPE",
            onFling.contains("if (mView.mEmulator == null)")
        )
        assertTrue(
            "空判分支必须 abortAnimation 并返回",
            onFling.contains("mScroller.abortAnimation()")
        )
    }

    @Test
    fun `滚轮封顶口径必须与实现一致（每次回调，非一次手势）`() {
        val idx = source.lastIndexOf("MAX_WHEEL_ROWS = 10")
        assertTrue("源码里找不到 MAX_WHEEL_ROWS = 10", idx > 0)
        val kdoc = source.substring(0, idx)
        assertFalse(
            "KDoc 又写成「一次手势最多」了——实现是每次回调封顶，手势级无硬上限",
            kdoc.contains("一次手势**最多向 guest 转发")
        )
        assertTrue(
            "KDoc 必须写明「每次 onScroll 回调」",
            kdoc.contains("每次 onScroll 回调")
        )
    }
}
