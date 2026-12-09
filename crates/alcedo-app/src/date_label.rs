//! Which kind of date label a message gets in a list, by how old it is.
//!
//! Only the choice lives here. Each front end writes the text itself in the
//! user's language (GLib in the GNOME app, `Intl.DateTimeFormat` in the web
//! front end), so no date formatting happens in this crate.

use chrono::{Datelike, NaiveDate};

/// How far back, in days, a date still counts as "this week".
const WEEKDAY_WINDOW_DAYS: i64 = 6;

/// The shape of a date label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateLabelKind {
    /// Today: show the time of day.
    TimeToday,
    /// Earlier in the past week (same year): show the weekday name.
    WeekdayThisWeek,
    /// Earlier this year: show day and month.
    DateThisYear,
    /// Another year: show day, month and year.
    FullDate,
}

/// Pick the label kind for `date`, both given as the user's local calendar dates.
///
/// A past week that crosses New Year gets [`DateLabelKind::FullDate`], because
/// the year changed.
pub fn label_kind(date: NaiveDate, today: NaiveDate) -> DateLabelKind {
    if date == today {
        DateLabelKind::TimeToday
    } else if date.year() != today.year() {
        DateLabelKind::FullDate
    } else if date < today && (today - date).num_days() <= WEEKDAY_WINDOW_DAYS {
        DateLabelKind::WeekdayThisWeek
    } else {
        DateLabelKind::DateThisYear
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    #[test]
    fn same_day_shows_the_time() {
        assert_eq!(
            label_kind(day(2026, 9, 9), day(2026, 9, 9)),
            DateLabelKind::TimeToday
        );
    }

    #[test]
    fn past_six_days_show_the_weekday() {
        let today = day(2026, 9, 9);
        assert_eq!(
            label_kind(day(2026, 9, 8), today),
            DateLabelKind::WeekdayThisWeek
        );
        assert_eq!(
            label_kind(day(2026, 9, 3), today),
            DateLabelKind::WeekdayThisWeek
        );
    }

    #[test]
    fn seven_days_back_shows_day_and_month() {
        assert_eq!(
            label_kind(day(2026, 9, 2), day(2026, 9, 9)),
            DateLabelKind::DateThisYear
        );
    }

    #[test]
    fn another_year_shows_the_full_date() {
        assert_eq!(
            label_kind(day(2025, 9, 9), day(2026, 9, 9)),
            DateLabelKind::FullDate
        );
        assert_eq!(
            label_kind(day(2025, 12, 30), day(2026, 1, 2)),
            DateLabelKind::FullDate
        );
    }

    #[test]
    fn a_future_date_in_this_year_is_not_a_weekday() {
        assert_eq!(
            label_kind(day(2026, 9, 10), day(2026, 9, 9)),
            DateLabelKind::DateThisYear
        );
    }
}
