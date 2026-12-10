use jiff::civil::{Date, DateTime};
use jiff::fmt::temporal::Pieces;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use crate::locale::{self, Form};

const START_FIELD: &str = "%Y-%m-%d %H:%M";

/// The moment `millis` in the system's time zone; `None` outside the representable range.
pub fn local(millis: f64) -> Option<ZonedDateTime> {
    Timestamp::from_millisecond(millis as i64)
        .ok()
        .map(|moment| moment.to_zoned_datetime(TimeZone::system()))
}

pub fn local_format(millis: f64, form: Form) -> String {
    local(millis)
        .map(|moment| locale::format(form, moment.datetime()))
        .unwrap_or_default()
}

pub fn utc_format(millis: f64, form: Form) -> Option<String> {
    utc_date_time(millis).map(|moment| locale::format(form, moment))
}

pub fn date_format(date: Date, form: Form) -> String {
    locale::format(form, date.into())
}

pub fn local_day(millis: f64) -> String {
    local(millis)
        .map(|moment| {
            let form = if moment.year() == ZonedDateTime::now().year() {
                Form::MonthDay
            } else {
                Form::Date
            };
            locale::format(form, moment.datetime())
        })
        .unwrap_or_default()
}

pub fn utc_today_iso() -> String {
    Timestamp::now()
        .to_zoned_datetime(TimeZone::UTC)
        .date()
        .to_string()
}

pub fn month_format(year: i16, month: i8, form: Form) -> Option<String> {
    Date::new(year, month, 1)
        .ok()
        .map(|first| date_format(first, form))
}

pub fn weekday_from_sunday(offset: usize) -> String {
    let offset = (offset % 7) as i8;
    Date::new(2023, 1, 1 + offset)
        .map(|day| date_format(day, Form::Weekday))
        .unwrap_or_default()
}

pub fn hour_of_day(hour: i8) -> String {
    Date::new(2023, 1, 1)
        .map(|day| locale::format(Form::Time, day.at(hour.rem_euclid(24), 0, 0, 0)))
        .unwrap_or_default()
}

pub fn today_iso() -> String {
    ZonedDateTime::now().date().to_string()
}

pub fn today_pgn() -> String {
    pgn_date(ZonedDateTime::now().date())
}

pub fn utc_pgn_date(millis: f64) -> Option<String> {
    utc_date_time(millis).map(|moment| pgn_date(moment.date()))
}

pub fn pgn_date(date: Date) -> String {
    format!("{:04}.{:02}.{:02}", date.year(), date.month(), date.day())
}

pub fn start_field(millis: f64) -> String {
    local(millis)
        .map(|moment| moment.strftime(START_FIELD).to_string())
        .unwrap_or_default()
}

fn utc_date_time(millis: f64) -> Option<DateTime> {
    Timestamp::from_millisecond(millis as i64)
        .ok()
        .map(|moment| moment.to_zoned_datetime(TimeZone::UTC).datetime())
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
    let time = DateTime::strptime(START_FIELD, text.trim()).ok()?;
    local_millis(time)
}
