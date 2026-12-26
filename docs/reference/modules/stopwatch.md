# Stopwatch

Counts up. It comes from `ghost:terminal`.

```ghost
import { Stopwatch } from "ghost:terminal";

const watch = new Stopwatch();
console.log(watch.time, watch.isGoing); // 0 false
```

It is an `App`, so it has everything that one has.

### `time: number`

How many milliseconds it has counted.

### `isGoing: boolean`

Whether it counts now.

### `start()`

Lets it go on.

### `stop()`

Stops it, and keeps the time.

### `key(key: string)`

Gives it a key: space stops it and lets it go on.

### `reset()`

Goes back to nothing.

### `view(): string`

The time as it is read.
