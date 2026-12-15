use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::camera::{CameraState, Framing, ORBIT_RAD_PER_PX, PITCH_LIMIT_RAD};
use crate::geometry::MeshBundle;

pub const MAX_AGENT_HISTORY: usize = 128;
/// Soft per-agent retained CPU mesh budget (~128 MiB) so dense meshes do not grow RAM unboundedly.
pub const MAX_HISTORY_BYTES: usize = 128 * 1024 * 1024;
const ORBIT_MOMENTUM_DECAY_RATE: f32 = 6.5;
const ORBIT_VEL_START_EPS: f32 = 0.15;
const ORBIT_VEL_STOP_EPS: f32 = 0.02;
const ORBIT_VEL_MAX_RAD_PER_SEC: f32 = 8.0;

pub fn next_mesh_version() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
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
            Self::Done => "EXPORTED",
            Self::Idle => "IDLE",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Connecting | Self::Working | Self::Retrying)
    }
}

/// Replay state machine for an agent's recorded session history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Playback {
    Live,
    /// Replay started outside a clock tick; armed with a real deadline on the next `tick(now)`.
    Pending {
        next_frame: usize,
        remaining: usize,
    },
    /// Advancing to `next_frame` at `deadline` seconds for `remaining` more frames.
    Scheduled {
        next_frame: usize,
        remaining: usize,
        deadline: f64,
    },
}

impl Playback {
    pub fn is_playing(self) -> bool {
        !matches!(self, Self::Live)
    }

    pub fn is_pending(self) -> bool {
        matches!(self, Self::Pending { .. })
    }

