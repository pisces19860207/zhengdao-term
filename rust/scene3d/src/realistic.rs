// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 写实向程序化人体：Loop 细分曲面 ＋ XPBD 垂坠布料 ＋ 解剖示意形体。
//! 不下载任何外部模型/贴图；所有网格都在运行时由第一方代码生成。

use super::cloth::{self, ClothParams, Collider};
use super::math::Vec3;
use super::mesh::{argb_to_rgba, cylinder, disc, ellipsoid, HumanSpec, TriMesh, Vertex};
use super::subdiv::loop_subdivide;

// 材质约定：material = [roughness, metallic, 类别, curvature]；
// 类别 0=布料/鞋，1=皮肤，2=眼睛，3=头发（由第一方 WGSL 着色器分流）。
const SKIN_MAT: [f32; 4] = [0.46, 0.0, 1.0, 0.34];
const CLOTH_MAT: [f32; 4] = [0.84, 0.0, 0.0, 0.0];
const HAIR_MAT: [f32; 4] = [0.34, 0.0, 3.0, 0.0];
const EYE_SCLERA_MAT: [f32; 4] = [0.18, 0.0, 2.0, 0.0];
const EYE_IRIS_MAT: [f32; 4] = [0.045, 0.0, 2.0, 0.0];
const EYE_PUPIL_MAT: [f32; 4] = [0.02, 0.0, 2.0, 0.0];
const SHOE_MAT: [f32; 4] = [0.52, 0.0, 0.0, 0.0];

fn scale_color(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, 1.0]
}

fn set_material(m: &mut TriMesh, mat: [f32; 4]) {
    for v in &mut m.vertices {
        v.material = mat;
    }
}

fn mat_ellipsoid(center: Vec3, radii: Vec3, color: [f32; 4], mat: [f32; 4], lat: usize, lon: usize) -> TriMesh {
    let mut m = ellipsoid(center, radii, color, lat, lon);
    set_material(&mut m, mat);
    m
}

fn gauss(x: f32, mu: f32, sigma: f32) -> f32 {
    let t = (x - mu) / sigma;
    (-t * t).exp()
}

fn frame(axis: Vec3) -> (Vec3, Vec3) {
    let a = axis.normalize_or_zero();
    let helper = if a.y.abs() > 0.9 { Vec3::Z } else { Vec3::Y };
    let u = a.cross(helper).normalize_or_zero();
    let v = a.cross(u).normalize_or_zero();
    (u, v)
}

fn frame_with_hint(axis: Vec3, hint_u: Vec3) -> (Vec3, Vec3) {
    let a = axis.normalize_or_zero();
    let mut u = hint_u - a * hint_u.dot(a);
    if u.length_squared() < 1e-6 {
        return frame(a);
    }
    u = u.normalize_or_zero();
    let v = a.cross(u).normalize_or_zero();
    (u, v)
}

struct Ring {
    center: Vec3,
    rx: f32,
    rz: f32,
    u: Vec3,
    v: Vec3,
}

