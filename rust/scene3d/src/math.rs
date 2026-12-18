// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 3D 渲染所需的最小线性代数内核：三维向量、4x4 变换矩阵与透视/观察矩阵。
//! 采用与主仓几何内核一致的右手坐标系、列主序矩阵和 `Vec3 / Mat4` 命名，
//! 不引入外部数学库。

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub const X: Self = Self { x: 1.0, y: 0.0, z: 0.0 };
    pub const Y: Self = Self { x: 0.0, y: 1.0, z: 0.0 };
    pub const Z: Self = Self { x: 0.0, y: 0.0, z: 1.0 };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v, z: v }
    }

    pub const fn from_array(a: [f32; 3]) -> Self {
        Self { x: a[0], y: a[1], z: a[2] }
    }

    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length_squared(self) -> f32 {
        self.dot(self)
    }

    pub fn normalize_or_zero(self) -> Self {
        let len2 = self.length_squared();
        if len2 > 1e-20 {
            self * (1.0 / len2.sqrt())
        } else {
            Self::ZERO
        }
    }

    pub fn min(self, o: Self) -> Self {
        Self::new(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }

    pub fn max(self, o: Self) -> Self {
        Self::new(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Self) {
        self.x += o.x;
        self.y += o.y;
        self.z += o.z;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

impl Mul for Vec3 {
    type Output = Self;
    /// 逐分量相乘（与主仓几何内核的 `Vec3 * Vec3` 语义一致，用于非均匀缩放）。
    fn mul(self, o: Self) -> Self {
        Self::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// 列主序 4x4 矩阵：`cols[c]` 为第 c 列，与 WGSL `mat4x4<f32>` 内存布局一致。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub cols: [[f32; 4]; 4],
}

impl Mat4 {
    pub const IDENTITY: Self = Self {
        cols: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    pub fn from_cols_array(a: &[f32; 16]) -> Self {
        Self {
            cols: [
                [a[0], a[1], a[2], a[3]],
                [a[4], a[5], a[6], a[7]],
                [a[8], a[9], a[10], a[11]],
                [a[12], a[13], a[14], a[15]],
            ],
        }
    }

    pub fn to_cols_array(&self) -> [f32; 16] {
        let mut out = [0.0f32; 16];
        for c in 0..4 {
            out[c * 4..c * 4 + 4].copy_from_slice(&self.cols[c]);
        }
        out
    }

    pub fn transform_point3(&self, p: Vec3) -> Vec3 {
        let m = &self.cols;
        let x = m[0][0] * p.x + m[1][0] * p.y + m[2][0] * p.z + m[3][0];
        let y = m[0][1] * p.x + m[1][1] * p.y + m[2][1] * p.z + m[3][1];
        let z = m[0][2] * p.x + m[1][2] * p.y + m[2][2] * p.z + m[3][2];
        Vec3::new(x, y, z)
    }

    /// 只取左上 3x3 线性部分变换方向（法线/方向向量）。
    pub fn transform_dir3(&self, v: Vec3) -> Vec3 {
        let m = &self.cols;
        Vec3::new(
            m[0][0] * v.x + m[1][0] * v.y + m[2][0] * v.z,
            m[0][1] * v.x + m[1][1] * v.y + m[2][1] * v.z,
            m[0][2] * v.x + m[1][2] * v.y + m[2][2] * v.z,
        )
    }

    /// 平移 + 四元数旋转 + 缩放（glTF 节点 TRS）：`T * R * S`。
    pub fn from_trs(t: Vec3, q: [f32; 4], s: Vec3) -> Self {
        let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
        let xx = x * x;
        let yy = y * y;
        let zz = z * z;
        let xy = x * y;
        let xz = x * z;
        let yz = y * z;
        let wx = w * x;
        let wy = w * y;
        let wz = w * z;
        Self {
            cols: [
                [(1.0 - 2.0 * (yy + zz)) * s.x, 2.0 * (xy + wz) * s.x, 2.0 * (xz - wy) * s.x, 0.0],
                [2.0 * (xy - wz) * s.y, (1.0 - 2.0 * (xx + zz)) * s.y, 2.0 * (yz + wx) * s.y, 0.0],
                [2.0 * (xz + wy) * s.z, 2.0 * (yz - wx) * s.z, (1.0 - 2.0 * (xx + yy)) * s.z, 0.0],
                [t.x, t.y, t.z, 1.0],
            ],
        }
    }

    pub fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Self {
        let f = (center - eye).normalize_or_zero();
        let s = f.cross(up).normalize_or_zero();
        let u = s.cross(f);
        Self {
            cols: [
                [s.x, u.x, -f.x, 0.0],
                [s.y, u.y, -f.y, 0.0],
                [s.z, u.z, -f.z, 0.0],
                [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
            ],
        }
    }

    /// 右手透视投影，深度范围 [0, 1]（wgpu / Vulkan 约定）。
    pub fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_y_rad * 0.5).tan();
        let nf = 1.0 / (near - far);
        Self {
            cols: [
                [f / aspect, 0.0, 0.0, 0.0],
                [0.0, f, 0.0, 0.0],
                [0.0, 0.0, far * nf, -1.0],
                [0.0, 0.0, near * far * nf, 0.0],
            ],
        }
    }

    /// 右手正交投影，深度范围 [0, 1]，用于 shadow map 光源相机。
    pub fn orthographic_rh(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Self {
        let rl = 1.0 / (right - left);
        let tb = 1.0 / (top - bottom);
        let nf = 1.0 / (near - far);
        Self {
            cols: [
                [2.0 * rl, 0.0, 0.0, 0.0],
                [0.0, 2.0 * tb, 0.0, 0.0],
                [0.0, 0.0, nf, 0.0],
                [-(right + left) * rl, -(top + bottom) * tb, near * nf, 1.0],
            ],
        }
    }
}

impl Mul for Mat4 {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        let mut out = [[0.0f32; 4]; 4];
        for c in 0..4 {
            let b = rhs.cols[c];
            for r in 0..4 {
                out[c][r] = self.cols[0][r] * b[0]
                    + self.cols[1][r] * b[1]
                    + self.cols[2][r] * b[2]
                    + self.cols[3][r] * b[3];
            }
        }
        Self { cols: out }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn look_at_maps_eye_to_origin_and_target_to_forward() {
        let eye = Vec3::new(0.0, 0.0, 3.0);
        let target = Vec3::ZERO;
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let p = view.transform_point3(eye);
        assert!(close(p.x, 0.0) && close(p.y, 0.0) && close(p.z, 0.0));
        let t = view.transform_point3(target);
        assert!(close(t.x, 0.0) && close(t.y, 0.0) && close(t.z, -3.0));
    }

    #[test]
    fn perspective_rh_uses_zero_to_one_depth() {
        let proj = Mat4::perspective_rh(90.0_f32.to_radians(), 1.0, 0.1, 100.0);
        let near = proj.transform_point3(Vec3::new(0.0, 0.0, -0.1));
        let far = proj.transform_point3(Vec3::new(0.0, 0.0, -100.0));
        // transform_point3 不做齐次除法，检查 w 分量对应的 z/w。
        let near_w = proj.cols[0][3] * 0.0 + proj.cols[1][3] * 0.0 + proj.cols[2][3] * (-0.1) + proj.cols[3][3];
        let far_w = proj.cols[2][3] * (-100.0) + proj.cols[3][3];
        assert!((near.z / near_w).abs() < 1e-3);
        assert!((far.z / far_w - 1.0).abs() < 1e-3);
    }

    #[test]
    fn trs_translation_and_unit_rotation() {
        let m = Mat4::from_trs(Vec3::new(1.0, 2.0, 3.0), [0.0, 0.0, 0.0, 1.0], Vec3::splat(2.0));
        let p = m.transform_point3(Vec3::new(1.0, 0.0, 0.0));
        assert!(close(p.x, 3.0) && close(p.y, 2.0) && close(p.z, 3.0));
        let d = m.transform_dir3(Vec3::X);
        assert!(close(d.x, 2.0) && close(d.y, 0.0) && close(d.z, 0.0));
    }

    #[test]
    fn orthographic_depth_maps_near_to_zero_far_to_one() {
        let m = Mat4::orthographic_rh(-1.0, 1.0, -1.0, 1.0, 0.5, 5.0);
        let near = m.transform_point3(Vec3::new(0.0, 0.0, -0.5));
        let far = m.transform_point3(Vec3::new(0.0, 0.0, -5.0));
        assert!(close(near.z, 0.0));
        assert!(close(far.z, 1.0));
        assert!(close(near.x, 0.0) && close(far.y, 0.0));
    }
}