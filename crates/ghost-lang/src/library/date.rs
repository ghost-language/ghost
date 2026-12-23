//! `ghost:date`, and the methods of durations.

use super::{Args, Functions, Listed};
use crate::date::{Civil, Date, Duration, LAST_YEAR, days_in_month, is_leap};
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::{MAX_TEXT, fault};
use crate::value::{Arity, Gc, Outcome, Value};
use crate::zone::Zone;
use std::fmt::Write as _;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub(super) const METHODS: Functions = &[
    ("now", "date.now()", Arity(0, 0), |machine, args| machine.date(Date::now(), args)),
    ("today", "date.today()", Arity(0, 0), |machine, args| {
        let start = Date::now().and_then(|now| start_of_day(&now));
        machine.date(start, args)
    }),
    ("of", "date.of()", Arity(3, 6), |machine, args| from_parts(machine, args, Zone::Utc)),
    ("ofInZone", "date.ofInZone()", Arity(4, 7), |machine, args| {
        let last = args.count - 1;
        let zone = zone_at(machine, args, last)?;
        from_parts(machine, Args { count: last, ..args }, zone)
    }),
    ("parseISO", "date.parseISO()", Arity(1, 1), |machine, args| {
        let text = machine.string(args, 0)?;
        let date = parse(&text).ok_or_else(|| {
            let message = format!("`{}` cannot read `{}` as an ISO 8601 date", args.name, &**text);
            let help = "an ISO date looks like 2024-01-15 or 2024-01-15T09:30:00Z";
            Box::new(Fault::new(Kind::Value, message).with_help(help))
        })?;
        machine.date(Some(date), args)
    }),
    ("fromUnix", "date.fromUnix()", Arity(1, 1), |machine, args| {
        let seconds = machine.integer(args, 0)?;
        machine.date(Date::new(seconds, 0, Zone::Utc), args)
    }),
    ("toUnix", "date.toUnix()", Arity(1, 1), |machine, args| {
        read(machine, args, |date| date.seconds())
    }),
    ("toUnixNano", "date.toUnixNano()", Arity(1, 1), |machine, args| {
        let date = machine.date_at(args, 0)?;
        i64::try_from(date.nanoseconds()).map(Value::Integer).map_err(|_| {
            let message = format!("`{}` cannot count as far as {}", args.name, *date);
            let help = "a whole number holds the nanoseconds of the years 1678 to 2261";
            Box::new(Fault::new(Kind::Value, message).with_help(help))
        })
    }),
    ("format", "date.format()", Arity(2, 2), |machine, args| {
        let date = machine.date_at(args, 0)?;
        let pattern = machine.string(args, 1)?;
        machine.text(format(&date, &pattern))
    }),
    ("inTimeZone", "date.inTimeZone()", Arity(2, 2), |machine, args| {
        let date = machine.date_at(args, 0)?;
        let zone = zone_at(machine, args, 1)?;
        machine.date(date.moved(zone), args)
    }),
    ("timeZone", "date.timeZone()", Arity(1, 1), |machine, args| {
        let date = machine.date_at(args, 0)?;
        Ok(machine.heap.string(date.zone().name()))
    }),
    ("zoneOffset", "date.zoneOffset()", Arity(1, 1), |machine, args| {
        read(machine, args, |date| date.offset().into())
    }),
    ("addDays", "date.addDays()", TWO, |m, args| shift(m, args, 1, Date::add_days)),
    ("subDays", "date.subDays()", TWO, |m, args| shift(m, args, -1, Date::add_days)),
    ("addWeeks", "date.addWeeks()", TWO, |m, args| shift(m, args, 7, Date::add_days)),
    ("subWeeks", "date.subWeeks()", TWO, |m, args| shift(m, args, -7, Date::add_days)),
    ("addMonths", "date.addMonths()", TWO, |m, args| shift(m, args, 1, Date::add_months)),
    ("subMonths", "date.subMonths()", TWO, |m, args| shift(m, args, -1, Date::add_months)),
    ("addYears", "date.addYears()", TWO, |m, args| shift(m, args, 12, Date::add_months)),
    ("subYears", "date.subYears()", TWO, |m, args| shift(m, args, -12, Date::add_months)),
    ("addHours", "date.addHours()", TWO, |m, args| shift(m, args, HOUR, Date::add_seconds)),
    ("subHours", "date.subHours()", TWO, |m, args| shift(m, args, -HOUR, Date::add_seconds)),
    ("addMinutes", "date.addMinutes()", TWO, |m, args| shift(m, args, MINUTE, Date::add_seconds)),
    ("subMinutes", "date.subMinutes()", TWO, |m, args| shift(m, args, -MINUTE, Date::add_seconds)),
    ("addSeconds", "date.addSeconds()", TWO, |m, args| shift(m, args, 1, Date::add_seconds)),
    ("subSeconds", "date.subSeconds()", TWO, |m, args| shift(m, args, -1, Date::add_seconds)),
    ("isSameDay", "date.isSameDay()", TWO, |machine, args| {
        let day = |date: Gc<Date>| {
            let Civil { year, month, day, .. } = date.read();
            (year, month, day)
        };
        let same = day(machine.date_at(args, 0)?) == day(machine.date_at(args, 1)?);
        Ok(Value::Bool(same))
    }),
    ("isWeekend", "date.isWeekend()", Arity(1, 1), |machine, args| {
        Ok(Value::Bool(matches!(machine.date_at(args, 0)?.weekday(), 0 | 6)))
    }),
    ("isLeapYear", "date.isLeapYear()", Arity(1, 1), |machine, args| {
        Ok(Value::Bool(is_leap(machine.date_at(args, 0)?.read().year)))
    }),
    ("differenceInDays", "date.differenceInDays()", TWO, |m, args| difference(m, args, DAY)),
    ("differenceInHours", "date.differenceInHours()", TWO, |m, args| difference(m, args, HOUR)),
    ("differenceInMinutes", "date.differenceInMinutes()", TWO, |m, args| {
        difference(m, args, MINUTE)
    }),
    ("differenceInSeconds", "date.differenceInSeconds()", TWO, |m, args| difference(m, args, 1)),
    ("duration", "date.duration()", Arity(3, 6), |machine, args| {
        let mut parts = [0; 6];
        for (index, part) in parts.iter_mut().enumerate().take(args.count) {
            *part = machine.integer(args, index)?;
        }
        if parts.iter().any(|&part| part > 0) && parts.iter().any(|&part| part < 0) {
            let wanted = "all positive, all negative, or zero";
            let message = format!(
                "`{}` expects every component to point the same direction - {wanted}",
                args.name
            );
            return Err(fault(Kind::Value, message));
        }
        Ok(Value::Duration(machine.heap.add(Duration(parts))))
    }),
    ("durationBetween", "date.durationBetween()", TWO, |machine, args| {
        let (to, from) = (machine.date_at(args, 0)?, machine.date_at(args, 1)?);
        Ok(Value::Duration(machine.heap.add(from.until(&to))))
    }),
    ("addDuration", "date.addDuration()", TWO, |machine, args| add_duration(machine, args, 1)),
    ("subDuration", "date.subDuration()", TWO, |machine, args| add_duration(machine, args, -1)),
    ("startOfDay", "date.startOfDay()", Arity(1, 1), |m, args| start(m, args, start_of_day)),
    ("endOfDay", "date.endOfDay()", Arity(1, 1), |machine, args| {
        end(machine, args, |shown| day_after(shown, 1))
    }),
    ("startOfWeek", "date.startOfWeek()", Arity(1, 1), |machine, args| {
        start(machine, args, |date| {
            let (year, month, day) = day_after(date.read(), -date.weekday());
            date.start_of(year, month, day)
        })
    }),
    ("endOfWeek", "date.endOfWeek()", Arity(1, 1), |machine, args| {
        let left = 7 - machine.date_at(args, 0)?.weekday();
        end(machine, args, |shown| day_after(shown, left))
    }),
    ("startOfMonth", "date.startOfMonth()", Arity(1, 1), |machine, args| {
        start(machine, args, |date| {
            let Civil { year, month, .. } = date.read();
            date.start_of(year, month, 1)
        })
    }),
    ("endOfMonth", "date.endOfMonth()", Arity(1, 1), |machine, args| {
        end(machine, args, |shown| match shown.month {
            12 => (shown.year + 1, 1, 1),
            month => (shown.year, month + 1, 1),
        })
    }),
    ("startOfYear", "date.startOfYear()", Arity(1, 1), |machine, args| {
        start(machine, args, |date| date.start_of(date.read().year, 1, 1))
    }),
    ("endOfYear", "date.endOfYear()", Arity(1, 1), |machine, args| {
        end(machine, args, |shown| (shown.year + 1, 1, 1))
    }),
    ("year", "date.year()", Arity(1, 1), |m, args| read(m, args, |date| date.read().year)),
    ("month", "date.month()", Arity(1, 1), |m, args| read(m, args, |date| date.read().month)),
    ("day", "date.day()", Arity(1, 1), |m, args| read(m, args, |date| date.read().day)),
    ("hour", "date.hour()", Arity(1, 1), |m, args| read(m, args, |date| date.read().hour)),
    ("minute", "date.minute()", Arity(1, 1), |m, args| read(m, args, |date| date.read().minute)),
    ("second", "date.second()", Arity(1, 1), |m, args| read(m, args, |date| date.read().second)),
    ("weekday", "date.weekday()", Arity(1, 1), |m, args| read(m, args, Date::weekday)),
];

