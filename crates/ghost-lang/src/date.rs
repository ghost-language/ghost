//! Dates and durations, and the calendar they follow: the one in use today, for
//! all years before and after.
#![deny(clippy::arithmetic_side_effects)]

use crate::zone::Zone;
use std::cmp::Ordering;
use std::fmt::{Display, Formatter, Result};

/// The years a date can be in, on the clocks of its own zone.
const FIRST_YEAR: i64 = -9999;
pub(crate) const LAST_YEAR: i64 = 9999;

const DAY: i64 = 24 * 60 * 60;

/// An instant, and the zone to read it in. Two are equal, and in order, by the
/// instant alone.
pub(crate) struct Date {
    /// Since the start of 1970 in UTC, and how much further.
    seconds: i64,
    nanos: u32,
    zone: Zone,
    /// What the clocks of the zone are ahead of UTC then.
    offset: i32,
}

/// What a calendar and a clock show. The month and the day count from one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Civil {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
}

impl Civil {
    /// The start of a day.
    pub fn day(year: i64, month: i64, day: i64) -> Civil {
        Civil { year, month, day, ..Civil::default() }
    }

    /// The seconds since clocks showed the start of 1970. The parts have to be
    /// those of a calendar, in one of the years a date can have.
    #[allow(clippy::arithmetic_side_effects)]
    fn seconds(self) -> i64 {
        // Counts years from March, so that a leap day is the last of its year.
        let year = self.year - i64::from(self.month <= 2);
        let month = (self.month + 9) % 12;
        let era = year.div_euclid(400);
        let in_era = year.rem_euclid(400);
        let in_year = (153 * month + 2) / 5 + self.day - 1;
        let days = era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + in_year - 719_468;
        days * DAY + self.hour * 3600 + self.minute * 60 + self.second
    }

    /// The opposite of `seconds`.
    #[allow(clippy::arithmetic_side_effects)]
    fn from_seconds(seconds: i64) -> Civil {
        let (days, clock) = (seconds.div_euclid(DAY) + 719_468, seconds.rem_euclid(DAY));
        let (era, in_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
        let year = (in_era - in_era / 1460 + in_era / 36_524 - in_era / 146_096) / 365;
        let in_year = in_era - (365 * year + year / 4 - year / 100);
        let month = (5 * in_year + 2) / 153;
        let day = in_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        Civil {
            year: year + era * 400 + i64::from(month <= 2),
            month,
            day,
            hour: clock / 3600,
            minute: clock / 60 % 60,
            second: clock % 60,
        }
    }
}

pub(crate) fn is_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

pub(crate) fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Whether clocks can show this in a year that a date can have.
fn is_in_range(shown: i64) -> bool {
    let first = Civil::day(FIRST_YEAR, 1, 1).seconds();
    let last = Civil { hour: 23, minute: 59, second: 59, ..Civil::day(LAST_YEAR, 12, 31) };
    (first..=last.seconds()).contains(&shown)
}

impl Date {
    /// An instant as a date, or `None` if it is outside the years there are.
    pub fn new(seconds: i64, nanos: u32, zone: Zone) -> Option<Date> {
        let offset = zone.offset(seconds);
        let shown = seconds.checked_add(offset.into())?;
        is_in_range(shown).then_some(Date { seconds, nanos, zone, offset })
    }

    /// When the clocks of a zone show this, or `None` outside the years there are.
    pub fn civil(shown: Civil, zone: Zone) -> Option<Date> {
        let years = FIRST_YEAR..=LAST_YEAR;
        years.contains(&shown.year).then(|| Date::shown(shown.seconds(), 0, zone))?
    }

    fn shown(shown: i64, nanos: u32, zone: Zone) -> Option<Date> {
        if !is_in_range(shown) {
            return None;
        }
        Date::new(zone.instant(shown), nanos, zone)
    }

    pub fn now() -> Option<Date> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
        Date::new(i64::try_from(now.as_secs()).ok()?, now.subsec_nanos(), Zone::Utc)
    }

    /// The same second, and so many nanoseconds.
    pub fn with_nanos(self, nanos: u32) -> Option<Date> {
        Date::new(self.seconds, nanos, self.zone)
    }

    /// The same instant in another zone.
    pub fn moved(&self, zone: Zone) -> Option<Date> {
        Date::new(self.seconds, self.nanos, zone)
    }

    pub fn seconds(&self) -> i64 {
        self.seconds
    }

    /// The nanoseconds since 1970, of which a whole number holds 292 years.
    pub fn nanoseconds(&self) -> i128 {
        i128::from(self.seconds).saturating_mul(1_000_000_000).saturating_add(self.nanos.into())
    }

    pub fn zone(&self) -> &Zone {
        &self.zone
    }

    pub fn offset(&self) -> i32 {
        self.offset
    }

    /// What the clocks of its zone show, in seconds since they showed 1970.
    fn local(&self) -> i64 {
        self.seconds.saturating_add(self.offset.into())
    }