    fn shift_after_pop_front(&mut self) {
        match self {
            Self::Live => {}
            Self::Pending {
                next_frame,
                remaining,
            }
            | Self::Scheduled {
                next_frame,
                remaining,
                ..
            } => {
                if *next_frame > 0 {
                    *next_frame -= 1;
                } else {
                    *remaining = remaining.saturating_sub(1);
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct RecordedFrame {
    pub rev: u64,
    pub step_label: String,
    pub elapsed_ms: f64,
    pub status: AgentStatus,
    pub mesh: Arc<MeshBundle>,
}

#[derive(Clone, Debug)]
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
    pub camera: CameraState,
    pub camera_goal: CameraState,
    /// Post-release angular momentum `[yaw_rad_per_sec, pitch_rad_per_sec]`.
    pub orbit_vel: [f32; 2],
    pub has_fitted: bool,
    pub last_aspect: f32,
    pub user_moved_cam: bool,
    pub last_event_t: f64,
    pub history: VecDeque<RecordedFrame>,
    pub playback: Playback,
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
            orbit_vel: [0.0, 0.0],
            has_fitted: false,
            last_aspect: 1.0,
            user_moved_cam: false,
            last_event_t: now,
            history: VecDeque::new(),
            playback: Playback::Live,
        }
    }

    pub fn apply_frame(&mut self, frame: RecordedFrame, now: f64, framing: Framing) {
        self.history.push_back(frame.clone());
        self.evict_history_to_budget(MAX_AGENT_HISTORY, MAX_HISTORY_BYTES);
        if !self.playback.is_playing() {
            self.present_frame(&frame, framing);
        }
        self.last_event_t = now;
    }

    /// Deduplicated CPU vertex-buffer bytes retained across `self.history`.
    pub fn retained_history_bytes(&self) -> usize {
        let mut seen = HashSet::with_capacity(self.history.len());
        let mut total = 0usize;
        for frame in &self.history {
            let ptr = Arc::as_ptr(&frame.mesh) as usize;
            if seen.insert(ptr) {
                total += frame.mesh.estimated_bytes();
            }
        }
        total
    }

    pub(crate) fn evict_history_to_budget(&mut self, max_frames: usize, max_bytes: usize) {
        while self.history.len() > 1
            && (self.history.len() > max_frames || self.retained_history_bytes() > max_bytes)
        {
            self.history.pop_front();
            self.playback.shift_after_pop_front();
        }
    }

    pub fn present_frame(&mut self, frame: &RecordedFrame, framing: Framing) {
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
            self.camera_goal
                .fit_bounds(bounds.0, bounds.1, self.last_aspect, framing.fill());
            if !self.has_fitted {
                self.camera = self.camera_goal;
                self.has_fitted = true;
            }
        }
    }

    pub fn reset_session(&mut self, now: f64) {
        self.history.clear();
        self.playback = Playback::Live;
        self.rev = 0;
        self.last_ms = 0.0;
        self.status = AgentStatus::Connecting;
        self.step_label = "Session restarted".to_string();
        self.mesh = Arc::new(MeshBundle::default());
        self.mesh_version = next_mesh_version();
        self.orbit_vel = [0.0, 0.0];
        self.has_fitted = false;
        self.user_moved_cam = false;
        self.last_event_t = now;
    }

    pub fn fit_camera(&mut self, framing: Framing) {
        self.user_moved_cam = false;
        self.orbit_vel = [0.0, 0.0];
        if self.mesh.total_tris > 0 {
            self.camera_goal.fit_bounds(
                self.mesh.bounds_min,
                self.mesh.bounds_max,
                self.last_aspect,
                framing.fill(),
            );
        }
    }

    pub fn stop_orbit_momentum(&mut self) {
        self.orbit_vel = [0.0, 0.0];
    }

    /// Seeds angular momentum from pointer release velocity (logical points/sec).
    pub fn apply_orbit_release_velocity(&mut self, vel_px: [f32; 2]) {
        let yaw_v = (-vel_px[0] * ORBIT_RAD_PER_PX)
            .clamp(-ORBIT_VEL_MAX_RAD_PER_SEC, ORBIT_VEL_MAX_RAD_PER_SEC);
        let pitch_v = (vel_px[1] * ORBIT_RAD_PER_PX)
            .clamp(-ORBIT_VEL_MAX_RAD_PER_SEC, ORBIT_VEL_MAX_RAD_PER_SEC);
        if yaw_v.hypot(pitch_v) >= ORBIT_VEL_START_EPS {
            self.orbit_vel = [yaw_v, pitch_v];
        } else {
            self.orbit_vel = [0.0, 0.0];
        }
    }

    pub fn sync_aspect(&mut self, aspect: f32, framing: Framing) {
        let clamped = aspect.clamp(0.35, 3.5);
        if (self.last_aspect - clamped).abs() > 0.02 {
            self.last_aspect = clamped;
            if self.mesh.total_tris > 0 && !self.user_moved_cam {
                self.camera_goal.fit_bounds(
                    self.mesh.bounds_min,
                    self.mesh.bounds_max,
                    clamped,
                    framing.fill(),
                );
                if !self.has_fitted {
                    self.camera = self.camera_goal;
                    self.has_fitted = true;
                }
            }
        }
    }

    /// Advances turntable orbit, release momentum, zoom rebound, and camera damping for one frame.
    /// While `held` is true (pointer pressed or actively dragging), the camera stays frozen
    /// so turntable or inertia motion does not drift beneath the drag origin snapshot.
    /// Returns `true` if the camera moved and another animation frame is needed.
    pub fn tick_camera(&mut self, slot_idx: usize, dt: f32, turntable: bool, held: bool) -> bool {
        if held {
            return false;
        }
        let mut animating = false;
        if turntable && !self.user_moved_cam {
            let speed = 0.85 + ((slot_idx % 4) as f32) * 0.12;
            let step = dt * 0.36 * speed;
            self.camera_goal.yaw += step;
            self.camera.yaw += step;
            animating = true;
        } else if self.orbit_vel[0] != 0.0 || self.orbit_vel[1] != 0.0 {
            let dyaw = self.orbit_vel[0] * dt;
            let dpitch = self.orbit_vel[1] * dt;
            self.camera_goal.yaw += dyaw;
            self.camera.yaw += dyaw;
            let next_pitch =
                (self.camera_goal.pitch + dpitch).clamp(-PITCH_LIMIT_RAD, PITCH_LIMIT_RAD);
            if (next_pitch - self.camera_goal.pitch).abs() < 1e-6 {
                self.orbit_vel[1] = 0.0;
            }
            self.camera_goal.pitch = next_pitch;
            self.camera.pitch = next_pitch;

            let decay = (-ORBIT_MOMENTUM_DECAY_RATE * dt).exp();
            self.orbit_vel[0] *= decay;
            self.orbit_vel[1] *= decay;
            if self.orbit_vel[0].hypot(self.orbit_vel[1]) < ORBIT_VEL_STOP_EPS {
                self.orbit_vel = [0.0, 0.0];
            } else {
                animating = true;
            }
        }
        if self.camera_goal.settle_zoom_bounds(dt) {
            animating = true;
        }
        if self.camera.damp_toward(self.camera_goal, dt) {
            animating = true;
        }
        animating
    }
}

#[cfg(test)]
mod tests {
    use bytemuck::Zeroable;

    use crate::geometry::Vertex3D;

    use super::*;

    fn synthetic_frame(rev: u64, verts: usize) -> RecordedFrame {
        RecordedFrame {
            rev,
            step_label: format!("r{rev}"),
            elapsed_ms: 1.0,
            status: AgentStatus::Working,
            mesh: Arc::new(MeshBundle {
                solid_verts: vec![Vertex3D::zeroed(); verts],
                total_tris: verts / 3,
                ..MeshBundle::default()
            }),
        }
    }

    #[test]
    fn history_evicts_by_byte_budget_dedups_arcs_and_adjusts_cursor() {
        let mut slot = AgentSlot::new("a".into(), "A".into(), "a".into(), 0, 0.0);
        for r in 1..=5 {
            slot.history.push_back(synthetic_frame(r, 1_000));
        }
        let shared = slot.history.back().unwrap().clone();
        slot.history.push_back(shared);
        slot.playback = Playback::Scheduled {
            next_frame: 4,
            remaining: 2,
            deadline: 1.0,
        };

        slot.evict_history_to_budget(128, 120_000);
        assert_eq!(slot.history.len(), 3);
        assert_eq!(slot.history.front().unwrap().rev, 4);
        assert_eq!(
            slot.playback,
            Playback::Scheduled {
                next_frame: 1,
                remaining: 2,
                deadline: 1.0
            }
        );

        slot.evict_history_to_budget(128, 1);
        assert_eq!(slot.history.len(), 1);
    }
}
