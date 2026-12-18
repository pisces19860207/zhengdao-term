// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 第一方程序化贴图：预滤波环境（split-sum 的 IBL 环境项）、GGX BRDF 积分 LUT、
//! pre-integrated skin diffuse LUT。全部在 Rust 里数值计算生成并上传 GPU，不读取外部贴图。

use crate::math::Vec3;

pub const ENV_MIPS: u32 = 7;
pub const ENV_W: u32 = 128;
pub const ENV_H: u32 = 64;

fn align_up(v: u32, a: u32) -> u32 {
    (v + a - 1) / a * a
}

fn dir_from_equirect(u: f32, v: f32) -> Vec3 {
    let phi = (u - 0.5) * std::f32::consts::TAU;
    let theta = v * std::f32::consts::PI;
    let st = theta.sin();
    Vec3::new(st * phi.cos(), theta.cos(), st * phi.sin()).normalize_or_zero()
}

fn env_color(dir: Vec3, roughness: f32) -> [f32; 3] {
    let horizon = [0.72f32, 0.70, 0.68];
    let zenith = [0.34f32, 0.45, 0.62];
    let ground = [0.10f32, 0.085, 0.075];
    let mut rgb;
    if dir.y >= 0.0 {
        let t = dir.y.sqrt().clamp(0.0, 1.0);
        rgb = [
            horizon[0] + (zenith[0] - horizon[0]) * t,
            horizon[1] + (zenith[1] - horizon[1]) * t,
            horizon[2] + (zenith[2] - horizon[2]) * t,
        ];
    } else {
        let t = (-dir.y).powf(0.55).clamp(0.0, 1.0);
        rgb = [
            horizon[0] * 0.72 + (ground[0] - horizon[0] * 0.72) * t,
            horizon[1] * 0.72 + (ground[1] - horizon[1] * 0.72) * t,
            horizon[2] * 0.72 + (ground[2] - horizon[2] * 0.72) * t,
        ];
    }
    // 棚拍主光：随 roughness 变宽变平，直接生成各 mip 的预滤波环境（split-sum 的第一项）。
    let sun_dir = Vec3::new(0.45, 0.82, 0.58).normalize_or_zero();
    let sd = dir.dot(sun_dir).clamp(0.0, 1.0);
    let sharp = 110.0 - 106.0 * roughness.clamp(0.0, 1.0);
    let lobe = sd.powf(sharp.max(1.5)) * (1.25 - 0.55 * roughness);
    let glow = sd.powf(8.0 - 7.0 * roughness).clamp(0.0, 1.0) * 0.18 * (1.0 - roughness * 0.5);
    let sun = [1.0f32, 0.94, 0.84];
    for k in 0..3 {
        rgb[k] = (rgb[k] + sun[k] * (lobe + glow)).clamp(0.0, 1.0);
    }
    rgb
}

/// 生成程序化预滤波环境：7 级 mip，每级对应一个 roughness。
pub fn build_env_mips() -> Vec<(u32, u32, Vec<u8>)> {
    let mut out = Vec::with_capacity(ENV_MIPS as usize);
    for level in 0..ENV_MIPS {
        let w = (ENV_W >> level).max(2);
        let h = (ENV_H >> level).max(1);
        let roughness = level as f32 / (ENV_MIPS - 1) as f32;
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let v = (y as f32 + 0.5) / h as f32;
            for x in 0..w {
                let u = (x as f32 + 0.5) / w as f32;
                let dir = dir_from_equirect(u, v);
                let c = env_color(dir, roughness);
                data.extend_from_slice(&[
                    (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                    255,
                ]);
            }
        }
        out.push((w, h, data));
    }
    out
}

fn radical_inverse(mut bits: u32) -> f32 {
    bits = (bits << 16) | (bits >> 16);
    bits = ((bits & 0x55555555) << 1) | ((bits & 0xAAAAAAAA) >> 1);
    bits = ((bits & 0x33333333) << 2) | ((bits & 0xCCCCCCCC) >> 2);
    bits = ((bits & 0x0F0F0F0F) << 4) | ((bits & 0xF0F0F0F0) >> 4);
    bits = ((bits & 0x00FF00FF) << 8) | ((bits & 0xFF00FF00) >> 8);
    bits as f32 * 2.3283064365386963e-10
}

fn g1_schlick(ndotx: f32, roughness: f32) -> f32 {
    let k = roughness * roughness * 0.5;
    ndotx / (ndotx * (1.0 - k) + k).max(1e-5)
}

