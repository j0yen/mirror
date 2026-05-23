//! ISO-week date helpers.
//!
//! mirror operates on weekly slices. We need to:
//!  * parse a `YYYY-WW` label,
//!  * decide whether a Unix timestamp (seconds) falls inside that week,
//!  * format a `YYYY-WW` label for the current Unix timestamp.
//!
//! Implemented without `chrono` to keep dependency count zero.

#![allow(
    clippy::as_conversions,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::missing_const_for_fn,
    clippy::similar_names
)]

use std::time::{SystemTime, UNIX_EPOCH};

/// An ISO-week label: year + week (1..=53).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoWeek {
    /// ISO year.
    pub year: i32,
    /// ISO week number, 1..=53.
    pub week: u32,
}

impl IsoWeek {
    /// Parse a `YYYY-Www` label (e.g. `2026-W21`) or `YYYY-WW`
    /// (e.g. `2026-21`).
    ///
    /// # Errors
    ///
    /// Returns an error when the label does not match either supported shape
    /// or the week number is outside `1..=53`.
    pub fn parse(label: &str) -> Result<Self, String> {
        let s = label.trim();
        let (year_s, week_s) = if let Some((a, b)) = s.split_once("-W") {
            (a, b)
        } else if let Some((a, b)) = s.split_once('-') {
            (a, b)
        } else {
            return Err(format!("week label '{label}' missing separator"));
        };
        let year: i32 = year_s
            .parse()
            .map_err(|_| format!("week label '{label}' has non-integer year"))?;
        let week: u32 = week_s
            .parse()
            .map_err(|_| format!("week label '{label}' has non-integer week"))?;
        if !(1..=53).contains(&week) {
            return Err(format!("week '{week}' out of range 1..=53"));
        }
        Ok(Self { year, week })
    }

    /// Format as `YYYY-Www` (the canonical ISO 8601 form).
    #[must_use]
    pub fn format(self) -> String {
        format!("{:04}-W{:02}", self.year, self.week)
    }

    /// Return the inclusive Unix-timestamp bounds (seconds since epoch, UTC)
    /// of this ISO week.
    #[must_use]
    pub fn bounds_unix(self) -> (i64, i64) {
        let start = iso_week_start_unix(self.year, self.week);
        let end = start + 7 * 86_400 - 1;
        (start, end)
    }
}

/// The ISO week of `now_unix` (UTC).
#[must_use]
pub fn iso_week_of(now_unix: i64) -> IsoWeek {
    let (y, m, d) = civil_from_days(now_unix.div_euclid(86_400));
    iso_week_of_ymd(y, m, d)
}

/// Current wall-clock ISO week.
#[must_use]
pub fn now() -> IsoWeek {
    let secs: i64 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| {
            #[allow(clippy::cast_possible_wrap)]
            {
                d.as_secs() as i64
            }
        })
        .unwrap_or(0);
    iso_week_of(secs)
}

// ----- Calendar math (Howard Hinnant's algorithm, adapted) -----

/// Convert serial day number (days since 1970-01-01) to (year, month, day).
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    #[allow(clippy::cast_sign_loss)]
    let doe = (z - era * 146_097) as u64; // 0..=146096
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // 0..=399
    #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
    let y = yoe as i32 + (era as i32) * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // 0..=365
    let mp = (5 * doy + 2) / 153; // 0..=11
    #[allow(clippy::cast_possible_truncation)]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    #[allow(clippy::cast_possible_truncation)]
    let m = if mp < 10 { (mp + 3) as u32 } else { (mp - 9) as u32 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Convert (year, month, day) to serial day number.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    #[allow(clippy::cast_sign_loss)]
    let yoe = (y - era * 400) as i64; // 0..=399
    let mp = if m > 2 { m - 3 } else { m + 9 }; // 0..=11
    let doy = (153 * i64::from(mp) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    i64::from(era) * 146_097 + doe - 719_468
}

/// Day-of-week: 1=Mon..7=Sun.
fn weekday(days: i64) -> u32 {
    // 1970-01-01 was a Thursday (4).
    let w = (days + 4).rem_euclid(7);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let w = w as u32; // 0..=6, where 0 = Sunday
    if w == 0 { 7 } else { w }
}

/// ISO week containing the given calendar date.
fn iso_week_of_ymd(y: i32, m: u32, d: u32) -> IsoWeek {
    let days = days_from_civil(y, m, d);
    let wd = weekday(days); // 1..=7
    // The ISO week is the week containing the nearest Thursday.
    let thursday = days + 4 - i64::from(wd);
    let (ty, _, _) = civil_from_days(thursday);
    // Week number = floor((ordinal day of that Thursday - 1) / 7) + 1.
    let jan1 = days_from_civil(ty, 1, 1);
    let week = (thursday - jan1) / 7 + 1;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let week_u = week as u32;
    IsoWeek { year: ty, week: week_u }
}

fn iso_week_start_unix(year: i32, week: u32) -> i64 {
    // Jan 4 is always in ISO week 1.
    let jan4 = days_from_civil(year, 1, 4);
    let wd = weekday(jan4);
    let week1_monday = jan4 - i64::from(wd - 1);
    let monday = week1_monday + i64::from(week - 1) * 7;
    monday * 86_400
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn known_iso_weeks() {
        // 2026-05-22 is a Friday; ISO week 21 of 2026.
        let days = days_from_civil(2026, 5, 22);
        let unix = days * 86_400;
        let w = iso_week_of(unix);
        assert_eq!(w, IsoWeek { year: 2026, week: 21 });
    }

    #[test]
    fn parse_roundtrip() {
        let w = IsoWeek::parse("2026-W21").expect("parse");
        assert_eq!(w.format(), "2026-W21");
        let w2 = IsoWeek::parse("2026-21").expect("parse");
        assert_eq!(w2, w);
    }

    #[test]
    fn bounds_contain_midweek() {
        let w = IsoWeek { year: 2026, week: 21 };
        let (lo, hi) = w.bounds_unix();
        // 2026-05-20 12:00 UTC should land inside week 21.
        let mid = days_from_civil(2026, 5, 20) * 86_400 + 12 * 3_600;
        assert!(lo <= mid && mid <= hi);
    }
}