/// 把一串截面环封成三角网格；j 沿 start→end，环参数 θ 从 u 到 v，u×v 与轴向同向。
fn rings_mesh(
    rings: &[Ring],
    nu: usize,
    cap_start: Option<Vec3>,
    cap_end: Option<Vec3>,
    color: [f32; 4],
    mat: [f32; 4],
) -> TriMesh {
    let mut m = TriMesh::default();
    let nu = nu.max(4);
    for ring in rings {
        for i in 0..nu {
            let a = i as f32 / nu as f32 * std::f32::consts::TAU;
            let dir = ring.u * a.cos() + ring.v * a.sin();
            let p = ring.center + Vec3::new(dir.x * ring.rx, dir.y * ring.rx, dir.z * ring.rz);
            m.vertices.push(Vertex::with_material(p, Vec3::Y, color, mat));
        }
    }
    for j in 0..rings.len().saturating_sub(1) {
        for i in 0..nu {
            let i2 = (i + 1) % nu;
            let a = (j * nu + i) as u32;
            let b = (j * nu + i2) as u32;
            let c = ((j + 1) * nu + i) as u32;
            let d = ((j + 1) * nu + i2) as u32;
            m.indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    if let Some(c) = cap_start {
        let ci = m.vertices.len() as u32;
        m.vertices.push(Vertex::with_material(c, Vec3::Y, color, mat));
        for i in 0..nu {
            let i2 = (i + 1) % nu;
            m.indices.extend_from_slice(&[ci, i2 as u32, i as u32]);
        }
    }
    if let Some(c) = cap_end {
        let ci = m.vertices.len() as u32;
        m.vertices.push(Vertex::with_material(c, Vec3::Y, color, mat));
        let base = (rings.len().saturating_sub(1) * nu) as u32;
        for i in 0..nu {
            let i2 = (i + 1) % nu;
            m.indices.extend_from_slice(&[ci, base + i as u32, base + i2 as u32]);
        }
    }
    m
}

/// 躯干轮廓控制点：(y, 半宽 rx, 半厚 rz)，都按基础身高 1.8m 左右写。
const TORSO_PROFILE: &[(f32, f32, f32)] = &[
    (0.86, 0.166, 0.114),
    (0.95, 0.183, 0.124),
    (1.04, 0.154, 0.105),
    (1.14, 0.160, 0.112),
    (1.27, 0.196, 0.130),
    (1.36, 0.212, 0.128),
    (1.42, 0.216, 0.116),
    (1.46, 0.170, 0.098),
    (1.50, 0.078, 0.078),
];

fn torso_radii(y: f32) -> (f32, f32) {
    let y = y.clamp(TORSO_PROFILE[0].0, TORSO_PROFILE[TORSO_PROFILE.len() - 1].0);
    for w in TORSO_PROFILE.windows(2) {
        let (y0, rx0, rz0) = w[0];
        let (y1, rx1, rz1) = w[1];
        if y >= y0 && y <= y1 {
            let mut t = (y - y0) / (y1 - y0).max(1e-5);
            t = t * t * (3.0 - 2.0 * t);
            return (rx0 + (rx1 - rx0) * t, rz0 + (rz1 - rz0) * t);
        }
    }
    let last = TORSO_PROFILE[TORSO_PROFILE.len() - 1];
    (last.1, last.2)
}

fn torso_mesh(skin: [f32; 4], detail: u32) -> TriMesh {
    let nu = if detail >= 2 { 18usize } else { 14usize };
    let nv = if detail >= 2 { 16usize } else { 13usize };
    let mut rings = Vec::with_capacity(nv);
    let u = Vec3::X;
    let v = Vec3::new(0.0, 0.0, -1.0);
    for j in 0..nv {
        let t = j as f32 / (nv - 1) as f32;
        let y = 0.86 + (1.50 - 0.86) * t;
        let (rx, rz) = torso_radii(y);
        // 胸大肌前凸、臀部后凸：在环形网格上做幅度很小的非对称塑形。
        let chest = 1.0 + 0.11 * gauss(y, 1.30, 0.085);
        let glute = 1.0 + 0.14 * gauss(y, 0.985, 0.075);
        rings.push(Ring {
            center: Vec3::new(0.0, y, 0.0),
            rx,
            rz: rz * chest.max(glute),
            u,
            v,
        });
    }
    let raw = rings_mesh(
        &rings,
        nu,
        Some(Vec3::new(0.0, 0.85, 0.0)),
        Some(Vec3::new(0.0, 1.51, 0.0)),
        skin,
        SKIN_MAT,
    );
    loop_subdivide(&raw, detail.clamp(1, 2) as usize)
}

fn capsule_mesh(a: Vec3, b: Vec3, ra: f32, rb: f32, color: [f32; 4], mat: [f32; 4], subdiv: usize) -> TriMesh {
    let axis = b - a;
    let len = axis.length_squared().sqrt().max(1e-4);
    let dir = axis * (1.0 / len);
    let (u, v) = frame(dir);
    let body_rings = 4usize;
    let cap_rings = 2usize;
    let mut rings = Vec::with_capacity(body_rings + cap_rings * 2);
    for k in 1..=cap_rings {
        let ang = -std::f32::consts::FRAC_PI_2 + k as f32 * (std::f32::consts::FRAC_PI_2 / cap_rings as f32);
        let c = a + dir * (ra * ang.sin());
        rings.push(Ring { center: c, rx: ra * ang.cos(), rz: ra * ang.cos(), u, v });
    }
    for k in 1..body_rings {
        let t = k as f32 / body_rings as f32;
        let r = ra + (rb - ra) * t;
        rings.push(Ring { center: a + axis * t, rx: r, rz: r, u, v });
    }
    for k in 0..cap_rings {
        let ang = k as f32 * (std::f32::consts::FRAC_PI_2 / cap_rings as f32);
        let c = b + dir * (rb * ang.sin());
        rings.push(Ring { center: c, rx: rb * ang.cos(), rz: rb * ang.cos(), u, v });
    }
    let raw = rings_mesh(&rings, 7, Some(a - dir * ra), Some(b + dir * rb), color, mat);
    if subdiv > 0 {
        loop_subdivide(&raw, subdiv)
    } else {
        let mut m = raw;
        m.recompute_normals();
        m
    }
}

fn sample_path(points: &[Vec3], radii: &[f32], t: f32) -> (Vec3, f32, Vec3) {
    let segs = points.len().saturating_sub(1);
    if segs == 0 {
        return (points[0], radii[0], Vec3::Y);
    }
    let f = t.clamp(0.0, 1.0) * segs as f32;
    let k = (f.floor() as usize).min(segs - 1);
    let lt = f - k as f32;
    let p = points[k] + (points[k + 1] - points[k]) * lt;
    let r = radii[k] + (radii[k + 1] - radii[k]) * lt;
    let d = (points[k + 1] - points[k]).normalize_or_zero();
    (p, r, d)
}

/// 沿折线中心线放样一条连续的肢体（无接缝），再 Loop 细分一次。
fn limb_loft(points: &[Vec3], radii: &[f32], nu: usize, per_seg: usize, color: [f32; 4], mat: [f32; 4], detail: u32) -> TriMesh {
    let mut stations: Vec<(Vec3, f32, Vec3)> = Vec::new();
    let segs = points.len() - 1;
    for k in 0..segs {
        let start = if k == 0 { 0 } else { 1 };
        for s in start..=per_seg {
            let t = s as f32 / per_seg as f32;
            let p = points[k] + (points[k + 1] - points[k]) * t;
            let r = radii[k] + (radii[k + 1] - radii[k]) * t;
            let d = (points[k + 1] - points[k]).normalize_or_zero();
            stations.push((p, r, d));
        }
    }
    let mut rings = Vec::with_capacity(stations.len());
    let mut hint = frame(stations[0].2).0;
    for (p, r, d) in &stations {
        let (u, v) = frame_with_hint(*d, hint);
        hint = u;
        rings.push(Ring { center: *p, rx: *r, rz: *r, u, v });
    }
    let d0 = (points[1] - points[0]).normalize_or_zero();
    let dn = (points[segs] - points[segs - 1]).normalize_or_zero();
    let raw = rings_mesh(
        &rings,
        nu,
        Some(points[0] - d0 * radii[0]),
        Some(points[segs] + dn * radii[segs]),
        color,
        mat,
    );
    loop_subdivide(&raw, detail.clamp(1, 2) as usize)
}

fn head_mesh(skin: [f32; 4], detail: u32) -> (TriMesh, Vec3) {
    let head = Vec3::new(0.0, 1.675, 0.0);
    let hi = detail >= 2;
    let mut m = TriMesh::default();
    m.append(&mat_ellipsoid(head, Vec3::new(0.112, 0.135, 0.118), skin, SKIN_MAT, if hi { 12 } else { 8 }, if hi { 16 } else { 10 }));
    // 下颌、鼻、耳、唇：示意性的解剖块，细分后融合为柔和轮廓。
    m.append(&mat_ellipsoid(Vec3::new(0.0, 1.622, 0.028), Vec3::new(0.086, 0.070, 0.090), skin, SKIN_MAT, if hi { 9 } else { 6 }, if hi { 12 } else { 8 }));
    m.append(&mat_ellipsoid(Vec3::new(0.0, 1.662, 0.114), Vec3::new(0.019, 0.030, 0.026), skin, SKIN_MAT, if hi { 8 } else { 5 }, if hi { 12 } else { 8 }));
    // 颧骨与眉弓：让脸部有起伏，不是一颗光滑鸡蛋。
    for sx in [-1.0f32, 1.0] {
        m.append(&mat_ellipsoid(
            head + Vec3::new(sx * 0.062, 0.010, 0.084),
            Vec3::new(0.036, 0.028, 0.030),
            skin,
            SKIN_MAT,
            6,
            10,
        ));
        m.append(&mat_ellipsoid(
            head + Vec3::new(sx * 0.045, 0.047, 0.100),
            Vec3::new(0.032, 0.012, 0.016),
            skin,
            SKIN_MAT,
            5,
            10,
        ));
    }
    for sx in [-1.0f32, 1.0] {
        m.append(&mat_ellipsoid(
            head + Vec3::new(sx * 0.112, 0.002, -0.012),
            Vec3::new(0.020, 0.038, 0.017),
            skin,
            SKIN_MAT,
            if hi { 7 } else { 5 },
            if hi { 10 } else { 8 },
        ));
    }
    // 下唇 + 上唇：肤色略深，形状更接近嘴部。
    m.append(&mat_ellipsoid(
        Vec3::new(0.0, 1.625, 0.108),
        Vec3::new(0.031, 0.007, 0.012),
        scale_color(skin, 0.78),
        SKIN_MAT,
        if hi { 6 } else { 4 },
        if hi { 10 } else { 8 },
    ));
    m.append(&mat_ellipsoid(
        Vec3::new(0.0, 1.635, 0.110),
        Vec3::new(0.027, 0.006, 0.010),
        scale_color(skin, 0.86),
        SKIN_MAT,
        if hi { 6 } else { 4 },
        if hi { 10 } else { 8 },
    ));
    (loop_subdivide(&m, detail.clamp(1, 2) as usize), head)
}

fn add_face_details(out: &mut TriMesh, head: Vec3, detail: u32) {
    let hi = detail >= 2;
    let white = [0.80, 0.77, 0.72, 1.0];
    let iris_outer = [0.070, 0.040, 0.020, 1.0];
    let iris_inner = [0.205, 0.105, 0.045, 1.0];
    let pupil = [0.008, 0.008, 0.010, 1.0];
    for sx in [-1.0f32, 1.0] {
        let eye = head + Vec3::new(sx * 0.044, 0.017, 0.105);
        // 眼白（湿表面，roughness 低，由眼睛着色分支加强角膜 Fresnel 反光）。
        out.append(&mat_ellipsoid(eye, Vec3::new(0.019, 0.013, 0.012), white, EYE_SCLERA_MAT, if hi { 9 } else { 6 }, if hi { 12 } else { 8 }));
        // 虹膜外环（深色）→ 虹膜内环（琥珀色）→ 瞳孔，形成径向颜色层次。
        out.append(&mat_ellipsoid(
            eye + Vec3::new(sx * 0.002, 0.0, 0.0102),
            Vec3::new(0.0088, 0.0088, 0.0058),
            iris_outer,
            EYE_IRIS_MAT,
            if hi { 8 } else { 5 },
            if hi { 12 } else { 8 },
        ));
        out.append(&mat_ellipsoid(
            eye + Vec3::new(sx * 0.002, 0.0, 0.0122),
            Vec3::new(0.0061, 0.0061, 0.0040),
            iris_inner,
            EYE_IRIS_MAT,
            if hi { 7 } else { 4 },
            if hi { 10 } else { 6 },
        ));
        out.append(&mat_ellipsoid(
            eye + Vec3::new(sx * 0.002, 0.0, 0.0140),
            Vec3::new(0.0028, 0.0028, 0.0022),
            pupil,
            EYE_PUPIL_MAT,
            5,
            8,
        ));
        // 眉毛：细长的深色小体
        out.append(&mat_ellipsoid(
            head + Vec3::new(sx * 0.047, 0.055, 0.103),
            Vec3::new(0.032, 0.006, 0.010),
            [0.028, 0.020, 0.015, 1.0],
            HAIR_MAT,
            4,
            8,
        ));
    }
}

/// 第一方 hair cards：在头皮椭球上按经度/高度分布一束束下垂的扁平发片（每片 4 段折线 + 锥形宽度）。
/// 不读取任何贴图；发丝层次与高光由后面 WGSL 的发丝噪声/各向异性高光补充。
fn hair_cards(hair_color: [f32; 4], detail: u32) -> TriMesh {
    let mut m = TriMesh::default();
    let center = Vec3::new(0.0, 1.700, 0.0);
    let rx = 0.118f32;
    let ry = 0.126f32;
    let rz = 0.124f32;
    let layers = if detail >= 2 { 5usize } else { 2usize };
    let per_layer = if detail >= 2 { 34usize } else { 18usize };
    let mut seed = 0x1234_5678u32;
    let mut rnd = || -> f32 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 8) & 0xffff) as f32 / 65535.0
    };
    for layer in 0..layers {
        let layer_t = layer as f32 / (layers.max(2) - 1) as f32;
        let rows = if layer == 0 { 3 } else { 4 };
        for k in 0..per_layer {
            let phi = (k as f32 + 0.5 + (rnd() - 0.5) * 0.45) / per_layer as f32 * std::f32::consts::TAU;
            let top = 0.10 + rnd() * 0.18;
            let front = phi.sin().max(0.0);
            // 前额发际线高一些，露出脸；后脑/两侧可以垂到耳后。
            let max_theta = 0.92 + 0.62 * (1.0 - front) + 0.10 * rnd();
            let theta = top + (max_theta - top) * (0.28 + 0.72 * layer_t);
            let dir = Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin());
            let root = center + Vec3::new(dir.x * rx, dir.y * ry, dir.z * rz) * 0.98;
            let outward = Vec3::new(dir.x / rx, dir.y / ry, dir.z / rz).normalize_or_zero();
            let swirl = Vec3::new(-phi.sin(), 0.0, phi.cos());
            let len = (0.055 + 0.075 * (1.0 - layer_t) + 0.03 * rnd()) * if front > 0.5 { 0.72 } else { 1.0 };
            // 发片贴着头皮向下垂：沿椭球切向的下坡方向，而不是向外飞。
            let down = Vec3::new(0.0, -1.0, 0.0);
            let mut down_tan = down - outward * down.dot(outward);
            if down_tan.length_squared() < 0.01 {
                down_tan = swirl;
            }
            down_tan = down_tan.normalize_or_zero();
            let side = down_tan.cross(outward).normalize_or_zero();
            let width0 = 0.006 + 0.007 * rnd();
            let shade = 0.72 + 0.46 * rnd();
            let col = [hair_color[0] * shade, hair_color[1] * shade, hair_color[2] * shade, 1.0];
            let base = m.vertices.len() as u32;
            for r in 0..rows {
                let t = r as f32 / (rows - 1) as f32;
                let wave = 0.004 * (t * 4.0 + k as f32 * 1.3 + layer as f32).sin() * t;
                let p = root
                    + down_tan * (len * t)
                    + side * wave
                    + outward * (0.009 * (t * 3.14159).sin() + 0.003 * (t * 6.0 + k as f32).sin().abs() - 0.004 * t * t);
                let w = width0 * (1.0 - 0.86 * t);
                for s in [-1.0f32, 1.0] {
                    m.vertices.push(Vertex::with_material(p + side * (w * s), Vec3::Y, col, HAIR_MAT));
                }
                if r > 0 {
                    let a = base + ((r - 1) * 2) as u32;
                    m.indices.extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
                }
            }
        }
    }
    m.recompute_normals();
    m
}

