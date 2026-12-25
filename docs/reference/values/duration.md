# duration

A time that something takes, in parts: a year, two months and three hours. `ghost:date` makes them.

```ghost
import "ghost:date";

const stay = date.durationBetween(date.of(2024, 3, 10), date.of(2024, 1, 1));
console.log(stay.months(), stay.days()); // 2 9
```

Two durations are the same if all of their parts are. Which is longer has no answer, because months aren't
all as long.

### `years(): number`

The years in it.

### `months(): number`

The months in it.

### `days(): number`

The days in it.

### `hours(): number`

The hours in it.

### `minutes(): number`

The minutes in it.

### `seconds(): number`

The seconds in it.

### `toString(): string`

The duration as ISO 8601 writes it, such as `P2M9D`.
