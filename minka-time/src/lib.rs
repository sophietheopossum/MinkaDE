//! Calendar arithmetic and the form a date is written in, for every MinkaDE
//! app that counts days or shows a date.
//!
//! The arithmetic is Howard Hinnant's pair of algorithms for the proleptic
//! Gregorian calendar, exact for every year an app meets:
//! [`days_from_civil`] and [`civil_from_days`]. The shell's calendar,
//! MinkaSyu's build dates and MinkaThermal's days each had a copy.
//!
//! A date is written `d/M/yyyy` with no leading zeros ([`dmy`]), as
//! everywhere in MinkaDE.
//!
//! std only, and no clock: what the time is and which zone it is in stay
//! with the caller (the toolkit's `LocalTime`, `localtime_r`).

/// Days from 1/1/1970 to a date, negative before it. `month` is 1 to 12.
/// A `day` past the end of the month counts on into the next month, so a
/// caller checks a date it was given against [`days_in_month`].
pub const fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    // The year starts in March, which puts the leap day at its end.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date `days` after 1/1/1970, as (year, month, day):
/// [`days_from_civil`] reversed.
pub const fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = yoe + era * 400 + (month <= 2) as i64;
    (year, month, day)
}

/// Whether the year has a 29th of February.
pub const fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// How many days the month has. `month` is 1 to 12.
pub const fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The day of the week `days` after 1/1/1970, which was a Thursday: 0 is
/// Monday and 6 is Sunday.
pub const fn weekday(days: i64) -> u32 {
    (days + 3).rem_euclid(7) as u32
}

/// `d/M/yyyy`, no leading zeros: 7/7/2026.
pub fn dmy(day: u32, month: u32, year: i64) -> String {
    format!("{day}/{month}/{year}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_days_count_from_the_first_of_january_1970() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(1969, 12, 31), -1);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(2026, 12, 12), 20_799);
        assert_eq!(days_from_civil(1900, 2, 28), -25_509);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(20_799), (2026, 12, 12));
    }

    /// Every day of 2800 years, in order: each is the day after the one
    /// before it, months have the days `days_in_month` says, and the two
    /// directions agree.
    #[test]
    fn every_day_follows_the_one_before_it() {
        let first = days_from_civil(-400, 1, 1);
        let last = days_from_civil(2400, 12, 31);
        let (mut year, mut month, mut day) = (-400_i64, 1_u32, 1_u32);
        for days in first..=last {
            assert_eq!(civil_from_days(days), (year, month, day), "day {days}");
            assert_eq!(days_from_civil(year, month, day), days);
            if day < days_in_month(year, month) {
                day += 1;
            } else if month < 12 {
                (month, day) = (month + 1, 1);
            } else {
                (year, month, day) = (year + 1, 1, 1);
            }
        }
        assert_eq!((year, month, day), (2401, 1, 1));
    }

    #[test]
    fn a_century_is_a_leap_year_only_every_fourth_one() {
        assert!(is_leap(2024) && is_leap(2000) && is_leap(0) && is_leap(-4));
        assert!(!is_leap(2026) && !is_leap(1900) && !is_leap(2100) && !is_leap(-100));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
        // A month as the days between its first and the next month's first.
        for (year, month) in [(2024, 2), (2026, 2), (1900, 2), (2026, 11), (2026, 12)] {
            let (next_year, next_month) = if month == 12 {
                (year + 1, 1)
            } else {
                (year, month + 1)
            };
            let between =
                days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1);
            assert_eq!(i64::from(days_in_month(year, month)), between);
        }
    }

    #[test]
    fn the_week_starts_on_monday() {
        // 1/1/1970 was a Thursday, 12/12/2026 a Saturday, 31/12/1969 a Wednesday.
        assert_eq!(weekday(0), 3);
        assert_eq!(weekday(days_from_civil(2026, 12, 12)), 5);
        assert_eq!(weekday(-1), 2);
        assert_eq!(weekday(days_from_civil(1900, 2, 28)), 2);
        assert_eq!(weekday(days_from_civil(2026, 12, 14)), 0);
        assert_eq!(weekday(days_from_civil(2026, 12, 13)), 6);
    }

    #[test]
    fn a_date_is_written_without_leading_zeros() {
        assert_eq!(dmy(7, 7, 2026), "7/7/2026");
        assert_eq!(dmy(12, 12, 2026), "12/12/2026");
    }
}
