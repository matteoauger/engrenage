//! Event-driven online-player tracking from the server's console output.

use std::collections::HashMap;

/// A point-in-time presence view. Names are case-folded for lookup while
/// preserving the spelling from the latest join event for diagnostics/tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceSnapshot {
    reliable: bool,
    online_players: HashMap<String, String>,
}

impl PresenceSnapshot {
    /// Whether the event stream is complete enough to report offline state.
    pub fn is_reliable(&self) -> bool {
        self.reliable
    }

    /// Whether `player_name` appears in the online set, using case-insensitive
    /// name matching.
    pub fn is_online(&self, player_name: &str) -> bool {
        self.online_players
            .contains_key(&normalize_name(player_name))
    }

    /// Current names of players known to be online, in deterministic order.
    pub fn online_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.online_players.values().cloned().collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }
}

/// Incrementally parses complete server event lines from arbitrary output
/// chunks. It is owned by the console tail task, so events are processed even
/// when no WebSocket console client is connected.
pub(crate) struct PresenceTracker {
    reliable: bool,
    replay_pending: bool,
    replay_failed: bool,
    online_players: HashMap<String, String>,
    pending_line: String,
}

impl PresenceTracker {
    const MAX_PENDING_LINE_BYTES: usize = 16 * 1024;

    /// A file read from the beginning is a complete session history, even if
    /// it contains no player events yet.
    pub(crate) fn from_initial_output(initial: &str) -> Self {
        let mut tracker = Self {
            reliable: true,
            replay_pending: false,
            replay_failed: false,
            online_players: HashMap::new(),
            pending_line: String::new(),
        };
        tracker.push_output(initial);
        tracker
    }

    /// A missing capture file does not establish that the current player set
    /// is empty.
    pub(crate) fn unknown() -> Self {
        Self {
            reliable: false,
            replay_pending: true,
            replay_failed: false,
            online_players: HashMap::new(),
            pending_line: String::new(),
        }
    }

    /// A newly-created capture file belongs to a fresh server session. Its
    /// complete contents can be replayed to reconstruct the set.
    pub(crate) fn reset_for_new_capture(&mut self) {
        self.reliable = false;
        self.replay_pending = true;
        self.replay_failed = false;
        self.online_players.clear();
        self.pending_line.clear();
    }

    pub(crate) fn replay_pending(&self) -> bool {
        self.replay_pending
    }

    /// Mark a replay complete only after the capture has been read from
    /// offset zero. A malformed player event during the replay keeps the
    /// resulting snapshot unknown.
    pub(crate) fn finish_replay(&mut self) {
        self.replay_pending = false;
        self.reliable = !self.replay_failed;
    }

    /// Truncation in place can lose earlier joins, so the existing online set
    /// can no longer be trusted until a full session replay is available.
    pub(crate) fn reset_after_truncation(&mut self) {
        self.reliable = false;
        self.replay_pending = false;
        self.replay_failed = false;
        self.online_players.clear();
        self.pending_line.clear();
    }

    pub(crate) fn push_output(&mut self, output: &str) {
        self.pending_line.push_str(output);

        while let Some(newline) = self.pending_line.find('\n') {
            let line = self.pending_line[..newline]
                .trim_end_matches('\r')
                .to_owned();
            self.pending_line.drain(..=newline);
            self.apply_line(&line);
        }

        if self.pending_line.len() > Self::MAX_PENDING_LINE_BYTES {
            if looks_like_player_event(&self.pending_line) {
                self.mark_unreliable();
            }
            self.pending_line.clear();
        }
    }

    pub(crate) fn snapshot(&self) -> PresenceSnapshot {
        PresenceSnapshot {
            reliable: self.reliable,
            online_players: self.online_players.clone(),
        }
    }

    fn apply_line(&mut self, line: &str) {
        match parse_player_event(line) {
            ParsedEvent::Joined(name) => {
                self.online_players.insert(normalize_name(&name), name);
            }
            ParsedEvent::Left(name) | ParsedEvent::Removed(name) => {
                self.online_players.remove(&normalize_name(&name));
            }
            ParsedEvent::MalformedPlayerEvent => self.mark_unreliable(),
            ParsedEvent::Other => {}
        }
    }

    fn mark_unreliable(&mut self) {
        self.reliable = false;
        if self.replay_pending {
            self.replay_failed = true;
        }
    }
}

enum ParsedEvent {
    Joined(String),
    Left(String),
    Removed(String),
    MalformedPlayerEvent,
    Other,
}

