//! Bucketed histograms. The cache stores counts per bucket instead of raw
//! samples, so percentiles stay mergeable across sessions, hours and services.

use std::collections::BTreeMap;

/// Each log bucket spans a factor of 1.05; its geometric midpoint is within
/// ~2.5 % of any value inside it.
const GROWTH: f64 = 1.05;

/// Context fill is bucketed in whole percent and capped at 150 %.
const FILL_MAX_BUCKET: i64 = 150;

/// Bucket for throughput, latency and duration samples. Values below 1 share
/// bucket 0. The float-to-int `as` saturates, so NaN/inf cannot panic.
pub fn log_bucket(value: f64) -> i64 {
    (value.max(1.0).ln() / GROWTH.ln()).floor() as i64
}

/// Geometric midpoint of a log bucket.
pub fn log_bucket_mid(bucket: i64) -> f64 {
    GROWTH.powf(bucket as f64 + 0.5)
}

/// Bucket for a context fill ratio (1.0 = the model's full context).
pub fn fill_bucket(fill: f64) -> i64 {
    ((fill * 100.0).floor() as i64).clamp(0, FILL_MAX_BUCKET)
}

/// Midpoint of a fill bucket, as a ratio.
pub fn fill_bucket_mid(bucket: i64) -> f64 {
    (bucket as f64 + 0.5) / 100.0
}

/// Counts per bucket, merged from any number of cache rows.
#[derive(Debug, Default, Clone)]
pub struct Histogram {
    counts: BTreeMap<i64, i64>,
}

impl Histogram {
    pub fn add(&mut self, bucket: i64, count: i64) {
        *self.counts.entry(bucket).or_default() += count;
    }

    pub fn merge(&mut self, other: &Self) {
        for (bucket, count) in &other.counts {
            self.add(*bucket, *count);
        }
    }

    pub fn total(&self) -> i64 {
        self.counts.values().sum()
    }

    /// The bucket holding the nearest-rank percentile: the sample at index
    /// `round((n - 1) * p)` of the sorted samples.
    pub fn percentile_bucket(&self, p: f64) -> Option<i64> {
        let total = self.total();
        if total <= 0 {
            return None;
        }
        let rank = ((total - 1) as f64 * p.clamp(0.0, 1.0)).round() as i64;
        let mut seen = 0;
        for (bucket, count) in &self.counts {
            seen += count;
            if seen > rank {
                return Some(*bucket);
            }
        }
        self.max_bucket()
    }

    pub fn max_bucket(&self) -> Option<i64> {
        self.counts.keys().next_back().copied()
    }

    /// Number of samples in buckets `>= bucket`.
    pub fn count_at_least(&self, bucket: i64) -> i64 {
        self.counts.range(bucket..).map(|(_, count)| count).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_bucket_midpoint_is_within_two_and_a_half_percent() {
        for value in [1.0, 1.7, 9.0, 42.0, 999.0, 12_345.0, 3_600_000.0] {
            let mid = log_bucket_mid(log_bucket(value));
            let error = (mid - value).abs() / value;
            assert!(error < 0.025, "value {value} mid {mid} error {error}");
        }
    }

    #[test]
    fn values_below_one_share_bucket_zero() {
        assert_eq!(log_bucket(0.0), 0);
        assert_eq!(log_bucket(-5.0), 0);
        assert_eq!(log_bucket(f64::NAN), 0);
    }

    #[test]
    fn fill_bucket_is_whole_percent_and_clamped() {
        assert_eq!(fill_bucket(0.705), 70);
        assert_eq!(fill_bucket(-0.2), 0);
        assert_eq!(fill_bucket(3.0), 150);
    }

    #[test]
    fn percentile_uses_nearest_rank_over_merged_counts() {
        // Given samples 10 x bucket 1, 10 x bucket 5 (added in two rows)
        let mut hist = Histogram::default();
        hist.add(5, 4);
        hist.add(1, 10);
        hist.add(5, 6);
        // When / Then: rank round(19 * 0.5) = 10 is the first sample of bucket 5
        assert_eq!(hist.percentile_bucket(0.5), Some(5));
        assert_eq!(hist.percentile_bucket(0.0), Some(1));
        assert_eq!(hist.percentile_bucket(0.95), Some(5));
    }

    #[test]
    fn percentile_of_an_empty_histogram_is_none() {
        assert_eq!(Histogram::default().percentile_bucket(0.5), None);
    }

    #[test]
    fn count_at_least_includes_the_threshold_bucket() {
        let mut hist = Histogram::default();
        hist.add(69, 2);
        hist.add(70, 3);
        hist.add(120, 1);
        assert_eq!(hist.count_at_least(70), 4);
    }
}
