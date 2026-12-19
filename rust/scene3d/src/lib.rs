// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 证道 3D 工作台渲染核心：第一方数学 + 第一方极简 GLB/glTF 解析 + `wgpu`。
//!
//! - `math`：第一方向量/矩阵/相机投影内核（不依赖 glam）；
//! - `mesh`：程序化 3D 人体（可调体型、换装、换色）；
//! - `subdiv`：第一方 Loop 细分曲面（接缝焊接 + 边点/顶点更新）；
//! - `cloth`：第一方 XPBD 布料（结构/剪切/弯曲约束 + 重力 + 解析体碰撞）；
//! - `realistic`：写实向程序化人体（细分素体 + XPBD 垂坠服装）；
//! - `textures`：第一方程序化环境/BRDF LUT/皮肤预积分 LUT；
//! - `gltf_min`：第一方极简 GLB/glTF 2.0 静态网格导入（不依赖 gltf/serde）；
//! - `renderer`：wgpu 离屏渲染与 RGBA 回读（PBR + IBL + 阴影 + SSS）。

pub mod block_on;
pub mod cloth;
pub mod gltf_min;
pub mod math;
pub mod mesh;
pub mod realistic;
pub mod renderer;
pub mod subdiv;
pub mod textures;

pub use gltf_min::load_gltf_mesh;
pub use mesh::{build_human, HumanSpec, TriMesh, Vertex};
pub use realistic::{build_realistic_human, build_realistic_human_lod};
pub use renderer::{SceneOptions, SceneRenderer};