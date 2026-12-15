use crate::agent::{AgentSlot, AgentStatus, Playback};
use crate::camera::{CameraState, Framing, RenderMode};
use crate::command::Command;
use crate::watch::WatcherEvent;

const TILE_DRAG_THRESHOLD_PX: f32 = 8.0;
const IDLE_COOLING_SECS: f64 = 10.0;
const REPLAY_INITIAL_DELAY_SECS: f64 = 0.55;
const REPLAY_STAGGER_SECS: f64 = 0.08;
const REPLAY_STEP_SECS: f64 = 0.65;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragAction {
    Orbit,
    Pan,
}

/// Active pointer gesture tracked by stable `agent_id` so fleet removals cannot hijack a drag.
#[derive(Clone, Debug, Default)]
pub enum Gesture {
    #[default]
    Idle,
    Pressed {
        agent_id: String,
        origin: CameraState,
        action: DragAction,
        click_to_expand: bool,
    },
    Dragging {
        agent_id: String,
        origin: CameraState,
        action: DragAction,
    },
}

impl Gesture {
    pub fn owns_agent(&self, agent_id: &str) -> bool {
        matches!(
            self,
            Self::Pressed { agent_id: id, .. } | Self::Dragging { agent_id: id, .. }
                if id == agent_id
        )
    }
}

/// Result of advancing fleet timers (`Fleet::tick`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TickOutcome {
    pub changed: bool,
    /// Remaining delay in seconds until the next scheduled replay step or idle timeout, if any.
    pub next_wake_secs: Option<f64>,
}

/// Pure headless state of the watched Sculta agent wall.
pub struct Fleet {
    pub agents: Vec<AgentSlot>,
    pub expanded: Option<usize>,
    pub render_mode: RenderMode,
    pub show_grid: bool,
    pub turntable: bool,
    pub gesture: Gesture,
    pub clock_secs: f64,
}

impl Default for Fleet {
    fn default() -> Self {
        Self::new()
    }
}

impl Fleet {
    pub fn new() -> Self {
        Self {
            agents: Vec::new(),
            expanded: None,
            render_mode: RenderMode::ShadedEdges,
            show_grid: true,
            turntable: true,
            gesture: Gesture::Idle,
            clock_secs: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.agents.clear();
        self.expanded = None;
        self.gesture = Gesture::Idle;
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
        self.agents.iter().any(|a| a.playback.is_playing())
    }

    fn has_pending_replay(&self) -> bool {
        self.agents.iter().any(|a| a.playback.is_pending())
    }

    pub fn framing_for(&self, idx: usize) -> Framing {
        if self.expanded == Some(idx) {
            Framing::Focus
        } else {
            Framing::Tile
        }
    }

    /// Applies a UI/keyboard command. Returns `true` when the command was handled.
    pub fn apply_command(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::SetRenderMode(mode) => {
                self.render_mode = mode;
                true
            }
            Command::ToggleGrid => {
                self.show_grid = !self.show_grid;
                true
            }
            Command::ToggleOrbit => {
                self.turntable = !self.turntable;
                if self.turntable {
                    for a in &mut self.agents {
                        a.user_moved_cam = false;
                        a.stop_orbit_momentum();
                    }
                }
                true
            }
            Command::FitVisible => {
                if self.agents.is_empty() {
                    return false;
                }
                if let Some(a) = self.expanded_agent_mut() {
                    a.fit_camera(Framing::Focus);
                } else {
                    for a in &mut self.agents {
                        a.fit_camera(Framing::Tile);
                    }
                }
                true
            }
            Command::StartReplay => {
                if !self.has_replayable_history() {
                    return false;
                }
                let expanded = self.expanded;
                for (i, agent) in self.agents.iter_mut().enumerate() {
                    let Some(first) = agent.history.front().cloned() else {
                        continue;
                    };
                    let framing = if expanded == Some(i) {
                        Framing::Focus
                    } else {
                        Framing::Tile
                    };
                    agent.present_frame(&first, framing);
                    agent.playback = if agent.history.len() > 1 {
                        Playback::Pending {
                            next_frame: 1,
                            remaining: agent.history.len() - 1,
                        }
                    } else {
                        Playback::Live
                    };
                }
                true
            }
            Command::Expand(idx) => {
                if idx >= self.agents.len() {
                    return false;
                }
                let prev = self.expanded;
                self.gesture = Gesture::Idle;
                self.expanded = Some(idx);
                if let Some(prev_idx) = prev
                    && prev_idx != idx
                    && let Some(prev_agent) = self.agents.get_mut(prev_idx)
                    && !prev_agent.user_moved_cam
                {
                    prev_agent.fit_camera(Framing::Tile);
                }
                if !self.agents[idx].user_moved_cam {
                    self.agents[idx].fit_camera(Framing::Focus);
                }
                true
            }
            Command::Collapse => {
                if let Some(idx) = self.expanded.take() {
                    self.gesture = Gesture::Idle;
                    if let Some(agent) = self.agents.get_mut(idx)
                        && !agent.user_moved_cam
                    {
                        agent.fit_camera(Framing::Tile);
                    }
                    true
                } else {
                    false
                }
            }
            Command::FocusPrev => {
                if let Some(idx) = self.expanded
                    && !self.agents.is_empty()
                {
                    let prev = if idx == 0 {
                        self.agents.len() - 1
                    } else {
                        idx - 1
                    };
                    return self.apply_command(Command::Expand(prev));
                }
                false
            }
            Command::FocusNext => {
                if let Some(idx) = self.expanded
                    && !self.agents.is_empty()
                {
                    let next = idx.checked_add(1).map_or(0, |n| n % self.agents.len());
                    return self.apply_command(Command::Expand(next));
                }
                false
            }
            Command::ApplyPreset(preset) => {
                if let Some(agent) = self.expanded_agent_mut() {
                    agent.stop_orbit_momentum();
                    agent.camera_goal.apply_preset(preset);
                    self.turntable = false;
                    return true;
                }
                false
            }
        }
    }

