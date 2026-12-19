// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! wgpu 离屏渲染：把 3D 场景渲染成 RGBA 像素返回给 Android 侧显示。
//!
//! 写实向管线（全部第一方 WGSL）：
//! - Cook-Torrance PBR 直接光
//! - 程序化预滤波环境 + GGX BRDF LUT 的 split-sum IBL
//! - 1024² 正交 shadow map + 3×3 PCF
//! - pre-integrated skin diffuse LUT + 屏幕空间可分离 SSS 模糊
//! - 经典低模光照分支（`human_style=0`）用于前后对比与低端 LOD

use crate::load_gltf_mesh;
use crate::math::{Mat4, Vec3};
use crate::mesh::{build_human, HumanSpec, TriMesh, Vertex};
use crate::realistic::{build_realistic_human, build_realistic_human_lod};
use crate::textures::{build_brdf_lut, build_env_mips, build_skin_lut, pad_rows, ENV_H, ENV_MIPS, ENV_W};
use std::mem::size_of;
use std::time::Instant;
use wgpu::util::DeviceExt;

#[derive(Clone, Debug, PartialEq)]
pub struct SceneOptions {
    pub kind: String,
    pub model_path: String,
    pub outfit: i32,
    pub skin_color: i32,
    pub cloth_color: i32,
    pub height_scale: f32,
    pub build_scale: f32,
    /// 0 = 经典低模（旧网格 + 旧光照）；1 = 写实（Loop 细分 + XPBD 布料 + PBR/SSS/阴影）。
    pub human_style: i32,
}

impl Default for SceneOptions {
    fn default() -> Self {
        Self {
            kind: "human".to_string(),
            model_path: String::new(),
            outfit: 2,
            skin_color: 0xffe6b89cu32 as i32,
            cloth_color: 0xff3b82f6u32 as i32,
            height_scale: 1.0,
            build_scale: 1.0,
            human_style: 1,
        }
    }
}

const SHADOW_SIZE: u32 = 1024;

const MAIN_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    light: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var env_tex: texture_2d<f32>;
@group(0) @binding(2) var env_sampler: sampler;
@group(0) @binding(3) var brdf_lut: texture_2d<f32>;
@group(0) @binding(4) var skin_lut: texture_2d<f32>;
@group(0) @binding(5) var shadow_tex: texture_depth_2d;
@group(0) @binding(6) var shadow_sampler: sampler_comparison;
@group(0) @binding(7) var lut_sampler: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) material: vec4<f32>,
};

@vertex
fn vs_shadow(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    return u.light_view_proj * vec4<f32>(pos, 1.0);
}

@vertex
fn vs(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) material: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.view_proj * vec4<f32>(pos, 1.0);
    out.color = color;
    out.normal = normal;
    out.world_pos = pos;
    out.material = material;
    return out;
}

const PI: f32 = 3.14159265;
const ENV_MAX_MIP: f32 = 6.0;
const SHADOW_TEXEL: f32 = 1.0 / 1024.0;

fn env_uv(d: vec3<f32>) -> vec2<f32> {
    let dd = normalize(d);
    let uu = atan2(dd.z, dd.x) / (2.0 * PI) + 0.5;
    let vv = acos(clamp(dd.y, -1.0, 1.0)) / PI;
    return vec2<f32>(uu, vv);
}

fn d_ggx(nh: f32, rough: f32) -> f32 {
    let a = rough * rough;
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d + 1e-6);
}

fn g1_schlick(ndx: f32, rough: f32) -> f32 {
    let k = (rough + 1.0) * (rough + 1.0) / 8.0;
    return ndx / (ndx * (1.0 - k) + k + 1e-5);
}

fn shadow_factor(world_pos: vec3<f32>, ndl: f32) -> f32 {
    let lp = u.light_view_proj * vec4<f32>(world_pos, 1.0);
    let ndc = lp.xyz / lp.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let depth = ndc.z;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || depth < 0.0 || depth > 1.0) {
        return 1.0;
    }
    let bias = 0.0010 + 0.0028 * (1.0 - clamp(ndl, 0.0, 1.0));
    var lit = 0.0;
    for (var yy: i32 = -1; yy <= 1; yy = yy + 1) {
        for (var xx: i32 = -1; xx <= 1; xx = xx + 1) {
            let off = vec2<f32>(f32(xx), f32(yy)) * SHADOW_TEXEL;
            lit += textureSampleCompareLevel(shadow_tex, shadow_sampler, uv + off, depth - bias);
        }
    }
    return lit / 9.0;
}

