use std::collections::HashMap;
use std::mem::size_of;

use bytemuck::{Pod, Zeroable};
use sculta_core::{LintOptions, LintSeverity, MeshInvariants, PolyMesh, Scene};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex3D {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
    /// `[metallic, roughness, highlight, emissive]`
    pub pbr: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct MeshBundle {
    pub solid_verts: Vec<Vertex3D>,
    pub feature_lines: Vec<LineVertex>,
    pub wire_lines: Vec<LineVertex>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub total_tris: usize,
    pub part_count: usize,
    pub watertight_count: usize,
    pub lint_warnings: usize,
}

impl MeshBundle {
    /// Approximate heap bytes occupied by this mesh's CPU vertex buffers.
    pub fn estimated_bytes(&self) -> usize {
        self.solid_verts.len() * size_of::<Vertex3D>()
            + (self.feature_lines.len() + self.wire_lines.len()) * size_of::<LineVertex>()
    }
}

/// Incremental CPU vertex/line accumulator for Sculta polyhedral meshes.
pub struct MeshBuilder {
    solid_verts: Vec<Vertex3D>,
    feature_lines: Vec<LineVertex>,
    wire_lines: Vec<LineVertex>,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    total_tris: usize,
    part_count: usize,
    watertight_count: usize,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshBuilder {
    pub fn new() -> Self {
        Self {
            solid_verts: Vec::new(),
            feature_lines: Vec::new(),
            wire_lines: Vec::new(),
            bounds_min: [f32::INFINITY; 3],
            bounds_max: [f32::NEG_INFINITY; 3],
            total_tris: 0,
            part_count: 0,
            watertight_count: 0,
        }
    }

    pub fn append_mesh(&mut self, mesh: &PolyMesh) {
        self.part_count += 1;
        if MeshInvariants::compute(mesh).watertight {
            self.watertight_count += 1;
        }

        let (corner_normals, face_offsets) = mesh.compute_corner_normals_flat();
        let face_normals: Vec<[f32; 3]> = (0..mesh.faces.len())
            .map(|fi| {
                let n = mesh.face_normal(fi);
                [n.x as f32, n.y as f32, n.z as f32]
            })
            .collect();

        let mut edge_faces: HashMap<(usize, usize), Vec<[f32; 3]>> =
            HashMap::with_capacity(mesh.faces.len() * 2);

        for (fi, face) in mesh.faces.iter().enumerate() {
            let (srgb, metallic, roughness, emissive) =
                match mesh.materials.get(face.mat_id as usize) {
                    Some(m) => {
                        let em = (m.emissive[0] + m.emissive[1] + m.emissive[2]) / 3.0
                            * m.emissive_strength;
                        (m.color, m.metallic, m.roughness, em)
                    }
                    None => ([0.64, 0.69, 0.76, 1.0], 0.30, 0.44, 0.0),
                };
            let base_lin = [
                srgb_to_linear(srgb[0]),
                srgb_to_linear(srgb[1]),
                srgb_to_linear(srgb[2]),
                srgb[3],
            ];
            let offset = face_offsets[fi];
            for tri in mesh.triangulate_face_corners(fi) {
                self.total_tris += 1;
                for ci in tri {
                    let vi = face.verts[ci];
                    let p = mesh.verts[vi];
                    let pos = [p.x as f32, p.y as f32, p.z as f32];
                    for (axis, &coord) in pos.iter().enumerate() {
                        self.bounds_min[axis] = self.bounds_min[axis].min(coord);
                        self.bounds_max[axis] = self.bounds_max[axis].max(coord);
                    }
                    let cn = corner_normals
                        .get(offset + ci)
                        .copied()
                        .unwrap_or_else(|| mesh.face_normal(fi));
                    let normal = [cn.x as f32, cn.y as f32, cn.z as f32];
                    let col = if let Some(vc) = face.colors.get(ci) {
                        [
                            srgb_to_linear(vc[0]),
                            srgb_to_linear(vc[1]),
                            srgb_to_linear(vc[2]),
                            vc[3],
                        ]
                    } else {
                        base_lin
                    };
                    self.solid_verts.push(Vertex3D {
                        pos,
                        normal,
                        color: col,
                        pbr: [metallic, roughness, 0.0, emissive],
                    });
                }
            }

            let nv = face.verts.len();
            if nv >= 3 {
                let fn_vec = face_normals[fi];
                for k in 0..nv {
                    let a = face.verts[k];
                    let b = face.verts[(k + 1) % nv];
                    let key = if a < b { (a, b) } else { (b, a) };
                    edge_faces.entry(key).or_default().push(fn_vec);
                }
            }
        }

        let feature_col = [0.04, 0.06, 0.09, 0.72];
        let wire_col = [0.36, 0.78, 0.96, 0.85];

        for ((a, b), normals) in edge_faces {
            let pa = mesh.verts[a];
            let pb = mesh.verts[b];
            let va = [pa.x as f32, pa.y as f32, pa.z as f32];
            let vb = [pb.x as f32, pb.y as f32, pb.z as f32];

            self.wire_lines.push(LineVertex {
                pos: va,
                color: wire_col,
            });
            self.wire_lines.push(LineVertex {
                pos: vb,
                color: wire_col,
            });

            let is_feature = if normals.len() != 2 {
                true
            } else {
                let dot = normals[0][0] * normals[1][0]
                    + normals[0][1] * normals[1][1]
                    + normals[0][2] * normals[1][2];
                dot < 0.883
            };
            if is_feature {
                self.feature_lines.push(LineVertex {
                    pos: va,
                    color: feature_col,
                });
                self.feature_lines.push(LineVertex {
                    pos: vb,
                    color: feature_col,
                });
            }
        }
    }

    pub fn finish(mut self, lint_warnings: usize) -> MeshBundle {
        if !self.bounds_min[0].is_finite() {
            self.bounds_min = [-0.1, -0.1, 0.0];
            self.bounds_max = [0.1, 0.1, 0.1];
        }
        MeshBundle {
            solid_verts: self.solid_verts,
            feature_lines: self.feature_lines,
            wire_lines: self.wire_lines,
            bounds_min: self.bounds_min,
            bounds_max: self.bounds_max,
            total_tris: self.total_tris,
            part_count: self.part_count,
            watertight_count: self.watertight_count,
            lint_warnings,
        }
    }
}

pub fn extract_mesh_bundle(scene: &Scene) -> MeshBundle {
    let mut builder = MeshBuilder::new();
    for node in scene.placed_nodes() {
        let world = node.world_mesh();
        builder.append_mesh(&world);
    }
    let lint = scene.lint(LintOptions::default());
    let lint_warnings = lint
        .findings
        .iter()
        .filter(|f| f.severity == LintSeverity::Warn)
        .count();
    builder.finish(lint_warnings)
}

/// Generates a unit-scale Z-up reference floor grid on `[-half_extent, +half_extent]`.
pub fn build_ground_grid(half_extent: f32, divisions: i32) -> Vec<LineVertex> {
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

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use sculta_lang::{Dialect, eval_script_typed};

    use super::*;

    #[test]
    fn extracts_box_tris_edges_and_bounds() {
        let mut scene = Scene::new();
        eval_script_typed(&mut scene, Dialect::Pipe, "b = box(2, 4, 6)").unwrap();
        let bundle = extract_mesh_bundle(&scene);
        assert_eq!(bundle.part_count, 1);
        assert_eq!(bundle.watertight_count, 1);
        assert_eq!(bundle.total_tris, 12);
        assert_eq!(bundle.solid_verts.len(), 36);
        assert_eq!(bundle.feature_lines.len(), 24);
        assert_eq!(bundle.wire_lines.len(), 24);
        assert!(bundle.estimated_bytes() > 0);
        assert!((bundle.bounds_max[0] - bundle.bounds_min[0] - 2.0).abs() < 1e-3);
        assert!((bundle.bounds_max[1] - bundle.bounds_min[1] - 4.0).abs() < 1e-3);
        assert!((bundle.bounds_max[2] - bundle.bounds_min[2] - 6.0).abs() < 1e-3);
    }

    #[test]
    fn empty_scene_uses_finite_default_bounds() {
        let bundle = extract_mesh_bundle(&Scene::new());
        assert_eq!(bundle.part_count, 0);
        assert_eq!(bundle.total_tris, 0);
        assert!(bundle.bounds_min.iter().all(|v| v.is_finite()));
        assert!(bundle.bounds_max.iter().all(|v| v.is_finite()));
    }
}
