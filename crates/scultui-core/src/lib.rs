pub mod agent;
pub mod camera;
pub mod command;
pub mod fleet;
pub mod geometry;
pub mod session;
pub mod watch;

pub use agent::{
    AgentSlot, AgentStatus, MAX_AGENT_HISTORY, MAX_HISTORY_BYTES, Playback, RecordedFrame,
};
pub use camera::{CameraPreset, CameraState, Framing, RenderMode, build_view_proj, mul_mat4};
pub use command::Command;
pub use fleet::{DragAction, Fleet, Gesture, TickOutcome, grid_columns};
pub use geometry::{
    LineVertex, MeshBuilder, MeshBundle, Vertex3D, build_ground_grid, extract_mesh_bundle,
};
pub use session::{JournalError, SessionReplay, derive_agent_labels};
pub use watch::{SessionWatcher, WatchConfig, WatcherEvent, WatcherHandle, spawn_watcher};
