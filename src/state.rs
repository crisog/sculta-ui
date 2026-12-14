use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use bytemuck::{Pod, Zeroable};

const MAX_AGENT_HISTORY: usize = 128;

fn next_mesh_version() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RenderMode {
    Shaded,
    #[default]
    ShadedEdges,
    Wireframe,
    XRay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraPreset {
    Iso,
    Front,
    Right,
    Top,
}

#[derive(Clone, Copy, Debug)]
pub struct CameraState {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub fov_deg: f32,
    pub scene_radius: f32,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            yaw: -0.74,
            pitch: 0.44,
            distance: 0.45,
            target: [0.0, 0.0, 0.03],
            fov_deg: 36.0,
            scene_radius: 0.18,
        }
    }
}

impl CameraState {
    pub fn eye(&self) -> [f32; 3] {
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        let cy = self.yaw.cos();
        let sy = self.yaw.sin();
        [
            self.target[0] + self.distance * cp * cy,
            self.target[1] + self.distance * cp * sy,
            self.target[2] + self.distance * sp,
        ]
    }

    pub fn orbit_from(&mut self, origin: CameraState, dx: f32, dy: f32) {
        self.yaw = origin.yaw - dx * 0.0085;
        self.pitch = (origin.pitch + dy * 0.0085).clamp(-1.50, 1.50);
    }

    pub fn pan_from(&mut self, origin: CameraState, dx: f32, dy: f32) {
        let right = [-origin.yaw.sin(), origin.yaw.cos(), 0.0_f32];
        let forward = [
            -origin.pitch.cos() * origin.yaw.cos(),
            -origin.pitch.cos() * origin.yaw.sin(),
            -origin.pitch.sin(),
        ];
        let up = [
            right[1] * forward[2] - right[2] * forward[1],
            right[2] * forward[0] - right[0] * forward[2],
            right[0] * forward[1] - right[1] * forward[0],
        ];
        let scale = origin.distance * 0.0018;
        self.target = [
            origin.target[0] - right[0] * dx * scale + up[0] * dy * scale,
            origin.target[1] - right[1] * dx * scale + up[1] * dy * scale,
            origin.target[2] - right[2] * dx * scale + up[2] * dy * scale,
        ];
    }

    pub fn zoom_by(&mut self, factor: f32) {
        let r = self.scene_radius.max(1e-4);
        let min_d = r * 0.25;
        let max_d = r * 45.0;
        self.distance = (self.distance * factor).clamp(min_d, max_d);
    }

    pub fn apply_preset(&mut self, preset: CameraPreset) {
        match preset {
            CameraPreset::Iso => {
                self.yaw = -0.74;
                self.pitch = 0.44;
            }
            CameraPreset::Front => {
                self.yaw = -std::f32::consts::FRAC_PI_2;
                self.pitch = 0.02;
            }
            CameraPreset::Right => {
                self.yaw = 0.0;
                self.pitch = 0.02;
            }
            CameraPreset::Top => {
                self.yaw = -std::f32::consts::FRAC_PI_2;
                self.pitch = 1.48;
            }
        }
    }

    /// Scale- and aspect-invariant AABB framing for any unit (`um`..`km`) or world offset.
    pub fn fit_bounds(&mut self, min: [f32; 3], max: [f32; 3], aspect: f32, fill_ratio: f32) {
        let cx = 0.5 * (min[0] + max[0]);
        let cy = 0.5 * (min[1] + max[1]);
        let cz = 0.5 * (min[2] + max[2]);
        let hx = (0.5 * (max[0] - min[0])).max(1e-4);
        let hy = (0.5 * (max[1] - min[1])).max(1e-4);
        let hz = (0.5 * (max[2] - min[2])).max(1e-4);
        let radius = (hx * hx + hy * hy + hz * hz).sqrt().max(1e-4);

        // Project the XY rotational cylinder onto the camera's pitch plane so framing is
        // invariant across all yaw angles (including Front/Top presets and turntable spin).
        let cp = self.pitch.cos().abs();
        let sp = self.pitch.sin().abs();
        let r_xy = hx.hypot(hy);
        let proj_x = r_xy;
        let proj_y = sp * r_xy + cp * hz;
        let proj_z = cp * r_xy + sp * hz;

        let tan_y = (self.fov_deg.to_radians() * 0.5).tan().max(0.1);
        let tan_x = tan_y * aspect.clamp(0.35, 3.5);
        let fill = fill_ratio.clamp(0.45, 0.90);

        let dist_y = proj_y / (tan_y * fill) + proj_z * 0.75;
        let dist_x = proj_x / (tan_x * fill) + proj_z * 0.75;

        self.target = [cx, cy, cz];
        self.scene_radius = radius;
        self.distance = dist_x.max(dist_y).max(radius * 1.25);
    }