    pub fn read(&self) -> Civil {
        Civil::from_seconds(self.local())
    }

    /// Nought for Sunday, up to six.
    pub fn weekday(&self) -> i64 {
        // The first of 1970 was a Thursday.
        self.local().div_euclid(DAY).saturating_add(4).rem_euclid(7)
    }

    pub fn add_seconds(&self, count: i64) -> Option<Date> {
        Date::new(self.seconds.checked_add(count)?, self.nanos, self.zone.clone())
    }

    /// The same time of day, some days later.
    pub fn add_days(&self, count: i64) -> Option<Date> {
        if count == 0 {
            // Clocks that show a time twice would go back to the first.
            return self.moved(self.zone.clone());
        }
        let shown = self.local().checked_add(count.checked_mul(DAY)?)?;
        Date::shown(shown, self.nanos, self.zone.clone())
    }

    /// The same day of the month and time of day, some months later. If that month
    /// is shorter, its last day.
    pub fn add_months(&self, count: i64) -> Option<Date> {
        if count == 0 {
            return self.moved(self.zone.clone());
        }
        let shown = self.read();
        let months = shown.year.checked_mul(12)?.checked_add(shown.month)?.checked_add(count)?;
        let months = months.checked_sub(1)?;
        let year = months.div_euclid(12);
        if !(FIRST_YEAR..=LAST_YEAR).contains(&year) {
            return None;
        }
        let month = months.rem_euclid(12).saturating_add(1);
        let day = shown.day.min(days_in_month(year, month));
        let shown = Civil { year, month, day, ..shown };
        Date::shown(shown.seconds(), self.nanos, self.zone.clone())
    }

    /// The start of the day on which its clocks show this.
    pub fn start_of(&self, year: i64, month: i64, day: i64) -> Option<Date> {
        Date::civil(Civil::day(year, month, day), self.zone.clone())
    }

    /// The last instant before this one.
    pub fn just_before(&self) -> Option<Date> {
        let (seconds, nanos) = match self.nanos.checked_sub(1) {
            Some(nanos) => (self.seconds, nanos),
            None => (self.seconds.checked_sub(1)?, 999_999_999),
        };
        Date::new(seconds, nanos, self.zone.clone())
    }

    /// Adds a duration, or takes it away for a `sign` of -1: the months, then the
    /// days, then the time.
    pub fn add(&self, duration: &Duration, sign: i64) -> Option<Date> {
        let [years, months, days, hours, minutes, seconds] = duration.0;
        let total = |count: i64, size: i64, more: i64| {
            count.checked_mul(size)?.checked_add(more)?.checked_mul(sign)
        };
        let minutes = hours.checked_mul(60)?.checked_add(minutes)?;
        self.add_months(total(years, 12, months)?)?
            .add_days(total(days, 1, 0)?)?
            .add_seconds(total(minutes, 60, seconds)?)
    }

    /// The duration that has to be added to this date to get to another, less any
    /// part of a second.
    pub fn until(&self, other: &Date) -> Duration {
        let sign = if other < self { -1 } else { 1 };
        // Whether a step goes further than the other date.
        let passes = |step: &Option<Date>| {
            let order = step.as_ref().map(|step| step.cmp(other));
            order.is_none_or(|order| {
                order == if sign < 0 { Ordering::Less } else { Ordering::Greater }
            })
        };
        // The most steps that do not, given about how many there are.
        let most = |guess: i64, step: &dyn Fn(i64) -> Option<Date>| {
            let mut count = guess;
            while count > 0 && passes(&step(count.saturating_mul(sign))) {
                count = count.saturating_sub(1);
            }
            while !passes(&step(count.saturating_add(1).saturating_mul(sign))) {
                count = count.saturating_add(1);
            }
            count
        };
        let month = |date: &Date| {
            let seen = other.moved(date.zone.clone());
            let Civil { year, month, .. } = seen.as_ref().unwrap_or(other).read();
            year.saturating_mul(12).saturating_add(month)
        };
        let from = self.read();
        let from = from.year.saturating_mul(12).saturating_add(from.month);
        let guess = month(self).saturating_sub(from).saturating_abs();
        let months = most(guess, &|count| self.add_months(count));
        let cursor = self.add_months(months.saturating_mul(sign));
        let cursor = cursor.as_ref().unwrap_or(self);

        let guess = other.seconds.saturating_sub(cursor.seconds).saturating_abs() / DAY;
        let days = most(guess, &|count| cursor.add_days(count));
        let last = cursor.add_days(days.saturating_mul(sign));
        let seconds = last.as_ref().unwrap_or(cursor).difference(other, 1).saturating_abs();
        let parts =
            [months / 12, months % 12, days, seconds / 3600, seconds / 60 % 60, seconds % 60];
        Duration(parts.map(|part| part.saturating_mul(sign)))
    }