fn hair_cap_mesh(hair_color: [f32; 4], detail: u32) -> TriMesh {
    let hi = detail >= 2;
    let cap = mat_ellipsoid(
        Vec3::new(0.0, 1.725, -0.018),
        Vec3::new(0.118, 0.092, 0.118),
        hair_color,
        HAIR_MAT,
        if hi { 10 } else { 6 },
        if hi { 16 } else { 10 },
    );
    loop_subdivide(&cap, if hi { 1 } else { 0 })
}

fn hand_mesh(sx: f32, skin: [f32; 4], detail: u32) -> TriMesh {
    let hi = detail >= 2;
    let mut m = TriMesh::default();
    let palm = Vec3::new(sx * 0.336, 0.858, 0.048);
    m.append(&mat_ellipsoid(palm, Vec3::new(0.043, 0.068, 0.036), skin, SKIN_MAT, if hi { 8 } else { 6 }, if hi { 12 } else { 8 }));
    for (k, zoff) in [-0.028f32, -0.010, 0.008, 0.026].iter().enumerate() {
        let base = Vec3::new(sx * 0.334, 0.812, 0.048 + zoff);
        let mid = Vec3::new(sx * (0.334 + k as f32 * 0.001), 0.782, 0.047 + zoff * 1.06);
        let tip = Vec3::new(sx * (0.331 + k as f32 * 0.002), 0.748, 0.046 + zoff * 1.12);
        m.append(&limb_loft(&[base, mid, tip], &[0.0110, 0.0096, 0.0074], if hi { 8 } else { 6 }, if hi { 3 } else { 2 }, skin, SKIN_MAT, 0));
    }
    // 拇指：两段指骨 + 大鱼际
    m.append(&mat_ellipsoid(
        Vec3::new(sx * 0.300, 0.848, 0.058),
        Vec3::new(0.025, 0.032, 0.024),
        skin,
        SKIN_MAT,
        5,
        8,
    ));
    m.append(&limb_loft(
        &[
            Vec3::new(sx * 0.300, 0.850, 0.070),
            Vec3::new(sx * 0.292, 0.826, 0.080),
            Vec3::new(sx * 0.284, 0.800, 0.084),
        ],
        &[0.014, 0.012, 0.0092],
        if hi { 8 } else { 6 },
        2,
        skin,
        SKIN_MAT,
        0,
    ));
    // 指甲：指尖背侧小块，颜色比皮肤略亮。
    for (k, zoff) in [-0.028f32, -0.010, 0.008, 0.026].iter().enumerate() {
        m.append(&mat_ellipsoid(
            Vec3::new(sx * (0.331 + k as f32 * 0.002), 0.760, 0.040 + zoff * 1.12),
            Vec3::new(0.0055, 0.010, 0.0072),
            scale_color(skin, 1.14),
            SKIN_MAT,
            4,
            8,
        ));
    }
    loop_subdivide(&m, if hi { 1 } else { 0 })
}