    /// Exponentially damp `self` toward `goal`, returning `true` while still moving.
    pub fn damp_toward(&mut self, goal: CameraState, dt: f32) -> bool {
        let alpha = 1.0 - (-10.0 * dt.clamp(0.0, 0.1)).exp();
        let eps = (goal.scene_radius.max(self.scene_radius) * 1e-4).max(1e-5);
        let mut moving = false;

        let mut dyaw = goal.yaw - self.yaw;
        while dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU;
        }
        while dyaw < -std::f32::consts::PI {
            dyaw += std::f32::consts::TAU;
        }
        if dyaw.abs() > 1e-4 {
            self.yaw += dyaw * alpha;
            moving = true;
        } else {
            self.yaw = goal.yaw;
        }

        let dpitch = goal.pitch - self.pitch;
        if dpitch.abs() > 1e-4 {
            self.pitch += dpitch * alpha;
            moving = true;
        } else {
            self.pitch = goal.pitch;
        }

        let ddist = goal.distance - self.distance;
        if ddist.abs() > eps {
            self.distance += ddist * alpha;
            moving = true;
        } else {
            self.distance = goal.distance;
        }

        for i in 0..3 {
            let d = goal.target[i] - self.target[i];
            if d.abs() > eps {
                self.target[i] += d * alpha;
                moving = true;
            } else {
                self.target[i] = goal.target[i];
            }
        }
        self.scene_radius = goal.scene_radius;
        moving
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentStatus {
    Connecting,
    Working,
    Retrying,
    Done,
    Idle,
}

impl AgentStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Connecting => "ONLINE",
            Self::Working => "WORKING",
            Self::Retrying => "RETRY",
            Self::Done => "DONE",
            Self::Idle => "IDLE",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Connecting | Self::Working | Self::Retrying)
    }
}

/// One recorded snapshot for real session replay.
#[derive(Clone, Debug)]
pub struct RecordedFrame {
    pub rev: u64,
    pub step_label: String,
    pub elapsed_ms: f64,
    pub status: AgentStatus,
    pub mesh: Arc<MeshBundle>,
}

pub struct AgentSlot {
    pub id: String,
    pub display_name: String,
    pub source_tag: String,
    pub status: AgentStatus,
    pub rev: u64,
    pub step_label: String,
    pub last_ms: f64,
    pub mesh: Arc<MeshBundle>,
    pub mesh_version: u64,
    /// Rendered camera (smoothly damped toward `camera_goal`).
    pub camera: CameraState,
    /// Target camera updated on auto-fit, presets, or direct drag.
    pub camera_goal: CameraState,
    pub has_fitted: bool,
    pub last_aspect: f32,
    pub user_moved_cam: bool,
    pub last_event_t: f64,
    /// Recorded real session snapshots for `Replay` (bounded ring buffer).
    pub history: VecDeque<RecordedFrame>,
    /// When `Some(idx)`, currently playing back recorded frame `idx`.
    pub replay_cursor: Option<usize>,
    pub replay_next_t: Option<f64>,
}

impl AgentSlot {
    pub fn new(
        id: String,
        display_name: String,
        source_tag: String,
        slot_index: usize,
        now: f64,
    ) -> Self {
        let yaw = -0.74 + ((slot_index % 5) as f32 - 2.0) * 0.14;
        let cam = CameraState {
            yaw,
            pitch: 0.44,
            ..CameraState::default()
        };
        Self {
            id,
            display_name,
            source_tag,
            status: AgentStatus::Connecting,
            rev: 0,
            step_label: "Connected · awaiting geometry".to_string(),
            last_ms: 0.0,
            mesh: Arc::new(MeshBundle::default()),
            mesh_version: next_mesh_version(),
            camera: cam,
            camera_goal: cam,
            has_fitted: false,
            last_aspect: 1.0,
            user_moved_cam: false,
            last_event_t: now,
            history: VecDeque::new(),
            replay_cursor: None,
            replay_next_t: None,
        }
    }

    pub fn apply_frame(&mut self, frame: RecordedFrame, now: f64, is_expanded: bool) {
        if self.history.len() >= MAX_AGENT_HISTORY {
            self.history.pop_front();
            if let Some(cursor) = self.replay_cursor.as_mut() {
                *cursor = cursor.saturating_sub(1);
            }
        }
        self.history.push_back(frame.clone());
        // If not currently mid-replay, show the newest live frame immediately.
        if self.replay_cursor.is_none() {
            self.present_frame(&frame, is_expanded);
        }
        self.last_event_t = now;
    }

