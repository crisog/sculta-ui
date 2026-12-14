mod slots;
mod state;
mod ui;
mod viewport3d;

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use rune::{App, AppSpec, Chrome, Key, KeyEvent, Titlebar, Tx, Waker};
use scultui_core::spawn_watcher;

use crate::state::{AppState, Command, RenderMode, WatchConfig};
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
            "--watch-dir" => match args.get(i + 1) {
                Some(p) if !p.starts_with('-') => {
                    dir = Some(PathBuf::from(p));
                    i += 1;
                }
                _ => eprintln!("scultui: --watch-dir requires a directory path"),
            },
            flag @ ("--mcp-log" | "--watch") => match args.get(i + 1) {
                Some(p) if !p.starts_with('-') => {
                    files.push(PathBuf::from(p));
                    i += 1;
                }
                _ => eprintln!("scultui: {flag} requires a file path"),
            },
            other => {
                if let Some(p) = other.strip_prefix("--watch-dir=") {
                    if !p.is_empty() {
                        dir = Some(PathBuf::from(p));
                    } else {
                        eprintln!("scultui: --watch-dir= requires a directory path");
                    }
                } else if let Some(p) = other
                    .strip_prefix("--mcp-log=")
                    .or_else(|| other.strip_prefix("--watch="))
                {
                    if !p.is_empty() {
                        files.push(PathBuf::from(p));
                    } else {
                        eprintln!("scultui: watch file flag requires a non-empty path");
                    }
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

fn setup(s: &mut AppState, waker: Waker) {
    let (tx, rx) = mpsc::sync_channel(64);
    s.rx = Some(rx);
    s.watcher = Some(spawn_watcher(s.watch.clone(), tx, move || waker()));
}

fn poll(s: &mut AppState, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    let mut pending = Vec::new();
    if let Some(rx) = &s.rx {
        while let Ok(ev) = rx.try_recv() {
            pending.push(ev);
        }
    }
    for ev in pending {
        s.fleet.apply_watcher_event(ev, t);
        changed = true;
    }

    let outcome = s.fleet.tick(t);
    if outcome.changed {
        changed = true;
    }
    if let Some(delay) = outcome.next_wake_secs {
        tx.wake_after(Duration::from_secs_f64(delay));
    }

    changed
}

fn key_to_command(ev: &KeyEvent) -> Option<Command> {
    match &ev.key {
        Key::Escape => Some(Command::Collapse),
        Key::Left => Some(Command::FocusPrev),
        Key::Right => Some(Command::FocusNext),
        Key::Text(ch) => match ch.as_str() {
            "1" => Some(Command::SetRenderMode(RenderMode::Shaded)),
            "2" => Some(Command::SetRenderMode(RenderMode::ShadedEdges)),
            "3" => Some(Command::SetRenderMode(RenderMode::Wireframe)),
            "4" => Some(Command::SetRenderMode(RenderMode::XRay)),
            "g" | "G" => Some(Command::ToggleGrid),
            "r" | "R" => Some(Command::ToggleOrbit),
            "f" | "F" => Some(Command::FitVisible),
            _ => None,
        },
        _ => None,
    }
}

fn on_key(s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    key_to_command(ev).is_some_and(|cmd| s.fleet.apply_command(cmd))
}

fn main() {
    let watch = detect_watch_config();

    let spec = AppSpec::<AppState> {
        title: "Scultui",
        size: (1440.0, 860.0),
        min_size: Some((900.0, 560.0)),
        init: || AppState::new(detect_watch_config()),
        view: ui::view,
        scenes: &[("empty", |s| {
            s.fleet.clear();
        })],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::without_init("Scultui", (1440.0, 860.0), ui::view)
    };

    App::new_with(spec, move || AppState::new(watch))
        .compositor(ScultaViewportCompositor::default())
        .titlebar(Titlebar::new(ui::TITLEBAR_H))
        .chrome(Chrome {
            full_size_content: true,
            traffic_lights: Some((16.0, 14.0)),
            drag_regions: true,
        })
        .run();
}
