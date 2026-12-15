use rune::{Cursor, Drag, El, MagnifyEvent, Phase, PointerButton, Tx, WheelEvent};

use crate::state::{AppState, DragAction};

fn drag_action(tx: &Tx) -> (DragAction, bool) {
    let is_primary = tx.button() == PointerButton::Primary;
    let action = if !is_primary || tx.mods().shift {
        DragAction::Pan
    } else {
        DragAction::Orbit
    };
    (action, is_primary)
}

fn wheel_zoom_factor(dy: f32) -> f32 {
    (1.0 - dy * 0.0035).clamp(0.72, 1.38)
}

fn magnify_zoom_factor(delta: f32) -> f32 {
    (1.0 / (1.0 + delta).max(0.2)).clamp(0.70, 1.40)
}

fn drag_cursor(action: DragAction) -> Cursor {
    match action {
        DragAction::Orbit => Cursor::Grabbing,
        DragAction::Pan => Cursor::AllScroll,
    }
}

pub(super) fn bind_tile_gestures(el: El, idx: usize) -> El {
    el.cursor(Cursor::Grab)
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_drag(
            move |st: &mut AppState, drag: &mut Drag, tx: &mut Tx| match drag.phase {
                Phase::Down => {
                    let (action, is_primary) = drag_action(tx);
                    st.fleet.begin_tile_drag(idx, action, is_primary);
                    tx.live_only();
                }
                Phase::Move => {
                    if st.fleet.move_drag(drag.dx, drag.dy)
                        && let Some(action) = st.fleet.active_drag_action()
                    {
                        tx.set_cursor(Some(drag_cursor(action)));
                    }
                    tx.live_only();
                }
                Phase::Up => {
                    tx.set_cursor(None);
                    if !st
                        .fleet
                        .end_drag(drag.dx, drag.dy, drag.velocity(), drag.cancelled())
                    {
                        tx.live_only();
                    }
                }
            },
        )
        .on_wheel(move |st: &mut AppState, ev: WheelEvent, tx: &mut Tx| {
            st.fleet.zoom_agent(idx, wheel_zoom_factor(ev.dy));
            tx.live_only();
            true
        })
        .on_magnify(move |st: &mut AppState, ev: MagnifyEvent, tx: &mut Tx| {
            st.fleet.zoom_agent(idx, magnify_zoom_factor(ev.delta));
            tx.live_only();
            true
        })
}

pub(super) fn bind_expanded_gestures(el: El) -> El {
    el.cursor(Cursor::Grab)
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_drag(
            |st: &mut AppState, drag: &mut Drag, tx: &mut Tx| match drag.phase {
                Phase::Down => {
                    let (action, _) = drag_action(tx);
                    st.fleet.begin_expanded_drag(action);
                    tx.set_cursor(Some(drag_cursor(action)));
                    tx.live_only();
                }
                Phase::Move => {
                    st.fleet.move_drag(drag.dx, drag.dy);
                    if !st.expanded_interacted {
                        st.expanded_interacted = true;
                    } else {
                        tx.live_only();
                    }
                }
                Phase::Up => {
                    tx.set_cursor(None);
                    st.fleet
                        .end_drag(drag.dx, drag.dy, drag.velocity(), drag.cancelled());
                    tx.live_only();
                }
            },
        )
        .on_wheel(|st: &mut AppState, ev: WheelEvent, tx: &mut Tx| {
            if let Some(exp_idx) = st.fleet.expanded {
                st.fleet.zoom_agent(exp_idx, wheel_zoom_factor(ev.dy));
            }
            if !st.expanded_interacted {
                st.expanded_interacted = true;
            } else {
                tx.live_only();
            }
            true
        })
        .on_magnify(|st: &mut AppState, ev: MagnifyEvent, tx: &mut Tx| {
            if let Some(exp_idx) = st.fleet.expanded {
                st.fleet.zoom_agent(exp_idx, magnify_zoom_factor(ev.delta));
            }
            if !st.expanded_interacted {
                st.expanded_interacted = true;
            } else {
                tx.live_only();
            }
            true
        })
}
