//! Debounce for sessions marked dirty by live events: a session is synced
//! once its events have been quiet for 3 s, or 30 s after its first unsynced
//! event while they keep arriving (so at most once per 30 s, and always once
//! more when they stop).

use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

pub const QUIET: Duration = Duration::from_secs(3);
pub const MIN_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy)]
struct Pending {
    since: Instant,
    last_event: Instant,
}

#[derive(Debug, Default)]
pub struct DirtyQueue {
    pending: HashMap<String, Pending>,
}

impl DirtyQueue {
    pub fn mark(&mut self, session_id: String, now: Instant) {
        self.pending
            .entry(session_id)
            .and_modify(|pending| pending.last_event = now)
            .or_insert(Pending {
                since: now,
                last_event: now,
            });
    }

    fn due_at(pending: Pending) -> Instant {
        (pending.last_event + QUIET).min(pending.since + MIN_INTERVAL)
    }

    /// When the next pending session becomes due, if any.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.pending
            .values()
            .map(|pending| Self::due_at(*pending))
            .min()
    }

    /// Removes and returns every session due at `now`.
    pub fn take_due(&mut self, now: Instant) -> Vec<String> {
        let mut due: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, pending)| Self::due_at(**pending) <= now)
            .map(|(id, _)| id.clone())
            .collect();
        due.sort();
        for id in &due {
            self.pending.remove(id);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(start: Instant, s: u64) -> Instant {
        start + Duration::from_secs(s)
    }

    #[test]
    fn a_burst_is_synced_once_after_it_goes_quiet() {
        let t0 = Instant::now();
        let mut queue = DirtyQueue::default();
        queue.mark("s".into(), t0);
        queue.mark("s".into(), secs(t0, 1));
        assert!(queue.take_due(secs(t0, 3)).is_empty());
        assert_eq!(queue.take_due(secs(t0, 4)), ["s"]);
        assert_eq!(queue.next_deadline(), None);
    }

    #[test]
    fn continuous_events_sync_at_most_every_thirty_seconds_then_once_more() {
        let t0 = Instant::now();
        let mut queue = DirtyQueue::default();
        let mut synced = Vec::new();
        for second in 0..=70 {
            let now = secs(t0, second);
            if second <= 60 {
                queue.mark("s".into(), now);
            }
            if !queue.take_due(now).is_empty() {
                synced.push(second);
            }
        }
        // 30 s after the first unsynced event, then again for the rest of the burst.
        assert_eq!(synced, [30, 61]);
    }
}
