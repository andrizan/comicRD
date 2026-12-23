//! Dates and sizes as the app shows them.

use jiff::{Timestamp, civil::Date, tz::TimeZone};

/// The local calendar day of a time in seconds since 1970; `None` for "never".
pub fn local_day(seconds: i64) -> Option<Date> {
    if seconds <= 0 {
        return None;
    }
    let time = Timestamp::from_second(seconds).ok()?;
    Some(time.to_zoned_datetime(TimeZone::system()).date())
}

/// `23/12/2026`, or nothing for "never".
pub fn date(seconds: i64) -> String {
    local_day(seconds).map_or_else(String::new, |day| {
        format!("{:02}/{:02}/{}", day.day(), day.month(), day.year())
    })
}

/// `24.24 GB`, or a dash when the size is not known.
pub fn bytes(size: i64) -> String {
    const KB: f64 = 1024.;
    if size <= 0 {
        return "—".to_string();
    }
    let value = size as f64;
    if value < KB {
        format!("{size} B")
    } else if value < KB * KB {
        format!("{:.1} KB", value / KB)
    } else if value < KB * KB * KB {
        format!("{:.1} MB", value / (KB * KB))
    } else {
        format!("{:.2} GB", value / (KB * KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_pick_their_unit() {
        for (size, text) in [
            (0, "—"),
            (-4, "—"),
            (900, "900 B"),
            (1536, "1.5 KB"),
            (5 * 1024 * 1024, "5.0 MB"),
            (26_027_501_978, "24.24 GB"),
        ] {
            assert_eq!(bytes(size), text);
        }
    }

    #[test]
    fn dates_are_day_first_and_empty_for_never() {
        // Noon UTC is the same day in every time zone people live in, bar the
        // Pacific's edge.
        assert_eq!(date(1_798_027_200), "23/12/2026");
        assert_eq!(date(0), "");
    }
}
