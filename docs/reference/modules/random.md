# ghost:random

Numbers by chance.

```ghost
import "ghost:random";

const roll = random.integer(1, 6);
console.log(roll >= 1 and roll <= 6); // true
```

### `random(low?: number, high?: number): number`

A number by chance. Without arguments it is from 0 up to 1, with one from 0 up to that, and with two
between them.

### `integer(low: number, high: number): number`

A whole number by chance. Both ends can come up.

### `seed(value?: number)`

Begins again from a number. The same seed gives the same numbers in the same order, so a world that is
made by chance can be made again. Without an argument it begins from the time.

```ghost
import "ghost:random";

random.seed(7);
const first = random.integer(1, 1000);
random.seed(7);
console.log(random.integer(1, 1000) == first); // true
```

### `currentSeed: number`

The seed that the numbers come from now.
