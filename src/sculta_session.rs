use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

use rune::Waker;
use sculta_core::{LintOptions, LintSeverity, MeshInvariants, PolyMesh, Scene};
use sculta_lang::{Dialect, eval_script_typed};
use serde::Deserialize;
use serde_json::Value;

use crate::state::{
    AgentStatus, LineVertex, MeshBundle, RecordedFrame, Vertex3D, WatchConfig, WatcherEvent,
};

/// Stateful in-process Sculta scene replay engine (one per watched headless agent).
pub struct SessionReplay {
    scene: Scene,
    step_count: usize,
    last_mesh: Option<(u64, Arc<MeshBundle>)>,
}

impl SessionReplay {
    pub fn new() -> Self {
        Self {
            scene: Scene::new(),
            step_count: 0,
            last_mesh: None,
        }
    }

    fn current_mesh(&mut self) -> Arc<MeshBundle> {
        let rev = self.scene.revision();
        if let Some((cached_rev, ref bundle)) = self.last_mesh
            && cached_rev == rev
        {
            return Arc::clone(bundle);
        }
        let bundle = Arc::new(extract_mesh_bundle(&self.scene));
        self.last_mesh = Some((rev, Arc::clone(&bundle)));
        bundle
    }

    /// Replay one flushed JSONL line written by `sculta-mcp --log <path>`.
    pub fn apply_mcp_journal_line(&mut self, line: &str) -> Option<RecordedFrame> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let rec: McpJournalRecord = serde_json::from_str(trimmed).ok()?;
        self.step_count += 1;

        let t0 = Instant::now();
        let mut ok = rec.ok;
        let label = match rec.tool.as_str() {
            "eval" => {
                let code = rec.args.get("code").and_then(Value::as_str).unwrap_or("");
                let strict = rec
                    .args
                    .get("strict")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let prev = self.scene.strict_manifold;
                self.scene.strict_manifold = strict;
                let eval_ok = eval_script_typed(&mut self.scene, Dialect::Pipe, code).is_ok();
                self.scene.strict_manifold = prev;
                ok = eval_ok && rec.ok;
                infer_label(code, ok)
            }
            "tx" => {
                let action = rec
                    .args
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or("undo");
                let tag = rec.args.get("tag").and_then(Value::as_str);
                match action {
                    "checkpoint" => self.scene.checkpoint(tag.unwrap_or("default")),
                    "rollback" => {
                        let res = match tag {
                            Some(t) => self.scene.rollback(t),
                            None => self.scene.rollback_latest().map(|_| ()),
                        };
                        ok = res.is_ok() && rec.ok;
                    }
                    "undo" => {
                        ok = self.scene.undo().is_ok() && rec.ok;
                    }
                    "reset" => {
                        self.scene = Scene::new();
                        self.last_mesh = None;
                    }
                    _ => {}
                }
                match (action, tag) {
                    ("checkpoint", Some(t)) => format!("Checkpoint '{t}'"),
                    ("rollback", Some(t)) => format!("Rollback '{t}'"),
                    ("undo", _) => "Undo mutation".to_string(),
                    ("reset", _) => "Reset scene".to_string(),
                    _ => format!("tx {action}"),
                }
            }
            "export" => {
                let suffix = compact_export_targets(&rec.args);
                if suffix.is_empty() {
                    "Exported model".to_string()
                } else {
                    format!("Exported {suffix}")
                }
            }
            "inspect" => "Inspected geometry".to_string(),
            other => other.to_string(),
        };

        let elapsed_ms = if rec.ms > 0.0 {
            rec.ms
        } else {
            t0.elapsed().as_secs_f64() * 1000.0
        };
        let status = if !ok {
            AgentStatus::Retrying
        } else if rec.tool == "export" {
            AgentStatus::Done
        } else {
            AgentStatus::Working
        };

