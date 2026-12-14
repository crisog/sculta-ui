use rune::tok::{TextStyle, motion};
use rune::{
    Color, Cursor, Cx, Drag, El, MagnifyEvent, Phase, PointerButton, Tx, WheelEvent, col, el, row,
    text,
};

use crate::state::{AgentSlot, AgentStatus, AppState, CameraPreset, RenderMode};
use crate::viewport3d::{EXPANDED_SLOT, TILE_SLOT_BASE};

pub const TITLEBAR_H: f32 = 42.0;

struct Palette {
    bg: Color,
    bar: Color,
    tile_border: Color,
    tile_hover_border: Color,
    pill_bg: Color,
    pill_border: Color,
    pill_hover: Color,
    text: Color,
    text_dim: Color,
    text_muted: Color,
    accent: Color,
    accent_bg: Color,
    accent_border: Color,
    ok: Color,
    warn: Color,
    err: Color,
}

fn srgb(rgb: u32) -> Color {
    Color::srgb(rgb)
}

fn srgba(rgb: u32, a: f32) -> Color {
    Color::srgb(rgb).alpha(a)
}

fn palette() -> Palette {
    Palette {
        bg: srgb(0x07090e),
        bar: srgb(0x0a0d14),
        tile_border: srgba(0x2a3548, 0.72),
        tile_hover_border: srgba(0x38bdf8, 0.80),
        pill_bg: srgba(0x0b0f17, 0.76),
        pill_border: srgba(0x324056, 0.58),
        pill_hover: srgba(0x1b2434, 0.90),
        text: srgb(0xeef3fa),
        text_dim: srgb(0xa3b1c6),
        text_muted: srgb(0x69778e),
        accent: srgb(0x38bdf8),
        accent_bg: srgba(0x124669, 0.65),
        accent_border: srgba(0x38bdf8, 0.70),
        ok: srgb(0x34d399),
        warn: srgb(0xfbbf24),
        err: srgb(0xf87171),
    }
}

fn ts(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

fn ts_mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).mono()
}

