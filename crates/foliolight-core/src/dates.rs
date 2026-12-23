// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Dates as written in files. Nothing here guesses: text that is not a real
//! date gives `None`.

/// Milliseconds since 1970-01-01 UTC.
pub type Millis = i64;

const DAY: i64 = 86_400_000;

/// Days since 1970-01-01 in the Gregorian calendar.
pub fn day_number(year: i64, month: u32, day: u32) -> Option<i64> {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > last || !(0..=9999).contains(&year) {
        return None;
    }
    // Years start in March, so the leap day comes last.
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    let of_year = (153 * ((i64::from(month) + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    Some(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
}

/// The year, month and day of a day number. The opposite of [`day_number`].
pub fn from_day_number(number: i64) -> (i64, u32, u32) {
    let shifted = number + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let part = (5 * of_year + 2) / 153;
    let day = of_year - (153 * part + 2) / 5 + 1;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

fn digits(text: &str, from: usize, count: usize) -> Option<i64> {
    let part = text.get(from..from + count)?;
    part.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
    part.parse().ok()
}

/// Read `2026-12-01` or an RFC 3339 date and time. A date alone means the
/// start of that day in UTC.
pub fn parse_iso(text: &str) -> Option<Millis> {
    let text = text.trim();
    let sep = |i: usize, c: &[u8]| text.as_bytes().get(i).is_some_and(|b| c.contains(b));
    if !sep(4, b"-") || !sep(7, b"-") {
        return None;
    }
    let day = day_number(
        digits(text, 0, 4)?,
        digits(text, 5, 2)? as u32,
        digits(text, 8, 2)? as u32,
    )? * DAY;
    if text.len() == 10 {
        return Some(day);
    }
    if !sep(10, b"Tt ") || !sep(13, b":") {
        return None;
    }
    let (hour, minute) = (digits(text, 11, 2)?, digits(text, 14, 2)?);
    let mut at = 16;
    let mut second = 0;
    let mut millis = 0;
    if sep(at, b":") {
        second = digits(text, at + 1, 2)?;
        at += 3;
        if sep(at, b".") {
            let fraction = text.get(at + 1..)?;
            let length = fraction.bytes().take_while(u8::is_ascii_digit).count();
            if length == 0 {
                return None;
            }
            let kept: String = fraction[..length].chars().take(3).collect();
            millis = format!("{kept:0<3}").parse().ok()?;
            at += 1 + length;
        }
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let zone = match text.get(at..)? {
        "" | "Z" | "z" => 0,
        zone => {
            let sign = match zone.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            if zone.len() != 6 || zone.as_bytes()[3] != b':' {
                return None;
            }
            let (h, m) = (digits(zone, 1, 2)?, digits(zone, 4, 2)?);
            if h > 23 || m > 59 {
                return None;
            }
            sign * (h * 60 + m)
        }
    };
    Some(day + ((hour * 60 + minute - zone) * 60 + second) * 1000 + millis)
}

/// `2026-12-01T10:00:00Z`, for what is written to files.
pub fn to_iso(time: Millis) -> String {
    const DAY: i64 = 86_400_000;
    let (year, month, day) = from_day_number(time.div_euclid(DAY));
    let seconds = time.rem_euclid(DAY) / 1000;
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(parse_iso("1970-01-01"), Some(0));
        assert_eq!(parse_iso("2000-02-29"), Some(951_782_400_000));
        assert_eq!(parse_iso("2026-12-01T00:00:00Z"), parse_iso("2026-12-01"));
        assert_eq!(
            parse_iso("2026-12-01T05:30:00.25+05:30"),
            Some(parse_iso("2026-12-01").unwrap() + 250)
        );
        assert_eq!(
            parse_iso("2026-11-30T19:00:00-05:00"),
            parse_iso("2026-12-01")
        );
    }

    #[test]
    fn every_day_follows_the_last() {
        let mut expected = day_number(1899, 12, 31).unwrap();
        for year in 1900..2101 {
            for month in 1..=12 {
                for day in 1..=31 {
                    if let Some(n) = day_number(year, month, day) {
                        assert_eq!(n, expected + 1);
                        assert_eq!(from_day_number(n), (year, month, day));
                        expected = n;
                    }
                }
            }
        }
    }

    #[test]
    fn not_dates() {
        for text in [
            "",
            "2026-13-01",
            "2026-02-29",
            "2026-1-1",
            "12/01/2026",
            "2026-12-01T25:00:00Z",
            "2026-12-01T10:00:00.Z",
            "2026-12-01T10:00:00+5",
            "2026-12-01x",
            "2026-é2-01",
        ] {
            assert_eq!(parse_iso(text), None, "{text}");
        }
    }

    #[test]
    fn written_dates_read_back() {
        for text in [
            "2026-12-01T10:07:09Z",
            "1969-12-31T23:59:59Z",
            "2028-02-29T00:00:00Z",
        ] {
            assert_eq!(to_iso(parse_iso(text).unwrap()), text);
        }
    }
}
