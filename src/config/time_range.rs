//! Time range tools.

use std::{fmt, str::FromStr};

use chrono::{
    DateTime, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone, Utc,
};
use chrono_tz::{GapInfo, Tz};
use serde::{Deserialize, Serialize};
use serde_with::{DeserializeFromStr, SerializeDisplay};
use serenity::all::Timestamp;

type MaybeTime = Option<DateTime<Utc>>;

/// Which end of a `TimeRange` a `TimeBound` is used as.
///
/// # Variants
///
/// - `Start` - The start of a range.
/// - `End` - The end of a range.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Start,
    End,
}

/// Accepted formats for datetimes with no UTC offset.
const LOCAL_DATETIME_FORMATS: [&str; 4] = [
    "%Y-%m-%dT%H:%M:%S%.f",
    "%Y-%m-%d %H:%M:%S%.f",
    "%Y-%m-%dT%H:%M",
    "%Y-%m-%d %H:%M",
];

/// Convert a local datetime in `tz` to UTC.
///
/// If the local time happens twice (clocks going back), the earlier instant is
/// used for a start and the later one for an end, so that the range covers both.
/// If the local time is skipped (clocks going forward), the first instant after
/// the skipped period is used.
///
/// # Arguments
///
/// - `local` (`NaiveDateTime`) - The local datetime.
/// - `tz` (`Tz`) - The timezone the datetime is in.
/// - `edge` (`Edge`) - Which end of a range the datetime is for.
///
/// # Returns
///
/// - `MaybeTime` - The UTC time, or `None` if it is out of range.
fn local_to_utc(local: NaiveDateTime, tz: Tz, edge: Edge) -> MaybeTime {
    let candidates = tz.from_local_datetime(&local);
    match edge {
        Edge::Start => candidates.earliest(),
        Edge::End => candidates.latest(),
    }
    .or_else(|| GapInfo::new(&local, &tz)?.end)
    .map(|dt| dt.with_timezone(&Utc))
}

/// One end of a `TimeRange`.
///
/// # Variants
///
/// - `Absolute(DateTime<Utc>)` - A fixed point in time.
/// - `LocalDateTime(NaiveDateTime)` - A date and time in the guild's timezone.
/// - `LocalDate(NaiveDate)` - A whole day in the guild's timezone. Starts at the beginning of the day, or ends at the end of it.
/// - `Relative(TimeDelta)` - An offset from the current time. Negative means in the past, and zero is written as "now".
#[derive(
    SerializeDisplay, DeserializeFromStr, Clone, Copy, PartialEq, Eq, Debug,
)]
pub enum TimeBound {
    Absolute(DateTime<Utc>),
    LocalDateTime(NaiveDateTime),
    LocalDate(NaiveDate),
    Relative(TimeDelta),
}
impl TimeBound {
    /// Get the local datetime of this bound, if it depends on a timezone.
    ///
    /// # Arguments
    ///
    /// - `edge` (`Edge`) - Which end of a range this bound is.
    ///
    /// # Returns
    ///
    /// - `Option<NaiveDateTime>` - The local datetime, or `None` if this bound doesn't depend on a timezone.
    fn local(self, edge: Edge) -> Option<NaiveDateTime> {
        match (self, edge) {
            (Self::LocalDateTime(dt), _) => Some(dt),
            (Self::LocalDate(date), Edge::Start) => {
                Some(date.and_time(NaiveTime::MIN))
            }
            (Self::LocalDate(date), Edge::End) => {
                date.and_hms_nano_opt(23, 59, 59, 999_999_999)
            }
            (Self::Absolute(_) | Self::Relative(_), _) => None,
        }
    }

    /// Resolve to a concrete time, relative to `now`.
    ///
    /// # Arguments
    ///
    /// - `self` (`undefined`) - The `TimeBound` to resolve.
    /// - `now` (`DateTime<Utc>`) - The relative time to resolve with.
    /// - `tz` (`Tz`) - The timezone to interpret local times in.
    /// - `edge` (`Edge`) - Which end of a range this bound is.
    ///
    /// # Returns
    ///
    /// - `Result<DateTime<Utc>, String>` - The result of resolving.
    ///
    /// # Errors
    ///
    /// * If the time is out of range.
    pub fn resolve(
        self,
        now: DateTime<Utc>,
        tz: Tz,
        edge: Edge,
    ) -> Result<DateTime<Utc>, String> {
        match self {
            Self::Absolute(dt) => Some(dt),
            Self::Relative(delta) => now.checked_add_signed(delta),
            Self::LocalDateTime(_) | Self::LocalDate(_) => self
                .local(edge)
                .and_then(|local| local_to_utc(local, tz, edge)),
        }
        .ok_or_else(|| format!("Time out of range: '{self}'"))
    }
}
impl FromStr for TimeBound {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();

