//! The time in seconds since 1970, and how to write it.

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    i64::try_from(millis() / 1000).unwrap_or(i64::MAX)
}

pub fn millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

/// Year, month and day of a number of days since 1970
fn date(days: i64) -> (i64, i64, i64) {
    // http://howardhinnant.github.io/date_algorithms.html#civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn parts(seconds: i64) -> (i64, i64, i64, i64, i64, i64) {
    let (year, month, day) = date(seconds.div_euclid(86_400));
    let rest = seconds.rem_euclid(86_400);
    (year, month, day, rest / 3_600, rest / 60 % 60, rest % 60)
}

/// `2026-12-31 @ 23:59:59`, in UTC
pub fn format(seconds: i64) -> String {
    let (year, month, day, h, m, s) = parts(seconds);
    format!("{year:04}-{month:02}-{day:02} @ {h:02}:{m:02}:{s:02}")
}

/// `2026-12-31-23-59`, for the name of a file
pub fn for_file(seconds: i64) -> String {
    let (year, month, day, h, m, _) = parts(seconds);
    format!("{year:04}-{month:02}-{day:02}-{h:02}-{m:02}")
}

/// `2026-12-31 23:59:59 UTC`, for the website
pub fn for_web(seconds: i64) -> String {
    format(seconds).replace('@', "").replace("  ", " ") + " UTC"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_as_dates() {
        assert_eq!(format(0), "1970-01-01 @ 00:00:00");
        assert_eq!(format(1_709_210_096), "2024-02-29 @ 12:34:56");
        assert_eq!(for_file(1_798_761_599), "2026-12-31-23-59");
        assert_eq!(for_web(0), "1970-01-01 00:00:00 UTC");
    }
}
