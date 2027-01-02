// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准：RFC 8032 §5.1（Ed25519 定义）与 §7.1（测试向量）。
//
//! ed25519 模块（v2.0 R2）：Ed25519 验签（RFC 8032 §5.1，从零实现）。
//!
//! 为什么在 Rust：App 侧 Kotlin 实现（`AgentManifest.kt` 里的 `Ed25519`）原本是因为
//! Android 的 `KeyFactory("Ed25519")` 默认路由到 AndroidKeystore、拒收外部公钥字节
//! 才被迫手写；验签是「信任根」（manifest / 环境包索引都靠它），属于该常驻 native
//! 的纯计算。本模块与 Kotlin 版使用同一批常量、同一套公式，结论逐位一致；
//! `CoreNative.verifyEd25519` 里「Rust 先算、平台对拍、不一致则拒绝」的纪律见
//! docs/ERRATA.md E-051。
//!
//! P5 第 23 项起，大整数不再依赖 `num-bigint`/`num-traits`：改为第一方定长
//! 256 位算术 `[u64; 4]`（模 p = 2^255 - 19 的域运算 + 子群阶 L 的约减）。
//! 常量构造、公式与 RFC 8032 逐项对应，行为与之前 `BigUint` 版逐位一致。
//!
//! 严格判定：S·B == R + h·A，且 `S < L`（拒绝非规范 S）、公钥 A 与签名 R 均拒绝小阶点
//! （[8]A / [8]R 为无穷远点，覆盖全零与单位元等退化输入），点编码拒绝非规范 y >= p。
//! 回归锁见本文件单测与 ERRATA E-051。

use crate::hexcodec;
use sha2::{Digest, Sha512};
use std::cmp::Ordering;
use std::sync::OnceLock;

/// 定长 256 位无符号整数，小端 4 个 64 位 limb。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct U256([u64; 4]);

impl U256 {
    const ZERO: Self = Self([0; 4]);
    const ONE: Self = Self([1, 0, 0, 0]);

    const fn from_u64(v: u64) -> Self {
        Self([v, 0, 0, 0])
    }

    fn is_zero(&self) -> bool {
        self.0 == [0; 4]
    }

    fn bit(&self, i: usize) -> bool {
        if i >= 256 {
            return false;
        }
        (self.0[i / 64] >> (i % 64)) & 1 != 0
    }

    fn shr(&self, n: u32) -> Self {
        let mut r = [0u64; 4];
        let limb_shift = (n / 64) as usize;
        let bit_shift = n % 64;
        if limb_shift >= 4 {
            return Self::ZERO;
        }
        for i in 0..4 {
            let src = i + limb_shift;
            if src >= 4 {
                break;
            }
            let mut v = self.0[src] >> bit_shift;
            if bit_shift != 0 && src + 1 < 4 {
                v |= self.0[src + 1] << (64 - bit_shift);
            }
            r[i] = v;
        }
        Self(r)
    }
}

