mod blit;
mod meshes;
mod pipelines;
mod scene;
mod targets;

use bytemuck::{Pod, Zeroable};
use rune::compose::{Compositor, DeviceKey, Frame};
use scultui_core::build_ground_grid;

use crate::slots::ViewSlot;
use crate::state::{AppState, LineVertex, RenderMode};

use self::blit::{BlitPlacement, BlitRenderer};
use self::meshes::MeshCache;
use self::pipelines::ScenePipelines;
use self::scene::draw_slot_scene;
use self::targets::SlotTargetCache;

pub(crate) const SAMPLE_COUNT: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct CameraUniforms {
    pub view_proj: [[f32; 4]; 4],
    pub eye: [f32; 4],
    /// `x = RenderMode id (0=Shaded, 1=ShadedEdges, 2=Wireframe, 3=XRay)`
    pub mode_flags: [u32; 4],
}

pub(crate) fn render_mode_id(mode: RenderMode) -> u32 {
    match mode {
        RenderMode::Shaded => 0,
        RenderMode::ShadedEdges => 1,
        RenderMode::Wireframe => 2,
        RenderMode::XRay => 3,
    }
}

struct GpuFleetRenderer {
    key: DeviceKey,
    pipelines: ScenePipelines,
    grid_buf: wgpu::Buffer,
    grid_count: u32,
    meshes: MeshCache,
    targets: SlotTargetCache,
    blit: BlitRenderer,
}

impl GpuFleetRenderer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, key: DeviceKey) -> Self {
        let pipelines = ScenePipelines::new(device);

        // Unit ground grid `[-1, 1]` scaled dynamically per-model to any unit or offset.
        let grid_verts = build_ground_grid(1.0, 14);
        let grid_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sculta-grid"),
            size: (grid_verts.len() * std::mem::size_of::<LineVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&grid_buf, 0, bytemuck::cast_slice(&grid_verts));

        Self {
            key,
            pipelines,
            grid_buf,
            grid_count: grid_verts.len() as u32,
            meshes: MeshCache::default(),
            targets: SlotTargetCache::default(),
            blit: BlitRenderer::new(device),
        }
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

        // Gather all visible effect slots and sync each agent's viewport aspect ratio.
        let visible_slots: Vec<(ViewSlot, u32, [f32; 4])> = f
            .effect_slots()
            .filter_map(|s| ViewSlot::from_mark(s.mark).map(|slot| (slot, s.mark, s.rect)))
            .collect();

        for &(slot, _, rect) in &visible_slots {
            if let Some(idx) = slot.resolve_agent_index(&f.rt.state.fleet) {
                let w = rect[2].max(64.0);
                let h = rect[3].max(64.0);
                f.rt.state.fleet.agents[idx].sync_aspect(w / h, slot.framing());
            }
        }

        // Advance turntable rotation & camera damping via the pure Fleet state machine.
        self.animating_flag = f.rt.state.fleet.tick_cameras(f.dt as f32);

        let render_mode = f.rt.state.fleet.render_mode;
        let show_grid = f.rt.state.fleet.show_grid;

        if let Some(gpu) = self.gpu.as_mut() {
            gpu.meshes.retain_agents(&f.rt.state.fleet.agents);
            gpu.targets
                .retain_marks(|mark| visible_slots.iter().any(|&(_, m, _)| m == mark));

            for (slot, mark, rect) in visible_slots {
                let Some(idx) = slot.resolve_agent_index(&f.rt.state.fleet) else {
                    continue;
                };
                let agent = &f.rt.state.fleet.agents[idx];
                let w = (rect[2].round() as u32).max(64);
                let h = (rect[3].round() as u32).max(64);
                let aspect = (w as f32) / (h as f32).max(1.0);

                let target = gpu.targets.ensure(
                    f.device,
                    mark,
                    w,
                    h,
                    &gpu.pipelines.cam_layout,
                    gpu.blit.bind_group_layout(),
                    gpu.blit.sampler(),
                );
                let mesh = gpu.meshes.ensure(
                    f.device,
                    f.queue,
                    &agent.id,
                    &agent.mesh,
                    agent.mesh_version,
                );

                draw_slot_scene(
                    f.encoder,
                    f.queue,
                    &gpu.pipelines,
                    target,
                    (&gpu.grid_buf, gpu.grid_count),
                    agent,
                    mesh,
                    aspect,
                    render_mode,
                    show_grid,
                );
            }
        }

        let (device, clear) = (f.device, f.rt.clear_color());
        f.prepare_ui();
        let mut gpu_ref = self.gpu.as_mut();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            let Some(gpu) = gpu_ref.as_deref_mut() else {
                return;
            };
            let Some(blit_group) = gpu.targets.blit_group(site.mark) else {
                return;
            };
            let placement = BlitPlacement {
                format: site.format,
                rect: site.instance.rect,
                origin: site.origin,
                viewport: site.size,
                srgb_blend: site.srgb_blend,
            };
            gpu.blit.draw_site(device, pass, &placement, blit_group);
        });
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
    }

    fn animating(&self) -> bool {
        self.animating_flag
    }
}