const TWO: Arity = Arity(2, 2);

pub(super) const DURATION_METHODS: Listed<Gc<Duration>> = &[
    ("years", "duration.years()", Arity(0, 0), |_, duration, _| part(duration, 0)),
    ("months", "duration.months()", Arity(0, 0), |_, duration, _| part(duration, 1)),
    ("days", "duration.days()", Arity(0, 0), |_, duration, _| part(duration, 2)),
    ("hours", "duration.hours()", Arity(0, 0), |_, duration, _| part(duration, 3)),
    ("minutes", "duration.minutes()", Arity(0, 0), |_, duration, _| part(duration, 4)),
    ("seconds", "duration.seconds()", Arity(0, 0), |_, duration, _| part(duration, 5)),
];

fn part(duration: Gc<Duration>, index: usize) -> Outcome {
    Ok(Value::Integer(duration.0[index]))
}

impl Machine {
    fn date_at(&self, args: Args, index: usize) -> Outcome<Gc<Date>> {
        match self.argument(args, index) {
            Value::Date(date) => Ok(date),
            other => Err(args.refuse(index, "a date", other.type_name())),
        }
    }

    /// A date as a value, unless what was asked for is outside the years there are.
    fn date(&mut self, date: Option<Date>, args: Args) -> Outcome {
        let date = date.ok_or_else(|| {
            let message = format!("`{}` leads to a date outside the range of dates", args.name);
            let help = format!("dates go from the year -{LAST_YEAR} to the year {LAST_YEAR}");
            Box::new(Fault::new(Kind::Value, message).with_help(help))
        })?;
        Ok(Value::Date(self.heap.add(date)))
    }
}