impl Ord for U256 {
    fn cmp(&self, other: &Self) -> Ordering {
        for i in (0..4).rev() {
            match self.0[i].cmp(&other.0[i]) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for U256 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn adc(a: u64, b: u64, carry: &mut u64) -> u64 {
    let sum = a as u128 + b as u128 + *carry as u128;
    *carry = (sum >> 64) as u64;
    sum as u64
}

fn sbb(a: u64, b: u64, borrow: &mut u64) -> u64 {
    let (r1, b1) = a.overflowing_sub(b);
    let (r2, b2) = r1.overflowing_sub(*borrow);
    *borrow = (b1 as u64) | (b2 as u64);
    r2
}

fn add_raw(a: &U256, b: &U256) -> (U256, u64) {
    let mut r = [0u64; 4];
    let mut carry = 0u64;
    for i in 0..4 {
        r[i] = adc(a.0[i], b.0[i], &mut carry);
    }
    (U256(r), carry)
}

fn sub_raw(a: &U256, b: &U256) -> (U256, u64) {
    let mut r = [0u64; 4];
    let mut borrow = 0u64;
    for i in 0..4 {
        r[i] = sbb(a.0[i], b.0[i], &mut borrow);
    }
    (U256(r), borrow)
}

fn shl1(a: &U256) -> (U256, u64) {
    let mut r = [0u64; 4];
    let mut carry = 0u64;
    for i in 0..4 {
        let next = a.0[i] >> 63;
        r[i] = (a.0[i] << 1) | carry;
        carry = next;
    }
    (U256(r), carry)
}

/// p = 2^255 - 19（小端 limb）。
const P: U256 = U256([
    0xFFFF_FFFF_FFFF_FFED,
    0xFFFF_FFFF_FFFF_FFFF,
    0xFFFF_FFFF_FFFF_FFFF,
    0x7FFF_FFFF_FFFF_FFFF,
]);

/// 子群阶 L = 2^252 + 27742317777372353535851937790883648493（小端 limb）。
const L: U256 = U256([
    0x5812_631A_5CF5_D3ED,
    0x14DE_F9DE_A2F7_9CD6,
    0x0000_0000_0000_0000,
    0x1000_0000_0000_0000,
]);

const TWO: U256 = U256::from_u64(2);

/// 模 p 加法（输入输出均要求/保持 < p）。
fn add_mod(a: &U256, b: &U256) -> U256 {
    let (mut s, carry) = add_raw(a, b);
    if carry != 0 || s >= P {
        s = sub_raw(&s, &P).0;
    }
    s
}

/// 模 p 减法；任何输入都不会下溢 panic（绝不 panic 跨 FFI 契约）。
fn sub_mod(a: &U256, b: &U256) -> U256 {
    let am = if *a >= P { sub_raw(a, &P).0 } else { *a };
    let bm = if *b >= P { sub_raw(b, &P).0 } else { *b };
    if am >= bm {
        sub_raw(&am, &bm).0
    } else {
        let d = sub_raw(&bm, &am).0;
        sub_raw(&P, &d).0
    }
}

/// 256×256 → 512 位小学乘法（8 个 64 位 limb，小端）。
fn mul_512(a: &U256, b: &U256) -> [u64; 8] {
    let mut t = [0u64; 8];
    for i in 0..4 {
        let mut carry: u128 = 0;
        for j in 0..4 {
            let cur = t[i + j] as u128
                + (a.0[i] as u128) * (b.0[j] as u128)
                + carry;
            t[i + j] = cur as u64;
            carry = cur >> 64;
        }
        t[i + 4] = carry as u64;
    }
    t
}

/// 模 p 乘法。2^256 ≡ 38 (mod p)，把 512 位乘积按 `lo + 38 * hi` 折回 256 位。
fn mul_mod(a: &U256, b: &U256) -> U256 {
    let t = mul_512(a, b);
    let mut r = [0u64; 4];
    let mut carry: u128 = 0;
    for i in 0..4 {
        let cur = t[i] as u128 + (t[i + 4] as u128) * 38 + carry;
        r[i] = cur as u64;
        carry = cur >> 64;
    }
    while carry != 0 {
        let mut add = carry * 38;
        for limb in r.iter_mut() {
            let cur = *limb as u128 + add;
            *limb = cur as u64;
            add = cur >> 64;
            if add == 0 {
                break;
            }
        }
        carry = add;
    }
    let mut out = U256(r);
    while out >= P {
        out = sub_raw(&out, &P).0;
    }
    out
}

/// 模 p 快速幂。
fn pow_mod(mut base: U256, exp: &U256) -> U256 {
    let mut result = U256::ONE;
    for i in 0..256 {
        if exp.bit(i) {
            result = mul_mod(&result, &base);
        }
        base = mul_mod(&base, &base);
    }
    result
}

/// 任意长度小端字节串对 `m` 取模（逐位长除；m 最高位 < 255）。
fn reduce_bytes_le(bytes: &[u8], m: &U256) -> U256 {
    let mut r = U256::ZERO;
    for &b in bytes.iter().rev() {
        for bit in (0..8).rev() {
            let (mut shifted, _) = shl1(&r);
            if (b >> bit) & 1 != 0 {
                shifted = add_raw(&shifted, &U256::ONE).0;
            }
            if shifted >= *m {
                shifted = sub_raw(&shifted, m).0;
            }
            r = shifted;
        }
    }
    r
}

/// 小端 32 字节 → U256（不足补零，超过 32 字节返回 None）。
fn le_bytes_to_u256(bytes: &[u8]) -> Option<U256> {
    if bytes.len() > 32 {
        return None;
    }
    let mut buf = [0u8; 32];
    buf[..bytes.len()].copy_from_slice(bytes);
    let mut limbs = [0u64; 4];
    for i in 0..4 {
        let mut v = 0u64;
        for j in (0..8).rev() {
            v = (v << 8) | buf[i * 8 + j] as u64;
        }
        limbs[i] = v;
    }
    Some(U256(limbs))
}

/// 十进制字节串 → U256；含非数字或超过 2^256 - 1 返回 None（绝不 panic）。
fn dec(bytes: &[u8]) -> Option<U256> {
    let mut v = U256::ZERO;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        let mut carry = (b - b'0') as u128;
        for limb in v.0.iter_mut() {
            let cur = (*limb as u128) * 10 + carry;
            *limb = cur as u64;
            carry = cur >> 64;
        }
        if carry != 0 {
            return None;
        }
    }
    Some(v)
}

/// 曲线常量集合（首次调用时算一次并缓存）。
struct Ctx {
    /// d = -121665/121666 mod p
    d: U256,
    /// 2d mod p
    d2: U256,
    /// L（子群阶）
    l: U256,
    /// sqrt(-1) mod p
    sqrt_m1: U256,
    /// 基点 B（RFC 8032 §5.1）
    base: Point,
}

/// 扩展坐标点 (X:Y:Z:T)，T = XY/Z；恒等元 = (0,1,1,0)。
#[derive(Clone, Copy)]
struct Point {
    x: U256,
    y: U256,
    z: U256,
    t: U256,
}

impl Point {
    /// 构造并规约（T 由 X·Y 算出）。
    fn new(x: U256, y: U256, z: U256) -> Point {
        let t = mul_mod(&x, &y);
        Point { x, y, z, t }
    }

    fn identity() -> Point {
        Point { x: U256::ZERO, y: U256::ONE, z: U256::ONE, t: U256::ZERO }
    }

    fn with_t(mut self, t: U256) -> Point {
        self.t = t;
        self
    }
}

/// 曲线常量的**构造**：任何一条字面量非法 ⇒ `None`，不 panic。
fn build_ctx() -> Option<Ctx> {
    let p_minus_2 = sub_raw(&P, &TWO).0;
    // d = -121665/121666 mod p（费马小定理求逆：a^(p-2)）
    let inv = pow_mod(U256::from_u64(121666), &p_minus_2);
    let num = mul_mod(&U256::from_u64(121665), &inv);
    let d = sub_mod(&U256::ZERO, &num);
    let d2 = mul_mod(&d, &TWO);
    let l = dec(b"27742317777372353535851937790883648493")?;
    let l = add_raw(&U256([0, 0, 0, 1u64 << 60]), &l).0; // 2^252 + c（L 由 dec 校验字面量）
    debug_assert_eq!(l, L);
    // sqrt(-1) = 2^((p-1)/4) mod p
    let exp_sqrt = sub_raw(&P, &U256::ONE).0.shr(2);
    let sqrt_m1 = pow_mod(TWO, &exp_sqrt);
    let base = Point::new(
        dec(b"15112221349535400772501151409588531511454012693041857206046113283949847762202")?,
        dec(b"46316835694926478169428394003475163141307993866256225615783033603165251855960")?,
        U256::ONE,
    );
    Some(Ctx { d, d2, l, sqrt_m1, base })
}

/// 缓存的常量集；`None` = 构造失败 ⇒ 调用方一律按「验签不过」处理。
fn ctx() -> Option<&'static Ctx> {
    static CTX: OnceLock<Option<Ctx>> = OnceLock::new();
    CTX.get_or_init(build_ctx).as_ref()
}

/// 统一加法（RFC 8032 §5.1.4，含倍点——公式对 P=Q 完备）。
fn pt_add(a: &Point, b: &Point) -> Point {
    let c = ctx().expect("ctx 已由 verify 入口初始化");
    let aa = mul_mod(&sub_mod(&a.y, &a.x), &sub_mod(&b.y, &b.x));
    let bb = mul_mod(&add_mod(&a.y, &a.x), &add_mod(&b.y, &b.x));
    let cc = mul_mod(&mul_mod(&a.t, &c.d2), &b.t);
    let dd = mul_mod(&mul_mod(&a.z, &b.z), &TWO);
    let ee = sub_mod(&bb, &aa);
    let ff = sub_mod(&dd, &cc);
    let gg = add_mod(&dd, &cc);
    let hh = add_mod(&bb, &aa);
    Point::new(
        mul_mod(&ee, &ff),
        mul_mod(&gg, &hh),
        mul_mod(&ff, &gg),
    )
    .with_t(mul_mod(&ee, &hh))
}

/// 标量乘：LSB 双加（加法公式完备，无需显式倍点分支）。
fn pt_mul(scalar: &U256, point: &Point) -> Point {
    let c = ctx().expect("ctx 已由 verify 入口初始化");
    let s = if *scalar >= c.l {
        reduce_bytes_le(&scalar_bytes_le(scalar), &c.l)
    } else {
        *scalar
    };
    let mut r = Point::identity();
    let mut t = *point;
    for i in 0..256 {
        if s.bit(i) {
            r = pt_add(&r, &t);
        }
        t = pt_add(&t, &t);
    }
    r
}

fn scalar_bytes_le(v: &U256) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..4 {
        out[i * 8..(i + 1) * 8].copy_from_slice(&v.0[i].to_le_bytes());
    }
    out
}