        let mesh = self.current_mesh();
        Some(RecordedFrame {
            rev: self.scene.revision(),
            step_label: label,
            elapsed_ms,
            status,
            mesh,
        })
    }

    /// Evaluate a standalone `.sculta` script file saved by a CLI agent.
    pub fn eval_script_file(&mut self, src: &str) -> RecordedFrame {
        self.step_count += 1;
        self.scene = Scene::new();
        self.last_mesh = None;
        let t0 = Instant::now();
        let ok = eval_script_typed(&mut self.scene, Dialect::Pipe, src).is_ok();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let mesh = self.current_mesh();
        RecordedFrame {
            rev: self.step_count as u64,
            step_label: infer_label(src, ok),
            elapsed_ms: ms,
            status: if ok {
                AgentStatus::Working
            } else {
                AgentStatus::Retrying
            },
            mesh,
        }
    }
}

#[derive(Deserialize)]
struct McpJournalRecord {
    #[serde(default)]
    tool: String,
    #[serde(default)]
    ms: f64,
    #[serde(default = "default_true")]
    ok: bool,
    #[serde(default)]
    args: Value,
}

fn default_true() -> bool {
    true
}

fn compact_export_targets(args: &Value) -> String {
    if let Some(arr) = args.get("paths").and_then(Value::as_array) {
        let names: Vec<&str> = arr
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|p| Path::new(p).extension().and_then(|e| e.to_str()))
            .collect();
        if !names.is_empty() {
            return names.join(" + ").to_uppercase();
        }
    }
    if let Some(p) = args.get("path").and_then(Value::as_str)
        && let Some(ext) = Path::new(p).extension().and_then(|e| e.to_str())
    {
        return ext.to_uppercase();
    }
    String::new()
}

fn infer_label(code: &str, ok: bool) -> String {
    for line in code.lines() {
        let t = line.trim();
        if let Some(comment) = t.strip_prefix('#') {
            let c = comment.trim();
            if !c.is_empty() {
                return truncate_str(c, 30);
            }
        }
    }
    let mut names = Vec::new();
    for line in code.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with('|') {
            continue;
        }
        if let Some((lhs, _)) = t.split_once('=') {
            let var = lhs.trim();
            if !var.is_empty() && !var.contains(' ') && !var.starts_with('_') {
                names.push(var);
            }
        }
    }
    if !names.is_empty() {
        let joined = names.join(", ");
        return truncate_str(&format!("Built {joined}"), 30);
    }
    if ok {
        "Updated geometry".to_string()
    } else {
        "Strict rollback · retrying".to_string()
    }
}

fn truncate_str(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{}...", out.trim_end())
    } else {
        out
    }
}

/// Converts a watched filename like `agent-01_planetary-gearbox.jsonl` into
/// `(display_name, source_tag)`.
pub fn derive_agent_labels(path: &Path) -> (String, String) {
    let raw_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("agent");

    // If named `session.jsonl` inside a subdirectory, use the parent folder name.
    let base = if raw_stem.eq_ignore_ascii_case("session") || raw_stem.eq_ignore_ascii_case("mcp") {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or(raw_stem)
    } else {
        raw_stem
    };

    let pretty = base
        .replace(['_', '-'], " ")
        .split_whitespace()
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), cs.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    let display = if pretty.is_empty() {
        "Agent".to_string()
    } else {
        truncate_str(&pretty, 24)
    };
    let tag = truncate_str(base, 18);
    (display, tag)
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn extract_mesh_bundle(scene: &Scene) -> MeshBundle {
    let mut solid_verts = Vec::new();
    let mut feature_lines = Vec::new();
    let mut wire_lines = Vec::new();

    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut total_tris = 0usize;
    let mut part_count = 0usize;
    let mut watertight_count = 0usize;

    for node in scene.placed_nodes() {
        part_count += 1;
        let world = node.world_mesh();
        let inv = MeshInvariants::compute(&world);
        if inv.watertight {
            watertight_count += 1;
        }
        append_mesh_geometry(
            &world,
            &mut solid_verts,
            &mut feature_lines,
            &mut wire_lines,
            &mut bmin,
            &mut bmax,
            &mut total_tris,
        );
    }

    if !bmin[0].is_finite() {
        bmin = [-0.1, -0.1, 0.0];
        bmax = [0.1, 0.1, 0.1];
    }

    let lint = scene.lint(LintOptions::default());
    let lint_warnings = lint
        .findings
        .iter()
        .filter(|f| f.severity == LintSeverity::Warn)
        .count();

    MeshBundle {
        solid_verts,
        feature_lines,
        wire_lines,
        bounds_min: bmin,
        bounds_max: bmax,
        total_tris,
        part_count,
        watertight_count,
        lint_warnings,
    }
}

