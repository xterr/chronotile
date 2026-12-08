//! Live activity, in memory only: generated tokens (output + reasoning) per
//! minute over the last 15 minutes, summed across all services.

use std::sync::{Mutex, PoisonError};

pub const WINDOW_MINUTES: usize = 15;
const SPAN: i64 = WINDOW_MINUTES as i64;
const MINUTE_MS: i64 = 60_000;

#[derive(Debug, Clone, Copy)]
struct Bucket {
    minute: i64,
    tokens: u64,
}

const EMPTY: Bucket = Bucket {
    minute: i64::MIN,
    tokens: 0,
};

/// A ring of one-minute buckets keyed by `floor(at / 60 000)`. Slot `minute
/// mod 15` is reused, so a bucket older than the window is dropped as soon as
/// a newer minute claims its slot.
pub struct Activity {
    ring: Mutex<[Bucket; WINDOW_MINUTES]>,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            ring: Mutex::new([EMPTY; WINDOW_MINUTES]),
        }
    }
}

const fn minute_of(at: i64) -> i64 {
    at.div_euclid(MINUTE_MS)
}

fn slot(minute: i64) -> usize {
    // `rem_euclid` by the window length is always in 0..15.
    usize::try_from(minute.rem_euclid(SPAN)).unwrap_or(0)
}

impl Activity {
    /// Adds `tokens` generated at `at` (unix ms). A minute already 15 or more
    /// minutes older than the one in its slot is out of the window and dropped.
    pub fn record(&self, at: i64, tokens: u64) {
        let minute = minute_of(at);
        let mut ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        let bucket = &mut ring[slot(minute)];
        if bucket.minute == minute {
            bucket.tokens = bucket.tokens.saturating_add(tokens);
        } else if bucket.minute < minute {
            *bucket = Bucket { minute, tokens };
        }
    }

    /// Tokens per minute, oldest first; the last entry is the minute of `now`.
    pub fn per_minute(&self, now: i64) -> [u64; WINDOW_MINUTES] {
        let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        let mut window = [0; WINDOW_MINUTES];
        for (value, minute) in window.iter_mut().zip(minute_of(now) - (SPAN - 1)..) {
            let bucket = ring[slot(minute)];
            if bucket.minute == minute {
                *value = bucket.tokens;
            }
        }
        window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10:00:30 on some day, in unix ms.
    const T0: i64 = 1_765_188_030_000;

    fn at_minute(offset: i64) -> i64 {
        T0 + offset * MINUTE_MS
    }

    #[test]
    fn records_in_the_same_minute_are_summed_into_the_newest_entry() {
        // Given two steps in the current minute and one two minutes earlier
        let activity = Activity::default();
        activity.record(T0, 100);
        activity.record(T0 + 20_000, 50);
        activity.record(at_minute(-2), 7);
        // When the window is read at the same minute
        let window = activity.per_minute(T0 + 25_000);
        // Then the newest entry sums the current minute and the rest sit in order
        let mut expected = [0; WINDOW_MINUTES];
        expected[14] = 150;
        expected[12] = 7;
        assert_eq!(window, expected);
    }

    #[test]
    fn the_window_rolls_over_as_time_passes() {
        // Given a record at T0
        let activity = Activity::default();
        activity.record(T0, 100);
        // When the window is read 14 and then 15 minutes later
        let late = activity.per_minute(at_minute(14));
        let gone = activity.per_minute(at_minute(15));
        // Then it is the oldest entry first, and outside the window after
        assert_eq!(late[0], 100);
        assert_eq!(gone, [0; WINDOW_MINUTES]);
    }

    #[test]
    fn a_newer_minute_replaces_the_bucket_it_shares_a_slot_with() {
        // Given a record at T0 and another exactly 15 minutes later (same slot)
        let activity = Activity::default();
        activity.record(T0, 100);
        activity.record(at_minute(15), 3);
        // When the window is read at that later minute
        let window = activity.per_minute(at_minute(15));
        // Then only the new minute counts: the old bucket was dropped, not added to
        assert_eq!(window[14], 3);
        assert_eq!(window.iter().sum::<u64>(), 3);
    }

    #[test]
    fn a_record_older_than_the_window_is_dropped() {
        // Given a recent record
        let activity = Activity::default();
        activity.record(at_minute(15), 3);
        // When a record arrives 15 minutes older (it maps to the same slot)
        activity.record(T0, 100);
        // Then the recent bucket is kept unchanged
        let window = activity.per_minute(at_minute(15));
        assert_eq!(window[14], 3);
        assert_eq!(window.iter().sum::<u64>(), 3);
    }

    #[test]
    fn records_in_the_future_are_not_shown_yet() {
        let activity = Activity::default();
        activity.record(at_minute(1), 9);
        assert_eq!(activity.per_minute(T0), [0; WINDOW_MINUTES]);
    }
}