/// 小阶点判定：[8]P == 无穷远点。对 Ed25519 的余因子 8，三倍点即可覆盖
/// 阶为 1/2/4/8 的所有退化点（全零公钥/签名、单位元等），用于严格验签拒绝。
fn is_small_order(point: &Point) -> bool {
    let mut q = *point;
    for _ in 0..3 {
        q = pt_add(&q, &q);
    }
    pt_equal(&q, &Point::identity())
}

/// 投影坐标相等判定（X1·Z2 == X2·Z1 且 Y1·Z2 == Y2·Z1）。
fn pt_equal(a: &Point, b: &Point) -> bool {
    mul_mod(&a.x, &b.z) == mul_mod(&b.x, &a.z)
        && mul_mod(&a.y, &b.z) == mul_mod(&b.y, &a.z)
}

/// 小端字节 → 大整数。
fn le_to_uint(bytes: &[u8]) -> Option<U256> {
    le_bytes_to_u256(bytes)
}

/// 解码 32 字节压缩点（RFC 8032 §5.1.3）；非法返回 None。
fn decode_point(bytes: &[u8]) -> Option<Point> {
    if bytes.len() != 32 {
        return None;
    }
    let c = ctx()?;
    let mut copy = bytes.to_vec();
    let x_odd = (copy[31] & 0x80) != 0;
    copy[31] &= 0x7F;
    let y = le_to_uint(&copy)?;
    if y >= P {
        return None;
    }
    let u = sub_mod(&mul_mod(&y, &y), &U256::ONE);
    let y2 = mul_mod(&y, &y);
    let v = add_mod(&mul_mod(&c.d, &y2), &U256::ONE);
    // x = u·v³·(u·v⁷)^((p-5)/8)
    let v2 = mul_mod(&v, &v);
    let v3 = mul_mod(&v2, &v);
    let v7 = mul_mod(&mul_mod(&v3, &v2), &v2);
    let mut x = mul_mod(&u, &v3);
    let uv7 = mul_mod(&u, &v7);
    let exp = sub_raw(&P, &U256::from_u64(5)).0.shr(3);
    x = mul_mod(&x, &pow_mod(uv7, &exp));
    let vx2 = mul_mod(&mul_mod(&v, &x), &x);
    if vx2 == u {
        if x.is_zero() && x_odd {
            return None;
        }
    } else if vx2 == sub_mod(&P, &u) {
        x = mul_mod(&x, &c.sqrt_m1);
    } else {
        return None;
    }
    if x.is_zero() && x_odd {
        return None;
    }
    if x.bit(0) != x_odd {
        x = sub_mod(&P, &x);
    }
    Some(Point::new(x, y, U256::ONE))
}

