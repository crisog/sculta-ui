use scultui_core::{build_view_proj, mul_mat4};

use crate::state::{AgentSlot, RenderMode};

use super::meshes::AgentGpuMesh;
use super::pipelines::ScenePipelines;
use super::targets::SlotTarget;
use super::{CameraUniforms, render_mode_id};

fn build_uniforms(
    agent: &AgentSlot,
    width: u32,
    height: u32,
    mode: RenderMode,
) -> (CameraUniforms, CameraUniforms) {
    let cam = agent.camera;
    let eye = cam.eye();
    let aspect = (width as f32) / (height as f32).max(1.0);
    let vp = build_view_proj(
        eye,
        cam.target,
        cam.fov_deg.to_radians(),
        aspect,
        cam.distance,
    );
    let mode_flags = [render_mode_id(mode), 0, 0, 0];

    let mesh_uniforms = CameraUniforms {
        view_proj: vp,
        eye: [eye[0], eye[1], eye[2], 1.0],
        mode_flags,
    };

    // Position and scale the floor grid cleanly under the model's base plane.
    let bmin = agent.mesh.bounds_min;
    let bmax = agent.mesh.bounds_max;
    let gcx = 0.5 * (bmin[0] + bmax[0]);
    let gcy = 0.5 * (bmin[1] + bmax[1]);
    let gcz = if agent.mesh.total_tris > 0 {
        bmin[2]
    } else {
        0.0
    };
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
        mode_flags,
    };

    (mesh_uniforms, grid_uniforms)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_slot_scene(
    encoder: &mut wgpu::CommandEncoder,
    queue: &wgpu::Queue,
    pipelines: &ScenePipelines,
    target: &SlotTarget,
    grid: (&wgpu::Buffer, u32),
    agent: &AgentSlot,
    mesh: &AgentGpuMesh,
    render_mode: RenderMode,
    show_grid: bool,
) {
    let (uniforms, grid_uniforms) = build_uniforms(agent, target.width, target.height, render_mode);
    queue.write_buffer(&target.cam_buf, 0, bytemuck::bytes_of(&uniforms));
    queue.write_buffer(&target.grid_cam_buf, 0, bytemuck::bytes_of(&grid_uniforms));

    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("sculta-tile-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &target.msaa_color,
            depth_slice: None,
            resolve_target: Some(&target.resolve_color),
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
            view: &target.depth,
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
    pass.set_pipeline(&pipelines.backdrop);
    pass.draw(0..3, 0..1);

    // 2. Scale-adaptive ground grid + Z-up axes
    let (grid_buf, grid_count) = grid;
    if show_grid && grid_count > 0 {
        pass.set_pipeline(&pipelines.line);
        pass.set_bind_group(0, &target.grid_cam_group, &[]);
        pass.set_vertex_buffer(0, grid_buf.slice(..));
        pass.draw(0..grid_count, 0..1);
    }

    // 3. Agent 3D mesh + feature/wire edges
    if let Some(vb) = &mesh.solid_buf
        && mesh.solid_count > 0
    {
        let pipe = match render_mode {
            RenderMode::Shaded | RenderMode::ShadedEdges => &pipelines.solid,
            RenderMode::Wireframe | RenderMode::XRay => &pipelines.xray,
        };
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &target.cam_group, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.draw(0..mesh.solid_count, 0..1);
    }

    match render_mode {
        RenderMode::ShadedEdges | RenderMode::XRay => {
            if let Some(fb) = &mesh.feature_buf
                && mesh.feature_count > 0
            {
                pass.set_pipeline(&pipelines.line);
                pass.set_bind_group(0, &target.cam_group, &[]);
                pass.set_vertex_buffer(0, fb.slice(..));
                pass.draw(0..mesh.feature_count, 0..1);
            }
        }
        RenderMode::Wireframe => {
            if let Some(wb) = &mesh.wire_buf
                && mesh.wire_count > 0
            {
                pass.set_pipeline(&pipelines.line);
                pass.set_bind_group(0, &target.cam_group, &[]);
                pass.set_vertex_buffer(0, wb.slice(..));
                pass.draw(0..mesh.wire_count, 0..1);
            }
        }
        RenderMode::Shaded => {}
    }
}
