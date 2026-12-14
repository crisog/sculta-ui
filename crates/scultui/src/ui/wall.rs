use rune::{El, col, el, row, text};
use scultui_core::grid_columns;

use crate::state::{AppState, WatchConfig};

use super::theme::{Palette, srgba, ts, ts_mono};
use super::tile::agent_tile;

pub(super) fn wall_grid_view(s: &AppState, p: &Palette) -> El {
    let n = s.fleet.agents.len();
    if n == 0 {
        return empty_wall_view(s, p);
    }

    let cols = grid_columns(n);
    let mut grid = col().w_full().grow(1.0).min_h(0.0).padding(10.0).gap(10.0);

    for row_start in (0..n).step_by(cols) {
        let mut r = row().w_full().grow(1.0).min_h(0.0).gap(10.0);
        for c in 0..cols {
            let idx = row_start + c;
            if let Some(agent) = s.fleet.agents.get(idx) {
                r = r.child(agent_tile(idx, agent, p));
            } else {
                r = r.child(el().grow(1.0).min_w(0.0).h_full());
            }
        }
        grid = grid.child(r);
    }

    grid
}

fn empty_wall_view(s: &AppState, p: &Palette) -> El {
    let watch_path = s.watch.display_path();
    let hint_cmd = match &s.watch {
        WatchConfig::Directory(_) => format!("sculta-mcp --log {watch_path}/<agent>.jsonl"),
        WatchConfig::Files(files) if files.len() == 1 => format!("sculta-mcp --log {watch_path}"),
        WatchConfig::Files(_) => "Waiting for watched session files to appear".to_string(),
    };

    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(14.0)
        .child(
            el().size(48.0, 48.0)
                .radius(14.0)
                .fill(srgba(0x111722, 0.90))
                .border(1.0, p.pill_border)
                .center()
                .child(
                    el().size(10.0, 10.0)
                        .radius(5.0)
                        .fill(p.accent)
                        .opacity(0.85),
                ),
        )
        .child(
            col()
                .items_center()
                .gap(6.0)
                .child(
                    text("Waiting for Sculta agents")
                        .font(ts(15.0, 500.0))
                        .color(p.text),
                )
                .child(
                    row()
                        .items_center()
                        .gap(6.0)
                        .px(10.0)
                        .py(4.5)
                        .radius(999.0)
                        .fill(p.pill_bg)
                        .border(1.0, p.pill_border)
                        .child(el().size(5.5, 5.5).radius(3.0).fill(p.accent))
                        .child(
                            text(watch_path)
                                .font(ts_mono(11.0, 500.0))
                                .color(p.text_dim),
                        ),
                ),
        )
        .child(
            text(hint_cmd)
                .font(ts_mono(11.0, 400.0))
                .color(p.text_muted),
        )
}
