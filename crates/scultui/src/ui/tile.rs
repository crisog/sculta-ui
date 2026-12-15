use rune::tok::motion;
use rune::{El, el, row, text};

use crate::slots::ViewSlot;
use crate::state::{AgentSlot, AgentStatus};

use super::gestures::bind_tile_gestures;
use super::theme::{Palette, srgba, status_color, ts, ts_mono};

pub(super) fn agent_tile(idx: usize, agent: &AgentSlot, p: &Palette) -> El {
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
            row().px(6.5).py(3.5).radius(6.0).fill(p.pill_bg).child(
                text(agent.source_tag.clone())
                    .font(ts_mono(9.5, 500.0))
                    .color(p.text_muted),
            ),
        );

    let tile = el()
        .key(format!("tile-{}", agent.id))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .radius(12.0)
        .clip_rounded(12.0)
        .border(1.0, border_c)
        .hover_border(p.tile_hover_border)
        .hover_scale(1.010)
        .motion(motion::SNAPPY);

    bind_tile_gestures(tile, idx)
        .child(
            rune::effect(
                ViewSlot::Tile(idx)
                    .to_mark()
                    .expect("tile slot index fits in u32"),
            )
            .key(format!("tile-fx-{}", agent.id))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        )
        .child(top_left)
        .child(top_right)
        .child(bottom_bar)
}
