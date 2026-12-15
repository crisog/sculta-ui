mod render;
mod slots;
mod state;
mod ui;

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use rune::{App, AppSpec, Chrome, Key, KeyEvent, Titlebar, Tx, Waker};
use scultui_core::spawn_watcher;

use crate::render::ScultaViewportCompositor;
use crate::state::{AppState, Command, RenderMode, WatchConfig};

fn default_sessions_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home).join(".sculta").join("sessions");
    }
    PathBuf::from("/tmp/sculta-sessions")
}

fn is_watch_flag(arg: &str) -> bool {
    matches!(arg, "--watch-dir" | "--mcp-log" | "--watch")
        || arg.starts_with("--watch-dir=")
        || arg.starts_with("--mcp-log=")
        || arg.starts_with("--watch=")
}

fn parse_watch_config<I, S>(
    args: I,
    env_watch_dir: Option<&str>,
    env_mcp_log: Option<&str>,
    default_dir: PathBuf,
) -> (WatchConfig, Vec<String>)
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut dir: Option<PathBuf> = None;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--watch-dir" => match args.get(i + 1).map(String::as_str) {
                Some(p) if !p.is_empty() && !is_watch_flag(p) => {
                    dir = Some(PathBuf::from(p));
                    i += 1;
                }
                Some("") => {
                    warnings
                        .push("scultui: --watch-dir requires a non-empty directory path".into());
                    i += 1;
                }
                _ => warnings.push("scultui: --watch-dir requires a directory path".into()),
            },
            flag @ ("--mcp-log" | "--watch") => match args.get(i + 1).map(String::as_str) {
                Some(p) if !p.is_empty() && !is_watch_flag(p) => {
                    files.push(PathBuf::from(p));
                    i += 1;
                }
                Some("") => {
                    warnings.push(format!("scultui: {flag} requires a non-empty file path"));
                    i += 1;
                }
                _ => warnings.push(format!("scultui: {flag} requires a file path")),
            },
            other => {
                if let Some(p) = other.strip_prefix("--watch-dir=") {
                    if !p.is_empty() {
                        dir = Some(PathBuf::from(p));
                    } else {
                        warnings.push("scultui: --watch-dir= requires a directory path".into());
                    }
                } else if let Some(p) = other
                    .strip_prefix("--mcp-log=")
                    .or_else(|| other.strip_prefix("--watch="))
                {
                    if !p.is_empty() {
                        files.push(PathBuf::from(p));
                    } else {
                        warnings.push("scultui: watch file flag requires a non-empty path".into());
                    }
                }
            }
        }
        i += 1;
    }

    if let Some(d) = dir {
        return (WatchConfig::Directory(d), warnings);
    }
    if !files.is_empty() {
        return (WatchConfig::Files(files), warnings);
    }
    if let Some(d) = env_watch_dir.map(str::trim).filter(|s| !s.is_empty()) {
        return (WatchConfig::Directory(PathBuf::from(d)), warnings);
    }
    if let Some(p) = env_mcp_log.map(str::trim).filter(|s| !s.is_empty()) {
        return (WatchConfig::Files(vec![PathBuf::from(p)]), warnings);
    }

    (WatchConfig::Directory(default_dir), warnings)
}

fn detect_watch_config() -> WatchConfig {
    let env_dir = std::env::var("SCULTA_WATCH_DIR").ok();
    let env_log = std::env::var("SCULTA_MCP_LOG").ok();
    let (config, warnings) = parse_watch_config(
        std::env::args().skip(1),
        env_dir.as_deref(),
        env_log.as_deref(),
        default_sessions_dir(),
    );
    for w in warnings {
        eprintln!("{w}");
    }
    config
}

fn setup(s: &mut AppState, waker: Waker) {
    let (tx, rx) = mpsc::sync_channel(64);
    s.rx = Some(rx);
    s.watcher = Some(spawn_watcher(s.watch.clone(), tx, move || waker()));
}

fn poll(s: &mut AppState, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let prev_agents = s.fleet.agents.len();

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

    if s.fleet.agents.len() != prev_agents {
        // Let newly arriving or departing agent tiles enter/exit and reflow smoothly.
        tx.animated();
    }

    let outcome = s.fleet.tick(t);
    if outcome.changed {
        changed = true;
    }

    let mut next_wake = outcome.next_wake_secs;
    if let Some(until) = s.copied_until {
        if t >= until {
            s.copied_until = None;
            changed = true;
        } else {
            let rem = (until - t).max(0.0);
            next_wake = Some(next_wake.map_or(rem, |prev| prev.min(rem)));
        }
    }

    if let Some(delay) = next_wake {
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

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(cmd) = key_to_command(ev) else {
        return false;
    };
    if !s.fleet.apply_command(cmd) {
        return false;
    }
    if matches!(cmd, Command::FitVisible) && s.fleet.expanded.is_some() {
        s.expanded_interacted = true;
    }
    // High-frequency keyboard actions apply immediately without transition delay;
    // Escape keeps the spatial return flight back to the wall tile.
    if !matches!(cmd, Command::Collapse) {
        tx.instant();
    }
    true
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parser_rejects_empty_values_and_preserves_leading_dash_filenames() {
        let def = PathBuf::from("/default");

        let (cfg, warns) = parse_watch_config(["--watch", ""], None, None, def.clone());
        assert_eq!(cfg, WatchConfig::Directory(def.clone()));
        assert_eq!(warns.len(), 1);

        let (cfg, warns) = parse_watch_config(
            ["--watch-dir", "", "--watch", "valid.jsonl"],
            None,
            None,
            def.clone(),
        );
        assert_eq!(cfg, WatchConfig::Files(vec![PathBuf::from("valid.jsonl")]));
        assert_eq!(warns.len(), 1);

        let (cfg, warns) = parse_watch_config(["--watch", "-agent.jsonl"], None, None, def.clone());
        assert_eq!(cfg, WatchConfig::Files(vec![PathBuf::from("-agent.jsonl")]));
        assert!(warns.is_empty());

        let (cfg, warns) =
            parse_watch_config(["--watch-dir", "--watch", "valid.jsonl"], None, None, def);
        assert_eq!(cfg, WatchConfig::Files(vec![PathBuf::from("valid.jsonl")]));
        assert_eq!(warns.len(), 1);
    }
}
