use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use rune::compose::{Compositor, DeviceKey, Frame};

use crate::state::{AppState, LineVertex, MeshBundle, RenderMode, Vertex3D};

/// Base mark for grid tile `i`: `TILE_SLOT_BASE + i as u32`.
pub const TILE_SLOT_BASE: u32 = 100;
/// Mark for the full-screen expanded agent viewport.
pub const EXPANDED_SLOT: u32 = 1000;

const SAMPLE_COUNT: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniforms {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    /// `[mode_id (0=shaded, 1=edges, 2=wire, 3=xray), time, _pad, _pad]`
    params: [f32; 4],
}

const BACKDROP_WGSL: &str = r#"
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let x = f32((i & 1u) << 2u) - 1.0;
    let y = f32((i & 2u) << 1u) - 1.0;
    return Out(vec4<f32>(x, y, 0.9999, 1.0), vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5));
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let center = vec2<f32>(0.5, 0.44);
    let d = length((in.uv - center) * vec2<f32>(1.1, 1.0));
    let top = vec3<f32>(0.095, 0.115, 0.155);
    let bottom = vec3<f32>(0.048, 0.056, 0.075);
    let grad = mix(top, bottom, smoothstep(0.0, 1.05, in.uv.y));
    let vig = grad * (1.0 - 0.28 * smoothstep(0.25, 1.15, d));
    return vec4<f32>(vig, 1.0);
}
"#;

const MESH_WGSL: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> cam: Camera;

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) pbr: vec4<f32>,
}

struct Out {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) pbr: vec4<f32>,
}

@vertex
fn vs(in: In) -> Out {
    var out: Out;
    out.clip_pos = cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.color = in.color;
    out.pbr = in.pbr;
    return out;
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs(in: Out, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(in.normal);
    if !front {
        n = -n;
    }
    let v = normalize(cam.eye.xyz - in.world_pos);
    let ndotv = max(dot(n, v), 0.001);

    let mode = cam.params.x;
    let base = in.color.rgb;
    let metallic = clamp(in.pbr.x, 0.0, 1.0);
    let roughness = clamp(in.pbr.y, 0.08, 0.96);
    let emissive = in.pbr.w;

    // 3-point CAD studio lighting (Z-up)
    let key_dir = normalize(vec3<f32>(0.52, -0.62, 0.88));
    let fill_dir = normalize(vec3<f32>(-0.78, 0.42, 0.38));
    let rim_dir = normalize(vec3<f32>(-0.22, 0.84, 0.56));

    let key_col = vec3<f32>(1.32, 1.26, 1.18);
    let fill_col = vec3<f32>(0.42, 0.52, 0.68);
    let rim_col = vec3<f32>(0.64, 0.78, 0.96);

    let f0 = mix(vec3<f32>(0.045), base, metallic);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - ndotv, 4.2);
    let spec_pow = mix(112.0, 12.0, roughness * roughness);
    let spec_norm = (spec_pow + 8.0) / 26.0;

    let kd = base * (1.0 - metallic * 0.68);

    let nl_key = max(dot(n, key_dir), 0.0);
    let h_key = normalize(key_dir + v);
    let spec_key = pow(max(dot(n, h_key), 0.0), spec_pow) * spec_norm * 0.28;

    let nl_fill = max(dot(n, fill_dir), 0.0);
    let h_fill = normalize(fill_dir + v);
    let spec_fill = pow(max(dot(n, h_fill), 0.0), spec_pow * 0.5) * spec_norm * 0.12;

    let refl = reflect(-v, n);
    let studio_band = smoothstep(0.15, 0.72, refl.z) * metallic * (1.0 - roughness * 0.65);
    let rim_term = pow(1.0 - ndotv, 2.5) * max(dot(n, rim_dir) * 0.5 + 0.5, 0.0);

    let hemi = n.z * 0.5 + 0.5;
    let amb_sky = vec3<f32>(0.28, 0.33, 0.42);
    let amb_gnd = vec3<f32>(0.10, 0.11, 0.14);
    let ambient = mix(amb_gnd, amb_sky, hemi) * mix(base, base * 0.78 + vec3<f32>(0.14), metallic);

    var lit = ambient
        + (kd * nl_key + fresnel * spec_key) * key_col
        + (kd * nl_fill + fresnel * spec_fill) * fill_col
        + fresnel * rim_term * rim_col * 0.60
        + fresnel * studio_band * vec3<f32>(0.32, 0.36, 0.44)
        + base * emissive;

    var alpha = in.color.a;
    if mode > 2.5 {
        let xf = pow(1.0 - ndotv, 1.8);
        lit = mix(lit * 0.7, vec3<f32>(0.32, 0.76, 0.98), xf * 0.55);
        alpha = clamp(0.18 + 0.58 * xf, 0.18, 0.82);
    } else if mode > 1.5 {
        lit = lit * 0.35;
        alpha = 0.14;
    }

    let mapped = aces_tonemap(lit);
    let srgb = pow(mapped, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(srgb, alpha);
}
"#;

const LINE_WGSL: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> cam: Camera;

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
}

