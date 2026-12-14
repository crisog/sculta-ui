use std::collections::HashMap;
use std::sync::Arc;

use crate::state::{AgentSlot, MeshBundle};

pub(crate) struct AgentGpuMesh {
    uploaded_version: u64,
    pub solid_buf: Option<wgpu::Buffer>,
    pub solid_count: u32,
    pub feature_buf: Option<wgpu::Buffer>,
    pub feature_count: u32,
    pub wire_buf: Option<wgpu::Buffer>,
    pub wire_count: u32,
}

#[derive(Default)]
pub(crate) struct MeshCache {
    meshes: HashMap<String, AgentGpuMesh>,
}

impl MeshCache {
    pub fn retain_agents(&mut self, agents: &[AgentSlot]) {
        self.meshes
            .retain(|id, _| agents.iter().any(|a| a.id == *id));
    }

    pub fn ensure(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        agent_id: &str,
        bundle: &Arc<MeshBundle>,
        version: u64,
    ) -> &AgentGpuMesh {
        let needs_upload = self
            .meshes
            .get(agent_id)
            .is_none_or(|m| m.uploaded_version != version);

        if needs_upload {
            let upload = |label: &str, bytes: &[u8]| -> Option<wgpu::Buffer> {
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
                solid_buf: upload("sculta-solid", bytemuck::cast_slice(&bundle.solid_verts)),
                solid_count: bundle.solid_verts.len() as u32,
                feature_buf: upload("sculta-feat", bytemuck::cast_slice(&bundle.feature_lines)),
                feature_count: bundle.feature_lines.len() as u32,
                wire_buf: upload("sculta-wire", bytemuck::cast_slice(&bundle.wire_lines)),
                wire_count: bundle.wire_lines.len() as u32,
            };
            self.meshes.insert(agent_id.to_string(), mesh);
        }

        &self.meshes[agent_id]
    }
}
