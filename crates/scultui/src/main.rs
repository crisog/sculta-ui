mod state;
mod ui;
mod viewport3d;

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use rune::{App, AppSpec, Chrome, Key, KeyEvent, Titlebar, Tx, Waker};
use scultui_core::spawn_watcher;

use crate::state::{AgentStatus, AppState, RenderMode, WatchConfig};
use crate::viewport3d::ScultaViewportCompositor;

fn default_sessions_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home).join(".sculta").join("sessions");
    }
    PathBuf::from("/tmp/sculta-sessions")
}

fn detect_watch_config() -> WatchConfig {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut dir: Option<PathBuf> = None;
    let mut files: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--watch-dir" => {
                if let Some(p) = args.get(i + 1) {
                    dir = Some(PathBuf::from(p));
                    i += 1;
                }
            }
            "--mcp-log" | "--watch" => {
                if let Some(p) = args.get(i + 1) {
                    files.push(PathBuf::from(p));
                    i += 1;
                }
            }
            other => {
                if let Some(p) = other.strip_prefix("--watch-dir=") {
                    dir = Some(PathBuf::from(p));
                } else if let Some(p) = other.strip_prefix("--mcp-log=") {
                    files.push(PathBuf::from(p));
                } else if let Some(p) = other.strip_prefix("--watch=") {
                    files.push(PathBuf::from(p));
                }
            }
        }
        i += 1;
    }

    if let Some(d) = dir {
        return WatchConfig::Directory(d);
    }
    if !files.is_empty() {
        return WatchConfig::Files(files);
    }
    if let Ok(d) = std::env::var("SCULTA_WATCH_DIR") {
        let d = d.trim();
        if !d.is_empty() {
            return WatchConfig::Directory(PathBuf::from(d));
        }
    }
    if let Ok(p) = std::env::var("SCULTA_MCP_LOG") {
        let p = p.trim();
        if !p.is_empty() {
            return WatchConfig::Files(vec![PathBuf::from(p)]);
        }
    }

    WatchConfig::Directory(default_sessions_dir())
}

fn build_initial_state(watch: WatchConfig) -> AppState {
    AppState {
        watch,
        agents: Vec::new(),
        expanded: None,
        render_mode: RenderMode::ShadedEdges,
        show_grid: true,
        turntable: true,
        clock_secs: 0.0,
        drag_origin_cam: None,
        drag_is_pan: false,
        drag_is_primary: false,
        tile_drag_idx: None,
        tile_dragged: false,
        rx: None,
        watcher: None,
    }
}

fn setup(s: &mut AppState, waker: Waker) {
    let (tx, rx) = mpsc::sync_channel(64);
    s.rx = Some(rx);
    s.watcher = Some(spawn_watcher(s.watch.clone(), tx, move || waker()));
}

fn poll(s: &mut AppState, t: f64, tx: &mut Tx) -> bool {
    s.clock_secs = t;
    let mut changed = false;

    // Drain live filesystem / MCP journal events.
    let mut pending = Vec::new();
    if let Some(rx) = &s.rx {
        while let Ok(ev) = rx.try_recv() {
            pending.push(ev);
        }
    }
    for ev in pending {
        s.apply_watcher_event(ev);
        changed = true;
    }

    // Advance any active session replay.
    let expanded = s.expanded;
    let mut any_replaying = false;
    for (i, agent) in s.agents.iter_mut().enumerate() {
        if let Some(cursor) = agent.replay_cursor {
            if cursor < agent.history.len() {
                any_replaying = true;
                match agent.replay_next_t {
                    None => {
                        agent.replay_next_t = Some(t + 0.55 + (i as f64) * 0.08);
                    }
                    Some(next_t) if t >= next_t => {
                        let frame = agent.history[cursor].clone();
                        agent.present_frame(&frame, expanded == Some(i));
                        if cursor + 1 < agent.history.len() {
                            agent.replay_cursor = Some(cursor + 1);
                            agent.replay_next_t = Some(t + 0.65);
                        } else {
                            agent.replay_cursor = None;
                            agent.replay_next_t = None;
                        }
                        changed = true;
                    }
                    Some(_) => {}
                }
            } else {
                agent.replay_cursor = None;
                agent.replay_next_t = None;
            }
        }
    }
    if any_replaying {
        tx.wake_after(Duration::from_millis(60));
    }

    // Transition quiet `Working` agents to `Idle` after 10 seconds without new MCP calls.
    let mut any_cooling = false;
    for agent in &mut s.agents {
        if agent.status == AgentStatus::Working && agent.replay_cursor.is_none() {
            if t - agent.last_event_t >= 10.0 {
                agent.status = AgentStatus::Idle;
                changed = true;
            } else {
                any_cooling = true;
            }
        }
    }
    if any_cooling {
        tx.wake_after(Duration::from_secs(1));
    }

    changed
}

fn on_key(s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Escape => {
            if s.expanded.is_some() {
                s.collapse();
                true
            } else {
                false
            }
        }
        Key::Left => {
            if let Some(idx) = s.expanded
                && !s.agents.is_empty()
            {
                let prev = if idx == 0 {
                    s.agents.len() - 1
                } else {
                    idx - 1
                };
                s.expand(prev);
                return true;
            }
            false
        }
        Key::Right => {
            if let Some(idx) = s.expanded
                && !s.agents.is_empty()
            {
                let next = (idx + 1) % s.agents.len();
                s.expand(next);
                return true;
            }
            false
        }
        Key::Text(ch) => match ch.as_str() {
            "1" => {
                s.render_mode = RenderMode::Shaded;
                true
            }
            "2" => {
                s.render_mode = RenderMode::ShadedEdges;
                true
            }
            "3" => {
                s.render_mode = RenderMode::Wireframe;
                true
            }
            "4" => {
                s.render_mode = RenderMode::XRay;
                true
            }
            "g" | "G" => {
                s.show_grid = !s.show_grid;
                true
            }
            "r" | "R" => {
                s.turntable = !s.turntable;
                if s.turntable {
                    for a in &mut s.agents {
                        a.user_moved_cam = false;
                    }
                }
                true
            }
            "f" | "F" => {
                if let Some(a) = s.expanded_agent_mut() {
                    a.fit_camera(true);
                } else {
                    for a in &mut s.agents {
                        a.fit_camera(false);
                    }
                }
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn main() {
    let watch = detect_watch_config();

    let spec = AppSpec::<AppState> {
        title: "Scultui",
        size: (1440.0, 860.0),
        min_size: Some((900.0, 560.0)),
        init: || build_initial_state(WatchConfig::Directory(default_sessions_dir())),
        view: ui::view,
        scenes: &[("empty", |s| {
            s.agents.clear();
            s.expanded = None;
        })],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::without_init("Scultui", (1440.0, 860.0), ui::view)
    };

    App::new_with(spec, move || build_initial_state(watch))
        .compositor(ScultaViewportCompositor::default())
        .titlebar(Titlebar::new(ui::TITLEBAR_H))
        .chrome(Chrome {
            full_size_content: true,
            traffic_lights: Some((16.0, 14.0)),
            drag_regions: true,
        })
        .run();
}
