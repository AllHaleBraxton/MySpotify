//! How numbers are rounded and written.

const MS_PER_SECOND: i64 = 1000;

pub fn minutes(ms: i64) -> i64 {
    ms.div_euclid(60 * MS_PER_SECOND)
}

/// Such as `1d 10h 49m 54s`, without the parts that are zero.
pub fn duration(ms: i64) -> String {
    let seconds = ms / MS_PER_SECOND;
    let parts = [
        (seconds / 86_400, "d"),
        (seconds / 3600 % 24, "h"),
        (seconds / 60 % 60, "m"),
        (seconds % 60, "s"),
    ];
    let parts: Vec<_> = parts
        .into_iter()
        .filter(|(value, _)| *value > 0)
        .map(|(value, unit)| format!("{value}{unit}"))
        .collect();
    if parts.is_empty() {
        "0s".to_owned()
    } else {
        parts.join(" ")
    }
}

/// With commas between thousands, such as `12,345`.
pub fn grouped(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut text = if value < 0 { "-" } else { "" }.to_owned();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Growth from `old` to `new` in percent. Between -100 and 100 if one is zero.
pub fn percent_more(old: i64, new: i64) -> i64 {
    match (old, new) {
        _ if old == new => 0,
        (0, _) => 100,
        (_, 0) => -100,
        _ if new > old => (new - old) * 100 / old,
        _ => -((old - new) * 100 / old),
    }
}

/// `part / whole` in percent, rounded down to `digits` digits after the point.
pub fn percent(part: f64, whole: f64, digits: i32) -> f64 {
    if whole == 0.0 {
        return 0.0;
    }
    floor_to(part / whole * 100.0, digits)
}

/// Same for whole numbers, such as counts.
pub fn percent_of(part: i64, whole: i64, digits: i32) -> f64 {
    percent(as_float(part), as_float(whole), digits)
}

pub fn floor_to(value: f64, digits: i32) -> f64 {
    let factor = 10_f64.powi(digits);
    // 0.29 * 100 is slightly less than 29.
    (value * factor + 1e-7).floor() / factor
}

/// Exact for everything that people can listen to in a lifetime.
#[expect(
    clippy::cast_precision_loss,
    reason = "far below 2^53 for counts and for milliseconds"
)]
pub fn as_float(value: i64) -> f64 {
    value as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_durations() {
        assert_eq!(duration(0), "0s");
        assert_eq!(duration(999), "0s");
        assert_eq!(duration(240_000), "4m");
        assert_eq!(duration(125_394_000), "1d 10h 49m 54s");
        assert_eq!(minutes(119_999), 1);
    }

    #[test]
    fn separates_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(-1_234_567), "-1,234,567");
    }

    #[test]
    fn compares_numbers() {
        assert_eq!(percent_more(5, 5), 0);
        assert_eq!(percent_more(0, 5), 100);
        assert_eq!(percent_more(5, 0), -100);
        assert_eq!(percent_more(3, 4), 33);
        assert_eq!(percent_more(4, 3), -25);
        assert_eq!(percent_more(100, 350), 250);
    }

    #[test]
    fn rounds_percentages_down() {
        assert_eq!(percent_of(2, 3, 2), 66.66);
        assert_eq!(percent_of(2, 3, 0), 66.0);
        assert_eq!(percent_of(29, 100, 1), 29.0);
        assert_eq!(percent_of(1, 0, 1), 0.0);
        assert_eq!(floor_to(2015.349, 2), 2015.34);
    }
}
