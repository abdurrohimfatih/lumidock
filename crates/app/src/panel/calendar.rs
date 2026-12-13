//! The days a month's page of the calendar shows. Pure.

use system::time::Date;

/// Six weeks, so the page keeps its height from one month to the next.
const CELLS: usize = 42;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub number: u32,
    /// Not a day left over from the month before or after.
    pub this_month: bool,
    pub today: bool,
    pub weekend: bool,
}

/// One month, with the words around it in the user's language.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonthView {
    /// Today, written out.
    pub heading: String,
    /// The month shown and its year.
    pub title: String,
    /// Above the columns, the first day of the week first.
    pub weekdays: Vec<String>,
    pub days: Vec<Day>,
}

fn leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// 0 is Monday (Sakamoto's method).
fn weekday(year: i32, month: u32, day: u32) -> usize {
    const SHIFT: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let year = if month < 3 { year - 1 } else { year };
    let sum = year + year / 4 - year / 100 + year / 400 + SHIFT[month as usize - 1] + day as i32;
    // The method counts from Sunday.
    (sum + 6).rem_euclid(7) as usize
}

/// The first day of the month `offset` months from the month of `today`.
pub fn shifted(today: Date, offset: i32) -> Date {
    let months = today.year * 12 + today.month as i32 - 1 + offset;
    Date {
        year: months.div_euclid(12),
        month: months.rem_euclid(12) as u32 + 1,
        day: 1,
    }
}

/// The page of the month starting on `first`; `week_start` is the weekday (0 is Monday)
/// in the left column.
pub fn days(first: Date, today: Date, week_start: usize) -> Vec<Day> {
    let lead = (weekday(first.year, first.month, 1) + 7 - week_start) % 7;
    let before = shifted(first, -1);
    let before_length = days_in(before.year, before.month);
    let length = days_in(first.year, first.month);
    (0..CELLS)
        .map(|cell| {
            let (number, this_month) = if cell < lead {
                (before_length - (lead - cell - 1) as u32, false)
            } else if cell < lead + length as usize {
                ((cell - lead) as u32 + 1, true)
            } else {
                ((cell - lead) as u32 - length + 1, false)
            };
            Day {
                number,
                this_month,
                today: this_month
                    && (first.year, first.month, number) == (today.year, today.month, today.day),
                // Saturday and Sunday.
                weekend: (week_start + cell) % 7 >= 5,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn knows_weekdays_and_leap_years() {
        // Sunday, 13 December 2026, and Thursday, 29 February 2024.
        assert_eq!(weekday(2026, 12, 13), 6);
        assert_eq!(weekday(2024, 2, 29), 3);
        assert_eq!((days_in(2024, 2), days_in(2026, 2)), (29, 28));
        assert_eq!((days_in(1900, 2), days_in(2000, 2)), (28, 29));
    }

    #[test]
    fn moves_across_years() {
        let today = date(2026, 12, 13);
        assert_eq!(shifted(today, 1), date(2027, 1, 1));
        assert_eq!(shifted(today, -12), date(2025, 12, 1));
        assert_eq!(shifted(date(2026, 1, 5), -1), date(2025, 12, 1));
    }

    #[test]
    fn a_page_fills_six_weeks_around_the_month() {
        let today = date(2026, 12, 13);
        // Weeks starting on Sunday: December 2026 begins on a Tuesday.
        let page = days(date(2026, 12, 1), today, 6);
        assert_eq!(page.len(), CELLS);
        let numbers: Vec<u32> = page.iter().take(4).map(|d| d.number).collect();
        assert_eq!(numbers, [29, 30, 1, 2]);
        assert!(!page[1].this_month && page[2].this_month);
        assert_eq!(page.iter().filter(|d| d.this_month).count(), 31);
        let marked: Vec<u32> = page.iter().filter(|d| d.today).map(|d| d.number).collect();
        assert_eq!(marked, [13]);
        // The outer columns are the weekend.
        assert!(page[0].weekend && page[6].weekend && !page[1].weekend);
        // Another month has no today, though it has a 13th.
        assert!(!days(date(2027, 1, 1), today, 6).iter().any(|d| d.today));
    }
}