fn hash31(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = hash31(i);
    let n100 = hash31(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash31(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash31(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash31(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash31(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash31(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash31(i + vec3<f32>(1.0, 1.0, 1.0));
    let x00 = mix(n000, n100, u.x);
    let x10 = mix(n010, n110, u.x);
    let x01 = mix(n001, n101, u.x);
    let x11 = mix(n011, n111, u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

fn fbm3(p: vec3<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i: i32 = 0; i < 3; i = i + 1) {
        v += a * vnoise(q);
        q = q * 2.03 + vec3<f32>(17.3, 9.1, 5.7);
        a *= 0.5;
    }
    return v;
}

fn spec_term(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32, f0: vec3<f32>) -> vec3<f32> {
    let ndv = max(dot(n, v), 1e-4);
    let nl = max(dot(n, l), 0.0);
    let h = normalize(l + v);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(v, h), 0.0);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - vdh, 5.0);
    let d = d_ggx(ndh, rough);
    let g = g1_schlick(ndv, rough) * g1_schlick(nl + 1e-4, rough) / (4.0 * ndv * nl + 1e-4);
    return fresnel * (d * g) * nl;
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let n_geo = normalize(in.normal);
    let v = normalize(u.eye.xyz - in.world_pos);
    // 双面布料/发片：背面的几何法线翻向观察者。
    let n_base = select(-n_geo, n_geo, dot(n_geo, v) >= 0.0);
    let l = normalize(u.light.xyz);

    // 经典低模分支：与旧版 Lambert + Blinn 高光一致，用于前后对比 / LOD。
    if (u.params.x < 0.5) {
        let ndl = max(dot(n_base, l), 0.0);
        let h = normalize(l + v);
        let spec = pow(max(dot(n_base, h), 0.0), 28.0) * 0.22;
        let rim = pow(1.0 - max(dot(n_base, v), 0.0), 2.4) * 0.18;
        let base = in.color.rgb * (0.30 + 0.75 * ndl);
        let rgb = min(base + vec3<f32>(spec + rim), vec3<f32>(1.0));
        return vec4<f32>(rgb, 0.0);
    }

    let mat_kind = in.material.z;
    let is_skin = abs(mat_kind - 1.0) < 0.5;
    let is_eye = abs(mat_kind - 2.0) < 0.5;
    let is_hair = mat_kind > 2.5;
    let skin = select(0.0, 1.0, is_skin);
    let rough = clamp(in.material.x, 0.02, 1.0);
    let metallic = clamp(in.material.y, 0.0, 1.0);
    let curvature = clamp(in.material.w, 0.0, 1.0);

    var base = in.color.rgb;
    var n = n_base;

    if (is_skin) {
        // ① 皮肤颜色细节：低频血色斑驳 + 局部充血 + 高频毛孔色差。
        let mott = fbm3(in.world_pos * 21.0);
        let blood = smoothstep(0.32, 0.86, fbm3(in.world_pos * 8.0 + vec3<f32>(3.7, 1.3, 8.2)));
        let pore = fbm3(in.world_pos * 170.0);
        base = base * (0.90 + 0.10 * mott);
        base = mix(base, base * vec3<f32>(1.10, 0.70, 0.60) + vec3<f32>(0.010, 0.0, 0.0), blood * 0.14);
        base = base * (0.96 + 0.08 * pore);
        // ② 毛孔微法线：用 3D 噪声高度场求切向梯度，扰动法线。
        let pw = in.world_pos * 165.0;
        let eps = 0.42;
        let h0 = fbm3(pw);
        let gx = fbm3(pw + vec3<f32>(eps, 0.0, 0.0)) - h0;
        let gy = fbm3(pw + vec3<f32>(0.0, eps, 0.0)) - h0;
        let gz = fbm3(pw + vec3<f32>(0.0, 0.0, eps)) - h0;
        let g = vec3<f32>(gx, gy, gz);
        let gt = g - n * dot(g, n);
        n = normalize(n - gt * 0.85);
    } else if (is_hair) {
        // 发丝：沿着高度拉长的条纹噪声，调制底色与高光。
        let strand = vnoise(vec3<f32>(in.world_pos.x * 92.0, in.world_pos.y * 15.0, in.world_pos.z * 92.0));
        let strand2 = vnoise(vec3<f32>(in.world_pos.x * 170.0, in.world_pos.y * 26.0, in.world_pos.z * 170.0 + 4.0));
        let st = clamp(strand * 0.65 + strand2 * 0.35, 0.0, 1.0);
        base = base * (0.50 + 0.95 * st);
    }

    let ndl_raw = dot(n, l);
    let nl_pos = max(ndl_raw, 0.0);
    let ndv = max(dot(n, v), 1e-4);

    // ① pre-integrated skin diffuse：法线按曲率做高斯预积分，避免明暗交界过硬。
    let lut_u = clamp(dot(n_base, l) * 0.5 + 0.5, 0.0, 1.0);
    let skin_pre = textureSampleLevel(skin_lut, lut_sampler, vec2<f32>(lut_u, curvature), 0.0).r;
    let diffuse_nl = mix(nl_pos, max(skin_pre, 0.0), skin);
    let sh = shadow_factor(in.world_pos, max(nl_pos, 0.0));
    let light_col = vec3<f32>(1.0, 0.95, 0.88) * 1.50;

    let r_dir = reflect(-v, n);
    let env_diff = textureSampleLevel(env_tex, env_sampler, env_uv(n_base), 5.0).rgb;
    let prefiltered = textureSampleLevel(env_tex, env_sampler, env_uv(r_dir), rough * ENV_MAX_MIP).rgb;
    let brdf = textureSampleLevel(brdf_lut, lut_sampler, vec2<f32>(ndv, rough), 0.0).rg;

    var colour = vec3<f32>(0.0, 0.0, 0.0);

    if (is_eye) {
        // ③ 眼睛：眼白/虹膜/瞳孔有独立层次；湿表面用强 Fresnel 环境反射 + 锐利高光模拟角膜反光。
        let sclera = base.r > 0.5;
        if (sclera) {
            let vein = smoothstep(0.70, 0.94, fbm3(in.world_pos * 230.0));
            base = mix(base, vec3<f32>(0.58, 0.24, 0.20), vein * 0.20);
        }
        let eye_rough = max(rough, 0.025);
        let f0 = vec3<f32>(0.04);
        let fp = 0.04 + 0.96 * pow(1.0 - ndv, 5.0);
        let env_sharp = textureSampleLevel(env_tex, env_sampler, env_uv(reflect(-v, n_base)), 0.35).rgb;
        let direct_diff = base * (0.30 + 0.70 * diffuse_nl) * (1.0 / PI);
        let spec_eye = spec_term(n, v, l, eye_rough, f0);
        let ambient_eye = base * env_diff * (0.55 - 0.25 * skin);
        colour = direct_diff * light_col * sh
            + spec_eye * light_col * sh * 2.6
            + env_sharp * vec3<f32>(fp) * 1.55
            + ambient_eye * u.params.w;
        colour += vec3<f32>(0.015, 0.013, 0.012) * pow(max(dot(reflect(-l, n), v), 0.0), 90.0);
    } else if (is_hair) {
        // ⑤ hair cards / 发帽：拉长噪声条纹 + 锐利发丝高光 + 较柔的环境反射。
        let direct_spec = spec_term(n, v, l, max(rough * 0.55, 0.12), vec3<f32>(0.055, 0.045, 0.038));
        let h = normalize(l + v);
        let sheen = pow(max(dot(n, h), 0.0), 46.0) * 0.20;
        let direct = (base * (1.0 - metallic) / PI * diffuse_nl + direct_spec + vec3<f32>(0.24, 0.17, 0.11) * sheen * diffuse_nl) * light_col * sh;
        let f0 = vec3<f32>(0.05, 0.045, 0.04);
        let spec_ibl = prefiltered * (f0 * brdf.x + vec3<f32>(brdf.y)) * (1.0 - 0.35 * rough);
        let diffuse_ibl = env_diff * base * 0.95;
        colour = direct + (diffuse_ibl + spec_ibl) * u.params.w * 0.85;
    } else {
        // ③ Cook-Torrance 直接光（布料/鞋/皮肤）。
        let f0 = mix(vec3<f32>(0.04), base, metallic);
        let direct_spec = spec_term(n, v, l, rough, f0);
        // ② 皮肤双叶高光：宽叶（roughness 0.46）+ 窄叶（油脂/汗液 sheen，roughness 0.42*rough）。
        var spec_total = direct_spec;
        if (is_skin) {
            let rough2 = clamp(rough * 0.42, 0.09, 0.34);
            spec_total += spec_term(n, v, l, rough2, vec3<f32>(0.035)) * 0.42;
        }
        let diffuse = (base * (1.0 - metallic)) / PI;
        let direct = (diffuse * diffuse_nl + spec_total) * light_col * sh;

        // ③ split-sum IBL：程序化预滤波环境（各 mip 对应 roughness）+ 数值 BRDF LUT。
        let spec_ibl = prefiltered * (f0 * brdf.x + vec3<f32>(brdf.y)) * (1.0 - 0.25 * rough);
        let diffuse_ibl = env_diff * base * (1.0 - metallic) * 0.92;
        let ambient = (diffuse_ibl + spec_ibl) * u.params.w;
        colour = direct + ambient;

        // ② 次表面散射解析近似（红光在暗侧/薄处透出）；屏幕空间模糊在后续可分离 pass 叠加。
        let sss_tint = vec3<f32>(1.0, 0.34, 0.22);
        let back_scatter = pow(clamp(1.0 - ndl_raw, 0.0, 1.0), 2.3) * (0.35 + 0.65 * diffuse_nl);
        let rim = pow(1.0 - ndv, 3.0) * 0.10;
        colour += sss_tint * (skin * (back_scatter * 0.105 + rim) * (0.55 + 0.45 * sh));
    }

    let toned = aces(colour * 1.05);
    return vec4<f32>(toned, skin);
}
"#;

const POST_SHADER: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct PostOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    let xy = pts[idx];
    return vec4<f32>(xy, 0.0, 1.0);
}

fn blur_mask(uv: vec2<f32>, step_px: vec2<f32>) -> vec4<f32> {
    let dims = vec2<f32>(textureDimensions(tex_a));
    let step = step_px / dims;
    var acc = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    var wsum = 0.0;
    for (var k: i32 = -5; k <= 5; k = k + 1) {
        let fk = f32(k);
        let w = exp(-(fk * fk) / 7.0);
        let s = textureSampleLevel(tex_a, samp, uv + step * (fk * 1.35), 0.0);
        let mask = s.a;
        acc += vec4<f32>(s.rgb * mask, mask) * w;
        wsum += w;
    }
    return acc / max(wsum, 1e-4);
}

@fragment
fn fs_blur_h(in: PostOut) -> @location(0) vec4<f32> {
    let uv = in.pos.xy / vec2<f32>(textureDimensions(tex_a));
    return blur_mask(uv, vec2<f32>(1.0, 0.0));
}

@fragment
fn fs_blur_v(in: PostOut) -> @location(0) vec4<f32> {
    let uv = in.pos.xy / vec2<f32>(textureDimensions(tex_a));
    return blur_mask(uv, vec2<f32>(0.0, 1.0));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

@fragment
fn fs_composite(in: PostOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(tex_a));
    let uv = in.pos.xy / dims;
    let texel = 1.0 / dims;
    let scene = textureSampleLevel(tex_a, samp, uv, 0.0);
    let sss = textureSampleLevel(tex_b, samp, uv, 0.0);
    let mask = clamp(scene.a, 0.0, 1.0);
    let skin_avg = sss.rgb / max(sss.a, 1e-4);
    let smoothed = mix(scene.rgb, skin_avg, 0.28 * mask);
    let dark = 1.0 - clamp(luma(scene.rgb), 0.0, 1.0);
    let col0 = smoothed + vec3<f32>(0.030, 0.010, 0.006) * mask * dark;

    // ④ 近似 FXAA：5 抽头邻域亮度对比，边缘处按方向混合抑制锯齿。
    let n = textureSampleLevel(tex_a, samp, uv + vec2<f32>(0.0, -texel.y), 0.0).rgb;
    let s = textureSampleLevel(tex_a, samp, uv + vec2<f32>(0.0, texel.y), 0.0).rgb;
    let e = textureSampleLevel(tex_a, samp, uv + vec2<f32>(texel.x, 0.0), 0.0).rgb;
    let w = textureSampleLevel(tex_a, samp, uv + vec2<f32>(-texel.x, 0.0), 0.0).rgb;
    let lc = luma(col0);
    let ln = luma(n);
    let ls = luma(s);
    let le = luma(e);
    let lw = luma(w);
    let lmin = min(lc, min(min(ln, ls), min(le, lw)));
    let lmax = max(lc, max(max(ln, ls), max(le, lw)));
    let contrast = lmax - lmin;
    let avg = (col0 + n + s + e + w) * 0.2;
    let edge = smoothstep(0.05, 0.22, contrast);
    let col = mix(col0, avg, edge * 0.62);
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const UNIFORM_SIZE: usize = 176;

struct Uniforms {
    view_proj: Mat4,
    light_view_proj: Mat4,
    eye: Vec3,
    light: Vec3,
    params: [f32; 4],
}

impl Uniforms {
    fn to_bytes(&self) -> [u8; UNIFORM_SIZE] {
        let mut out = [0u8; UNIFORM_SIZE];
        let vp = self.view_proj.to_cols_array();
        for (i, v) in vp.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        let lp = self.light_view_proj.to_cols_array();
        for (i, v) in lp.iter().enumerate() {
            out[64 + i * 4..68 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        let e = [self.eye.x, self.eye.y, self.eye.z, 1.0];
        for (i, v) in e.iter().enumerate() {
            out[128 + i * 4..132 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        let l = [self.light.x, self.light.y, self.light.z, 0.0];
        for (i, v) in l.iter().enumerate() {
            out[144 + i * 4..148 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in self.params.iter().enumerate() {
            out[160 + i * 4..164 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        out
    }
}

pub struct SceneRenderer {
    width: u32,
    height: u32,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    blur_h_pipeline: wgpu::RenderPipeline,
    blur_v_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    main_bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
    post_h_bind_group: wgpu::BindGroup,
    post_v_bind_group: wgpu::BindGroup,
    post_composite_bind_group: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
    main_color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    shadow_view: wgpu::TextureView,
    sss_h_view: wgpu::TextureView,
    sss_v_view: wgpu::TextureView,
    output_texture: wgpu::Texture,
    output_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    bytes_per_row: u32,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    index_count: u32,
    vertex_count: u32,
    triangle_count: u32,
    last_build_ms: f32,
    last_render_ms: f32,
    options: SceneOptions,
}

fn align_up(v: u32, a: u32) -> u32 {
    (v + a - 1) / a * a
}

fn make_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene3d-texture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn write_mip(device: &wgpu::Device, queue: &wgpu::Queue, tex: &wgpu::Texture, mip: u32, width: u32, height: u32, data: &[u8]) {
    let (padded, stride) = pad_rows(data, width, height);
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: tex,
            mip_level: mip,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &padded,
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(stride),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    let _ = device;
}

impl SceneRenderer {
    pub fn new(width: u32, height: u32, options: SceneOptions) -> Result<Self, String> {
        if width < 64 || height < 64 || width > 2048 || height > 2048 {
            return Err(format!("非法视口尺寸 {width}x{height}"));
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        // 依次尝试：独显级 → 省电级 → 软件/兜底适配器。
        // 全都拿不到就明确报错，由上层禁用 3D 工作台，终端主体功能不受影响。
        let mut adapter = None;
        for (pref, fallback) in [
            (wgpu::PowerPreference::HighPerformance, false),
            (wgpu::PowerPreference::LowPower, false),
            (wgpu::PowerPreference::LowPower, true),
        ] {
            adapter = crate::block_on::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: pref,
                compatible_surface: None,
                force_fallback_adapter: fallback,
            }));
            if adapter.is_some() {
                break;
            }
        }
        let adapter = adapter.ok_or_else(|| {
            "没有可用的 GPU 图形适配器（Vulkan / 兜底适配器均不可用）；3D 工作台暂不可用，终端功能不受影响".to_string()
        })?;
        let (device, queue) = crate::block_on::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("zd-scene3d-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
            },
            None,
        ))
        .map_err(|e| format!("创建 GPU 设备失败: {e}"))?;

        let main_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene3d-main-shader"),
            source: wgpu::ShaderSource::Wgsl(MAIN_SHADER.into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene3d-post-shader"),
            source: wgpu::ShaderSource::Wgsl(POST_SHADER.into()),
        });

        // 主渲染 BindGroupLayout：uniform + 环境贴图 + BRDF/皮肤 LUT + 阴影贴图 + 采样器。
        let main_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene3d-main-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene3d-shadow-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene3d-post-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let main_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene3d-main-layout"),
            bind_group_layouts: &[&main_bgl],
            push_constant_ranges: &[],
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene3d-shadow-layout"),
            bind_group_layouts: &[&shadow_bgl],
            push_constant_ranges: &[],
        });
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene3d-post-layout"),
            bind_group_layouts: &[&post_bgl],
            push_constant_ranges: &[],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 40, shader_location: 3 },
            ],
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene3d-pipeline"),
            layout: Some(&main_layout),
            vertex: wgpu::VertexState {
                module: &main_shader,
                entry_point: "vs",
                buffers: &[vertex_layout.clone()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &main_shader,
                entry_point: "fs",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene3d-shadow-pipeline"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &main_shader,
                entry_point: "vs_shadow",
                buffers: &[vertex_layout.clone()],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let post_pipeline_desc = |label: &'static str, entry: &'static str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&post_layout),
                vertex: wgpu::VertexState {
                    module: &post_shader,
                    entry_point: "vs_post",
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &post_shader,
                    entry_point: entry,
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
            })
        };
        let blur_h_pipeline = post_pipeline_desc("scene3d-blur-h", "fs_blur_h", wgpu::TextureFormat::Rgba8Unorm);
        let blur_v_pipeline = post_pipeline_desc("scene3d-blur-v", "fs_blur_v", wgpu::TextureFormat::Rgba8Unorm);
        let composite_pipeline = post_pipeline_desc("scene3d-composite", "fs_composite", wgpu::TextureFormat::Rgba8UnormSrgb);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d-uniforms"),
            size: UNIFORM_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // 程序化环境（带 mip 的等距柱状预滤波贴图）。
        let env_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene3d-env"),
            size: wgpu::Extent3d { width: ENV_W, height: ENV_H, depth_or_array_layers: 1 },
            mip_level_count: ENV_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, (w, h, data)) in build_env_mips().iter().enumerate() {
            write_mip(&device, &queue, &env_texture, level as u32, *w, *h, data);
        }
        let env_view = env_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let brdf_size = 64u32;
        let brdf_texture = make_texture(
            &device, brdf_size, brdf_size,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        write_mip(&device, &queue, &brdf_texture, 0, brdf_size, brdf_size, &build_brdf_lut(brdf_size));
        let brdf_view = brdf_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let skin_size = 64u32;
        let skin_texture = make_texture(
            &device, skin_size, skin_size,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        write_mip(&device, &queue, &skin_texture, 0, skin_size, skin_size, &build_skin_lut(skin_size));
        let skin_view = skin_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let env_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene3d-env-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            lod_min_clamp: 0.0,
            lod_max_clamp: (ENV_MIPS - 1) as f32,
            ..Default::default()
        });
        let lut_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene3d-lut-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene3d-shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let shadow_texture = make_texture(
            &device, SHADOW_SIZE, SHADOW_SIZE,
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let main_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene3d-main-bind-group"),
            layout: &main_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&env_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&env_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&brdf_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&skin_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&shadow_sampler) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&lut_sampler) },
            ],
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene3d-shadow-bind-group"),
            layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() }],
        });

        // 主颜色（rgb=线性场景色，a=皮肤 mask，供 SSE 模糊使用）、深度、分离 SSS 中间纹理与输出纹理。
        let main_color_tex = make_texture(
            &device, width, height,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let main_color_view = main_color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_tex = make_texture(
            &device, width, height,
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let sss_h_tex = make_texture(
            &device, width, height,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let sss_h_view = sss_h_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let sss_v_tex = make_texture(
            &device, width, height,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let sss_v_view = sss_v_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let output_texture = make_texture(
            &device, width, height,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let output_view = output_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene3d-post-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let post_bind = |tex_a: &wgpu::TextureView, tex_b: &wgpu::TextureView| -> wgpu::BindGroup {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene3d-post-bind-group"),
                layout: &post_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(tex_a) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(tex_b) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&post_sampler) },
                ],
            })
        };
        let post_h_bind_group = post_bind(&main_color_view, &main_color_view);
        let post_v_bind_group = post_bind(&sss_h_view, &sss_h_view);
        let post_composite_bind_group = post_bind(&main_color_view, &sss_v_view);

        let bytes_per_row = align_up(width * 4, 256);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d-readback"),
            size: (bytes_per_row as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut s = Self {
            width,
            height,
            device,
            queue,
            pipeline,
            shadow_pipeline,
            blur_h_pipeline,
            blur_v_pipeline,
            composite_pipeline,
            main_bind_group,
            shadow_bind_group,
            post_h_bind_group,
            post_v_bind_group,
            post_composite_bind_group,
            uniform_buffer,
            main_color_view,
            depth_view,
            shadow_view,
            sss_h_view,
            sss_v_view,
            output_texture,
            output_view,
            readback,
            bytes_per_row,
            vertex_buffer: None,
            index_buffer: None,
            index_count: 0,
            vertex_count: 0,
            triangle_count: 0,
            last_build_ms: 0.0,
            last_render_ms: 0.0,
            options: SceneOptions::default(),
        };
        s.update(options)?;
        Ok(s)
    }

    pub fn update(&mut self, options: SceneOptions) -> Result<(), String> {
        let start = Instant::now();
        let mesh: TriMesh = if options.kind == "model" {
            load_gltf_mesh(&options.model_path)?
        } else {
            let spec = HumanSpec {
                outfit: options.outfit,
                skin: options.skin_color,
                cloth: options.cloth_color,
                height: options.height_scale,
                build: options.build_scale,
            };
            if options.human_style <= 0 {
                build_human(&spec)
            } else if options.human_style == 2 {
                build_realistic_human_lod(&spec, 1)
            } else {
                build_realistic_human(&spec)
            }
        };
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            return Err("场景网格为空".to_string());
        }
        let vb = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene3d-vertices"),
            contents: unsafe {
                std::slice::from_raw_parts(
                    mesh.vertices.as_ptr() as *const u8,
                    mesh.vertices.len() * size_of::<Vertex>(),
                )
            },
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ib = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene3d-indices"),
            contents: unsafe {
                std::slice::from_raw_parts(
                    mesh.indices.as_ptr() as *const u8,
                    mesh.indices.len() * size_of::<u32>(),
                )
            },
            usage: wgpu::BufferUsages::INDEX,
        });
        self.vertex_buffer = Some(vb);
        self.index_buffer = Some(ib);
        self.vertex_count = mesh.vertices.len() as u32;
        self.triangle_count = (mesh.indices.len() / 3) as u32;
        self.index_count = mesh.indices.len() as u32;
        self.last_build_ms = start.elapsed().as_secs_f32() * 1000.0;
        self.options = options;
        Ok(())
    }

    pub fn current_options(&self) -> &SceneOptions {
        &self.options
    }

    /// 面数/耗时读数，供 Compose 3D 工作台显示（移动端性能可观测）。
    pub fn stats_json(&self) -> String {
        format!(
            "{{\"ok\":true,\"vertices\":{},\"triangles\":{},\"build_ms\":{:.2},\"render_ms\":{:.2},\"style\":{},\"lod\":{}}}",
            self.vertex_count, self.triangle_count, self.last_build_ms, self.last_render_ms, self.options.human_style,
            if self.options.human_style == 2 { 1 } else { 0 }
        )
    }

    pub fn render(&mut self, yaw_deg: f32, pitch_deg: f32, zoom: f32) -> Result<Vec<u8>, String> {
        let render_start = Instant::now();
        let (Some(vb), Some(ib)) = (self.vertex_buffer.as_ref(), self.index_buffer.as_ref()) else {
            return Err("场景尚未初始化".to_string());
        };
        let aspect = self.width as f32 / self.height as f32;
        let yaw = yaw_deg.to_radians();
        let pitch = pitch_deg.clamp(-75.0, 80.0).to_radians();
        let zoom = zoom.clamp(0.35, 3.0);
        let radius = 3.7 / zoom;
        let target = Vec3::new(0.0, 0.92, 0.0);
        let eye = target + Vec3::new(
            radius * pitch.cos() * yaw.sin(),
            radius * pitch.sin(),
            radius * pitch.cos() * yaw.cos(),
        );
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let proj = Mat4::perspective_rh(42.0_f32.to_radians(), aspect, 0.05, 100.0);

        let light_dir = Vec3::new(0.45, 0.82, 0.58).normalize_or_zero();
        let light_target = Vec3::new(0.0, 0.95, 0.0);
        let light_eye = light_target + light_dir * 4.0;
        let light_view = Mat4::look_at_rh(light_eye, light_target, Vec3::Y);
        let light_proj = Mat4::orthographic_rh(-1.15, 1.15, -1.15, 1.15, 0.1, 8.0);
        let realistic_flag = if self.options.kind == "model" || self.options.human_style > 0 { 1.0 } else { 0.0 };
        let uniforms = Uniforms {
            view_proj: proj * view,
            light_view_proj: light_proj * light_view,
            eye,
            light: light_dir,
            params: [realistic_flag, 0.0, 0.0, 1.0],
        };
        self.queue.write_buffer(&self.uniform_buffer, 0, &uniforms.to_bytes());

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scene3d-encoder"),
        });

        // 1) 阴影深度通道（正交光源相机）。
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.shadow_pipeline);
            pass.set_bind_group(0, &self.shadow_bind_group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.index_count, 0, 0..1);
        }

        // 2) 主通道：PBR + IBL + 阴影 + 预积分皮肤，alpha 写皮肤 mask。
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d-main-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.main_color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.026, g: 0.031, b: 0.046, a: 0.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.main_bind_group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.index_count, 0, 0..1);
        }

        // 3) 可分离 SSS：水平模糊 → 垂直模糊（只对皮肤 mask 加权）。
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d-sss-h"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.sss_h_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.blur_h_pipeline);
            pass.set_bind_group(0, &self.post_h_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d-sss-v"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.sss_v_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.blur_v_pipeline);
            pass.set_bind_group(0, &self.post_v_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        // 4) 合成：把模糊后的皮肤散射叠回场景，写入最终输出纹理。
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d-composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.output_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &self.post_composite_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &self.output_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &self.readback,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(self.bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = self.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|_| "回读 GPU 帧超时".to_string())?
            .map_err(|e| format!("回读 GPU 帧失败: {e}"))?;
        let data = slice.get_mapped_range();
        let row_bytes = (self.width * 4) as usize;
        let mut out = vec![0u8; row_bytes * self.height as usize];
        for y in 0..self.height as usize {
            let src = y * self.bytes_per_row as usize;
            let dst = y * row_bytes;
            out[dst..dst + row_bytes].copy_from_slice(&data[src..src + row_bytes]);
        }
        drop(data);
        self.readback.unmap();
        // 强制 alpha=255，避免 Android Bitmap 预乘把颜色弄暗
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
        self.last_render_ms = render_start.elapsed().as_secs_f32() * 1000.0;
        Ok(out)
    }
}