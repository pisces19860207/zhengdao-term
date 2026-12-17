// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view

import android.content.Context
import android.view.View
import android.view.accessibility.AccessibilityManager
import android.view.autofill.AutofillManager
import android.view.autofill.AutofillValue

/**
 * 自动填充 / 无障碍：TerminalView 的 AutoFill API 状态与请求逻辑（证道第一方代码）。
 * 从 TerminalView 原样搬出，零行为变化。
 */
internal class TerminalA11yDelegate(private val mView: TerminalView) {

    private var mAutoFillType = View.AUTOFILL_TYPE_NONE
    private var mAutoFillImportance = View.IMPORTANT_FOR_AUTOFILL_NO
    private var mAutoFillHints: Array<String> = emptyArray()
    private val mAccessibilityEnabled: Boolean

    init {
        val am = mView.context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager
        mAccessibilityEnabled = am.isEnabled
    }

    fun isAccessibilityEnabled(): Boolean = mAccessibilityEnabled

    fun autofill(value: AutofillValue) {
        if (value.isText) {
            mView.mTermSession?.write(value.textValue.toString())
        }
        resetAutoFill()
    }

    fun getAutofillType(): Int = mAutoFillType

    fun getAutofillHints(): Array<String> = mAutoFillHints

    fun getAutofillValue(): AutofillValue = AutofillValue.forText("")

    fun getImportantForAutofill(): Int = mAutoFillImportance

    @Synchronized
    fun resetAutoFill() {
        mAutoFillType = View.AUTOFILL_TYPE_NONE
        mAutoFillImportance = View.IMPORTANT_FOR_AUTOFILL_NO
        mAutoFillHints = emptyArray()
    }

    fun getAutoFillManagerService(): AutofillManager? {
        return try {
            val context = mView.context ?: return null
            context.getSystemService(AutofillManager::class.java)
        } catch (e: Exception) {
            mView.mClient?.logStackTraceWithMessage(LOG_TAG, "Failed to get AutofillManager service", e)
            null
        }
    }

    fun isAutoFillEnabled(): Boolean {
        return try {
            val autofillManager = getAutoFillManagerService()
            autofillManager != null && autofillManager.isEnabled
        } catch (e: Exception) {
            mView.mClient?.logStackTraceWithMessage(LOG_TAG, "Failed to check if Autofill is enabled", e)
            false
        }
    }

    @Synchronized
    fun requestAutoFillUsername() {
        requestAutoFill(arrayOf(View.AUTOFILL_HINT_USERNAME))
    }

    @Synchronized
    fun requestAutoFillPassword() {
        requestAutoFill(arrayOf(View.AUTOFILL_HINT_PASSWORD))
    }

    @Synchronized
    fun requestAutoFill(autoFillHints: Array<String>?) {
        if (autoFillHints == null || autoFillHints.isEmpty()) return
        try {
            val autofillManager = getAutoFillManagerService()
            if (autofillManager != null && autofillManager.isEnabled) {
                mAutoFillType = View.AUTOFILL_TYPE_TEXT
                mAutoFillImportance = View.IMPORTANT_FOR_AUTOFILL_YES
                mAutoFillHints = autoFillHints
                autofillManager.requestAutofill(mView)
            }
        } catch (e: Exception) {
            mView.mClient?.logStackTraceWithMessage(LOG_TAG, "Failed to request Autofill", e)
        }
    }

    @Synchronized
    fun cancelRequestAutoFill() {
        if (mAutoFillType == View.AUTOFILL_TYPE_NONE) return
        try {
            val autofillManager = getAutoFillManagerService()
            if (autofillManager != null && autofillManager.isEnabled) {
                resetAutoFill()
                autofillManager.cancel()
            }
        } catch (e: Exception) {
            mView.mClient?.logStackTraceWithMessage(LOG_TAG, "Failed to cancel Autofill request", e)
        }
    }

    companion object {
        private const val LOG_TAG = "TerminalView"
    }
}
