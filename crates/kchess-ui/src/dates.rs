//! Dates and times as the app shows them: moments in milliseconds since the epoch, shown in the
//! system's time zone or in UTC, with `strftime` patterns.

use jiff::civil::{Date, DateTime};
use jiff::fmt::temporal::Pieces;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

/// The moment `millis` in the system's time zone; `None` outside the representable range.
pub fn local(millis: f64) -> Option<ZonedDateTime> {
    Timestamp::from_millisecond(millis as i64)
        .ok()
        .map(|moment| moment.to_zoned_datetime(TimeZone::system()))
}

/// The moment `millis` in the system's time zone, written by `pattern`; empty when out of range.
pub fn local_format(millis: f64, pattern: &str) -> String {
    local(millis)
        .map(|moment| moment.strftime(pattern).to_string())
        .unwrap_or_default()
}

/// The moment `millis` in UTC, written by `pattern`; `None` when out of range.
pub fn utc_format(millis: f64, pattern: &str) -> Option<String> {
    Timestamp::from_millisecond(millis as i64)
        .ok()
        .map(|moment| moment.strftime(pattern).to_string())
}

/// Now in the system's time zone, written by `pattern`: `today("%Y-%m-%d")`.
pub fn today(pattern: &str) -> String {
    ZonedDateTime::now().strftime(pattern).to_string()
}

/// Now, in milliseconds since the epoch.
pub fn now_millis() -> i64 {
    Timestamp::now().as_millisecond()
}

/// `moment` as RFC 3339 in UTC to the millisecond: `2026-11-17T09:30:00.123Z`.
pub fn rfc3339_millis(moment: Timestamp) -> String {
    format!("{moment:.3}")
}

/// The calendar day an RFC 3339 time is written on, in its own offset: `2026-11-04` from
/// `2026-11-04T23:30:00-05:00`.
pub fn written_date(rfc3339: &str) -> Option<Date> {
    rfc3339.parse::<Timestamp>().ok()?;
    Pieces::parse(rfc3339).ok().map(|pieces| pieces.date())
}

/// A wall-clock time in the system's time zone, as milliseconds; `None` for a time the zone
/// skips or repeats (a daylight-saving change).
#[doc(hidden)]
pub fn local_millis(time: DateTime) -> Option<f64> {
    TimeZone::system()
        .to_ambiguous_zoned_datetime(time)
        .unambiguous()
        .ok()
        .map(|moment| moment.timestamp().as_millisecond() as f64)
}

/// A start typed as "2026-10-25 14:00", in local time, as milliseconds.
pub fn parse_start(text: &str) -> Option<f64> {
    let time = DateTime::strptime("%Y-%m-%d %H:%M", text.trim()).ok()?;
    local_millis(time)
}

#[cfg(test)]
mod tests {
    use super::*;

}