fn foot_mesh(sx: f32, skin: [f32; 4], detail: u32) -> TriMesh {
    let hi = detail >= 2;
    let mut m = TriMesh::default();
    m.append(&mat_ellipsoid(
        Vec3::new(sx * 0.10, 0.060, 0.048),
        Vec3::new(0.054, 0.048, 0.118),
        skin,
        SKIN_MAT,
        if hi { 8 } else { 6 },
        if hi { 12 } else { 8 },
    ));
    m.append(&mat_ellipsoid(
        Vec3::new(sx * 0.10, 0.046, 0.140),
        Vec3::new(0.050, 0.033, 0.062),
        skin,
        SKIN_MAT,
        if hi { 7 } else { 5 },
        if hi { 10 } else { 8 },
    ));
    // 脚踝 + 五根脚趾
    m.append(&limb_loft(
        &[
            Vec3::new(sx * 0.10, 0.135, 0.0),
            Vec3::new(sx * 0.10, 0.085, 0.010),
            Vec3::new(sx * 0.10, 0.055, 0.030),
        ],
        &[0.046, 0.042, 0.050],
        if hi { 8 } else { 6 },
        2,
        skin,
        SKIN_MAT,
        0,
    ));
    for (k, zoff) in [0.0f32, -0.022, -0.040, -0.056, -0.070].iter().enumerate() {
        let len = 0.028 - k as f32 * 0.003;
        m.append(&capsule_mesh(
            Vec3::new(sx * (0.10 - k as f32 * 0.006), 0.038, 0.168 + 0.005 * (k as f32)),
            Vec3::new(sx * (0.10 - k as f32 * 0.006), 0.032, 0.168 + len),
            0.0105 - k as f32 * 0.001,
            0.0088 - k as f32 * 0.0008,
            skin,
            SKIN_MAT,
            0,
        ));
        let _ = zoff;
    }
    loop_subdivide(&m, if hi { 1 } else { 0 })
}

