// 独立开发声明：本文件为本项目原创，不拷贝第三方源码。
//
// rustls-platform-verifier（Rust 侧）在 Android 上按类名/方法名反射本类，并直接读取
// VerificationResult.code / message。上游 AAR 0.1.1 在 Android 17（SDK 37）上会在
// checkServerTrusted 通过之后再做一次 PKIXBuilderParameters(AndroidCAStore) 校链，
// 该步在 Android 17 抛 CertPathValidatorException 并被上游一律映射成 Revoked，导致
// 所有 HTTPS 都失败。这里只保留系统 TrustManager 的校验结果（复用 Android 系统证书库
// 与吊销策略），不再重复做第二遍 PKIX 校链。
package org.rustls.platformverifier

import android.content.Context
import android.net.http.X509TrustManagerExtensions
import android.util.Log
import java.io.ByteArrayInputStream
import java.security.KeyStore
import java.security.cert.CertificateException
import java.security.cert.CertificateExpiredException
import java.security.cert.CertificateFactory
import java.security.cert.CertificateNotYetValidException
import java.security.cert.CertificateParsingException
import java.security.cert.CertificateRevokedException
import java.security.cert.CertPathValidatorException
import java.security.cert.X509Certificate
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager

object CertificateVerifier {
    private const val TAG = "rustls-platform-verifier-android"

    private val systemTrustManager: X509TrustManagerExtensions? by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        createSystemTrustManager()
    }

    private fun createSystemTrustManager(): X509TrustManagerExtensions? {
        val stores = buildList {
            add(null) // 默认系统信任库（含系统/用户 CA 策略）
            runCatching {
                KeyStore.getInstance("AndroidCAStore").apply { load(null) }
            }.onSuccess { add(it) }.onFailure {
                Log.w(TAG, "加载 AndroidCAStore 失败: ${it.javaClass.simpleName}: ${it.message}")
            }
        }
        for (store in stores) {
            val tm = runCatching {
                val tmf = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
                tmf.init(store)
                tmf.trustManagers.filterIsInstance<X509TrustManager>().firstOrNull()
                    ?.let { X509TrustManagerExtensions(it) }
            }.onFailure {
                Log.w(TAG, "创建 TrustManager 失败: ${it.javaClass.simpleName}: ${it.message}")
            }.getOrNull()
            if (tm != null) return tm
        }
        return null
    }

    @JvmStatic
    @Suppress("UNUSED_PARAMETER")
    fun verifyCertificateChain(
        context: Context,
        serverName: String,
        authType: String,
        allowedEkus: Array<String>,
        ocspResponse: ByteArray?,
        now: Long,
        certList: Array<ByteArray>,
    ): VerificationResult {
        if (certList.isEmpty()) return VerificationResult(5, "空证书链")
        val cf = CertificateFactory.getInstance("X.509")
        val chain = ArrayList<X509Certificate>(certList.size)
        for (der in certList) {
            val cert = try {
                cf.generateCertificate(ByteArrayInputStream(der)) as? X509Certificate
            } catch (t: Throwable) {
                Log.w(TAG, "证书 DER 解析失败: ${t.javaClass.simpleName}: ${t.message}")
                return VerificationResult(5, "证书解析失败: ${t.message}")
            } ?: return VerificationResult(5, "证书不是 X.509")
            chain.add(cert)
        }
        val tm = systemTrustManager ?: return VerificationResult(1, "系统 TrustManager 不可用")
        return try {
            val valid = tm.checkServerTrusted(chain.toTypedArray(), authType, serverName)
            if (valid.isNullOrEmpty()) {
                Log.w(TAG, "系统 TrustManager 返回空链: $serverName")
                VerificationResult(3, "系统 TrustManager 未返回已验证链")
            } else {
                VerificationResult(0, null)
            }
        } catch (e: CertificateExpiredException) {
            Log.w(TAG, "证书过期: $serverName: ${e.message}")
            VerificationResult(2, e.message ?: "证书过期")
        } catch (e: CertificateNotYetValidException) {
            Log.w(TAG, "证书尚未生效: $serverName: ${e.message}")
            VerificationResult(2, e.message ?: "证书尚未生效")
        } catch (e: CertificateRevokedException) {
            Log.w(TAG, "证书已吊销: $serverName: ${e.message}")
            VerificationResult(4, e.message ?: "证书已吊销")
        } catch (e: CertificateParsingException) {
            Log.w(TAG, "证书编码错误: $serverName: ${e.message}")
            VerificationResult(5, e.message ?: "证书编码错误")
        } catch (e: CertPathValidatorException) {
            Log.w(TAG, "证书链校验失败: $serverName reason=${e.reason}: ${e.message}")
            if (e.reason == CertPathValidatorException.BasicReason.REVOKED) {
                VerificationResult(4, e.message ?: "证书已吊销")
            } else {
                VerificationResult(3, e.message ?: e.javaClass.simpleName)
            }
        } catch (e: CertificateException) {
            Log.w(TAG, "证书校验失败: $serverName: ${e.javaClass.simpleName}: ${e.message}")
            VerificationResult(3, e.message ?: e.javaClass.simpleName)
        } catch (e: Throwable) {
            Log.w(TAG, "系统证书校验异常: $serverName: ${e.javaClass.simpleName}: ${e.message}")
            VerificationResult(3, "${e.javaClass.simpleName}: ${e.message}")
        }
    }
}