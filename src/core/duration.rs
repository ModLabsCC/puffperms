//! Reads and writes durations such as `1d 12h`.

use super::text::{Text, empty, text, tr};

const UNITS: [(&str, i64); 7] = [
    ("years", 31_556_952),
    ("months", 2_629_746),
    ("weeks", 604_800),
    ("days", 86_400),
    ("hours", 3_600),
    ("minutes", 60),
    ("seconds", 1),
];

fn unit_of(name: &str) -> Option<usize> {
    Some(match name.to_ascii_lowercase().as_str() {
        "y" | "ys" | "year" | "years" => 0,
        "mo" | "mos" | "month" | "months" => 1,
        "w" | "ws" | "week" | "weeks" => 2,
        "d" | "ds" | "day" | "days" => 3,
        "h" | "hs" | "hr" | "hrs" | "hour" | "hours" => 4,
        "m" | "ms" | "min" | "mins" | "minute" | "minutes" => 5,
        "s" | "ss" | "sec" | "secs" | "second" | "seconds" => 6,
        _ => return None,
    })
}

/// Reads `1d12h`, `3 days, 2 hours` and the like into seconds. Units go from big to small
pub fn parse(input: &str) -> Option<i64> {
    let mut rest = input.trim();
    let mut total: i64 = 0;
    let mut last = None;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let amount: i64 = rest[..digits].parse::<i32>().ok()?.into();
        rest = rest[digits..].trim_start();
        let letters = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let unit = unit_of(&rest[..letters])?;
        if last.is_some_and(|last| unit <= last) {
            return None;
        }
        last = Some(unit);
        total = total.checked_add(UNITS[unit].1.checked_mul(amount)?)?;
        rest = rest[letters..].trim_start_matches(|c: char| c == ',' || c.is_whitespace());
    }
    Some(total)
}

fn format(mut seconds: i64, concise: bool, accuracy: usize) -> Text {
    let part = |amount: i64, unit: &str| {
        let form = if concise {
            "short"
        } else if amount == 1 {
            "singular"
        } else {
            "plural"
        };
        tr(format!("duration.unit.{unit}.{form}")).args([text(amount)])
    };
    let mut out = empty();
    let mut size = 0;
    for (unit, length) in UNITS {
        let amount = seconds / length;
        if amount > 0 {
            seconds -= amount * length;
            if size > 0 {
                out = out.append(text(" "));
            }
            out = out.append(part(amount, unit));
            size += 1;
        }
        if seconds <= 0 || size >= accuracy {
            break;
        }
    }
    if size == 0 {
        return part(0, "seconds");
    }
    out
}

pub fn duration_long(seconds: i64) -> Text {
    format(seconds, false, usize::MAX)
}

pub fn duration_concise(seconds: i64) -> Text {
    format(seconds, true, usize::MAX)
}

/// At most the three biggest units
pub fn duration_concise_low_accuracy(seconds: i64) -> Text {
    format(seconds, true, 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_read_like_in_luckperms() {
        assert_eq!(parse("1d"), Some(86_400));
        assert_eq!(parse("1d12h"), Some(129_600));
        assert_eq!(parse("3 days, 2 hours"), Some(266_400));
        assert_eq!(parse("1mo"), Some(2_629_746));
        assert_eq!(parse("5m"), Some(300));
        assert_eq!(parse("1h1d"), None);
        assert_eq!(parse("abc"), None);
        assert_eq!(parse("12"), None);
    }

    #[test]
    fn durations_are_written_with_units() {
        assert_eq!(duration_concise(90_061).plain("en"), "1d 1h 1m 1s");
        assert_eq!(duration_long(3_600).plain("en"), "1 hour");
        assert_eq!(duration_long(0).plain("en"), "0 seconds");
    }
}
