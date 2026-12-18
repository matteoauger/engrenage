//! `ConsoleBridge`: tails the session console capture file, replays it as
//! history and broadcasts live output chunks.
//!
//! The file `<data_dir>/Logs/manager-console.out` is the single source for
//! both history and live output (written by `system`, recreated at each
//! start). The bridge stays dumb about session semantics: it follows the
//! file, resets on truncation or recreation, and decodes bytes to lossy
//! UTF-8 — the session-slot meaning lives one level up in engrenage.
//!
//! The replayed history is capped in memory (see [`HISTORY_MAX_BYTES`]):
//! once the cap is hit the oldest bytes are dropped and replays start
//! mid-session.

use std::io::Read;
use std::os::fd::{AsFd, AsRawFd};
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::error::BridgeError;
use crate::presence::{PresenceSnapshot, PresenceTracker};
use crate::protocol::{ConsoleMessage, StreamKind};

/// Broadcast queue capacity for console chunks. The default of 16 would
/// drop output bursts; slow consumers are instead flagged by
/// `broadcast::error::Lagged`, which the WebSocket handlers map to log +
/// close (the client reconnects and re-reads history).
pub const CONSOLE_CHANNEL_SIZE: usize = 1024;

/// How often the tail task polls the console capture file for new bytes.
const TAIL_INTERVAL: Duration = Duration::from_millis(200);

/// In-memory cap on the console history. Replays for newly connected
/// clients come from this buffer, so the cap bounds both the memory use of
/// a long-lived session and the replay size per connect.
const HISTORY_MAX_BYTES: usize = 1024 * 1024;

/// After a trim the history is cut down to this lower watermark instead of
/// exactly [`HISTORY_MAX_BYTES`], so the front-drop happens in batches
/// (about every 256 KiB of new output) rather than on every poll once the
/// cap is saturated.
const HISTORY_TRIM_TO_BYTES: usize = 768 * 1024;

/// `(device, inode, birth time)` identity of a capture file. Two polls on
/// the same path with different identities mean the file was deleted and
/// recreated between them (a new session started) — even when the new file
/// already grew past the last read offset, which the length-shrink check
/// cannot detect.
///
/// The inode alone is not enough: ext4 (the CI runners' filesystem) reuses
/// freed inode numbers, so a delete-then-recreate in the same directory can
/// land on the *same* `(dev, ino)`. The birth time is bumped by every
/// recreation and untouched by appends, which closes that gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileId {
    dev: u64,
    ino: u64,
    /// Creation time as `(secs, nanos)`, or [`NO_BTIME`] when the kernel
    /// or filesystem does not report it.
    btime: (i64, u32),
}

/// Sentinel for filesystems without birth-time support, degrading the
/// identity to the old device+inode comparison.
const NO_BTIME: (i64, u32) = (-1, 0);

/// Identity of an open file, via `statx` on the descriptor itself
/// (`AT_EMPTY_PATH`) so it always pairs with the bytes read through it.
///
/// `None` when `statx` is unavailable or reports no basic stats — the tail
/// loop then falls back to the length-shrink check alone instead of
/// failing.
fn file_id_of(file: &impl AsFd) -> Option<FileId> {
    // SAFETY: `st` is a plain-C struct zero-initialized before the call
    // (a valid bit pattern, fully initialized by the zeroing); `fd` comes
    // from a live `File`; the empty pathname is only meaningful with
    // `AT_EMPTY_PATH`, which stats the descriptor itself; and the fields
    // are read back only after a success return.
    let mut st: libc::statx = unsafe { std::mem::zeroed() };
    let rc = unsafe {
        libc::statx(
            file.as_fd().as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH,
            libc::STATX_BASIC_STATS | libc::STATX_BTIME,
            &mut st,
        )
    };
    if rc != 0 || st.stx_mask & libc::STATX_BASIC_STATS == 0 {
        return None;
    }
    let btime = if st.stx_mask & libc::STATX_BTIME != 0 {
        (st.stx_btime.tv_sec, st.stx_btime.tv_nsec)
    } else {
        NO_BTIME
    };
    Some(FileId {
        dev: (u64::from(st.stx_dev_major) << 32) | u64::from(st.stx_dev_minor),
        ino: st.stx_ino,
        btime,
    })
}

