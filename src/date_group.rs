//! Explorer-style date buckets adapted from PecoFence (Apache-2.0),
//! crates/core/src/date_group.rs.

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DateBucket {
    Today,
    Yesterday,
    ThisWeek,
    ThisMonth,
    Earlier,
    Unknown,
}

impl DateBucket {
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::ThisWeek => "This week",
            Self::ThisMonth => "This month",
            Self::Earlier => "Earlier",
            Self::Unknown => "Date unavailable",
        }
    }
}

#[derive(Clone, Copy)]
pub struct CivilDate {
    pub year: u16,
    pub month: u16,
    pub day: u16,
}

impl CivilDate {
    /// Days since 1970-01-01. The 400-year cycle avoids month-length and leap-year tables.
    fn day_number(self) -> i64 {
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let in_era = year - era * 400;
        let march_month = (i64::from(self.month) + 9) % 12;
        let day_of_year = (153 * march_month + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + day_of_year - 719_468
    }

    pub fn bucket(self, today: Self) -> DateBucket {
        let current = today.day_number();
        match current - self.day_number() {
            days if days <= 0 => DateBucket::Today,
            1 => DateBucket::Yesterday,
            days if days <= (current + 3).rem_euclid(7) => DateBucket::ThisWeek,
            _ if self.year == today.year && self.month == today.month => DateBucket::ThisMonth,
            _ => DateBucket::Earlier,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping_uses_local_calendar_weeks_and_months() {
        let date = |month, day| CivilDate {
            year: 2026,
            month,
            day,
        };
        let today = date(10, 1);
        assert!(date(10, 2).bucket(today) == DateBucket::Today);
        assert!(date(9, 30).bucket(today) == DateBucket::Yesterday);
        assert!(date(9, 28).bucket(today) == DateBucket::ThisWeek);
        assert!(date(9, 27).bucket(today) == DateBucket::Earlier);
        assert!(date(10, 1).bucket(date(10, 28)) == DateBucket::ThisMonth);
    }
}
