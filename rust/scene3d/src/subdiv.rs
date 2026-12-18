// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 第一方 Loop 细分曲面：先焊接接缝顶点，再做 Loop 顶点/边点更新与三角形 1→4 细分。
//! 用于把程序化人体的低模粗坯变成连续圆滑的曲面，不引入任何外部细分库。

use crate::mesh::{TriMesh, Vertex};
use crate::math::Vec3;
use std::collections::{HashMap, HashSet};

type VKey = (i64, i64, i64, u32, u32);

fn quant_pos(p: [f32; 3]) -> (i64, i64, i64) {
    (
        (p[0] * 10000.0).round() as i64,
        (p[1] * 10000.0).round() as i64,
        (p[2] * 10000.0).round() as i64,
    )
}

fn quant_color(c: [f32; 4], m: [f32; 4]) -> (u32, u32) {
    let mut col = 0u32;
    for i in 0..4 {
        let b = (c[i].clamp(0.0, 1.0) * 255.0).round() as u32;
        col = (col << 8) | (b & 0xff);
    }
    let mut mat = 0u32;
    for i in 0..4 {
        let b = (m[i].clamp(-4.0, 4.0) * 64.0 + 512.0).round() as u32;
        mat = (mat << 10) ^ (b & 0x3ff);
    }
    (col, mat)
}

/// 合并位置/颜色/材质相同的重复顶点（椭球接缝、法线极点等），并移除退化三角形。
pub fn weld_mesh(mesh: &TriMesh) -> TriMesh {
    let mut out = TriMesh::default();
    let mut map: HashMap<VKey, u32> = HashMap::new();
    let mut remap = vec![0u32; mesh.vertices.len()];
    for (i, v) in mesh.vertices.iter().enumerate() {
        let (qx, qy, qz) = quant_pos(v.pos);
        let (c, m) = quant_color(v.color, v.material);
        let key = (qx, qy, qz, c, m);
        let id = *map.entry(key).or_insert_with(|| {
            let id = out.vertices.len() as u32;
            out.vertices.push(*v);
            id
        });
        remap[i] = id;
    }
    for tri in mesh.indices.chunks_exact(3) {
        let a = remap[tri[0] as usize];
        let b = remap[tri[1] as usize];
        let c = remap[tri[2] as usize];
        if a != b && b != c && a != c {
            out.indices.extend_from_slice(&[a, b, c]);
        }
    }
    out
}

struct EdgeInfo {
    a: u32,
    b: u32,
    tris: Vec<usize>,
    opp: Vec<u32>,
}

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

/// 对三角网格执行 `iterations` 次 Loop 细分。
/// 支持闭合曲面与带边界面片（按 Loop 边界规则处理）。
pub fn loop_subdivide(mesh: &TriMesh, iterations: usize) -> TriMesh {
    let mut cur = weld_mesh(mesh);
    if cur.vertices.is_empty() || cur.indices.is_empty() {
        return cur;
    }
    for _ in 0..iterations.min(3) {
        cur = loop_once(&cur);
    }
    cur.recompute_normals();
    cur
}

