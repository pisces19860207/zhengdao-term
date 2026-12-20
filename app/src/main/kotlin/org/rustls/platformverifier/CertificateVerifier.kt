// 独立开发声明：本文件为本项目原创，不拷贝第三方源码。
//
// rustls-platform-verifier（Rust 侧）在 Android 上按类名/方法名反射本类，并直接读取
// VerificationResult.code / message。上游 AAR 0.1.1 在 Android 17（SDK 37）上会在
// checkServerTrusted 通过之后再用 PKIXBuilderParameters(AndroidCAStore) 重建/校验链，
// 该步在 Android 17 抛 CertPathValidatorException 并被上游一律映射成 Revoked，导致
// 所有 HTTPS 都失败。这里以系统 TrustManager 的结果为信任根，不再用 AndroidCAStore
// 重建链；仅在上游实际传入装订 OCSP 响应时，对系统已返回的 validChain 做一次隔离的
// PKIXRevocationChecker 校验，消费该响应；未装订时不启动第二次 PKIX 校链。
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
import java.security.cert.CertPathValidator
import java.security.cert.CertPathValidatorException
import java.security.cert.PKIXParameters
import java.security.cert.PKIXRevocationChecker
import java.security.cert.TrustAnchor
import java.security.cert.X509Certificate
import java.util.Date
import java.util.EnumSet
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

    internal enum class StapledOcspStatus { VALID, REVOKED, INVALID }

    internal data class StapledOcspResult(
        val status: StapledOcspStatus,
        val message: String? = null,
    )

    /** 用上游传入的校验时间检查叶证书有效期；返回 null 表示有效。 */
    internal fun checkLeafValidityAt(leaf: X509Certificate, nowMillis: Long): VerificationResult? = try {
        leaf.checkValidity(Date(nowMillis))
        null
    } catch (e: Throwable) {
        classifyTrustFailure(e)
    }

    private fun isRevocationFailure(t: Throwable): Boolean {
        var cur: Throwable? = t
        var depth = 0
        while (cur != null && depth < 8) {
            if (cur is CertificateRevokedException) return true
            if (cur is CertPathValidatorException &&
                cur.reason == CertPathValidatorException.BasicReason.REVOKED
            ) return true
            cur = cur.cause
            depth++
        }
        return false
    }

    /**
     * 消费上游装订的 OCSP 响应：仅对系统 TrustManager 已经验证通过的链，用显式 TrustAnchor
     * 运行 PKIXRevocationChecker（不访问 AndroidCAStore / 不重建证书链），并校验响应签名、
     * CertID、thisUpdate/nextUpdate（以 nowMillis 为当前时间）与吊销状态。
     * 无装订响应返回 null；有响应但无效/过期/签发给其他证书时返回 INVALID（fail-closed）。
     */
    internal fun verifyStapledOcsp(
        validChain: List<X509Certificate>,
        ocspResponse: ByteArray?,
        nowMillis: Long,
    ): StapledOcspResult? {
        if (ocspResponse == null || ocspResponse.isEmpty()) return null
        if (validChain.size < 2) {
            return StapledOcspResult(StapledOcspStatus.INVALID, "证书链缺少签发者，无法校验 OCSP")
        }
        val leaf = validChain.first()
        val anchorCert = validChain.last()
        return try {
            val validator = CertPathValidator.getInstance("PKIX")
            val checker = validator.revocationChecker as? PKIXRevocationChecker
                ?: return StapledOcspResult(StapledOcspStatus.INVALID, "平台 PKIX 实现不支持吊销检查")
            checker.options = EnumSet.of(PKIXRevocationChecker.Option.ONLY_END_ENTITY)
            checker.ocspResponses = mapOf(leaf to ocspResponse)
            val params = PKIXParameters(setOf(TrustAnchor(anchorCert, null))).apply {
                isRevocationEnabled = false
                certPathCheckers = listOf(checker)
                date = Date(nowMillis)
            }
            val cf = CertificateFactory.getInstance("X.509")
            val path = cf.generateCertPath(validChain)
            validator.validate(path, params)
            StapledOcspResult(StapledOcspStatus.VALID)
        } catch (t: Throwable) {
            if (isRevocationFailure(t)) {
                StapledOcspResult(StapledOcspStatus.REVOKED, t.message)
            } else {
                StapledOcspResult(
                    StapledOcspStatus.INVALID,
                    "${t.javaClass.simpleName}: ${t.message}",
                )
            }
        }
    }

    /**
     * 平台校验语义（与 rustls-platform-verifier 0.6.2 的 Android 反射接口对齐）：
     * - 证书链、有效期、EKU 与信任锚由 Android 系统 TrustManagerExtensions.checkServerTrusted 校验；
     *   系统证书库/用户 CA 变化由系统 TrustManager 生效。`serverName` 传入系统 TrustManager 只用于
     *   证书钉扎/按主机策略；Android 17 实测该层不校验主机名，错误域名由上层 rustls-platform-verifier
     *   在 code=0 后调用 `rustls::client::verify_server_name` 拒绝（见 FEATURE-LEDGER §6.9）。
     * - `now`（毫秒时间戳）实际参与：先用它检查叶证书有效期，并在校验装订 OCSP 响应时作为当前时间。
     * - `ocspResponse` 不为空时，对系统已验证链执行隔离的 PKIXRevocationChecker 校验并消费响应；
     *   报告已吊销返回 code=4，响应无效/过期返回 code=3（fail-closed）。
     * - 无装订响应时不启动第二次 PKIX 校链；Android 17 实测系统 TrustManager 默认不做 CRL/无装订 OCSP
     *   的吊销检查，CRL 由平台 PKIXRevocationChecker 显式加载分发点验证；本桥仅消费装订 OCSP。
     */
    @JvmStatic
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
        checkLeafValidityAt(chain[0], now)?.let { result ->
            Log.w(TAG, "叶证书在指定校验时间无效: $serverName code=${result.code}")
            return result
        }
        val tm = systemTrustManager ?: return VerificationResult(1, "系统 TrustManager 不可用")
        return try {
            val valid = tm.checkServerTrusted(chain.toTypedArray(), authType, serverName)
            if (valid.isNullOrEmpty()) {
                Log.w(TAG, "系统 TrustManager 返回空链: $serverName")
                VerificationResult(3, "系统 TrustManager 未返回已验证链")
            } else {
                when (val ocsp = verifyStapledOcsp(valid, ocspResponse, now)) {
                    null -> VerificationResult(0, null)
                    else -> when (ocsp.status) {
                        StapledOcspStatus.VALID -> VerificationResult(0, null)
                        StapledOcspStatus.REVOKED -> {
                            Log.w(TAG, "装订 OCSP 报告证书已吊销: $serverName: ${ocsp.message}")
                            VerificationResult(4, "装订 OCSP 响应报告证书已吊销")
                        }
                        StapledOcspStatus.INVALID -> {
                            Log.w(TAG, "装订 OCSP 响应无效: $serverName: ${ocsp.message}")
                            VerificationResult(3, "装订 OCSP 响应无效: ${ocsp.message}")
                        }
                    }
                }
            }
        } catch (t: Throwable) {
            val result = classifyTrustFailure(t)
            Log.w(TAG, "证书校验失败: $serverName code=${result.code}: ${t.javaClass.simpleName}: ${t.message}")
            result
        }
    }
}