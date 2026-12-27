# ghost:date

Dates and times.

```ghost
import "ghost:date";

const release = date.of(2024, 12, 24, 18, 30, 0);
console.log(date.format(release, "EEEE, d MMMM yyyy"));           // Tuesday, 24 December 2024
console.log(date.format(date.addDays(release, 8), "yyyy-MM-dd")); // 2025-01-01
```

A date never changes: every function answers a new one. `<`, `>` and `==` compare two of them. A date is read
in UTC until `inTimeZone()` puts it elsewhere.

## Making dates

### `now(): date`

This moment.

### `today(): date`

The beginning of this day, in UTC.

### `of(year: number, month: number, day: number, hour: number = 0, minute: number = 0, second: number = 0): date`

A date from its parts. January is 1.

### `ofInZone(year: number, month: number, day: number, hour?: number, minute?: number, second?: number, zone: string): date`

A date from its parts as a clock in a time zone shows them.

```ghost
import "ghost:date";

const start = date.ofInZone(2024, 7, 15, 9, 0, 0, "America/New_York");
console.log(date.hour(date.inTimeZone(start, "UTC"))); // 13
```

### `parseISO(text: string): date`

The date that a text such as `2024-07-15` or `2024-07-15T09:00:00Z` is of.

### `fromUnix(seconds: number): date`

The date so many seconds after the beginning of 1970.

## Writing dates

### `format(date: date, pattern: string): string`

A date as text. `yyyy` is the year, `M`, `MM`, `MMM` and `MMMM` the month from `7` to `July`, `d` and `dd` the day, `E` and `EEEE` the weekday, `H` and `h` the hour of 24 or 12, `m` the minute, `s` the second and `a` is AM or PM.

### `toUnix(date: date): number`

The seconds since the beginning of 1970.

### `toUnixNano(date: date): number`

The billionths of a second since the beginning of 1970.

## Reading parts

### `year(date: date): number`

The year.

### `month(date: date): number`

The month, from 1 to 12.

### `day(date: date): number`

The day of the month.

### `weekday(date: date): number`

The day of the week. Sunday is 0.

### `hour(date: date): number`

The hour, from 0 to 23.

### `minute(date: date): number`

The minute.

### `second(date: date): number`

The second.

## Earlier and later

### `addSeconds(date: date, count: number): date`

So many seconds later.

### `subSeconds(date: date, count: number): date`

So many seconds earlier.

### `addMinutes(date: date, count: number): date`

So many minutes later.

### `subMinutes(date: date, count: number): date`

So many minutes earlier.

### `addHours(date: date, count: number): date`

So many hours later.

### `subHours(date: date, count: number): date`

So many hours earlier.

### `addDays(date: date, count: number): date`

So many days later.

### `subDays(date: date, count: number): date`

So many days earlier.

### `addWeeks(date: date, count: number): date`

So many weeks later.

### `subWeeks(date: date, count: number): date`

So many weeks earlier.

### `addMonths(date: date, count: number): date`

So many months later. A day that the month doesn't have becomes its last one.

```ghost
import "ghost:date";

console.log(date.format(date.addMonths(date.of(2024, 1, 31), 1), "d MMM")); // 29 Feb
```

### `subMonths(date: date, count: number): date`

So many months earlier.

### `addYears(date: date, count: number): date`

So many years later.

### `subYears(date: date, count: number): date`

So many years earlier.

## Between two dates

### `differenceInSeconds(a: date, b: date): number`

How many seconds `a` is after `b`. It is below zero if `a` is earlier.

### `differenceInMinutes(a: date, b: date): number`

How many whole minutes `a` is after `b`.

### `differenceInHours(a: date, b: date): number`

How many whole hours `a` is after `b`.

### `differenceInDays(a: date, b: date): number`

How many whole days `a` is after `b`.

```ghost
import "ghost:date";

console.log(date.differenceInDays(date.of(2024, 3, 1), date.of(2024, 2, 1))); // 29
```

### `duration(years: number, months: number, days: number, hours: number = 0, minutes: number = 0, seconds: number = 0): duration`

A `duration` from its parts.

### `durationBetween(a: date, b: date): duration`

How far `a` is after `b`, in months, days and so on.

### `addDuration(date: date, duration: duration): date`

So much later.

### `subDuration(date: date, duration: duration): date`

So much earlier.

## Asking

### `isSameDay(a: date, b: date): boolean`

Whether two dates are on the same day.

### `isWeekend(date: date): boolean`

Whether it is a Saturday or Sunday.

### `isLeapYear(date: date): boolean`

Whether its year has a 29th of February.

## Beginnings and ends

### `startOfDay(date: date): date`

The first moment of its day.

### `endOfDay(date: date): date`

The last moment of its day.

### `startOfWeek(date: date): date`

The first moment of its week. A week begins on Sunday.

### `endOfWeek(date: date): date`

The last moment of its week. A week begins on Sunday.

### `startOfMonth(date: date): date`

The first moment of its month.

### `endOfMonth(date: date): date`

The last moment of its month.

### `startOfYear(date: date): date`

The first moment of its year.

### `endOfYear(date: date): date`

The last moment of its year.

## Time zones

### `inTimeZone(date: date, zone: string): date`

The same moment, read in a time zone such as `Europe/Berlin`.

### `timeZone(date: date): string`

The name of the time zone that a date is read in.

### `zoneOffset(date: date): number`

How many seconds its time zone is ahead of UTC at that time.
