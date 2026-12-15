use crate::camera::{CameraPreset, RenderMode};

/// Unified user intent dispatched identically by keyboard shortcuts and UI controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    SetRenderMode(RenderMode),
    ToggleGrid,
    ToggleOrbit,
    FitVisible,
    StartReplay,
    Expand(usize),
    Collapse,
    FocusNext,
    FocusPrev,
    ApplyPreset(CameraPreset),
}