        if trimmed.eq_ignore_ascii_case("now") {
            return Ok(Self::Relative(TimeDelta::zero()));
        }

        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Ok(Self::Absolute(dt.with_timezone(&Utc)));
        }

        for format in LOCAL_DATETIME_FORMATS {
            if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, format) {
                return Ok(Self::LocalDateTime(dt));
            }
        }
        if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
            return Ok(Self::LocalDate(date));
        }

        let unsigned = trimmed.trim_start_matches(['-', '+']);
        let duration = humantime::parse_duration(unsigned)
            .map_err(|_| format!("Unrecognized date or duration: '{s}'"))?;
        let is_negative = match trimmed.strip_suffix(unsigned) {
            Some("-") => true,
            Some("+") => false,
            // "7d" could mean either direction, so don't guess
            Some("") => {
                return Err(format!(
                    "Duration '{trimmed}' needs a sign: use '-{trimmed}' for the past or '+{trimmed}' for the future"
                ));
            }
            _ => return Err(format!("Unrecognized date or duration: '{s}'")),
        };
        let delta = TimeDelta::from_std(duration).map_err(|e| e.to_string())?;

        Ok(Self::Relative(if is_negative { -delta } else { delta }))
    }
}
impl fmt::Display for TimeBound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absolute(dt) => write!(f, "{}", dt.to_rfc3339()),
            Self::LocalDateTime(dt) => {
                write!(f, "{}", dt.format("%Y-%m-%dT%H:%M:%S%.f"))
            }
            Self::LocalDate(date) => write!(f, "{}", date.format("%Y-%m-%d")),
            Self::Relative(delta) if delta.is_zero() => write!(f, "now"),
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
#[serde(deny_unknown_fields)]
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
    /// * If the start is relative and not in the past.
    fn new(
        name: &str,
        start: Option<TimeBound>,
        end: Option<TimeBound>,
    ) -> Result<Self, String> {
        // relative times move with the current time, so a start that isn't in
        // the past would never be reached
        if let Some(bound @ TimeBound::Relative(delta)) = start
            && delta >= TimeDelta::zero()
        {
            return Err(format!(
                "Time range '{name}' cannot start at '{bound}', since that moves forward with the current time and would never be reached. To log from now on, use today's date as the start"
            ));
        }

        let reversed = match (start, end) {
            (Some(TimeBound::Absolute(s)), Some(TimeBound::Absolute(e))) => {
                e < s
            }
            (Some(TimeBound::Relative(s)), Some(TimeBound::Relative(e))) => {
                e < s
            }
            // bounds of different kinds can only be compared once resolved
            (Some(s), Some(e)) => {
                match (s.local(Edge::Start), e.local(Edge::End)) {
                    (Some(s), Some(e)) => e < s,
                    _ => false,
                }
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

    /// Parse a `TimeRange` from datetime strings.
    ///
    /// Allows for absolute, local, or relative times. Dates and times without a
    /// UTC offset are local, and get their timezone when resolved.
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
    /// * If the start is relative and not in the past.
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
    /// The end may be before the start, in which case the range is empty.
    ///
    /// # Arguments
    ///
    /// - `&self` (`undefined`) - The `TimeRange` to resolve.
    /// - `now` (`DateTime<Utc>`) - The time to resolve relative to.
    /// - `tz` (`Tz`) - The timezone to interpret local times in.
    ///
    /// # Returns
    ///
    /// - `Result<(MaybeTime, MaybeTime), String>` - The result of resolving.
    ///
    /// # Errors
    ///
    /// * If either of the times are out of range.
    pub fn resolve(
        &self,
        now: DateTime<Utc>,
        tz: Tz,
    ) -> Result<(MaybeTime, MaybeTime), String> {
        let start = self
            .start
            .map(|b| b.resolve(now, tz, Edge::Start))
            .transpose()?;
        let end = self
            .end
            .map(|b| b.resolve(now, tz, Edge::End))
            .transpose()?;

        Ok((start, end))
    }

    /// Get the name of this `TimeRange`.
    ///
    /// # Returns
    ///
    /// - `&str` - The name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Checks if this `TimeRange` is empty, meaning its end is before its start.
    ///
    /// This can happen as time passes, like with a relative start and a fixed
    /// end.
    ///
    /// # Arguments
    ///
    /// - `&self` (`TimeRange`) - The `TimeRange` to check.
    /// - `now` (`DateTime<Utc>`) - The time to resolve relative to.
    /// - `tz` (`Tz`) - The timezone to interpret local times in.
    ///
    /// # Returns
    ///
    /// - `Result<bool, String>` - The result of the check.
    ///
    /// # Errors
    ///
    /// * If this `TimeRange`'s times cannot be resolved.
    pub fn is_empty(&self, now: DateTime<Utc>, tz: Tz) -> Result<bool, String> {
        let (start, end) = self.resolve(now, tz)?;
        Ok(matches!((start, end), (Some(s), Some(e)) if e < s))
    }

    /// Checks if a discord timestamp is within a this `TimeRange`.
    ///
    /// # Arguments
    ///
    /// - `&self` (`undefined`) - The `TimeRange` to check.
    /// - `ts` (`Timestamp`) - The `Timestamp` to check.
    /// - `now` (`DateTime<Utc>`) - The time to resolve relative to.
    /// - `tz` (`Tz`) - The timezone to interpret local times in.
    ///
    /// # Returns
    ///
    /// - `Result<bool, String>` - The result of the check
    ///
    /// # Errors
    ///
    /// * If this `TimeRange`'s times cannot be resolved.
    pub fn contains(
        &self,
        ts: Timestamp,
        now: DateTime<Utc>,
        tz: Tz,
    ) -> Result<bool, String> {
        let (start, end) = self.resolve(now, tz)?;
        let start = start.unwrap_or(DateTime::<Utc>::MIN_UTC);
        let end = end.unwrap_or(DateTime::<Utc>::MAX_UTC);

        Ok((start..=end).contains(&*ts))
    }
}
impl TryFrom<RawTimeRange> for TimeRange {
    type Error = String;

    fn try_from(value: RawTimeRange) -> Result<Self, Self::Error> {
        Self::new(&value.name, value.start, value.end)
    }
}

#[cfg(test)]
mod tests {
    use chrono_tz::{America::New_York, Asia::Tokyo, Pacific::Apia, Tz::UTC};

    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn resolve(s: &str, tz: Tz, edge: Edge) -> DateTime<Utc> {
        s.parse::<TimeBound>()
            .unwrap()
            .resolve(utc("2026-06-15T12:00:00Z"), tz, edge)
            .unwrap()
    }

    #[test]
    fn local_datetime_uses_timezone() {
        for s in [
            "2026-01-01T09:30:00",
            "2026-01-01 09:30:00",
            "2026-01-01T09:30",
            "2026-01-01 09:30",
        ] {
            assert_eq!(
                resolve(s, New_York, Edge::Start),
                utc("2026-01-01T14:30:00Z")
            );
            assert_eq!(
                resolve(s, Tokyo, Edge::Start),
                utc("2026-01-01T00:30:00Z")
            );
        }
        // daylight time has a different offset
        assert_eq!(
            resolve("2026-07-01T09:30", New_York, Edge::Start),
            utc("2026-07-01T13:30:00Z")
        );
    }

    #[test]
    fn explicit_offset_and_relative_ignore_timezone() {
        for tz in [UTC, New_York, Tokyo] {
            assert_eq!(
                resolve("2026-01-01T00:00:00+02:00", tz, Edge::Start),
                utc("2025-12-31T22:00:00Z")
            );
            assert_eq!(
                resolve("-7d", tz, Edge::Start),
                utc("2026-06-08T12:00:00Z")
            );
        }
    }

    #[test]
    fn date_covers_whole_local_day() {
        let range =
            TimeRange::parse("day", Some("2026-01-01"), Some("2026-01-01"))
                .unwrap();
        let contains = |ts: &str| {
            range.contains(utc(ts).into(), utc(ts), New_York).unwrap()
        };
        assert!(!contains("2026-01-01T04:59:59.999Z"));
        assert!(contains("2026-01-01T05:00:00Z"));
        assert!(contains("2026-01-02T04:59:59.999Z"));
        assert!(!contains("2026-01-02T05:00:00Z"));
    }

    #[test]
    fn expired_mixed_range_is_empty() {
        let range =
            TimeRange::parse("r", Some("-7d"), Some("2026-01-10T00:00:00Z"))
                .unwrap();
        let ts = utc("2026-01-09T00:00:00Z").into();

        let active = utc("2026-01-15T00:00:00Z");
        assert_eq!(range.is_empty(active, UTC), Ok(false));
        assert_eq!(range.contains(ts, active, UTC), Ok(true));

        let expired = utc("2026-01-20T00:00:00Z");
        assert_eq!(range.is_empty(expired, UTC), Ok(true));
        assert_eq!(range.contains(ts, expired, UTC), Ok(false));
    }

    #[test]
    fn repeated_local_time_covers_both_instants() {
        let s = "2026-11-01T01:30:00";
        assert_eq!(
            resolve(s, New_York, Edge::Start),
            utc("2026-11-01T05:30:00Z")
        );
        assert_eq!(
            resolve(s, New_York, Edge::End),
            utc("2026-11-01T06:30:00Z")
        );
    }

    #[test]
    fn skipped_local_time_moves_past_gap() {
        for edge in [Edge::Start, Edge::End] {
            assert_eq!(
                resolve("2026-03-08T02:30:00", New_York, edge),
                utc("2026-03-08T07:00:00Z")
            );
            // Samoa skipped this entire day
            assert_eq!(
                resolve("2011-12-30", Apia, edge),
                utc("2011-12-30T10:00:00Z")
            );
        }
    }

    #[test]
    fn reversed_local_bounds_are_rejected() {
        for (start, end) in [
            ("2026-01-02", "2026-01-01"),
            ("2026-01-01T10:00", "2026-01-01T09:00"),
            ("2026-01-02T00:00", "2026-01-01"),
        ] {
            assert!(TimeRange::parse("r", Some(start), Some(end)).is_err());
        }
        assert!(
            TimeRange::parse("r", Some("2026-01-01T10:00"), Some("2026-01-01"))
                .is_ok()
        );
    }

    #[test]
    fn relative_bounds_are_ordered() {
        let parse = |start, end| TimeRange::parse("r", Some(start), Some(end));
        assert!(parse("-1d", "-7d").is_err());
        assert!(parse("-7d", "-1d").is_ok());
        assert!(parse("-7d", "-7d").is_ok());
    }

    #[test]
    fn out_of_range_relative_time_is_an_error() {
        let now = utc("2026-01-01T00:00:00Z");
        for (start, end) in [(Some("-300000y"), None), (None, Some("+300000y"))]
        {
            let range = TimeRange::parse("r", start, end).unwrap();
            assert!(range.resolve(now, UTC).is_err());
            assert!(range.contains(now.into(), now, UTC).is_err());
        }
    }

    #[test]
    fn missing_bounds_are_unlimited() {
        let now = utc("2026-06-01T00:00:00Z");
        let day = "2026-01-10";
        // (start, end, contains before, contains after)
        for (start, end, before, after) in [
            (Some(day), None, false, true),
            (None, Some(day), true, false),
            (None, None, true, true),
        ] {
            let range = TimeRange::parse("r", start, end).unwrap();
            let contains =
                |ts: &str| range.contains(utc(ts).into(), now, UTC).unwrap();
            assert_eq!(contains("2016-01-01T00:00:00Z"), before);
            assert_eq!(contains("2036-01-01T00:00:00Z"), after);
        }
    }

    #[test]
    fn bounds_survive_display_round_trip() {
        for s in [
            "2026-01-01",
            "2026-01-01T09:30",
            "2026-01-01 09:30:15.25",
            "2026-01-01T09:30:00-05:00",
            "-7d",
            "+1h 30m",
        ] {
            let bound: TimeBound = s.parse().unwrap();
            assert_eq!(bound.to_string().parse(), Ok(bound));
        }
    }

    #[test]
    fn now_is_the_current_time() {
        for s in ["now", "NOW", " now ", "+0s", "-0s"] {
            let bound: TimeBound = s.parse().unwrap();
            assert_eq!(bound, TimeBound::Relative(TimeDelta::zero()));
            assert_eq!(bound.to_string(), "now");
        }

        let now = utc("2026-06-15T12:00:00Z");
        let range = TimeRange::parse("r", Some("-7d"), Some("now")).unwrap();
        assert_eq!(
            range.resolve(now, New_York),
            Ok((Some(utc("2026-06-08T12:00:00Z")), Some(now)))
        );
    }

    #[test]
    fn start_that_is_never_reached_is_rejected() {
        for start in ["now", "+0s", "+7d"] {
            for end in [None, Some("+30d"), Some("2030-01-01")] {
                let err = TimeRange::parse("r", Some(start), end).unwrap_err();
                assert!(err.contains("never be reached"), "{err}");
            }
        }
        assert!(TimeRange::parse("r", Some("-1s"), None).is_ok());
    }

    #[test]
    fn durations_need_one_sign() {
        assert_eq!(
            "-90d".parse(),
            Ok(TimeBound::Relative(TimeDelta::days(-90)))
        );
        assert_eq!(
            "+90d".parse(),
            Ok(TimeBound::Relative(TimeDelta::days(90)))
        );

        let err = "90d".parse::<TimeBound>().unwrap_err();
        assert!(err.contains("'-90d'") && err.contains("'+90d'"), "{err}");

        for s in ["--90d", "+-90d", "-", "+"] {
            assert!(s.parse::<TimeBound>().is_err(), "accepted '{s}'");
        }
    }

    #[test]
    fn invalid_bounds_are_rejected() {
        for s in ["", "abc", "2026-02-30", "2026-01-01T25:00"] {
            assert!(s.parse::<TimeBound>().is_err(), "accepted '{s}'");
        }
    }
}
