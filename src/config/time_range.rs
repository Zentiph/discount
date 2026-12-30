//! Time range tools.

use std::{fmt, str::FromStr};

use chrono::{DateTime, Duration, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_with::{DeserializeFromStr, SerializeDisplay};

type MaybeTime = Option<DateTime<Utc>>;

/// One end of a `TimeRange`.
///
/// # Variants
///
/// - `Absolute(DateTime<Utc>)` - A fixed point in time.
/// - `Relative(TimeDelta)` - An offset from the current time. Negative means in the past.
#[derive(
    SerializeDisplay, DeserializeFromStr, Clone, Copy, PartialEq, Eq, Debug,
)]
pub enum TimeBound {
    Absolute(DateTime<Utc>),
    Relative(TimeDelta),
}
impl TimeBound {
    /// Resolve to a concrete time, relative to `now`.
    ///
    /// # Arguments
    ///
    /// - `self` (`undefined`) - The `TimeBound` to resolve.
    /// - `now` (`DateTime<Utc>`) - The relative time to resolve with.
    ///
    /// # Returns
    ///
    /// - `Result<DateTime<Utc>, String>` - The result of resolving.
    ///
    /// # Errors
    ///
    /// * If the relative time is out of range.
    pub fn resolve(self, now: DateTime<Utc>) -> Result<DateTime<Utc>, String> {
        match self {
            Self::Absolute(dt) => Ok(dt),
            Self::Relative(delta) => now
                .checked_add_signed(delta)
                .ok_or_else(|| format!("Relative time out of range: '{self}'")),
        }
    }
}
impl FromStr for TimeBound {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();

        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Ok(Self::Absolute(dt.with_timezone(&Utc)));
        }

        let (is_negative, duration_str) = match trimmed.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
        };

        let duration = humantime::parse_duration(duration_str)
            .map_err(|_| format!("Unrecognized date or duration: '{s}'"))?;
        let delta = TimeDelta::from_std(duration).map_err(|e| e.to_string())?;

        Ok(Self::Relative(if is_negative { -delta } else { delta }))
    }
}
impl fmt::Display for TimeBound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absolute(dt) => write!(f, "{}", dt.to_rfc3339()),
            Self::Relative(delta) => {
                let sign = if *delta < TimeDelta::zero() { '-' } else { '+' };
                let duration = delta.abs().to_std().map_err(|_| fmt::Error)?;
                write!(f, "{sign}{}", humantime::format_duration(duration))
            }
        }
    }
}

/// A raw version of a `TimeRange` with no validation.
///
/// Used as an intermediate in serde deserialization.
///
/// # Fields
///
/// - `name` (`String`) - The name of the time range.
/// - `start` (`Option<TimeBound>`) - The start of the span.
/// - `end` (`Option<TimeBound>`) - The end of the span.
#[derive(Deserialize)]
struct RawTimeRange {
    name: String,
    start: Option<TimeBound>,
    end: Option<TimeBound>,
}

/// A range of time to look for data in.
///
/// # Fields
///
/// - `name` (`String`) - The name of the time span.
/// - `start` (`Option<TimeBound>`) - The start of the span (or `None` for no limit).
/// - `end` (`Option<TimeBound>`) - The end of the span (or `None` for no limit).
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(try_from = "RawTimeRange")]
pub struct TimeRange {
    name: String,

    #[serde(default)]
    start: Option<TimeBound>,

