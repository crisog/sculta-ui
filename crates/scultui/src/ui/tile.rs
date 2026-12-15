use rune::tok::motion;
use rune::{El, Transition, el, row, text};

use crate::slots::ViewSlot;
use crate::state::{AgentSlot, AgentStatus};

use super::gestures::bind_tile_gestures;
use super::theme::{Palette, glass_surface, srgba, status_color, ts, ts_mono};

pub(super) fn agent_tile(idx: usize, agent: &AgentSlot, p: &Palette) -> El {
    let dot_c = status_color(agent.status, p);
    let retrying = agent.status == AgentStatus::Retrying;
    let border_c = if retrying {
        srgba(0xf87171, 0.58)
    } else {
        p.tile_border
    };

    let name_pill = glass_surface(
        row()
            .min_w(0.0)
            .shrink()
            .items_center()
            .gap(6.0)
            .px(8.5)
            .py(4.5)
            .radius(999.0),
        p,
    )
    .child(el().size(6.0, 6.0).radius(3.0).fill(dot_c))
    .child(
        text(agent.display_name.clone())
            .font(ts(11.0, 600.0))
            .color(p.text)
            .single_line()
            .truncate_fade()
            .help_when_truncated(agent.display_name.clone()),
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
    let rev_pill = glass_surface(row().px(7.5).py(4.0).radius(999.0), p)
        .child(text(rev_text).font(ts_mono(10.0, 600.0)).color(rev_col));

    let top_bar = row()
        .pin(Some(9.0), Some(9.0), Some(9.0), None)
        .justify_between()
        .items_center()
        .gap(8.0)
        .child(name_pill)
        .child(rev_pill);

    // Keep the 10-agent wall quiet at rest: reveal the step label smoothly on hover,
    // while keeping errors visible whenever an agent is retrying.
    let step_bar = row()
        .pin(Some(9.0), None, Some(9.0), Some(9.0))
        .items_center()
        .child(
            glass_surface(
                row()
                    .min_w(0.0)
                    .shrink()
                    .items_center()
                    .px(8.5)
                    .py(4.5)
                    .radius(8.0),
                p,
            )
            .group_opacity(if retrying { 1.0 } else { 0.0 }, 1.0)
            .group_motion(motion::SNAPPY, motion::SNAPPY)
            .child(
                text(agent.step_label.clone())
                    .font(ts(10.5, 500.0))
                    .color(if retrying { p.err } else { p.text_dim })
                    .single_line()
                    .truncate_fade(),
            ),
        );

    let tile = el()
        .key(format!("tile-{}", agent.id))
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .radius(12.0)
        .clip_rounded(12.0)
        .border(1.0, border_c)
        .hover_border(p.tile_hover_border)
        .hover_group()
        .press_scale(0.988)
        .motion(motion::SNAPPY)
        .reflow_motion(motion::REFLOW)
        .transition(Transition::scale(0.96).springs(motion::pair::SNAP))
        .matched(format!("agent-card-{}", agent.id))
        .matched_motion(motion::SETTLE);

    bind_tile_gestures(tile, idx)
        .child(
            rune::effect(
                ViewSlot::Tile(idx)
                    .to_mark()
                    .expect("tile slot index fits in u32"),
            )
            .key(format!("tile-fx-{}", agent.id))
            .reflow_motion(motion::REFLOW)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        )
        .child(top_bar)
        .child(step_bar)
}