struct Out {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex
fn vs(in: In) -> Out {
    var clip = cam.view_proj * vec4<f32>(in.pos, 1.0);
    // Constant relative depth bias works identically across all scales (far/near = 2000).
    clip.z = clip.z - 0.000045 * clip.w;
    return Out(clip, in.color);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

const BLIT_WGSL: &str = r#"
struct Place {
    rect: vec4<f32>,
    viewport: vec2<f32>,
    encoded: f32,
    pad: f32,
}
var<immediate> place: Place;

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let at = (place.rect.xy + corner * place.rect.zw) / place.viewport * 2.0 - 1.0;
    return Out(vec4<f32>(at.x, -at.y, 0.0, 1.0), corner);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let c = textureSample(image, filtering, in.uv).rgb;
    return vec4<f32>(select(pow(c, vec3<f32>(2.2)), c, place.encoded > 0.5), 1.0);
}
"#;

struct SlotTarget {
    width: u32,
    height: u32,
    cam_buf: wgpu::Buffer,
    cam_group: wgpu::BindGroup,
    grid_cam_buf: wgpu::Buffer,
    grid_cam_group: wgpu::BindGroup,
    msaa_color: wgpu::TextureView,
    resolve_color: wgpu::TextureView,
    depth: wgpu::TextureView,
    blit_group: wgpu::BindGroup,
}

struct AgentGpuMesh {
    uploaded_version: u64,
    solid_buf: Option<wgpu::Buffer>,
    solid_count: u32,
    feature_buf: Option<wgpu::Buffer>,
    feature_count: u32,
    wire_buf: Option<wgpu::Buffer>,
    wire_count: u32,
}

struct GpuFleetRenderer {
    key: DeviceKey,
    cam_layout: wgpu::BindGroupLayout,
    backdrop_pipe: wgpu::RenderPipeline,
    solid_pipe: wgpu::RenderPipeline,
    xray_pipe: wgpu::RenderPipeline,
    line_pipe: wgpu::RenderPipeline,
    grid_buf: wgpu::Buffer,
    grid_count: u32,
    meshes: HashMap<String, AgentGpuMesh>,
    slots: HashMap<u32, SlotTarget>,
    blit_layout: wgpu::BindGroupLayout,
    blit_module: wgpu::ShaderModule,
    blit_sampler: wgpu::Sampler,
    blit_pipes: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

impl GpuFleetRenderer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, key: DeviceKey) -> Self {
        let cam_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sculta-cam-layout"),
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

        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sculta-scene-layout"),
            bind_group_layouts: &[Some(&cam_layout)],
            immediate_size: 0,
        });

        let backdrop_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sculta-backdrop"),
            source: wgpu::ShaderSource::Wgsl(BACKDROP_WGSL.into()),
        });
        let backdrop_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sculta-backdrop-layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let backdrop_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sculta-backdrop-pipe"),
            layout: Some(&backdrop_layout),
            vertex: wgpu::VertexState {
                module: &backdrop_mod,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &backdrop_mod,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLE_COUNT,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });

        let mesh_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sculta-mesh"),
            source: wgpu::ShaderSource::Wgsl(MESH_WGSL.into()),
        });

        let vertex_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 40,
                shader_location: 3,
            },
        ];

        let solid_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sculta-solid-pipe"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &mesh_mod,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex3D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &vertex_attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &mesh_mod,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLE_COUNT,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });

        let xray_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sculta-xray-pipe"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &mesh_mod,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex3D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &vertex_attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &mesh_mod,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLE_COUNT,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });

        let line_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sculta-lines"),
            source: wgpu::ShaderSource::Wgsl(LINE_WGSL.into()),
        });
        let line_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 12,
                shader_location: 1,
            },
        ];
        let line_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sculta-line-pipe"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &line_mod,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &line_attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_mod,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLE_COUNT,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });

        // Unit ground grid `[-1, 1]` scaled dynamically per-model to any unit or offset.
        let grid_verts = build_ground_grid(1.0, 14);
        let grid_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sculta-grid"),
            size: (grid_verts.len() * std::mem::size_of::<LineVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&grid_buf, 0, bytemuck::cast_slice(&grid_verts));

        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sculta-blit-layout"),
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blit_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sculta-blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });
        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sculta-blit-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            key,
            cam_layout,
            backdrop_pipe,
            solid_pipe,
            xray_pipe,
            line_pipe,
            grid_buf,
            grid_count: grid_verts.len() as u32,
            meshes: HashMap::new(),
            slots: HashMap::new(),
            blit_layout,
            blit_module,
            blit_sampler,
            blit_pipes: HashMap::new(),
        }
    }

    fn ensure_slot(&mut self, device: &wgpu::Device, mark: u32, width: u32, height: u32) {
        let w = width.clamp(64, 4096);
        let h = height.clamp(64, 4096);
        if let Some(existing) = self.slots.get(&mark)
            && existing.width == w
            && existing.height == h
        {
            return;
        }

        let cam_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sculta-slot-cam"),
            size: std::mem::size_of::<CameraUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cam_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sculta-slot-cam-group"),
            layout: &self.cam_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: cam_buf.as_entire_binding(),
            }],
        });

        let grid_cam_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sculta-slot-grid-cam"),
            size: std::mem::size_of::<CameraUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let grid_cam_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sculta-slot-grid-cam-group"),
            layout: &self.cam_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: grid_cam_buf.as_entire_binding(),
            }],
        });

        let extent = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let msaa_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sculta-msaa"),
            size: extent,
            mip_level_count: 1,
            sample_count: SAMPLE_COUNT,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let resolve_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sculta-resolve"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sculta-depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: SAMPLE_COUNT,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });

        let msaa_color = msaa_tex.create_view(&Default::default());
        let resolve_color = resolve_tex.create_view(&Default::default());
        let depth = depth_tex.create_view(&Default::default());

        let blit_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sculta-blit-group"),
            layout: &self.blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolve_color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
            ],
        });

        self.slots.insert(
            mark,
            SlotTarget {
                width: w,
                height: h,
                cam_buf,
                cam_group,
                grid_cam_buf,
                grid_cam_group,
                msaa_color,
                resolve_color,
                depth,
                blit_group,
            },
        );
    }

    fn ensure_mesh(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        agent_id: &str,
        bundle: &Arc<MeshBundle>,
        version: u64,
    ) {
        if let Some(existing) = self.meshes.get(agent_id)
            && existing.uploaded_version == version
        {
            return;
        }

        let upload_buf = |label: &str, bytes: &[u8]| -> Option<wgpu::Buffer> {
            if bytes.is_empty() {
                return None;
            }
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buf, 0, bytes);
            Some(buf)
        };

        let mesh = AgentGpuMesh {
            uploaded_version: version,
            solid_buf: upload_buf("sculta-solid", bytemuck::cast_slice(&bundle.solid_verts)),
            solid_count: bundle.solid_verts.len() as u32,
            feature_buf: upload_buf("sculta-feat", bytemuck::cast_slice(&bundle.feature_lines)),
            feature_count: bundle.feature_lines.len() as u32,
            wire_buf: upload_buf("sculta-wire", bytemuck::cast_slice(&bundle.wire_lines)),
            wire_count: bundle.wire_lines.len() as u32,
        };
        self.meshes.insert(agent_id.to_string(), mesh);
    }

    fn blit_pipeline(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        let module = &self.blit_module;
        let blit_layout = &self.blit_layout;
        self.blit_pipes.entry(format).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sculta-blit-pl"),
                bind_group_layouts: &[Some(blit_layout)],
                immediate_size: 32,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sculta-blit-pipe"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

#[derive(Default)]
pub struct ScultaViewportCompositor {
    gpu: Option<GpuFleetRenderer>,
    animating_flag: bool,
}

impl Compositor<AppState> for ScultaViewportCompositor {
    fn features(&self) -> wgpu::Features {
        wgpu::Features::IMMEDIATES
    }

    fn render(&mut self, f: &mut Frame<'_, AppState>) {
        if self.gpu.as_ref().map(|g| g.key) != Some(f.device_key()) {
            self.gpu = Some(GpuFleetRenderer::new(f.device, f.queue, f.device_key()));
        }

        // Gather all visible effect slots in this frame and sync each agent's tile aspect ratio.
        let visible_slots: Vec<(u32, [f32; 4])> = f
            .effect_slots()
            .map(|s| (s.mark, s.rect))
            .collect();

        for &(mark, rect) in &visible_slots {
            let agent_idx = if mark == EXPANDED_SLOT {
                f.rt.state.expanded
            } else if mark >= TILE_SLOT_BASE {
                let idx = (mark - TILE_SLOT_BASE) as usize;
                (idx < f.rt.state.agents.len()).then_some(idx)
            } else {
                None
            };
            if let Some(idx) = agent_idx {
                let w = rect[2].max(64.0);
                let h = rect[3].max(64.0);
                let is_exp = mark == EXPANDED_SLOT;
                f.rt.state.agents[idx].sync_aspect(w / h, is_exp);
            }
        }

        // Smoothly damp each agent's camera toward its target + advance gentle turntable orbit.
        let dt = (f.dt as f32).clamp(0.0, 0.1);
        let dragging = f.rt.state.drag_origin_cam.is_some();
        let tile_drag_idx = f.rt.state.tile_drag_idx;
        let expanded_idx = f.rt.state.expanded;
        let mut any_camera_moving = false;
        let mut any_turntable = false;

        for (i, agent) in f.rt.state.agents.iter_mut().enumerate() {
            let is_dragged_here =
                tile_drag_idx == Some(i) || (dragging && expanded_idx == Some(i));
            if f.rt.state.turntable && !is_dragged_here && !agent.user_moved_cam {
                let speed = 0.85 + ((i % 4) as f32) * 0.12;
                let step = dt * 0.36 * speed;
                agent.camera_goal.yaw += step;
                agent.camera.yaw += step;
                any_turntable = true;
            }
            if is_dragged_here {
                agent.camera = agent.camera_goal;
            } else if agent.camera.damp_toward(agent.camera_goal, dt) {
                any_camera_moving = true;
            }
        }
        self.animating_flag =
            any_turntable || any_camera_moving || f.rt.state.is_replaying();

        let render_mode = f.rt.state.render_mode;
        let show_grid = f.rt.state.show_grid;
        let clock_secs = f.rt.state.clock_secs as f32;
        let mode_f = match render_mode {
            RenderMode::Shaded => 0.0,
            RenderMode::ShadedEdges => 1.0,
            RenderMode::Wireframe => 2.0,
            RenderMode::XRay => 3.0,
        };

        if let Some(gpu) = self.gpu.as_mut() {
            gpu.meshes
                .retain(|id, _| f.rt.state.agents.iter().any(|a| a.id == *id));
            gpu.slots
                .retain(|mark, _| visible_slots.iter().any(|(m, _)| m == mark));

            for (mark, rect) in visible_slots {
                let agent_idx = if mark == EXPANDED_SLOT {
                    f.rt.state.expanded
                } else if mark >= TILE_SLOT_BASE {
                    let idx = (mark - TILE_SLOT_BASE) as usize;
                    (idx < f.rt.state.agents.len()).then_some(idx)
                } else {
                    None
                };
                let Some(idx) = agent_idx else { continue };
                let agent = &f.rt.state.agents[idx];
                let w = (rect[2].round() as u32).max(64);
                let h = (rect[3].round() as u32).max(64);

                gpu.ensure_slot(f.device, mark, w, h);
                gpu.ensure_mesh(
                    f.device,
                    f.queue,
                    &agent.id,
                    &agent.mesh,
                    agent.mesh_version,
                );

                let cam = agent.camera;
                let eye = cam.eye();
                let aspect = (w as f32) / (h as f32).max(1.0);
                let vp = build_view_proj(
                    eye,
                    cam.target,
                    cam.fov_deg.to_radians(),
                    aspect,
                    cam.distance,
                );
                let uniforms = CameraUniforms {
                    view_proj: vp,
                    eye: [eye[0], eye[1], eye[2], 1.0],
                    params: [mode_f, clock_secs, 1.0, 0.0],
                };

                // Position and scale the floor grid cleanly under the model's base plane.
                let bmin = agent.mesh.bounds_min;
                let bmax = agent.mesh.bounds_max;
                let gcx = 0.5 * (bmin[0] + bmax[0]);
                let gcy = 0.5 * (bmin[1] + bmax[1]);
                let gcz = if agent.mesh.total_tris > 0 { bmin[2] } else { 0.0 };
                let gext = if agent.mesh.total_tris > 0 {
                    let dx = (bmax[0] - bmin[0]).abs();
                    let dy = (bmax[1] - bmin[1]).abs();
                    dx.max(dy).max(cam.scene_radius * 1.1) * 1.15
                } else {
                    0.28
                };
                let grid_model = [
                    [gext, 0.0, 0.0, 0.0],
                    [0.0, gext, 0.0, 0.0],
                    [0.0, 0.0, gext, 0.0],
                    [gcx, gcy, gcz, 1.0],
                ];
                let grid_uniforms = CameraUniforms {
                    view_proj: mul_mat4(vp, grid_model),
                    eye: [eye[0], eye[1], eye[2], 1.0],
                    params: [mode_f, clock_secs, 1.0, 0.0],
                };

                if let Some(slot_target) = gpu.slots.get(&mark) {
                    f.queue
                        .write_buffer(&slot_target.cam_buf, 0, bytemuck::bytes_of(&uniforms));
                    f.queue.write_buffer(
                        &slot_target.grid_cam_buf,
                        0,
                        bytemuck::bytes_of(&grid_uniforms),
                    );

                    let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("sculta-tile-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &slot_target.msaa_color,
                            depth_slice: None,
                            resolve_target: Some(&slot_target.resolve_color),
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.05,
                                    g: 0.06,
                                    b: 0.08,
                                    a: 1.0,
                                }),
                                store: wgpu::StoreOp::Discard,
                            },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &slot_target.depth,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.0),
                                store: wgpu::StoreOp::Discard,
                            }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });

                    // 1. Studio gradient backdrop
                    pass.set_pipeline(&gpu.backdrop_pipe);
                    pass.draw(0..3, 0..1);

                    // 2. Scale-adaptive ground grid + Z-up axes
                    if show_grid && gpu.grid_count > 0 {
                        pass.set_pipeline(&gpu.line_pipe);
                        pass.set_bind_group(0, &slot_target.grid_cam_group, &[]);
                        pass.set_vertex_buffer(0, gpu.grid_buf.slice(..));
                        pass.draw(0..gpu.grid_count, 0..1);
                    }

                    // 3. Agent 3D mesh + feature/wire edges
                    if let Some(mesh) = gpu.meshes.get(&agent.id) {
                        if let Some(vb) = &mesh.solid_buf
                            && mesh.solid_count > 0
                        {
                            let pipe = match render_mode {
                                RenderMode::Shaded | RenderMode::ShadedEdges => &gpu.solid_pipe,
                                RenderMode::Wireframe | RenderMode::XRay => &gpu.xray_pipe,
                            };
                            pass.set_pipeline(pipe);
                            pass.set_bind_group(0, &slot_target.cam_group, &[]);
                            pass.set_vertex_buffer(0, vb.slice(..));
                            pass.draw(0..mesh.solid_count, 0..1);
                        }

                        match render_mode {
                            RenderMode::ShadedEdges | RenderMode::XRay => {
                                if let Some(fb) = &mesh.feature_buf
                                    && mesh.feature_count > 0
                                {
                                    pass.set_pipeline(&gpu.line_pipe);
                                    pass.set_bind_group(0, &slot_target.cam_group, &[]);
                                    pass.set_vertex_buffer(0, fb.slice(..));
                                    pass.draw(0..mesh.feature_count, 0..1);
                                }
                            }
                            RenderMode::Wireframe => {
                                if let Some(wb) = &mesh.wire_buf
                                    && mesh.wire_count > 0
                                {
                                    pass.set_pipeline(&gpu.line_pipe);
                                    pass.set_bind_group(0, &slot_target.cam_group, &[]);
                                    pass.set_vertex_buffer(0, wb.slice(..));
                                    pass.draw(0..mesh.wire_count, 0..1);
                                }
                            }
                            RenderMode::Shaded => {}
                        }
                    }
                }
            }
        }

        let (device, clear) = (f.device, f.rt.clear_color());
        f.prepare_ui();
        let mut gpu_ref = self.gpu.as_mut();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            let Some(gpu) = gpu_ref.as_deref_mut() else {
                return;
            };
            let Some(blit_group) = gpu.slots.get(&site.mark).map(|t| t.blit_group.clone()) else {
                return;
            };
            let [x, y, w, h] = site.instance.rect;
            let place = [
                x - site.origin[0],
                y - site.origin[1],
                w,
                h,
                site.size[0] as f32,
                site.size[1] as f32,
                if site.srgb_blend { 1.0 } else { 0.0 },
                0.0,
            ];
            let pipe = gpu.blit_pipeline(device, site.format);
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &blit_group, &[]);
            pass.set_immediates(0, bytemuck::cast_slice(&place));
            pass.draw(0..4, 0..1);
        });
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn animating(&self) -> bool {
        self.animating_flag
    }
}

