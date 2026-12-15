use rune::tok::{TextStyle, motion};
use rune::{BackdropBlur, Color, El, Shadow, el, text};

use crate::state::AgentStatus;

pub(super) struct Palette {
    pub bg: Color,
    pub bar: Color,
    pub bar_border: Color,
    pub tile_border: Color,
    pub tile_hover_border: Color,
    pub pill_bg: Color,
    pub glass_bg: Color,
    pub pill_border: Color,
    pub pill_hover: Color,
    pub specular_top: Color,
    pub glass_shadow: Color,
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
        bar_border: srgba(0xffffff, 0.06),
        tile_border: srgba(0x2a3548, 0.68),
        tile_hover_border: srgba(0x38bdf8, 0.82),
        pill_bg: srgba(0x0b0f17, 0.78),
        glass_bg: srgba(0x0b1019, 0.62),
        pill_border: srgba(0x3a4a64, 0.52),
        pill_hover: srgba(0x1b2536, 0.88),
        specular_top: srgba(0xffffff, 0.08),
        glass_shadow: srgba(0x000000, 0.36),
        text: srgb(0xeef3fa),
        text_dim: srgb(0xa8b6cb),
        text_muted: srgb(0x6d7c94),
        accent: srgb(0x38bdf8),
        accent_bg: srgba(0x124669, 0.68),
        accent_border: srgba(0x38bdf8, 0.72),
        ok: srgb(0x34d399),
        warn: srgb(0xfbbf24),
        err: srgb(0xf87171),
    }
}

pub(super) fn ts(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// Display heading with tighter size-specific tracking.
pub(super) fn ts_display(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).tracking(-0.015 * size)
}

/// Monospace with OpenType tabular figures so live counters never jitter.
pub(super) fn ts_mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).mono().features("'tnum' 1")
}

/// Sans text with OpenType tabular figures for counts inside labels.
pub(super) fn ts_num(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).features("'tnum' 1")
}

/// Translucent frosted-glass surface for floating overlays over the 3D Metal canvas.
pub(super) fn glass_surface(node: El, p: &Palette) -> El {
    node.backdrop_blur(BackdropBlur::new(14.0).saturate(1.35))
        .fill(p.glass_bg)
        .border(1.0, p.pill_border)
        .box_shadow(Shadow {
            x: 0.0,
            y: 1.0,
            blur: 0.0,
            spread: 0.0,
            color: p.specular_top,
            inset: true,
        })
        .shadow(4.0, 14.0, p.glass_shadow)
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
