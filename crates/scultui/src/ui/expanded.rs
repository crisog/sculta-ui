use rune::tok::motion;
use rune::{El, Transition, el, row, text};

use crate::slots::ViewSlot;
use crate::state::{AgentSlot, AppState, CameraPreset, Command};

use super::gestures::bind_expanded_gestures;
use super::theme::{Palette, fmt_count, glass_surface, status_color, ts, ts_mono};

pub(super) fn expanded_view(
    idx: usize,
    agent: &AgentSlot,
    total: usize,
    interacted: bool,
    p: &Palette,
) -> El {
    let dot_c = status_color(agent.status, p);

    let top_left = glass_surface(
        row()
            .pin(Some(16.0), Some(14.0), None, None)
            .max_w(560.0)
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(7.0)
            .radius(999.0),
        p,
    )
    .child(el().size(7.0, 7.0).radius(3.5).fill(dot_c))
    .child(
        text(format!("r{}", agent.rev))
            .font(ts_mono(11.0, 600.0))
            .color(p.accent),
    )
    .child(
        el().min_w(0.0)
            .shrink()
            .help_when_truncated(agent.step_label.clone())
            .child(
                text(agent.step_label.clone())
                    .font(ts(12.0, 500.0))
                    .color(p.text)
                    .single_line()
                    .truncate_fade(),
            ),
    )
    .child(
        text(agent.status.label())
            .font(ts_mono(10.0, 600.0))
            .color(dot_c),
    );

    let healthy =
        agent.mesh.lint_warnings == 0 && agent.mesh.watertight_count == agent.mesh.part_count;
    let health_col = if healthy { p.ok } else { p.warn };
    let part_noun = if agent.mesh.part_count == 1 {
        "part"
    } else {
        "parts"
    };
    let health_tip = if healthy {
        format!(
            "All {} watertight · 0 lint warnings",
            if agent.mesh.part_count == 1 {
                "1 part".to_string()
            } else {
                format!("{} parts", agent.mesh.part_count)
            }
        )
    } else {
        let warn_noun = if agent.mesh.lint_warnings == 1 {
            "lint warning"
        } else {
            "lint warnings"
        };
        format!(
            "{}/{} watertight · {} {warn_noun}",
            agent.mesh.watertight_count, agent.mesh.part_count, agent.mesh.lint_warnings
        )
    };
    let top_right = glass_surface(
        row()
            .pin(None, Some(14.0), Some(16.0), None)
            .items_center()
            .gap(7.0)
            .px(11.0)
            .py(6.5)
            .radius(999.0),
        p,
    )
    .help(health_tip)
    .child(el().size(6.0, 6.0).radius(3.0).fill(health_col))
    .child(
        text(format!(
            "{} {part_noun} · {} tris · {:.1} ms",
            agent.mesh.part_count,
            fmt_count(agent.mesh.total_tris),
            agent.last_ms
        ))
        .font(ts_mono(10.5, 500.0))
        .color(p.text_dim),
    );

    let mut dock = glass_surface(
        row()
            .pin(Some(16.0), None, None, Some(16.0))
            .items_center()
            .gap(3.0)
            .padding(4.0)
            .radius(10.0),
        p,
    );

    if total > 1 {
        dock = dock
            .child(
                el().key("exp-prev")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .hover_fill(p.pill_hover)
                    .press_scale(0.94)
                    .motion(motion::SNAPPY)
                    .help("Previous agent")
                    .help_keys(["←"])
                    .help_above()
                    .on_press(|st: &mut AppState| {
                        st.fleet.apply_command(Command::FocusPrev);
                    })
                    .child(text("‹").font(ts(13.0, 600.0)).color(p.text_dim)),
            )
            .child(
                text(format!("{}/{}", idx + 1, total))
                    .font(ts_mono(10.5, 500.0))
                    .color(p.text_muted),
            )
            .child(
                el().key("exp-next")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .hover_fill(p.pill_hover)
                    .press_scale(0.94)
                    .motion(motion::SNAPPY)
                    .help("Next agent")
                    .help_keys(["→"])
                    .help_above()
                    .on_press(|st: &mut AppState| {
                        st.fleet.apply_command(Command::FocusNext);
                    })
                    .child(text("›").font(ts(13.0, 600.0)).color(p.text_dim)),
            )
            .child(el().w(1.0).h(14.0).fill(p.pill_border));
    }

    dock = dock
        .child(cam_btn("ISO", "Isometric view", CameraPreset::Iso, p))
        .child(cam_btn("Front", "Front elevation", CameraPreset::Front, p))
        .child(cam_btn("Right", "Right elevation", CameraPreset::Right, p))
        .child(cam_btn("Top", "Top plan view", CameraPreset::Top, p))
        .child(el().w(1.0).h(14.0).fill(p.pill_border))
        .child(
            el().key("exp-fit")
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .hover_fill(p.pill_hover)
                .press_scale(0.95)
                .motion(motion::SNAPPY)
                .help("Fit model to view")
                .help_keys(["F"])
                .help_above()
                .on_press(|st: &mut AppState| {
                    st.expanded_interacted = true;
                    st.fleet.apply_command(Command::FitVisible);
                })
                .child(text("Fit").font(ts(11.0, 600.0)).color(p.accent)),
        );

    let viewport = el()
        .key(format!("expanded-viewport-{}", agent.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .matched(format!("agent-card-{}", agent.id))
        .matched_motion(motion::SETTLE);

    let mut view = bind_expanded_gestures(viewport)
        .child(
            rune::effect(
                ViewSlot::Expanded
                    .to_mark()
                    .expect("expanded slot mark is constant"),
            )
            .key("expanded-fx")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        )
        .child(top_left)
        .child(top_right)
        .child(dock);

    if !interacted {
        let hint = glass_surface(
            row()
                .key("exp-hint")
                .pin(None, None, Some(16.0), Some(16.0))
                .px(10.0)
                .py(6.0)
                .radius(8.0),
            p,
        )
        .transition(Transition::opacity().springs(motion::pair::SNAP))
        .child(
            text("Drag orbit · Right-drag pan · Scroll zoom · Esc grid")
                .font(ts(10.5, 400.0))
                .color(p.text_muted),
        );
        view = view.child(hint);
    }

    view
}

fn cam_btn(label: &str, tip: &str, preset: CameraPreset, p: &Palette) -> El {
    el().key(format!("cam-{label}"))
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .hover_fill(p.pill_hover)
        .press_scale(0.95)
        .motion(motion::SNAPPY)
        .help(tip)
        .help_above()
        .on_press(move |st: &mut AppState| {
            st.expanded_interacted = true;
            st.fleet.apply_command(Command::ApplyPreset(preset));
        })
        .child(text(label).font(ts(11.0, 500.0)).color(p.text_dim))
}
