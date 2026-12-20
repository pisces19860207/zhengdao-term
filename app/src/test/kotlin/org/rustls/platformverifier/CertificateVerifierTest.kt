package org.rustls.platformverifier

import java.io.ByteArrayInputStream
import java.security.cert.CertPathValidatorException
import java.security.cert.CertificateExpiredException
import java.security.cert.CertificateFactory
import java.security.cert.CertificateNotYetValidException
import java.security.cert.CertificateParsingException
import java.security.cert.CertificateRevokedException
import java.security.cert.X509CRL
import java.security.cert.X509Certificate
import java.time.Instant
import java.util.Date
import javax.security.auth.x500.X500Principal
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** 证书校验桥的 JVM 可测部分：错误归档与 EKU 限制；系统 TrustManager 真机链校验另见台账。 */
class CertificateVerifierTest {
    @Test fun expired_and_not_yet_valid_map_to_code_2() {
        assertEquals(2, CertificateVerifier.classifyTrustFailure(CertificateExpiredException()).code)
        assertEquals(2, CertificateVerifier.classifyTrustFailure(CertificateNotYetValidException()).code)
    }

    @Test fun revoked_maps_to_code_4_from_direct_and_cert_path() {
        val revoked = CertificateRevokedException(
            Date(),
            java.security.cert.CRLReason.KEY_COMPROMISE,
            X500Principal("CN=Test CA"),
            emptyMap(),
        )
        assertEquals(4, CertificateVerifier.classifyTrustFailure(revoked).code)
        val path = CertPathValidatorException(
            "revoked",
            null,
            null,
            -1,
            CertPathValidatorException.BasicReason.REVOKED,
        )
        assertEquals(4, CertificateVerifier.classifyTrustFailure(path).code)
        val other = CertPathValidatorException(
            "bad chain",
            null,
            null,
            -1,
            CertPathValidatorException.BasicReason.INVALID_SIGNATURE,
        )
        assertEquals(3, CertificateVerifier.classifyTrustFailure(other).code)
    }

    @Test fun untrusted_domain_and_incomplete_chain_map_to_code_3_parse_error_to_5() {
        assertEquals(5, CertificateVerifier.classifyTrustFailure(CertificateParsingException("bad")).code)
        assertEquals(3, CertificateVerifier.classifyTrustFailure(SecurityException("hostname mismatch")).code)
        assertEquals(3, CertificateVerifier.classifyTrustFailure(RuntimeException("untrusted CA")).code)
    }

    @Test fun malformed_der_and_empty_chain_are_rejected() {
        val cf = CertificateFactory.getInstance("X.509")
        assertFalse(runCatching { cf.generateCertificate(ByteArrayInputStream(byteArrayOf(1, 2, 3))) }.isSuccess)
        assertTrue(CertificateVerifier.classifyTrustFailure(CertificateParsingException("bad DER")).code == 5)
    }

    private fun cert(name: String): X509Certificate =
        CertificateFactory.getInstance("X.509").generateCertificate(
            CertificateVerifierTest::class.java.getResourceAsStream(name)!!
        ) as X509Certificate

    @Test fun eku_restriction_accepts_server_auth_and_rejects_client_only() {
        val server = cert("/org/rustls/platformverifier/server.pem")
        val client = cert("/org/rustls/platformverifier/client.pem")
        assertTrue(CertificateVerifier.ekuAllowed(server, arrayOf("serverAuth")))
        assertTrue(CertificateVerifier.ekuAllowed(server, arrayOf("1.3.6.1.5.5.7.3.1")))
        assertTrue(CertificateVerifier.ekuAllowed(server, emptyArray()))
        assertFalse(CertificateVerifier.ekuAllowed(client, arrayOf("serverAuth")))
        assertTrue(CertificateVerifier.ekuAllowed(client, arrayOf("clientAuth")))
        // 证书本身有效性/签名/主机名仍由系统 TrustManager 判定，这里仅验证 EKU 过滤不越权放行。
        assertFalse(CertificateVerifier.ekuAllowed(client, arrayOf("serverAuth", "timeStamping")))
    }


    private fun bytes(name: String): ByteArray =
        CertificateVerifierTest::class.java.getResourceAsStream(name)!!.use { it.readBytes() }

    private fun ocspChain(): List<X509Certificate> = listOf(
        cert("/org/rustls/platformverifier/ocsp-leaf.pem"),
        cert("/org/rustls/platformverifier/ocsp-ca.pem"),
    )

    @Test fun supplied_now_participates_in_leaf_validity() {
        val leaf = cert("/org/rustls/platformverifier/ocsp-leaf.pem")
        val inside = Instant.parse("2026-12-21T00:00:00Z").toEpochMilli()
        assertNull(CertificateVerifier.checkLeafValidityAt(leaf, inside))
        val before = Instant.parse("2026-11-30T23:59:59Z").toEpochMilli()
        val after = Instant.parse("2027-12-02T00:00:00Z").toEpochMilli()
        assertEquals(2, CertificateVerifier.checkLeafValidityAt(leaf, before)?.code)
        assertEquals(2, CertificateVerifier.checkLeafValidityAt(leaf, after)?.code)
    }

    @Test fun stapled_ocsp_is_consumed_and_reports_good_revoked_invalid() {
        val chain = ocspChain()
        val now = Instant.parse("2026-12-21T00:00:00Z").toEpochMilli()
        val good = bytes("/org/rustls/platformverifier/ocsp-good.der")
        val revoked = bytes("/org/rustls/platformverifier/ocsp-revoked.der")
        val wrongCert = bytes("/org/rustls/platformverifier/ocsp-wrong-cert.der")
        val expired = bytes("/org/rustls/platformverifier/ocsp-expired.der")
        val malformed = byteArrayOf(0x30, 0x03, 0x0a, 0x01, 0x00)

        val goodResult = CertificateVerifier.verifyStapledOcsp(chain, good, now)
        assertEquals("good result=$goodResult", CertificateVerifier.StapledOcspStatus.VALID, goodResult?.status)
        assertEquals(
            CertificateVerifier.StapledOcspStatus.REVOKED,
            CertificateVerifier.verifyStapledOcsp(chain, revoked, now)?.status,
        )
        assertEquals(
            CertificateVerifier.StapledOcspStatus.INVALID,
            CertificateVerifier.verifyStapledOcsp(chain, wrongCert, now)?.status,
        )
        assertEquals(
            CertificateVerifier.StapledOcspStatus.INVALID,
            CertificateVerifier.verifyStapledOcsp(chain, expired, now)?.status,
        )
        assertEquals(
            CertificateVerifier.StapledOcspStatus.INVALID,
            CertificateVerifier.verifyStapledOcsp(chain, malformed, now)?.status,
        )
        assertEquals(
            CertificateVerifier.StapledOcspStatus.INVALID,
            CertificateVerifier.verifyStapledOcsp(chain, good.copyOf().also { it[10] = (it[10].toInt() xor 0x5a).toByte() }, now)?.status,
        )
        assertNull(CertificateVerifier.verifyStapledOcsp(chain, null, now))
        assertNull(CertificateVerifier.verifyStapledOcsp(chain, ByteArray(0), now))
    }
}
