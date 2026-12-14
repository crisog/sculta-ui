# Scultui

**A minimalist native macOS Metal visualizer for watching parallel headless AI agents model 3D geometry in [Sculta](https://github.com/wrong-nebula/sculta), built with [Rune](https://github.com/anomalyco/rune).**

Scultui turns a quiet directory of agent sessions into a live wall of hardware-accelerated 3D viewports. There are no tool-call sidebars, property panels, or modeling controls—just fluid visual awareness across every agent working at once.

<p align="center">
  <img src="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/wall_10_agents.png" alt="Scultui monitoring 10 parallel Sculta agents in a 5x2 Metal wall" width="100%" />
</p>

<p align="center">
  <a href="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/scultui_demo.mp4">
    <img src="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/scultui_demo.gif" alt="Scultui walkthrough: live arrival, visualization toggles, direct tile orbit and zoom, and full-screen inspection" width="100%" />
  </a>
</p>

<p align="center">
  <sub>Full walkthrough — click the preview above for the <a href="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/scultui_demo.mp4">120 fps MP4</a></sub>
</p>

---

## Use cases

- **Supervising parallel modeling fleets:** Watch 1 to 10+ autonomous agents build separate props, characters, or mechanical parts side by side without opening heavy desktop CAD tools or polling static PNG renders.
- **Spotting bad geometry early:** Catch inverted cuts, missing shells, floating parts, or broken proportions the moment an agent commits a mutation—before downstream rigging, texturing, or export steps waste tokens.
- **Comparing visual fidelity across agents:** Flip the entire wall at once between **Shaded**, **CAD**, **Wire**, and **X-Ray** to inspect surface shading, sharp feature edges, mesh density, and internal cavities across every active session simultaneously.
- **Reviewing how a model evolved:** Replay recorded `sculta-mcp` session journals step by step in place to see where an agent converged, retried, or rolled back a bad boolean.

---

## Features

- **Dynamic multi-agent Metal wall:** Opens quietly to a listening state and reflows automatically (`1×1`, `2×1`, `2×2`, `3×2`, `4×2`, `3×3`, `5×2`, and beyond) with spring layout transitions as agents connect, update, reset, or finish.
- **Direct camera control inside every tile:** Hover any preview tile and scroll or pinch to zoom in place, left-drag to orbit, or right-drag / `Shift`-drag to pan—holding that tile's angle while the rest of the wall continues to orbit gently.
- **Click to expand full-screen:** A clean click on any tile expands it full-screen while preserving your camera angle, exposing live mesh telemetry (parts, triangles, evaluation time, watertightness) and `ISO`, `Front`, `Right`, `Top`, and `Fit` presets. Press `Esc` to return to the wall or `←` / `→` to step across agents.
- **Synchronized visualization modes:** Switch every viewport on screen at once with `1`–`4` (**Shaded**, **CAD**, **Wire**, **X-Ray**), toggle the unit-scaled reference floor **Grid** (`G`), toggle **Orbit** (`R`), re-frame with `F`, or scrub back through real recorded history with **Replay**.
- **Scale- and yaw-invariant auto-framing:** Models authored in `mm`, `cm`, or `m`—centered at the origin or offset in world space—frame cleanly onto each tile's aspect ratio out of the box without clipping or manual camera adjustment.
- **In-process deterministic replay:** Links `sculta-core` and `sculta-lang` directly inside the app rather than shelling out to export subprocesses, replaying live `sculta-mcp` JSONL journals and `.sculta` scripts with cached geometry across read-only calls.

<p align="center">
  <img src="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/wall_cad.png" alt="Multi-agent wall in CAD mode mixing metre- and centimetre-scale models" width="49%" />
  <img src="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/wall_xray.png" alt="Multi-agent wall in X-Ray mode showing internal cavities and feature edges" width="49%" />
</p>
<p align="center">
  <img src="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/expanded.png" alt="Expanded single-agent inspection with camera presets and live geometry metrics" width="49%" />
  <img src="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/empty.png" alt="Minimalist empty listening state waiting for live Sculta sessions" width="49%" />
</p>

<p align="center">
  <a href="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/scultui_tile_controls.mp4">
    <img src="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/scultui_tile_controls.gif" alt="Direct per-tile drag orbit, hover scroll zoom, and click to expand" width="100%" />
  </a>
</p>

<p align="center">
  <sub>Per-tile drag-orbit, hover-scroll zoom, and click-to-expand — click for the <a href="https://raw.githubusercontent.com/crisog/sculta-ui/47a8698ff6323f306b28bcba67fc7dc6bf8f48c4/scultui/scultui_tile_controls.mp4">120 fps MP4</a></sub>
</p>

---

## Performance

Every visible agent tile renders into its own 4× MSAA + `Depth32Float` Metal offscreen target and composites in painter order inside Rune's single native render pass. At rest, the window draws zero frames.

Measured in release mode on macOS (Apple Silicon virtual 6-core host, 14 GB RAM, Retina 2× scale, 60 fps turntable orbit in **CAD** mode with live sharp-edge overlays):

| Workload | Live Metal Viewports | Frame CPU p50 | Frame CPU p95 | Over 16.67 ms Budget | Peak RSS |
|---|---:|---:|---:|---:|---:|
| **Idle (listening)** | 0 | **0.019 ms** | 0.142 ms | **0 / 60** | 99 MB |
| **Single character (`Ivo`, 118 parts · 81k tris)** | 1 | **0.530 ms** | 0.812 ms | **0 / 120** | 150 MB |
| **3-agent mixed wall (`Beacon` + `Ivo` + `Mara`)** | 3 | **0.546 ms** | 0.858 ms | **0 / 120** | 220 MB |
| **10-agent 5×2 wall (all orbiting simultaneously)** | 10 | **0.189 ms** | 2.930 ms | **0 / 168** | 459 MB |
| **3-agent wall at 120 fps (8.33 ms ProMotion budget)** | 3 | **0.193 ms** | 0.520 ms | **0 / 1,055** | — |

- **Metal GPU initialization:** `6.0–10.5 ms` cold start (`5.6–15.1 ms` first frame).
- **Zero dropped frames:** `0` frames over budget across all five workloads after the initial frame, including locked 120 fps (8.33 ms budget).
- **No external runtime dependencies:** Single self-contained Apple Silicon binary linking `rune` and Sculta's Rust kernel directly (no Electron, Chromium, or Python runtime).

---

## License

`sculta-core` and `sculta-lang` are licensed under `GPL-3.0-or-later`; `rune` is licensed under `MIT`.
