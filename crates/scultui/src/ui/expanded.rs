use rune::tok::motion;
use rune::{El, el, row, text};

use crate::slots::ViewSlot;
use crate::state::{AgentSlot, AppState, CameraPreset, Command};

use super::gestures::bind_expanded_gestures;
use super::theme::{Palette, fmt_count, status_color, ts, ts_mono};

pub(super) fn expanded_view(idx: usize, agent: &AgentSlot, total: usize, p: &Palette) -> El {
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

    let health_col =
        if agent.mesh.lint_warnings == 0 && agent.mesh.watertight_count == agent.mesh.part_count {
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
                el().key("exp-prev")
                    .px(8.0)
                    .py(4.0)
                    .radius(6.0)
                    .hover_fill(p.pill_hover)
                    .press_scale(0.94)
                    .motion(motion::SNAPPY)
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
                    .on_press(|st: &mut AppState| {
                        st.fleet.apply_command(Command::FocusNext);
                    })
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
            el().key("exp-fit")
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .hover_fill(p.pill_hover)
                .press_scale(0.95)
                .motion(motion::SNAPPY)
                .on_press(|st: &mut AppState| {
                    st.fleet.apply_command(Command::FitVisible);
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

    let viewport = el().key("expanded-viewport").w_full().grow(1.0).min_h(0.0);

    bind_expanded_gestures(viewport)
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
        .child(dock)
        .child(hint)
}

fn cam_btn(label: &str, preset: CameraPreset, p: &Palette) -> El {
    el().key(format!("cam-{label}"))
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .hover_fill(p.pill_hover)
        .press_scale(0.95)
        .motion(motion::SNAPPY)
        .on_press(move |st: &mut AppState| {
            st.fleet.apply_command(Command::ApplyPreset(preset));
        })
        .child(text(label).font(ts(11.0, 500.0)).color(p.text_dim))
}
