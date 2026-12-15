use rune::tok::motion;
use rune::{Color, El, Transition, el, row, text};

use crate::state::{AppState, Command, RenderMode};

use super::TITLEBAR_H;
use super::theme::{Palette, status_color, toggle_pill, ts, ts_mono, ts_num};

pub(super) fn titlebar(s: &AppState, p: &Palette) -> El {
    let active = s
        .fleet
        .agents
        .iter()
        .filter(|a| a.status.is_active())
        .count();
    let total = s.fleet.agents.len();

    let left = if let Some(agent) = s.fleet.expanded_agent() {
        let dot_c = status_color(agent.status, p);
        row()
            .key("tb-expanded-left")
            .transition(Transition::none())
            .min_w(0.0)
            .shrink()
            .items_center()
            .gap(8.0)
            .no_window_drag()
            .child(
                el().key("back-grid")
                    .px(9.0)
                    .py(4.0)
                    .radius(7.0)
                    .fill(p.pill_bg)
                    .border(1.0, p.pill_border)
                    .hover_fill(p.pill_hover)
                    .press_scale(0.96)
                    .motion(motion::SNAPPY)
                    .help("Back to wall")
                    .help_keys(["Esc"])
                    .on_press(|st: &mut AppState| {
                        st.fleet.apply_command(Command::Collapse);
                    })
                    .child(
                        text(format!("← Grid ({total})"))
                            .font(ts_num(11.5, 500.0))
                            .color(p.text),
                    ),
            )
            .child(el().size(6.0, 6.0).radius(3.0).fill(dot_c))
            .child(
                el().min_w(0.0)
                    .shrink()
                    .help_when_truncated(agent.display_name.clone())
                    .child(
                        text(agent.display_name.clone())
                            .font(ts(12.5, 600.0))
                            .color(p.text)
                            .single_line()
                            .truncate_fade(),
                    ),
            )
            .child(
                el().min_w(0.0)
                    .shrink()
                    .max_w(220.0)
                    .help_when_truncated(agent.source_tag.clone())
                    .child(
                        text(agent.source_tag.clone())
                            .font(ts_mono(10.5, 400.0))
                            .color(p.text_muted)
                            .single_line()
                            .elide_middle(),
                    ),
            )
    } else {
        let (dot_c, status_text) = if total == 0 {
            (p.text_muted, "listening".to_string())
        } else if active > 0 {
            let noun = if total == 1 { "agent" } else { "agents" };
            (p.accent, format!("{total} {noun} · {active} live"))
        } else {
            let noun = if total == 1 { "agent" } else { "agents" };
            (p.ok, format!("{total} {noun} · idle"))
        };

        row()
            .key("tb-wall-left")
            .transition(Transition::none())
            .items_center()
            .gap(8.0)
            .child(
                el().size(19.0, 19.0)
                    .radius(5.0)
                    .fill(p.accent_bg)
                    .border(1.0, p.accent_border)
                    .center()
                    .child(text("S").font(ts(10.5, 700.0)).color(p.accent)),
            )
            .child(text("Scultui").font(ts(13.0, 600.0)).color(p.text))
            .child(
                row()
                    .items_center()
                    .gap(5.0)
                    .px(8.0)
                    .py(3.0)
                    .radius(999.0)
                    .fill(p.pill_bg)
                    .border(1.0, p.pill_border)
                    .child(el().size(5.5, 5.5).radius(3.0).fill(dot_c))
                    .child(
                        text(status_text)
                            .font(ts_mono(10.5, 500.0))
                            .color(p.text_dim),
                    ),
            )
    };

    // Global visualization mode switcher with a sliding matched highlight pill.
    let modes = [
        (RenderMode::Shaded, "Shaded", "Shaded studio view", "1"),
        (
            RenderMode::ShadedEdges,
            "CAD",
            "Shaded with hard edges",
            "2",
        ),
        (RenderMode::Wireframe, "Wire", "Wireframe topology", "3"),
        (RenderMode::XRay, "X-Ray", "Translucent X-Ray", "4"),
    ];
    let mut seg = row()
        .items_center()
        .gap(2.0)
        .padding(2.0)
        .radius(8.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border);

    for (mode, label, tip, shortcut) in modes {
        let active = s.fleet.render_mode == mode;
        let mut btn = el()
            .key(format!("vis-{label}"))
            .px(9.0)
            .py(3.5)
            .radius(6.0)
            .fill(Color::TRANSPARENT)
            .hover_fill(if active {
                Color::TRANSPARENT
            } else {
                p.pill_hover
            })
            .press_scale(0.96)
            .motion(motion::SNAPPY)
            .help(tip)
            .help_keys([shortcut])
            .on_press(move |st: &mut AppState| {
                st.fleet.apply_command(Command::SetRenderMode(mode));
            });

        if active {
            btn = btn.child(
                el().key("vis-active-pill")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(6.0)
                    .fill(p.accent_bg)
                    .border(1.0, p.accent_border)
                    .matched("vis-active-pill")
                    .matched_in_place()
                    .matched_motion(motion::SNAPPY),
            );
        }

        seg = seg.child(
            btn.child(
                text(label)
                    .font(ts(11.0, if active { 600.0 } else { 500.0 }))
                    .color(if active { p.accent } else { p.text_dim }),
            ),
        );
    }

    let mut right = row()
        .items_center()
        .gap(5.0)
        .no_window_drag()
        .child(seg)
        .child(
            toggle_pill("Grid", s.fleet.show_grid, p)
                .key("btn-grid")
                .help("Toggle ground grid")
                .help_keys(["G"])
                .on_press(|st: &mut AppState| {
                    st.fleet.apply_command(Command::ToggleGrid);
                }),
        )
        .child(
            toggle_pill("Orbit", s.fleet.turntable, p)
                .key("btn-orbit")
                .help("Toggle turntable orbit")
                .help_keys(["R"])
                .on_press(|st: &mut AppState| {
                    st.fleet.apply_command(Command::ToggleOrbit);
                }),
        );

    if s.fleet.has_replayable_history() {
        right = right.child(
            toggle_pill("Replay", s.fleet.is_replaying(), p)
                .key("btn-replay")
                .help("Replay recorded agent steps")
                .on_press(|st: &mut AppState| {
                    st.fleet.apply_command(Command::StartReplay);
                }),
        );
    }

    row()
        .w_full()
        .h(TITLEBAR_H)
        .pl(82.0)
        .pr(12.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .fill(p.bar)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.bar_border)
        .window_drag()
        .child(left)
        .child(right)
}