fn arm_points(sx: f32) -> ([Vec3; 3], [f32; 3]) {
    (
        [
            Vec3::new(sx * 0.185, 1.300, 0.0),
            Vec3::new(sx * 0.282, 1.115, 0.018),
            Vec3::new(sx * 0.322, 0.885, 0.040),
        ],
        [0.056, 0.047, 0.037],
    )
}

fn leg_points(sx: f32) -> ([Vec3; 3], [f32; 3]) {
    (
        [
            Vec3::new(sx * 0.092, 0.955, 0.0),
            Vec3::new(sx * 0.100, 0.54, 0.0),
            Vec3::new(sx * 0.100, 0.105, 0.0),
        ],
        [0.085, 0.062, 0.042],
    )
}

/// 碰撞用躯干轮廓：比视觉躯干略大 1–2cm，避免 XPBD 布料陷入皮肤造成穿插。
const TORSO_COLLIDER_PROFILE: &[(f32, f32, f32)] = &[
    (0.85, 0.180, 0.148),
    (0.95, 0.198, 0.160),
    (1.04, 0.172, 0.140),
    (1.14, 0.178, 0.144),
    (1.27, 0.214, 0.160),
    (1.36, 0.230, 0.158),
    (1.42, 0.232, 0.146),
    (1.46, 0.190, 0.128),
    (1.51, 0.100, 0.105),
];

fn torso_colliders() -> Vec<Collider> {
    vec![Collider::Torso { profile: TORSO_COLLIDER_PROFILE }]
}

fn hood_colliders() -> Vec<Collider> {
    vec![
        Collider::Torso { profile: TORSO_COLLIDER_PROFILE },
        Collider::Ellipsoid { center: Vec3::new(0.0, 1.675, 0.0), radii: Vec3::new(0.125, 0.145, 0.128) },
    ]
}

fn arm_colliders() -> Vec<Collider> {
    let mut cols = Vec::new();
    for sx in [-1.0f32, 1.0] {
        let (ap, _) = arm_points(sx);
        cols.push(Collider::Capsule { a: ap[0], b: ap[1], r: 0.064 });
        cols.push(Collider::Capsule { a: ap[1], b: ap[2], r: 0.050 });
    }
    cols
}

fn leg_colliders() -> Vec<Collider> {
    let mut cols = Vec::new();
    for sx in [-1.0f32, 1.0] {
        let (lp, _) = leg_points(sx);
        cols.push(Collider::Capsule { a: lp[0], b: lp[1], r: 0.080 });
        cols.push(Collider::Capsule { a: lp[1], b: lp[2], r: 0.060 });
    }
    cols
}

