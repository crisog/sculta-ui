use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use scultui_core::{SessionWatcher, WatchConfig, WatcherEvent, spawn_watcher};

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "scultui-test-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn watcher_preserves_nested_brace_split_and_handles_deletes() {
    let dir = TempDir::new("nested-brace");
    let mut watcher = SessionWatcher::new(WatchConfig::Directory(dir.0.clone()));

    assert!(watcher.scan_once().is_empty());
    fs::write(dir.0.join(".hidden.jsonl"), "{}\n").unwrap();
    assert!(watcher.scan_once().is_empty());

    // Pause right after a nested closing brace `}` before the outer `}\n` arrives.
    let journal = dir.0.join("forge.jsonl");
    fs::write(
        &journal,
        r#"{"t":1,"tool":"eval","ms":1.0,"ok":true,"args":{"code":"a = box(1,1,1)"}"#,
    )
    .unwrap();
    let evs = watcher.scan_once();
    assert_eq!(evs.len(), 1);
    assert!(matches!(evs[0], WatcherEvent::Online { .. }));

    // Complete the outer object with newline -> emits exactly one Frame.
    let mut f = OpenOptions::new().append(true).open(&journal).unwrap();
    writeln!(f, "}}").unwrap();
    let evs = watcher.scan_once();
    assert_eq!(evs.len(), 1);
    assert!(matches!(
        &evs[0],
        WatcherEvent::Frame { frame, .. } if frame.mesh.total_tris == 12
    ));

    fs::remove_file(&journal).unwrap();
    let evs = watcher.scan_once();
    assert_eq!(evs.len(), 1);
    assert!(matches!(evs[0], WatcherEvent::Removed { .. }));
}

#[test]
fn watcher_detects_same_inode_truncate_and_equal_or_larger_regrow() {
    let dir = TempDir::new("same-inode-regrow");
    let mut watcher = SessionWatcher::new(WatchConfig::Directory(dir.0.clone()));
    let journal = dir.0.join("agent.jsonl");

    // Original scene: box(1, 1, 1) -> height 1.0
    fs::write(
        &journal,
        "{\"t\":1,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"a = box(1,1,1)\"}}\n",
    )
    .unwrap();
    let evs = watcher.scan_once();
    assert!(evs.iter().any(|e| matches!(e, WatcherEvent::Frame { .. })));

    // Same-inode O_TRUNC overwrite with EQUAL-length replacement: height 9.0 (must reset & replace!)
    let mut f = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&journal)
        .unwrap();
    f.write_all(
        b"{\"t\":1,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"b = box(1,1,9)\"}}\n",
    )
    .unwrap();
    drop(f);

    let evs = watcher.scan_once();
    assert!(
        evs.iter().any(|e| matches!(e, WatcherEvent::Reset { .. })),
        "equal-length same-inode rewrite must trigger Reset"
    );
    let last_frame = evs
        .iter()
        .find_map(|e| match e {
            WatcherEvent::Frame { frame, .. } => Some(frame),
            _ => None,
        })
        .expect("replacement frame emitted");
    assert_eq!(last_frame.mesh.part_count, 1);
    assert!(
        (last_frame.mesh.bounds_max[2] - last_frame.mesh.bounds_min[2] - 9.0).abs() < 1e-3,
        "replacement geometry must exclude original scene"
    );
}

#[test]
fn watcher_skips_invalid_utf8_record_and_handles_split_multibyte_utf8() {
    let dir = TempDir::new("utf8");
    let mut watcher = SessionWatcher::new(WatchConfig::Directory(dir.0.clone()));
    let journal = dir.0.join("stream.jsonl");

    // Valid line -> invalid UTF-8 line -> valid line: invalid line must NOT stall later records.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(
        b"{\"t\":1,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"a = box(1,1,1)\"}}\n",
    );
    bytes.extend_from_slice(b"\xff\xfe bad utf8 \n");
    bytes.extend_from_slice(
        b"{\"t\":2,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"b = box(2,2,2)\"}}\n",
    );
    fs::write(&journal, &bytes).unwrap();

    let evs = watcher.scan_once();
    let frames: Vec<_> = evs
        .iter()
        .filter_map(|e| match e {
            WatcherEvent::Frame { frame, .. } => Some(frame),
            _ => None,
        })
        .collect();
    assert_eq!(
        frames.len(),
        2,
        "both valid lines around invalid UTF-8 must replay"
    );

    // Split a multibyte UTF-8 character (`é` = [0xC3, 0xA9]) across two writes.
    let mut f = OpenOptions::new().append(true).open(&journal).unwrap();
    f.write_all(
        b"{\"t\":3,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"# caf\xc3",
    )
    .unwrap();
    drop(f);
    assert!(watcher.scan_once().is_empty());

    let mut f = OpenOptions::new().append(true).open(&journal).unwrap();
    f.write_all(b"\xa9\\nc = box(1,1,3)\"}}\n").unwrap();
    drop(f);
    let evs = watcher.scan_once();
    assert_eq!(evs.len(), 1);
    assert!(matches!(
        &evs[0],
        WatcherEvent::Frame { frame, .. } if frame.step_label.contains("café")
    ));
}