fn loop_once(mesh: &TriMesh) -> TriMesh {
    let vn = mesh.vertices.len();
    let tn = mesh.indices.len() / 3;
    let mut edges: Vec<EdgeInfo> = Vec::new();
    let mut edge_map: HashMap<(u32, u32), usize> = HashMap::new();
    for t in 0..tn {
        let tri = &mesh.indices[t * 3..t * 3 + 3];
        let vs = [tri[0], tri[1], tri[2]];
        for k in 0..3 {
            let a = vs[k];
            let b = vs[(k + 1) % 3];
            let opposite = vs[(k + 2) % 3];
            let key = edge_key(a, b);
            let ei = *edge_map.entry(key).or_insert_with(|| {
                let idx = edges.len();
                edges.push(EdgeInfo { a: key.0, b: key.1, tris: Vec::new(), opp: Vec::new() });
                idx
            });
            edges[ei].tris.push(t);
            edges[ei].opp.push(opposite);
        }
    }

    let mut neighbors: Vec<HashSet<u32>> = vec![HashSet::new(); vn];
    let mut boundary_neighbors: Vec<Vec<u32>> = vec![Vec::new(); vn];
    for e in &edges {
        neighbors[e.a as usize].insert(e.b);
        neighbors[e.b as usize].insert(e.a);
        if e.tris.len() == 1 {
            boundary_neighbors[e.a as usize].push(e.b);
            boundary_neighbors[e.b as usize].push(e.a);
        }
    }

    let mut out = TriMesh::default();
    out.vertices.resize(vn, mesh.vertices[0]);

    // 原顶点更新：内部顶点按 Loop 权重，边界顶点按 3/4 + 1/8 规则。
    for i in 0..vn {
        let v = mesh.vertices[i];
        let p = Vec3::from_array(v.pos);
        let mut np = p;
        if boundary_neighbors[i].len() >= 2 {
            let a = Vec3::from_array(mesh.vertices[boundary_neighbors[i][0] as usize].pos);
            let b = Vec3::from_array(mesh.vertices[boundary_neighbors[i][1] as usize].pos);
            np = p * 0.75 + (a + b) * 0.125;
        } else if neighbors[i].len() >= 3 {
            let n = neighbors[i].len() as f32;
            let beta = if neighbors[i].len() == 3 {
                3.0 / 16.0
            } else {
                3.0 / (8.0 * n)
            };
            let mut sum = Vec3::ZERO;
            for &j in &neighbors[i] {
                sum += Vec3::from_array(mesh.vertices[j as usize].pos);
            }
            np = p * (1.0 - n * beta) + sum * beta;
        }
        out.vertices[i].pos = np.to_array();
    }

    // 每条边生成一个新顶点。
    let mut edge_vertex = vec![0u32; edges.len()];
    for (ei, e) in edges.iter().enumerate() {
        let a = Vec3::from_array(mesh.vertices[e.a as usize].pos);
        let b = Vec3::from_array(mesh.vertices[e.b as usize].pos);
        let mut p = (a + b) * 0.5;
        if e.tris.len() == 2 {
            let c = Vec3::from_array(mesh.vertices[e.opp[0] as usize].pos);
            let d = Vec3::from_array(mesh.vertices[e.opp[1] as usize].pos);
            p = (a + b) * 0.375 + (c + d) * 0.125;
        }
        let va = mesh.vertices[e.a as usize];
        let vb = mesh.vertices[e.b as usize];
        let mut col = [0.0f32; 4];
        let mut mat = [0.0f32; 4];
        for k in 0..4 {
            col[k] = (va.color[k] + vb.color[k]) * 0.5;
            mat[k] = (va.material[k] + vb.material[k]) * 0.5;
        }
        let id = out.vertices.len() as u32;
        out.vertices.push(Vertex::with_material(p, Vec3::Y, col, mat));
        edge_vertex[ei] = id;
    }

    // 每个旧三角形拆成 4 个。
    for t in 0..tn {
        let a = mesh.indices[t * 3];
        let b = mesh.indices[t * 3 + 1];
        let c = mesh.indices[t * 3 + 2];
        let ab = edge_vertex[*edge_map.get(&edge_key(a, b)).unwrap()];
        let bc = edge_vertex[*edge_map.get(&edge_key(b, c)).unwrap()];
        let ca = edge_vertex[*edge_map.get(&edge_key(c, a)).unwrap()];
        out.indices.extend_from_slice(&[
            a, ab, ca,
            b, bc, ab,
            c, ca, bc,
            ab, bc, ca,
        ]);
    }
    out.recompute_normals();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::ellipsoid;

    #[test]
    fn loop_subdivision_closes_seams_and_preserves_bounds() {
        let base = ellipsoid(Vec3::ZERO, Vec3::new(1.0, 1.5, 0.8), [0.8, 0.6, 0.5, 1.0], 6, 10);
        let welded = weld_mesh(&base);
        assert!(welded.vertices.len() < base.vertices.len(), "接缝顶点应被焊接");
        let sub = loop_subdivide(&base, 1);
        assert!(sub.indices.len() > base.indices.len() * 3);
        assert!(sub.indices.iter().all(|i| (*i as usize) < sub.vertices.len()));
        let (min, max) = sub.bounds().unwrap();
        assert!(min.x > -1.15 && max.x < 1.15);
        assert!(max.y > 1.3 && max.y < 1.7);
        // 闭合流形：每条边被两个三角形共享。
        let mut edge_count: HashMap<(u32, u32), usize> = HashMap::new();
        for tri in sub.indices.chunks_exact(3) {
            for k in 0..3 {
                let key = edge_key(tri[k], tri[(k + 1) % 3]);
                *edge_count.entry(key).or_insert(0) += 1;
            }
        }
        assert!(edge_count.values().all(|&c| c == 2), "细分后应保持闭合流形");
        for v in &sub.vertices {
            let n = Vec3::from_array(v.normal);
            assert!((n.length_squared() - 1.0).abs() < 0.05);
        }
    }

    #[test]
    fn loop_subdivide_is_idempotent_for_triangle_count_growth() {
        let mut base = TriMesh::default();
        let v = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        for p in v {
            base.vertices.push(Vertex::new(p, Vec3::Y, [1.0, 1.0, 1.0, 1.0]));
        }
        base.indices.extend_from_slice(&[0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3]);
        let s1 = loop_subdivide(&base, 1);
        let s2 = loop_subdivide(&base, 2);
        assert_eq!(s1.indices.len() / 3, 16);
        assert_eq!(s2.indices.len() / 3, 64);
    }
}