fn cloth_sim(
    nu: usize,
    nv: usize,
    wrap_u: bool,
    initial: Vec<Vec3>,
    colliders: &[Collider],
    substeps: usize,
    color: [f32; 4],
) -> TriMesh {
    let params = ClothParams {
        nu,
        nv,
        wrap_u,
        substeps,
        gravity: Vec3::new(0.0, -6.0, 0.0),
        margin: 0.009,
        ..Default::default()
    };
    let solved = cloth::simulate_cloth(&initial, &params, |_, j| j == 0, colliders);
    cloth::cloth_mesh(&solved, nu, nv, wrap_u, color, CLOTH_MAT)
}

fn shirt_mesh(hem_y: f32, ease: f32, color: [f32; 4], colliders: &[Collider]) -> TriMesh {
    let nu = 26usize;
    let nv = 18usize;
    let mut initial = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let theta = i as f32 / nu as f32 * std::f32::consts::TAU;
        for j in 0..nv {
            let t = j as f32 / (nv - 1) as f32;
            let (y, rx, rz) = if t < 0.085 {
                let mut k = t / 0.085;
                // 先快后慢地铺开肩线，保证肩峰处布料完全盖住三角肌/肩关节。
                k = 1.0 - (1.0 - k) * (1.0 - k);
                let y = 1.475 - (1.475 - 1.43) * (t / 0.085);
                let (rx1, rz1) = torso_radii(1.43);
                (y, 0.095 + (rx1 + ease - 0.095) * k, 0.086 + (rz1 + ease - 0.086) * k)
            } else {
                let k = (t - 0.085) / 0.915;
                let y = 1.43 - (1.43 - hem_y) * k;
                let (rx0, rz0) = torso_radii(y);
                (y, rx0 + ease, rz0 + ease)
            };
            let seed = 1.0
                + 0.012 * (theta * 3.0 + t * 8.0).sin()
                + 0.007 * (theta * 7.0 - t * 11.0).sin();
            initial.push(Vec3::new(rx * theta.cos() * seed, y, rz * theta.sin() * seed));
        }
    }
    cloth_sim(nu, nv, true, initial, colliders, 18, color)
}

fn sleeve_mesh(sx: f32, end_fraction: f32, color: [f32; 4], colliders: &[Collider]) -> TriMesh {
    let nu = 12usize;
    let nv = if end_fraction > 0.75 { 16 } else { 8 };
    let (ap, ar) = arm_points(sx);
    let mut samples: Vec<(Vec3, f32, Vec3, Vec3)> = Vec::with_capacity(nv);
    for j in 0..nv {
        let t = j as f32 / (nv - 1) as f32 * end_fraction;
        let (center, r, dir) = sample_path(&ap, &ar, t);
        let (u, v) = frame(dir);
        samples.push((center, r, u, v));
    }
    // 索引布局必须与 cloth.rs 一致：idx = i * nv + j（先 i 环向、后 j 纵向）。
    let mut initial = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let a = i as f32 / nu as f32 * std::f32::consts::TAU;
        for (j, (center, r, u, v)) in samples.iter().enumerate() {
            let grow = 0.010 + 0.010 * (j as f32 / (nv - 1).max(1) as f32) + 0.003 * (j as f32 * 0.9).sin();
            let seed = 1.0 + 0.025 * (a * 3.0 + j as f32 * 0.9).sin();
            let radial = *u * a.cos() + *v * a.sin();
            initial.push(*center + radial * ((*r + grow) * seed));
        }
    }
    cloth_sim(nu, nv, true, initial, colliders, 16, color)
}

fn hip_cloth_mesh(color: [f32; 4], colliders: &[Collider]) -> TriMesh {
    let nu = 22usize;
    let nv = 8usize;
    let mut initial = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let theta = i as f32 / nu as f32 * std::f32::consts::TAU;
        for j in 0..nv {
            let t = j as f32 / (nv - 1) as f32;
            let y = 1.015 - (1.015 - 0.86) * t;
            let (rx, rz) = torso_radii(y);
            let seed = 1.0 + 0.014 * (theta * 4.0 + t * 5.0).sin();
            initial.push(Vec3::new((rx + 0.019) * theta.cos() * seed, y, (rz + 0.019) * theta.sin() * seed));
        }
    }
    cloth_sim(nu, nv, true, initial, colliders, 14, color)
}

fn pant_leg_mesh(sx: f32, end_fraction: f32, color: [f32; 4], colliders: &[Collider]) -> TriMesh {
    let nu = 14usize;
    let nv = if end_fraction > 0.7 { 18 } else { 10 };
    let (lp, lr) = leg_points(sx);
    let mut samples: Vec<(Vec3, f32, Vec3, Vec3)> = Vec::with_capacity(nv);
    for j in 0..nv {
        let s = j as f32 / (nv - 1) as f32;
        let t = s * end_fraction;
        let (center, r, dir) = sample_path(&lp, &lr, t);
        let (u, v) = frame(dir);
        samples.push((center, r, u, v));
    }
    let mut initial = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let a = i as f32 / nu as f32 * std::f32::consts::TAU;
        for (j, (center, r, u, v)) in samples.iter().enumerate() {
            let s = j as f32 / (nv - 1) as f32;
            // 裤腿越往下略放宽，形成堆叠/垂坠空间；并加细小扰动打破对称。
            let grow = 0.016 + 0.012 * s * s + 0.003 * (s * 12.0).sin();
            let seed = 1.0 + 0.022 * (a * 3.0 - s * 9.0).sin() + 0.012 * (a * 5.0 + s * 15.0).sin();
            let radial = *u * a.cos() + *v * a.sin();
            initial.push(*center + radial * ((*r + grow) * seed));
        }
    }
    cloth_sim(nu, nv, true, initial, colliders, 18, color)
}

