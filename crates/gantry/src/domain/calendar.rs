//! working days (= python `domain/calendar.py`) ; all on working-day numbers: `index(d)` = working days before `d`
//! => "10 days from monday" = plain addition, weekends + holidays take care of themselves

use std::collections::BTreeSet;

use chrono::{Datelike, Duration, NaiveDate};

/// a monday
pub fn epoch() -> NaiveDate {
    NaiveDate::from_ymd_opt(2000, 1, 3).unwrap()
}

/// monday = 0
pub fn weekday(d: NaiveDate) -> u32 {
    d.weekday().num_days_from_monday()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Calendar {
    /// 0 = monday
    pub off_weekdays: BTreeSet<u32>,
    /// days off that would work
    pub holidays: BTreeSet<NaiveDate>,
    /// days on that would be off
    pub extra_days: BTreeSet<NaiveDate>,
}

impl Default for Calendar {
    fn default() -> Self {
        Calendar { off_weekdays: [5, 6].into(), holidays: BTreeSet::new(), extra_days: BTreeSet::new() }
    }
}

impl Calendar {
    /// no working day left => saturday + sunday (= python `__post_init__`)
    pub fn new(off: BTreeSet<u32>, holidays: BTreeSet<NaiveDate>, extra_days: BTreeSet<NaiveDate>) -> Self {
        let off = if off.len() >= 7 { [5, 6].into() } else { off };
        Calendar { off_weekdays: off, holidays, extra_days }
    }

    pub fn per_week(&self) -> i64 {
        7 - self.off_weekdays.len() as i64
    }

    fn weekly(&self, d: NaiveDate) -> bool {
        !self.off_weekdays.contains(&weekday(d))
    }

    pub fn is_working(&self, d: NaiveDate) -> bool {
        if self.holidays.contains(&d) {
            return false;
        }
        self.extra_days.contains(&d) || self.weekly(d)
    }

    /// working days before `d` (from a fixed starting point)
    pub fn index(&self, d: NaiveDate) -> i64 {
        let e = epoch();
        let days = (d - e).num_days();
        let (weeks, rest) = (days.div_euclid(7), days.rem_euclid(7));
        let mut count = weeks * self.per_week() + (0..rest).filter(|k| !self.off_weekdays.contains(&(*k as u32))).count() as i64;
        for &h in &self.holidays {
            if self.weekly(h) {
                if e <= h && h < d {
                    count -= 1;
                } else if d <= h && h < e {
                    count += 1;
                }
            }
        }
        for &x in &self.extra_days {
            if !self.weekly(x) && !self.holidays.contains(&x) {
                if e <= x && x < d {
                    count += 1;
                } else if d <= x && x < e {
                    count -= 1;
                }
            }
        }
        count
    }

    /// the working day numbered `n`
    pub fn date_at(&self, n: i64) -> NaiveDate {
        let guess = (n as f64 * 7.0 / self.per_week() as f64).round_ties_even() as i64;
        let mut d = epoch() + Duration::days(guess);
        while self.index(d) > n {
            d -= Duration::days(1);
        }
        while self.index(d) < n {
            d += Duration::days(1);
        }
        while !self.is_working(d) {
            d += Duration::days(1);
        }
        d
    }

    pub fn next_working(&self, d: NaiveDate) -> NaiveDate {
        self.date_at(self.index(d))
    }

    /// day after the last working day (start itself for a milestone)
    pub fn end_exclusive(&self, start: NaiveDate, duration: i64) -> NaiveDate {
        if duration <= 0 {
            return start;
        }
        self.date_at(self.index(start) + duration - 1) + Duration::days(1)
    }

    /// last day work happens (start for a milestone)
    pub fn last_day(&self, start: NaiveDate, duration: i64) -> NaiveDate {
        if duration <= 0 {
            return start;
        }
        self.date_at(self.index(start) + duration - 1)
    }

    pub fn duration_between(&self, start: NaiveDate, end_exclusive: NaiveDate) -> i64 {
        (self.index(end_exclusive) - self.index(start)).max(0)
    }

    /// working days from `start` up to + including `last`, >= 1
    pub fn duration_to_last(&self, start: NaiveDate, last: NaiveDate) -> i64 {
        (self.index(last) - self.index(start) + if self.is_working(last) { 1 } else { 0 }).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn weekends_skip() {
        let c = Calendar::default();
        assert_eq!(c.index(d(2000, 1, 10)) - c.index(d(2000, 1, 3)), 5);
        assert_eq!(c.last_day(d(2026, 12, 4), 2), d(2026, 12, 7));
        assert_eq!(c.next_working(d(2026, 12, 5)), d(2026, 12, 7));
        assert_eq!(c.date_at(c.index(d(1999, 12, 31))), d(1999, 12, 31));
    }
}
