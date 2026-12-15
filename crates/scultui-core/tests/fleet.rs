use std::sync::Arc;

use scultui_core::{
    AgentStatus, CameraPreset, Command, DragAction, Fleet, MeshBundle, RecordedFrame, RenderMode,
    WatcherEvent, grid_columns,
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
    assert!(fleet.end_drag(0.0, 0.0, [0.0, 0.0], false));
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
    assert!(!fleet.end_drag(0.0, 0.0, [0.0, 0.0], false));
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
    // 7 px stays within the 8 px hysteresis band and does not engage drag.
    assert!(!fleet.move_drag(7.0, 0.0));
    assert_eq!(fleet.active_drag_action(), None);
    // Crossing 8 px engages orbit drag.
    assert!(fleet.move_drag(20.0, -5.0));
    assert_eq!(fleet.active_drag_action(), Some(DragAction::Orbit));
    assert_ne!(fleet.agents[0].camera.yaw, yaw0);
    assert!(!fleet.end_drag(20.0, -5.0, [0.0, 0.0], false));
    assert!(fleet.expanded.is_none());
    assert_eq!(fleet.active_drag_action(), None);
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
    assert!(!fleet.end_drag(1.0, 1.0, [0.0, 0.0], false));
    assert!(fleet.expanded.is_none());
    assert!(!fleet.agents[0].user_moved_cam);
}

#[test]
fn pressed_tile_freezes_turntable_and_honors_cancelled_and_release_displacement() {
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

    // Holding a tile freezes turntable so crossing threshold does not jump back.
    let yaw_down = fleet.agents[0].camera.yaw;
    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    assert!(!fleet.tick_cameras(0.1));
    assert_eq!(fleet.agents[0].camera.yaw, yaw_down);

    // Cancelled primary release must not expand.
    assert!(!fleet.end_drag(0.0, 0.0, [0.0, 0.0], true));
    assert!(fleet.expanded.is_none());

    // Final release displacement past threshold orbits without expanding.
    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    assert!(!fleet.move_drag(2.0, 0.0));
    assert!(!fleet.end_drag(15.0, 0.0, [0.0, 0.0], false));
    assert!(fleet.expanded.is_none());
    assert_ne!(fleet.agents[0].camera.yaw, yaw_down);
}

#[test]
fn preset_disables_turntable_without_locking_auto_fit_and_expanded_drag_is_immediate() {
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
    assert!(fleet.apply_command(Command::Expand(0)));
    assert!(fleet.apply_command(Command::ApplyPreset(CameraPreset::Front)));
    assert!(!fleet.turntable);
    assert!(!fleet.agents[0].user_moved_cam);

    // Non-expanded agent also stopped rotating because global turntable is off.
    let b_yaw = fleet.agents[1].camera.yaw;
    fleet.tick_cameras(0.05);
    assert_eq!(fleet.agents[1].camera.yaw, b_yaw);

    // Expanded drag moves immediately even below the tile threshold.
    fleet.begin_expanded_drag(DragAction::Orbit);
    let a_yaw = fleet.agents[0].camera.yaw;
    assert!(fleet.move_drag(2.0, 0.0));
    assert_ne!(fleet.agents[0].camera.yaw, a_yaw);
    assert!(!fleet.end_drag(2.0, 0.0, [0.0, 0.0], false));

    // FocusNext/FocusPrev/Collapse preserve manual cameras and restore auto-framed tile framing.
    assert!(fleet.apply_command(Command::FocusNext));
    assert_eq!(fleet.expanded, Some(1));
    let focus_dist_b = fleet.agents[1].camera_goal.distance;
    assert!(fleet.apply_command(Command::Collapse));
    assert!(fleet.agents[1].camera_goal.distance > focus_dist_b);
    assert!(fleet.agents[0].user_moved_cam);

    // Idempotent render mode command is still consumed as handled.
    let cur = fleet.render_mode;
    assert!(fleet.apply_command(Command::SetRenderMode(cur)));
    assert!(fleet.apply_command(Command::SetRenderMode(RenderMode::XRay)));
}

#[test]
fn reset_cancels_active_drag_and_clears_last_ms() {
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
    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    fleet.apply_watcher_event(
        WatcherEvent::Reset {
            agent_id: "a".into(),
        },
        1.0,
    );
    assert_eq!(fleet.agents[0].last_ms, 0.0);
    assert!(!fleet.move_drag(30.0, 0.0));
    assert!(!fleet.end_drag(0.0, 0.0, [0.0, 0.0], false));
    assert!(fleet.expanded.is_none());
    assert!(!fleet.agents[0].user_moved_cam);
}