/// 验签：`pub_key` 32 字节、`sig` 64 字节（R‖S）、`msg` 任意长度。
///
/// 判定式：S·B == R + h·A，其中 h = SHA512(R‖A‖M) mod L。
/// 拒绝非规范 S（>= L）与小阶点 A/R；任何参数非法或验签不过都返回 `false`——
/// **绝不 panic 跨 FFI**（规范 #1）。
pub fn verify(pub_key: &[u8], sig: &[u8], msg: &[u8]) -> bool {
    if pub_key.len() != 32 || sig.len() != 64 {
        return false;
    }
    let c = match ctx() {
        Some(v) => v,
        None => return false,
    };
    let a = match decode_point(pub_key) {
        Some(v) => v,
        None => return false,
    };
    if is_small_order(&a) {
        return false;
    }
    let r = match decode_point(&sig[..32]) {
        Some(v) => v,
        None => return false,
    };
    if is_small_order(&r) {
        return false;
    }
    let s = match le_to_uint(&sig[32..]) {
        Some(v) => v,
        None => return false,
    };
    if s >= c.l {
        return false;
    }
    let mut md = Sha512::new();
    md.update(&sig[..32]);
    md.update(pub_key);
    md.update(msg);
    let digest = md.finalize();
    let h = reduce_bytes_le(digest.as_slice(), &c.l);
    let left = pt_mul(&s, &c.base);
    let ha = pt_mul(&h, &a);
    let right = pt_add(&r, &ha);
    pt_equal(&left, &right)
}

