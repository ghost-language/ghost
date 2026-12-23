//! Time zones: how far the clocks somewhere are from UTC, and when that changes.
//!
//! This is the only file that uses `jiff`, for the history of every named zone.
//! It is part of the program, so a name means the same on every machine. Without
//! the `time-zones` feature the only name there is is `UTC`.

#[cfg(feature = "time-zones")]
use jiff::{Timestamp, tz};

/// How a date reads the clock.
#[derive(Clone)]
pub(crate) enum Zone {
    Utc,
    /// So many seconds ahead of UTC, the whole year round.
    Fixed(i32),
    #[cfg(feature = "time-zones")]
    Named(tz::TimeZone),
}

impl Zone {
    /// The zone with an IANA name, spelled exactly.
    pub fn find(name: &str) -> Option<Zone> {
        if name == "UTC" {
            return Some(Zone::Utc);
        }
        #[cfg(feature = "time-zones")]
        if let Ok(zone) = tz::TimeZoneDatabase::bundled().get(name)
            && zone.iana_name() == Some(name)
        {
            return Some(Zone::Named(zone));
        }
        None
    }

    /// Its IANA name, or nothing for one that is only a number of hours.
    pub fn name(&self) -> &str {
        match self {
            Zone::Utc => "UTC",
            Zone::Fixed(_) => "",
            #[cfg(feature = "time-zones")]
            Zone::Named(zone) => zone.iana_name().unwrap_or_default(),
        }
    }

    /// How many seconds its clocks are ahead of UTC at an instant, itself given
    /// in seconds since 1970.
    #[cfg_attr(not(feature = "time-zones"), expect(unused_variables))]
    pub fn offset(&self, instant: i64) -> i32 {
        match self {
            Zone::Utc => 0,
            Zone::Fixed(offset) => *offset,
            #[cfg(feature = "time-zones")]
            Zone::Named(zone) => zone.to_offset(timestamp(instant)).seconds(),
        }
    }

    /// The instant at which its clocks show a time, given as the seconds since
    /// they showed the start of 1970.
    ///
    /// A time that they skip is as much later as they skipped, and one that they
    /// show twice is the first of the two, as in JavaScript.
    pub fn instant(&self, shown: i64) -> i64 {
        let offset = match self {
            #[cfg(feature = "time-zones")]
            Zone::Named(zone) => match zone.to_ambiguous_timestamp(date_time(shown)).offset() {
                tz::AmbiguousOffset::Unambiguous { offset }
                | tz::AmbiguousOffset::Gap { before: offset, .. }
                | tz::AmbiguousOffset::Fold { before: offset, .. } => offset.seconds(),
            },
            _ => self.offset(shown),
        };
        shown - i64::from(offset)
    }
}

/// An instant, or the nearest to it that `jiff` knows. It stops a day or so short
/// of the first and last years a date can have.
#[cfg(feature = "time-zones")]
fn timestamp(instant: i64) -> Timestamp {
    let (first, last) = (Timestamp::MIN.as_second(), Timestamp::MAX.as_second());
    Timestamp::from_second(instant.clamp(first, last)).expect("it is in the range")
}

#[cfg(feature = "time-zones")]
fn date_time(shown: i64) -> jiff::civil::DateTime {
    tz::Offset::UTC.to_datetime(timestamp(shown))
}