fn zone_at(machine: &Machine, args: Args, index: usize) -> Outcome<Zone> {
    let zone = machine.string(args, index)?;
    Zone::find(&zone).ok_or_else(|| {
        let message = format!("`{}` does not recognize the time zone `{}`", args.name, &**zone);
        let help = "time zones are IANA names like `America/New_York` or `Europe/London`, or `UTC`";
        Box::new(Fault::new(Kind::Value, message).with_help(help))
    })
}

/// A date from a year, a month and a day, and up to three parts of a time.
fn from_parts(machine: &mut Machine, args: Args, zone: Zone) -> Outcome {
    let name = args.name;
    let bounded = |index, what: &str, first, last| {
        if index >= args.count {
            return Ok(0);
        }
        let value = machine.integer(args, index)?;
        if !(first..=last).contains(&value) {
            let message =
                format!("`{name}` expects {what} between {first} and {last}, got {value}");
            return Err(fault(Kind::Value, message));
        }
        Ok(value)
    };
    let year = machine.integer(args, 0)?;
    let month = bounded(1, "a month", 1, 12)?;
    let day = machine.integer(args, 2)?;
    let hour = bounded(3, "an hour", 0, 23)?;
    let minute = bounded(4, "a minute", 0, 59)?;
    let second = bounded(5, "a second", 0, 59)?;
    if !(1..=days_in_month(year, month)).contains(&day) {
        return Err(fault(Kind::Value, format!("`{name}` has no day {day} in month {month}")));
    }
    machine.date(Date::civil(Civil { year, month, day, hour, minute, second }, zone), args)
}

