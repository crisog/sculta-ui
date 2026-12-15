use std::time::Duration;

use rune::tok::motion;
use rune::{Cycle, El, GridTrack, Tx, col, el, row, text};
use scultui_core::grid_columns;

use crate::state::{AppState, WatchConfig};

use super::theme::{Palette, srgba, ts_display, ts_mono};
use super::tile::agent_tile;

const BREATHE_STOPS: &[(f32, f32)] = &[
    (0.0, 0.16),
    (0.25, 0.34),
    (0.50, 0.54),
    (0.75, 0.34),
    (1.0, 0.16),
];

const COPY_FEEDBACK_SECS: f64 = 1.8;

pub(super) fn wall_grid_view(s: &AppState, p: &Palette) -> El {
    let n = s.fleet.agents.len();
    if n == 0 {
        return empty_wall_view(s, p);
    }

    let cols = grid_columns(n);
    let rows = n.div_ceil(cols);
    let col_tracks = vec![GridTrack::new(0.0, 1.0); cols];
    let row_tracks = vec![GridTrack::new(0.0, 1.0); rows];

    // Single flat CSS Grid keeps every tile under the same parent across column/row
    // breakpoint changes so reflow_motion glides tiles smoothly without cross-row remounts.
    let mut grid = col()
        .key("wall-grid")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(10.0)
        .gap(10.0)
        .grid_columns(&col_tracks)
        .grid_rows(&row_tracks);

    for (idx, agent) in s.fleet.agents.iter().enumerate() {
        grid = grid.child(agent_tile(idx, agent, p));
    }

    grid
}

fn empty_wall_view(s: &AppState, p: &Palette) -> El {
    let watch_path = s.watch.display_path();
    let copy_cmd = match &s.watch {
        WatchConfig::Directory(_) => Some(format!("sculta-mcp --log {watch_path}/<agent>.jsonl")),
        WatchConfig::Files(files) if files.len() == 1 => {
            Some(format!("sculta-mcp --log {watch_path}"))
        }
        WatchConfig::Files(_) => None,
    };
    let copied = s.is_copied_active();

    let breathe_ring = el()
        .pin(Some(13.0), Some(13.0), Some(13.0), Some(13.0))
        .radius(14.0)
        .border(1.5, p.accent)
        .cycle(Cycle {
            period: 3.2,
            phase: 0.0,
            stops: BREATHE_STOPS,
            still: 0.28,
            fps: 30.0,
        });

    let center_dot = el()
        .size(9.0, 9.0)
        .radius(4.5)
        .fill(p.accent)
        .opacity(0.94);

    let mut stack = col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(16.0)
        .child(
            el().size(54.0, 54.0)
                .radius(16.0)
                .fill(srgba(0x111722, 0.92))
                .border(1.0, p.pill_border)
                .center()
                .child(breathe_ring)
                .child(center_dot),
        )
        .child(
            col()
                .items_center()
                .gap(8.0)
                .child(
                    text("Waiting for Sculta agents")
                        .font(ts_display(15.5, 600.0))
                        .color(p.text),
                )
                .child(
                    row()
                        .max_w(440.0)
                        .items_center()
                        .gap(6.0)
                        .px(10.0)
                        .py(4.5)
                        .radius(999.0)
                        .fill(p.pill_bg)
                        .border(1.0, p.pill_border)
                        .child(el().size(5.5, 5.5).radius(3.0).fill(p.accent))
                        .child(
                            text(watch_path.clone())
                                .font(ts_mono(11.0, 500.0))
                                .color(p.text_dim)
                                .single_line()
                                .elide_middle()
                                .help_when_truncated(watch_path),
                        ),
                ),
        );

    if let Some(cmd) = copy_cmd {
        let cmd_for_copy = cmd.clone();
        stack = stack.child(
            row()
                .key("empty-copy-cmd")
                .max_w(540.0)
                .items_center()
                .gap(8.0)
                .px(12.0)
                .py(6.5)
                .radius(8.0)
                .fill(if copied {
                    srgba(0x0f2f26, 0.72)
                } else {
                    p.pill_bg
                })
                .border(
                    1.0,
                    if copied {
                        srgba(0x34d399, 0.55)
                    } else {
                        p.pill_border
                    },
                )
                .hover_fill(if copied {
                    srgba(0x0f2f26, 0.72)
                } else {
                    p.pill_hover
                })
                .press_scale(0.97)
                .motion(motion::SNAPPY)
                .help("Click to copy launch command")
                .on_press(move |st: &mut AppState, tx: &mut Tx| {
                    tx.copy(cmd_for_copy.clone());
                    st.copied_until = Some(st.fleet.clock_secs + COPY_FEEDBACK_SECS);
                    tx.wake_after(Duration::from_secs_f64(COPY_FEEDBACK_SECS));
                })
                .child(
                    el().min_w(0.0).shrink().child(
                        text(cmd)
                            .font(ts_mono(11.0, 400.0))
                            .color(if copied { p.ok } else { p.text_muted })
                            .single_line()
                            .elide_middle(),
                    ),
                )
                .child(
                    text(if copied { "Copied" } else { "Copy" })
                        .font(ts_mono(10.0, 600.0))
                        .color(if copied { p.ok } else { p.accent }),
                ),
        );
    } else {
        stack = stack.child(
            text("Waiting for watched session files to appear")
                .font(ts_mono(11.0, 400.0))
                .color(p.text_muted),
        );
    }

    stack
}