    pub fn present_frame(&mut self, frame: &RecordedFrame, is_expanded: bool) {
        self.rev = frame.rev;
        self.step_label = frame.step_label.clone();
        self.last_ms = frame.elapsed_ms;
        self.status = frame.status;

        let has_geo = frame.mesh.total_tris > 0;
        let bounds = (frame.mesh.bounds_min, frame.mesh.bounds_max);
        if !Arc::ptr_eq(&self.mesh, &frame.mesh) {
            self.mesh = Arc::clone(&frame.mesh);
            self.mesh_version = next_mesh_version();
        }

        if has_geo && !self.user_moved_cam {
            let fill = if is_expanded { 0.78 } else { 0.72 };
            self.camera_goal
                .fit_bounds(bounds.0, bounds.1, self.last_aspect, fill);
            if !self.has_fitted {
                self.camera = self.camera_goal;
                self.has_fitted = true;
            }
        }
    }

    pub fn reset_session(&mut self, now: f64) {
        self.history.clear();
        self.replay_cursor = None;
        self.replay_next_t = None;
        self.rev = 0;
        self.status = AgentStatus::Connecting;
        self.step_label = "Session restarted".to_string();
        self.mesh = Arc::new(MeshBundle::default());
        self.mesh_version = next_mesh_version();
        self.has_fitted = false;
        self.user_moved_cam = false;
        self.last_event_t = now;
    }

    pub fn fit_camera(&mut self, is_expanded: bool) {
        self.user_moved_cam = false;
        if self.mesh.total_tris > 0 {
            let fill = if is_expanded { 0.78 } else { 0.72 };
            self.camera_goal.fit_bounds(
                self.mesh.bounds_min,
                self.mesh.bounds_max,
                self.last_aspect,
                fill,
            );
        }
    }

