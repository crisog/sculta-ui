use rune::tok::{TextStyle, motion};
use rune::{Color, El, el, text};

use crate::state::AgentStatus;

pub(super) struct Palette {
    pub bg: Color,
    pub bar: Color,
    pub tile_border: Color,
    pub tile_hover_border: Color,
    pub pill_bg: Color,
    pub pill_border: Color,
    pub pill_hover: Color,
    pub text: Color,
    pub text_dim: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_bg: Color,
    pub accent_border: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
}

pub(super) fn srgb(rgb: u32) -> Color {
    Color::srgb(rgb)
}

pub(super) fn srgba(rgb: u32, a: f32) -> Color {
    Color::srgb(rgb).alpha(a)
}

pub(super) fn palette() -> Palette {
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

pub(super) fn ts(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub(super) fn ts_mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).mono()
}

pub(super) fn status_color(status: AgentStatus, p: &Palette) -> Color {
    match status {
        AgentStatus::Connecting | AgentStatus::Working => p.accent,
        AgentStatus::Done => p.ok,
        AgentStatus::Retrying => p.err,
        AgentStatus::Idle => p.text_muted,
    }
}

pub(super) fn toggle_pill(label: &str, active: bool, p: &Palette) -> El {
    el().px(9.0)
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

pub(super) fn fmt_count(n: usize) -> String {
    if n >= 10_000 {
        format!("{:.1}k", (n as f64) / 1000.0)
    } else if n >= 1_000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}
