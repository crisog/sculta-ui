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
}

impl AppState {
    pub fn new(watch: WatchConfig) -> Self {
        Self {
            watch,
            fleet: Fleet::new(),
            rx: None,
            watcher: None,
        }
    }
}
