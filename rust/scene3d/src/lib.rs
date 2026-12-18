// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 证道 3D 工作台渲染核心：第一方数学 + 第一方极简 GLB/glTF 解析 + `wgpu`。
//!
//! - `math`：第一方向量/矩阵/相机投影内核（不依赖 glam）；
//! - `mesh`：程序化 3D 人体（可调体型、换装、换色）；
//! - `gltf_min`：第一方极简 GLB/glTF 2.0 静态网格导入（不依赖 gltf/serde）；
//! - `renderer`：wgpu 离屏渲染与 RGBA 回读（不依赖 winit/SurfaceView，保持 Compose 架构）。

pub mod gltf_min;
pub mod math;
pub mod mesh;
pub mod renderer;

pub use gltf_min::load_gltf_mesh;
pub use mesh::{build_human, HumanSpec, TriMesh, Vertex};
pub use renderer::{SceneOptions, SceneRenderer};