fn status_color(status: AgentStatus, p: &Palette) -> Color {
    match status {
        AgentStatus::Connecting | AgentStatus::Working => p.accent,
        AgentStatus::Done => p.ok,
        AgentStatus::Retrying => p.err,
        AgentStatus::Idle => p.text_muted,
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    cx.press_cursor(Cursor::Pointer);
    let p = palette();

    let body = if let Some(idx) = s.expanded
        && let Some(agent) = s.agents.get(idx)
    {
        expanded_view(idx, agent, s.agents.len(), &p)
    } else {
        wall_grid_view(s, &p)
    };

    col()
        .w_full()
        .h_full()
        .fill(p.bg)
        .child(titlebar(s, &p))
        .child(body)
}

fn titlebar(s: &AppState, p: &Palette) -> El {
    let active = s.agents.iter().filter(|a| a.status.is_active()).count();
    let total = s.agents.len();

    let left = if let Some(agent) = s.expanded_agent() {
        let dot_c = status_color(agent.status, p);
        row()
            .items_center()
            .gap(8.0)
            .no_window_drag()
            .child(
                el()
                    .key("back-grid")
                    .px(9.0)
                    .py(4.0)
                    .radius(7.0)
                    .fill(p.pill_bg)
                    .border(1.0, p.pill_border)
                    .hover_fill(p.pill_hover)
                    .press_scale(0.96)
                    .motion(motion::SNAPPY)
                    .on_press(|st: &mut AppState| st.collapse())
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
                el()
                    .size(19.0, 19.0)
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
        let active = s.render_mode == mode;
        seg = seg.child(
            el()
                .key(format!("vis-{label}"))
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
                    st.render_mode = mode;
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
            toggle_pill("Grid", s.show_grid, p)
                .key("btn-grid")
                .on_press(|st: &mut AppState| st.show_grid = !st.show_grid),
        )
        .child(
            toggle_pill("Orbit", s.turntable, p)
                .key("btn-orbit")
                .on_press(|st: &mut AppState| {
                    st.turntable = !st.turntable;
                    if st.turntable {
                        for a in &mut st.agents {
                            a.user_moved_cam = false;
                        }
                    }
                }),
        );

    if s.has_replayable_history() {
        right = right.child(
            toggle_pill("Replay", s.is_replaying(), p)
                .key("btn-replay")
                .on_press(|st: &mut AppState| st.start_replay()),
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

fn toggle_pill(label: &str, active: bool, p: &Palette) -> El {
    el()
        .px(9.0)
        .py(4.0)
        .radius(7.0)
        .fill(if active { p.accent_bg } else { p.pill_bg })
        .border(
            1.0,
            if active {
                p.accent_border
            } else {
                p.pill_border
            },
        )
        .hover_fill(if active { p.accent_bg } else { p.pill_hover })
        .press_scale(0.96)
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(ts(11.0, if active { 600.0 } else { 500.0 }))
                .color(if active { p.accent } else { p.text_dim }),
        )
}

fn wall_grid_view(s: &AppState, p: &Palette) -> El {
    let n = s.agents.len();
    if n == 0 {
        let watch_path = s.watch.display_path();
        return col()
            .w_full()
            .grow(1.0)
            .center()
            .gap(14.0)
            .child(
                el()
                    .size(48.0, 48.0)
                    .radius(14.0)
                    .fill(srgba(0x111722, 0.90))
                    .border(1.0, p.pill_border)
                    .center()
                    .child(
                        el()
                            .size(10.0, 10.0)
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
                                text(watch_path.clone())
                                    .font(ts_mono(11.0, 500.0))
                                    .color(p.text_dim),
                            ),
                    ),
            )
            .child(
                text(match &s.watch {
                    crate::state::WatchConfig::Directory(_) => {
                        format!("sculta-mcp --log {watch_path}/<agent>.jsonl")
                    }
                    crate::state::WatchConfig::Files(files) if files.len() == 1 => {
                        format!("sculta-mcp --log {watch_path}")
                    }
                    crate::state::WatchConfig::Files(_) => {
                        "Waiting for watched session files to appear".to_string()
                    }
                })
                .font(ts_mono(11.0, 400.0))
                .color(p.text_muted),
            );
    }

    // Fluid responsive grid geometry:
    // 1 -> 1x1, 2 -> 2x1, 3..4 -> 2x2, 5..6 -> 3x2, 7..8 -> 4x2, 9 -> 3x3, 10 -> 5x2, 11..12 -> 4x3
    let cols = match n {
        1 => 1,
        2 => 2,
        3 | 4 => 2,
        5 | 6 => 3,
        7..=8 => 4,
        9 => 3,
        10 => 5,
        11..=12 => 4,
        _ => 5,
    };

    let mut grid = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(10.0)
        .gap(10.0);

    for row_start in (0..n).step_by(cols) {
        let mut r = row().w_full().grow(1.0).min_h(0.0).gap(10.0);
        for c in 0..cols {
            let idx = row_start + c;
            if let Some(agent) = s.agents.get(idx) {
                r = r.child(agent_tile(idx, agent, p));
            } else {
                r = r.child(el().grow(1.0).min_w(0.0).h_full());
            }
        }
        grid = grid.child(r);
    }

    grid
}

fn agent_tile(idx: usize, agent: &AgentSlot, p: &Palette) -> El {
    let dot_c = status_color(agent.status, p);
    let border_c = if agent.status == AgentStatus::Retrying {
        srgba(0xf87171, 0.55)
    } else {
        p.tile_border
    };

    let top_left = row()
        .pin(Some(9.0), Some(9.0), None, None)
        .items_center()
        .gap(6.0)
        .px(8.5)
        .py(4.5)
        .radius(999.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border)
        .child(el().size(6.0, 6.0).radius(3.0).fill(dot_c))
        .child(
            text(agent.display_name.clone())
                .font(ts(11.0, 600.0))
                .color(p.text),
        );

    let rev_text = match agent.status {
        AgentStatus::Connecting => "ONLINE".to_string(),
        AgentStatus::Retrying => "RETRY".to_string(),
        AgentStatus::Done => format!("r{} · ✓", agent.rev),
        AgentStatus::Working | AgentStatus::Idle => format!("r{}", agent.rev),
    };
    let rev_col = match agent.status {
        AgentStatus::Retrying => p.err,
        AgentStatus::Done => p.ok,
        AgentStatus::Connecting => p.accent,
        _ => p.text_dim,
    };
    let top_right = row()
        .pin(None, Some(9.0), Some(9.0), None)
        .px(7.5)
        .py(4.0)
        .radius(999.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border)
        .child(text(rev_text).font(ts_mono(10.0, 600.0)).color(rev_col));

    let bottom_bar = row()
        .pin(Some(9.0), None, Some(9.0), Some(9.0))
        .justify_between()
        .items_center()
        .gap(6.0)
        .child(
            row()
                .min_w(0.0)
                .shrink()
                .clip_x()
                .px(8.0)
                .py(4.0)
                .radius(7.0)
                .fill(p.pill_bg)
                .child(
                    text(agent.step_label.clone())
                        .font(ts(10.5, 500.0))
                        .color(p.text_dim),
                ),
        )
        .child(
            row()
                .px(6.5)
                .py(3.5)
                .radius(6.0)
                .fill(p.pill_bg)
                .child(
                    text(agent.source_tag.clone())
                        .font(ts_mono(9.5, 500.0))
                        .color(p.text_muted),
                ),
        );

    el()
        .key(format!("tile-{}", agent.id))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .radius(12.0)
        .clip_rounded(12.0)
        .border(1.0, border_c)
        .hover_border(p.tile_hover_border)
        .hover_scale(1.010)
        .motion(motion::SNAPPY)
        .cursor(Cursor::Grab)
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_drag(move |st: &mut AppState, drag: &mut Drag, tx: &mut Tx| match drag.phase {
            Phase::Down => {
                st.tile_drag_idx = Some(idx);
                st.tile_dragged = false;
                st.drag_origin_cam = st.agents.get(idx).map(|a| a.camera);
                st.drag_is_primary = tx.button() == PointerButton::Primary;
                st.drag_is_pan = !st.drag_is_primary || tx.mods().shift;
                tx.live_only();
            }
            Phase::Move => {
                let moved = st.tile_dragged || drag.dx.hypot(drag.dy) > 4.0;
                if moved {
                    st.tile_dragged = true;
                    let is_pan = st.drag_is_pan;
                    if let Some(origin) = st.drag_origin_cam
                        && let Some(a) = st.agents.get_mut(idx)
                    {
                        a.user_moved_cam = true;
                        if is_pan {
                            a.camera_goal.pan_from(origin, drag.dx, drag.dy);
                        } else {
                            a.camera_goal.orbit_from(origin, drag.dx, drag.dy);
                        }
                        a.camera = a.camera_goal;
                    }
                    tx.live_only();
                }
            }
            Phase::Up => {
                let was_active = st.tile_drag_idx == Some(idx);
                let was_dragged = st.tile_dragged;
                let was_primary = st.drag_is_primary;
                st.clear_drag();
                if was_active && !was_dragged && was_primary {
                    st.expand(idx);
                } else {
                    tx.live_only();
                }
            }
        })
        .on_wheel(move |st: &mut AppState, ev: WheelEvent, tx: &mut Tx| {
            let factor = (1.0 - ev.dy * 0.0035).clamp(0.72, 1.38);
            if let Some(a) = st.agents.get_mut(idx) {
                a.user_moved_cam = true;
                a.camera_goal.zoom_by(factor);
            }
            tx.live_only();
            true
        })
        .on_magnify(move |st: &mut AppState, ev: MagnifyEvent, tx: &mut Tx| {
            let factor = (1.0 / (1.0 + ev.delta).max(0.2)).clamp(0.70, 1.40);
            if let Some(a) = st.agents.get_mut(idx) {
                a.user_moved_cam = true;
                a.camera_goal.zoom_by(factor);
            }
            tx.live_only();
            true
        })
        .child(
            rune::effect(TILE_SLOT_BASE + (idx as u32))
                .key(format!("tile-fx-{}", agent.id))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        )
        .child(top_left)
        .child(top_right)
        .child(bottom_bar)
}

fn expanded_view(idx: usize, agent: &AgentSlot, total: usize, p: &Palette) -> El {
    let dot_c = status_color(agent.status, p);

    let top_left = row()
        .pin(Some(16.0), Some(14.0), None, None)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(7.0)
        .radius(999.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border)
        .child(el().size(7.0, 7.0).radius(3.5).fill(dot_c))
        .child(
            text(format!("r{}", agent.rev))
                .font(ts_mono(11.0, 600.0))
                .color(p.accent),
        )
        .child(
            text(agent.step_label.clone())
                .font(ts(12.0, 500.0))
                .color(p.text),
        )
        .child(
            text(agent.status.label())
                .font(ts_mono(10.0, 600.0))
                .color(dot_c),
        );

    let health_col = if agent.mesh.lint_warnings == 0
        && agent.mesh.watertight_count == agent.mesh.part_count
    {
        p.ok
    } else {
        p.warn
    };
    let top_right = row()
        .pin(None, Some(14.0), Some(16.0), None)
        .items_center()
        .gap(7.0)
        .px(11.0)
        .py(6.5)
        .radius(999.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border)
        .child(el().size(6.0, 6.0).radius(3.0).fill(health_col))
        .child(
            text(format!(
                "{} parts · {} tris · {:.1} ms",
                agent.mesh.part_count,
                fmt_count(agent.mesh.total_tris),
                agent.last_ms
            ))
            .font(ts_mono(10.5, 500.0))
            .color(p.text_dim),
        );

    let prev_idx = if idx == 0 { total - 1 } else { idx - 1 };
    let next_idx = (idx + 1) % total.max(1);

    let mut dock = row()
        .pin(Some(16.0), None, None, Some(16.0))
        .items_center()
        .gap(3.0)
        .padding(4.0)
        .radius(10.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border);

    if total > 1 {
        dock = dock
            .child(
                el()
                    .key("exp-prev")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .hover_fill(p.pill_hover)
                    .press_scale(0.94)
                    .motion(motion::SNAPPY)
                    .on_press(move |st: &mut AppState| st.expand(prev_idx))
                    .child(text("‹").font(ts(13.0, 600.0)).color(p.text_dim)),
            )
            .child(
                text(format!("{}/{}", idx + 1, total))
                    .font(ts_mono(10.5, 500.0))
                    .color(p.text_muted),
            )
            .child(
                el()
                    .key("exp-next")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .hover_fill(p.pill_hover)
                    .press_scale(0.94)
                    .motion(motion::SNAPPY)
                    .on_press(move |st: &mut AppState| st.expand(next_idx))
                    .child(text("›").font(ts(13.0, 600.0)).color(p.text_dim)),
            )
            .child(el().w(1.0).h(14.0).fill(p.pill_border));
    }

    dock = dock
        .child(cam_btn("ISO", CameraPreset::Iso, p))
        .child(cam_btn("Front", CameraPreset::Front, p))
        .child(cam_btn("Right", CameraPreset::Right, p))
        .child(cam_btn("Top", CameraPreset::Top, p))
        .child(el().w(1.0).h(14.0).fill(p.pill_border))
        .child(
            el()
                .key("exp-fit")
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .hover_fill(p.pill_hover)
                .press_scale(0.95)
                .motion(motion::SNAPPY)
                .on_press(|st: &mut AppState| {
                    if let Some(a) = st.expanded_agent_mut() {
                        a.fit_camera(true);
                    }
                })
                .child(text("Fit").font(ts(11.0, 600.0)).color(p.accent)),
        );

    let hint = row()
        .pin(None, None, Some(16.0), Some(16.0))
        .px(10.0)
        .py(6.0)
        .radius(8.0)
        .fill(p.pill_bg)
        .border(1.0, p.pill_border)
        .child(
            text("Drag orbit · Right-drag pan · Scroll zoom · Esc grid")
                .font(ts(10.5, 400.0))
                .color(p.text_muted),
        );

    el()
        .key("expanded-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .cursor(Cursor::Grab)
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_drag(|st: &mut AppState, drag: &mut Drag, tx: &mut Tx| match drag.phase {
            Phase::Down => {
                if let Some(a) = st.expanded_agent_mut() {
                    a.user_moved_cam = true;
                }
                st.drag_origin_cam = st.expanded_agent().map(|a| a.camera);
                st.drag_is_pan = tx.button() != PointerButton::Primary || tx.mods().shift;
                tx.live_only();
            }
            Phase::Move => {
                let is_pan = st.drag_is_pan;
                if let Some(origin) = st.drag_origin_cam
                    && let Some(agent) = st.expanded_agent_mut()
                {
                    if is_pan {
                        agent.camera_goal.pan_from(origin, drag.dx, drag.dy);
                    } else {
                        agent.camera_goal.orbit_from(origin, drag.dx, drag.dy);
                    }
                    agent.camera = agent.camera_goal;
                }
                tx.live_only();
            }
            Phase::Up => {
                st.drag_origin_cam = None;
            }
        })
        .on_wheel(|st: &mut AppState, ev: WheelEvent, tx: &mut Tx| {
            let factor = (1.0 - ev.dy * 0.0035).clamp(0.72, 1.38);
            if let Some(agent) = st.expanded_agent_mut() {
                agent.user_moved_cam = true;
                agent.camera_goal.zoom_by(factor);
            }
            tx.live_only();
            true
        })
        .on_magnify(|st: &mut AppState, ev: MagnifyEvent, tx: &mut Tx| {
            let factor = (1.0 / (1.0 + ev.delta).max(0.2)).clamp(0.70, 1.40);
            if let Some(agent) = st.expanded_agent_mut() {
                agent.user_moved_cam = true;
                agent.camera_goal.zoom_by(factor);
            }
            tx.live_only();
            true
        })
        .child(
            rune::effect(EXPANDED_SLOT)
                .key("expanded-fx")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        )
        .child(top_left)
        .child(top_right)
        .child(dock)
        .child(hint)
}

fn cam_btn(label: &str, preset: CameraPreset, p: &Palette) -> El {
    el()
        .key(format!("cam-{label}"))
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .hover_fill(p.pill_hover)
        .press_scale(0.95)
        .motion(motion::SNAPPY)
        .on_press(move |st: &mut AppState| {
            st.turntable = false;
            if let Some(agent) = st.expanded_agent_mut() {
                agent.camera_goal.apply_preset(preset);
            }
        })
        .child(text(label).font(ts(11.0, 500.0)).color(p.text_dim))
}

fn fmt_count(n: usize) -> String {
    if n >= 10_000 {
        format!("{:.1}k", (n as f64) / 1000.0)
    } else if n >= 1_000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}
