mod expanded;
mod gestures;
mod theme;
mod tile;
mod titlebar;
mod wall;

use rune::{Cursor, Cx, El, col};

use crate::state::AppState;

use self::expanded::expanded_view;
use self::theme::palette;
use self::titlebar::titlebar;
use self::wall::wall_grid_view;

pub const TITLEBAR_H: f32 = 42.0;

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    cx.press_cursor(Cursor::Pointer);
    let p = palette();

    let body = if let Some(idx) = s.fleet.expanded
        && let Some(agent) = s.fleet.agents.get(idx)
    {
        expanded_view(idx, agent, s.fleet.agents.len(), s.expanded_interacted, &p)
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