/// 生成 split-sum 第二项：GGX BRDF 积分 LUT（RG 存 scale/factor）。
pub fn build_brdf_lut(size: u32) -> Vec<u8> {
    let size = size.max(8);
    let samples = 64u32;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        let roughness = ((y as f32 + 0.5) / size as f32).clamp(0.03, 0.99);
        let a = roughness * roughness;
        let a2 = a * a;
        for x in 0..size {
            let nv = ((x as f32 + 0.5) / size as f32).clamp(0.02, 0.99);
            let v = Vec3::new((1.0 - nv * nv).max(0.0).sqrt(), 0.0, nv);
            let mut scale = 0.0f32;
            let mut bias = 0.0f32;
            for i in 0..samples {
                let xi1 = (i as f32 + 0.5) / samples as f32;
                let xi2 = radical_inverse(i);
                let phi = std::f32::consts::TAU * xi1;
                let cos_t = ((1.0 - xi2) / (1.0 + (a2 - 1.0) * xi2).max(1e-5)).max(0.0).sqrt();
                let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
                let h = Vec3::new(sin_t * phi.cos(), sin_t * phi.sin(), cos_t);
                let vdh = v.dot(h).max(0.0);
                let l = h * (2.0 * vdh) - v;
                if l.z > 0.0 {
                    let nl = l.z;
                    let nh = h.z;
                    let vdh_c = vdh;
                    let g = g1_schlick(nv, roughness) * g1_schlick(nl, roughness);
                    let g_vis = g * vdh_c / (nh * nv).max(1e-5);
                    let fc = (1.0 - vdh_c).clamp(0.0, 1.0).powi(5);
                    scale += (1.0 - fc) * g_vis;
                    bias += fc * g_vis;
                }
            }
            scale /= samples as f32;
            bias /= samples as f32;
            data.extend_from_slice(&[
                (scale.clamp(0.0, 1.0) * 255.0).round() as u8,
                (bias.clamp(0.0, 1.0) * 255.0).round() as u8,
                0,
                255,
            ]);
        }
    }
    data
}

/// 生成 pre-integrated skin diffuse LUT（Penner/Borshukov 思路的第一方近似）：
/// X 轴 = N·L（映射到 -1..1），Y 轴 = 曲率/散射半径；对法线做高斯核预积分。
pub fn build_skin_lut(size: u32) -> Vec<u8> {
    let size = size.max(8);
    let samples = 40u32;
    let golden = 2.3999632f32;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        let curvature = (y as f32 + 0.5) / size as f32;
        let sigma = 0.10 + 0.78 * curvature;
        for x in 0..size {
            let ndl = ((x as f32 + 0.5) / size as f32) * 2.0 - 1.0;
            let l = Vec3::new((1.0 - ndl * ndl).max(0.0).sqrt(), 0.0, ndl);
            let mut acc = 0.0f32;
            let mut wsum = 0.0f32;
            for i in 0..samples {
                let r = ((i as f32 + 0.5) / samples as f32).sqrt();
                let ang = i as f32 * golden;
                let tilt = r * sigma * 1.7;
                let n = Vec3::new(tilt.sin() * ang.cos(), tilt.sin() * ang.sin(), tilt.cos());
                let w = (-r * r * 2.4).exp();
                acc += w * n.dot(l).max(0.0);
                wsum += w;
            }
            let val = if ndl < -0.45 { 0.0 } else { (acc / wsum.max(1e-5)).clamp(0.0, 1.0) };
            data.extend_from_slice(&[(val * 255.0).round() as u8, 0, 0, 255]);
        }
    }
    data
}

pub fn pad_rows(data: &[u8], width: u32, height: u32) -> (Vec<u8>, u32) {
    let row = width * 4;
    let stride = align_up(row, 256);
    if stride == row {
        return (data.to_vec(), stride);
    }
    let mut padded = vec![0u8; (stride * height) as usize];
    for y in 0..height as usize {
        let src = y * row as usize;
        let dst = y * stride as usize;
        padded[dst..dst + row as usize].copy_from_slice(&data[src..src + row as usize]);
    }
    (padded, stride)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_textures_have_expected_ranges() {
        let env = build_env_mips();
        assert_eq!(env.len(), ENV_MIPS as usize);
        assert_eq!(env[0].2.len(), (ENV_W * ENV_H * 4) as usize);
        assert_eq!(env.last().unwrap().2.len(), 2 * 1 * 4);
        let brdf = build_brdf_lut(16);
        assert_eq!(brdf.len(), 16 * 16 * 4);
        assert!(brdf.chunks_exact(4).all(|p| p[3] == 255));
        let skin = build_skin_lut(16);
        assert_eq!(skin.len(), 16 * 16 * 4);
        // N·L=1（靠右）应比 N·L=-1（靠左）亮。
        let row = 8usize;
        let left = skin[(row * 16) * 4];
        let right = skin[(row * 16 + 15) * 4];
        assert!(right > left, "预积分皮肤 LUT 应随 N·L 增大而增亮");
    }

    #[test]
    fn brdf_lut_is_finite_and_roughness_dependent() {
        let lut = build_brdf_lut(32);
        for p in lut.chunks_exact(4) {
            assert!(p[0] != 0 || p[1] != 0, "BRDF LUT 不应全零");
        }
        // 镜面度低（高 roughness 行）与高光行应有差异
        let low_r = &lut[(2 * 32 * 4)..(2 * 32 * 4 + 32 * 4)];
        let high_r = &lut[(30 * 32 * 4)..(30 * 32 * 4 + 32 * 4)];
        assert!(low_r != high_r);
    }
}