/// Adds so many times a size to a date.
fn shift(
    machine: &mut Machine,
    args: Args,
    size: i64,
    add: fn(&Date, i64) -> Option<Date>,
) -> Outcome {
    let date = machine.date_at(args, 0)?;
    let count = machine.integer(args, 1)?;
    machine.date(count.checked_mul(size).and_then(|count| add(&date, count)), args)
}

fn difference(machine: &mut Machine, args: Args, seconds: i64) -> Outcome {
    let (left, right) = (machine.date_at(args, 0)?, machine.date_at(args, 1)?);
    Ok(Value::Integer(left.difference(&right, seconds)))
}

fn add_duration(machine: &mut Machine, args: Args, sign: i64) -> Outcome {
    let date = machine.date_at(args, 0)?;
    let duration = match machine.argument(args, 1) {
        Value::Duration(duration) => duration,
        other => return Err(args.refuse(1, "a duration", other.type_name())),
    };
    machine.date(date.add(&duration, sign), args)
}

fn read(machine: &mut Machine, args: Args, part: fn(&Date) -> i64) -> Outcome {
    Ok(Value::Integer(part(&*machine.date_at(args, 0)?)))
}

fn start(machine: &mut Machine, args: Args, start: fn(&Date) -> Option<Date>) -> Outcome {
    let date = machine.date_at(args, 0)?;
    machine.date(start(&date), args)
}

fn start_of_day(date: &Date) -> Option<Date> {
    let Civil { year, month, day, .. } = date.read();
    date.start_of(year, month, day)
}

/// The last instant before the day that `next` gives for the one a date shows.
fn end(machine: &mut Machine, args: Args, next: impl Fn(Civil) -> (i64, i64, i64)) -> Outcome {
    let date = machine.date_at(args, 0)?;
    let (year, month, day) = next(date.read());
    let end = if year > LAST_YEAR {
        // No date is after it, but its last second can be written.
        let last = Civil { hour: 23, minute: 59, second: 59, ..Civil::day(LAST_YEAR, 12, 31) };
        Date::civil(last, date.zone().clone())
    } else {
        date.start_of(year, month, day).and_then(|start| start.just_before())
    };
    machine.date(end, args)
}