    /// How many whole times so many seconds fit from another date to this one.
    pub fn difference(&self, other: &Date, seconds: i64) -> i64 {
        let nanos = self.nanoseconds().saturating_sub(other.nanoseconds());
        let unit = i128::from(seconds).saturating_mul(1_000_000_000);
        // The years there are have fewer seconds than this holds.
        nanos.checked_div(unit).and_then(|count| i64::try_from(count).ok()).unwrap_or(0)
    }
}

impl PartialEq for Date {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Date {}

impl PartialOrd for Date {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Date {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.seconds, self.nanos).cmp(&(other.seconds, other.nanos))
    }
}

/// As ISO 8601 has it, to the second, such as `2024-06-15T09:30:00+02:00`.
impl Display for Date {
    fn fmt(&self, out: &mut Formatter) -> Result {
        let Civil { year, month, day, hour, minute, second } = self.read();
        let sign = if year < 0 { "-" } else { "" };
        let year = year.unsigned_abs();
        write!(out, "{sign}{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")?;
        if self.offset == 0 {
            return out.write_str("Z");
        }
        let minutes = self.offset / 60;
        let sign = if minutes < 0 { '-' } else { '+' };
        let minutes = minutes.unsigned_abs();
        write!(out, "{sign}{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

/// Years, months, days, hours, minutes and seconds, each kept as it is, since a
/// month has no length of its own. Those that are not nought have one sign.
#[derive(PartialEq, Eq)]
pub(crate) struct Duration(pub [i64; 6]);

/// As ISO 8601 has it, such as `P1Y2M3DT4H5M6S`.
impl Display for Duration {
    fn fmt(&self, out: &mut Formatter) -> Result {
        if self.0 == [0; 6] {
            return out.write_str("PT0S");
        }
        out.write_str("P")?;
        for (index, (count, unit)) in self.0.iter().zip("YMDHMS".chars()).enumerate() {
            if index == 3 && self.0[3..] != [0; 3] {
                out.write_str("T")?;
            }
            if *count != 0 {
                write!(out, "{count}{unit}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::*;

    #[test]
    fn every_day_has_its_date() {
        // Two whole rounds of leap years, on both sides of the year nought.
        let mut civil = Civil::day(-400, 1, 1);
        let mut seconds = civil.seconds();
        assert_eq!(Civil::day(1970, 1, 1).seconds(), 0);
        assert_eq!(Civil::day(2024, 2, 29).seconds(), 1_709_164_800);
        let step = if cfg!(miri) { 40_000 } else { 1 };
        for count in 0..2 * 146_097 {
            if count % step == 0 {
                assert_eq!(civil.seconds(), seconds);
                assert_eq!(Civil::from_seconds(seconds), civil);
            }
            seconds += DAY;
            civil.day += 1;
            if civil.day > days_in_month(civil.year, civil.month) {
                (civil.day, civil.month) = (1, civil.month + 1);
            }
            if civil.month > 12 {
                (civil.month, civil.year) = (1, civil.year + 1);
            }
        }
        assert_eq!(civil, Civil::day(400, 1, 1));
    }

    #[test]
    fn dates_have_first_and_last_years() {
        let last = Date::civil(Civil::day(9999, 12, 31), Zone::Utc).unwrap();
        assert!(last.add_seconds(DAY - 1).is_some());
        assert!(last.add_seconds(DAY).is_none());
        assert!(last.add_days(1).is_none());
        assert!(last.add_months(1).is_none());
        assert!(last.add_months(i64::MAX).is_none());
        assert!(last.add_days(i64::MIN).is_none());
        assert!(Date::civil(Civil::day(-10_000, 12, 31), Zone::Utc).is_none());
        assert!(Date::new(i64::MIN, 0, Zone::Fixed(-60)).is_none());
    }

    #[test]
    #[cfg(feature = "time-zones")]
    fn the_way_to_a_date_leads_there() {
        // Any two dates, in zones that change their clocks, and some that skip
        // midnight or a whole day.
        let zones =
            ["UTC", "America/New_York", "America/Sao_Paulo", "Pacific/Apia", "Asia/Kolkata"];
        let zones = zones.map(|name| Zone::find(name).unwrap());
        let mut random = crate::library::random::Random::new(5);
        for _ in 0..if cfg!(miri) { 20 } else { 40_000 } {
            let mut date = || {
                let zone = &zones[random.whole(0, 4) as usize];
                Date::new(random.whole(1_200_000_000, 1_600_000_000), 0, zone.clone()).unwrap()
            };
            let (from, to) = (date(), date());
            let way = from.until(&to);
            assert!(from.add(&way, 1).unwrap() == to, "{from} {way} {to}");
            let one_way =
                way.0.iter().all(|&part| part >= 0) || way.0.iter().all(|&part| part <= 0);
            assert!(one_way, "{from} {way} {to}");
            assert!(way.0[1].abs() < 12 && way.0[2].abs() < 32, "{from} {way} {to}");
        }
    }
}