/// Locks the history buffer, recovering from a poisoned mutex.
///
/// Poison recovery is deliberate: the guard is only ever held for
/// in-memory byte operations (extend, drain, snapshot, clear), never
/// across an `.await` (see the `history` field docs), so poisoning can
/// only mean a panic while moving bytes around. A `Vec<u8>` carries no
/// invariant a panic mid-copy could break, so recovering keeps the console
/// alive instead of failing every future reader.
fn lock_history(history: &StdMutex<Vec<u8>>) -> std::sync::MutexGuard<'_, Vec<u8>> {
    history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Tails the session console capture file and broadcasts output chunks.
pub struct ConsoleBridge {
    /// Broadcast end of the output channel: cloned into the tail task,
    /// `subscribe()`d by every WebSocket client.
    output_tx: broadcast::Sender<ConsoleMessage>,
    /// Raw session-log bytes so far (the history source for replays).
    ///
    /// `std` Mutex by design: the guard is only ever held for in-memory
    /// byte operations (extend, snapshot), never across an await. The
    /// buffer is shared with the tail task through an internal `Arc` — the
    /// *bridge itself* is never cloned or `Arc`-wrapped (sharing happens
    /// through `Arc<Session>` one level up); this `Arc` exists only so the
    /// spawned task can own its half. The buffer is capped at
    /// [`HISTORY_MAX_BYTES`]; once saturated, the oldest bytes are dropped
    /// so replays may start mid-session.
    history: Arc<StdMutex<Vec<u8>>>,
    /// Current online-player snapshot. Unlike replay history, this small
    /// state remains current after old log bytes are trimmed.
    presence: Arc<StdMutex<PresenceSnapshot>>,
    /// Cancels the tail task on drop. The task self-terminates within one
    /// poll interval; a `JoinHandle` is deliberately not kept — `Drop`
    /// cannot await it, and cancellation is all the control needed.
    cancel: CancellationToken,
}

/// Mutable state owned by the console tail task. Grouping the channels and
/// trackers keeps the task boundary explicit as it derives additional views.
struct TailState {
    output_tx: broadcast::Sender<ConsoleMessage>,
    history: Arc<StdMutex<Vec<u8>>>,
    presence: Arc<StdMutex<PresenceSnapshot>>,
    presence_tracker: PresenceTracker,
}

impl ConsoleBridge {
    /// Spawns the console bridge for the given capture file.
    ///
    /// Existing file content (if any) is loaded into the history, covering
    /// "attach after start" and reconnects. Must be called with a tokio
    /// runtime available (it spawns the tail task).
    pub fn spawn(log_path: PathBuf) -> Result<Self, BridgeError> {
        // Pair the offset with the identity of the file it is read from: a
        // later poll observing a different identity (the capture file
        // recreated by `system` for a new session) resets instead of
        // reading at a stale offset. Identity and bytes come from the *same*
        // descriptor, so a recreation cannot slip between two path-based
        // calls and pair a stale offset with fresh content.
        // Load existing content into history: a missing file means no
        // session ran yet (empty history), any other read failure is fatal
        // for the bridge setup.
        let (initial_id, initial, initial_carry, presence_tracker) =
            match std::fs::File::open(&log_path) {
                Ok(mut file) => {
                    let id = file_id_of(&file);
                    let mut bytes = Vec::new();
                    file.read_to_end(&mut bytes)?;
                    let carry = incomplete_utf8_suffix(&bytes)
                        .map(|valid_up_to| bytes[valid_up_to..].to_vec())
                        .unwrap_or_default();
                    let text = String::from_utf8_lossy(&bytes);
                    let tracker = PresenceTracker::from_initial_output(&text);
                    (id, bytes, carry, tracker)
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    (None, Vec::new(), Vec::new(), PresenceTracker::unknown())
                }
                Err(err) => return Err(err.into()),
            };
        let offset = initial.len() as u64;

        let (output_tx, _rx) = broadcast::channel(CONSOLE_CHANNEL_SIZE);
        let history = Arc::new(StdMutex::new(initial));
        let presence = Arc::new(StdMutex::new(presence_tracker.snapshot()));
        let cancel = CancellationToken::new();

        let tail_state = TailState {
            output_tx: output_tx.clone(),
            history: Arc::clone(&history),
            presence: Arc::clone(&presence),
            presence_tracker,
        };
        let tail = tokio::spawn(tail_task(
            log_path,
            offset,
            initial_id,
            initial_carry,
            tail_state,
            cancel.clone(),
        ));

        // The task is intentionally not joinable from `Drop` (no
        // `block_on`); its handle is dropped here, detaching it until the
        // cancel token fires (see the struct docs and `Drop` impl).
        drop(tail);

        Ok(Self {
            output_tx,
            history,
            presence,
            cancel,
        })
    }