    fn cancel_gesture_for(&mut self, agent_id: &str) {
        if self.gesture.owns_agent(agent_id) {
            self.gesture = Gesture::Idle;
        }
    }

    pub fn apply_watcher_event(&mut self, ev: WatcherEvent, now: f64) {
        self.clock_secs = now;
        match ev {
            WatcherEvent::Online {
                agent_id,
                display_name,
                source_tag,
            } => {
                if !self.agents.iter().any(|a| a.id == agent_id) {
                    let idx = self.agents.len();
                    self.agents
                        .push(AgentSlot::new(agent_id, display_name, source_tag, idx, now));
                }
            }
            WatcherEvent::Reset { agent_id } => {
                self.cancel_gesture_for(&agent_id);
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
                    let framing = self.framing_for(pos);
                    self.agents[pos].apply_frame(frame, now, framing);
                } else {
                    let idx = self.agents.len();
                    let mut slot = AgentSlot::new(agent_id, display_name, source_tag, idx, now);
                    slot.apply_frame(frame, now, Framing::Tile);
                    self.agents.push(slot);
                }
            }
            WatcherEvent::Removed { agent_id } => {
                if let Some(pos) = self.agents.iter().position(|a| a.id == agent_id) {
                    self.cancel_gesture_for(&agent_id);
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

    /// Advances scheduled session replays and idle-cooling timeouts using explicit time `now`.
    pub fn tick(&mut self, now: f64) -> TickOutcome {
        self.clock_secs = now;
        let mut changed = false;
        let mut earliest_deadline: Option<f64> = None;
        let mut record_deadline = |deadline: f64| {
            earliest_deadline = Some(match earliest_deadline {
                Some(prev) => prev.min(deadline),
                None => deadline,
            });
        };

        let expanded = self.expanded;
        for (i, agent) in self.agents.iter_mut().enumerate() {
            let framing = if expanded == Some(i) {
                Framing::Focus
            } else {
                Framing::Tile
            };
            match agent.playback {
                Playback::Live => {}
                Playback::Pending {
                    next_frame,
                    remaining,
                } => {
                    if remaining > 0 && next_frame < agent.history.len() {
                        let deadline =
                            now + REPLAY_INITIAL_DELAY_SECS + (i as f64) * REPLAY_STAGGER_SECS;
                        agent.playback = Playback::Scheduled {
                            next_frame,
                            remaining,
                            deadline,
                        };
                        record_deadline(deadline);
                    } else {
                        agent.playback = Playback::Live;
                        if let Some(latest) = agent.history.back().cloned() {
                            agent.present_frame(&latest, framing);
                            changed = true;
                        }
                    }
                }
                Playback::Scheduled {
                    next_frame,
                    remaining,
                    deadline,
                } => {
                    if remaining == 0 || next_frame >= agent.history.len() {
                        agent.playback = Playback::Live;
                        if let Some(latest) = agent.history.back().cloned() {
                            agent.present_frame(&latest, framing);
                            changed = true;
                        }
                    } else if now >= deadline {
                        let frame = agent.history[next_frame].clone();
                        agent.present_frame(&frame, framing);
                        let next_remaining = remaining - 1;
                        if next_remaining > 0 && next_frame + 1 < agent.history.len() {
                            let next_deadline = now + REPLAY_STEP_SECS;
                            agent.playback = Playback::Scheduled {
                                next_frame: next_frame + 1,
                                remaining: next_remaining,
                                deadline: next_deadline,
                            };
                            record_deadline(next_deadline);
                        } else {
                            agent.playback = Playback::Live;
                            // Rejoin live state if newer frames arrived during replay.
                            if next_frame + 1 < agent.history.len()
                                && let Some(latest) = agent.history.back().cloned()
                            {
                                agent.present_frame(&latest, framing);
                            }
                        }
                        changed = true;
                    } else {
                        record_deadline(deadline);
                    }
                }
            }

            if agent.status == AgentStatus::Working && !agent.playback.is_playing() {
                let idle_at = agent.last_event_t + IDLE_COOLING_SECS;
                if now >= idle_at {
                    agent.status = AgentStatus::Idle;
                    changed = true;
                } else {
                    record_deadline(idle_at);
                }
            }
        }

        let next_wake_secs = earliest_deadline.map(|d| (d - now).max(0.0));
        TickOutcome {
            changed,
            next_wake_secs,
        }
    }

    /// Advances turntable rotation and camera damping across all agents.
    /// Returns `true` if another animation frame is required.
    pub fn tick_cameras(&mut self, dt: f32) -> bool {
        let clamped_dt = dt.clamp(0.0, 0.1);
        let mut animating = false;
        for (i, agent) in self.agents.iter_mut().enumerate() {
            let held = self.gesture.owns_agent(&agent.id);
            if agent.tick_camera(i, clamped_dt, self.turntable, held) {
                animating = true;
            }
        }
        // Keep one frame alive only while a freshly started replay waits for `tick()` to arm its wake timer.
        animating || self.has_pending_replay()
    }

    /// Returns the active drag action once dragging has engaged (used for live cursor feedback).
    pub fn active_drag_action(&self) -> Option<DragAction> {
        match self.gesture {
            Gesture::Dragging { action, .. } => Some(action),
            Gesture::Idle | Gesture::Pressed { .. } => None,
        }
    }

    /// Starts a tile pointer gesture on agent `idx`.
    /// Requires passing the drag threshold before orbiting/panning; if released
    /// below threshold with `click_to_expand`, expands the tile.
    pub fn begin_tile_drag(&mut self, idx: usize, action: DragAction, click_to_expand: bool) {
        let Some(agent) = self.agents.get_mut(idx) else {
            self.gesture = Gesture::Idle;
            return;
        };
        agent.stop_orbit_momentum();
        self.gesture = Gesture::Pressed {
            agent_id: agent.id.clone(),
            origin: agent.camera,
            action,
            click_to_expand,
        };
    }

    /// Starts an immediate drag gesture on the currently expanded viewport.
    pub fn begin_expanded_drag(&mut self, action: DragAction) {
        let Some(agent) = self.expanded_agent_mut() else {
            self.gesture = Gesture::Idle;
            return;
        };
        agent.stop_orbit_momentum();
        agent.user_moved_cam = true;
        self.gesture = Gesture::Dragging {
            agent_id: agent.id.clone(),
            origin: agent.camera,
            action,
        };
    }

    /// Updates the active gesture; returns `true` if a camera moved.
    pub fn move_drag(&mut self, dx: f32, dy: f32) -> bool {
        if let Gesture::Pressed {
            agent_id,
            origin,
            action,
            ..
        } = &self.gesture
        {
            if dx.hypot(dy) <= TILE_DRAG_THRESHOLD_PX {
                return false;
            }
            self.gesture = Gesture::Dragging {
                agent_id: agent_id.clone(),
                origin: *origin,
                action: *action,
            };
        }

        if let Gesture::Dragging {
            agent_id,
            origin,
            action,
        } = &self.gesture
            && let Some(agent) = self.agents.iter_mut().find(|a| a.id == *agent_id)
        {
            agent.user_moved_cam = true;
            match action {
                DragAction::Orbit => agent.camera_goal.orbit_from(*origin, dx, dy),
                DragAction::Pan => agent.camera_goal.pan_from(*origin, dx, dy),
            }
            agent.camera = agent.camera_goal;
            return true;
        }
        false
    }

    /// Finishes the active gesture, honoring cancellation, release displacement, and orbit velocity.
    /// Returns `true` if it resolved as a clean click that expanded a tile.
    pub fn end_drag(&mut self, dx: f32, dy: f32, velocity_px: [f32; 2], cancelled: bool) -> bool {
        if cancelled {
            self.gesture = Gesture::Idle;
            return false;
        }
        let _ = self.move_drag(dx, dy);
        let gesture = std::mem::take(&mut self.gesture);
        match gesture {
            Gesture::Pressed {
                agent_id,
                click_to_expand: true,
                ..
            } => {
                if let Some(pos) = self.agents.iter().position(|a| a.id == agent_id) {
                    return self.apply_command(Command::Expand(pos));
                }
            }
            Gesture::Dragging {
                agent_id,
                action: DragAction::Orbit,
                ..
            } => {
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id) {
                    agent.apply_orbit_release_velocity(velocity_px);
                }
            }
            Gesture::Idle | Gesture::Pressed { .. } | Gesture::Dragging { .. } => {}
        }
        false
    }

    pub fn zoom_agent(&mut self, idx: usize, factor: f32) {
        if let Some(agent) = self.agents.get_mut(idx) {
            agent.user_moved_cam = true;
            agent.camera_goal.zoom_by(factor);
        }
    }
}

/// Dynamic wall column layout (`1->1, 2->2, 3..4->2, 5..6->3, 7..8->4, 9->3, 10->5, 11..12->4, 13+->5`).
pub fn grid_columns(agent_count: usize) -> usize {
    match agent_count {
        0 | 1 => 1,
        2 => 2,
        3 | 4 => 2,
        5 | 6 => 3,
        7..=8 => 4,
        9 => 3,
        10 => 5,
        11..=12 => 4,
        _ => 5,
    }
}
