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

    private fun ekuOid(name: String): String = when (name) {
        "serverAuth" -> "1.3.6.1.5.5.7.3.1"
        "clientAuth" -> "1.3.6.1.5.5.7.3.2"
        "codeSigning" -> "1.3.6.1.5.5.7.3.3"
        "emailProtection" -> "1.3.6.1.5.5.7.3.4"
        "timeStamping" -> "1.3.6.1.5.5.7.3.8"
        "ocspSigning" -> "1.3.6.1.5.5.7.3.9"
        else -> name
    }

    /** allowedEkus 为空或叶证书没有 EKU 扩展（RFC 5280 视为不限制）时通过；否则必须命中其一。 */
    internal fun ekuAllowed(leaf: X509Certificate, allowedEkus: Array<String>): Boolean {
        if (allowedEkus.isEmpty()) return true
        val present = try {
            leaf.extendedKeyUsage
        } catch (e: CertificateParsingException) {
            return false
        } ?: return true
        val wanted = allowedEkus.map { ekuOid(it) }.toSet()
        return present.any { it in wanted }
    }

    /** 将系统 TrustManager 抛出的各类异常归档为 rustls-platform-verifier 的 code。 */
    internal fun classifyTrustFailure(e: Throwable): VerificationResult = when (e) {
        is CertificateExpiredException -> VerificationResult(2, e.message ?: "证书过期")
        is CertificateNotYetValidException -> VerificationResult(2, e.message ?: "证书尚未生效")
        is CertificateRevokedException -> VerificationResult(4, e.message ?: "证书已吊销")
        is CertPathValidatorException ->
            if (e.reason == CertPathValidatorException.BasicReason.REVOKED) {
                VerificationResult(4, e.message ?: "证书已吊销")
            } else {
                VerificationResult(3, e.message ?: e.javaClass.simpleName)
            }
        is CertificateParsingException -> VerificationResult(5, e.message ?: "证书编码错误")
        is CertificateException -> VerificationResult(3, e.message ?: e.javaClass.simpleName)
        else -> VerificationResult(3, "${e.javaClass.simpleName}: ${e.message}")
    }

    /**
     * 平台校验语义（与 rustls-platform-verifier 0.6.2 的 Android 反射接口对齐）：
     * - 证书链、主机名、当前有效期与吊销策略全部委托 Android 系统
     *   X509TrustManagerExtensions.checkServerTrusted；系统证书库/用户 CA 变化由系统 TrustManager 生效。
     * - `now` 与 `ocspResponse` 是上游统一接口参数（Android 分支会把它们传进来），本薄桥不直接使用：
     *   系统 TrustManager 没有注入校验时间或 OCSP 响应的槽位，实际按 Android 系统时钟与平台吊销策略
     *   （证书里的 OCSP/CRL 分发信息由平台处理）校验；不是本桥自行忽略或绕过。
     * - 因此 JVM 单测只证明错误分类/EKU 逻辑；正确 CA、错误域名、过期、吊销、不受信任 CA 等
     *   系统 TrustManager 端到端矩阵仍需真实 Android 设备验收，不能由 JVM 单测替代。
     */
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
        if (!ekuAllowed(chain[0], allowedEkus)) {
            Log.w(TAG, "叶证书 EKU 不在允许集合: $serverName")
            return VerificationResult(3, "证书扩展密钥用法不允许服务器认证")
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
        } catch (t: Throwable) {
            val result = classifyTrustFailure(t)
            Log.w(TAG, "证书校验失败: $serverName code=${result.code}: ${t.javaClass.simpleName}: ${t.message}")
            result
        }
    }
}