// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! wgpu 离屏渲染：把 3D 场景渲染成 RGBA 像素返回给 Android 侧显示。
//!
//! 使用离屏纹理 + 回读（不依赖 SurfaceView/winit），保持证道单 Activity + Compose 架构不变。

use crate::math::{Mat4, Vec3};
use crate::mesh::{build_human, HumanSpec, TriMesh, Vertex};
use crate::load_gltf_mesh;
use std::mem::size_of;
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
        }
    }
}

const SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    light: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.view_proj * vec4<f32>(pos, 1.0);
    out.color = color;
    out.normal = normal;
    out.world_pos = pos;
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let l = normalize(u.light.xyz);
    let v = normalize(u.eye.xyz - in.world_pos);
    let nl = max(dot(n, l), 0.0);
    let h = normalize(l + v);
    let spec = pow(max(dot(n, h), 0.0), 28.0) * 0.22;
    let rim = pow(1.0 - max(dot(n, v), 0.0), 2.4) * 0.18;
    let ambient = 0.30;
    let base = in.color.rgb * (ambient + 0.75 * nl);
    let rgb = min(base + vec3<f32>(spec + rim), vec3<f32>(1.0));
    return vec4<f32>(rgb, 1.0);
}
"#;

struct Uniforms {
    view_proj: Mat4,
    eye: Vec3,
    light: Vec3,
}

impl Uniforms {
    fn to_bytes(&self) -> [u8; 96] {
        let mut out = [0u8; 96];
        let m = self.view_proj.to_cols_array();
        for (i, v) in m.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        let e = [self.eye.x, self.eye.y, self.eye.z, 1.0];
        for (i, v) in e.iter().enumerate() {
            out[64 + i * 4..68 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        let l = [self.light.x, self.light.y, self.light.z, 0.0];
        for (i, v) in l.iter().enumerate() {
            out[80 + i * 4..84 + i * 4].copy_from_slice(&v.to_le_bytes());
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
    bind_group: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
    color_tex: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    bytes_per_row: u32,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    index_count: u32,
    options: SceneOptions,
}

fn align_up(v: u32, a: u32) -> u32 {
    (v + a - 1) / a * a
}

fn make_texture(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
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

impl SceneRenderer {
    pub fn new(width: u32, height: u32, options: SceneOptions) -> Result<Self, String> {
        if width < 64 || height < 64 || width > 2048 || height > 2048 {
            return Err(format!("非法视口尺寸 {width}x{height}"));
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "没有可用的 GPU 图形适配器（需要 Vulkan）".to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("zd-scene3d-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
            },
            None,
        ))
        .map_err(|e| format!("创建 GPU 设备失败: {e}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene3d-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene3d-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene3d-pipeline-layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene3d-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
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

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d-uniforms"),
            size: size_of::<[f32; 24]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene3d-bind-group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let color_tex = make_texture(
            &device, width, height,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_tex = make_texture(
            &device, width, height,
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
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
            bind_group,
            uniform_buffer,
            color_tex,
            color_view,
            depth_view,
            readback,
            bytes_per_row,
            vertex_buffer: None,
            index_buffer: None,
            index_count: 0,
            options: SceneOptions::default(),
        };
        s.update(options)?;
        Ok(s)
    }

    pub fn update(&mut self, options: SceneOptions) -> Result<(), String> {
        let mesh: TriMesh = if options.kind == "model" {
            load_gltf_mesh(&options.model_path)?
        } else {
            build_human(&HumanSpec {
                outfit: options.outfit,
                skin: options.skin_color,
                cloth: options.cloth_color,
                height: options.height_scale,
                build: options.build_scale,
            })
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
        self.index_count = mesh.indices.len() as u32;
        self.options = options;
        Ok(())
    }

    pub fn current_options(&self) -> &SceneOptions {
        &self.options
    }

    pub fn render(&mut self, yaw_deg: f32, pitch_deg: f32, zoom: f32) -> Result<Vec<u8>, String> {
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
        let uniforms = Uniforms {
            view_proj: proj * view,
            eye,
            light: Vec3::new(0.45, 0.82, 0.58),
        };
        self.queue.write_buffer(&self.uniform_buffer, 0, &uniforms.to_bytes());

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scene3d-encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.026, g: 0.031, b: 0.046, a: 1.0 }),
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
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.index_count, 0, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &self.color_tex,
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
        Ok(out)
    }
}