fn append_mesh_geometry(
    mesh: &PolyMesh,
    solid_verts: &mut Vec<Vertex3D>,
    feature_lines: &mut Vec<LineVertex>,
    wire_lines: &mut Vec<LineVertex>,
    bmin: &mut [f32; 3],
    bmax: &mut [f32; 3],
    total_tris: &mut usize,
) {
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
        let mat = mesh.materials.get(face.mat_id as usize);
        let (srgb, metallic, roughness, emissive) = match mat {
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
            *total_tris += 1;
            for ci in tri {
                let vi = face.verts[ci];
                let p = mesh.verts[vi];
                let pos = [p.x as f32, p.y as f32, p.z as f32];
                for axis in 0..3 {
                    bmin[axis] = bmin[axis].min(pos[axis]);
                    bmax[axis] = bmax[axis].max(pos[axis]);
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
                solid_verts.push(Vertex3D {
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

        wire_lines.push(LineVertex {
            pos: va,
            color: wire_col,
        });
        wire_lines.push(LineVertex {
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
            feature_lines.push(LineVertex {
                pos: va,
                color: feature_col,
            });
            feature_lines.push(LineVertex {
                pos: vb,
                color: feature_col,
            });
        }
    }
}

struct TrackedFile {
    replay: SessionReplay,
    offset: u64,
    last_mtime: Option<SystemTime>,
    last_content: String,
    is_jsonl: bool,
}

fn is_session_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("jsonl" | "sculta")
    )
}

/// Discovers `.jsonl` and `.sculta` session files in `dir` (top level + 1 level nested).
fn scan_session_dir(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if is_session_file(&path) {
            found.push(path);
        } else if path.is_dir()
            && !path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with('.'))
            && let Ok(sub) = std::fs::read_dir(&path)
        {
            for sub_entry in sub.filter_map(Result::ok) {
                let sp = sub_entry.path();
                if is_session_file(&sp) {
                    found.push(sp);
                }
            }
        }
    }
    found.sort();
    found
}

/// Spawns the background watcher thread for `WatchConfig` and wakes Rune on every change.
pub fn spawn_watcher(config: WatchConfig, tx: mpsc::Sender<WatcherEvent>, waker: Waker) {
    if let WatchConfig::Directory(ref dir) = config {
        let _ = std::fs::create_dir_all(dir);
    }

    std::thread::spawn(move || {
        let mut tracked: HashMap<PathBuf, TrackedFile> = HashMap::new();

        loop {
            let candidates: Vec<PathBuf> = match &config {
                WatchConfig::Directory(dir) => scan_session_dir(dir),
                WatchConfig::Files(files) => files.iter().filter(|p| p.exists()).cloned().collect(),
            };

            let present: HashSet<PathBuf> = candidates.iter().cloned().collect();
            let mut woke = false;

            // Remove agents whose session files were deleted.
            let removed: Vec<PathBuf> = tracked
                .keys()
                .filter(|p| !present.contains(*p))
                .cloned()
                .collect();
            for path in removed {
                tracked.remove(&path);
                let _ = tx.send(WatcherEvent::Removed {
                    agent_id: path.to_string_lossy().to_string(),
                });
                woke = true;
            }

            for path in candidates {
                let agent_id = path.to_string_lossy().to_string();
                let (display_name, source_tag) = derive_agent_labels(&path);
                let is_jsonl = !path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("sculta"));

                let is_new = !tracked.contains_key(&path);
                let entry = tracked.entry(path.clone()).or_insert_with(|| TrackedFile {
                    replay: SessionReplay::new(),
                    offset: 0,
                    last_mtime: None,
                    last_content: String::new(),
                    is_jsonl,
                });

                if is_new {
                    let _ = tx.send(WatcherEvent::Online {
                        agent_id: agent_id.clone(),
                        display_name: display_name.clone(),
                        source_tag: source_tag.clone(),
                    });
                    woke = true;
                }

                if entry.is_jsonl {
                    if let Ok(mut file) = File::open(&path) {
                        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
                        if len < entry.offset {
                            // Journal truncated (agent started a fresh session).
                            entry.offset = 0;
                            entry.replay = SessionReplay::new();
                            let _ = tx.send(WatcherEvent::Reset {
                                agent_id: agent_id.clone(),
                            });
                            woke = true;
                        }
                        if len > entry.offset && file.seek(SeekFrom::Start(entry.offset)).is_ok() {
                            let mut reader = BufReader::new(file);
                            let mut line = String::new();
                            loop {
                                line.clear();
                                match reader.read_line(&mut line) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        if !line.ends_with('\n') {
                                            break;
                                        }
                                        entry.offset += n as u64;
                                        if let Some(frame) =
                                            entry.replay.apply_mcp_journal_line(&line)
                                        {
                                            let _ = tx.send(WatcherEvent::Frame {
                                                agent_id: agent_id.clone(),
                                                display_name: display_name.clone(),
                                                source_tag: source_tag.clone(),
                                                frame,
                                            });
                                            woke = true;
                                        }
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                    }
                } else if let Ok(meta) = std::fs::metadata(&path) {
                    let mtime = meta.modified().ok();
                    if (mtime != entry.last_mtime || entry.last_mtime.is_none())
                        && let Ok(content) = std::fs::read_to_string(&path)
                        && !content.trim().is_empty()
                        && (content != entry.last_content || entry.last_mtime.is_none())
                    {
                        entry.last_mtime = mtime;
                        entry.last_content = content.clone();
                        let frame = entry.replay.eval_script_file(&content);
                        let _ = tx.send(WatcherEvent::Frame {
                            agent_id,
                            display_name,
                            source_tag,
                            frame,
                        });
                        woke = true;
                    }
                }
            }

            if woke {
                waker();
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_mcp_eval_error_and_export() {
        let mut replay = SessionReplay::new();
        let l1 = r##"{"rec":"r1","tool":"eval","rev":1,"ms":2.1,"ok":true,"args":{"code":"# Base block\nbase = box(0.2, 0.1, 0.02, z0=0) | mat(\"slate\", color=(0.2,0.3,0.4), metallic=0.6, roughness=0.3)","strict":true}}"##;
        let f1 = replay.apply_mcp_journal_line(l1).expect("r1 parsed");
        assert_eq!(f1.status, AgentStatus::Working);
        assert_eq!(f1.step_label, "Base block");
        assert_eq!(f1.mesh.part_count, 1);
        assert!(f1.mesh.total_tris >= 12);

        let l2 = r#"{"rec":"r2","tool":"eval","rev":1,"ms":0.2,"ok":false,"args":{"code":"bad = cyl(-1, 1)","strict":true}}"#;
        let f2 = replay.apply_mcp_journal_line(l2).expect("r2 parsed");
        assert_eq!(f2.status, AgentStatus::Retrying);
        assert_eq!(f2.mesh.part_count, 1, "transactional rollback keeps base");

        let l3 = r#"{"rec":"r3","tool":"export","rev":1,"ms":1.5,"ok":true,"args":{"paths":["out/part.glb","out/part.step"]}}"#;
        let f3 = replay.apply_mcp_journal_line(l3).expect("r3 parsed");
        assert_eq!(f3.status, AgentStatus::Done);
        assert_eq!(f3.step_label, "Exported GLB + STEP");
    }

    #[test]
    fn derives_clean_agent_labels() {
        let (disp, tag) = derive_agent_labels(Path::new("/tmp/sessions/turbine-impeller.jsonl"));
        assert_eq!(disp, "Turbine Impeller");
        assert_eq!(tag, "turbine-impeller");

        let (disp2, tag2) = derive_agent_labels(Path::new("/tmp/sessions/agent_04/session.jsonl"));
        assert_eq!(disp2, "Agent 04");
        assert_eq!(tag2, "agent_04");
    }
}
