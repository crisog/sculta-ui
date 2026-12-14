use std::sync::Arc;

use scultui_core::{
    AgentStatus, Command, DragAction, Fleet, MeshBundle, RecordedFrame, WatcherEvent, grid_columns,
};

fn frame(rev: u64) -> RecordedFrame {
    RecordedFrame {
        rev,
        step_label: format!("step {rev}"),
        elapsed_ms: 1.0,
        status: AgentStatus::Working,
        mesh: Arc::new(MeshBundle {
            bounds_min: [-1.0, -1.0, 0.0],
            bounds_max: [1.0, 1.0, 2.0],
            total_tris: 12,
            part_count: 1,
            watertight_count: 1,
            ..MeshBundle::default()
        }),
    }
}

#[test]
fn replay_arms_from_live_clock_and_advances_frames_in_order() {
    let mut fleet = Fleet::new();
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(1),
        },
        1.0,
    );
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(2),
        },
        2.0,
    );

    // App sits idle until t=50.0, then user clicks Replay.
    assert!(fleet.apply_command(Command::StartReplay));
    assert_eq!(fleet.agents[0].rev, 1);

    // First tick arms the deadline relative to t=50.0 without skipping frame 0!
    let t1 = fleet.tick(50.0);
    assert!(!t1.changed);
    assert_eq!(fleet.agents[0].rev, 1);
    let wake = t1.next_wake_secs.expect("must schedule replay wake");
    assert!((wake - 0.55).abs() < 1e-3);

    // Tick after deadline advances to rev 2 and ends replay.
    let t2 = fleet.tick(50.60);
    assert!(t2.changed);
    assert_eq!(fleet.agents[0].rev, 2);
    assert!(!fleet.is_replaying());
}

#[test]
fn working_agent_cools_to_idle_with_exact_wake_deadline() {
    let mut fleet = Fleet::new();
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(1),
        },
        10.0,
    );
    let mid = fleet.tick(14.0);
    assert!(!mid.changed);
    assert_eq!(fleet.agents[0].status, AgentStatus::Working);
    assert!((mid.next_wake_secs.unwrap() - 6.0).abs() < 1e-3);

    let done = fleet.tick(20.0);
    assert!(done.changed);
    assert_eq!(fleet.agents[0].status, AgentStatus::Idle);
    assert!(done.next_wake_secs.is_none());
}

#[test]
fn gesture_tracks_stable_agent_id_across_removals_and_distinguishes_click_vs_drag() {
    let mut fleet = Fleet::new();
    for id in ["a", "b"] {
        fleet.apply_watcher_event(
            WatcherEvent::Frame {
                agent_id: id.into(),
                display_name: id.to_uppercase(),
                source_tag: id.into(),
                frame: frame(1),
            },
            0.0,
        );
    }

    // Press on tile 1 ("b"), then remove tile 0 ("a") mid-press: release must STILL expand "b" (now idx 0)!
    fleet.begin_tile_drag(1, DragAction::Orbit, true);
    fleet.apply_watcher_event(
        WatcherEvent::Removed {
            agent_id: "a".into(),
        },
        1.0,
    );
    assert!(fleet.end_drag());
    assert_eq!(fleet.expanded, Some(0));
    assert_eq!(fleet.expanded_agent().unwrap().id, "b");

    // Removing the pressed agent itself cancels the gesture cleanly.
    fleet.apply_command(Command::Collapse);
    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    fleet.apply_watcher_event(
        WatcherEvent::Removed {
            agent_id: "b".into(),
        },
        2.0,
    );
    assert!(!fleet.end_drag());
    assert!(fleet.expanded.is_none());
}

#[test]
fn tile_drag_over_threshold_orbits_without_expanding() {
    let mut fleet = Fleet::new();
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(1),
        },
        0.0,
    );
    let yaw0 = fleet.agents[0].camera.yaw;
    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    assert!(!fleet.move_drag(2.0, 1.0));
    assert!(fleet.move_drag(20.0, -5.0));
    assert_ne!(fleet.agents[0].camera.yaw, yaw0);
    assert!(!fleet.end_drag());
    assert!(fleet.expanded.is_none());
}

#[test]
fn secondary_click_below_threshold_neither_expands_nor_disables_orbit() {
    let mut fleet = Fleet::new();
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(1),
        },
        0.0,
    );
    fleet.begin_tile_drag(0, DragAction::Pan, false);
    assert!(!fleet.move_drag(1.0, 1.0));
    assert!(!fleet.end_drag());
    assert!(fleet.expanded.is_none());
    assert!(!fleet.agents[0].user_moved_cam);
}

#[test]
fn grid_columns_matches_responsive_wall_breakpoints() {
    assert_eq!(grid_columns(0), 1);
    assert_eq!(grid_columns(1), 1);
    assert_eq!(grid_columns(2), 2);
    assert_eq!(grid_columns(4), 2);
    assert_eq!(grid_columns(6), 3);
    assert_eq!(grid_columns(8), 4);
    assert_eq!(grid_columns(9), 3);
    assert_eq!(grid_columns(10), 5);
    assert_eq!(grid_columns(12), 4);
    assert_eq!(grid_columns(15), 5);
}