fn hood_mesh(color: [f32; 4], colliders: &[Collider]) -> TriMesh {
    let nu = 14usize;
    let nv = 10usize;
    let mut initial = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let s = i as f32 / (nu - 1) as f32;
        let theta = std::f32::consts::PI + 0.36 + s * (std::f32::consts::PI - 0.72);
        for j in 0..nv {
            let t = j as f32 / (nv - 1) as f32;
            let y = 1.545 - (1.545 - 1.36) * t;
            let rx = 0.135 + 0.025 * t;
            let rz = 0.130 + 0.030 * t;
            let seed = 1.0 + 0.018 * (s * 6.0 + t * 7.0).sin();
            initial.push(Vec3::new(rx * theta.cos() * seed, y, -0.005 + rz * theta.sin() * seed));
        }
    }
    cloth_sim(nu, nv, false, initial, colliders, 16, color)
}

fn shoe_mesh(sx: f32, outfit: i32) -> TriMesh {
    let mut m = TriMesh::default();
    let light = [0.78, 0.79, 0.82, 1.0];
    let dark = [0.045, 0.046, 0.055, 1.0];
    if outfit == 1 {
        // 靴子：鞋帮 + 鞋面 + 鞋底
        m.append(&capsule_mesh(
            Vec3::new(sx * 0.10, 0.20, 0.005),
            Vec3::new(sx * 0.10, 0.055, 0.015),
            0.058,
            0.063,
            dark,
            SHOE_MAT,
            1,
        ));
        m.append(&mat_ellipsoid(
            Vec3::new(sx * 0.10, 0.066, 0.065),
            Vec3::new(0.061, 0.052, 0.138),
            dark,
            SHOE_MAT,
            6,
            10,
        ));
        m.append(&mat_ellipsoid(
            Vec3::new(sx * 0.10, 0.022, 0.068),
            Vec3::new(0.064, 0.020, 0.143),
            [0.022, 0.022, 0.025, 1.0],
            SHOE_MAT,
            5,
            10,
        ));
    } else {
        // 运动鞋 / 休闲鞋：鞋面 + 白色鞋底
        m.append(&mat_ellipsoid(
            Vec3::new(sx * 0.10, 0.066, 0.065),
            Vec3::new(0.061, 0.052, 0.138),
            light,
            SHOE_MAT,
            6,
            10,
        ));
        m.append(&mat_ellipsoid(
            Vec3::new(sx * 0.10, 0.023, 0.068),
            Vec3::new(0.064, 0.020, 0.143),
            [0.62, 0.63, 0.66, 1.0],
            SHOE_MAT,
            5,
            10,
        ));
        if outfit == 0 {
            // 运动鞋侧面一点深色装饰，避免全白
            m.append(&mat_ellipsoid(
                Vec3::new(sx * 0.10, 0.058, 0.075),
                Vec3::new(0.062, 0.018, 0.070),
                [0.10, 0.12, 0.16, 1.0],
                SHOE_MAT,
                4,
                8,
            ));
        }
    }
    let mut smooth = TriMesh::default();
    smooth.append(&loop_subdivide(&m, 1));
    smooth
}

/// 写实向程序化人体：细分素体 + 面部小体 + XPBD 衣服/裤子/兜帽。
pub fn build_realistic_human(spec: &HumanSpec) -> TriMesh {
    build_realistic_human_lod(spec, 2)
}

