use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use crate::agent::RecordedFrame;
use crate::session::{SessionReplay, derive_agent_labels};

/// Number of trailing consumed bytes fingerprinted to detect same-inode truncate+regrow.
const TAIL_FINGERPRINT_WINDOW: usize = 256;

#[derive(Clone, Debug)]
pub enum WatcherEvent {
    Online {
        agent_id: String,
        display_name: String,
        source_tag: String,
    },
    Reset {
        agent_id: String,
    },
    Frame {
        agent_id: String,
        display_name: String,
        source_tag: String,
        frame: RecordedFrame,
    },
    Removed {
        agent_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchConfig {
    Directory(PathBuf),
    Files(Vec<PathBuf>),
}

impl WatchConfig {
    pub fn display_path(&self) -> String {
        match self {
            Self::Directory(dir) => shorten_home(dir),
            Self::Files(files) if files.len() == 1 => shorten_home(&files[0]),
            Self::Files(files) => format!("{} watched files", files.len()),
        }
    }
}

fn shorten_home(path: &Path) -> String {
    let full = path.to_string_lossy();
    if let Ok(home) = std::env::var("HOME")
        && let Some(rest) = full.strip_prefix(&home)
    {
        return format!("~{rest}");
    }
    full.into_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    created: Option<SystemTime>,
}

fn file_identity(meta: &std::fs::Metadata) -> FileIdentity {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        FileIdentity {
            dev: meta.dev(),
            ino: meta.ino(),
        }
    }
    #[cfg(not(unix))]
    {
        FileIdentity {
            created: meta.created().ok(),
        }
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn fingerprint_tail(file: &mut File, offset: u64) -> io::Result<Option<(usize, u64)>> {
    if offset == 0 {
        return Ok(None);
    }
    let window = (offset as usize).min(TAIL_FINGERPRINT_WINDOW);
    let start = offset - window as u64;
    file.seek(SeekFrom::Start(start))?;
    let mut buf = vec![0u8; window];
    file.read_exact(&mut buf)?;
    Ok(Some((window, fnv1a_64(&buf))))
}

enum SourceState {
    Journal {
        offset: u64,
        identity: Option<FileIdentity>,
        /// `(window_len, fnv1a_64)` of the bytes immediately preceding `offset`.
        tail_fingerprint: Option<(usize, u64)>,
    },
    Script {
        modified: Option<SystemTime>,
        content: String,
    },
}

struct TrackedFile {
    replay: SessionReplay,
    source: SourceState,
}

struct DiscoveryResult {
    candidates: Vec<PathBuf>,
    /// Directories or paths whose observation failed with a non-NotFound I/O error.
    failed_scopes: Vec<PathBuf>,
}

/// Synchronous, testable filesystem session scanner and incremental journal tailer.
pub struct SessionWatcher {
    config: WatchConfig,
    tracked: HashMap<PathBuf, TrackedFile>,
}

impl SessionWatcher {
    pub fn new(config: WatchConfig) -> Self {
        if let WatchConfig::Directory(dir) = &config
            && let Err(err) = std::fs::create_dir_all(dir)
        {
            eprintln!(
                "scultui: could not create sessions directory {}: {err}",
                dir.display()
            );
        }
        Self {
            config,
            tracked: HashMap::new(),
        }
    }

    /// Perform one synchronous scan pass, collecting all resulting events.
    pub fn scan_once(&mut self) -> Vec<WatcherEvent> {
        let mut events = Vec::new();
        self.scan_with(|ev| {
            events.push(ev);
            true
        });
        events
    }

    /// Stream scan events to `emit` as they are produced. Returning `false` from `emit`
    /// stops the scan immediately (used for backpressure and cancellation).
    pub fn scan_with(&mut self, mut emit: impl FnMut(WatcherEvent) -> bool) -> bool {
        let discovery = match &self.config {
            WatchConfig::Directory(dir) => match scan_session_dir(dir) {
                Ok(res) => res,
                Err(err) => {
                    eprintln!("scultui: skipping failed scan of {}: {err}", dir.display());
                    return true;
                }
            },
            WatchConfig::Files(files) => discover_explicit_files(files),
        };

        let active_set: HashSet<PathBuf> = discovery.candidates.iter().cloned().collect();

        // Only remove tracked paths when absence is confirmed (NotFound) and not masked by
        // a failed directory/metadata observation.
        let mut removed: Vec<PathBuf> = self
            .tracked
            .keys()
            .filter(|p| !active_set.contains(*p))
            .filter(|p| {
                !discovery
                    .failed_scopes
                    .iter()
                    .any(|scope| p.starts_with(scope))
            })
            .filter(|p| is_confirmed_absent(p))
            .cloned()
            .collect();
        removed.sort();
        for path in removed {
            self.tracked.remove(&path);
            if !emit(WatcherEvent::Removed {
                agent_id: path.to_string_lossy().to_string(),
            }) {
                return false;
            }
        }

        for path in discovery.candidates {
            let agent_id = path.to_string_lossy().to_string();
            let (display_name, source_tag) = derive_agent_labels(&path);
            let is_script = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("sculta"));

            let is_new = !self.tracked.contains_key(&path);
            let entry = self
                .tracked
                .entry(path.clone())
                .or_insert_with(|| TrackedFile {
                    replay: SessionReplay::new(),
                    source: if is_script {
                        SourceState::Script {
                            modified: None,
                            content: String::new(),
                        }
                    } else {
                        SourceState::Journal {
                            offset: 0,
                            identity: None,
                            tail_fingerprint: None,
                        }
                    },
                });

            if is_new
                && !emit(WatcherEvent::Online {
                    agent_id: agent_id.clone(),
                    display_name: display_name.clone(),
                    source_tag: source_tag.clone(),
                })
            {
                return false;
            }

            match &mut entry.source {
                SourceState::Journal {
                    offset,
                    identity,
                    tail_fingerprint,
                } => {
                    let Ok(mut file) = File::open(&path) else {
                        continue;
                    };
                    let Ok(meta) = file.metadata() else {
                        continue;
                    };
                    let len = meta.len();
                    let cur_id = file_identity(&meta);
                    let replaced = identity.is_some_and(|prev| prev != cur_id);

                    let continuity_broken = if !replaced && len >= *offset && *offset > 0 {
                        match (
                            tail_fingerprint.as_ref(),
                            fingerprint_tail(&mut file, *offset),
                        ) {
                            (
                                Some(&(expected_len, expected_hash)),
                                Ok(Some((actual_len, actual_hash))),
                            ) => expected_len != actual_len || expected_hash != actual_hash,
                            (_, Err(_)) => continue,
                            _ => false,
                        }
                    } else {
                        false
                    };

                    if replaced || len < *offset || continuity_broken {
                        *offset = 0;
                        *identity = Some(cur_id);
                        *tail_fingerprint = None;
                        entry.replay = SessionReplay::new();
                        if !emit(WatcherEvent::Reset {
                            agent_id: agent_id.clone(),
                        }) {
                            return false;
                        }
                    } else if identity.is_none() {
                        *identity = Some(cur_id);
                    }

                    if file.seek(SeekFrom::Start(*offset)).is_ok() {
                        let mut reader = BufReader::new(file);
                        let mut raw_line = Vec::new();
                        let mut consumed_any = false;
                        loop {
                            raw_line.clear();
                            match reader.read_until(b'\n', &mut raw_line) {
                                Ok(0) => break,
                                Ok(n) => {
                                    // Require newline terminator so partial JSON objects (including
                                    // nested `}` or split multibyte UTF-8) are never lost.
                                    if !raw_line.ends_with(b"\n") {
                                        break;
                                    }
                                    *offset += n as u64;
                                    consumed_any = true;
                                    match std::str::from_utf8(&raw_line) {
                                        Ok(line_str) => {
                                            match entry.replay.apply_mcp_journal_line(line_str) {
                                                Ok(Some(frame)) => {
                                                    if !emit(WatcherEvent::Frame {
                                                        agent_id: agent_id.clone(),
                                                        display_name: display_name.clone(),
                                                        source_tag: source_tag.clone(),
                                                        frame,
                                                    }) {
                                                        // Persist fingerprint up to current offset before yielding.
                                                        let mut f = reader.into_inner();
                                                        if let Ok(fp) =
                                                            fingerprint_tail(&mut f, *offset)
                                                        {
                                                            *tail_fingerprint = fp;
                                                        }
                                                        return false;
                                                    }
                                                }
                                                Ok(None) => {}
                                                Err(err) => {
                                                    eprintln!(
                                                        "scultui: {} (offset {}): {err}",
                                                        path.display(),
                                                        *offset
                                                    );
                                                }
                                            }
                                        }
                                        Err(err) => {
                                            eprintln!(
                                                "scultui: {} (offset {}): invalid UTF-8 record: {err}",
                                                path.display(),
                                                *offset
                                            );
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                        if consumed_any {
                            let mut f = reader.into_inner();
                            if let Ok(fp) = fingerprint_tail(&mut f, *offset) {
                                *tail_fingerprint = fp;
                            }
                        }
                    }
                }
                SourceState::Script { modified, content } => {
                    let Ok(meta) = std::fs::metadata(&path) else {
                        continue;
                    };
                    let mtime = meta.modified().ok();
                    if (mtime != *modified || modified.is_none())
                        && let Ok(next_src) = std::fs::read_to_string(&path)
                        && !next_src.trim().is_empty()
                        && (next_src != *content || modified.is_none())
                    {
                        *modified = mtime;
                        *content = next_src;
                        let frame = entry.replay.eval_script_file(content);
                        if !emit(WatcherEvent::Frame {
                            agent_id,
                            display_name,
                            source_tag,
                            frame,
                        }) {
                            return false;
                        }
                    }
                }
            }
        }

        true
    }
}

/// Owned background watcher handle that stops the polling thread cleanly on drop.
pub struct WatcherHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Drop for WatcherHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

/// Spawns the background watcher thread streaming events over a bounded channel,
/// waking the consumer incrementally and honoring cancellation even when the channel is full.
pub fn spawn_watcher(
    config: WatchConfig,
    tx: mpsc::SyncSender<WatcherEvent>,
    wake: impl Fn() + Send + 'static,
) -> WatcherHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);

    let join = std::thread::spawn(move || {
        let mut watcher = SessionWatcher::new(config);
        while !stop_flag.load(Ordering::Relaxed) {
            let keep_going = watcher.scan_with(|mut ev| {
                loop {
                    if stop_flag.load(Ordering::Relaxed) {
                        return false;
                    }
                    match tx.try_send(ev) {
                        Ok(()) => {
                            wake();
                            return true;
                        }
                        Err(mpsc::TrySendError::Full(returned)) => {
                            ev = returned;
                            wake();
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(mpsc::TrySendError::Disconnected(_)) => return false,
                    }
                }
            });
            if !keep_going {
                return;
            }
            // Interruptible 80 ms poll sleep (10 ms slices for prompt drop).
            for _ in 0..8 {
                if stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    });

    WatcherHandle {
        stop,
        join: Some(join),
    }
}

fn is_confirmed_absent(path: &Path) -> bool {
    matches!(std::fs::metadata(path), Err(err) if err.kind() == ErrorKind::NotFound)
}

fn has_session_extension(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("jsonl" | "sculta")
    )
}

fn discover_explicit_files(files: &[PathBuf]) -> DiscoveryResult {
    let mut candidates = Vec::new();
    let mut failed_scopes = Vec::new();
    for path in files {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => candidates.push(path.clone()),
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(_) => failed_scopes.push(path.clone()),
        }
    }
    DiscoveryResult {
        candidates,
        failed_scopes,
    }
}

/// Discovers `.jsonl` and `.sculta` session files in `dir` (top level + 1 level nested),
/// recording any unreadable subtrees so transient errors never trigger false removals.
fn scan_session_dir(dir: &Path) -> io::Result<DiscoveryResult> {
    let mut candidates = Vec::new();
    let mut failed_scopes = Vec::new();

    for entry_res in std::fs::read_dir(dir)? {
        let Ok(entry) = entry_res else {
            failed_scopes.push(dir.to_path_buf());
            continue;
        };
        let path = entry.path();
        let meta = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(_) => {
                failed_scopes.push(path);
                continue;
            }
        };
        if meta.is_file() {
            if has_session_extension(&path) {
                candidates.push(path);
            }
        } else if meta.is_dir()
            && !path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with('.'))
        {
            match std::fs::read_dir(&path) {
                Ok(sub) => {
                    for sub_res in sub {
                        let Ok(sub_entry) = sub_res else {
                            failed_scopes.push(path.clone());
                            continue;
                        };
                        let sp = sub_entry.path();
                        match std::fs::metadata(&sp) {
                            Ok(sm) if sm.is_file() && has_session_extension(&sp) => {
                                candidates.push(sp);
                            }
                            Ok(_) => {}
                            Err(err) if err.kind() == ErrorKind::NotFound => {}
                            Err(_) => failed_scopes.push(sp),
                        }
                    }
                }
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(_) => failed_scopes.push(path),
            }
        }
    }
    candidates.sort();
    Ok(DiscoveryResult {
        candidates,
        failed_scopes,
    })
}