    /// A receiver for console messages: one per WebSocket client.
    pub fn subscribe(&self) -> broadcast::Receiver<ConsoleMessage> {
        self.output_tx.subscribe()
    }

    /// The session history so far, excluding an incomplete trailing UTF-8
    /// sequence until the tail task receives its remaining bytes. One clone
    /// per WS connection (called once per connect, not a hot path); the
    /// caller chunks it into `History` messages terminated by an empty
    /// chunk. Once the history cap was hit, the snapshot is the newest bytes
    /// only (it starts mid-session).
    pub fn history_snapshot(&self) -> Vec<u8> {
        let history = lock_history(&self.history);
        let complete_len = incomplete_utf8_suffix(&history).unwrap_or(history.len());
        history[..complete_len].to_vec()
    }

    /// Current online players derived from this session's server-event log.
    pub fn presence_snapshot(&self) -> PresenceSnapshot {
        lock_presence(&self.presence).clone()
    }
}

impl Drop for ConsoleBridge {
    fn drop(&mut self) {
        // Cancelling makes the tail task exit within one poll interval; its
        // JoinHandle then finishes on its own (dropping the handle only
        // detaches). `Drop` cannot await the task without `block_on`, which
        // would panic outside a runtime — so instead of awaiting, drop
        // semantics guarantee prompt self-termination and the detached task
        // holds the last sender clone: once it exits, subscribers observe
        // `Closed` deterministically.
        self.cancel.cancel();
    }
}

/// Tail loop: every [`TAIL_INTERVAL`], read new bytes from the last offset,
/// broadcast them as lossy-decoded output and extend the history (capped,
/// see [`HISTORY_MAX_BYTES`]).
///
/// Read failures log a warning and keep retrying (the file may briefly
/// disappear at start truncation) — they are not fatal.
async fn tail_task(
    log_path: PathBuf,
    mut offset: u64,
    mut file_id: Option<FileId>,
    mut carry: Vec<u8>,
    mut state: TailState,
    cancel: CancellationToken,
) {
    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = tokio::time::sleep(TAIL_INTERVAL) => {}
        }

        let Ok(mut file) = tokio::fs::File::open(&log_path).await else {
            // Pre-start the capture file simply does not exist yet.
            continue;
        };

        let metadata = match file.metadata().await {
            Ok(metadata) => metadata,
            Err(err) => {
                tracing::warn!("could not stat the console log: {err}");
                continue;
            }
        };
        let file_len = metadata.len();
        let id = file_id_of(&file);

        // A new file identity is the manager's session-start signal. A
        // same-file truncation is different: earlier presence events may
        // have been lost, so that snapshot can no longer prove who is online.
        let new_capture = file_id != id;
        let truncated = file_len < offset;
        if new_capture || truncated {
            if new_capture {
                state.presence_tracker.reset_for_new_capture();
            } else {
                state.presence_tracker.reset_after_truncation();
            }
            offset = 0;
            carry.clear();
            lock_history(&state.history).clear();
            *lock_presence(&state.presence) = state.presence_tracker.snapshot();
        }
        file_id = id;

        if file_len <= offset {
            if state.presence_tracker.replay_pending() {
                state.presence_tracker.finish_replay();
                *lock_presence(&state.presence) = state.presence_tracker.snapshot();
            }
            continue;
        }

        if let Err(err) = file.seek(std::io::SeekFrom::Start(offset)).await {
            tracing::warn!("could not seek the console log: {err}");
            continue;
        }

        let mut new_bytes = Vec::new();
        if let Err(err) = file.read_to_end(&mut new_bytes).await {
            tracing::warn!("could not read the console log: {err}");
            continue;
        }
        offset += new_bytes.len() as u64;
        if new_bytes.is_empty() {
            if state.presence_tracker.replay_pending() {
                state.presence_tracker.finish_replay();
                *lock_presence(&state.presence) = state.presence_tracker.snapshot();
            }
            continue;
        }

        {
            let mut history = lock_history(&state.history);
            history.extend_from_slice(&new_bytes);
            if history.len() > HISTORY_MAX_BYTES {
                let keep_from = history.len() - HISTORY_TRIM_TO_BYTES;
                history.drain(..keep_from);
            }
        }

        let data = decode_chunk(&mut carry, &new_bytes);
        state.presence_tracker.push_output(&data);
        if state.presence_tracker.replay_pending() {
            state.presence_tracker.finish_replay();
        }
        *lock_presence(&state.presence) = state.presence_tracker.snapshot();
        // No receivers is fine (nobody subscribed); the bytes are in history.
        let _ = state.output_tx.send(ConsoleMessage::Output {
            stream: StreamKind::Stdout,
            data,
        });
    }
}

