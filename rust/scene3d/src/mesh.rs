// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 场景网格：基础几何体、程序化 3D 人体（含换装）；GLB/glTF 导入见 `gltf_min`。

use crate::math::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
    /// x=roughness, y=metallic, z=皮肤/次表面权重, w=曲率（pre-integrated skin 用）。
    pub material: [f32; 4],
}

impl Vertex {
    pub(crate) fn new(pos: Vec3, normal: Vec3, color: [f32; 4]) -> Self {
        Self::with_material(pos, normal, color, [0.58, 0.0, 0.0, 0.35])
    }

    pub(crate) fn with_material(
        pos: Vec3,
        normal: Vec3,
        color: [f32; 4],
        material: [f32; 4],
    ) -> Self {
        Self {
            pos: pos.to_array(),
            normal: normal.normalize_or_zero().to_array(),
            color,
            material,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TriMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

pub fn argb_to_rgba(argb: i32) -> [f32; 4] {
    let u = argb as u32;
    let r = ((u >> 16) & 0xff) as f32 / 255.0;
    let g = ((u >> 8) & 0xff) as f32 / 255.0;
    let b = (u & 0xff) as f32 / 255.0;
    [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b), 1.0]
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn scale_color(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

impl TriMesh {
    pub fn append(&mut self, other: &TriMesh) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| *i + base));
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let first = self.vertices.first()?;
        let mut min = Vec3::from_array(first.pos);
        let mut max = min;
        for v in &self.vertices {
            let p = Vec3::from_array(v.pos);
            min = min.min(p);
            max = max.max(p);
        }
        Some((min, max))
    }

    /// 把外部模型落到地面、水平居中，并缩放到给定高度。
    pub fn normalize_height(&mut self, target_height: f32) {
        let Some((min, max)) = self.bounds() else { return };
        let cx = (min.x + max.x) * 0.5;
        let cz = (min.z + max.z) * 0.5;
        let h = (max.y - min.y).max(1e-4);
        let s = target_height / h;
        for v in &mut self.vertices {
            let p = Vec3::from_array(v.pos);
            v.pos = [((p.x - cx) * s) as f32, ((p.y - min.y) * s) as f32, ((p.z - cz) * s) as f32];
        }
    }

    /// 按索引三角形面积加权重算法线（细分/布料网格使用）。
    pub fn recompute_normals(&mut self) {
        for v in &mut self.vertices {
            v.normal = [0.0, 0.0, 0.0];
        }
        for tri in self.indices.chunks_exact(3) {
            let ia = tri[0] as usize;
            let ib = tri[1] as usize;
            let ic = tri[2] as usize;
            if ia >= self.vertices.len() || ib >= self.vertices.len() || ic >= self.vertices.len() {
                continue;
            }
            let a = Vec3::from_array(self.vertices[ia].pos);
            let b = Vec3::from_array(self.vertices[ib].pos);
            let c = Vec3::from_array(self.vertices[ic].pos);
            let n = (b - a).cross(c - a);
            for i in [ia, ib, ic] {
                let old = Vec3::from_array(self.vertices[i].normal);
                self.vertices[i].normal = (old + n).to_array();
            }
        }
        for v in &mut self.vertices {
            let n = Vec3::from_array(v.normal).normalize_or_zero();
            v.normal = if n.length_squared() > 1e-12 { n.to_array() } else { [0.0, 1.0, 0.0] };
        }
    }
}

// ───────────────────────────── 基础几何体 ─────────────────────────────

pub fn ellipsoid(center: Vec3, radii: Vec3, color: [f32; 4], lat: usize, lon: usize) -> TriMesh {
    let lat = lat.max(4);
    let lon = lon.max(6);
    let mut m = TriMesh::default();
    for i in 0..=lat {
        let ty = (i as f32 / lat as f32) * std::f32::consts::PI;
        let sy = ty.cos();
        let sr = ty.sin();
        for j in 0..=lon {
            let px = (j as f32 / lon as f32) * std::f32::consts::TAU;
            let x = sr * px.cos();
            let z = sr * px.sin();
            let pos = center + Vec3::new(radii.x * x, radii.y * sy, radii.z * z);
            let n = Vec3::new(x / radii.x.max(1e-4), sy / radii.y.max(1e-4), z / radii.z.max(1e-4));
            m.vertices.push(Vertex::new(pos, n, color));
        }
    }
    let stride = (lon + 1) as u32;
    for i in 0..lat as u32 {
        for j in 0..lon as u32 {
            let a = i * stride + j;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            m.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    m
}

pub fn box_mesh(center: Vec3, half: Vec3, color: [f32; 4]) -> TriMesh {
    let mut m = TriMesh::default();
    let faces: [(Vec3, Vec3, Vec3); 6] = [
        (Vec3::X, Vec3::Y, Vec3::Z),
        (-Vec3::X, Vec3::Y, Vec3::Z),
        (Vec3::Y, Vec3::X, Vec3::Z),
        (-Vec3::Y, Vec3::X, Vec3::Z),
        (Vec3::Z, Vec3::X, Vec3::Y),
        (-Vec3::Z, Vec3::X, Vec3::Y),
    ];
    for (n, u, v) in faces {
        let c = center + n * half;
        let p0 = c - u * half - v * half;
        let p1 = c + u * half - v * half;
        let p2 = c + u * half + v * half;
        let p3 = c - u * half + v * half;
        let base = m.vertices.len() as u32;
        for p in [p0, p1, p2, p3] {
            m.vertices.push(Vertex::new(p, n, color));
        }
        m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    m
}

fn basis_for(axis: Vec3) -> (Vec3, Vec3) {
    let a = axis.normalize_or_zero();
    let helper = if a.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let u = a.cross(helper).normalize_or_zero();
    let v = a.cross(u).normalize_or_zero();
    (u, v)
}

/// 两端半径可不同的圆柱（不含端盖；人体关节由 ellipsoid 补圆）。
pub fn cylinder(a: Vec3, b: Vec3, ra: f32, rb: f32, color: [f32; 4], seg: usize) -> TriMesh {
    let seg = seg.max(6);
    let axis = b - a;
    let (u, v) = basis_for(axis);
    let mut m = TriMesh::default();
    for j in 0..=seg {
        let ang = (j as f32 / seg as f32) * std::f32::consts::TAU;
        let radial = u * ang.cos() + v * ang.sin();
        m.vertices.push(Vertex::new(a + radial * ra, radial, color));
        m.vertices.push(Vertex::new(b + radial * rb, radial, color));
    }
    for j in 0..seg as u32 {
        let i = j * 2;
        m.indices.extend_from_slice(&[i, i + 2, i + 1, i + 1, i + 2, i + 3]);
    }
    m
}

pub fn limb(a: Vec3, b: Vec3, ra: f32, rb: f32, color: [f32; 4]) -> TriMesh {
    let mut m = cylinder(a, b, ra, rb, color, 18);
    m.append(&ellipsoid(a, Vec3::splat(ra), color, 10, 16));
    m.append(&ellipsoid(b, Vec3::splat(rb), color, 10, 16));
    m
}

pub fn disc(y: f32, radius: f32, color: [f32; 4], seg: usize) -> TriMesh {
    let seg = seg.max(12);
    let mut m = TriMesh::default();
    m.vertices.push(Vertex::new(Vec3::new(0.0, y, 0.0), Vec3::Y, color));
    for i in 0..=seg {
        let a = (i as f32 / seg as f32) * std::f32::consts::TAU;
        m.vertices.push(Vertex::new(Vec3::new(radius * a.cos(), y, radius * a.sin()), Vec3::Y, color));
    }
    for i in 1..=seg as u32 {
        m.indices.extend_from_slice(&[0, i + 1, i]);
    }
    m
}

// ───────────────────────────── 程序化人体与换装 ─────────────────────────────

#[derive(Clone, Debug)]
pub struct HumanSpec {
    pub outfit: i32,
    pub skin: i32,
    pub cloth: i32,
    pub height: f32,
    pub build: f32,
}

fn add_hand_eye(m: &mut TriMesh, center: Vec3, skin: [f32; 4], outfit: i32) {
    let _ = outfit;
    // 眼睛与鼻尖：给正面一个明确朝向
    let eye_color = [0.015, 0.015, 0.02, 1.0];
    let eye_l = center + Vec3::new(-0.045, 0.015, 0.111);
    let eye_r = center + Vec3::new(0.045, 0.015, 0.111);
    m.append(&ellipsoid(eye_l, Vec3::new(0.017, 0.02, 0.012), eye_color, 8, 12));
    m.append(&ellipsoid(eye_r, Vec3::new(0.017, 0.02, 0.012), eye_color, 8, 12));
    m.append(&ellipsoid(center + Vec3::new(0.0, -0.018, 0.118), Vec3::new(0.018, 0.026, 0.022), skin, 8, 12));
}

pub fn build_human(spec: &HumanSpec) -> TriMesh {
    let skin = argb_to_rgba(spec.skin);
    let cloth = argb_to_rgba(spec.cloth);
    let cloth_dark = scale_color(cloth, 0.72);
    let shoe_light = [0.82, 0.82, 0.85, 1.0];
    let shoe_dark = [0.06, 0.06, 0.07, 1.0];
    let hair = [0.032, 0.022, 0.016, 1.0];

    let mut b = TriMesh::default();

    // 躯干与头部（基础素体）
    b.append(&ellipsoid(Vec3::new(0.0, 1.01, 0.0), Vec3::new(0.165, 0.115, 0.11), skin, 12, 20));
    b.append(&ellipsoid(Vec3::new(0.0, 1.27, 0.0), Vec3::new(0.20, 0.25, 0.122), skin, 16, 24));
    b.append(&limb(Vec3::new(0.0, 1.46, 0.0), Vec3::new(0.0, 1.55, 0.0), 0.058, 0.055, skin));
    let head = Vec3::new(0.0, 1.675, 0.0);
    b.append(&ellipsoid(head, Vec3::new(0.112, 0.135, 0.118), skin, 16, 22));
    // 头发（偏后上方的帽状体）
    b.append(&ellipsoid(Vec3::new(0.0, 1.725, -0.018), Vec3::new(0.118, 0.098, 0.122), hair, 12, 20));
    add_hand_eye(&mut b, head, skin, spec.outfit);

    // 肩、臂、手
    for sx in [-1.0f32, 1.0] {
        let shoulder = Vec3::new(sx * 0.215, 1.41, 0.0);
        let elbow = Vec3::new(sx * 0.30, 1.15, 0.02);
        let wrist = Vec3::new(sx * 0.335, 0.90, 0.045);
        let hand = Vec3::new(sx * 0.345, 0.825, 0.055);
        b.append(&ellipsoid(shoulder, Vec3::splat(0.078), skin, 10, 16));
        b.append(&limb(shoulder, elbow, 0.060, 0.050, skin));
        b.append(&limb(elbow, wrist, 0.048, 0.039, skin));
        b.append(&ellipsoid(hand, Vec3::new(0.045, 0.075, 0.036), skin, 10, 16));
    }

    // 髋、腿、脚
    for sx in [-1.0f32, 1.0] {
        let hip = Vec3::new(sx * 0.095, 0.95, 0.0);
        let knee = Vec3::new(sx * 0.102, 0.54, 0.0);
        let ankle = Vec3::new(sx * 0.10, 0.10, 0.0);
        let foot = Vec3::new(sx * 0.10, 0.048, 0.065);
        b.append(&limb(hip, knee, 0.087, 0.066, skin));
        b.append(&limb(knee, ankle, 0.060, 0.044, skin));
        b.append(&ellipsoid(foot, Vec3::new(0.056, 0.046, 0.13), skin, 10, 16));
    }

    // 换装：每套装束由略大于素体的独立网格叠在对应部位上
    match spec.outfit {
        0 => {
            // 运动装：短袖 + 短裤 + 运动鞋
            b.append(&ellipsoid(Vec3::new(0.0, 1.28, 0.0), Vec3::new(0.216, 0.266, 0.136), cloth, 14, 22));
            // 短袖袖口
            for sx in [-1.0f32, 1.0] {
                let sh = Vec3::new(sx * 0.21, 1.41, 0.0);
                let mid = Vec3::new(sx * 0.26, 1.29, 0.01);
                b.append(&limb(sh, mid, 0.076, 0.070, cloth));
            }
            // 短裤
            b.append(&ellipsoid(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.182, 0.168, 0.125), cloth_dark, 12, 20));
            for sx in [-1.0f32, 1.0] {
                b.append(&limb(
                    Vec3::new(sx * 0.095, 0.94, 0.0),
                    Vec3::new(sx * 0.10, 0.79, 0.0),
                    0.098, 0.092, cloth_dark,
                ));
            }
            for sx in [-1.0f32, 1.0] {
                b.append(&ellipsoid(
                    Vec3::new(sx * 0.10, 0.052, 0.065),
                    Vec3::new(0.062, 0.052, 0.137), shoe_light, 10, 16,
                ));
            }
        }
        1 => {
            // 夹克长裤：长袖夹克 + 长裤 + 靴子
            b.append(&ellipsoid(Vec3::new(0.0, 1.285, 0.0), Vec3::new(0.224, 0.272, 0.142), cloth, 14, 24));
            // 衣领
            b.append(&limb(Vec3::new(0.0, 1.47, 0.0), Vec3::new(0.0, 1.535, 0.0), 0.085, 0.076, cloth_dark));
            for sx in [-1.0f32, 1.0] {
                let sh = Vec3::new(sx * 0.215, 1.41, 0.0);
                let elbow = Vec3::new(sx * 0.30, 1.15, 0.02);
                let wrist = Vec3::new(sx * 0.335, 0.90, 0.045);
                b.append(&limb(sh, elbow, 0.074, 0.064, cloth));
                b.append(&limb(elbow, wrist, 0.062, 0.052, cloth));
                // 裤腿
                let hip = Vec3::new(sx * 0.095, 0.95, 0.0);
                let knee = Vec3::new(sx * 0.102, 0.54, 0.0);
                let ankle = Vec3::new(sx * 0.10, 0.10, 0.0);
                b.append(&limb(hip, knee, 0.100, 0.078, cloth_dark));
                b.append(&limb(knee, ankle, 0.074, 0.058, cloth_dark));
                // 靴子
                b.append(&limb(ankle, Vec3::new(sx * 0.10, 0.10, 0.01), 0.062, 0.060, shoe_dark));
                b.append(&ellipsoid(
                    Vec3::new(sx * 0.10, 0.058, 0.065),
                    Vec3::new(0.064, 0.058, 0.142), shoe_dark, 10, 16,
                ));
            }
        }
        2 => {
            // 卫衣休闲：连帽卫衣 + 长裤 + 浅色鞋
            b.append(&ellipsoid(Vec3::new(0.0, 1.29, 0.0), Vec3::new(0.228, 0.275, 0.146), cloth, 14, 24));
            // 帽子堆在后颈
            b.append(&ellipsoid(Vec3::new(0.0, 1.50, -0.085), Vec3::new(0.15, 0.105, 0.08), cloth_dark, 12, 18));
            for sx in [-1.0f32, 1.0] {
                let sh = Vec3::new(sx * 0.215, 1.41, 0.0);
                let elbow = Vec3::new(sx * 0.30, 1.15, 0.02);
                let wrist = Vec3::new(sx * 0.335, 0.90, 0.045);
                b.append(&limb(sh, elbow, 0.077, 0.068, cloth));
                b.append(&limb(elbow, wrist, 0.066, 0.056, cloth));
                let hip = Vec3::new(sx * 0.095, 0.95, 0.0);
                let knee = Vec3::new(sx * 0.102, 0.54, 0.0);
                let ankle = Vec3::new(sx * 0.10, 0.10, 0.0);
                b.append(&limb(hip, knee, 0.100, 0.078, cloth_dark));
                b.append(&limb(knee, ankle, 0.074, 0.058, cloth_dark));
                b.append(&ellipsoid(
                    Vec3::new(sx * 0.10, 0.052, 0.065),
                    Vec3::new(0.062, 0.052, 0.137), shoe_light, 10, 16,
                ));
            }
        }
        _ => {
            // 素体：无服装，便于调体型或看基础人体
        }
    }

    // 身高 / 体型变形
    let hs = spec.height.clamp(0.7, 1.4);
    let bs = spec.build.clamp(0.65, 1.5);
    for v in &mut b.vertices {
        let p = Vec3::from_array(v.pos);
        v.pos = [p.x * bs, p.y * hs, p.z * bs];
        let n = Vec3::from_array(v.normal);
        v.normal = Vec3::new(n.x / bs, n.y / hs, n.z / bs).normalize_or_zero().to_array();
    }

    let mut out = b;
    // 底座与地面圆盘不随身高/体型变形
    out.append(&cylinder(Vec3::new(0.0, -0.04, 0.0), Vec3::new(0.0, 0.0, 0.0), 0.62, 0.60, [0.07, 0.085, 0.11, 1.0], 48));
    out.append(&disc(0.001, 0.59, [0.095, 0.11, 0.145, 1.0], 48));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_mesh_has_geometry_and_clothes_change_vertex_count() {
        let base = build_human(&HumanSpec { outfit: 3, skin: 0xffe0b8a0u32 as i32, cloth: 0xff3b82f6u32 as i32, height: 1.0, build: 1.0 });
        assert!(base.vertices.len() > 1000);
        assert!(base.indices.len() > 3000);
        assert!(base.indices.iter().all(|i| (*i as usize) < base.vertices.len()));
        let hoodie = build_human(&HumanSpec { outfit: 2, skin: 0xffe0b8a0u32 as i32, cloth: 0xffef4444u32 as i32, height: 1.0, build: 1.0 });
        assert!(hoodie.vertices.len() > base.vertices.len(), "换装后应增加独立服装网格");
    }

    #[test]
    fn human_mesh_height_and_build_transform_vertices() {
        let normal = build_human(&HumanSpec { outfit: 3, skin: 0xffe0b8a0u32 as i32, cloth: 0xff000000u32 as i32, height: 1.0, build: 1.0 });
        let tall = build_human(&HumanSpec { outfit: 3, skin: 0xffe0b8a0u32 as i32, cloth: 0xff000000u32 as i32, height: 1.25, build: 1.25 });
        let (min_n, max_n) = normal.bounds().unwrap();
        let (_, max_t) = tall.bounds().unwrap();
        assert!((min_n.y + 0.04).abs() < 0.05, "底座应贴近地面");
        assert!(max_t.y > max_n.y * 1.15);
        // 底座半径固定 0.62 比人体宽，因此按人体高度范围内的顶点比较体型缩放
        let body_width = |m: &TriMesh| {
            m.vertices
                .iter()
                .filter(|v| v.pos[1] > 0.2)
                .map(|v| v.pos[0].abs())
                .fold(0.0f32, f32::max)
        };
        assert!(body_width(&tall) > body_width(&normal) * 1.15);
    }

    #[test]
    fn color_parse_handles_argb() {
        let c = argb_to_rgba(0xffff0000u32 as i32);
        assert!(c[0] > 0.9 && c[1] < 0.01 && c[2] < 0.01);
    }
}