fn parse_player_event(line: &str) -> ParsedEvent {
    let Some(body) = event_body(line) else {
        return ParsedEvent::Other;
    };

    if let Some(join) = body.strip_suffix(" joins.") {
        let Some((name, endpoint)) = join.rsplit_once(' ') else {
            return ParsedEvent::MalformedPlayerEvent;
        };
        if name.trim().is_empty() || !valid_endpoint(endpoint) {
            return ParsedEvent::MalformedPlayerEvent;
        }
        return ParsedEvent::Joined(name.trim().to_owned());
    }

    let body = body.strip_prefix("Player ").unwrap_or(body);
    if let Some(name) = body.strip_suffix(" left.") {
        return if name.trim().is_empty() {
            ParsedEvent::MalformedPlayerEvent
        } else {
            ParsedEvent::Left(name.trim().to_owned())
        };
    }

    if let Some((name, _reason)) = body.split_once(" got removed.") {
        return if name.trim().is_empty() {
            ParsedEvent::MalformedPlayerEvent
        } else {
            ParsedEvent::Removed(name.trim().to_owned())
        };
    }

    ParsedEvent::Other
}

fn event_body(line: &str) -> Option<&str> {
    ["[Server Event]", "[Event]"]
        .into_iter()
        .find_map(|tag| line.find(tag).map(|offset| &line[offset + tag.len()..]))
        .map(str::trim_start)
}

fn valid_endpoint(endpoint: &str) -> bool {
    let Some((host, port)) = endpoint.rsplit_once(':') else {
        return false;
    };
    !host.is_empty() && port.parse::<u16>().is_ok()
}

fn looks_like_player_event(line: &str) -> bool {
    line.contains(" joins.") || line.contains(" left.") || line.contains(" got removed.")
}

fn normalize_name(name: &str) -> String {
    name.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_should_parse_join_leave_and_removal_events() {
        let mut tracker = PresenceTracker::from_initial_output(
            "2.12.2026 19:02:16 [Server Event] First Player [::ffff:127.0.0.1]:4242 joins.\n\
             2.12.2026 19:03:16 [Server Event] Player First Player got removed. Reason: kicked\n\
             2.12.2026 19:04:16 [Event] Second Player [127.0.0.1]:4243 joins.\n",
        );

        assert!(tracker.snapshot().is_reliable());
        assert!(tracker.snapshot().is_online("second player"));
        assert!(!tracker.snapshot().is_online("First Player"));

        tracker.push_output("2.12.2026 19:05:16 [Server Event] Player Second Player left.\n");

        assert!(tracker.snapshot().online_names().is_empty());
    }

    #[test]
    fn tracker_should_preserve_partial_lines_between_chunks() {
        let mut tracker = PresenceTracker::from_initial_output("");

        tracker.push_output("2.12.2026 19:02:16 [Server Event] Player ");
        assert!(tracker.snapshot().online_names().is_empty());
        tracker.push_output("One [::1]:4242 joins.\r\n");

        assert!(tracker.snapshot().is_online("player one"));
    }

    #[test]
    fn tracker_should_ignore_unrelated_events_and_match_names_case_insensitively() {
        let tracker = PresenceTracker::from_initial_output(
            "2.12.2026 19:02:16 [Server Notification] A player left.\n\
             2.12.2026 19:03:16 [Server Event] My Player [127.0.0.1]:4242 joins.\n",
        );

        assert!(tracker.snapshot().is_online("MY PLAYER"));
        assert_eq!(tracker.snapshot().online_names(), ["My Player"]);
    }

    #[test]
    fn malformed_player_event_should_mark_snapshot_unreliable() {
        let tracker = PresenceTracker::from_initial_output(
            "2.12.2026 19:02:16 [Server Event] Player One ??? joins.\n",
        );

        assert!(!tracker.snapshot().is_reliable());
    }

    #[test]
    fn in_place_truncation_should_mark_snapshot_unreliable() {
        let mut tracker = PresenceTracker::from_initial_output(
            "2.12.2026 19:02:16 [Server Event] Player One [127.0.0.1]:4242 joins.\n",
        );
        tracker.reset_after_truncation();

        assert!(!tracker.snapshot().is_reliable());
        assert!(!tracker.snapshot().is_online("Player One"));
    }

    #[test]
    fn tracker_should_be_unknown_until_new_capture_replay_finishes() {
        let mut tracker = PresenceTracker::unknown();
        tracker.reset_for_new_capture();
        assert!(!tracker.snapshot().is_reliable());

        tracker.push_output("[Server Event] Player One [127.0.0.1]:4242 joins.\n");
        assert!(!tracker.snapshot().is_reliable());

        tracker.finish_replay();
        assert!(tracker.snapshot().is_reliable());
        assert!(tracker.snapshot().is_online("Player One"));
    }
}
