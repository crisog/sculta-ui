use std::sync::mpsc;

pub use scultui_core::{
    AgentSlot, AgentStatus, CameraPreset, CameraState, LineVertex, MeshBundle, RenderMode,
    Vertex3D, WatchConfig, WatcherEvent, WatcherHandle,
};

pub struct AppState {
    pub watch: WatchConfig,
    pub agents: Vec<AgentSlot>,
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
    pub watcher: Option<WatcherHandle>,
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
                    self.agents
                        .push(AgentSlot::new(agent_id, display_name, source_tag, idx, now));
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
