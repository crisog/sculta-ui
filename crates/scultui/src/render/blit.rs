use std::collections::HashMap;

use super::pipelines::BLIT_WGSL;

pub(crate) struct BlitPlacement {
    pub format: wgpu::TextureFormat,
    pub rect: [f32; 4],
    pub origin: [f32; 2],
    pub viewport: [u32; 2],
    pub srgb_blend: bool,
}

pub(crate) struct BlitRenderer {
    layout: wgpu::BindGroupLayout,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    pipes: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

impl BlitRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sculta-blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sculta-blit-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            layout,
            module,
            sampler,
            pipes: HashMap::new(),
        }
    }

    pub fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }

    fn pipeline(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        let module = &self.module;
        let blit_layout = &self.layout;
        self.pipes.entry(format).or_insert_with(|| {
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

    pub fn draw_site(
        &mut self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        placement: &BlitPlacement,
        blit_group: &wgpu::BindGroup,
    ) {
        let [x, y, w, h] = placement.rect;
        let place = [
            x - placement.origin[0],
            y - placement.origin[1],
            w,
            h,
            placement.viewport[0] as f32,
            placement.viewport[1] as f32,
            if placement.srgb_blend { 1.0 } else { 0.0 },
            0.0,
        ];
        let pipe = self.pipeline(device, placement.format);
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, blit_group, &[]);
        pass.set_immediates(0, bytemuck::cast_slice(&place));
        pass.draw(0..4, 0..1);
    }
}
