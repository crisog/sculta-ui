use std::collections::HashMap;

use super::{CameraUniforms, SAMPLE_COUNT};

pub(crate) struct SlotTarget {
    pub width: u32,
    pub height: u32,
    pub cam_buf: wgpu::Buffer,
    pub cam_group: wgpu::BindGroup,
    pub grid_cam_buf: wgpu::Buffer,
    pub grid_cam_group: wgpu::BindGroup,
    pub msaa_color: wgpu::TextureView,
    pub resolve_color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    pub blit_group: wgpu::BindGroup,
}

impl SlotTarget {
    fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        cam_layout: &wgpu::BindGroupLayout,
        blit_layout: &wgpu::BindGroupLayout,
        blit_sampler: &wgpu::Sampler,
    ) -> Self {
        let (cam_buf, cam_group) = create_cam_uniform(device, cam_layout, "sculta-slot-cam");
        let (grid_cam_buf, grid_cam_group) =
            create_cam_uniform(device, cam_layout, "sculta-slot-grid-cam");

        let extent = wgpu::Extent3d {
            width,
            height,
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
            layout: blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolve_color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(blit_sampler),
                },
            ],
        });

        Self {
            width,
            height,
            cam_buf,
            cam_group,
            grid_cam_buf,
            grid_cam_group,
            msaa_color,
            resolve_color,
            depth,
            blit_group,
        }
    }
}

fn create_cam_uniform(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: std::mem::size_of::<CameraUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buf.as_entire_binding(),
        }],
    });
    (buf, group)
}

#[derive(Default)]
pub(crate) struct SlotTargetCache {
    slots: HashMap<u32, SlotTarget>,
}

impl SlotTargetCache {
    #[allow(clippy::too_many_arguments)]
    pub fn ensure(
        &mut self,
        device: &wgpu::Device,
        mark: u32,
        width: u32,
        height: u32,
        cam_layout: &wgpu::BindGroupLayout,
        blit_layout: &wgpu::BindGroupLayout,
        blit_sampler: &wgpu::Sampler,
    ) -> &SlotTarget {
        let w = width.clamp(64, 4096);
        let h = height.clamp(64, 4096);
        let needs_rebuild = self
            .slots
            .get(&mark)
            .is_none_or(|t| t.width != w || t.height != h);
        if needs_rebuild {
            let target = SlotTarget::new(device, w, h, cam_layout, blit_layout, blit_sampler);
            self.slots.insert(mark, target);
        }
        &self.slots[&mark]
    }

    pub fn retain_marks<F>(&mut self, mut keep: F)
    where
        F: FnMut(u32) -> bool,
    {
        self.slots.retain(|&mark, _| keep(mark));
    }

    pub fn blit_group(&self, mark: u32) -> Option<&wgpu::BindGroup> {
        self.slots.get(&mark).map(|t| &t.blit_group)
    }
}