fn build_ground_grid(half_extent: f32, divisions: i32) -> Vec<LineVertex> {
    let mut lines = Vec::new();
    let step = half_extent / (divisions as f32);
    let minor = [0.22, 0.27, 0.36, 0.20];
    let major = [0.30, 0.37, 0.48, 0.38];

    for i in -divisions..=divisions {
        let coord = (i as f32) * step;
        let col = if i % 4 == 0 { major } else { minor };
        if i != 0 {
            lines.push(LineVertex {
                pos: [coord, -half_extent, 0.0],
                color: col,
            });
            lines.push(LineVertex {
                pos: [coord, half_extent, 0.0],
                color: col,
            });
            lines.push(LineVertex {
                pos: [-half_extent, coord, 0.0],
                color: col,
            });
            lines.push(LineVertex {
                pos: [half_extent, coord, 0.0],
                color: col,
            });
        }
    }

    // Z-up axes
    lines.push(LineVertex {
        pos: [-half_extent, 0.0, 0.0],
        color: [0.65, 0.25, 0.28, 0.28],
    });
    lines.push(LineVertex {
        pos: [half_extent, 0.0, 0.0],
        color: [0.92, 0.34, 0.36, 0.80],
    });
    lines.push(LineVertex {
        pos: [0.0, -half_extent, 0.0],
        color: [0.22, 0.56, 0.36, 0.28],
    });
    lines.push(LineVertex {
        pos: [0.0, half_extent, 0.0],
        color: [0.26, 0.82, 0.52, 0.80],
    });
    lines.push(LineVertex {
        pos: [0.0, 0.0, 0.0],
        color: [0.28, 0.62, 0.96, 0.72],
    });
    lines.push(LineVertex {
        pos: [0.0, 0.0, half_extent * 0.30],
        color: [0.35, 0.72, 1.0, 0.88],
    });

    lines
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt().max(1e-8);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn mul_mat4(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0_f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = a[0][r] * b[c][0]
                + a[1][r] * b[c][1]
                + a[2][r] * b[c][2]
                + a[3][r] * b[c][3];
        }
    }
    out
}

fn build_view_proj(
    eye: [f32; 3],
    target: [f32; 3],
    fov_y: f32,
    aspect: f32,
    distance: f32,
) -> [[f32; 4]; 4] {
    let f = norm3(sub3(target, eye));
    let s = norm3(cross3(f, [0.0, 0.0, 1.0]));
    let u = cross3(s, f);

    let view = [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot3(s, eye), -dot3(u, eye), dot3(f, eye), 1.0],
    ];

    // Scale-adaptive clip planes keep constant 2000:1 depth precision from micrometers to kilometers.
    let d = distance.max(1e-3);
    let near = (d * 0.015).max(1e-5);
    let far = (d * 30.0).max(near * 2000.0);
    let fy = 1.0 / (fov_y * 0.5).tan();
    let fx = fy / aspect.max(0.1);
    let nf = 1.0 / (near - far);

    let proj = [
        [fx, 0.0, 0.0, 0.0],
        [0.0, fy, 0.0, 0.0],
        [0.0, 0.0, far * nf, -1.0],
        [0.0, 0.0, near * far * nf, 0.0],
    ];

    mul_mat4(proj, view)
}