    #[serde(default)]
    end: Option<TimeBound>,
}
impl TimeRange {
    /// Create a new `TimeRange`.
    ///
    /// # Arguments
    ///
    /// - `name` (`&str`) - The name to describe the range.
    /// - `start` (`Option<TimeBound>`) - The start date, or `None` for no limit.
    /// - `end` (`Option<TimeBound>`) - The end date, or `None` for no limit.
    ///
    /// # Returns
    ///
    /// - `Result<Self, String>` - The the result of creating the `TimeRange`.
    ///
    /// # Errors
    ///
    /// * If the end date is sooner than the start date.
    fn new(
        name: &str,
        start: Option<TimeBound>,
        end: Option<TimeBound>,
    ) -> Result<Self, String> {
        let reversed = match (start, end) {
            (Some(TimeBound::Absolute(s)), Some(TimeBound::Absolute(e))) => {
                e < s
            }
            (Some(TimeBound::Relative(s)), Some(TimeBound::Relative(e))) => {
                e < s
            }
            _ => false,
        };
        if reversed {
            return Err(format!(
                "Time range '{name}' cannot have its end before its start"
            ));
        };

        Ok(Self {
            name: name.to_owned(),
            start,
            end,
        })
    }

    /// Parse a `chrono::DateTime` from an input string.
    ///
    /// Allows for absolute or relative times.
    ///
    /// # Arguments
    ///
    /// - `input` (`&str`) - The datetime string to parse.
    ///
    /// # Returns
    ///
    /// - `Result<DateTime<Utc>, String>` - The result of parsing.
    ///
    /// # Errors
    ///
    /// * If the datetime string is invalid.
    fn parse_datetime(input: &str) -> Result<DateTime<Utc>, String> {
        let trimmed = input.trim();

        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Ok(dt.with_timezone(&Utc));
        }

        let (is_negative, duration_str) =
            if let Some(rest) = trimmed.strip_prefix('-') {
                (true, rest)
            } else if let Some(rest) = trimmed.strip_prefix('+') {
                (false, rest)
            } else {
                (false, trimmed)
            };

        if let Ok(std_dur) = humantime::parse_duration(duration_str) {
            let delta =
                Duration::from_std(std_dur).map_err(|e| e.to_string())?;
            return Ok(if is_negative {
                Utc::now() - delta
            } else {
                Utc::now() + delta
            });
        }

        Err(format!("Unrecognized date or duration: '{input}'"))
    }

    /// Parse a `TimeRange` from datetime strings.
    ///
    /// Allows for absolute or relative times.
    ///
    /// # Arguments
    ///
    /// - `name` (`&str`) - The name describing the time range.
    /// - `start` (`Option<&str>`) - The start date, or `None` for no limit.
    /// - `end` (`Option<&str>`) - The end date, or `None` for no limit.
    ///
    /// # Returns
    ///
    /// - `Result<Self, String>` - The result of creating the `TimeRange`.
    ///
    /// # Errors
    ///
    /// * If parsing a datetime string fails.
    /// * If the end time is before the start time.
    pub fn parse(
        name: &str,
        start: Option<&str>,
        end: Option<&str>,
    ) -> Result<Self, String> {
        Self::new(
            name,
            start.map(str::parse::<TimeBound>).transpose()?,
            end.map(str::parse::<TimeBound>).transpose()?,
        )
    }

    /// Resolve both bounds to concrete times, relative to `now`.
    ///
    /// # Arguments
    ///
    /// - `&self` (`undefined`) - The `TimeRange` to resolve.
    /// - `now` (`DateTime<Utc>`) - The time to resolve relative to.
    ///
    /// # Returns
    ///
    /// - `Result<(MaybeTime, MaybeTime), String>` - The result of resolving.
    ///
    /// # Errors
    ///
    /// * If either of the relative times are out of range.
    pub fn resolve(
        &self,
        now: DateTime<Utc>,
    ) -> Result<(MaybeTime, MaybeTime), String> {
        let start = self.start.map(|b| b.resolve(now)).transpose()?;
        let end = self.end.map(|b| b.resolve(now)).transpose()?;

        if let (Some(s), Some(e)) = (start, end)
            && e < s
        {
            return Err(format!(
                "A time range cannot have its end date before its start date (start: {s}, end: {e})"
            ));
        }
        Ok((start, end))
    }
}
impl TryFrom<RawTimeRange> for TimeRange {
    type Error = String;

    fn try_from(value: RawTimeRange) -> Result<Self, Self::Error> {
        Self::new(&value.name, value.start, value.end)
    }
}
