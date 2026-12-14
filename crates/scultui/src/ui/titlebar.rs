use rune::tok::motion;
use rune::{Color, El, el, row, text};

use crate::state::{AppState, Command, RenderMode};

use super::TITLEBAR_H;
use super::theme::{Palette, srgba, status_color, toggle_pill, ts, ts_mono};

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
                    .on_press(|st: &mut AppState| {
                        st.fleet.apply_command(Command::Collapse);
                    })
                    .child(
                        text(format!("← Grid ({total})"))
                            .font(ts(11.5, 500.0))
                            .color(p.text),
                    ),
            )
            .child(el().size(6.0, 6.0).radius(3.0).fill(dot_c))
            .child(
                text(agent.display_name.clone())
                    .font(ts(12.5, 600.0))
                    .color(p.text),
            )
            .child(
                text(agent.source_tag.clone())
                    .font(ts_mono(10.5, 400.0))
                    .color(p.text_muted),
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

    // Global visualization mode switcher
    let modes = [
        (RenderMode::Shaded, "Shaded"),
        (RenderMode::ShadedEdges, "CAD"),
        (RenderMode::Wireframe, "Wire"),
        (RenderMode::XRay, "X-Ray"),
    ];
    let mut seg = row()
        .items_center()
        .gap(2.0)
        .padding(2.0)
        .radius(8.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border);

    for (mode, label) in modes {
        let active = s.fleet.render_mode == mode;
        seg = seg.child(
            el().key(format!("vis-{label}"))
                .px(9.0)
                .py(3.5)
                .radius(6.0)
                .fill(if active {
                    p.accent_bg
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.0,
                    if active {
                        p.accent_border
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .hover_fill(if active { p.accent_bg } else { p.pill_hover })
                .press_scale(0.96)
                .motion(motion::SNAPPY)
                .on_press(move |st: &mut AppState| {
                    st.fleet.apply_command(Command::SetRenderMode(mode));
                })
                .child(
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
                .on_press(|st: &mut AppState| {
                    st.fleet.apply_command(Command::ToggleGrid);
                }),
        )
        .child(
            toggle_pill("Orbit", s.fleet.turntable, p)
                .key("btn-orbit")
                .on_press(|st: &mut AppState| {
                    st.fleet.apply_command(Command::ToggleOrbit);
                }),
        );

    if s.fleet.has_replayable_history() {
        right = right.child(
            toggle_pill("Replay", s.fleet.is_replaying(), p)
                .key("btn-replay")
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
        .items_center()
        .justify_between()
        .fill(p.bar)
        .border_sides([0.0, 0.0, 1.0, 0.0], srgba(0x1f2838, 0.80))
        .window_drag()
        .child(left)
        .child(right)
}
