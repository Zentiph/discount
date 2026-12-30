//! Converts time ranges to message IDs.
//!
//! Discord IDs contain the time they were made at, so a scan can jump straight
//! to the start of a time range.

use chrono::{DateTime, Utc};

use crate::config::guild_config::GuildConfig;

/// The start of 2015, which times in Discord IDs are relative to.
const DISCORD_EPOCH_MS: i64 = 1_420_070_400_000;

/// How many bits come after the time in a Discord ID.
const TIME_SHIFT: u32 = 22;

/// The highest ID there can be, since they're stored as signed integers.
const MAX_ID: u64 = i64::MAX.cast_unsigned();

/// The message IDs inside of a guild's time ranges.
///
/// Consists of inclusive, sorted intervals that don't overlap.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Intervals(Vec<(u64, u64)>);
impl Intervals {
    /// Get the intervals of a guild's time ranges.
    ///
    /// # Arguments
    ///
    /// - `config` (`&GuildConfig`) - The guild's config.
    /// - `now` (`DateTime<Utc>`) - The time to resolve relative times with.
    ///
    /// # Returns
    ///
    /// - `Result<Self, String>` - The intervals. Without time ranges, this is everything.
    ///
    /// # Errors
    ///
    /// * If a time range cannot be resolved.
    pub fn new(
        config: &GuildConfig,
        now: DateTime<Utc>,
    ) -> Result<Self, String> {
        if config.time_ranges.is_empty() {
            return Ok(Self(vec![(0, MAX_ID)]));
        }

        let mut intervals = Vec::new();
        for range in &config.time_ranges {
            let (start, end) = range.resolve(now, config.timezone)?;
            let first = start.map_or(0, first_id);
            // everything in the same millisecond as the end
            let last = end
                .map_or(MAX_ID, |end| first_id(end) | ((1 << TIME_SHIFT) - 1));
            let is_reversed =
                matches!((start, end), (Some(s), Some(e)) if e < s);
            if !is_reversed {
                intervals.push((first, last));
            }
        }
        intervals.sort_unstable();

        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (first, last) in intervals {
            match merged.last_mut() {
                Some(previous) if first <= previous.1.saturating_add(1) => {
                    previous.1 = previous.1.max(last);
                }
                _ => merged.push((first, last)),
            }
        }
        Ok(Self(merged))
    }

    /// Find where to continue scanning from.
    ///
    /// # Arguments
    ///
    /// - `through` (`u64`) - The last ID that has been handled.
    ///
    /// # Returns
    ///
    /// - `Option<(u64, u64)>` - The ID to get messages after, and the last ID of the interval they're in. `None` if there's nothing left.
    pub fn next(&self, through: u64) -> Option<(u64, u64)> {
        self.0
            .iter()
            .find(|(_, last)| through < *last)
            .map(|&(first, last)| (through.max(first.saturating_sub(1)), last))
    }

    /// Check if something from before a time could be needed.
    ///
    /// # Arguments
    ///
    /// - `time` (`DateTime<Utc>`) - The time.
    ///
    /// # Returns
    ///
    /// - `bool` - Whether any interval starts at or before it.
    pub fn start_by(&self, time: DateTime<Utc>) -> bool {
        let id = first_id(time) | ((1 << TIME_SHIFT) - 1);
        self.0.first().is_some_and(|(first, _)| *first <= id)
    }
}

/// Get the lowest ID that can be made at a time.
fn first_id(time: DateTime<Utc>) -> u64 {
    let ms = (time.timestamp_millis() - DISCORD_EPOCH_MS)
        .clamp(0, i64::MAX >> TIME_SHIFT);
    ms.cast_unsigned() << TIME_SHIFT
}

#[cfg(test)]
mod tests {
    use serenity::all::MessageId;

    use super::*;

    fn intervals(ranges: &[(&str, &str)]) -> Intervals {
        let mut raw = String::new();
        for (start, end) in ranges {
            raw += "[[time_ranges]]\nname = \"r\"\n";
            for (key, value) in [("start", start), ("end", end)] {
                if !value.is_empty() {
                    raw += &format!("{key} = \"{value}\"\n");
                }
            }
        }
        let now = "2026-06-15T00:00:00Z".parse().unwrap();
        Intervals::new(&toml::from_str(&raw).unwrap(), now).unwrap()
    }

    fn id(time: &str) -> u64 {
        first_id(time.parse().unwrap())
    }

    #[test]
    fn ids_match_discord() {
        // the example from Discord's documentation
        let time = "2016-04-30T11:18:25.796Z".parse().unwrap();
        assert_eq!(first_id(time), 175928847299117063 >> 22 << 22);
        assert_eq!(*MessageId::new(first_id(time)).created_at(), time);

        assert_eq!(id("2000-01-01T00:00:00Z"), 0);
        assert!(first_id(DateTime::<Utc>::MAX_UTC) <= MAX_ID);
        assert_eq!(first_id(DateTime::<Utc>::MIN_UTC), 0);
    }

    #[test]
    fn no_ranges_is_everything() {
        let all = intervals(&[]);
        assert_eq!(all.next(0), Some((0, MAX_ID)));
        assert_eq!(all.next(500), Some((500, MAX_ID)));
        assert_eq!(all.next(MAX_ID), None);
    }

    #[test]
    fn gaps_are_jumped_over() {
        // out of order, with two that overlap
        let ranges = intervals(&[
            ("2026-03-01", "2026-03-31"),
            ("2026-01-01", "2026-01-10"),
            ("2026-01-05", "2026-01-20"),
        ]);
        let january = id("2026-01-01T00:00:00Z");
        let january_end = id("2026-01-21T00:00:00Z") - 1;
        let march = id("2026-03-01T00:00:00Z");
        let march_end = id("2026-04-01T00:00:00Z") - 1;

        assert_eq!(ranges.next(0), Some((january - 1, january_end)));
        let middle = january + 5;
        assert_eq!(ranges.next(middle), Some((middle, january_end)));
        assert_eq!(ranges.next(january_end), Some((march - 1, march_end)));
        assert_eq!(ranges.next(march_end), None);
    }

    #[test]
    fn expired_ranges_are_empty() {
        let ranges = intervals(&[("-7d", "2026-01-01")]);
        assert_eq!(ranges.next(0), None);
        assert!(!ranges.start_by(DateTime::<Utc>::MAX_UTC));
    }

    #[test]
    fn start_by_compares_with_earliest_start() {
        let ranges = intervals(&[("2026-03-01", ""), ("2026-02-01", "")]);
        for (time, expected) in [
            ("2026-01-31T23:59:59Z", false),
            ("2026-02-01T00:00:00Z", true),
            ("2026-05-01T00:00:00Z", true),
        ] {
            assert_eq!(ranges.start_by(time.parse().unwrap()), expected);
        }
    }
}