    /// Re-fit automatically when a tile's aspect ratio changes (e.g. grid reflow or expand/collapse).
    pub fn sync_aspect(&mut self, aspect: f32, is_expanded: bool) {
        let aspect = aspect.clamp(0.35, 3.5);
        if (aspect - self.last_aspect).abs() > 0.04 {
            self.last_aspect = aspect;
            if self.mesh.total_tris > 0 && !self.user_moved_cam {
                let fill = if is_expanded { 0.78 } else { 0.72 };
                self.camera_goal.fit_bounds(
                    self.mesh.bounds_min,
                    self.mesh.bounds_max,
                    aspect,
                    fill,
                );
                if !self.has_fitted {
                    self.camera = self.camera_goal;
                    self.has_fitted = true;
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum WatcherEvent {
    Online {
        agent_id: String,
        display_name: String,
        source_tag: String,
    },
    Reset {
        agent_id: String,
    },
    Frame {
        agent_id: String,
        display_name: String,
        source_tag: String,
        frame: RecordedFrame,
    },
    Removed {
        agent_id: String,
    },
}

#[derive(Clone, Debug)]
pub enum WatchConfig {
    Directory(PathBuf),
    Files(Vec<PathBuf>),
}

impl WatchConfig {
    pub fn display_path(&self) -> String {
        match self {
            Self::Directory(p) => shorten_home(p),
            Self::Files(paths) if paths.len() == 1 => shorten_home(&paths[0]),
            Self::Files(paths) => format!("{} watched files", paths.len()),
        }
    }
}

fn shorten_home(path: &std::path::Path) -> String {
    if let Ok(home) = std::env::var("HOME")
        && let Ok(stripped) = path.strip_prefix(&home)
    {
        return format!("~/{}", stripped.display());
    }
    path.display().to_string()
}

pub struct AppState {
    pub watch: WatchConfig,
    pub agents: Vec<AgentSlot>,
    /// `None` = dynamic multi-agent wall; `Some(i)` = full-screen focus on agent `i`.
    pub expanded: Option<usize>,
    pub render_mode: RenderMode,
    pub show_grid: bool,
    pub turntable: bool,
    pub clock_secs: f64,
    pub drag_origin_cam: Option<CameraState>,
    pub drag_is_pan: bool,
    pub drag_is_primary: bool,
    pub tile_drag_idx: Option<usize>,
    pub tile_dragged: bool,
    pub rx: Option<mpsc::Receiver<WatcherEvent>>,
}

impl AppState {
    pub fn clear_drag(&mut self) {
        self.drag_origin_cam = None;
        self.drag_is_pan = false;
        self.drag_is_primary = false;
        self.tile_drag_idx = None;
        self.tile_dragged = false;
    }

    pub fn expand(&mut self, idx: usize) {
        if idx < self.agents.len() {
            self.clear_drag();
            self.expanded = Some(idx);
            if !self.agents[idx].user_moved_cam {
                self.agents[idx].fit_camera(true);
            }
        }
    }

    pub fn collapse(&mut self) {
        self.clear_drag();
        if let Some(idx) = self.expanded.take()
            && let Some(agent) = self.agents.get_mut(idx)
            && !agent.user_moved_cam
        {
            agent.fit_camera(false);
        }
    }

    pub fn expanded_agent(&self) -> Option<&AgentSlot> {
        self.expanded.and_then(|i| self.agents.get(i))
    }

    pub fn expanded_agent_mut(&mut self) -> Option<&mut AgentSlot> {
        self.expanded.and_then(|i| self.agents.get_mut(i))
    }

    pub fn has_replayable_history(&self) -> bool {
        self.agents.iter().any(|a| a.history.len() >= 2)
    }

    pub fn is_replaying(&self) -> bool {
        self.agents.iter().any(|a| a.replay_cursor.is_some())
    }

    pub fn start_replay(&mut self) {
        let expanded = self.expanded;
        for (i, agent) in self.agents.iter_mut().enumerate() {
            let Some(first) = agent.history.front().cloned() else {
                continue;
            };
            agent.present_frame(&first, expanded == Some(i));
            if agent.history.len() > 1 {
                agent.replay_cursor = Some(1);
                agent.replay_next_t = None;
            } else {
                agent.replay_cursor = None;
                agent.replay_next_t = None;
            }
        }
    }

    pub fn apply_watcher_event(&mut self, ev: WatcherEvent) {
        let now = self.clock_secs;
        match ev {
            WatcherEvent::Online {
                agent_id,
                display_name,
                source_tag,
            } => {
                if !self.agents.iter().any(|a| a.id == agent_id) {
                    let idx = self.agents.len();
                    self.agents.push(AgentSlot::new(
                        agent_id,
                        display_name,
                        source_tag,
                        idx,
                        now,
                    ));
                }
            }
            WatcherEvent::Reset { agent_id } => {
                if let Some(slot) = self.agents.iter_mut().find(|a| a.id == agent_id) {
                    slot.reset_session(now);
                }
            }
            WatcherEvent::Frame {
                agent_id,
                display_name,
                source_tag,
                frame,
            } => {
                if let Some(pos) = self.agents.iter().position(|a| a.id == agent_id) {
                    let is_exp = self.expanded == Some(pos);
                    self.agents[pos].apply_frame(frame, now, is_exp);
                } else {
                    let idx = self.agents.len();
                    let mut slot = AgentSlot::new(agent_id, display_name, source_tag, idx, now);
                    slot.apply_frame(frame, now, false);
                    self.agents.push(slot);
                }
            }
            WatcherEvent::Removed { agent_id } => {
                if let Some(pos) = self.agents.iter().position(|a| a.id == agent_id) {
                    self.clear_drag();
                    self.agents.remove(pos);
                    self.expanded = match self.expanded {
                        Some(exp) if exp == pos => None,
                        Some(exp) if exp > pos => Some(exp - 1),
                        other => other,
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_fits_any_unit_scale_and_offset() {
        // 165 cm standing figure (like Ivo/Mara in units("cm"))
        let mut cm_cam = CameraState::default();
        cm_cam.fit_bounds([-25.0, -20.0, 0.0], [25.0, 20.0, 165.0], 0.72, 0.72);
        assert!((cm_cam.target[2] - 82.5).abs() < 1e-3);
        assert!(cm_cam.distance > 250.0, "must not clamp cm models to 40.0");

        // 500 m off-origin architectural tower
        let mut big_cam = CameraState::default();
        big_cam.fit_bounds([100.0, -200.0, 10.0], [160.0, -140.0, 510.0], 1.5, 0.75);
        assert!((big_cam.target[0] - 130.0).abs() < 1e-3);
        assert!(big_cam.distance > 600.0);

        // 2 mm micro-fastener
        let mut micro_cam = CameraState::default();
        micro_cam.fit_bounds([-0.001, -0.001, 0.0], [0.001, 0.001, 0.004], 1.0, 0.75);
        assert!(micro_cam.distance > 0.003 && micro_cam.distance < 0.05);

        // Framing must be yaw-invariant (Top/Front presets sit at yaw = -FRAC_PI_2)
        let mut top_a = CameraState::default();
        top_a.apply_preset(CameraPreset::Top);
        top_a.fit_bounds([-50.0, -50.0, 0.0], [50.0, 50.0, 10.0], 1.5, 0.75);
        let mut top_b = top_a;
        top_b.yaw = 0.0;
        top_b.fit_bounds([-50.0, -50.0, 0.0], [50.0, 50.0, 10.0], 1.5, 0.75);
        assert!((top_a.distance - top_b.distance).abs() < 1e-4);
    }
}