/// The day some days, at most a week, after or before another.
fn day_after(Civil { mut year, mut month, day, .. }: Civil, count: i64) -> (i64, i64, i64) {
    let mut day = day + count;
    if day < 1 {
        (year, month) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
        day += days_in_month(year, month);
    } else if day > days_in_month(year, month) {
        day -= days_in_month(year, month);
        (year, month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    }
    (year, month, day)
}

/// Reads `2024-01-15`, or that and a time: `T09:30`, `T09:30:00` or
/// `T09:30:00.5`, and then `Z`, an offset such as `+02:00`, or nothing for UTC.
fn parse(text: &str) -> Option<Date> {
    let mut rest = Reader(text.as_bytes());
    let year = rest.digits(4)?;
    rest.mark(b'-')?;
    let month = rest.digits(2)?;
    rest.mark(b'-')?;
    let day = rest.digits(2)?;
    if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }
    let mut shown = Civil::day(year, month, day);
    if rest.0.is_empty() {
        return Date::civil(shown, Zone::Utc);
    }
    rest.mark(b'T')?;
    shown.hour = rest.digits(2)?;
    rest.mark(b':')?;
    shown.minute = rest.digits(2)?;
    let mut nanos = 0;
    if rest.mark(b':').is_some() {
        shown.second = rest.digits(2)?;
        if rest.mark(b'.').or_else(|| rest.mark(b',')).is_some() {
            nanos = rest.fraction()?;
        }
    }
    if shown.hour > 23 || shown.minute > 59 || shown.second > 59 {
        return None;
    }
    let sign = match rest.0.split_first() {
        None => return Date::civil(shown, Zone::Utc)?.with_nanos(nanos),
        Some((b'Z', b"")) => return Date::civil(shown, Zone::Utc)?.with_nanos(nanos),
        Some((b'+', _)) => 1,
        Some((b'-', _)) => -1,
        Some(_) => return None,
    };
    rest.0 = &rest.0[1..];
    let hours = rest.digits(2)?;
    rest.mark(b':')?;
    let minutes = rest.digits(2)?;
    if hours > 23 || minutes > 59 || !rest.0.is_empty() {
        return None;
    }
    let offset = sign * (hours * HOUR + minutes * MINUTE) as i32;
    Date::civil(shown, Zone::Fixed(offset))?.with_nanos(nanos)
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    /// Takes one character, if it is next.
    fn mark(&mut self, wanted: u8) -> Option<()> {
        self.0 = self.0.strip_prefix(&[wanted])?;
        Some(())
    }

    /// Takes a number of exactly so many digits.
    fn digits(&mut self, count: usize) -> Option<i64> {
        let (digits, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        digits.iter().try_fold(0, |number, digit| {
            digit.is_ascii_digit().then(|| number * 10 + i64::from(digit - b'0'))
        })
    }

    /// Takes the digits after the point of a second, for nanoseconds. What is
    /// smaller than one is left out.
    fn fraction(&mut self) -> Option<u32> {
        let end = self.0.iter().position(|byte| !byte.is_ascii_digit()).unwrap_or(self.0.len());
        let (digits, rest) = self.0.split_at(end);
        self.0 = rest;
        let digits = digits.iter().map(|digit| u32::from(digit - b'0'));
        let padded = digits.chain(std::iter::repeat(0)).take(9);
        (end > 0).then(|| padded.fold(0, |number, digit| number * 10 + digit))
    }
}

/// Writes a date as a pattern says: each run of a letter it knows is a part of the
/// date, and anything else is copied. What is between two `'` is copied whatever
/// it is, and `''` is one `'`, as in date-fns.
fn format(date: &Date, pattern: &str) -> String {
    const WEEKDAYS: [&str; 7] =
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    #[rustfmt::skip]
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December",
    ];
    let Civil { year, month, day, hour, minute, second } = date.read();
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(letter) = rest.chars().next()
        && out.len() <= MAX_TEXT
    {
        if letter == '\'' {
            rest = quoted(&mut out, &rest[1..]);
            continue;
        }
        let end = rest.find(|other| other != letter).unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        rest = after;
        // Every letter that means something is one byte.
        let length = run.len();
        let name = |name: &'static str| if length >= 4 { name } else { &name[..3] };
        let number = match letter {
            'y' if length == 2 => year % 100,
            'M' if length > 2 => {
                out.push_str(name(MONTHS[month as usize - 1]));
                continue;
            }
            'E' => {
                out.push_str(name(WEEKDAYS[date.weekday() as usize]));
                continue;
            }
            'a' => {
                out.push_str(if hour < 12 { "AM" } else { "PM" });
                continue;
            }
            'y' => year,
            'M' => month,
            'd' => day,
            'H' => hour,
            'h' => (hour + 11) % 12 + 1,
            'm' => minute,
            's' => second,
            _ => {
                out.push_str(run);
                continue;
            }
        };
        let width = match (letter, length) {
            ('y', 4..) => 4,
            ('y', 3) | (_, 1) => 1,
            _ => 2,
        };
        write!(out, "{number:0width$}").expect("writing to a string does not fail");
    }
    out
}

/// Copies what comes after a `'` up to the next one, or to the end if there is
/// none, and answers the rest.
fn quoted<'a>(out: &mut String, rest: &'a str) -> &'a str {
    if let Some(rest) = rest.strip_prefix('\'') {
        out.push('\'');
        return rest;
    }
    let mut rest = rest;
    loop {
        let Some((text, after)) = rest.split_once('\'') else {
            out.push_str(rest);
            return "";
        };
        out.push_str(text);
        let Some(after) = after.strip_prefix('\'') else { return after };
        out.push('\'');
        rest = after;
    }
}
