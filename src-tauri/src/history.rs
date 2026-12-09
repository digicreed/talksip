//! Call log: turns the engine's call events into finished call records.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::sip::{CallId, CallState, SipEvent};

/// Oldest records are dropped beyond this.
pub const MAX_RECORDS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    In,
    Out,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRecord {
    pub remote: String,
    pub direction: Direction,
    /// Unix time in milliseconds.
    pub started_at: u64,
    /// False for a missed incoming call or an outgoing call nobody answered.
    pub answered: bool,
    /// Talk time, from answer to hangup.
    pub duration_secs: u64,
}

struct Pending {
    record: CallRecord,
    answered_at: Option<Instant>,
}

/// Follows calls in progress. Calls the engine rejected itself (DND, busy)
/// never announce a start, so they are not logged.
#[derive(Default)]
pub struct CallTracker {
    pending: HashMap<CallId, Pending>,
}

impl CallTracker {
    /// Feeds one engine event; returns a record when a call has ended.
    pub fn on_event(&mut self, event: &SipEvent) -> Option<CallRecord> {
        self.on_event_at(event, Instant::now())
    }

    fn on_event_at(&mut self, event: &SipEvent, now: Instant) -> Option<CallRecord> {
        let SipEvent::Call {
            id, state, remote, ..
        } = event
        else {
            return None;
        };
        match state {
            CallState::Calling | CallState::Incoming => {
                let direction = if *state == CallState::Incoming {
                    Direction::In
                } else {
                    Direction::Out
                };
                self.pending.entry(*id).or_insert_with(|| Pending {
                    record: CallRecord {
                        remote: remote.clone(),
                        direction,
                        started_at: unix_millis(),
                        answered: false,
                        duration_secs: 0,
                    },
                    answered_at: None,
                });
                None
            }
            CallState::Active => {
                if let Some(call) = self.pending.get_mut(id) {
                    call.answered_at.get_or_insert(now);
                }
                None
            }
            CallState::Ended => {
                let mut call = self.pending.remove(id)?;
                if let Some(answered_at) = call.answered_at {
                    call.record.answered = true;
                    call.record.duration_secs = now
                        .checked_duration_since(answered_at)
                        .unwrap_or(Duration::ZERO)
                        .as_secs();
                }
                Some(call.record)
            }
            CallState::Ringing | CallState::Held => None,
        }
    }
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: CallId, state: CallState) -> SipEvent {
        SipEvent::Call {
            id,
            state,
            remote: "100".into(),
            account: None,
        }
    }

    #[test]
    fn answered_outgoing_call_records_talk_time() {
        let mut tracker = CallTracker::default();
        let start = Instant::now();
        assert!(
            tracker
                .on_event_at(&call(1, CallState::Calling), start)
                .is_none()
        );
        tracker.on_event_at(&call(1, CallState::Ringing), start);
        tracker.on_event_at(&call(1, CallState::Active), start + Duration::from_secs(5));
        // Hold and resume must not restart the clock.
        tracker.on_event_at(&call(1, CallState::Held), start + Duration::from_secs(10));
        tracker.on_event_at(&call(1, CallState::Active), start + Duration::from_secs(20));

        let record = tracker
            .on_event_at(&call(1, CallState::Ended), start + Duration::from_secs(65))
            .expect("record");
        assert_eq!(record.direction, Direction::Out);
        assert!(record.answered);
        assert_eq!(record.duration_secs, 60);
        assert_eq!(record.remote, "100");
    }

    #[test]
    fn unanswered_incoming_call_is_missed() {
        let mut tracker = CallTracker::default();
        let now = Instant::now();
        tracker.on_event_at(&call(2, CallState::Incoming), now);
        let record = tracker
            .on_event_at(&call(2, CallState::Ended), now + Duration::from_secs(8))
            .expect("record");
        assert_eq!(record.direction, Direction::In);
        assert!(!record.answered);
        assert_eq!(record.duration_secs, 0);
    }

    #[test]
    fn calls_that_never_started_are_not_logged() {
        let mut tracker = CallTracker::default();
        assert!(tracker.on_event(&call(3, CallState::Ended)).is_none());
    }
}
