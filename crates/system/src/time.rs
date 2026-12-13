//! The clock, formatted the way the user's locale writes dates.

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{
    GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, LOCALE_IFIRSTDAYOFWEEK,
    LOCALE_SSHORTESTDAYNAME1, TIME_FORMAT_FLAGS,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{HSTRING, PCWSTR};

/// Formats now. The patterns are Windows date and time pictures, e.g. `ddd d MMM` and
/// `HH:mm`; an empty pattern is left out.
pub fn now(date: &str, time: &str) -> String {
    let moment = unsafe { GetLocalTime() };
    [format_date(&moment, date), format_time(&moment, time)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ")
}

fn text(buffer: &[u16], length: i32) -> String {
    // The length includes the terminator; zero means failure.
    String::from_utf16_lossy(&buffer[..length.max(1) as usize - 1])
}

fn format_date(moment: &SYSTEMTIME, pattern: &str) -> String {
    if pattern.is_empty() {
        return String::new();
    }
    let mut buffer = [0u16; 128];
    let length = unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            Default::default(),
            Some(moment),
            &HSTRING::from(pattern),
            Some(&mut buffer),
            PCWSTR::null(),
        )
    };
    text(&buffer, length)
}

fn format_time(moment: &SYSTEMTIME, pattern: &str) -> String {
    if pattern.is_empty() {
        return String::new();
    }
    let mut buffer = [0u16; 128];
    let length = unsafe {
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_FORMAT_FLAGS(0),
            Some(moment),
            &HSTRING::from(pattern),
            Some(&mut buffer),
        )
    };
    text(&buffer, length)
}

/// A day of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn today() -> Date {
    let moment = unsafe { GetLocalTime() };
    Date {
        year: moment.wYear.into(),
        month: moment.wMonth.into(),
        day: moment.wDay.into(),
    }
}

/// `date` written after a Windows date picture, in the user's language.
pub fn written(date: Date, pattern: &str) -> String {
    let moment = SYSTEMTIME {
        wYear: date.year as u16,
        wMonth: date.month as u16,
        wDay: date.day as u16,
        ..Default::default()
    };
    format_date(&moment, pattern)
}

fn locale_text(kind: u32) -> String {
    let mut buffer = [0u16; 32];
    let length = unsafe { GetLocaleInfoEx(PCWSTR::null(), kind, Some(&mut buffer)) };
    text(&buffer, length)
}

/// The shortest names of the weekdays in the user's language, Monday first.
pub fn weekday_names() -> [String; 7] {
    std::array::from_fn(|day| locale_text(LOCALE_SSHORTESTDAYNAME1 + day as u32))
}

/// The day the user's week starts on; 0 is Monday.
pub fn first_weekday() -> usize {
    locale_text(LOCALE_IFIRSTDAYOFWEEK).parse().unwrap_or(0) % 7
}

/// How long until the next minute starts, a little late rather than early.
pub fn millis_to_next_minute(second: u16, millis: u16) -> u32 {
    let passed = u32::from(second) * 1000 + u32::from(millis);
    60_000u32.saturating_sub(passed) + 30
}

pub fn until_next_minute() -> u32 {
    let moment = unsafe { GetLocalTime() };
    millis_to_next_minute(moment.wSecond, moment.wMilliseconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_to_the_minute_boundary() {
        assert_eq!(millis_to_next_minute(0, 0), 60_030);
        assert_eq!(millis_to_next_minute(59, 999), 31);
        assert_eq!(millis_to_next_minute(30, 500), 29_530);
    }

    #[test]
    fn reads_the_calendar_of_the_user() {
        let date = Date {
            year: 2026,
            month: 12,
            day: 13,
        };
        assert_eq!(written(date, "yyyy-MM-dd"), "2026-12-13");
        assert!(weekday_names().iter().all(|name| !name.is_empty()));
        assert!(first_weekday() < 7);
        assert!(today().year >= 2026);
    }

    #[test]
    fn formats_and_skips_empty_patterns() {
        assert_eq!(now("", ""), "");
        assert_eq!(now("yyyy", "").len(), 4);
        assert_eq!(now("", "HH:mm").len(), 5);
    }
}
