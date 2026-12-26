# Timer

Counts down. It comes from `ghost:terminal`.

```ghost
import { Timer } from "ghost:terminal";

const timer = new Timer(3000);
console.log(timer.left, timer.isOver); // 3000 false
```

It is an `App`, so it has everything that one has.

### `new Timer(milliseconds: number)`

One that has this long.

### `left: number`

How many milliseconds are left.

### `isOver: boolean`

Whether nothing is left.

### `isGoing: boolean`

Whether it counts now.

### `start()`

Lets it go on.

### `stop()`

Stops it, and keeps the time.

### `key(key: string)`

Gives it a key: space stops it and lets it go on.

### `reset()`

Goes back to where it began.

### `view(): string`

What is left as it is read.