/// `detail`: 2 = 高模（Loop 2 次 + 高密度基网格 + hair cards），1 = LOD（Loop 1 次 + 少量 hair cards）。
pub fn build_realistic_human_lod(spec: &HumanSpec, detail: u32) -> TriMesh {
    let detail = detail.clamp(1, 2);
    let hi = detail >= 2;
    let skin = argb_to_rgba(spec.skin);
    let cloth = argb_to_rgba(spec.cloth);
    let cloth_dark = scale_color(cloth, 0.72);
    let hair = [0.032, 0.022, 0.016, 1.0];

    let mut b = TriMesh::default();
    b.append(&torso_mesh(skin, detail));
    b.append(&capsule_mesh(
        Vec3::new(0.0, 1.455, 0.0),
        Vec3::new(0.0, 1.565, 0.006),
        0.060,
        0.054,
        skin,
        SKIN_MAT,
        if hi { 2 } else { 1 },
    ));

    let (head_shell, head_center) = head_mesh(skin, detail);
    b.append(&head_shell);
    add_face_details(&mut b, head_center, detail);
    b.append(&hair_cap_mesh(hair, detail));
    b.append(&hair_cards(hair, detail));

    for sx in [-1.0f32, 1.0] {
        let (ap, ar) = arm_points(sx);
        b.append(&limb_loft(&ap, &ar, if hi { 10 } else { 8 }, if hi { 6 } else { 4 }, skin, SKIN_MAT, detail));
        b.append(&hand_mesh(sx, skin, detail));
        let (lp, lr) = leg_points(sx);
        b.append(&limb_loft(&lp, &lr, if hi { 10 } else { 8 }, if hi { 7 } else { 5 }, skin, SKIN_MAT, detail));
        b.append(&foot_mesh(sx, skin, detail));
    }

    let torso_cols = torso_colliders();
    let arm_cols = arm_colliders();
    let leg_cols = leg_colliders();
    let hood_cols = hood_colliders();
    match spec.outfit {
        0 => {
            // 运动装：短袖 + 短裤 + 运动鞋
            b.append(&shirt_mesh(0.955, 0.036, cloth, &torso_cols));
            for sx in [-1.0f32, 1.0] {
                b.append(&sleeve_mesh(sx, 0.34, cloth, &arm_cols));
            }
            b.append(&hip_cloth_mesh(cloth_dark, &torso_cols));
            for sx in [-1.0f32, 1.0] {
                b.append(&pant_leg_mesh(sx, 0.24, cloth_dark, &leg_cols));
                b.append(&shoe_mesh(sx, 0));
            }
        }
        1 => {
            // 夹克长裤：长袖夹克 + 长裤 + 靴子
            b.append(&shirt_mesh(0.865, 0.042, cloth, &torso_cols));
            for sx in [-1.0f32, 1.0] {
                b.append(&sleeve_mesh(sx, 0.93, cloth, &arm_cols));
            }
            b.append(&hip_cloth_mesh(cloth_dark, &torso_cols));
            for sx in [-1.0f32, 1.0] {
                b.append(&pant_leg_mesh(sx, 0.97, cloth_dark, &leg_cols));
                // 夹克领口一圈
                b.append(&capsule_mesh(
                    Vec3::new(0.0, 1.47, 0.0),
                    Vec3::new(0.0, 1.545, 0.004),
                    0.086,
                    0.076,
                    cloth_dark,
                    CLOTH_MAT,
                    1,
                ));
                b.append(&shoe_mesh(sx, 1));
            }
        }
        2 => {
            // 卫衣休闲：连帽卫衣 + 长裤 + 浅色鞋
            b.append(&shirt_mesh(0.94, 0.041, cloth, &torso_cols));
            for sx in [-1.0f32, 1.0] {
                b.append(&sleeve_mesh(sx, 0.90, cloth, &arm_cols));
            }
            b.append(&hood_mesh(cloth_dark, &hood_cols));
            b.append(&hip_cloth_mesh(cloth_dark, &torso_cols));
            for sx in [-1.0f32, 1.0] {
                b.append(&pant_leg_mesh(sx, 0.96, cloth_dark, &leg_cols));
                b.append(&shoe_mesh(sx, 2));
            }
        }
        _ => {}
    }

    // 身高 / 体型变形（与旧版人体保持同一坐标约定）
    let hs = spec.height.clamp(0.7, 1.4);
    let bs = spec.build.clamp(0.65, 1.5);
    for v in &mut b.vertices {
        let p = Vec3::from_array(v.pos);
        v.pos = [p.x * bs, p.y * hs, p.z * bs];
    }
    b.recompute_normals();

    let mut out = b;
    out.append(&cylinder(
        Vec3::new(0.0, -0.04, 0.0),
        Vec3::new(0.0, 0.0, 0.0),
        0.62,
        0.60,
        [0.07, 0.085, 0.11, 1.0],
        48,
    ));
    out.append(&disc(0.001, 0.59, [0.095, 0.11, 0.145, 1.0], 48));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::build_human;

    fn spec(outfit: i32) -> HumanSpec {
        HumanSpec { outfit, skin: 0xffe0b8a0u32 as i32, cloth: 0xff3b82f6u32 as i32, height: 1.0, build: 1.0 }
    }

    #[test]
    fn realistic_human_is_smooth_and_has_cloth_shell() {
        let base = build_realistic_human(&spec(3));
        let dressed = build_realistic_human(&spec(2));
        let classic = build_human(&spec(3));
        assert!(base.indices.len() > 6000, "写实素体应有足够细分面数");
        assert!(dressed.indices.len() > base.indices.len(), "着装应增加 XPBD 服装网格");
        assert!(classic.indices.len() > 3000, "经典低模路径应保留");
        assert!(base.vertices.iter().all(|v| v.pos.iter().all(|x| x.is_finite())));
        assert!(base.vertices.iter().all(|v| v.normal.iter().all(|x| x.is_finite())));
        // 皮肤材质标记
        assert!(base.vertices.iter().any(|v| v.material[2] > 0.5));
        // 服装材质标记
        assert!(dressed.vertices.iter().any(|v| v.material[2] < 0.05));
        // 高模 / LOD 面数分层，且眼睛(2)与头发(3)材质类别存在
        let lod = build_realistic_human_lod(&spec(3), 1);
        assert!(base.indices.len() > lod.indices.len(), "高模面数应高于 LOD");
        assert!(base.vertices.iter().any(|v| (v.material[2] - 2.0).abs() < 0.1), "应有眼睛材质");
        assert!(base.vertices.iter().any(|v| (v.material[2] - 3.0).abs() < 0.1), "应有头发材质");
    }

    #[test]
    fn realistic_human_respects_height_and_build() {
        let a = build_realistic_human(&spec(3));
        let mut tall = spec(3);
        tall.height = 1.25;
        tall.build = 1.25;
        let b = build_realistic_human(&tall);
        let (_, max_a) = a.bounds().unwrap();
        let (_, max_b) = b.bounds().unwrap();
        assert!(max_b.y > max_a.y * 1.15);
        let width = |m: &TriMesh| {
            m.vertices
                .iter()
                .filter(|v| v.pos[1] > 0.2)
                .map(|v| v.pos[0].abs())
                .fold(0.0f32, f32::max)
        };
        assert!(width(&b) > width(&a) * 1.1);
    }
}