#[cfg(test)]
mod tests {
    use super::verify;
    use crate::hexcodec;

    fn h2b(s: &str) -> Vec<u8> {
        hexcodec::decode(s.replace([' ', '\n', '\r'], "").as_bytes()).expect("hex 字面量非法")
    }


    // 2026-10-28：原本还有一条「真实清单」回归锁，读 `rootfs/agents.json` + `.sig`
    // 验真签名。rootfs/ 已随终端整仓搬去 `zhengdao-term`（248/250），本仓新检出上
    // 那两个夹具不存在 ⇒ 该用例必然 panic（CI 上一度就是它在红）。按 #478 的处置删掉，
    // 口径（含公钥与真实签名）归 `zhengdao-term`；本仓保留 RFC 8032 向量验算法本身。

    // ── RFC 8032 §7.1 测试向量（原文抄录，勿改） ──

    #[test]
    fn rfc8032_测试1_空消息() {
        let pub_key = h2b("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let sig = h2b(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        );
        assert!(verify(&pub_key, &sig, b""));
        // 正文多一个字节 ⇒ 必须失败
        assert!(!verify(&pub_key, &sig, b"\x00"));
    }

    #[test]
    fn rfc8032_测试2_单字节消息() {
        let pub_key = h2b("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
        let sig = h2b(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        );
        assert!(verify(&pub_key, &sig, b"\x72"));
        assert!(!verify(&pub_key, &sig, b"\x73"));
    }

    #[test]
    fn rfc8032_测试3_双字节消息() {
        let pub_key = h2b("fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025");
        let sig = h2b(
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac\
             18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
        );
        assert!(verify(&pub_key, &sig, &h2b("af82")));
        assert!(!verify(&pub_key, &sig, &h2b("af83")));
    }


    #[test]
    fn 长度非法_一律false不panic() {
        assert!(!verify(&[0u8; 31], &[0u8; 64], b"x"));
        assert!(!verify(&[0u8; 32], &[0u8; 63], b"x"));
    }

    /// 259-C#14：**常量读不进来时不许 panic**。
    #[test]
    fn 常量构造走option_坏字面量返回none() {
        assert!(super::build_ctx().is_some(), "真常量必须能构造出来");
        assert!(super::ctx().is_some());
        // 合法侧：与 build_ctx 用的是同一批字面量
        assert!(super::dec(b"27742317777372353535851937790883648493").is_some());
        // 非法侧（把 L 的末位换成非十进制字符）：以前这里 panic，现在只是 None
        assert!(super::dec(b"2774231777737235353585193779088364849x").is_none());
        // 坏常量的下游只能得到 false：入口判定式原样跑通，不炸
        match std::panic::catch_unwind(|| verify(&[0u8; 31], &[0u8; 64], b"x")) {
            Ok(v) => assert!(!v, "长度非法必须返回 false"),
            Err(_) => panic!("verify 不许 panic（本模块契约：绝不 panic 跨 FFI）"),
        }
    }

    #[test]
    fn sub_mod_任意大数不下溢panic() {
        let one = super::U256::from_u64(1);
        let thousand = super::U256::from_u64(1000);
        let expected = super::sub_raw(&super::P, &super::U256::from_u64(999)).0;
        assert_eq!(super::sub_mod(&one, &thousand), expected);
        assert_eq!(super::sub_mod(&super::U256::ZERO, &super::U256::ZERO), super::U256::ZERO);
    }

    #[test]
    fn 小阶点退化输入_严格验签拒绝() {
        // 全零公钥/签名：A、R 都是阶 4 小阶点，朴素判定式会通过，严格验签必须拒绝。
        assert!(!verify(&[0u8; 32], &[0u8; 64], b"x"));
        // 单位元点（y=1, x=0）作为公钥/R，同样是小阶点。
        let mut identity = [0u8; 32];
        identity[0] = 1;
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&identity);
        assert!(!verify(&identity, &sig, b"x"));
    }

    #[test]
    fn 非规范s与边界长度_一律拒绝() {
        let pub_key = h2b("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let sig = h2b(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        );
        assert!(verify(&pub_key, &sig, b""));
        // S + L：与合法 S 同余、但超出 L，属于非规范标量编码，必须拒绝。
        let non_canonical_s = h2b(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             4c8c7872aa064e049dbb3013fbf29380d25bf5f0595bbe24655141438e7a101b",
        );
        assert!(!verify(&pub_key, &non_canonical_s, b""));
        // S == L 边界同样拒绝。
        let s_eq_l = h2b(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010",
        );
        assert!(!verify(&pub_key, &s_eq_l, b""));
        // 截断/超长签名与公钥、非规范 y>=p 点编码均拒绝且不 panic。
        for len in [0usize, 1, 31, 32, 33, 63, 65, 128] {
            assert!(!verify(&pub_key, &vec![0u8; len], b""));
            assert!(!verify(&vec![0u8; len], &sig, b""));
        }
        let non_canonical_pub = h2b("edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f");
        assert!(!verify(&non_canonical_pub, &sig, b""));
        // R/S 任一比特翻转都必须失败。
        let mut bad_r = sig.clone();
        bad_r[0] ^= 1;
        assert!(!verify(&pub_key, &bad_r, b""));
        let mut bad_s = sig.clone();
        bad_s[32] ^= 1;
        assert!(!verify(&pub_key, &bad_s, b""));
    }

    /// 真实出厂清单（rootfs/agents.json + 发布侧 Ed25519 签名）回归锁：
    /// 确认第一方 `[u64; 4]` 算术与发布侧签名逐位兼容；正文多一字节必须失败。
    #[test]
    fn 真实agents清单_验签通过且篡改失败() {
        let pub_key = h2b("2d6ec9b555c68991ab141165f31d709723c1b417b3eed34d5b3cf8021488e784");
        let sig = h2b(
            "05cd386b9c498fabcfd9913037988175e321550834fa0851ebad9441627fb213\
             2c1a68ea973fe44c813cf684556e97742014920900f4d4eaa355ad6622cb1f05",
        );
        let msg = include_bytes!("../../../rootfs/agents.json");
        assert!(verify(&pub_key, &sig, msg));
        let mut tampered = msg.to_vec();
        tampered.push(b' ');
        assert!(!verify(&pub_key, &sig, &tampered));
    }

    /// 真实发布索引（rootfs-13.7-2026.10.28 的 rootfs-index.json 511 B）回归锁：
    /// 对应原 Kotlin `RootfsIndexSignatureTest` 的生产密钥链用例（Python 迁移到 Rust 对等通过）。
    #[test]
    fn 真实rootfs索引_验签通过且篡改与错钥匙失败() {
        // 与 Kotlin 原测试同一段 base64（线上 rootfs-index.json 逐字节副本，511 B）。
        let real_index = crate::agents::decode_b64(
            "ewogICJzY2hlbWEiOiAyLAogICJkaXN0cm8iOiAiZGViaWFuLTEzLjciLAogICJ2ZXJzaW9uIjogIjEzLjciLAogICJlbnYiOiAiZjI5YjU4NTEyZDA4M2M5NiIsCiAgImJ1aWx0QXQiOiAiMjAyNi0xMC0yM1QwNjo0MjowOFoiLAogICJ1cmwiOiAiaHR0cHM6Ly9naXRodWIuY29tL3Bpc2NlczE5ODYwMjA3L3poZW5nZGFvLXRlcm0vcmVsZWFzZXMvZG93bmxvYWQvcm9vdGZzLTEzLjctMjAyNi4xMC4yOC9kZWJpYW4tMTMuNy1iYXNlLWFybTY0LnRhci56c3QiLAogICJzaGEyNTYiOiAiOGQyZjMyZTVhNTA1ZWYwNjgwYjI5ZTkzZDhiNzQyMmUwYzBlYTdiNDIxMmNkMGRmMDljMWFkZWJkZDQ3MzY4MyIsCiAgInNpemUiOiAyMDAyMjM4MDIsCiAgIm1hbmlmZXN0VXJsIjogImh0dHBzOi8vZ2l0aHViLmNvbS9waXNjZXMxOTg2MDIwNy96aGVuZ2Rhby10ZXJtL3JlbGVhc2VzL2Rvd25sb2FkL3Jvb3Rmcy0xMy43LTIwMjYuMTAuMjgvcm9vdGZzLW1hbmlmZXN0LnR4dCIsCiAgInBhdGNoIjogbnVsbAp9Cg==",
        )
        .unwrap();
        assert_eq!(real_index.len(), 511);
        let pub_key = crate::agents::decode_b64("o504TEF3eRPtLicRzp7qBF5AJyTam4voaO89tGYgxxk=").unwrap();
        let sig = crate::agents::decode_b64(
            "+rDO0SK9gepszpq/eLRBzQyQh94QcDiUyZR48xYwWqy7J6i1ZBGLeQnlbX/bd3+utcjpTKl1AVGdc2erJjNgBA==",
        )
        .unwrap();
        assert!(verify(&pub_key, &sig, &real_index));
        let mut tampered = real_index.clone();
        tampered[10] ^= 1;
        assert!(!verify(&pub_key, &sig, &tampered));
        let zero_sig = vec![0u8; 64];
        assert!(!verify(&pub_key, &zero_sig, &real_index));
    }
}