#[cfg(unix)]
#[test]
fn watcher_detects_atomic_replacement_even_when_larger() {
    let dir = TempDir::new("atomic");
    let mut watcher = SessionWatcher::new(WatchConfig::Directory(dir.0.clone()));
    let journal = dir.0.join("agent.jsonl");

    fs::write(
        &journal,
        "{\"t\":1,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"a = box(1,1,1)\"}}\n",
    )
    .unwrap();
    let evs = watcher.scan_once();
    assert!(evs.iter().any(|e| matches!(e, WatcherEvent::Frame { .. })));

    let tmp = dir.0.join(".tmp_replace");
    fs::write(
        &tmp,
        "{\"t\":1,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"big_part_name = box(3,3,3)\"}}\n{\"t\":2,\"tool\":\"inspect\",\"ms\":0.2,\"ok\":true,\"args\":{}}\n",
    )
    .unwrap();
    fs::rename(&tmp, &journal).unwrap();

    let evs = watcher.scan_once();
    assert!(evs.iter().any(|e| matches!(e, WatcherEvent::Reset { .. })));
    assert!(evs.iter().any(|e| matches!(e, WatcherEvent::Frame { .. })));
}

#[test]
fn failed_directory_scan_preserves_live_agents() {
    let dir = TempDir::new("scan-err");
    let sub = dir.0.join("sessions");
    fs::create_dir_all(&sub).unwrap();
    let mut watcher = SessionWatcher::new(WatchConfig::Directory(sub.clone()));

    fs::write(sub.join("hero.sculta"), "a = box(1,1,1)\n").unwrap();
    let evs = watcher.scan_once();
    assert!(evs.iter().any(|e| matches!(e, WatcherEvent::Online { .. })));

    fs::remove_dir_all(&sub).unwrap();
    assert!(watcher.scan_once().is_empty());
}

#[cfg(unix)]
#[test]
fn unreadable_nested_directory_preserves_live_agent_without_reonline() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new("nested-perm");
    let nested = dir.0.join("agent-1");
    fs::create_dir_all(&nested).unwrap();
    let journal = nested.join("session.jsonl");
    fs::write(
        &journal,
        "{\"t\":1,\"tool\":\"eval\",\"ms\":1.0,\"ok\":true,\"args\":{\"code\":\"a = box(1,1,1)\"}}\n",
    )
    .unwrap();

    let mut watcher = SessionWatcher::new(WatchConfig::Directory(dir.0.clone()));
    let evs = watcher.scan_once();
    assert!(evs.iter().any(|e| matches!(e, WatcherEvent::Online { .. })));

    // Remove read+exec permissions on nested directory (if not running as root).
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o000)).unwrap();
    let is_still_readable = fs::read_dir(&nested).is_ok();
    if !is_still_readable {
        let evs_denied = watcher.scan_once();
        assert!(
            !evs_denied
                .iter()
                .any(|e| matches!(e, WatcherEvent::Removed { .. })),
            "permission error on nested dir must not emit Removed"
        );
    }
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o755)).unwrap();

    if !is_still_readable {
        let evs_restored = watcher.scan_once();
        assert!(
            !evs_restored
                .iter()
                .any(|e| matches!(e, WatcherEvent::Online { .. })),
            "restoring access must resume existing agent without emitting new Online"
        );
    }
}

#[test]
fn watcher_handle_drop_does_not_deadlock_on_full_channel_with_live_receiver() {
    let dir = TempDir::new("full-drop");
    let journal = dir.0.join("busy.jsonl");
    let mut lines = String::new();
    for i in 1..=20 {
        lines.push_str(&format!(
            "{{\"t\":{i},\"tool\":\"inspect\",\"ms\":0.1,\"ok\":true,\"args\":{{}}}}\n"
        ));
    }
    fs::write(&journal, lines).unwrap();

    // Capacity-1 channel with live, undrained receiver: worker fills channel and blocks on event #2.
    let (tx, _rx_kept_alive) = mpsc::sync_channel(1);
    let handle = spawn_watcher(WatchConfig::Directory(dir.0.clone()), tx, || {});
    std::thread::sleep(Duration::from_millis(60));

    let t0 = Instant::now();
    drop(handle);
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "dropping WatcherHandle with a full channel and live receiver must not deadlock"
    );
}