#[test]
fn orbit_release_carries_momentum_and_stops_on_regrab() {
    let mut fleet = Fleet::new();
    fleet.turntable = false;
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(1),
        },
        0.0,
    );

    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    assert!(fleet.move_drag(25.0, 0.0));
    let yaw_at_release = fleet.agents[0].camera.yaw;
    assert!(!fleet.end_drag(25.0, 0.0, [400.0, 0.0], false));

    // Positive +x pointer flick yields negative yaw velocity matching orbit_from sign.
    assert!(fleet.tick_cameras(0.016));
    let yaw_after_glide = fleet.agents[0].camera.yaw;
    assert!(yaw_after_glide < yaw_at_release);

    // Grabbing mid-glide immediately cancels momentum so the model freezes under the pointer.
    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    assert_eq!(fleet.agents[0].orbit_vel, [0.0, 0.0]);
    assert!(!fleet.tick_cameras(0.016));
    assert_eq!(fleet.agents[0].camera.yaw, yaw_after_glide);
    assert!(!fleet.end_drag(0.0, 0.0, [0.0, 0.0], true));

    // Uninterrupted momentum settles to zero cleanly.
    fleet.begin_tile_drag(0, DragAction::Orbit, true);
    assert!(fleet.move_drag(25.0, 0.0));
    assert!(!fleet.end_drag(25.0, 0.0, [300.0, 0.0], false));
    for _ in 0..120 {
        fleet.tick_cameras(0.016);
    }
    assert_eq!(fleet.agents[0].orbit_vel, [0.0, 0.0]);
    assert!(!fleet.tick_cameras(0.016));
}

#[test]
fn zoom_rubber_bands_at_bounds_and_settles_back() {
    let mut fleet = Fleet::new();
    fleet.turntable = false;
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(1),
        },
        0.0,
    );
    let (min_d, _) = fleet.agents[0].camera_goal.zoom_bounds();
    for _ in 0..30 {
        fleet.zoom_agent(0, 0.72);
    }
    // Softly yields below min_d without collapsing to zero.
    assert!(fleet.agents[0].camera_goal.distance < min_d);
    assert!(fleet.agents[0].camera_goal.distance >= min_d * 0.65 - 1e-5);

    // Rebounds back cleanly to min_d over subsequent frames.
    assert!(fleet.tick_cameras(0.016));
    for _ in 0..120 {
        fleet.tick_cameras(0.016);
    }
    assert!((fleet.agents[0].camera_goal.distance - min_d).abs() < 1e-3);
    assert!((fleet.agents[0].camera.distance - min_d).abs() < 1e-3);
}

#[test]
fn replay_finishes_even_under_incoming_frames_and_picks_earliest_wake_deadline() {
    let mut fleet = Fleet::new();
    fleet.turntable = false;
    for r in 1..=2 {
        fleet.apply_watcher_event(
            WatcherEvent::Frame {
                agent_id: "a".into(),
                display_name: "A".into(),
                source_tag: "a".into(),
                frame: frame(r),
            },
            r as f64,
        );
    }
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "b".into(),
            display_name: "B".into(),
            source_tag: "b".into(),
            frame: frame(1),
        },
        1.0,
    );

    assert!(fleet.apply_command(Command::StartReplay));
    // Pending replay requests one frame so poll arms it.
    assert!(fleet.tick_cameras(0.016));

    // Arm at t=5.0: replay wake (0.55s) is earlier than agent b's cooling wake (6.0s).
    let armed = fleet.tick(5.0);
    assert!((armed.next_wake_secs.unwrap() - 0.55).abs() < 1e-3);
    // Once scheduled and cameras settled with Orbit off, no continuous render is needed!
    assert!(!fleet.tick_cameras(0.016));

    // A new live frame arrives during replay.
    fleet.apply_watcher_event(
        WatcherEvent::Frame {
            agent_id: "a".into(),
            display_name: "A".into(),
            source_tag: "a".into(),
            frame: frame(3),
        },
        5.2,
    );
    assert_eq!(fleet.agents[0].rev, 1);

    // Replay completes its snapshotted step and rejoins live rev 3.
    let done = fleet.tick(5.6);
    assert!(done.changed);
    assert!(!fleet.is_replaying());
    assert_eq!(fleet.agents[0].rev, 3);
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
