use crate::state::{LineVertex, Vertex3D};

use super::SAMPLE_COUNT;

pub(crate) const BACKDROP_WGSL: &str = include_str!("../../shaders/backdrop.wgsl");
pub(crate) const MESH_WGSL: &str = include_str!("../../shaders/mesh.wgsl");
pub(crate) const LINE_WGSL: &str = include_str!("../../shaders/line.wgsl");
pub(crate) const BLIT_WGSL: &str = include_str!("../../shaders/blit.wgsl");

const MESH_VERTEX_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x3,
    2 => Float32x4,
    3 => Float32x4,
];

const LINE_VERTEX_ATTRS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x4,
];

pub(crate) struct ScenePipelines {
    pub cam_layout: wgpu::BindGroupLayout,
    pub backdrop: wgpu::RenderPipeline,
    pub solid: wgpu::RenderPipeline,
    pub xray: wgpu::RenderPipeline,
    pub line: wgpu::RenderPipeline,
}

impl ScenePipelines {
    pub fn new(device: &wgpu::Device) -> Self {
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

        let backdrop = create_backdrop_pipeline(device);
        let mesh_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sculta-mesh"),
            source: wgpu::ShaderSource::Wgsl(MESH_WGSL.into()),
        });
        let solid =
            create_mesh_pipeline(device, &scene_layout, &mesh_mod, "sculta-solid-pipe", true);
        let xray =
            create_mesh_pipeline(device, &scene_layout, &mesh_mod, "sculta-xray-pipe", false);
        let line = create_line_pipeline(device, &scene_layout);

        Self {
            cam_layout,
            backdrop,
            solid,
            xray,
            line,
        }
    }
}

fn msaa_state() -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: SAMPLE_COUNT,
        mask: !0,
        alpha_to_coverage_enabled: false,
    }
}

fn create_backdrop_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("sculta-backdrop"),
        source: wgpu::ShaderSource::Wgsl(BACKDROP_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sculta-backdrop-layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sculta-backdrop-pipe"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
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
        multisample: msaa_state(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_mesh_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    label: &str,
    depth_write: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex3D>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &MESH_VERTEX_ATTRS,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module,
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
            depth_write_enabled: Some(depth_write),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: msaa_state(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_line_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("sculta-lines"),
        source: wgpu::ShaderSource::Wgsl(LINE_WGSL.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sculta-line-pipe"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<LineVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &LINE_VERTEX_ATTRS,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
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
        multisample: msaa_state(),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, size_of};

    use super::*;
    use crate::render::CameraUniforms;

    #[test]
    fn all_wgsl_shaders_parse_validate_and_expose_vs_fs_entry_points() {
        let shaders = [
            (
                "backdrop.wgsl",
                BACKDROP_WGSL,
                naga::valid::Capabilities::empty(),
            ),
            ("mesh.wgsl", MESH_WGSL, naga::valid::Capabilities::empty()),
            ("line.wgsl", LINE_WGSL, naga::valid::Capabilities::empty()),
            (
                "blit.wgsl",
                BLIT_WGSL,
                naga::valid::Capabilities::IMMEDIATES,
            ),
        ];
        for (name, src, caps) in shaders {
            let module = naga::front::wgsl::parse_str(src)
                .unwrap_or_else(|e| panic!("{name} failed WGSL parse:\n{}", e.emit_to_string(src)));
            let mut validator =
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), caps);
            validator.validate(&module).unwrap_or_else(|e| {
                panic!("{name} failed naga validation:\n{}", e.emit_to_string(src))
            });

            let has_vs = module
                .entry_points
                .iter()
                .any(|ep| ep.name == "vs" && ep.stage == naga::ShaderStage::Vertex);
            let has_fs = module
                .entry_points
                .iter()
                .any(|ep| ep.name == "fs" && ep.stage == naga::ShaderStage::Fragment);
            assert!(has_vs, "{name} missing @vertex fn vs");
            assert!(has_fs, "{name} missing @fragment fn fs");
        }
    }

    #[test]
    fn host_vertex_and_uniform_layouts_match_wgsl_abi() {
        assert_eq!(size_of::<CameraUniforms>(), 96);
        assert_eq!(offset_of!(CameraUniforms, view_proj), 0);
        assert_eq!(offset_of!(CameraUniforms, eye), 64);
        assert_eq!(offset_of!(CameraUniforms, mode_flags), 80);

        assert_eq!(size_of::<Vertex3D>(), 56);
        assert_eq!(
            MESH_VERTEX_ATTRS[0].offset,
            offset_of!(Vertex3D, pos) as u64
        );
        assert_eq!(
            MESH_VERTEX_ATTRS[1].offset,
            offset_of!(Vertex3D, normal) as u64
        );
        assert_eq!(
            MESH_VERTEX_ATTRS[2].offset,
            offset_of!(Vertex3D, color) as u64
        );
        assert_eq!(
            MESH_VERTEX_ATTRS[3].offset,
            offset_of!(Vertex3D, pbr) as u64
        );

        assert_eq!(size_of::<LineVertex>(), 28);
        assert_eq!(
            LINE_VERTEX_ATTRS[0].offset,
            offset_of!(LineVertex, pos) as u64
        );
        assert_eq!(
            LINE_VERTEX_ATTRS[1].offset,
            offset_of!(LineVertex, color) as u64
        );
    }
}