/// Return the valid UTF-8 prefix length when `bytes` ends with an incomplete
/// sequence. Invalid bytes elsewhere (or an invalid trailing byte) are left
/// to the existing lossy decoder rather than being hidden from history.
fn incomplete_utf8_suffix(bytes: &[u8]) -> Option<usize> {
    match std::str::from_utf8(bytes) {
        Err(err) if err.error_len().is_none() => Some(err.valid_up_to()),
        _ => None,
    }
}

/// Locks the current presence view. The guard protects only a small in-memory
/// snapshot and is never held across an await.
fn lock_presence(
    presence: &StdMutex<PresenceSnapshot>,
) -> std::sync::MutexGuard<'_, PresenceSnapshot> {
    presence
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Converts the accumulated bytes to text, keeping any incomplete trailing
/// UTF-8 sequence (split across reads) in `carry` until a later read
/// completes it — otherwise chunk boundaries would corrupt multibyte
/// characters into spurious replacement chars.
fn decode_chunk(carry: &mut Vec<u8>, new: &[u8]) -> String {
    carry.extend_from_slice(new);

    match std::str::from_utf8(carry) {
        // Complete UTF-8: emit everything, nothing left to carry.
        Ok(_) => {
            let text = String::from_utf8_lossy(carry).into_owned();
            carry.clear();
            text
        }
        // Incomplete at the end: emit the valid prefix, carry the rest.
        Err(err) if err.error_len().is_none() => {
            let valid_up_to = err.valid_up_to();
            let text = String::from_utf8_lossy(&carry[..valid_up_to]).into_owned();
            let remainder = carry.split_off(valid_up_to);
            *carry = remainder;
            text
        }
        // Invalid bytes: emit lossily (replacement chars), keep nothing.
        Err(_) => {
            let text = String::from_utf8_lossy(carry).into_owned();
            carry.clear();
            text
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::path::Path;
    use tokio::sync::broadcast::error::RecvError;

    const TIMEOUT: Duration = Duration::from_secs(2);

    /// Appends bytes to a file without truncating it.
    fn append(path: &Path, bytes: &[u8]) {
        let mut file = OpenOptions::new()
            .append(true)
            .open(path)
            .expect("opening the log for append");
        file.write_all(bytes).expect("appending to the log");
    }

    /// Receives one message within the test timeout, unwrapping both layers.
    async fn recv_one(receiver: &mut broadcast::Receiver<ConsoleMessage>) -> ConsoleMessage {
        tokio::time::timeout(TIMEOUT, receiver.recv())
            .await
            .expect("timed out waiting for a message")
            .expect("broadcast closed unexpectedly")
    }

    /// Bytes appended after spawn are broadcast as output chunks.
    #[tokio::test]
    async fn console_bridge_should_broadcast_appended_bytes() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"hello\n").expect("writing initial content");

        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");
        let mut receiver = bridge.subscribe();

        append(&log, b"world\n");
        let ConsoleMessage::Output { data, .. } = recv_one(&mut receiver).await else {
            panic!("expected an Output message")
        };
        assert_eq!(data, "world\n");
    }

    /// The identity behind the reset decision: an append must not change it
    /// (a false reset would clear the history and re-broadcast everything),
    /// while a delete + recreate must — even when the filesystem reuses the
    /// freed inode number (the exact ext4 CI failure mode).
    #[test]
    fn file_id_should_change_on_recreation_and_stay_on_append() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let path = tmp.path().join("capture");
        std::fs::write(&path, b"session one").expect("writing the capture");
        let created = file_id_of(&std::fs::File::open(&path).expect("opening the capture"))
            .expect("statx on a regular file");

        append(&path, b" more output\n");
        let appended = file_id_of(&std::fs::File::open(&path).expect("reopening the capture"))
            .expect("statx on a regular file");
        assert_eq!(appended, created, "an append must not change the identity");

        std::fs::remove_file(&path).expect("removing the capture");
        std::fs::write(&path, b"session one").expect("recreating the capture");
        let recreated = file_id_of(&std::fs::File::open(&path).expect("opening the recreation"))
            .expect("statx on a regular file");
        assert_ne!(recreated, created, "a recreation must change the identity");
    }

    /// Content already in the file at spawn time is loaded into the history
    /// (attach after start, reconnects).
    #[tokio::test]
    async fn console_bridge_should_load_existing_file_into_history() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"existing\n").expect("writing initial content");

        let bridge = ConsoleBridge::spawn(log).expect("spawn");
        assert_eq!(bridge.history_snapshot(), b"existing\n");
    }

    #[tokio::test]
    async fn console_bridge_should_seed_presence_from_session_history() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(
            &log,
            "[Server Event] Known Player [::ffff:127.0.0.1]:4242 joins.\n",
        )
        .expect("writing initial join event");

        let bridge = ConsoleBridge::spawn(log).expect("spawn");
        let presence = bridge.presence_snapshot();

        assert!(presence.is_reliable());
        assert!(presence.is_online("known player"));
    }

    #[tokio::test]
    async fn console_bridge_should_update_presence_from_live_output() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, "session started\n").expect("writing initial content");
        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");

        append(
            &log,
            b"[Server Event] Live Player [127.0.0.1]:4242 joins.\n",
        );
        tokio::time::timeout(TIMEOUT, async {
            loop {
                if bridge.presence_snapshot().is_online("live player") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("join event should update presence");
        assert!(bridge.presence_snapshot().is_reliable());

        append(&log, b"[Server Event] Player Live Player left.\n");
        tokio::time::timeout(TIMEOUT, async {
            loop {
                if !bridge.presence_snapshot().is_online("Live Player") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("leave event should update presence");
        assert!(bridge.presence_snapshot().is_reliable());
    }

    /// A file shrunk below the last offset was truncated in place (new
    /// session): offset and history reset, tailing continues. Recreation
    /// with a fresh identity is covered separately (see the recreated-file
    /// test).
    #[tokio::test]
    async fn console_bridge_should_reset_offset_and_history_on_truncation() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"old-session-content\n").expect("writing initial content");

        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");

        // Truncate (std::fs::write recreates the file) and write the new
        // session's content.
        std::fs::write(&log, b"new\n").expect("truncating and writing");
        tokio::time::sleep(Duration::from_millis(500)).await;

        assert_eq!(bridge.history_snapshot(), b"new\n");
        assert!(
            !bridge.presence_snapshot().is_reliable(),
            "in-place truncation loses the previous presence history"
        );
    }

    /// A session start deletes and recreates the capture file. Even when
    /// the new session has already written *more* bytes than the old file
    /// had (a case the shrink check cannot detect), the identity change
    /// resets the history instead of appending at a stale offset.
    #[tokio::test]
    async fn console_bridge_should_reset_on_recreated_file_larger_than_offset() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, vec![b'a'; 1000]).expect("writing initial content");

        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");

        // New session: delete, recreate, and outgrow the old file size
        // before the next poll.
        std::fs::remove_file(&log).expect("removing the log");
        let new_session = vec![b'b'; 1500];
        std::fs::write(&log, &new_session).expect("writing new session content");
        tokio::time::sleep(Duration::from_millis(500)).await;

        assert_eq!(bridge.history_snapshot(), new_session);
        assert!(bridge.presence_snapshot().is_reliable());
    }

    #[tokio::test]
    async fn console_bridge_should_rebuild_presence_from_recreated_capture() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(
            &log,
            "[Server Event] First Player [127.0.0.1]:4242 joins.\n",
        )
        .expect("writing first session");
        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");
        assert!(bridge.presence_snapshot().is_online("First Player"));

        std::fs::remove_file(&log).expect("remove first session capture");
        std::fs::write(
            &log,
            "[Server Event] Second Player [127.0.0.1]:4243 joins.\n",
        )
        .expect("write second session capture");
        tokio::time::sleep(Duration::from_millis(500)).await;

        let presence = bridge.presence_snapshot();
        assert!(presence.is_reliable());
        assert!(!presence.is_online("First Player"));
        assert!(presence.is_online("Second Player"));
    }

    /// Once the history grows past the cap the oldest bytes are dropped:
    /// the snapshot stays bounded and keeps the newest content.
    #[tokio::test]
    async fn console_bridge_should_cap_history_memory() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, vec![b'a'; HISTORY_MAX_BYTES]).expect("writing initial content");

        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");

        // One read bigger than the cap forces a trim down to the watermark;
        // the tail of the output must survive the trim.
        let appended = vec![b'b'; 2 * HISTORY_MAX_BYTES];
        append(&log, &appended);
        tokio::time::sleep(Duration::from_millis(500)).await;

        let history = bridge.history_snapshot();
        assert_eq!(history.len(), HISTORY_TRIM_TO_BYTES);
        assert!(history.ends_with(&appended[appended.len() - HISTORY_TRIM_TO_BYTES..]));
    }

    /// A multibyte character split across two appends must not be decoded
    /// into a replacement char: the incomplete tail is carried over.
    #[tokio::test]
    async fn console_bridge_should_not_split_multibyte_chars_across_reads() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"").expect("creating the log");

        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");
        let mut receiver = bridge.subscribe();

        // "é" encodes as 0xC3 0xA9: split it across two appends,
        // simulating a read boundary inside the character.
        append(&log, b"h\xc3");
        append(&log, b"\xa9llo\n");
        tokio::time::sleep(Duration::from_millis(500)).await;

        // Drain every chunk the tail broadcast; the split character must be
        // whole in the joined stream.
        let mut joined = String::new();
        while let Ok(message) = receiver.try_recv() {
            let ConsoleMessage::Output { data, .. } = message else {
                panic!("expected an Output message, got {message:?}")
            };
            joined.push_str(&data);
        }
        assert_eq!(joined, "héllo\n");
    }

    /// If the bridge attaches while a multibyte character is only partly
    /// written, history omits that incomplete suffix and the tail completes
    /// it with the next bytes instead of emitting replacement characters.
    #[tokio::test]
    async fn console_bridge_should_complete_utf8_split_at_session_attach() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"h\xc3").expect("writing an incomplete character");

        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");
        assert_eq!(bridge.history_snapshot(), b"h");
        let mut receiver = bridge.subscribe();

        append(&log, b"\xa9llo\n");
        let ConsoleMessage::Output { data, .. } = recv_one(&mut receiver).await else {
            panic!("expected an Output message")
        };

        assert_eq!(data, "éllo\n");
        assert_eq!(bridge.history_snapshot(), "héllo\n".as_bytes());
    }

    /// Dropping the bridge stops the tail: once the task exits, all senders
    /// are gone and subscribers observe `Closed` — and no further output.
    #[tokio::test]
    async fn console_bridge_should_stop_tailing_after_drop() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"").expect("creating the log");

        let bridge = ConsoleBridge::spawn(log.clone()).expect("spawn");
        let mut receiver = bridge.subscribe();
        drop(bridge);

        // Appends after the drop must never be broadcast: the next recv is
        // `Closed`, not an Output message.
        append(&log, b"after the drop\n");
        let outcome = tokio::time::timeout(TIMEOUT, receiver.recv()).await;
        assert!(matches!(outcome, Ok(Err(RecvError::Closed))));
    }
}
