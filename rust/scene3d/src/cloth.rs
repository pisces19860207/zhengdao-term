// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 第一方 XPBD 布料：质点-距离约束（结构/剪切/弯曲）＋ 重力 ＋ 解析体碰撞。
//! 服装在生成时求解到近似静止形态，输出带褶皱与垂坠的三角网格；不依赖物理引擎。

use crate::math::Vec3;
use crate::mesh::{TriMesh, Vertex};

#[derive(Clone, Copy, Debug)]
pub enum Collider {
    Ellipsoid { center: Vec3, radii: Vec3 },
    Capsule { a: Vec3, b: Vec3, r: f32 },
    /// 躯干轮廓碰撞体：profile 为 `(y, rx, rz)` 控制点，布料径向保持在控制点椭圆之外。
    Torso { profile: &'static [(f32, f32, f32)] },
}

impl Collider {
    fn resolve(&self, p: Vec3, margin: f32) -> Vec3 {
        match *self {
            Collider::Torso { profile } => {
                if profile.is_empty() {
                    return p;
                }
                // 轮廓碰撞只作用于躯干高度范围；裤腿/垂下的布料在范围外自由悬垂。
                if p.y < profile[0].0 || p.y > profile[profile.len() - 1].0 {
                    return p;
                }
                let y_clamped = p.y;
                let mut rx = profile[0].1;
                let mut rz = profile[0].2;
                for w in profile.windows(2) {
                    if y_clamped >= w[0].0 && y_clamped <= w[1].0 {
                        let t = ((y_clamped - w[0].0) / (w[1].0 - w[0].0).max(1e-5)).clamp(0.0, 1.0);
                        rx = w[0].1 + (w[1].1 - w[0].1) * t;
                        rz = w[0].2 + (w[1].2 - w[0].2) * t;
                        break;
                    }
                }
                let rx = rx.max(1e-4);
                let rz = rz.max(1e-4);
                let qx = p.x / rx;
                let qz = p.z / rz;
                let len = (qx * qx + qz * qz).sqrt();
                let min_len = 1.0 + margin / ((rx + rz) * 0.5).max(1e-4);
                if len < 1e-5 {
                    return Vec3::new(rx + margin, p.y, 0.0);
                }
                if len < min_len {
                    let s = min_len / len;
                    Vec3::new(p.x * s, p.y, p.z * s)
                } else {
                    p
                }
            }
            Collider::Ellipsoid { center, radii } => {
                let rel = p - center;
                let r = Vec3::new(radii.x.max(1e-4), radii.y.max(1e-4), radii.z.max(1e-4));
                let q = Vec3::new(rel.x / r.x, rel.y / r.y, rel.z / r.z);
                let len = q.length_squared().sqrt();
                let min_len = 1.0 + margin / ((r.x + r.y + r.z) / 3.0);
                if len < 1e-5 {
                    return center + Vec3::new(0.0, r.y + margin, 0.0);
                }
                if len < min_len {
                    let s = min_len / len;
                    center + Vec3::new(q.x * r.x * s, q.y * r.y * s, q.z * r.z * s)
                } else {
                    p
                }
            }
            Collider::Capsule { a, b, r } => {
                let ab = b - a;
                let denom = ab.length_squared().max(1e-8);
                let t = ((p - a).dot(ab) / denom).clamp(0.0, 1.0);
                let closest = a + ab * t;
                let d = p - closest;
                let len = d.length_squared().sqrt();
                let min_len = r + margin;
                if len < 1e-5 {
                    return closest + Vec3::new(min_len, 0.0, 0.0);
                }
                if len < min_len {
                    closest + d * (min_len / len)
                } else {
                    p
                }
            }
        }
    }
}

struct Constraint {
    a: usize,
    b: usize,
    rest: f32,
    compliance: f32,
}

pub struct ClothParams {
    pub nu: usize,
    pub nv: usize,
    pub wrap_u: bool,
    pub substeps: usize,
    pub dt: f32,
    pub gravity: Vec3,
    pub damping: f32,
    pub margin: f32,
    pub structural_compliance: f32,
    pub shear_compliance: f32,
    pub bending_compliance: f32,
}

impl Default for ClothParams {
    fn default() -> Self {
        Self {
            nu: 24,
            nv: 16,
            wrap_u: true,
            substeps: 18,
            dt: 1.0 / 60.0,
            gravity: Vec3::new(0.0, -6.5, 0.0),
            damping: 0.985,
            margin: 0.012,
            structural_compliance: 0.000015,
            shear_compliance: 0.0004,
            bending_compliance: 0.002,
        }
    }
}

fn idx(i: usize, j: usize, nu: usize, nv: usize) -> Option<usize> {
    if i < nu && j < nv {
        Some(i * nv + j)
    } else {
        None
    }
}

/// 在给定初始网格位置上求解 XPBD，返回收敛后的顶点位置。
/// `pinned(i,j)` 为 true 的粒子固定不动（例如领口/袖口/裤腰）。
pub fn simulate_cloth<P>(
    initial: &[Vec3],
    params: &ClothParams,
    pinned: P,
    colliders: &[Collider],
) -> Vec<Vec3>
where
    P: Fn(usize, usize) -> bool,
{
    let nu = params.nu;
    let nv = params.nv;
    let n = nu * nv;
    if initial.len() != n {
        return initial.to_vec();
    }
    let mut pos = initial.to_vec();
    let mut prev = initial.to_vec();
    let mut inv_mass = vec![1.0f32; n];
    for i in 0..nu {
        for j in 0..nv {
            if pinned(i, j) {
                inv_mass[i * nv + j] = 0.0;
            }
        }
    }

    let mut constraints: Vec<Constraint> = Vec::new();
    let add = |constraints: &mut Vec<Constraint>, a: usize, b: usize, compliance: f32| {
        let rest = (initial[b] - initial[a]).length_squared().sqrt();
        if rest > 1e-5 {
            constraints.push(Constraint { a, b, rest, compliance });
        }
    };
    for i in 0..nu {
        for j in 0..nv {
            let cur = match idx(i, j, nu, nv) {
                Some(v) => v,
                None => continue,
            };
            // 结构约束：环向 + 纵向。
            if params.wrap_u || i + 1 < nu {
                if let Some(next) = idx((i + 1) % nu, j, nu, nv) {
                    add(&mut constraints, cur, next, params.structural_compliance);
                }
            }
            if j + 1 < nv {
                if let Some(down) = idx(i, j + 1, nu, nv) {
                    add(&mut constraints, cur, down, params.structural_compliance);
                }
            }
            // 剪切约束：对角，抑制网格菱形化。
            if (params.wrap_u || i + 1 < nu) && j + 1 < nv {
                if let Some(diag) = idx((i + 1) % nu, j + 1, nu, nv) {
                    add(&mut constraints, cur, diag, params.shear_compliance);
                }
            }
            // 弯曲约束：隔一个顶点，产生柔顺垂坠。
            if params.wrap_u || i + 2 < nu {
                if let Some(next2) = idx((i + 2) % nu, j, nu, nv) {
                    add(&mut constraints, cur, next2, params.bending_compliance);
                }
            }
            if j + 2 < nv {
                if let Some(down2) = idx(i, j + 2, nu, nv) {
                    add(&mut constraints, cur, down2, params.bending_compliance);
                }
            }
        }
    }

    let substeps = params.substeps.max(1);
    let dt = params.dt.max(1e-4);
    let dt2 = dt * dt;
    for _ in 0..substeps {
        // 预测位置：阻尼速度 + 重力。
        for i in 0..n {
            if inv_mass[i] == 0.0 {
                prev[i] = pos[i];
                continue;
            }
            let vel = (pos[i] - prev[i]) * params.damping;
            prev[i] = pos[i];
            pos[i] = pos[i] + vel + params.gravity * dt2;
        }

        let mut lambdas = vec![0.0f32; constraints.len()];
        for _ in 0..5 {
            for (ci, c) in constraints.iter().enumerate() {
                let wa = inv_mass[c.a];
                let wb = inv_mass[c.b];
                let wsum = wa + wb;
                if wsum <= 0.0 {
                    continue;
                }
                let delta = pos[c.b] - pos[c.a];
                let len = delta.length_squared().sqrt();
                if len < 1e-7 {
                    continue;
                }
                let cval = len - c.rest;
                let alpha = c.compliance / dt2;
                let dlambda = (-cval - alpha * lambdas[ci]) / (wsum + alpha);
                lambdas[ci] += dlambda;
                let dir = delta * (1.0 / len);
                pos[c.a] = pos[c.a] - dir * (dlambda * wa);
                pos[c.b] = pos[c.b] + dir * (dlambda * wb);
            }
            for i in 0..n {
                if inv_mass[i] == 0.0 {
                    continue;
                }
                let mut p = pos[i];
                for col in colliders {
                    p = col.resolve(p, params.margin);
                }
                if p.y < 0.015 {
                    p.y = 0.015;
                }
                pos[i] = p;
            }
        }
    }
    pos
}

/// 把布料质点网格转成三角网格（法线重算；单层布 + 双面着色）。
pub fn cloth_mesh(
    points: &[Vec3],
    nu: usize,
    nv: usize,
    wrap_u: bool,
    color: [f32; 4],
    material: [f32; 4],
) -> TriMesh {
    let mut mesh = TriMesh::default();
    for p in points {
        mesh.vertices.push(Vertex::with_material(*p, Vec3::Y, color, material));
    }
    let i_count = if wrap_u { nu } else { nu.saturating_sub(1) };
    for i in 0..i_count {
        let i2 = (i + 1) % nu;
        for j in 0..nv.saturating_sub(1) {
            let a = (i * nv + j) as u32;
            let b = (i2 * nv + j) as u32;
            let c = (i * nv + j + 1) as u32;
            let d = (i2 * nv + j + 1) as u32;
            mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    mesh.recompute_normals();
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xpbd_stretches_cloth_without_blowing_up() {
        let params = ClothParams {
            nu: 8,
            nv: 10,
            wrap_u: false,
            substeps: 8,
            ..Default::default()
        };
        let mut pts = Vec::new();
        for i in 0..params.nu {
            for j in 0..params.nv {
                pts.push(Vec3::new(i as f32 * 0.03, 0.5, j as f32 * 0.03));
            }
        }
        let out = simulate_cloth(&pts, &params, |_, j| j == 0, &[]);
        assert_eq!(out.len(), pts.len());
        for (i, p) in out.iter().enumerate() {
            assert!(p.x.is_finite() && p.y.is_finite() && p.z.is_finite());
            let j = i % params.nv;
            if j == 0 {
                assert!((p.y - 0.5).abs() < 1e-5, "钉住的顶边应保持在原位");
            }
            assert!(p.y > -1.0 && p.y <= 0.501);
        }
        // 重力应让自由端下垂。
        let bottom: Vec<f32> = out.iter().filter(|p| p.y < 0.49).map(|p| p.y).collect();
        assert!(!bottom.is_empty() || out.iter().any(|p| p.y < 0.499));
    }

    #[test]
    fn xpbd_colliders_keep_cloth_outside_body() {
        let params = ClothParams {
            nu: 12,
            nv: 8,
            wrap_u: true,
            substeps: 10,
            ..Default::default()
        };
        let center = Vec3::new(0.0, 1.2, 0.0);
        let radii = Vec3::new(0.22, 0.35, 0.14);
        let mut pts = Vec::new();
        for i in 0..params.nu {
            let a = i as f32 / params.nu as f32 * std::f32::consts::TAU;
            for j in 0..params.nv {
                let y = 1.35 - j as f32 * 0.04;
                pts.push(center + Vec3::new((radii.x + 0.03) * a.cos(), y - 1.2, (radii.z + 0.03) * a.sin()));
            }
        }
        let cols = [Collider::Ellipsoid { center, radii }];
        let out = simulate_cloth(&pts, &params, |_, j| j == 0, &cols);
        for (i, p) in out.iter().enumerate() {
            if i % params.nv == 0 {
                continue;
            }
            let q = Vec3::new((p.x - center.x) / radii.x, (p.y - center.y) / radii.y, (p.z - center.z) / radii.z);
            assert!(q.length_squared().sqrt() > 0.98, "布料不应陷入躯干碰撞体");
        }
    }
}