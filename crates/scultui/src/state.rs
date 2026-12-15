use std::sync::mpsc;

pub use scultui_core::{
    AgentSlot, AgentStatus, CameraPreset, Command, DragAction, Fleet, LineVertex, MeshBundle,
    RenderMode, Vertex3D, WatchConfig, WatcherEvent, WatcherHandle,
};

pub struct AppState {
    pub watch: WatchConfig,
    pub fleet: Fleet,
    pub rx: Option<mpsc::Receiver<WatcherEvent>>,
    pub watcher: Option<WatcherHandle>,
    pub expanded_interacted: bool,
    pub copied_until: Option<f64>,
}

impl AppState {
    pub fn new(watch: WatchConfig) -> Self {
        Self {
            watch,
            fleet: Fleet::new(),
            rx: None,
            watcher: None,
            expanded_interacted: false,
            copied_until: None,
        }
    }

    pub fn is_copied_active(&self) -> bool {
        self.copied_until
            .is_some_and(|until| self.fleet.clock_secs < until)
    }
}
